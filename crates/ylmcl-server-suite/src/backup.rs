use super::inspect::{filename, plain};
use serde_json::{json, Value};
use std::{fs, path::Path};

pub(crate) fn stage_verified(
    source: &Path,
    destination: &Path,
    relative: &Path,
    expected: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    let from = source.join(relative);
    let to = destination.join(relative);
    let mut actual = std::collections::BTreeMap::new();
    let key = relative.to_string_lossy().into_owned();
    if plain(&from)?.is_dir() {
        fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        actual.insert(key, "directory".into());
        copy_tree(source, destination, relative, &mut actual)?;
    } else {
        fs::create_dir_all(to.parent().ok_or("恢复路径无父目录")?).map_err(|e| e.to_string())?;
        let (hash, _) = ylmcl_storage::copy_hash::copy_verified_sha256(&from, &to, true)
            .map_err(|e| e.to_string())?;
        actual.insert(key, hash);
    }
    if &actual != expected {
        return Err(format!("备份校验失败：{}", relative.display()));
    }
    Ok(())
}

fn copy_tree(
    src: &Path,
    dst: &Path,
    rel: &Path,
    manifest: &mut std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    for entry in fs::read_dir(src.join(rel)).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "路径编码无法识别")?;
        if (rel.as_os_str().is_empty() && name == ".ylmcl-server.lease")
            || (name == "session.lock" && src.join(rel).join("level.dat").is_file())
        {
            continue;
        }
        if !filename(&name) {
            return Err(format!("无法归档文件名 {name}"));
        }
        let child = rel.join(name);
        let from = src.join(&child);
        let to = dst.join(&child);
        let meta = plain(&from)?;
        if meta.is_dir() {
            manifest.insert(
                child.to_string_lossy().into_owned(),
                String::from("directory"),
            );
            fs::create_dir(&to).map_err(|e| e.to_string())?;
            copy_tree(src, dst, &child, manifest)?;
        } else if meta.is_file() {
            let (hash, _) = ylmcl_storage::copy_hash::copy_verified_sha256(&from, &to, true)
                .map_err(|e| format!("{}：{e}", from.display()))?;
            manifest.insert(child.to_string_lossy().into_owned(), hash);
        } else {
            return Err(format!("无法归档特殊文件 {}", from.display()));
        }
    }
    Ok(())
}
pub fn backup(root: &Path, store: &Path) -> Result<Value, String> {
    snapshot(
        root,
        store,
        "manual",
        &mut crate::world_locks::acquire(root)?,
    )
}

