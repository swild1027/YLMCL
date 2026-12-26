pub mod external;
mod restore;
pub use restore::restore_new_tree;
use rustic_backend::BackendOptions;
use rustic_core::*;
use std::path::{Path, PathBuf};
type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn local_repository(path: &Path) -> Result<Repository<()>> {
    let backend = BackendOptions::default()
        .repository(path.to_str().ok_or("仓库路径编码无效")?)
        .to_backends()
        .map_err(err)?;
    Repository::new(&RepositoryOptions::default().no_cache(true), &backend).map_err(err)
}

pub fn validate_password(password: &str) -> Result<()> {
    // Match restic's interactive password input (which trims the ends).
    if password.len() > 1024
        || password.chars().count() < 16
        || password.chars().any(char::is_control)
        || password.trim() != password
    {
        return Err(
            "恢复口令至少需 16 个字符，不能包含控制字符或首尾空白。请使用唯一的长口令。".into(),
        );
    }
    Ok(())
}

use rustic_core::repofile::SnapshotFile;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs};
use ylmcl_storage::FileLease;

/// A locator is not a claim that this application holds the bytes. Only the
/// managed store below supports creating points. External sources have no writer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    Managed {
        repository: String,
        snapshot: String,
    },
    External {
        provider: String,
        reference: String,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub instance: String,
    pub instance_name: String,
    pub folder: String,
    pub title: String,
    pub components: Vec<(String, String)>,
    pub last_played: Option<i64>,
    pub world_id: String,
    pub copy_id: String,
    pub parent: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Evidence {
    /// The complete local world directory without its runtime lock. The
    /// source and stored tree were compared at publication. No game save
    /// attestation, external assets or future readability are implied.
    OfflineWorldV1,
    ArchiveV1(Box<external::Provenance>),
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub event: String,
    pub origin: Origin,
    pub evidence: Evidence,
    pub note: String,
    pub captured_ms: u64,
    pub digest: String,
    pub files: u64,
    pub logical: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub location: Location,
    pub record: Record,
    pub packed: u64,
}
/// A view over an already loaded catalog. A running instance is never a
/// prerequisite for resolving world or copy identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    World,
    Copy,
}
impl Scope {
    pub fn includes(self, reference: &Record, candidate: &Record) -> bool {
        let a = &reference.origin;
        let b = &candidate.origin;
        match self {
            Self::All => true,
            Self::World => a.world_id == b.world_id,
            Self::Copy => a.world_id == b.world_id && a.copy_id == b.copy_id,
        }
    }
}
pub struct Catalog {
    pub repository: String,
    pub points: Vec<Point>,
    pub bytes: u64,
}
const LABEL: &str = "ylmcl-player-v1:";
const MARKER: &str = "YLMCL-PLAYER-1";
const RECOVERY: &str = include_str!("RECOVER.txt");
pub fn uid() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(err)?;
    Ok(u128::from_le_bytes(bytes).to_string())
}
fn plain(path: &Path) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path).map_err(err)?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    if linked || !(meta.is_file() || meta.is_dir()) {
        return Err("历史目录含链接或特殊文件".into());
    }
    Ok(meta)
}
fn size(dir: &Path) -> Result<u64> {
    let mut sum = 0;
    for row in fs::read_dir(dir).map_err(err)? {
        let p = row.map_err(err)?.path();
        let m = plain(&p)?;
        sum += if m.is_dir() { size(&p)? } else { m.len() };
    }
    Ok(sum)
}
fn unlock(path: &Path, password: &str) -> Result<Repository<OpenStatus>> {
    local_repository(path)?
        .open(&Credentials::password(password))
        .map_err(|_| "请检查口令和备份库文件是否完整。".into())
}
// rustic reads whole packs concurrently during check and copy. Keep this
// budget local to the operation, never resize the launcher global pool.
fn bounded<T: Send>(task: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .build()
        .map_err(err)?
        .install(task)
}
fn fresh(
    path: &Path,
    password: &str,
    fill: impl FnOnce(Repository<OpenStatus>) -> Result<Vec<Record>>,
) -> Result<()> {
    validate_password(password)?;
    if !path.is_absolute() || path.try_exists().map_err(err)? {
        return Err("请选择不存在的新仓库目录".into());
    }
    let stage = tempfile::tempdir_in(path.parent().ok_or("缺少仓库父目录")?).map_err(err)?;
    let root = stage.path();
    let repo = local_repository(root)?
        .init(
            &Credentials::password(password),
            &KeyOptions::default(),
            &ConfigOptions::default(),
        )
        .map_err(|_| "无法初始化独立加密仓库")?;
    let expected = fill(repo)?;
    let reopened = unlock(root, password)?;
    bounded(|| {
        reopened
            .check(CheckOptions::default().read_data(true))
            .and_then(|r| r.is_ok())
            .map_err(err)
    })?;
    let actual = records(&reopened)?
        .into_iter()
        .map(|(_, r)| r)
        .collect::<Vec<_>>();
    if expected != actual {
        return Err("迁出记录核对失败，未发布".into());
    }
    drop(reopened);
    fs::write(root.join(MARKER), b"1").map_err(err)?;
    fs::write(root.join("RECOVER.txt"), RECOVERY).map_err(err)?;
    ylmcl_storage::atomic::rename_noclobber_blocking(root, path).map_err(err)?;
    let _ = stage.keep();
    Ok(())
}
pub fn create(path: &Path, password: &str) -> Result<()> {
    fresh(path, password, |_| Ok(vec![]))
}
pub struct Store {
    path: PathBuf,
    repo: Repository<OpenStatus>,
    _lock: FileLease,
}
fn decode(s: &SnapshotFile) -> Result<Record> {
    let r: Record =
        serde_json::from_str(s.description.as_deref().ok_or("历史缺少描述")?).map_err(err)?;
    if s.label != format!("{LABEL}{}", r.event)
        || !s.paths.iter().map(String::as_str).eq(["world"])
        || !s.summary.as_ref().is_some_and(|stats| {
            stats.error_count == 0
                && stats.total_files_processed == r.files
                && stats.total_bytes_processed == r.logical
        })
    {
        return Err("快照范围或统计不符".into());
    }
    Ok(r)
}
fn records(repo: &Repository<OpenStatus>) -> Result<Vec<(SnapshotFile, Record)>> {
    let mut seen = BTreeSet::new();
    let mut rows = vec![];
    for s in repo.get_all_snapshots().map_err(err)? {
        if s.label.starts_with("ylmcl-player-draft:") {
            continue;
        }
        if !s.label.starts_with(LABEL) {
            return Err("仓库含无法识别的历史格式，未更改数据".into());
        }
        let r = decode(&s)?;
        if !seen.insert(r.event.clone()) {
            return Err("历史事件编号冲突".into());
        }
        rows.push((s, r))
    }
    rows.sort_by_key(|(_, r)| std::cmp::Reverse((r.captured_ms, r.event.clone())));
    Ok(rows)
}
impl Store {
    pub fn open(path: &Path, password: &str) -> Result<Self> {
        let store = Self::connect(path, password)?;
        records(&store.repo)?;
        Ok(store)
    }
    pub fn browse(path: &Path, password: &str) -> Result<(Self, Catalog)> {
        let store = Self::connect(path, password)?;
        let catalog = store.catalog()?;
        Ok((store, catalog))
    }
    fn connect(path: &Path, password: &str) -> Result<Self> {
        if !path.is_absolute()
            || !plain(path)?.is_dir()
            || !plain(&path.join(MARKER))?.is_file()
            || !plain(&path.join("config"))?.is_file()
        {
            return Err("请选择 YLMCL 备份库。".into());
        }
        let lock = FileLease::try_acquire(&path.join("ylmcl-history.lease"), false)
            .map_err(err)?
            .ok_or("仓库正在使用")?;
        let repo = unlock(path, password)?;
        Ok(Self {
            path: path.into(),
            repo,
            _lock: lock,
        })
    }
    fn id(&self) -> String {
        self.repo.config().id.to_hex().to_string()
    }
    pub fn catalog(&self) -> Result<Catalog> {
        Ok(Catalog {
            repository: self.id(),
            points: self.points()?,
            bytes: size(&self.path)?,
        })
    }
    fn points(&self) -> Result<Vec<Point>> {
        let repository = self.id();
        let points = records(&self.repo)?
            .into_iter()
            .map(|(s, record)| Point {
                location: Location::Managed {
                    repository: repository.clone(),
                    snapshot: s.id.to_hex().to_string(),
                },
                record,
                packed: s.summary.unwrap().data_added_packed,
            })
            .collect();
        Ok(points)
    }
    pub fn check(&self) -> Result<()> {
        bounded(|| {
            self.repo
                .check(CheckOptions::default().read_data(true))
                .and_then(|r| r.is_ok())
                .map_err(err)
        })
    }
    pub fn export(&self, dest: &Path, password: &str) -> Result<()> {
        let snapshots = records(&self.repo)?;
        if snapshots.is_empty() {
            return Err("仓库没有已发布的历史".into());
        }
        let expected: Vec<_> = snapshots.iter().map(|(_, r)| r.clone()).collect();
        let source = self.indexed()?;
        fresh(dest, password, |target| {
            let snaps: Vec<_> = snapshots.into_iter().map(|(s, _)| s).collect();
            bounded(|| {
                source
                    .copy(&target.to_indexed_ids().map_err(err)?, &snaps)
                    .map_err(err)
            })?;
            Ok(expected)
        })
    }
    fn indexed(&self) -> Result<Repository<IndexedFullStatus>> {
        local_repository(&self.path)?
            .open(&Credentials::Masterkey(self.repo.key()))
            .map_err(err)?
            .to_indexed()
            .map_err(err)
    }
    pub fn confirm(&self, p: &Point) -> Result<()> {
        self.resolve(p).map(|_| ())
    }
    fn resolve(&self, p: &Point) -> Result<SnapshotFile> {
        let Location::Managed {
            repository,
            snapshot,
        } = &p.location
        else {
            return Err("仅有外部引用".into());
        };
        if *repository != self.id() {
            return Err("仓库已更换".into());
        }
        let snap = self
            .repo
            .get_snapshot_from_str(snapshot, |_| true)
            .map_err(err)?;
        if decode(&snap)? != p.record {
            return Err("历史已变化".into());
        }
        Ok(snap)
    }
    pub fn restore(&self, p: &Point, dst: &Path) -> Result<()> {
        self.extract(&self.resolve(p)?, dst)
    }
    /// Materialize a single nested world into private staging. Read and
    /// authenticate every sidecar without publishing it or staging its bytes.
    /// The complete digest combines those hashes with a reread of the files
    /// actually written, in the original archive namespace.
    pub fn restore_archive_world(&self, p: &Point, dst: &Path) -> Result<()> {
        let Evidence::ArchiveV1(proof) = &p.record.evidence else {
            return Err("需要完整归档点".into());
        };
        let [name] = proof.roots.as_slice() else {
            return Err("请选择单世界归档".into());
        };
        ylmcl_core::SafeRelativePath::parse(name).map_err(err)?;
        if dst.try_exists().map_err(err)? {
            return Err("目标已存在".into());
        }
        let snap = self.resolve(p)?;
        let repo = self.indexed()?;
        let tree = repo
            .node_from_snapshot_and_path(&snap, "world")
            .map_err(err)?;
        let selected = Path::new(name);
        let mut entries = Map::new();
        let (mut files, mut bytes) = (0u64, 0u64);
        let mut world = None;
        for item in repo
            .ls(&tree, &LsOptions::default().recursive(true))
            .map_err(err)?
        {
            let (path, node) = item.map_err(err)?;
            if path.as_os_str().is_empty() {
                continue;
            }
            if path == selected {
                if !node.is_dir() || world.replace(node).is_some() {
                    return Err("归档世界根目录无效".into());
                }
                insert(&mut entries, &path, String::new())?;
            } else if !path.starts_with(selected) {
                let hash = if node.is_file() {
                    let mut h = sha2::Sha256::new();
                    restore::stream_file(&repo, &node, &mut h)?;
                    files += 1;
                    bytes = bytes.checked_add(node.meta.size).ok_or("归档过大")?;
                    format!("{:x}", h.finalize())
                } else if node.is_dir() {
                    String::new()
                } else {
                    return Err("不支持的快照节点".into());
                };
                insert(&mut entries, &path, hash)?;
            }
        }
        let world = world.ok_or("没有找到归档中的世界目录")?;
        restore_new_tree(&repo, &world, dst, |_| Ok(()))?;
        if dst.join("session.lock").try_exists().map_err(err)? {
            return Err("历史包含不应恢复的世界锁".into());
        }
        let (data, count, len) = inventory_map(dst)?;
        for (path, hash) in data {
            insert(&mut entries, &selected.join(path), hash)?;
        }
        if files.checked_add(count) != Some(p.record.files)
            || bytes.checked_add(len) != Some(p.record.logical)
            || digest(&entries)? != p.record.digest
        {
            return Err("归档文件清单或 SHA-256 与取点不符".into());
        }
        Ok(())
    }
    fn extract(&self, snap: &SnapshotFile, dst: &Path) -> Result<()> {
        if dst.try_exists().map_err(err)? {
            return Err("目标已存在".into());
        }
        let repo = self.indexed()?;
        let node = repo
            .node_from_snapshot_and_path(snap, "world")
            .map_err(err)?;
        if !node.is_dir() {
            return Err("缺少世界根目录".into());
        }
        restore_new_tree(&repo, &node, dst, |_| Ok(()))
    }
    pub fn capture(
        &self,
        path: &Path,
        record: Record,
        verify: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if path.join(".git").try_exists().map_err(err)? {
            return Err(
                "这个世界已用 Git 管理。请到「其他工具的备份」中选择 Git，直接查看已有记录。"
                    .into(),
            );
        }
        let mut opts = BackupOptions::default().as_path(PathBuf::from("world"));
        opts.parent_opts.force = true;
        opts.excludes.globs.push("!session.lock".into());
        let seed = SnapshotOptions::default()
            .label(format!("ylmcl-player-draft:{}", record.event))
            .to_snapshot()
            .map_err(err)?;
        let source: PathList = std::iter::once(path.to_path_buf()).collect();
        let snap = local_repository(&self.path)?
            .open(&Credentials::Masterkey(self.repo.key()))
            .map_err(err)?
            .to_indexed_ids()
            .map_err(err)?
            .backup(&opts, &source, seed)
            .map_err(err)?;
        self.commit(snap, record, verify)
    }
    fn commit(
        &self,
        mut snap: SnapshotFile,
        record: Record,
        verify: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let draft = snap.id;
        let result = (|| {
            snap.label = format!("{LABEL}{}", record.event);
            snap.description = Some(serde_json::to_string(&record).map_err(err)?);
            decode(&snap)?;
            let repo = self.indexed()?;
            let root = repo
                .node_from_snapshot_and_path(&snap, "world")
                .map_err(err)?;
            let mut files = Map::new();
            for item in repo
                .ls(&root, &LsOptions::default().recursive(true))
                .map_err(err)?
            {
                let (path, node) = item.map_err(err)?;
                if path.as_os_str().is_empty() {
                    continue;
                }
                let hash = if node.is_file() {
                    let mut hash = sha2::Sha256::new();
                    restore::stream_file(&repo, &node, &mut hash)?;
                    format!("{:x}", hash.finalize())
                } else if node.is_dir() {
                    String::new()
                } else {
                    return Err("不支持的快照节点".into());
                };
                insert(&mut files, &path, hash)?;
            }
            if digest(&files)? != record.digest {
                return Err("仓库读回不匹配，未发布".into());
            }
            verify()?;
            snap.tags
                .add(format!("ylmcl-copy:{}", record.origin.copy_id));
            snap.tags
                .add(format!("ylmcl-world:{}", record.origin.world_id));
            snap.tags.add(format!("ylmcl-ms:{}", record.captured_ms));
            self.repo.save_snapshots(vec![snap]).map_err(err)
        })();
        if self.repo.delete_snapshots(&[draft]).is_err() {
            ylmcl_storage::diagnostic!("unpublished history draft retained");
        }
        result
    }
}

