//! One private rustic repository per registered server. A point becomes visible only
//! after all of its worlds have been captured. Full maintenance snapshots stay separate.
use crate::{inspect, service::field};
use rustic_backend::BackendOptions;
use rustic_core::{
    repofile::MasterKey, BackupOptions, ConfigOptions, Credentials, KeyOptions, LocalDestination,
    LsOptions, OpenStatus, PathList, PruneOptions, Repository, RepositoryOptions, RestoreOptions,
    SnapshotOptions,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use ylmcl_storage::FileLease;

type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
const TAG: &str = "ylmcl-worldpoint:";
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Point {
    id: String,
    name: String,
    created_at: u64,
    created_at_ms: u64,
    worlds: BTreeMap<String, String>,
    logical_bytes: u64,
    added_packed_bytes: u64,
    file_count: u64,
}
fn valid_id(id: &str, n: usize) -> bool {
    id.len() == n && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn lock(dir: &Path, shared: bool) -> Result<FileLease> {
    FileLease::try_acquire(&dir.join("worldpoints.lease"), shared)
        .map_err(err)?
        .ok_or_else(|| "回退点仓库正在使用，请稍后再试。".into())
}
#[cfg(windows)]
fn seal(v: &[u8]) -> Result<Vec<u8>> {
    ylmcl_storage::user_secret::protect(v)
}
#[cfg(windows)]
fn unseal(v: &[u8]) -> Result<Vec<u8>> {
    ylmcl_storage::user_secret::unprotect(v)
}
// The shipped manager is Windows-only. On other platforms no plaintext key is created.
#[cfg(not(windows))]
fn seal(_: &[u8]) -> Result<Vec<u8>> {
    Err("当前平台没有受保护的回退点密钥存储".into())
}
#[cfg(not(windows))]
fn unseal(_: &[u8]) -> Result<Vec<u8>> {
    Err("当前平台没有受保护的回退点密钥存储".into())
}

fn repo_at(dir: &Path, init: bool) -> Result<Repository<OpenStatus>> {
    let path = dir.join("chunks");
    let backend = BackendOptions::default()
        .repository(path.to_str().ok_or("仓库路径编码无效")?)
        .to_backends()
        .map_err(err)?;
    let repo =
        Repository::new(&RepositoryOptions::default().no_cache(true), &backend).map_err(err)?;
    let keyfile = dir.join("repository.key");
    if init {
        let key = MasterKey::new();
        let mut f = fs::File::create_new(keyfile).map_err(err)?;
        f.write_all(&seal(&serde_json::to_vec(&key).map_err(err)?)?)
            .and_then(|()| f.sync_all())
            .map_err(err)?;
        repo.init(
            &Credentials::Masterkey(key),
            &KeyOptions::default(),
            &ConfigOptions::default(),
        )
        .map_err(err)
    } else {
        inspect::plain(&keyfile)?;
        let key =
            serde_json::from_slice(&unseal(&fs::read(keyfile).map_err(err)?)?).map_err(err)?;
        repo.open(&Credentials::Masterkey(key)).map_err(err)
    }
}
fn vault(dir: &Path) -> PathBuf {
    dir.join("worldpoints")
}
fn ensure(dir: &Path) -> Result<PathBuf> {
    let vault = vault(dir);
    if !vault.try_exists().map_err(err)? {
        let stage = tempfile::tempdir_in(dir).map_err(err)?;
        fs::create_dir(stage.path().join("points")).map_err(err)?;
        drop(repo_at(stage.path(), true)?);
        fs::rename(stage.path(), &vault).map_err(err)?;
    }
    inspect::plain(&vault)?;
    Ok(vault)
}
fn bytes(dir: &Path) -> Result<u64> {
    inspect::plain(dir)?;
    let mut total = 0;
    for item in fs::read_dir(dir).map_err(err)? {
        let p = item.map_err(err)?.path();
        let m = inspect::plain(&p)?;
        total += if m.is_dir() { bytes(&p)? } else { m.len() };
    }
    Ok(total)
}
fn point_file(vault: &Path, id: &str) -> Result<PathBuf> {
    if !valid_id(id, 32) {
        return Err("回退点编号无效".into());
    }
    Ok(vault.join("points").join(format!("{id}.json")))
}
fn read_point(vault: &Path, id: &str) -> Result<Point> {
    let file = point_file(vault, id)?;
    inspect::plain(&file)?;
    let p: Point = serde_json::from_slice(&fs::read(file).map_err(err)?).map_err(err)?;
    if p.id != id
        || p.worlds.is_empty()
        || p.worlds
            .iter()
            .any(|(k, v)| !inspect::filename(k) || !valid_id(v, 64))
    {
        return Err("回退点记录不完整".into());
    }
    Ok(p)
}
fn points(vault: &Path) -> Result<Vec<Point>> {
    let mut rows = Vec::new();
    for item in fs::read_dir(vault.join("points")).map_err(err)? {
        let p = item.map_err(err)?.path();
        if p.extension().is_some_and(|e| e == "json") {
            rows.push(read_point(
                vault,
                p.file_stem().and_then(|s| s.to_str()).ok_or("无效记录")?,
            )?);
        }
    }
    rows.sort_by_cached_key(|p| std::cmp::Reverse((p.created_at_ms, p.id.clone())));
    Ok(rows)
}
pub fn list(dir: &Path) -> Result<Value> {
    let _lock = lock(dir, true)?;
    let vault = vault(dir);
    if !vault.try_exists().map_err(err)? {
        return Ok(json!({"points":[],"repositoryBytes":0}));
    }
    Ok(json!({"points":points(&vault)?,"repositoryBytes":bytes(&vault)?}))
}
// Disallow junctions and non-regular sources explicitly rather than restoring links later.
fn validate_source(path: &Path) -> Result<()> {
    let meta = inspect::plain(path)?;
    if meta.is_file() {
        return Ok(());
    }
    if !meta.is_dir() {
        return Err(format!("不能保存特殊文件 {}", path.display()));
    }
    for child in fs::read_dir(path).map_err(err)? {
        let child = child.map_err(err)?;
        if !child.file_name().to_str().is_some_and(inspect::filename) {
            return Err("无法安全保存世界中的文件名".into());
        }
        validate_source(&child.path())?;
    }
    Ok(())
}
pub fn capture(dir: &Path, root: &Path, req: &Value) -> Result<Value> {
    let _lock = lock(dir, false)?;
    capture_locked(dir, root, req, None)
}
fn capture_locked(dir: &Path, root: &Path, req: &Value, captured_ms: Option<u64>) -> Result<Value> {
    let id = field(req, "requestId")?;
    if !valid_id(id, 32) {
        return Err("回退点编号无效".into());
    }
    let name = req["name"].as_str().unwrap_or("").trim();
    if name.chars().count() > 80 {
        return Err("回退点名称最多 80 个字符".into());
    }
    let worlds: Vec<String> =
        serde_json::from_value(inspect::inspect(root)?["worlds"].clone()).map_err(err)?;
    if worlds.is_empty() {
        return Err("还没有可识别的世界目录；没有创建空回退点。".into());
    }
    for world in &worlds {
        if !inspect::filename(world) {
            return Err("世界目录无效".into());
        }
        validate_source(&root.join(world))?;
    }
    let vault = ensure(dir)?;
    let record = point_file(&vault, id)?;
    if record.exists() {
        return serde_json::to_value(read_point(&vault, id)?).map_err(err);
    }
    let at = captured_ms.unwrap_or(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(err)?
            .as_millis() as u64,
    );
    let mut point = Point {
        id: id.into(),
        name: name.into(),
        created_at: at / 1000,
        created_at_ms: at,
        worlds: BTreeMap::new(),
        logical_bytes: 0,
        added_packed_bytes: 0,
        file_count: 0,
    };
    for world in worlds {
        // Reindex between worlds so identical blobs in different dimensions also share storage.
        let repo = repo_at(&vault, false)?.to_indexed_ids().map_err(err)?;
        let source: PathList = std::iter::once(root.join(&world)).collect();
        let mut opts = BackupOptions::default().as_path(PathBuf::from(&world));
        // A new staged view is not a continuation of the previous directory.
        // Hash the frozen bytes; rustic still reuses matching repository chunks.
        opts.parent_opts.force = captured_ms.is_some();
        opts.parent_opts.group_by = Some("paths".parse().map_err(err)?);
        if captured_ms.is_none() {
            opts.excludes.globs.push("!session.lock".into());
        }
        let seed = SnapshotOptions::default()
            .label(format!("{TAG}{id}"))
            .to_snapshot()
            .map_err(err)?;
        let snap = repo.backup(&opts, &source, seed).map_err(err)?;
        let stat = snap.summary.as_ref().ok_or("备份引擎未返回统计")?;
        if stat.error_count != 0 {
            return Err(format!(
                "世界 {world} 有 {} 处无法读取，未发布回退点",
                stat.error_count
            ));
        }
        point.logical_bytes += stat.total_bytes_processed;
        point.added_packed_bytes += stat.data_added_packed;
        point.file_count += stat.total_files_processed;
        point.worlds.insert(world, snap.id.to_hex().to_string());
    }
    let row = serde_json::to_value(&point).map_err(err)?;
    crate::service::store(&record, &row)?;
    Ok(row)
}
pub fn restore(dir: &Path, req: &Value, dest: &Path) -> Result<Value> {
    let _lock = lock(dir, true)?;
    restore_locked(dir, req, dest)
}
fn restore_locked(dir: &Path, req: &Value, dest: &Path) -> Result<Value> {
    if dest.try_exists().map_err(err)? {
        return Err("恢复目标已经存在，不会覆盖。".into());
    }
    let vault = vault(dir);
    let point = read_point(&vault, field(req, "point")?)?;
    let repo = repo_at(&vault, false)?.to_indexed().map_err(err)?;
    let tmp = tempfile::tempdir_in(dest.parent().ok_or("请选择新目录")?).map_err(err)?;
    for (world, snapshot) in &point.worlds {
        let snap = repo
            .get_snapshot_from_str(snapshot, |_| true)
            .map_err(err)?;
        if snap.label != format!("{TAG}{}", point.id) {
            return Err("内部快照身份不符".into());
        }
        let node = repo
            .node_from_snapshot_and_path(&snap, world)
            .map_err(err)?;
        if !node.is_dir() {
            return Err("快照不含所选世界目录".into());
        }
        let output = tmp.path().join(world);
        let dest = LocalDestination::new(output.to_str().ok_or("目标路径编码无效")?, true, false)
            .map_err(err)?;
        let opts = RestoreOptions::default().no_ownership(true);
        let listing = repo
            .ls(&node, &LsOptions::default().recursive(true))
            .map_err(err)?;
        for row in listing.clone() {
            let (p, n) = row.map_err(err)?;
            if !p.as_os_str().is_empty() {
                crate::rollback::components(&p)?;
            }
            if !(n.is_file() || n.is_dir()) {
                return Err("回退点含非普通文件，未恢复".into());
            }
        }
        let plan = repo
            .prepare_restore(&opts, listing.clone(), &dest, false)
            .map_err(err)?;
        repo.restore(plan, &opts, listing, &dest).map_err(err)?;
    }
    fs::rename(tmp.path(), dest).map_err(err)?;
    Ok(json!({"destination":dest,"point":point.id}))
}
pub fn apply(dir: &Path, root: &Path, req: &Value) -> Result<Value> {
    let _lock = lock(dir, false)?;
    let point = read_point(&vault(dir), field(req, "point")?)?;
    let current: Vec<String> =
        serde_json::from_value(inspect::inspect(root)?["worlds"].clone()).map_err(err)?;
    for name in point.worlds.keys() {
        if root.join(name).try_exists().map_err(err)? && !current.contains(name) {
            return Err(format!("目标 {name} 不再是已识别的世界，未修改原服"));
        }
    }
    let stage = tempfile::Builder::new()
        .prefix(".ylmcl-rollback-")
        .tempdir_in(root.parent().ok_or("服务端没有父目录")?)
        .map_err(err)?;
    restore_locked(dir, req, &stage.path().join("next"))?;
    let safety = capture_locked(
        dir,
        root,
        &json!({"requestId":field(req,"requestId")?,"name":"回退前 · 自动留底"}),
        None,
    )?;
    let count = crate::rollback::publish_worlds(
        root,
        dir,
        stage,
        &point.worlds.into_keys().collect::<Vec<_>>(),
    )?;
    Ok(json!({"point":point.id,"safety":safety["id"],"count":count}))
}

#[cfg(feature = "forge-capture-preview")]
pub mod forge_preview;

pub fn forget(dir: &Path, req: &Value) -> Result<Value> {
    let _lock = lock(dir, false)?;
    let vault = vault(dir);
    let id = field(req, "point")?;
    read_point(&vault, id)?;
    fs::remove_file(point_file(&vault, id)?).map_err(err)?;
    Ok(json!({"removed":id}))
}
pub fn compact(dir: &Path) -> Result<Value> {
    let _lock = lock(dir, false)?;
    let vault = vault(dir);
    if !vault.try_exists().map_err(err)? {
        return Ok(json!({"releasedBytes":0,"repositoryBytes":0}));
    }
    let before = bytes(&vault)?;
    // An incomplete record aborts collection. Only collect this application's own snapshots.
    let keep: BTreeSet<_> = points(&vault)?
        .into_iter()
        .flat_map(|p| p.worlds.into_values())
        .collect();
    let repo = repo_at(&vault, false)?;
    let snapshots = repo.get_all_snapshots().map_err(err)?;
    let present: BTreeSet<_> = snapshots
        .iter()
        .map(|s| s.id.to_hex().to_string())
        .collect();
    if !keep.is_subset(&present) {
        return Err("有回退点缺少内部快照；未整理仓库，请保留现场。".into());
    }
    let retired: Vec<_> = snapshots
        .into_iter()
        .filter(|s| {
            s.label.strip_prefix(TAG).is_some_and(|id| valid_id(id, 32))
                && !keep.contains(&s.id.to_hex().to_string())
        })
        .map(|s| s.id)
        .collect();
    repo.delete_snapshots(&retired).map_err(err)?;
    let opts = PruneOptions::default().instant_delete(true);
    let plan = repo.prune_plan(&opts).map_err(err)?;
    repo.prune(&opts, plan).map_err(err)?;
    let after = bytes(&vault)?;
    Ok(json!({"releasedBytes":before.saturating_sub(after),"repositoryBytes":after}))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    /// Test-only access to the same capture engine. The external Paper lab coordinates saving.
    /// No RPC and no release binary can use this hook to bypass the stopped-server check.
    #[test]
    #[ignore]
    fn coordinated_online_lab() {
        let job = std::env::var_os("YLMCL_HOT_LAB_JOB").expect("explicit isolated lab job");
        let v: Value = serde_json::from_slice(&fs::read(job).unwrap()).unwrap();
        let dir = Path::new(v["repository"].as_str().unwrap());
        fs::create_dir_all(dir).unwrap();
        let result = if let Some(destination) = v["restore"].as_str() {
            restore(dir, &v, Path::new(destination))
        } else {
            capture(dir, Path::new(v["source"].as_str().unwrap()), &v)
        };
        let result = result.unwrap();
        fs::write(
            v["reply"].as_str().unwrap(),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
    }
    #[test]
    fn old_worlds_restore_without_locks_or_server_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let data = tmp.path().join("mgr");
        fs::create_dir(&data).unwrap();
        for w in ["world", "world_nether"] {
            fs::create_dir_all(root.join(w)).unwrap();
            fs::write(root.join(w).join("level.dat"), w).unwrap();
        }
        fs::write(root.join("world/session.lock"), "lock").unwrap();
        fs::write(root.join("server.properties"), "motd=skip").unwrap();
        let token = "1".repeat(32);
        let row = capture(&data, &root, &json!({"requestId":token,"name":"first"})).unwrap();
        assert_eq!(row["fileCount"], 2);
        fs::write(root.join("world/level.dat"), "another day").unwrap();
        capture(&data, &root, &json!({"requestId":"2".repeat(32)})).unwrap();
        let dest = tmp.path().join("restored");
        restore(&data, &json!({"point":token}), &dest).unwrap();
        assert_eq!(fs::read(dest.join("world/level.dat")).unwrap(), b"world");
        assert_eq!(
            fs::read(dest.join("world_nether/level.dat")).unwrap(),
            b"world_nether"
        );
        assert!(
            !dest.join("world/session.lock").exists() && !dest.join("server.properties").exists()
        );
        fs::write(root.join("world/after.dat"), "new player data").unwrap();
        let safety = "3".repeat(32);
        apply(&data, &root, &json!({"point":token,"requestId":safety})).unwrap();
        assert_eq!(fs::read(root.join("world/level.dat")).unwrap(), b"world");
        assert!(!root.join("world/after.dat").exists());
        assert_eq!(fs::read(root.join("world/session.lock")).unwrap(), b"lock");
        assert_eq!(
            fs::read(root.join("server.properties")).unwrap(),
            b"motd=skip"
        );
        restore(&data, &json!({"point":safety}), &tmp.path().join("safety")).unwrap();
        assert_eq!(
            fs::read(tmp.path().join("safety/world/after.dat")).unwrap(),
            b"new player data"
        );
        forget(&data, &json!({"point":token})).unwrap();
        compact(&data).unwrap();
        restore(
            &data,
            &json!({"point":"2".repeat(32)}),
            &tmp.path().join("second"),
        )
        .unwrap();
        assert_eq!(
            fs::read(tmp.path().join("second/world/level.dat")).unwrap(),
            b"another day"
        );
    }
    #[test]
    fn missing_pack_cannot_publish_an_incomplete_restore() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let data = tmp.path().join("manager");
        fs::create_dir_all(root.join("world")).unwrap();
        fs::create_dir(&data).unwrap();
        fs::write(root.join("world/level.dat"), vec![5u8; 128 * 1024]).unwrap();
        let id = "e".repeat(32);
        capture(&data, &root, &json!({"requestId":id})).unwrap();
        let packs = vault(&data).join("chunks/data");
        let mut damaged = 0;
        for sub in fs::read_dir(packs).unwrap() {
            for p in fs::read_dir(sub.unwrap().path()).unwrap() {
                fs::write(p.unwrap().path(), b"broken").unwrap();
                damaged += 1;
            }
        }
        assert!(damaged > 0);
        let dest = tmp.path().join("must-not-exist");
        assert!(restore(&data, &json!({"point":id}), &dest).is_err());
        assert!(!dest.exists());
    }
}