enum Scope<'a> {
    Full(&'a mut crate::world_locks::Worlds),
    Config(&'a [std::path::PathBuf]),
}

pub(crate) fn snapshot(
    root: &Path,
    store: &Path,
    trigger: &str,
    guards: &mut crate::world_locks::Worlds,
) -> Result<Value, String> {
    capture_snapshot(root, store, trigger, Scope::Full(guards))
}

pub(crate) fn snapshot_config(
    root: &Path,
    store: &Path,
    files: &[std::path::PathBuf],
) -> Result<Value, String> {
    if files.is_empty() {
        return Ok(Value::Null);
    }
    capture_snapshot(root, store, "beforeConfigRollback", Scope::Config(files))
}

fn capture_snapshot(
    root: &Path,
    store: &Path,
    trigger: &str,
    mut scope: Scope<'_>,
) -> Result<Value, String> {
    fs::create_dir_all(store).map_err(|e| e.to_string())?;
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let store = store.canonicalize().map_err(|e| e.to_string())?;
    if store.starts_with(&root) || root.starts_with(&store) {
        return Err("备份位置必须独立于服务端目录".into());
    }
    let temp = tempfile::Builder::new()
        .prefix(".pending-")
        .tempdir_in(&store)
        .map_err(|e| e.to_string())?;
    let payload = temp.path().join("files");
    fs::create_dir(&payload).map_err(|e| e.to_string())?;
    let config = matches!(scope, Scope::Config(_));
    let (files, reused, cloned) = match &mut scope {
        Scope::Config(paths) => {
            super::snapshot_files::capture_files(&root, &payload, &store, paths)?
        }
        Scope::Full(guards) => super::snapshot_files::capture(&root, &payload, &store, guards)?,
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    // The suffix keeps these scoped points out of the newest *full*
    // snapshot lookup and full-snapshot deduplication parent selection.
    let suffix = if config { "-config" } else { "" };
    let id = format!("backup-{}{suffix}", now.as_nanos());
    let facts = crate::inspect::inspect(&root)?;
    let info = json!({"coreFile":facts["launchJar"],"id":id,"createdAt":now.as_secs(),"createdAtMs":now.as_millis(),
        "trigger":trigger,"format":if config{"config-v1"}else{"full-v1"},"hardlinkedFiles":reused,"clonedFiles":cloned,
        "count":files.values().filter(|v|v.as_str()!="directory").count(),
        "scope":if config{"仅包含本次配置恢复将替换的既有文件"}else{"服务端目录内的普通文件；外部数据库需单独备份"}});
    fs::write(
        temp.path().join("info.json"),
        serde_json::to_vec(&info).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::write(
        temp.path().join("manifest.json"),
        serde_json::to_vec(&json!({"info":info,"files":files})).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if let Scope::Full(guards) = scope {
        guards.validate(&root)?;
        crate::registry::require_working_root(&root, &facts)?;
    }
    fs::rename(temp.path(), store.join(id)).map_err(|e| e.to_string())?;
    Ok(info)
}
pub fn latest(store: &Path) -> Result<Value, String> {
    if !store.exists() {
        return Ok(Value::Null);
    }
    let mut latest = None;
    for entry in fs::read_dir(store).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if let Some(stamp) = name
            .to_str()
            .and_then(|s| s.strip_prefix("backup-"))
            .and_then(|s| s.parse::<u128>().ok())
        {
            if latest.as_ref().is_none_or(|(old, _)| stamp > *old) {
                latest = Some((stamp, entry.path()));
            }
        }
    }
    match latest {
        Some((_, dir)) => super::service::read_optional(&dir.join("info.json")),
        None => Ok(Value::Null),
    }
}
pub fn list(store: &Path) -> Result<Value, String> {
    if !store.exists() {
        return Ok(json!([]));
    }
    let mut all = Vec::new();
    for entry in fs::read_dir(store).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if !path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .starts_with("backup-")
        {
            continue;
        }
        let v: Value =
            serde_json::from_slice(&fs::read(path.join("info.json")).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        all.push(v)
    }
    all.sort_by_key(|v| std::cmp::Reverse(v["id"].as_str().unwrap_or("").to_owned()));
    Ok(Value::Array(all))
}
pub fn restore(
    store: &Path,
    id: &str,
    dest: &Path,
    clone_port: Option<u16>,
) -> Result<Value, String> {
    if !filename(id) || !id.starts_with("backup-") || dest.exists() {
        return Err("请选择有效备份和一个尚不存在的新目录".into());
    }
    let src = store.join(id);
    plain(&src)?;
    let parent = dest
        .parent()
        .ok_or("目标需要父目录")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if parent.starts_with(store.canonicalize().map_err(|e| e.to_string())?) {
        return Err("恢复目标不可位于备份目录内".into());
    }
    let m = crate::inventory::manifest_at(&src, id)?;
    if clone_port.is_some()
        && (id.ends_with("-config") || !matches!(m.info["format"].as_str(), None | Some("full-v1")))
    {
        return Err("这不是整服备份，不能建立测试服。可单独提取文件。".into());
    }
    let tmp = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
    let mut files = Default::default();
    let source = src.join("files");
    plain(&source)?;
    copy_tree(&source, tmp.path(), Path::new(""), &mut files)?;
    if files != m.files {
        return Err("备份校验失败，未发布恢复副本".into());
    }
    if let Some(port) = clone_port {
        let p = tmp.path().join("server.properties");
        let mut props = super::inspect::properties(tmp.path())?;
        props.push_str(&format!(
            "\n\nserver-ip=127.0.0.1\nserver-port={port}\nenable-rcon=false\nenable-query=false\n"
        ));
        fs::write(p, props).map_err(|e| e.to_string())?;
    }
    fs::rename(tmp.path(), dest).map_err(|e| e.to_string())?;
    Ok(json!({"root":dest,"backupId":id}))
}
