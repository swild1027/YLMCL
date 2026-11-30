use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn instances(data: &Path) -> Result<Value, String> {
    match fs::read(data.join("instances.json")) {
        Ok(b) => serde_json::from_slice::<Vec<Value>>(&b)
            .map(Value::Array)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!([])),
        Err(e) => Err(e.to_string()),
    }
}
fn path_id(root: &Path) -> String {
    hex::encode(Sha256::digest(
        root.to_string_lossy().to_lowercase().as_bytes(),
    ))
}
#[cfg(windows)]
fn directory(root: &Path) -> Result<(fs::File, String), String> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };
    super::inspect::plain(root)?;
    let file = fs::File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(3)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(root)
        .map_err(|e| e.to_string())?;
    // Keeping this non-delete-sharing handle pins the directory through the operation.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    if info.nFileIndexHigh == 0 && info.nFileIndexLow == 0 {
        return Err("此文件系统未提供可核对的目录编号".into());
    }
    Ok((
        file,
        format!(
            "{:08x}-{:08x}{:08x}",
            info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow
        ),
    ))
}
#[cfg(unix)]
fn directory(root: &Path) -> Result<(fs::File, String), String> {
    use std::os::unix::fs::MetadataExt;
    super::inspect::plain(root)?;
    let file = fs::File::open(root).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    Ok((file, format!("{}-{}", meta.dev(), meta.ino())))
}
fn binding(data: &Path, id: &str) -> PathBuf {
    data.join("servers").join(id).join("directory-id.json")
}
fn id_for_identity(data: &Path, root: &Path, identity: &str) -> Result<String, String> {
    let old_id = path_id(root);
    let stamp = super::service::read_optional(&binding(data, &old_id))?;
    if stamp.is_null() || stamp == identity {
        return Ok(old_id);
    }
    Ok(hex::encode(Sha256::digest(format!("{old_id}/{identity}"))))
}
pub(crate) fn id_for_root(data: &Path, root: &Path) -> Result<String, String> {
    let (_file, id) = directory(root)?;
    id_for_identity(data, root, &id)
}
pub(crate) fn guard(data: &Path, id: &str, root: &Path) -> Result<fs::File, String> {
    let (file, identity) = directory(root)?;
    let path = binding(data, id);
    let mut stamp = super::service::read_optional(&path)?;
    if stamp.is_null() {
        let _lease = ylmcl_storage::FileLease::acquire_exclusive(&path.with_extension("lease"))
            .map_err(|e| e.to_string())?;
        stamp = super::service::read_optional(&path)?;
        if stamp.is_null() {
            super::service::store(&path, &json!(identity))?;
            return Ok(file);
        }
    }
    if stamp != identity {
        return Err("此路径已换成另一个目录。可继续查看旧备份，重新接入前请解除旧登记。".into());
    }
    Ok(file)
}
pub fn register(data: &Path, root: &Path) -> Result<Value, String> {
    let (_guard, identity) = directory(root)?;
    let facts = super::inspect::inspect(root)?;
    if facts["managed"] != true
        && facts["hasProperties"] != true
        && ["jars", "scripts", "worlds"]
            .iter()
            .all(|k| facts[k].as_array().is_none_or(Vec::is_empty))
    {
        return Err("目录中未识别到服务端、启动脚本或世界".into());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let data = data.canonicalize().map_err(|e| e.to_string())?;
    if overlaps(&root, &data) {
        return Err("服务端目录与管理数据目录必须分开".into());
    }
    let id = id_for_identity(&data, &root, &identity)?;
    let mut all = instances(&data)?;
    if let Some(old) = all.as_array().unwrap().iter().find(|i| i["id"] == id) {
        guard(&data, &id, &root)?;
        return Ok(old.clone());
    }
    if all
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["root"].as_str())
        .any(|s| overlaps(&root, Path::new(s)))
    {
        return Err("目录与已有服务端重叠；若目录已替换，请先解除旧登记".into());
    }
    guard(&data, &id, &root)?;
    let row = json!({"id":id,"name":facts["name"],"kind":facts["kind"],"root":root});
    all.as_array_mut().unwrap().push(row.clone());
    persist(&data, &all)?;
    Ok(row)
}
pub fn detach(data: &Path, id: &str) -> Result<Value, String> {
    let mut all = instances(data)?;
    all.as_array_mut().unwrap().retain(|r| r["id"] != id);
    persist(data, &all)?;
    Ok(Value::Null)
}
fn persist(data: &Path, all: &Value) -> Result<(), String> {
    let mut tmp = tempfile::NamedTempFile::new_in(data).map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut tmp, all).map_err(|e| e.to_string())?;
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    tmp.persist(data.join("instances.json"))
        .map_err(|e| e.to_string())?;
    Ok(())
}
pub fn resolve(data: &Path, id: &str) -> Result<PathBuf, String> {
    instances(data)?
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .and_then(|r| r["root"].as_str())
        .map(PathBuf::from)
        .ok_or("找不到已接入的服务器".into())
}

pub fn new_destination(data: &Path, raw: &Path) -> Result<PathBuf, String> {
    let name = raw
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| super::inspect::filename(s))
        .ok_or("新目录名称无效")?;
    match fs::symlink_metadata(raw) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Ok(_) => return Err("目标目录已存在".into()),
        Err(e) => return Err(e.to_string()),
    }
    let dest = raw
        .parent()
        .ok_or("目标需要父目录")?
        .canonicalize()
        .map_err(|e| e.to_string())?
        .join(name);
    let data = data.canonicalize().map_err(|e| e.to_string())?;
    if overlaps(&dest, &data)
        || instances(&data)?
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["root"].as_str())
            .any(|s| overlaps(&dest, Path::new(s)))
    {
        return Err("新目录与管理数据或现有服务端重叠".into());
    }
    Ok(dest)
}
fn overlaps(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    let (a, b) = (
        PathBuf::from(a.to_string_lossy().to_lowercase()),
        PathBuf::from(b.to_string_lossy().to_lowercase()),
    );
    a.starts_with(&b) || b.starts_with(&a)
}

#[cfg(test)]
mod tests {
    #[test]
    fn replacing_a_directory_preserves_the_archive_and_requires_a_new_registration() {
        let scratch = tempfile::tempdir().unwrap();
        let data = scratch.path().join("manager");
        let root = scratch.path().join("river");
        std::fs::create_dir(&data).unwrap();
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("server.properties"), "motd=old").unwrap();
        let old = super::register(&data, &root).unwrap();
        let id = old["id"].as_str().unwrap();
        std::fs::rename(&root, scratch.path().join("retired")).unwrap();
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("server.properties"), "motd=new").unwrap();
        assert!(super::guard(&data, id, &root).is_err());
        assert!(super::register(&data, &root).is_err());
        super::detach(&data, id).unwrap();
        let new = super::register(&data, &root).unwrap();
        assert_ne!(new["id"], old["id"]);
    }
}