impl Store {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

use sha2::Digest;
type Map = std::collections::BTreeMap<String, String>;
fn insert(map: &mut Map, rel: &Path, value: String) -> Result<()> {
    let path = rel.to_str().ok_or("路径编码无效")?.replace('\\', "/");
    if map.insert(path, value).is_some() {
        return Err("历史中有重复路径".into());
    }
    Ok(())
}
fn digest(map: &Map) -> Result<String> {
    Ok(format!(
        "{:x}",
        sha2::Sha256::digest(serde_json::to_vec(map).map_err(err)?)
    ))
}
pub fn inventory(root: &Path) -> Result<(String, u64, u64)> {
    let (entries, files, bytes) = inventory_map(root)?;
    Ok((digest(&entries)?, files, bytes))
}
fn inventory_map(root: &Path) -> Result<(Map, u64, u64)> {
    if !plain(root)?.is_dir() {
        return Err("需要世界目录".into());
    }
    let mut map = Map::new();
    let mut files = 0;
    let mut bytes = 0;
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).map_err(err)? {
            let entry = entry.map_err(err)?;
            if dir == root && entry.file_name() == "session.lock" {
                continue;
            }
            let path = entry.path();
            let m = plain(&path)?;
            let hash = if m.is_file() {
                files += 1;
                bytes += m.len();
                ylmcl_storage::copy_hash::sha256_file(&path).map_err(err)?
            } else {
                pending.push(path.clone());
                String::new()
            };
            insert(&mut map, path.strip_prefix(root).map_err(err)?, hash)?;
        }
    }
    Ok((map, files, bytes))
}
