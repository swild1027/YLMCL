//! A single, reviewable plug-in outside the game directory. No edits to the
//! operator's YAML, launch scripts, Python packages or permission settings.
use super::Result;
use crate::{inspect, registry};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::OnceLock,
};
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, SetFileInformationByHandle, DELETE, FILE_DISPOSITION_INFO,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_SHARE_READ,
};
use ylmcl_storage::user_secret;

pub const PLUGIN: &str = "ylmcl_bridge.py";
const SOURCE: &str = include_str!("ylmcl_bridge.py");
const RECORD: &str = "mcdr-pairing.bin";
const LIMIT: u64 = 256 * 1024;
const CHANGED: &str = "MCDR 目录、插件或启动配置已变化，请刷新后重新核对。";

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn hash(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}
fn digest(v: &impl Serialize) -> Result<String> {
    Ok(hash(&serde_json::to_vec(v).map_err(error)?))
}

fn input(path: &Path, delete: bool) -> Result<File> {
    let f = File::options()
        .access_mode(FILE_GENERIC_READ | if delete { DELETE } else { 0 })
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(error)?;
    if !inspect::ordinary(path, f.metadata().map_err(error)?)?.is_file() {
        return Err("需要普通文件，不能使用链接。".into());
    }
    Ok(f)
}

fn read_small(f: &File) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    f.take(LIMIT + 1).read_to_end(&mut bytes).map_err(error)?;
    if bytes.len() as u64 > LIMIT {
        return Err("配对或配置文件过大，未读取。".into());
    }
    Ok(bytes)
}
fn optional(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(_) => read_small(&input(path, false)?).map(Some),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(error(e)),
    }
}
fn publish_new(path: &Path, data: &[u8]) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or(CHANGED)?).map_err(error)?;
    temp.write_all(data).map_err(error)?;
    temp.as_file().sync_all().map_err(error)?;
    temp.persist_noclobber(path)
        .map_err(|_| "未写入文件。请确认目录可写，且没有同名文件。")?;
    Ok(())
}
// Compare and delete through the same non-write-sharing, non-delete-sharing
// handle. A rename race must never remove a different plug-in.
fn remove_owned(path: &Path, expected: &[u8]) -> Result<()> {
    let handle = input(path, true)?;
    if read_small(&handle)? != expected {
        return Err(CHANGED.into());
    }
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: borrowed open handle, correct structure and size for this call.
    if unsafe {
        SetFileInformationByHandle(
            handle.as_raw_handle(),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(error(io::Error::last_os_error()));
    }
    Ok(())
}

fn image_hash(path: &Path) -> Result<String> {
    let f = input(path, false)?;
    fingerprint(&f)
}

fn fingerprint(f: &File) -> Result<String> {
    if f.metadata().map_err(error)?.len() > 256 * 1024 * 1024 {
        return Err("所选可执行文件过大。".into());
    }
    let mut state = Sha256::new();
    io::copy(&mut io::BufReader::new(f), &mut state).map_err(error)?;
    Ok(hex::encode(state.finalize()))
}
fn suite() -> Result<&'static (PathBuf, String)> {
    static SUITE: OnceLock<Result<(PathBuf, String)>> = OnceLock::new();
    SUITE
        .get_or_init(|| {
            let path = std::env::current_exe()
                .map_err(error)?
                .canonicalize()
                .map_err(error)?;
            let image = image_hash(&path)?;
            Ok((path, image))
        })
        .as_ref()
        .map_err(Clone::clone)
}

#[derive(Serialize, Deserialize)]
struct Ticket {
    pipe: String,
    id: String,
    token: String,
    suite: PathBuf,
    image: String,
    outer: PathBuf,
    root: PathBuf,
    plugin: PathBuf,
    identities: [String; 3],
}
fn source(sealed: &[u8]) -> Vec<u8> {
    format!("{SOURCE}\n_PAIRING = '{}'\n", hex::encode(sealed)).into_bytes()
}
fn ticket(sealed: &[u8]) -> Result<Ticket> {
    let bytes = user_secret::unprotect(sealed).map_err(|_| "请使用配对时的 Windows 账号。")?;
    serde_json::from_slice(&bytes).map_err(|_| "无法验证 MCDR 配对。".into())
}

