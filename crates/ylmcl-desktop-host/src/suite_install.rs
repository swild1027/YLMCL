use ring::signature::{UnparsedPublicKey, ED25519};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use ylmcl_storage::FileLease;
const FILES: [&str; 4] = [
    "ylmcl-server-suite.exe",
    "index.html",
    "console.css",
    "console.js",
];
fn base(data: &Path) -> PathBuf {
    data.join("server-suite/program")
}
pub fn lease_path(data: &Path) -> PathBuf {
    base(data).join("operations.lease")
}

fn switch_lease(data: &Path) -> Result<FileLease, String> {
    let path = lease_path(data);
    // Allow an in-flight view refresh to finish after its iframe was unmounted.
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
    for f in FILES {
        let info = &v["files"][f];
        if info["size"].as_u64().is_none_or(|s| s > 100 * 1024 * 1024)
            || info["sha256"].as_str().is_none_or(|s| s.len() != 64)
        {
            return Err("不完整的套件清单".into());
        }
    }
    Ok(v)
}
pub fn current(data: &Path) -> Result<PathBuf, String> {
    let dir = base(data);
    let id = fs::read_to_string(dir.join("current")).map_err(|e| e.to_string())?;
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("套件安装记录损坏".into());
    }
    Ok(dir.join(id))
}
pub fn asset(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    if !FILES.contains(&name) && !matches!(name, "command_block.png" | "YlmclPermissions.jar") {
        return Err("未知套件文件".into());
    }
    let bytes = fs::read(dir.join("release.json")).map_err(|e| e.to_string())?;
    let sig = fs::read(dir.join("release.sig")).map_err(|e| e.to_string())?;
    let v = manifest(&bytes, &sig)?;
    let size = v["files"][name]["size"]
        .as_u64()
        .filter(|s| *s <= 100 * 1024 * 1024)
        .ok_or("缺少套件文件清单")?;
    let mut content = Vec::new();
    fs::File::open(dir.join(name))
        .map_err(|e| e.to_string())?
        .take(size + 1)
        .read_to_end(&mut content)
        .map_err(|e| e.to_string())?;
    if content.len() as u64 != size
        || v["files"][name]["sha256"] != hex::encode(Sha256::digest(&content))
    {
        return Err("套件文件校验失败".into());
    }
    Ok(content)
}
pub(crate) fn identity(data: &Path) -> Result<Option<(String, String)>, String> {
    if !installed(data)? {
        return Ok(None);
    }
    let dir = current(data)?;
    let bytes = fs::read(dir.join("release.json")).map_err(|e| e.to_string())?;
    let sig = fs::read(dir.join("release.sig")).map_err(|e| e.to_string())?;
    let signed = manifest(&bytes, &sig)?;
    let id = hex::encode(Sha256::digest(&bytes));
    if dir != base(data).join(&id) {
        return Err("套件安装记录与签名不符".into());
    }
    Ok(Some((id, signed["version"].as_str().unwrap().to_owned())))
}

pub fn install(data: &Path, package: &Path) -> Result<String, String> {
    install_checked(data, package, None)
}

pub(crate) fn install_release(
    data: &Path,
    package: &Path,
    version: &str,
    previous: Option<&str>,
) -> Result<String, String> {
    install_checked(data, package, Some((version, previous)))
}

fn install_checked(
    data: &Path,
    package: &Path,
    expected: Option<(&str, Option<&str>)>,
) -> Result<String, String> {
    let dir = base(data);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(fs::File::open(package).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir_in(&dir).map_err(|e| e.to_string())?;
    if !matches!(archive.len(), 6..=8) {
        return Err("套件文件数量错误".into());
    }
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.into_owned();
        let limit = if matches!(name.as_str(), "command_block.png" | "YlmclPermissions.jar") {
            64 * 1024
        } else if FILES.contains(&name.as_str()) {
            100 * 1024 * 1024
        } else if matches!(name.as_str(), "release.json" | "release.sig") {
            16384
        } else {
            return Err("包内含未知文件".into());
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
    let has_png = signed["files"].get("command_block.png").is_some();
    if has_png != tmp.path().join("command_block.png").exists() {
        return Err("套件图片与签名清单不一致".into());
    }
    let has_bridge = signed["files"].get("YlmclPermissions.jar").is_some();
    if has_bridge != tmp.path().join("YlmclPermissions.jar").exists() {
        return Err("权限查询插件与签名清单不一致".into());
    }
    let files = FILES
        .into_iter()
        .chain(has_png.then_some("command_block.png"))
        .chain(has_bridge.then_some("YlmclPermissions.jar"));
    for name in files.clone() {
        asset(tmp.path(), name)?;
    }
    let id = hex::encode(Sha256::digest(&bytes));
    let _lease = switch_lease(data)?;
    if let Some((version, previous)) = expected {
        if signed["version"] != version
            || identity(data)?.as_ref().map(|v| v.0.as_str()) != previous
        {
            return Err("套件版本或已安装状态与确认时不符。".into());
        }
    }
    let target = dir.join(&id);
    if target.exists() {
        for name in files {
            asset(&target, name)?;
        }
    } else {
        fs::rename(tmp.path(), target).map_err(|e| e.to_string())?;
    }
    if dir.join("current").exists() {
        let installed = current(data)?;
        if installed.file_name().and_then(|s| s.to_str()) != Some(id.as_str()) {
            retire(data, &installed)?;
        }
    }
    let mut ptr = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
    ptr.write_all(id.as_bytes())
        .and_then(|_| ptr.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    ptr.persist(dir.join("current"))
        .map_err(|e| e.to_string())?;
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
