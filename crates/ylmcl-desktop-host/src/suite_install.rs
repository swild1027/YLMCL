use ring::signature::{UnparsedPublicKey, ED25519};
use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::{Mutex, OnceLock};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use ylmcl_storage::FileLease;
const MANAGER: &str = "ylmcl-server-suite.exe";
const BRIDGE: &str = "YlmclPermissions.jar";
const WEB_FILES: [&str; 3] = ["index.html", "console.css", "console.js"];

fn member_limit(name: &str) -> Option<u64> {
    match name {
        BRIDGE | "command_block.png" => Some(64 * 1024),
        MANAGER => Some(100 * 1024 * 1024),
        _ if WEB_FILES.contains(&name) => Some(100 * 1024 * 1024),
        _ => None,
    }
}
fn base(data: &Path) -> PathBuf {
    data.join("server-suite/program")
}
pub fn lease_path(data: &Path) -> PathBuf {
    base(data).join("operations.lease")
}

fn switch_lease(data: &Path) -> Result<FileLease, String> {
    let path = lease_path(data);
    // Allow an in-flight view refresh to finish.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(750);
    loop {
        if let Some(lease) = FileLease::try_acquire(&path, false).map_err(|e| e.to_string())? {
            return Ok(lease);
        }
        if std::time::Instant::now() >= deadline {
            return Err("有套件操作正在执行，请完成后再试。".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}
/// Whether this build can offer local signed package intake. The package must
/// still pass verification, compatibility, and the normal activation checks.
pub fn verification_configured() -> bool {
    option_env!("YLMCL_SUITE_PUBLIC_KEY")
        .is_some_and(|key| key.len() == 64 && key.as_bytes().iter().all(u8::is_ascii_hexdigit))
}

fn manifest(bytes: &[u8], sig: &[u8]) -> Result<Value, String> {
    let key = option_env!("YLMCL_SUITE_PUBLIC_KEY").ok_or("此构建未配置套件发布公钥")?;
    let key = hex::decode(key).map_err(|_| "套件发布公钥格式无效")?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(bytes, sig)
        .map_err(|_| "套件签名验证失败")?;
    let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if v["id"] != "ylmcl.server-suite"
        || v["platform"] != "windows-x64"
        || v["protocol"] != 1
        || v["version"].as_str().is_none_or(str::is_empty)
    {
        return Err("套件身份、平台或协议不兼容".into());
    }
    validate_members(&v)?;
    Ok(v)
}
fn validate_members(v: &Value) -> Result<(), String> {
    let files = v["files"].as_object().ok_or("缺少套件文件清单")?;
    // A signed package with the retired console must still carry the complete set.
    let web = WEB_FILES
        .iter()
        .filter(|name| files.contains_key(**name))
        .count();
    if !files.contains_key(MANAGER) || (web != 0 && web != WEB_FILES.len()) {
        return Err("不完整的套件清单".into());
    }
    for (name, info) in files {
        let limit = member_limit(name).ok_or("清单含未知文件")?;
        if info["size"].as_u64().is_none_or(|s| s > limit)
            || info["sha256"]
                .as_str()
                .is_none_or(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("不完整的套件清单".into());
        }
    }
    Ok(())
}
// The native process serves exactly one profile and launcher generation.
// Gate both new and already-running manager requests, without touching the
// installation pointer or retiring a server on an incompatible fallback.
struct Host {
    version: Version,
    min_suite: Option<Version>,
    blocked: Option<String>,
    checked: Mutex<Option<PathBuf>>,
}
static HOST: OnceLock<Host> = OnceLock::new();

// The issuer reads the same bytes from the final PE, without executing it.
// SAFETY: this dedicated read-only section contains only the ASCII floor.
#[used]
#[cfg_attr(windows, unsafe(link_section = ".ylmcl"))]
static SUITE_FLOOR: [u8; 128] = {
    let text = match option_env!("YLMCL_LAUNCHER_MIN_SUITE") {
        Some(value) => value,
        None => "0.0.0",
    };
    assert!(!text.is_empty() && text.len() < 128);
    let mut field = [0; 128];
    let mut i = 0;
    while i < text.len() {
        field[i] = text.as_bytes()[i];
        i += 1;
    }
    field
};

pub(crate) fn suite_floor() -> Result<Version, String> {
    let bytes = std::hint::black_box(&SUITE_FLOOR);
    let raw = std::str::from_utf8(bytes).map_err(|_| "启动器套件要求编码无效")?;
    Version::parse(raw.trim_end_matches('\0')).map_err(|_| "启动器内置套件要求无效".into())
}

pub(crate) fn configure(version: Version, blocked: Option<String>) {
    let (min_suite, blocked) = match suite_floor() {
        Ok(min) => (Some(min).filter(|v| v != &Version::new(0, 0, 0)), blocked),
        Err(e) => (None, Some(e)),
    };
    let _ = HOST.set(Host {
        version,
        min_suite,
        blocked,
        checked: Mutex::new(None),
    });
}

fn pointer(data: &Path) -> Result<PathBuf, String> {
    let dir = base(data);
    let id = fs::read_to_string(dir.join("current")).map_err(|e| e.to_string())?;
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("套件安装记录损坏".into());
    }
    Ok(dir.join(id))
}
fn signed_identity(dir: &Path) -> Result<Value, String> {
    let bytes = fs::read(dir.join("release.json")).map_err(|e| e.to_string())?;
    let sig = fs::read(dir.join("release.sig")).map_err(|e| e.to_string())?;
    let signed = manifest(&bytes, &sig)?;
    let id = hex::encode(Sha256::digest(&bytes));
    if dir.file_name().and_then(|v| v.to_str()) != Some(&id) {
        return Err("套件安装记录与签名不符".into());
    }
    Ok(signed)
}

fn minimum(signed: &Value) -> Result<Option<Version>, String> {
    signed
        .get("min_launcher")
        .map(|v| {
            Version::parse(v.as_str().ok_or("套件最低启动器版本无效")?)
                .map_err(|_| "套件最低启动器版本无效".to_owned())
        })
        .transpose()
}

impl Host {
    fn accepts(&self, signed: &Value, required: Option<&Version>) -> Result<(), String> {
        if let Some(reason) = &self.blocked {
            return Err(reason.clone());
        }
        if let Some(min) = required.filter(|v| self.version < **v) {
            return Err(format!(
                "此套件要求启动器 {min} 或更高版本，当前为 {}。服务器和资料保持原状。",
                self.version
            ));
        }
        if let Some(min) = &self.min_suite {
            let v = Version::parse(signed["version"].as_str().unwrap())
                .map_err(|_| "无法核对套件版本")?;
            if &v < min {
                return Err(format!("当前启动器需要服主套件 {min} 或更高版本。"));
            }
        }
        Ok(())
    }
}
pub fn current(data: &Path) -> Result<PathBuf, String> {
    let dir = pointer(data)?;
    if let Some(host) = HOST.get() {
        let mut cached = host.checked.lock().map_err(|_| "无法核对套件状态")?;
        if cached.as_ref() != Some(&dir) {
            let signed = signed_identity(&dir)?;
            let required = match minimum(&signed)? {
                Some(v) => Some(v),
                None => crate::distribution::legacy_minimum(data, &dir)?,
            };
            host.accepts(&signed, required.as_ref())?;
            *cached = Some(dir.clone());
        }
    }
    Ok(dir)
}
// Only the small permissions bridge needs to be returned to a caller.
fn verify_member(
    dir: &Path,
    signed: &Value,
    name: &str,
    mut output: impl Write,
) -> Result<(), String> {
    let info = &signed["files"][name];
    let size = info["size"].as_u64().ok_or("缺少套件文件清单")?;
    let mut input = fs::File::open(dir.join(name))
        .map_err(|e| e.to_string())?
        .take(size + 1);
    let mut hash = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = match input.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        };
        hash.update(&buf[..n]);
        output.write_all(&buf[..n]).map_err(|e| e.to_string())?;
    }
    if input.limit() != 1 || info["sha256"] != hex::encode(hash.finalize()) {
        return Err("套件文件校验失败".into());
    }
    Ok(())
}

