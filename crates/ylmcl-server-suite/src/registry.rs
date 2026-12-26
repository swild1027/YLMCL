mod preview;
pub(crate) use preview::{inspect_for_registration, require_working_root};
#[cfg(windows)]
pub(crate) use preview::{mcdr_parent, Wrapper};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

fn read_document(file: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(file) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn decode(bytes: &[u8]) -> Result<Vec<Value>, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

pub fn instances(data: &Path) -> Result<Value, String> {
    let rows = match read_document(&data.join("instances.json"))? {
        Some(bytes) => decode(&bytes)?,
        None => Vec::new(),
    };
    Ok(Value::Array(rows))
}

/// Reuse the routing projection, never the observation of the file. Each
/// lookup opens the persisted registry, including the check after taking a
/// server's lock. No metadata, expiry timer or in-process mutation is evidence
/// that an independently replaced document is still current.
pub(crate) struct Lookup {
    file: PathBuf,
    snapshot: Mutex<Option<RoutingSnapshot>>,
}

// Retain one ordinary registry, not an unbounded parsed copy of a large file.
// Larger registries still resolve without imposing a new file-format limit.
const MAX_MEMO_BYTES: usize = 128 * 1024;
const MAX_MEMO_ROUTES: usize = 16;
const UNKNOWN_SERVER: &str = "找不到已接入的服务器";

struct RoutingSnapshot {
    bytes: Vec<u8>,
    roots: VecDeque<(String, PathBuf)>,
}

impl RoutingSnapshot {
    fn start(bytes: Vec<u8>, id: &str) -> Result<(Self, PathBuf), String> {
        let root = resolve_rows(&decode(&bytes)?, id)?;
        let roots = VecDeque::from([(id.to_owned(), root.clone())]);
        Ok((Self { bytes, roots }, root))
    }

    fn root(&mut self, id: &str) -> Result<PathBuf, String> {
        if let Some((_, root)) = self.roots.iter().find(|(key, _)| key == id) {
            return Ok(root.clone());
        }
        let root = resolve_rows(&decode(&self.bytes)?, id)?;
        // Most observations address the selected or a few active servers.
        // Don't materialize or keep a second copy of all registered paths.
        if self.roots.len() == MAX_MEMO_ROUTES {
            self.roots.pop_front();
        }
        self.roots.push_back((id.to_owned(), root.clone()));
        Ok(root)
    }
}

impl Lookup {
    pub(crate) fn new(data: &Path) -> Self {
        Self {
            file: data.join("instances.json"),
            snapshot: Mutex::new(None),
        }
    }

    pub(crate) fn resolve(&self, id: &str) -> Result<PathBuf, String> {
        // Do not serialize filesystem reads from different servers. The
        // projection under the mutex is used only for these exact bytes.
        let document = read_document(&self.file)?;
        let mut memo = self.snapshot.lock().map_err(|e| e.to_string())?;
        let Some(bytes) = document else {
            *memo = None;
            return Err(UNKNOWN_SERVER.into());
        };
        if bytes.len() > MAX_MEMO_BYTES {
            *memo = None;
            drop(memo);
            return resolve_rows(&decode(&bytes)?, id);
        }
        if let Some(cached) = memo.as_mut().filter(|entry| entry.bytes == bytes) {
            drop(bytes);
            return cached.root(id);
        }
        *memo = None;
        let (current, root) = RoutingSnapshot::start(bytes, id)?;
        *memo = Some(current);
        Ok(root)
    }

    pub(crate) fn recheck(&self, id: &str, expected_root: &Path) -> Result<(), String> {
        if self.resolve(id)? != expected_root {
            return Err("服务器登记路径已改变，请刷新后重试".into());
        }
        Ok(())
    }
}
fn path_id(root: &Path) -> String {
    hex::encode(Sha256::digest(
        root.to_string_lossy().to_lowercase().as_bytes(),
    ))
}
pub(crate) fn directory(root: &Path) -> Result<(fs::File, String), String> {
    if !super::inspect::plain(root)?.is_dir() {
        return Err("请选择普通目录。".into());
    }
    let mut options = fs::File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        };
        // Deny deletion of the selected directory through the operation.
        options
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(3)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(root).map_err(|e| e.to_string())?;
    if !super::inspect::ordinary(root, file.metadata().map_err(|e| e.to_string())?)?.is_dir() {
        return Err("所选目录已变更。".into());
    }
    let id = file_id(&file)?;
    Ok((file, id))
}
#[cfg(windows)]
pub(crate) fn file_id(file: &fs::File) -> Result<String, String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    if info.nFileIndexHigh == 0 && info.nFileIndexLow == 0 {
        return Err("此文件系统未提供可核对的目录编号".into());
    }
    Ok(format!(
        "{:08x}-{:08x}{:08x}",
        info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow
    ))
}
#[cfg(unix)]
pub(crate) fn file_id(file: &fs::File) -> Result<String, String> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    Ok(format!("{}-{}", meta.dev(), meta.ino()))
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
    register_reviewed(data, root, None)
}