pub fn paired(dir: &Path) -> Result<bool> {
    dir.join(RECORD).try_exists().map_err(error)
}

pub fn stamp(dir: &Path) -> Result<String> {
    Ok(hash(&optional(&dir.join(RECORD))?.ok_or(CHANGED)?))
}

pub struct Site {
    root: PathBuf,
    outer: PathBuf,
    plugin: PathBuf,
    _pins: [File; 3],
    _config: File,
    _script: Option<File>,
    identities: [String; 3],
    config: String,
    pub command_hash: String,
    pub missing: bool,
}

fn plugin_home(outer: &Path, root: &Path, cfg: &registry::Wrapper) -> Result<PathBuf> {
    let dirs = cfg
        .plugin_directories
        .as_ref()
        .and_then(Value::as_array)
        .ok_or("请确认 MCDR 的 plugin_directories 配置。")?;
    for entry in dirs.iter().filter_map(Value::as_str) {
        let name = entry
            .strip_prefix("./")
            .or_else(|| entry.strip_prefix(".\\"))
            .unwrap_or(entry)
            .trim_end_matches(['/', '\\']);
        if !inspect::filename(name) || !name.eq_ignore_ascii_case("plugins") {
            continue;
        }
        let dir = outer.join(name);
        if inspect::plain(&dir).is_ok_and(|m| m.is_dir())
            && dir.canonicalize().map_err(error)? != root
        {
            return Ok(dir);
        }
    }
    Err("需要 MCDR 管理目录下独立的 plugins 文件夹。请先核对插件位置。".into())
}

// Do not interpret arbitrary shell expressions. A simple script in the
// working directory can be pinned and fingerprinted until MCDR answers.
fn local_script(start: &Value) -> Option<&str> {
    let command = start.as_str().or_else(|| start.get(0)?.as_str())?;
    let n = command.trim().trim_matches('"');
    let n = n
        .strip_prefix("./")
        .or_else(|| n.strip_prefix(".\\"))
        .unwrap_or(n);
    (inspect::filename(n)
        && n.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "cmd" | "bat" | "sh" | "ps1"
            )
        }))
    .then_some(n)
}

impl Site {
    pub fn open(root: &Path) -> Result<Self> {
        let outer = root.parent().ok_or(CHANGED)?;
        let (po, a) = registry::directory(outer)?;
        let (pr, b) = registry::directory(root)?;
        let config = input(&outer.join("config.yml"), false)?;
        let config_hash = hash(&read_small(&config)?);
        let cfg = registry::mcdr_parent(root).ok_or("当前游戏目录与 MCDR 的工作目录不一致。")?;
        let name = local_script(&cfg.start_command);
        let script = name.and_then(|file| input(&root.join(file), false).ok());
        let missing = name.is_some() && script.is_none();
        let script_hash = script.as_ref().map(fingerprint).transpose()?;
        let dir = plugin_home(outer, root, &cfg)?;
        let (pp, c) = registry::directory(&dir)?;
        Ok(Self {
            root: root.into(),
            outer: outer.into(),
            plugin: dir.join(PLUGIN),
            identities: [a, b, c],
            _pins: [po, pr, pp],
            _config: config,
            config: digest(&(config_hash, script_hash))?,
            _script: script,
            command_hash: digest(&cfg.start_command)?,
            missing,
        })
    }

    fn verify(&self, sealed: &[u8], id: &str, dir: &Path) -> Result<Ticket> {
        let item = ticket(sealed)?;
        let data = dir.parent().and_then(Path::parent).ok_or(CHANGED)?;
        if item.id != id
            || item.pipe != ylmcl_suite_ipc::pipe_name(data).map_err(error)?
            || item.outer != self.outer
            || item.root != self.root
            || item.plugin != self.plugin
            || item.identities != self.identities
            || item.image != suite()?.1
            || item.suite != suite()?.0
            || optional(&self.plugin)?.as_deref() != Some(&source(sealed))
        {
            return Err("配对的目录、插件或服主套件已变化。请解除连接后重新核对。".into());
        }
        Ok(item)
    }