pub fn verify_manager(dir: &Path) -> Result<(), String> {
    verify_member(dir, &signed_identity(dir)?, MANAGER, std::io::sink())
}

pub(crate) fn permission_bridge(dir: &Path) -> Result<Vec<u8>, String> {
    let mut content = Vec::new();
    verify_member(dir, &signed_identity(dir)?, BRIDGE, &mut content)?;
    Ok(content)
}

fn verify_contents(dir: &Path, signed: &Value, count: usize) -> Result<(), String> {
    let files = signed["files"].as_object().ok_or("缺少套件文件清单")?;
    if files.len() + 2 != count {
        return Err("套件文件与签名清单不一致".into());
    }
    for name in files.keys() {
        verify_member(dir, signed, name, std::io::sink())?;
    }
    Ok(())
}

pub(crate) fn identity(data: &Path) -> Result<Option<(String, String)>, String> {
    if !base(data)
        .join("current")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    let dir = pointer(data)?;
    let signed = signed_identity(&dir)?;
    let id = dir.file_name().unwrap().to_string_lossy().into_owned();
    Ok(Some((id, signed["version"].as_str().unwrap().to_owned())))
}

/// A locally dropped suite is only offered after the release manifest has
/// passed the same signature and compatibility checks as installation. All
/// payloads are rechecked at commit time, under the ordinary activation lease.
#[derive(Clone)]
pub struct LocalReview {
    pub version: String,
    pub replaces: Option<String>,
    id: String,
    previous: Option<String>,
}

