use ring::signature::{UnparsedPublicKey, ED25519};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
const FILES: [&str; 4] = [
    "ylmcl-server-suite.exe",
    "index.html",
    "console.css",
    "console.js",
];
fn base(data: &Path) -> PathBuf {
    data.join("server-suite/program")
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
    if !FILES.contains(&name) {
        return Err("未知套件文件".into());
    }
    let bytes = fs::read(dir.join("release.json")).map_err(|e| e.to_string())?;
    let sig = fs::read(dir.join("release.sig")).map_err(|e| e.to_string())?;
    let v = manifest(&bytes, &sig)?;
    let size = v["files"][name]["size"].as_u64().unwrap();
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
pub fn install(data: &Path, package: &Path) -> Result<String, String> {
    let dir = base(data);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(fs::File::open(package).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir_in(&dir).map_err(|e| e.to_string())?;
    if archive.len() != 6 {
        return Err("套件文件数量错误".into());
    }
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.into_owned();
        let limit = if FILES.contains(&name.as_str()) {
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
    for name in FILES {
        asset(tmp.path(), name)?;
    }
    let bytes = fs::read(tmp.path().join("release.json")).map_err(|e| e.to_string())?;
    let id = hex::encode(Sha256::digest(&bytes));
    if current(data).is_ok_and(|p| p.file_name().and_then(|s| s.to_str()) != Some(id.as_str())) {
        ensure_offline(data)?;
    }
    let target = dir.join(&id);
    if target.exists() {
        for name in FILES {
            asset(&target, name)?;
        }
    } else {
        fs::rename(tmp.path(), target).map_err(|e| e.to_string())?;
    }
    let mut ptr = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
    ptr.write_all(id.as_bytes())
        .and_then(|_| ptr.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    ptr.persist(dir.join("current"))
        .map_err(|e| e.to_string())?;
    Ok(id)
}

pub fn ensure_offline(data: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let pipe = ylmcl_suite_ipc::pipe_name(&data.join("server-suite/data"))
            .map_err(|e| e.to_string())?;
        match fs::OpenOptions::new().read(true).write(true).open(pipe) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => {
                return Err("请先停服、取消待执行计划，再退出控制台约一分钟后更换或停用套件".into())
            }
        }
    }
    Ok(())
}
pub fn deactivate(data: &Path) -> Result<(), String> {
    ensure_offline(data)?;
    fs::remove_file(base(data).join("current")).map_err(|e| e.to_string())
}
