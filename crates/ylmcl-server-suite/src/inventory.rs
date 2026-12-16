use crate::{
    backup, duty, inspect, notebook, rollback,
    service::{field, now, read_optional, store},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
pub(crate) struct Manifest {
    pub(crate) info: Value,
    pub(crate) files: BTreeMap<String, String>,
}
fn manifest(dir: &Path, id: &str) -> Result<(PathBuf, Manifest), String> {
    let base = notebook::snapshot(dir, id)?;
    let manifest = manifest_at(&base, id)?;
    let files = base.join("files");
    inspect::plain(&files)?;
    Ok((files, manifest))
}
pub(crate) fn manifest_at(base: &Path, id: &str) -> Result<Manifest, String> {
    let index = base.join("manifest.json");
    inspect::plain(&index)?;
    let mut manifest: Manifest = serde_json::from_reader(io::BufReader::new(
        fs::File::open(index).map_err(|e| e.to_string())?,
    ))
    .map_err(|e| e.to_string())?;
    if manifest.info["id"] != id {
        return Err("备份清单身份不一致".into());
    }
    manifest.files = normalized_files(manifest.files)?;
    Ok(manifest)
}

fn validate_digest(digest: &str) -> Result<(), String> {
    if digest != "directory"
        && (digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("文件清单含无效校验值".into());
    }
    Ok(())
}

fn already_normalized(files: &BTreeMap<String, String>) -> Result<bool, String> {
    for (path, digest) in files {
        validate_digest(digest)?;
        let parts = rollback::components(Path::new(path))?;
        if !parts.into_iter().eq(path.split(std::path::MAIN_SEPARATOR)) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn normalized_files(files: BTreeMap<String, String>) -> Result<BTreeMap<String, String>, String> {
    // Manifests produced by this runtime already use native separators.
    // Rescanning a clean inventory must still validate it, but listing a page
    // doesn't need to allocate and sort a second set of keys.
    if already_normalized(&files)? {
        return Ok(files);
    }
    // Retain existing compatibility and collision checks for legacy spellings.
    let mut normalized = BTreeMap::new();
    for (path, digest) in files {
        validate_digest(&digest)?;
        let name: PathBuf = rollback::components(Path::new(&path))?.iter().collect();
        if normalized
            .insert(name.to_string_lossy().into_owned(), digest)
            .is_some()
        {
            return Err("备份清单含重复路径".into());
        }
    }
    Ok(normalized)
}
fn member(dir: &Path, req: &Value) -> Result<(PathBuf, String), String> {
    let (root, manifest) = manifest(dir, field(req, "backupId")?)?;
    let relative: PathBuf = rollback::components(Path::new(field(req, "file")?))?
        .iter()
        .collect();
    let hash = manifest
        .files
        .get(relative.to_string_lossy().as_ref())
        .filter(|h| *h != "directory")
        .ok_or("这份备份没有登记所选文件")?;
    if !rollback::item(&root, &relative)?.is_some_and(|m| m.is_file()) {
        return Err("备份文件已缺失".into());
    }
    Ok((root.join(relative), hash.clone()))
}
pub(crate) fn preview_file(dir: &Path, req: &Value) -> Result<Value, String> {
    use std::io::Read;
    let (source, hash) = member(dir, req)?;
    let mut bytes = Vec::new();
    fs::File::open(source)
        .map_err(|e| e.to_string())?
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 65536 || bytes.contains(&0) {
        return Err("只预览不超过 64 KiB 的文本；仍可另存文件。".into());
    }
    if hex::encode(Sha256::digest(&bytes)) != hash {
        return Err("文件与备份指纹不符，未显示内容".into());
    }
    Ok(json!(
        String::from_utf8(bytes).map_err(|_| "不是 UTF-8 文本，仍可另存文件。")?
    ))
}
/// Publish only the selected, verified snapshot member; never overwrite an existing file.
pub(crate) fn save_file(dir: &Path, req: &Value, destination: &Path) -> Result<Value, String> {
    let (source, hash) = member(dir, req)?;
    let parent = destination.parent().ok_or("缺少目标目录")?;
    let temp = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
    let staged = temp.path().join("copy");
    // This copy is independent of the snapshot and is published only after verification.
    fs::copy(source, &staged).map_err(|e| e.to_string())?;
    if digest(&staged)?.0 != hash {
        return Err("文件与这份备份的指纹不符，未导出".into());
    }
    ylmcl_storage::atomic::publish_new_path(
        tempfile::TempPath::try_from_path(staged).map_err(|e| e.to_string())?,
        destination,
    )
    .map_err(|e| e.to_string())?;
    Ok(json!({"destination":destination,"sha256":hash}))
}

fn category(path: &Path, worlds: &BTreeSet<&str>, core_file: Option<&str>) -> &'static str {
    let mut names = path.iter().filter_map(|p| p.to_str());
    let first = names.next().unwrap_or_default();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if worlds.contains(first) {
        return "world";
    }
    if crate::worldpoints::is_beconomy_ledger(path.iter().map(|part| part.to_str().unwrap_or(""))) {
        return "pluginData";
    }
    match first {
        "plugins" | "mods" if names.clone().count() == 1 && (ext == "jar" || ext == "disabled") => {
            "plugin"
        }
        "plugins"
            if matches!(
                ext.as_str(),
                "yml" | "yaml" | "toml" | "properties" | "conf" | "json"
            ) && (path
                .file_stem()
                .is_some_and(|n| n.eq_ignore_ascii_case("config"))
                || path
                    .iter()
                    .skip(2)
                    .any(|part| part == "config" || part == "configs")) =>
        {
            "config"
        }
        "plugins" => "pluginData",
        "libraries" | "versions" | ".fabric" | "cache" => "core",
        "config" | "defaultconfigs" | "server.properties" | "bukkit.yml" | "spigot.yml"
        | "paper.yml" | "ops.json" | "whitelist.json" => "config",
        _ if names.next().is_none()
            && (core_file == Some(first) || matches!(ext.as_str(), "cmd" | "bat" | "sh")) =>
        {
            "core"
        }
        _ => "other",
    }
}
fn material_dir(dir: &Path, id: &str) -> PathBuf {
    dir.join("backup-notes").join(id)
}
fn materials(dir: &Path) -> Result<Vec<Value>, String> {
    let mut result = Vec::new();
    let entries = dir.join("materials");
    if entries.exists() {
        for entry in fs::read_dir(entries).map_err(|e| e.to_string())? {
            let p = entry.map_err(|e| e.to_string())?.path();
            if p.extension().is_some_and(|ext| ext == "json") {
                result.push(read_optional(&p)?);
            }
        }
    }
    result.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(result)
}
pub(crate) fn page(dir: &Path, req: &Value) -> Result<Value, String> {
    let id = field(req, "backupId")?;
    let (_, m) = manifest(dir, id)?;
    let worlds: BTreeSet<_> = m
        .files
        .keys()
        .filter_map(|p| {
            let p = Path::new(p);
            (p.file_name()?.to_str()? == "level.dat")
                .then(|| p.parent()?.to_str())
                .flatten()
        })
        .collect();
    let filter = req["category"].as_str().unwrap_or("");
    let query = req["query"]
        .as_str()
        .unwrap_or("")
        .trim()
        .replace('\\', "/")
        .to_lowercase();
    let offset = req["offset"].as_u64().unwrap_or(0) as usize;
    let mut counts = BTreeMap::<&str, usize>::new();
    let mut rows = Vec::new();
    let mut total = 0;
    for (name, hash) in &m.files {
        if hash == "directory" {
            continue;
        }
        let kind = category(Path::new(name), &worlds, m.info["coreFile"].as_str());
        *counts.entry(kind).or_default() += 1;
        if (!filter.is_empty() && filter != kind)
            || (!query.is_empty() && !name.replace('\\', "/").to_lowercase().contains(&query))
        {
            continue;
        }
        if total >= offset && rows.len() < 64 {
            rows.push(json!({"path":name,"category":kind,"sha256":hash}));
        }
        total += 1;
    }
    let notes = material_dir(dir, id);
    let external = materials(&notes)?;
    let mut checked = read_optional(&notes.join("verified.json"))?;
    if !checked.is_null() && checked["materialsToken"] != material_token(&external)? {
        checked = Value::Null;
    }
    Ok(
        json!({"backupId":id,"counts":counts,"rows":rows,"total":total,"next":(offset.saturating_add(rows.len())<total).then_some(offset.saturating_add(rows.len())),
        "external":external,"checked":checked}),
    )
}
fn material_token(rows: &[Value]) -> Result<String, String> {
    Ok(hex::encode(Sha256::digest(
        serde_json::to_vec(rows).map_err(|e| e.to_string())?,
    )))
}
fn digest(path: &Path) -> Result<(String, u64), String> {
    let mut hash = Sha256::new();
    let n = io::copy(
        &mut fs::File::open(path).map_err(|e| e.to_string())?,
        &mut hash,
    )
    .map_err(|e| e.to_string())?;
    Ok((hex::encode(hash.finalize()), n))
}
fn payload(notes: &Path, digest: &str) -> Result<PathBuf, String> {
    if digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("材料指纹无效".into());
    }
    Ok(notes.join("payload").join(digest))
}
fn extra(root: &Path, relative: &Path, m: &Manifest, report: &mut Check) -> Result<(), String> {
    for entry in fs::read_dir(root.join(relative)).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let rel = relative.join(entry.file_name());
        let name = rel.to_str().ok_or("备份文件名无效")?;
        if !m.files.contains_key(name) {
            report.issue(name, "unlisted");
            continue;
        }
        if inspect::plain(&entry.path()).is_ok_and(|m| m.is_dir()) {
            extra(root, &rel, m, report)?;
        }
    }
    Ok(())
}
#[derive(Default)]
struct Check {
    bytes: u64,
    files: usize,
    issues: usize,
    examples: Vec<Value>,
}
impl Check {
    fn issue(&mut self, name: &str, reason: &str) {
        self.issues += 1;
        if self.examples.len() < 64 {
            self.examples.push(json!({"path":name,"reason":reason}));
        }
    }
}
pub(crate) fn verify(dir: &Path, req: &Value) -> Result<Value, String> {
    let id = field(req, "backupId")?;
    let (root, m) = manifest(dir, id)?;
    let notes = material_dir(dir, id);
    fs::create_dir_all(&notes).map_err(|e| e.to_string())?;
    let _lease = ylmcl_storage::FileLease::try_acquire(&notes.join("check.lease"), false)
        .map_err(|e| e.to_string())?
        .ok_or("这份备份正在核对或更新材料")?;
    let mut report = Check::default();
    for (name, expected) in &m.files {
        match rollback::item(&root, Path::new(name)) {
            Ok(Some(meta)) if meta.is_dir() && expected == "directory" => (),
            Ok(Some(meta)) if meta.is_file() && expected != "directory" => {
                match digest(&root.join(name)) {
                    Ok((actual, n)) => {
                        report.bytes += n;
                        report.files += 1;
                        if &actual != expected {
                            report.issue(name, "changed");
                        }
                    }
                    Err(_) => report.issue(name, "unreadable"),
                }
            }
            Ok(None) => report.issue(name, "missing"),
            _ => report.issue(name, "unreadable"),
        }
    }
    extra(&root, Path::new(""), &m, &mut report)?;
    let mut retained = 0;
    let external = materials(&notes)?;
    for material in &external {
        if material["state"] == "held" {
            let expected = field(material, "sha256")?;
            match digest(&payload(&notes, expected)?) {
                Ok((actual, n)) if actual == expected => {
                    report.bytes += n;
                    retained += 1
                }
                _ => report.issue(field(material, "label")?, "external_changed"),
            }
        }
    }
    let value = json!({"materialsToken":material_token(&external)?,"backupId":id,"observedAt":now(),"checkedFiles":report.files,"readBytes":report.bytes,
        "heldExternal":retained,"issueCount":report.issues,"issues":report.examples});
    store(&notes.join("verified.json"), &value)?;
    Ok(value)
}
pub(crate) fn add_material(dir: &Path, req: &Value) -> Result<Value, String> {
    let id = field(req, "backupId")?;
    notebook::snapshot(dir, id)?;
    let notes = material_dir(dir, id);
    let entries = notes.join("materials");
    fs::create_dir_all(&entries).map_err(|e| e.to_string())?;
    let _lease = ylmcl_storage::FileLease::try_acquire(&notes.join("check.lease"), false)
        .map_err(|e| e.to_string())?
        .ok_or("这份备份正在核对材料")?;
    let key = duty::key(
        req["materialId"]
            .as_str()
            .unwrap_or(field(req, "requestId")?),
    )?;
    let file = entries.join(format!("{key}.json"));
    let previous = read_optional(&file)?;
    if req["materialId"].is_string()
        && (previous.is_null() || previous["revision"] != req["revision"])
    {
        return Err("材料记录已改变".into());
    }
    let state = field(req, "state")?;
    let mut row = json!({"id":key,"label":notebook::text(req,"label",140)?,"state":state,"time":now(),"revision":previous["revision"].as_u64().unwrap_or(0)+1});
    match state {
        "held" => {
            let src = Path::new(field(req, "path")?);
            if !src.is_absolute() || !inspect::plain(src)?.is_file() {
                return Err("请选择已导出的普通文件".into());
            }
            let folder = notes.join("payload");
            fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            let mut staged = tempfile::NamedTempFile::new_in(&folder).map_err(|e| e.to_string())?;
            io::copy(
                &mut fs::File::open(src).map_err(|e| e.to_string())?,
                &mut staged,
            )
            .map_err(|e| e.to_string())?;
            staged.as_file().sync_all().map_err(|e| e.to_string())?;
            let (hash, bytes) = digest(staged.path())?;
            let dest = payload(&notes, &hash)?;
            if dest.exists() {
                if digest(&dest)?.0 != hash {
                    return Err("之前留存的同指纹材料已损坏".into());
                }
            } else {
                ylmcl_storage::atomic::publish_new_file(staged, dest).map_err(|e| e.to_string())?;
            }
            row["sha256"] = json!(hash);
            row["bytes"] = json!(bytes);
            row["filename"] = json!(src
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| inspect::filename(s))
                .unwrap_or("export.bin"));
        }
        "source" => row["source"] = json!(notebook::text(req, "source", 500)?),
        "missing" | "unknown" => (),
        _ => return Err("材料状态无效".into()),
    }
    store(&file, &row)?;
    Ok(row)
}
pub(crate) fn export(dir: &Path, req: &Value, dest: &Path) -> Result<Value, String> {
    let id = field(req, "backupId")?;
    notebook::snapshot(dir, id)?;
    let notes = material_dir(dir, id);
    fs::create_dir_all(&notes).map_err(|e| e.to_string())?;
    let _lease = ylmcl_storage::FileLease::try_acquire(&notes.join("check.lease"), false)
        .map_err(|e| e.to_string())?
        .ok_or("这份备份正在核对材料")?;
    let tmp = tempfile::tempdir_in(dest.parent().ok_or("需要新的导出目录")?)
        .map_err(|e| e.to_string())?;
    backup::restore(&dir.join("backups"), id, &tmp.path().join("server"), None)?;
    let rows = materials(&notes)?;
    let mut summary=format!("来源备份 {id}\nserver 为已按清单校验的服务端文件。\n外部数据与地图是否处于同一时刻需由服主核对。\n");
    for row in &rows {
        let label = field(row, "label")?;
        let state = field(row, "state")?;
        if state == "held" {
            let hash = field(row, "sha256")?;
            let name = field(row, "filename")?;
            if !inspect::filename(name) {
                return Err("材料文件名无效".into());
            }
            let folder = tmp
                .path()
                .join("external")
                .join(duty::key(field(row, "id")?)?);
            fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            let out = folder.join(name);
            fs::copy(payload(&notes, hash)?, &out).map_err(|e| e.to_string())?;
            if digest(&out)?.0 != hash {
                return Err(format!("外部材料损坏：{label}"));
            }
        }
        let caption = match state {
            "held" => "已随附",
            "source" => "只有来源",
            "missing" => "还缺",
            _ => "未核对",
        };
        summary.push_str(&format!(
            "{label}　{caption}　{}\n",
            row["source"].as_str().unwrap_or("")
        ));
    }
    fs::copy(
        dir.join("backups").join(id).join("manifest.json"),
        tmp.path().join("manifest.json"),
    )
    .map_err(|e| e.to_string())?;
    store(&tmp.path().join("external.json"), &json!(rows))?;
    fs::write(tmp.path().join("恢复说明.txt"), summary).map_err(|e| e.to_string())?;
    fs::rename(tmp.path(), dest).map_err(|e| e.to_string())?;
    Ok(json!({"backupId":id,"destination":dest,"external":rows.len()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_files_external_bytes_and_independent_export_follow_the_selected_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("server");
        let dir = tmp.path().join("manager");
        fs::create_dir_all(source.join("plugins/Village/userdata")).unwrap();
        fs::write(source.join("server.properties"), b"motd=test\n").unwrap();
        fs::write(
            source.join("plugins/Village/userdata/a.yml"),
            b"balance: 37",
        )
        .unwrap();
        let snapshot = backup::backup(&source, &dir.join("backups")).unwrap();
        let req = json!({"backupId":snapshot["id"]});
        assert_eq!(page(&dir, &req).unwrap()["counts"]["pluginData"], 1);
        let held = tmp.path().join("economy.sql");
        fs::write(&held, b"export day one").unwrap();
        let mut material = json!({"requestId":"aa","backupId":snapshot["id"],"label":"经济数据库","state":"held","path":held});
        let first = add_material(&dir, &material).unwrap();
        assert_eq!(verify(&dir, &req).unwrap()["issueCount"], 0);
        fs::write(&held, b"export day two").unwrap();
        let dest = tmp.path().join("transfer");
        export(&dir, &req, &dest).unwrap();
        assert_eq!(
            fs::read(dest.join("external/aa/economy.sql")).unwrap(),
            b"export day one"
        );
        material["requestId"] = json!("ab");
        material["label"] = json!("失效来源");
        material["state"] = json!("source");
        material["source"] = json!("作者的旧地址");
        add_material(&dir, &material).unwrap();
        assert!(page(&dir, &req).unwrap()["checked"].is_null());
        let vault = dir.join("backups").join(snapshot["id"].as_str().unwrap());
        fs::remove_file(vault.join("files/server.properties")).unwrap();
        let notes = material_dir(&dir, snapshot["id"].as_str().unwrap());
        fs::write(
            payload(&notes, first["sha256"].as_str().unwrap()).unwrap(),
            b"bad",
        )
        .unwrap();
        let report = verify(&dir, &req).unwrap();
        assert_eq!(report["issueCount"], 2);
        assert!(report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["reason"] == "missing"));
        assert!(report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["reason"] == "external_changed"));
        let refused = tmp.path().join("refused");
        assert!(export(&dir, &req, &refused).is_err());
        assert!(!refused.exists());
    }
    #[test]
    fn isolated_file_export_never_overwrites_or_publishes_changed_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("server");
        let dir = temp.path().join("manager");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("server.properties"), "motd=before").unwrap();
        let backup = backup::backup(&source, &dir.join("backups")).unwrap();
        let req = json!({"backupId":backup["id"],"file":"server.properties"});
        assert_eq!(preview_file(&dir, &req).unwrap(), "motd=before");
        fs::write(source.join("server.properties"), "motd=after").unwrap();
        let out = temp.path().join("copy.properties");
        save_file(&dir, &req, &out).unwrap();
        assert_eq!(fs::read_to_string(&out).unwrap(), "motd=before");
        fs::write(&out, "user copy").unwrap();
        assert!(save_file(&dir, &req, &out).is_err());
        assert_eq!(fs::read_to_string(out).unwrap(), "user copy");
        let bad = json!({"backupId":backup["id"],"file":"../server.properties"});
        assert!(preview_file(&dir, &bad).is_err());
        let member = dir
            .join("backups")
            .join(backup["id"].as_str().unwrap())
            .join("files/server.properties");
        fs::write(member, "changed bytes").unwrap();
        let refused = temp.path().join("refused");
        assert!(save_file(&dir, &req, &refused).is_err());
        assert!(preview_file(&dir, &req).is_err());
        assert!(!refused.exists());
        assert_eq!(
            fs::read_to_string(source.join("server.properties")).unwrap(),
            "motd=after"
        );
    }
    #[test]
    fn manifest_names_are_scoped_before_opening_any_payload() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("backup-1");
        fs::create_dir(&folder).unwrap();
        fs::write(
            folder.join("manifest.json"),
            json!({"info":{"id":"backup-1"},"files":{"../outside":"directory"}}).to_string(),
        )
        .unwrap();
        assert!(manifest_at(&folder, "backup-1").is_err());
    }

    #[test]
    fn canonical_manifest_keeps_the_existing_keys() {
        let name = format!("world{}level.dat", std::path::MAIN_SEPARATOR);
        let files = BTreeMap::from([(name.clone(), "a".repeat(64))]);
        let key_bytes = files.first_key_value().unwrap().0.as_ptr();
        let files = normalized_files(files).unwrap();
        assert_eq!(files.first_key_value().unwrap().0.as_ptr(), key_bytes);
        assert_eq!(files.get(&name).unwrap(), &"a".repeat(64));
    }

    #[test]
    fn aliases_still_normalize_and_collide_and_digests_are_still_checked() {
        let canonical = format!("mods{}example.jar", std::path::MAIN_SEPARATOR);
        let legacy = "mods//example.jar".to_owned();
        let digest = "b".repeat(64);
        let files = normalized_files(BTreeMap::from([(legacy.clone(), digest.clone())])).unwrap();
        assert_eq!(files, BTreeMap::from([(canonical.clone(), digest.clone())]));
        assert_eq!(
            normalized_files(BTreeMap::from([
                (canonical.clone(), digest.clone()),
                (legacy, digest),
            ]))
            .unwrap_err(),
            "备份清单含重复路径",
        );
        assert!(normalized_files(BTreeMap::from([(canonical, "invalid".into())])).is_err());
    }
}