pub fn review_local(data: &Path, package: &Path) -> Result<LocalReview, String> {
    let mut archive = zip::ZipArchive::new(fs::File::open(package).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if !matches!(archive.len(), 3..=8) {
        return Err("套件文件数量错误。请使用单独的服主套件 ZIP。".into());
    }
    let mut read = |name: &str| -> Result<Vec<u8>, String> {
        let file = archive
            .by_name(name)
            .map_err(|_| "套件缺少签名或发行清单。")?;
        let mut bytes = Vec::new();
        file.take(16385)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 16384 {
            return Err("套件清单或签名过大。".into());
        }
        Ok(bytes)
    };
    let bytes = read("release.json")?;
    let sig = read("release.sig")?;
    let signed = manifest(&bytes, &sig)?;
    let id = hex::encode(Sha256::digest(&bytes));
    let min = match minimum(&signed)? {
        Some(v) => Some(v),
        None => crate::distribution::legacy_minimum(data, &base(data).join(&id))?,
    };
    if let Some(host) = HOST.get() {
        host.accepts(&signed, min.as_ref())?;
    }
    let old = identity(data)?;
    Ok(LocalReview {
        version: signed["version"].as_str().ok_or("缺少版本号")?.to_owned(),
        replaces: old.as_ref().map(|o| o.1.clone()),
        id,
        previous: old.map(|o| o.0),
    })
}

pub fn install_reviewed(
    data: &Path,
    package: &Path,
    review: &LocalReview,
) -> Result<String, String> {
    install_checked(data, package, None, Some(review))
}

pub fn install(data: &Path, package: &Path) -> Result<String, String> {
    install_checked(data, package, None, None)
}

pub(crate) fn install_release(
    data: &Path,
    package: &Path,
    proof: &crate::distribution::SuiteProof,
    previous: Option<&str>,
) -> Result<String, String> {
    install_checked(data, package, Some((proof, previous)), None)
}

fn install_checked(
    data: &Path,
    package: &Path,
    expected: Option<(&crate::distribution::SuiteProof, Option<&str>)>,
    local: Option<&LocalReview>,
) -> Result<String, String> {
    let dir = base(data);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(fs::File::open(package).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir_in(&dir).map_err(|e| e.to_string())?;
    if !matches!(archive.len(), 3..=8) {
        return Err("套件文件数量错误".into());
    }
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.into_owned();
        let limit = match name.as_str() {
            "release.json" | "release.sig" => 16384,
            _ => member_limit(&name).ok_or("包内含未知文件")?,
        };
        if entry.size() > limit {
            return Err("套件文件过大".into());
        }
        let mut out = fs::File::create_new(tmp.path().join(&name)).map_err(|e| e.to_string())?;
        if std::io::copy(&mut entry.take(limit + 1), &mut out).map_err(|e| e.to_string())? > limit {
            return Err("展开数据超过上限".into());
        }
    }
    let bytes = fs::read(tmp.path().join("release.json")).map_err(|e| e.to_string())?;
    let sig = fs::read(tmp.path().join("release.sig")).map_err(|e| e.to_string())?;
    let signed = manifest(&bytes, &sig)?;
    verify_contents(tmp.path(), &signed, archive.len())?;
    let id = hex::encode(Sha256::digest(&bytes));
    let _lease = switch_lease(data)?;
    let declared = minimum(&signed)?;
    if let Some(review) = local {
        if id != review.id || identity(data)?.map(|o| o.0) != review.previous {
            return Err("套件文件或当前安装状态已变化，请重新拖入核对。".into());
        }
    }
    if let Some((proof, previous)) = expected {
        if signed["version"] != proof.version
            || declared.as_ref().is_some_and(|v| v != &proof.minimum)
            || id != proof.id
            || identity(data)?.as_ref().map(|v| v.0.as_str()) != previous
        {
            return Err("套件版本或已安装状态与确认时不符。".into());
        }
    }
    let target = dir.join(&id);
    let required = match (declared.as_ref(), expected) {
        (Some(v), _) => Some(v.clone()),
        (None, Some((proof, _))) => Some(proof.minimum.clone()),
        (None, None) => crate::distribution::legacy_minimum(data, &target)?,
    };
    if let Some(host) = HOST.get() {
        host.accepts(&signed, required.as_ref())?;
    }
    if target.exists() {
        // Reused files must belong to the selected signed manifest as well.
        verify_contents(&target, &signed_identity(&target)?, archive.len())?;
    } else {
        fs::rename(tmp.path(), &target).map_err(|e| e.to_string())?;
    }
    if dir.join("current").exists() {
        let installed = pointer(data)?;
        if installed.file_name().and_then(|s| s.to_str()) != Some(id.as_str()) {
            retire(data, &installed)?;
        }
    }
    // Stage a proof only for historical archives which lacked a signed floor.
    // The atomic current pointer selects both the files and their requirement.
    if let Some((proof, _)) = expected.filter(|_| declared.is_none()) {
        proof.persist(&target)?;
    }
    let mut ptr = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
    ptr.write_all(id.as_bytes())
        .and_then(|_| ptr.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    ylmcl_storage::atomic::publish_replacing_file(ptr, dir.join("current"))
        .map_err(|e| e.to_string())?;
    if let Some(host) = HOST.get() {
        *host.checked.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    Ok(id)
}

fn retire(_data: &Path, _installed: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        ylmcl_suite_ipc::retire_manager(
            &_data.join("server-suite/data"),
            &_installed.join("ylmcl-server-suite.exe"),
        )?;
    }
    Ok(())
}
pub fn deactivate(data: &Path) -> Result<(), String> {
    let _lease = switch_lease(data)?;
    if !base(data).join("current").exists() {
        return Ok(());
    }
    retire(data, &current(data)?)?;
    fs::remove_file(base(data).join("current")).map_err(|e| e.to_string())
}

/// Derive availability from the activation record, without starting the manager.
pub fn installed(data: &Path) -> Result<bool, String> {
    if !base(data)
        .join("current")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Ok(false);
    }
    if !current(data)?.try_exists().map_err(|e| e.to_string())? {
        return Err("已登记的套件目录不存在，请重新载入签名模块。".into());
    }
    Ok(true)
}
/// Create a shortcut only in response to the explicit desktop action and
/// never replace an existing shortcut. Both shells pass their own executable.
#[cfg(windows)]
pub fn shortcut(data: &Path) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    const SCRIPT: &str = r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
$shell=New-Object -ComObject WScript.Shell
$file=Join-Path ($shell.SpecialFolders.Item('Desktop')) 'YLMCL 服主控制台.lnk'
if(Test-Path -LiteralPath $file){ throw '桌面上已有同名快捷方式' }
$link=$shell.CreateShortcut($file)
$link.TargetPath=$env:YLMCL_SHORTCUT_EXE
$data=$env:YLMCL_SHORTCUT_DATA
if($data.EndsWith('\')){ $data+='.' }
$link.Arguments='--server-console "--data-dir='+$data+'"'
$link.WorkingDirectory=[IO.Path]::GetDirectoryName($env:YLMCL_SHORTCUT_EXE)
$link.Save()
Write-Output $file
"#;
    let out = std::process::Command::new("powershell.exe")
        .creation_flags(0x08000000)
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("YLMCL_SHORTCUT_EXE", exe)
        .env("YLMCL_SHORTCUT_DATA", data)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

#[cfg(test)]
mod compatibility_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn native_suite_streams_exact_bytes_and_rejects_missing_or_unlisted_members() {
        let dir = tempfile::tempdir().unwrap();
        let manager = dir.path().join(MANAGER);
        let data = vec![71u8; 65537];
        let info = json!({"sha256":hex::encode(Sha256::digest(&data)), "size":data.len()});
        let mut signed = json!({"files":{(MANAGER):info}});
        validate_members(&signed).unwrap();
        fs::write(&manager, &data).unwrap();
        verify_contents(dir.path(), &signed, 3).unwrap();
        assert!(verify_contents(dir.path(), &signed, 4).is_err());
        for bytes in [vec![71; 65536], vec![71; 65538], vec![72; 65537]] {
            fs::write(&manager, bytes).unwrap();
            assert!(verify_contents(dir.path(), &signed, 3).is_err());
        }
        fs::write(manager, data).unwrap();
        signed["files"][BRIDGE] = info.clone();
        assert!(validate_members(&signed).is_err());
        signed["files"].as_object_mut().unwrap().remove(BRIDGE);
        signed["files"]["console.js"] = info.clone();
        assert!(validate_members(&signed).is_err());
        for name in WEB_FILES {
            signed["files"][name] = info.clone();
        }
        validate_members(&signed).unwrap();
        assert!(verify_contents(dir.path(), &signed, 6).is_err());
        signed["files"]["other"] = info;
        assert!(validate_members(&signed).is_err());
    }
    #[test]
    fn fallback_uses_the_selected_suite_floor_even_at_the_same_version() {
        let host = Host {
            version: Version::new(1, 2, 0),
            min_suite: None,
            blocked: None,
            checked: Mutex::new(None),
        };
        for (floor, allowed) in [("1.0.0", true), ("1.2.0", true), ("1.2.1", false)] {
            let suite = json!({"version":"3.4.0","min_launcher":floor});
            let min = minimum(&suite).unwrap();
            assert_eq!(host.accepts(&suite, min.as_ref()).is_ok(), allowed);
        }
        let legacy = json!({"version":"0.1.0"});
        assert!(host
            .accepts(&legacy, minimum(&legacy).unwrap().as_ref())
            .is_ok());
        assert!(minimum(&json!({"min_launcher":null})).is_err());
        assert!(minimum(&json!({"min_launcher":"invalid"})).is_err());
    }
}