pub(crate) fn register_reviewed(
    data: &Path,
    root: &Path,
    expected: Option<&str>,
) -> Result<Value, String> {
    let (_guard, identity) = directory(root)?;
    let facts = preview::details(root, &identity)?;
    if expected.is_some_and(|value| Some(value) != facts["registrationProof"].as_str()) {
        return Err("服务端目录或识别结果已变化，请重新识别后再接入。".into());
    }
    if facts["mcdr"] == true {
        return Err("这是 MCDR 管理目录。请在外层配置中确认实际服务端目录，再单独选择它。".into());
    }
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
    ylmcl_storage::write_json_atomic_blocking(data.join("instances.json"), all)
        .map_err(|e| e.to_string())
}
pub fn resolve(data: &Path, id: &str) -> Result<PathBuf, String> {
    let bytes = read_document(&data.join("instances.json"))?.ok_or(UNKNOWN_SERVER)?;
    resolve_rows(&decode(&bytes)?, id)
}

fn resolve_rows(rows: &[Value], id: &str) -> Result<PathBuf, String> {
    rows.iter()
        .find(|r| r["id"] == id)
        .and_then(|r| r["root"].as_str())
        .map(PathBuf::from)
        .ok_or_else(|| UNKNOWN_SERVER.into())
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
    use super::*;

    #[test]
    fn lookup_detects_equal_length_equal_timestamp_replacement_and_removal() {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("instances.json");
        let store = |value| super::super::service::store(&path, &value).unwrap();
        let lookup = Lookup::new(scratch.path());
        store(json!([{"id":"river","root":"old-root"}]));
        let original = fs::metadata(&path).unwrap();
        assert_eq!(lookup.resolve("river").unwrap(), Path::new("old-root"));
        store(json!([{"id":"river","root":"new-root"}]));
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(original.modified().unwrap()))
            .unwrap();
        let replacement = fs::metadata(&path).unwrap();
        assert_eq!(replacement.len(), original.len());
        assert_eq!(
            replacement.modified().unwrap(),
            original.modified().unwrap()
        );
        assert_eq!(lookup.resolve("river").unwrap(), Path::new("new-root"));

        fs::write(&path, b"[malformed").unwrap();
        assert!(
            lookup.resolve("river").is_err(),
            "must not serve an old root"
        );
        fs::remove_file(&path).unwrap();
        assert_eq!(lookup.resolve("river").unwrap_err(), UNKNOWN_SERVER);
        assert!(lookup.snapshot.lock().unwrap().is_none());
    }

    #[test]
    fn both_memoized_and_oversized_reads_preserve_first_matching_row_semantics() {
        let scratch = tempfile::tempdir().unwrap();
        let data = scratch.path();
        let file = data.join("instances.json");
        let lookup = Lookup::new(data);
        let rows = |extra: String| {
            json!([
                null,
                ["a legacy non-object"],
                {"id":"duplicate","root":false},
                {"id":"duplicate","root":"must-not-be-selected"},
                {"id":"valid","root":"server","extra":extra},
            ])
        };
        super::super::service::store(&file, &rows(String::new())).unwrap();
        assert_eq!(lookup.resolve("valid"), resolve(data, "valid"));
        assert_eq!(lookup.resolve("duplicate"), resolve(data, "duplicate"));
        assert!(lookup.snapshot.lock().unwrap().is_some());
        super::super::service::store(&file, &rows("x".repeat(MAX_MEMO_BYTES))).unwrap();
        assert_eq!(lookup.resolve("valid").unwrap(), Path::new("server"));
        assert_eq!(lookup.resolve("duplicate").unwrap_err(), UNKNOWN_SERVER);
        assert!(lookup.snapshot.lock().unwrap().is_none());
    }

    #[test]
    fn memoizes_only_a_bounded_set_of_requested_servers() {
        let scratch = tempfile::tempdir().unwrap();
        let data = scratch.path();
        let file = data.join("instances.json");
        let lookup = Lookup::new(data);
        let rows = (0..MAX_MEMO_ROUTES + 8)
            .map(|id| json!({"id":id.to_string(),"root":format!("server-{id}")}))
            .collect::<Vec<_>>();
        super::super::service::store(&file, &json!(rows)).unwrap();
        for id in 0..rows.len() {
            assert_eq!(
                lookup.resolve(&id.to_string()).unwrap(),
                PathBuf::from(format!("server-{id}"))
            );
        }
        assert!(lookup.resolve("missing").is_err());
        {
            let memo = lookup.snapshot.lock().unwrap();
            let roots = &memo.as_ref().unwrap().roots;
            assert_eq!(roots.len(), MAX_MEMO_ROUTES);
            assert!(roots.iter().all(|(id, _)| id != "0"));
        }
        assert_eq!(lookup.resolve("0").unwrap(), Path::new("server-0"));
    }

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
