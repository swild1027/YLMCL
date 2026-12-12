use serde_json::{json, Value};
use std::{fs, io::Read, path::Path};
pub fn describe(path: &Path) -> Result<Value, String> {
    describe_for(path, true)
}
pub(crate) fn describe_for(path: &Path, allow_paper_descriptor: bool) -> Result<Value, String> {
    if !super::inspect::plain(path)?.is_file() {
        return Err("插件需要普通 JAR 文件".into());
    }
    let mut arc = zip::ZipArchive::new(std::io::BufReader::with_capacity(
        64 * 1024,
        fs::File::open(path).map_err(|e| e.to_string())?,
    ))
    .map_err(|e| e.to_string())?;
    for meta in ["paper-plugin.yml", "plugin.yml"] {
        if !allow_paper_descriptor && meta == "paper-plugin.yml" {
            continue;
        }
        let mut entry = match arc.by_name(meta) {
            Ok(e) => e,
            Err(zip::result::ZipError::FileNotFound) => continue,
            Err(e) => return Err(e.to_string()),
        };
        let mut text = String::new();
        entry
            .by_ref()
            .take(131073)
            .read_to_string(&mut text)
            .map_err(|e| e.to_string())?;
        if text.len() > 131072 {
            return Err("插件描述过大".into());
        }
        let info: Value = serde_yaml_ng::from_str(&text).map_err(|e| e.to_string())?;
        let name = info["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("插件描述缺少名称")?;
        let mut deps = Vec::new();
        if let Some(items) = info["depend"].as_array() {
            deps.extend(items.iter().filter_map(Value::as_str))
        }
        for side in ["bootstrap", "server"] {
            if let Some(items) = info["dependencies"][side].as_object() {
                deps.extend(
                    items
                        .iter()
                        .filter(|(_, v)| v["required"] != false)
                        .map(|(k, _)| k.as_str()),
                )
            }
        }
        deps.sort();
        deps.dedup();
        let commands = info["commands"]
            .as_object()
            .map(|v| v.keys().collect::<Vec<_>>())
            .unwrap_or_default();
        return Ok(
            json!({"description":info["description"].as_str(),"authors":info["authors"].as_array().into_iter().flatten().filter_map(Value::as_str).chain(info["author"].as_str()).collect::<Vec<_>>(),"name":name,"version":info["version"].as_str().map(str::to_owned).or_else(||info["version"].as_number().map(ToString::to_string)),"file":path.file_name().unwrap_or_default().to_string_lossy(),"depends":deps,"commands":commands,"enabledOnDisk":true}),
        );
    }
    Err("JAR 未包含 Paper 或 Bukkit 插件描述".into())
}
pub fn list(root: &Path) -> Result<Value, String> {
    scan(root, false)
}
pub(crate) fn scan(root: &Path, include_disabled: bool) -> Result<Value, String> {
    scan_with_index(root, include_disabled, None)
}
pub(crate) fn scan_with_index(
    root: &Path,
    include_disabled: bool,
    index: Option<&ylmcl_storage::jar_index::JarIndex>,
) -> Result<Value, String> {
    let dir = root.join("plugins");
    if !dir.exists() {
        return Ok(json!([]));
    }
    super::inspect::plain(&dir)?;
    let mut items = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let enabled = file.to_ascii_lowercase().ends_with(".jar");
        if !enabled && !(include_disabled && file.ends_with(".jar.disabled")) {
            continue;
        }
        let mut row = match index {
            Some(i) => i.describe(&path, "server-plugin-v1", |_| true, || describe(&path)),
            None => describe(&path),
        }
        .unwrap_or_else(|e| json!({"name":file,"file":file,"error":e}));
        row["enabledOnDisk"] = json!(enabled);
        row["type"] = json!("plugin");
        items.push(row);
    }
    items.sort_by(|a, b| a["file"].as_str().cmp(&b["file"].as_str()));
    Ok(Value::Array(items))
}
