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
pub fn register(data: &Path, root: &Path) -> Result<Value, String> {
    let facts = super::inspect::inspect(root)?;
    if facts["managed"] != true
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
    let id = hex::encode(Sha256::digest(
        root.to_string_lossy().to_lowercase().as_bytes(),
    ));
    let mut all = instances(&data)?;
    if let Some(old) = all.as_array().unwrap().iter().find(|i| i["id"] == id) {
        return Ok(old.clone());
    }
    if all
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["root"].as_str())
        .any(|s| overlaps(&root, Path::new(s)))
    {
        return Err("目录与已有服务端重叠".into());
    }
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