    pub fn authorize(&self, dir: &Path, id: &str, token: &str) -> Result<()> {
        let sealed = optional(&dir.join(RECORD))?.ok_or(CHANGED)?;
        if self.verify(&sealed, id, dir)?.token != token {
            return Err("未配对的插件。".into());
        }
        Ok(())
    }

    pub fn review(&self, dir: &Path, id: &str, python: Option<&Path>) -> Result<Value> {
        let saved = optional(&dir.join(RECORD))?;
        let mut conflict = None;
        if let Some(bytes) = saved.as_ref() {
            conflict = self.verify(bytes, id, dir).err();
        } else if optional(&self.plugin)?.is_some() {
            conflict =
                Some("已有同名插件。请先核对 plugins/ylmcl_bridge.py，YLMCL 不会覆盖它。".into());
        }
        let python_hash = python
            .map(|p| pin_python(p).and_then(|file| fingerprint(&file)))
            .transpose()?;
        let proof = digest(&(
            id,
            &self.identities,
            &self.config,
            self.missing,
            saved.as_deref().map(hash),
            &conflict,
            python,
            python_hash,
        ))?;
        Ok(
            json!({"proof":proof,"paired":saved.is_some(),"conflict":conflict,"outer":self.outer,
            "root":self.root,"plugin":self.plugin,"missingScript":self.missing,"python":python}),
        )
    }

    pub fn install(&self, data: &Path, dir: &Path, id: &str) -> Result<()> {
        let (suite, image) = suite()?;
        let mut random = [0u8; 32];
        getrandom::fill(&mut random).map_err(error)?;
        let t = Ticket {
            pipe: ylmcl_suite_ipc::pipe_name(data).map_err(error)?,
            id: id.to_owned(),
            token: hex::encode(random),
            suite: suite.clone(),
            image: image.clone(),
            outer: self.outer.clone(),
            root: self.root.clone(),
            plugin: self.plugin.clone(),
            identities: self.identities.clone(),
        };
        let sealed = user_secret::protect(&serde_json::to_vec(&t).map_err(error)?)?;
        let record = dir.join(RECORD);
        // A crash before the second publication leaves a revocable private
        // record. An existing file is never replaced, even on first install.
        publish_new(&record, &sealed)?;
        if let Err(e) = publish_new(&self.plugin, &source(&sealed)) {
            remove_owned(&record, &sealed)
                .map_err(|_| "插件未写入，配对记录尚未清理。请解除配对。")?;
            return Err(e);
        }
        Ok(())
    }
}
pub fn pin_python(path: &Path) -> Result<File> {
    if !path.is_absolute()
        || !path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("python.exe"))
    {
        return Err("请选择已安装 MCDReforged 的 Python 环境中的 python.exe。".into());
    }
    input(path, false)
}

/// Revocation also works when YAML or the external layout has changed.
pub fn revoke(dir: &Path, id: &str, root: &Path, expected: &str) -> Result<bool> {
    let record = dir.join(RECORD);
    let bytes = optional(&record)?.ok_or(CHANGED)?;
    if expected != hash(&bytes) {
        return Err(CHANGED.into());
    }
    let removed = (|| -> Result<()> {
        let item = ticket(&bytes)?;
        if item.id != id
            || item.root != root
            || root.parent() != Some(&item.outer)
            || item.plugin.parent().and_then(Path::parent) != Some(&item.outer)
            || item.plugin.file_name() != Some(PLUGIN.as_ref())
        {
            return Err(CHANGED.into());
        }
        let (_po, a) = registry::directory(&item.outer)?;
        let (_pr, b) = registry::directory(root)?;
        let (_pp, c) = registry::directory(item.plugin.parent().ok_or(CHANGED)?)?;
        if item.identities != [a, b, c] {
            return Err(CHANGED.into());
        }
        remove_owned(&item.plugin, &source(&bytes))
    })()
    .is_ok();
    remove_owned(&record, &bytes)?;
    Ok(removed)
}
