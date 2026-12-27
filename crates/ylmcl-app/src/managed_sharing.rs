//! Explicitly enrolled NTFS deployment. The ledger authorizes a projection,
//! not a content hash, player edit, or use as a trusted material donor.
use crate::player::world_management::managed_copy;
use crate::{
    instances::{self, LoadedInstance},
    runtime::{BusyOwner, GameWriteGuard, SessionScope, SharedCoordination},
    AppService,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};
use ylmcl_contract::{CommandError, ErrorCode};
use ylmcl_storage::{
    deployment::{self, CheckedFile, Identity},
    FileLease, InstallTransaction, Integrity, StorageError,
};

pub(crate) mod automatic;
mod in_place;
pub(crate) use in_place::lookup as lookup_modrinth_artifacts;
mod selection;
pub use selection::{SharingControl, SharingProgress, SharingScan};
const POOL: &str = "managed-sharing";
const MARK: &str = ".ylmcl/managed-sharing.json";
const MARK_BYTES: &[u8] = br#"{"version":1}"#;
const STAGE_NAME_PREFIX: &str = ".ylmcl-deployment-";
const BATCH: usize = 16;
const MAX_BYTES: u64 = 16 * 1024 * 1024;

pub enum SharingAction {
    Status,
    Enable,
    Disable,
    Drain,
    Deploy {
        left: String,
        right: String,
        archive: Option<PathBuf>,
    },
    Leave {
        instance: String,
    },
    Detach {
        instance: String,
        file: String,
        keep_changed: bool,
    },
    Repair {
        instance: String,
        file: String,
        archive: Option<PathBuf>,
        keep_changed: bool,
    },
    Resume {
        instance: String,
    },
    Collect,
}

#[derive(Default, Serialize)]
pub struct SharingReport {
    pub audited: bool,
    pub enabled: bool,
    pub enrolled_instances: usize,
    pub projected: usize,
    pub detached: usize,
    pub reclaimed: usize,
    pub remaining: usize,
    pub pending_finalize: usize,
    pub remaining_copy_bytes: u64,
    pub free_bytes: Option<u64>,
    pub saved_file_allocation_bytes: u64,
    pub unused_anchor_allocation_bytes: u64,
    pub ledger_bytes: u64,
    pub issues: Vec<String>,
    pub instances: BTreeMap<String, InstanceSharing>,
}

#[derive(Clone, Default, Serialize)]
pub struct InstanceSharing {
    pub enabled: bool,
    pub remaining: usize,
    pub remaining_copy_bytes: u64,
    /// Approximate payload for the next full batch, including rollback.
    pub next_batch_peak_bytes: u64,
    pub opted_out: usize,
    /// Includes records whose live path was replaced independently. Leaving
    /// processes this count in batches, not just the physically linked count.
    pub pending_paths: usize,
}

/// Read on explicit entry to the storage screen, never on ordinary launch.
pub struct SharingOverview {
    pub original_directory: bool,
    pub comparable: BTreeSet<String>,
    pub unavailable_reason: Option<&'static str>,
    pub supported: bool,
    /// A property of the managed instance volume, not a receipt for any file.
    pub block_clone_capable: bool,
    pub state: SharingState,
    pub report: SharingReport,
    pub choices: Vec<SharingPeer>,
    pub affected: Vec<SharingPeer>,
    pub files: Vec<SharingFile>,
}

/// Independent and unverified are different outcomes even if there are no
/// countable names in the optional ledger.
#[derive(Debug, PartialEq, Eq)]
pub enum SharingState {
    Independent,
    Enrolled,
    Unverified(String),
}

pub struct SharingPeer {
    pub id: String,
    pub label: String,
}

pub struct SharingFile {
    /// The registered path, even if its live name has a disabled suffix.
    pub name: String,
    pub disabled: bool,
    pub size: u64,
}

pub struct SharingPreview {
    control: SharingControl,
    // Only a local, explicitly requested source check can fill this map.
    recovery: Option<BTreeMap<String, in_place::Source>>,
    pub mods: usize,
    pub packs: usize,
    pub assets: usize,
    pub game_files: usize,
    pub candidates: usize,
    pub logical_savings_bytes: u64,
    pool_enabled: bool,
    // A display estimate alone cannot authorize a different game, file
    // object, release or pool policy by the time the player confirms.
    games: [ReviewedGame; 2],
    candidates_by_path: BTreeMap<String, ReviewedFile>,
}

impl SharingPreview {
    pub fn with_control(mut self, control: SharingControl) -> Self {
        self.control = control;
        self
    }
    pub fn enables_pool(&self) -> bool {
        !self.pool_enabled
    }
}

#[derive(PartialEq, Eq)]
struct ReviewedGame {
    id: String,
    name: String,
    directory: PathBuf,
    publication: Option<String>,
}
impl ReviewedGame {
    fn from_game(game: &LoadedInstance, directory: &Path) -> Self {
        Self {
            id: game.id().to_owned(),
            name: game.display_name().to_owned(),
            directory: directory.to_owned(),
            publication: game.last_publication().map(str::to_owned),
        }
    }
}
struct ReviewedFile {
    sha512: Option<[u8; 64]>,
    digest: String,
    sha1: String,
    bytes: u64,
    ids: [Identity; 2],
}
enum Approval {
    Pair(Box<SharingPreview>),
    Resume { enabled: bool },
}
impl Approval {
    fn was_enabled(&self) -> bool {
        match self {
            Self::Pair(p) => p.pool_enabled,
            Self::Resume { enabled } => *enabled,
        }
    }
}
fn stale_pair() -> CommandError {
    failure("游戏文件或共享设置已变化，请重新选择并核对。已完成的批次会保留。")
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    version: u32,
    enabled: bool,
    instances: BTreeMap<String, Enrollment>,
    objects: BTreeMap<String, Object>,
}

#[derive(Deserialize, Serialize)]
struct Enrollment {
    game: PathBuf,
    enabled: bool,
    files: BTreeMap<String, String>,
    opted_out: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    archive_hint: Option<PathBuf>,
}

#[derive(Deserialize, Serialize)]
struct Object {
    identity: Option<Identity>,
    size: u64,
    sha1: String,
    // Old pilot ledgers had one repair hint on the physical object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    release: Option<String>,
}

struct Projection {
    sha1: String,
    size: u64,
    names: Vec<String>,
    key: String,
    paths: Vec<PathBuf>,
    inputs: Vec<(CheckedFile, deployment::FileState, String)>,
}

fn failure(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, format!("受管共享：{e}"))
}

// Paths here name ordinary files only. Installation metadata, loader scripts,
// native extraction trees, loose resource pack folders and user data stay out.
pub(crate) fn runtime_path(s: &str) -> bool {
    if s.contains('\\') || ylmcl_core::SafeRelativePath::parse(s).is_err() {
        return false;
    }
    if let Some(rest) = s.strip_prefix("assets/objects/") {
        return rest
            .split_once('/')
            .is_some_and(|(prefix, digest)| hex(digest, 40) && prefix == &digest[..2]);
    }
    if let Some(rest) = s.strip_prefix("libraries/") {
        return rest.contains('/') && rest.ends_with(".jar");
    }
    if let Some(rest) = s.strip_prefix("versions/") {
        return rest
            .split_once('/')
            .is_some_and(|(version, file)| file.strip_suffix(".jar") == Some(version));
    }
    false
}

pub(crate) fn member_path(s: &str) -> bool {
    runtime_path(s) || (!s.contains('\\') && ylmcl_core::pack_repair::eligible(s))
}

fn managed_layout(instance: &LoadedInstance) -> bool {
    !instance.preserves_existing_layout() || managed_copy::is_copy(instance)
}
fn has_receipt(instance: &LoadedInstance) -> bool {
    managed_copy::is_copy(instance)
        || instance.last_publication().is_some()
        || instance.dir.join("pack-materials/index.json").is_file()
}

type Materials = BTreeMap<String, (String, u64)>;

fn runtime_materials(instance: &LoadedInstance, game: &Path) -> Result<Materials, CommandError> {
    use ylmcl_storage::revision;
    let Some(publication) = instance.last_publication() else {
        return managed_copy::materials(instance);
    };
    checked(game, &revision::head_path(instance.id()))?;
    checked(
        game,
        &revision::manifest_path(instance.id(), publication).map_err(failure)?,
    )?;
    let head = revision::read_head(game, instance.id())
        .map_err(failure)?
        .ok_or_else(stale_pair)?;
    if head.publication != publication || head.number != instance.document.install_revision {
        return Err(stale_pair());
    }
    let map = revision::current_materials(game, instance.id())
        .map_err(failure)?
        .ok_or_else(stale_pair)?;
    if revision::read_head(game, instance.id())
        .map_err(failure)?
        .as_ref()
        != Some(&head)
    {
        return Err(stale_pair());
    }
    let mut files = BTreeMap::new();
    for (path, material) in map {
        if !material.owned || !runtime_path(&path) || !hex(&material.sha1, 40) {
            continue;
        }
        if path.starts_with("assets/") && !path.ends_with(&material.sha1) {
            continue;
        }
        // Revisions carry digests, not lengths. Delay all game-file I/O
        // until after intersecting the two receipt maps and excluding claims.
        files.insert(path, (material.sha1, 0));
    }
    Ok(files)
}

fn issued(
    instance: &LoadedInstance,
    game: &Path,
) -> Result<(Option<String>, Materials), CommandError> {
    let (release, mut files) = if instance.dir.join("pack-materials/index.json").is_file() {
        let (release, files) = crate::modpack::sharing_release(instance)?;
        (Some(release), files)
    } else {
        (None, BTreeMap::new())
    };
    files.extend(runtime_materials(instance, game)?);
    Ok((release, files))
}

// Independently addressed assets have an official recovery URL. Other
// runtime artifacts require a separate validated copy in the download cache.
// Never link to that copy. Check its opened handle, link count and both digests.
pub(crate) fn recoverable(
    cache: Option<&Path>,
    path: &str,
    sha1: &str,
    size: u64,
    strong: &str,
) -> bool {
    if !runtime_path(path) || path.starts_with("assets/objects/") {
        return true;
    }
    let Some(cache) = cache else { return false };
    let Some(mut source) = CheckedFile::open(&cache.join(format!("{sha1}.blob"))).ok() else {
        return false;
    };
    source.state().is_ok_and(|s| s.links == 1 && s.len == size)
        && source
            .digest()
            .is_ok_and(|(weak, key)| weak == sha1 && key == strong)
}

fn hex(s: &str, size: usize) -> bool {
    s.len() == size
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

// Never follow a redirected component below the canonical launcher root.
fn checked(root: &Path, path: &Path) -> Result<PathBuf, CommandError> {
    checked_metadata(root, path).map(|(p, _)| p)
}

fn checked_metadata(
    root: &Path,
    path: &Path,
) -> Result<(PathBuf, Option<fs::Metadata>), CommandError> {
    let mut leaf = None;
    let mut out = root.to_owned();
    for part in path.components() {
        let std::path::Component::Normal(name) = part else {
            return Err(failure("路径越过受管根"));
        };
        out.push(name);
        match fs::symlink_metadata(&out) {
            Ok(m) => {
                #[cfg(windows)]
                let redirected =
                    std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0;
                #[cfg(not(windows))]
                let redirected = m.is_symlink();
                if redirected {
                    return Err(failure("路径含重解析点"));
                }
                leaf = Some(m);
            }
            Err(e) if e.kind() == ErrorKind::NotFound => leaf = None,
            Err(e) => return Err(failure(e)),
        }
    }
    Ok((out, leaf))
}

fn local(path: &Path) -> Result<PathBuf, CommandError> {
    let canonical = fs::canonicalize(path).map_err(failure)?;
    if cfg!(windows) && canonical.to_string_lossy().starts_with(r"\\?\UNC\") {
        return Err(failure("不支持网络目录"));
    }
    Ok(canonical)
}

/// The ordinary launch path stops at this single missing-marker probe. On
/// marked instances, do not follow a redirected or unfamiliar marker.
pub(crate) fn sharing_marker(game: &Path) -> Result<bool, CommandError> {
    match fs::symlink_metadata(game.join(MARK)) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(failure(e)),
        Ok(m) if !m.is_file() => return Err(failure("共享标记无法验证")),
        Ok(_) => {}
    }
    let mut proof = Vec::new();
    fs::File::open(checked(game, Path::new(MARK))?)
        .and_then(|file| file.take(64).read_to_end(&mut proof))
        .map_err(failure)?;
    if proof != MARK_BYTES {
        return Err(failure("共享标记无法验证"));
    }
    Ok(true)
}

fn enrollment<'a>(
    store: Option<&'a Store>,
    id: &str,
    game: &Path,
    marked: bool,
) -> Result<Option<&'a Enrollment>, CommandError> {
    let Some(store) = store else {
        return if marked {
            Err(failure("共享标记仍在，但找不到共享关系记录"))
        } else {
            Ok(None)
        };
    };
    let Some(row) = store.ledger.instances.get(id) else {
        return if marked {
            Err(failure("共享标记仍在，但总账中没有此实例的记录"))
        } else {
            Ok(None)
        };
    };
    if (!marked && !row.files.is_empty()) || checked(&store.data, &row.game)? != local(game)? {
        return Err(failure("共享记录与实例的当前目录或标记不符"));
    }
    Ok(Some(row))
}

// Global commands are explicit pool inspection, never part of ordinary
// startup. A ledger cannot report on marked instances missing from itself.
fn verify_registered_enrollments(data: &Path, store: Option<&Store>) -> Result<(), CommandError> {
    for instance in instances::load_registry(data)?.instances {
        if managed_layout(&instance) {
            let game = instance.game_dir();
            if sharing_marker(&game)? {
                enrollment(store, instance.id(), &game, true)?;
            }
        }
    }
    Ok(())
}

struct Store {
    data: PathBuf,
    dir: PathBuf,
    ledger: Ledger,
    _lease: FileLease,
}

impl Store {
    fn open(data: &Path, create: bool) -> Result<Option<Self>, CommandError> {
        Self::open_with_lease(data, create, false)
    }

    fn open_with_lease(
        data: &Path,
        create: bool,
        shared: bool,
    ) -> Result<Option<Self>, CommandError> {
        let data = local(data)?;
        Self::open_scoped(data, create, shared, false)
    }
    fn open_scoped(
        data: PathBuf,
        create: bool,
        shared: bool,
        external: bool,
    ) -> Result<Option<Self>, CommandError> {
        let dir = checked(
            &data,
            Path::new(if external {
                ".ylmcl/in-place-sharing"
            } else {
                POOL
            }),
        )?;
        let state = checked(&dir, Path::new("ledger.json"))?;
        if !create && !state.try_exists().map_err(failure)? {
            return Ok(None);
        }
        let lock = checked(&dir, Path::new("lease"))?;
        let lease = FileLease::try_acquire(&lock, shared)
            .map_err(failure)?
            .ok_or_else(|| failure("正在处理另一个共享操作，请稍后重试"))?;
        let ledger = match fs::File::open(state) {
            Ok(f) => {
                let mut bytes = Vec::new();
                f.take(MAX_BYTES + 1)
                    .read_to_end(&mut bytes)
                    .map_err(failure)?;
                if bytes.len() as u64 > MAX_BYTES {
                    return Err(failure("共享关系记录超出试点范围"));
                }
                let data: Ledger = serde_json::from_slice(&bytes).map_err(failure)?;
                if data.version != 1
                    || data.objects.iter().any(|(k, o)| {
                        !hex(k, 64)
                            || !hex(&o.sha1, 40)
                            || o.release
                                .as_deref()
                                .is_some_and(|release| !hex(release, 40))
                    })
                    || data.instances.values().any(|i| {
                        i.game.as_os_str().is_empty()
                            || i.game
                                .components()
                                .any(|c| !matches!(c, std::path::Component::Normal(_)))
                            || i.files
                                .iter()
                                .any(|(p, k)| !member_path(p) || !data.objects.contains_key(k))
                            || i.opted_out.iter().any(|p| !member_path(p))
                    })
                {
                    return Err(failure("共享关系记录无效或来自新版启动器"));
                }
                data
            }
            Err(e) if create && e.kind() == ErrorKind::NotFound => Ledger {
                version: 1,
                ..Default::default()
            },
            Err(e) => return Err(failure(e)),
        };
        if external
            && ledger
                .instances
                .iter()
                .any(|(id, row)| !in_place::valid_row(id, row))
        {
            return Err(failure("原目录共享记录包含无效位置，已停止操作"));
        }
        Ok(Some(Self {
            data,
            dir,
            ledger,
            _lease: lease,
        }))
    }

    fn save(&self) -> Result<(), CommandError> {
        let bytes = serde_json::to_vec(&self.ledger).map_err(failure)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(failure("共享关系记录超出试点范围"));
        }
        ylmcl_storage::write_atomic_blocking(checked(&self.dir, Path::new("ledger.json"))?, &bytes)
            .map_err(failure)
    }

    fn anchor(&self, key: &str) -> Result<PathBuf, CommandError> {
        checked(&self.dir, &Path::new("objects").join(key))
    }

    fn mark(&self, game: &Path) -> Result<(), CommandError> {
        ylmcl_storage::write_atomic_blocking(checked(game, Path::new(MARK))?, MARK_BYTES)
            .map_err(failure)
    }

    fn finish_leave(&self, id: &str, game: &Path) -> Result<(), CommandError> {
        let row = &self.ledger.instances[id];
        if row.enabled || !row.files.is_empty() {
            return Ok(());
        }
        let marked = sharing_marker(game)?;
        check_unregistered_mods(game, &BTreeSet::new(), true)?;
        if marked {
            fs::remove_file(checked(game, Path::new(MARK))?).map_err(failure)?;
        }
        Ok(())
    }

    fn settle_stage(&self, game: &Path, name: &str, key: &str) -> Result<(), CommandError> {
        let path = stage_name(game, name)?;
        match CheckedFile::open(&path) {
            Ok(file)
                if Some(file.state().map_err(failure)?.id) == self.ledger.objects[key].identity =>
            {
                drop(file);
                fs::remove_file(&path).map_err(failure)
            }
            Ok(_) => Err(failure("存在不属于部署记录的暂存文件，已保留")),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(failure(e)),
        }
    }

    fn settle_stages(&self) -> Result<(), CommandError> {
        for enrollment in self.ledger.instances.values() {
            let game = checked(&self.data, &enrollment.game)?;
            for (name, key) in &enrollment.files {
                self.settle_stage(&game, name, key)?;
            }
        }
        Ok(())
    }

    // Count actual aliases, not intended placements. A pending projection may
    // have been interrupted before its rename. A disable rename is not an exit.
    fn aliases(&self, key: &str, id: Identity) -> Result<u64, CommandError> {
        let mut names = 1;
        for enrollment in self.ledger.instances.values() {
            let game = checked(&self.data, &enrollment.game)?;
            for (name, k) in &enrollment.files {
                if k == key {
                    for (_, _, file) in names_for(&game, name)? {
                        if file.state().map_err(failure)?.id == id {
                            names += 1;
                        }
                    }
                }
            }
        }
        Ok(names)
    }

    fn verify(&self, key: &str) -> Result<Identity, CommandError> {
        let names = self.ledger.objects[key]
            .identity
            .map(|id| self.aliases(key, id))
            .transpose()?
            .unwrap_or(1);
        self.verify_anchor(key, names)
    }

    fn verify_anchor(&self, key: &str, names: u64) -> Result<Identity, CommandError> {
        let object = &self.ledger.objects[key];
        let anchor = self.anchor(key)?;
        if !deployment::protected(&anchor).map_err(failure)? {
            return Err(failure(format!(
                "共享对象 {key} 写保护已改变；请拆分或修复"
            )));
        }
        let mut file = CheckedFile::open(&anchor).map_err(failure)?;
        let seen = file.state().map_err(failure)?;
        if object.identity != Some(seen.id)
            || !file.eligible_volume()
            || object.size != seen.len
            || names != seen.links
            || file.digest().map_err(failure)?.1 != key
        {
            return Err(failure(format!(
                "共享对象 {key} 的来源、链接数或内容不符；不会启动或继续复用"
            )));
        }
        Ok(seen.id)
    }

    // One pass over relations. Only resolve paths for objects this JVM can
    // load. A known, interrupted staging link is not executable; count it
    // without turning startup into a pool-wide write/cleanup operation.
    fn audit_launch_objects(&self, active: BTreeMap<&str, Identity>) -> Result<(), CommandError> {
        if active.is_empty() {
            return Ok(());
        }
        let mut aliases = BTreeMap::<&str, u64>::new();
        for enrollment in self.ledger.instances.values() {
            let mut game = None;
            for (name, key) in &enrollment.files {
                let Some(id) = active.get(key.as_str()) else {
                    continue;
                };
                let game = match &game {
                    Some(game) => game,
                    None => game.insert(checked(&self.data, &enrollment.game)?),
                };
                let count = aliases.entry(key).or_insert(1);
                for (_, _, f) in names_for(game, name)? {
                    if f.state().map_err(failure)?.id == *id {
                        *count += 1;
                    }
                }
                match CheckedFile::open(&stage_name(game, name)?) {
                    Ok(f) if f.state().map_err(failure)?.id == *id => *count += 1,
                    Ok(_) => {}
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => return Err(failure(e)),
                }
            }
        }
        for key in active.keys() {
            self.verify_anchor(key, aliases.get(key).copied().unwrap_or(1))?;
        }
        Ok(())
    }

    fn report(&self, audit: bool) -> Result<SharingReport, CommandError> {
        let mut r = SharingReport {
            audited: audit,
            enabled: self.ledger.enabled,
            enrolled_instances: self.ledger.instances.len(),
            free_bytes: deployment::available_space(&self.dir).map_err(failure)?,
            ..Default::default()
        };
        r.ledger_bytes = fs::metadata(self.dir.join("ledger.json"))
            .map_err(failure)?
            .len();
        let mut active = BTreeMap::<&str, u64>::new();
        for (instance, enrollment) in &self.ledger.instances {
            let game = checked(&self.data, &enrollment.game)?;
            if (!self.ledger.enabled || !enrollment.enabled)
                && enrollment.files.is_empty()
                && checked(&game, Path::new(MARK))?
                    .try_exists()
                    .map_err(failure)?
            {
                r.pending_finalize += 1;
            }
            let mut row = InstanceSharing {
                enabled: enrollment.enabled,
                opted_out: enrollment.opted_out.len(),
                pending_paths: enrollment.files.len(),
                ..Default::default()
            };
            for (index, (name, key)) in enrollment.files.iter().enumerate() {
                match names_for(&game, name) {
                    Ok(names) => {
                        for (_, _, file) in names {
                            let state = file.state().map_err(failure)?;
                            if Some(state.id) == self.ledger.objects[key].identity {
                                r.remaining += 1;
                                r.remaining_copy_bytes += state.len;
                                row.remaining += 1;
                                row.remaining_copy_bytes += state.len;
                                if index < BATCH {
                                    row.next_batch_peak_bytes += exit_payload_bytes(state.len);
                                }
                                *active.entry(key.as_str()).or_default() += 1;
                            } else if state.links > 1 {
                                r.issues.push(format!("{instance} / {name}：未知文件别名"));
                            }
                        }
                    }
                    Err(e) => r.issues.push(format!("{instance} / {name}：{}", e.message)),
                }
            }
            r.instances.insert(instance.clone(), row);
        }
        for (key, object) in &self.ledger.objects {
            let allocation = (|| {
                let seen = CheckedFile::open(&self.anchor(key)?)
                    .and_then(|f| f.state())
                    .map_err(failure)?;
                let names = active.get(key.as_str()).copied().unwrap_or(0);
                if object.identity != Some(seen.id)
                    || object.size != seen.len
                    || seen.links != names + 1
                {
                    return Err(failure(format!(
                        "共享对象 {key} 的文件身份、长度或链接数不符"
                    )));
                }
                if audit {
                    self.verify_anchor(key, names + 1)?;
                }
                Ok(seen.allocated)
            })();
            if let Err(e) = allocation {
                let owners = self
                    .ledger
                    .instances
                    .iter()
                    .filter_map(|(id, row)| {
                        row.files.values().any(|k| k == key).then_some(id.as_str())
                    })
                    .collect::<Vec<_>>();
                r.issues.push(format!(
                    "{}；已知影响实例：{}",
                    e.message,
                    owners.join(", ")
                ));
            } else if let Ok(Some(allocated)) = allocation {
                match active.get(key.as_str()) {
                    Some(count) => {
                        r.saved_file_allocation_bytes += count.saturating_sub(1) * allocated
                    }
                    None => r.unused_anchor_allocation_bytes += allocated,
                }
            }
        }
        Ok(r)
    }
}

fn names_for(game: &Path, name: &str) -> Result<Vec<(String, PathBuf, CheckedFile)>, CommandError> {
    let mut files = Vec::new();
    for path in std::iter::once(name.to_owned())
        .chain((!runtime_path(name)).then(|| format!("{name}.disabled")))
    {
        let target = checked(game, Path::new(&path))?;
        match CheckedFile::open(&target) {
            Ok(f) => files.push((path, target, f)),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(failure(e)),
        }
    }
    Ok(files)
}

pub(crate) fn is_deployment_stage(name: &str) -> bool {
    name.strip_prefix(STAGE_NAME_PREFIX)
        .is_some_and(|key| hex(key, 40))
}

fn stage_name(game: &Path, name: &str) -> Result<PathBuf, CommandError> {
    checked(
        game,
        &Path::new(name)
            .parent()
            .ok_or_else(stale_pair)?
            .join(format!(
                "{STAGE_NAME_PREFIX}{}",
                ylmcl_storage::sha1_hex(name.as_bytes())
            )),
    )
}

fn visible_game(
    data: &Path,
    instance: &LoadedInstance,
) -> Result<(PathBuf, PathBuf), CommandError> {
    if !managed_layout(instance) {
        return Err(failure("请先从原目录创建受管副本"));
    }
    let game = local(&instance.game_dir())?;
    let relative = game.strip_prefix(data).map_err(failure)?.to_owned();
    if relative.as_os_str().is_empty() {
        return Err(failure("不能共享整个启动器数据目录"));
    }
    checked(data, &relative)?;
    Ok((game, relative))
}

struct PairMaterials {
    same_release: bool,
    files: Vec<(String, (String, u64))>,
}

fn paired_materials(
    left: &LoadedInstance,
    right: &LoadedInstance,
    games: [&Path; 2],
    ledger: Option<&Ledger>,
) -> Result<PairMaterials, CommandError> {
    if games[0] == games[1] {
        return Err(failure("请选择两个独立实例"));
    }
    let (left_release, a) = issued(left, games[0])?;
    let (right_release, b) = issued(right, games[1])?;
    let claims = [
        crate::addons::claims(games[0])?.1,
        crate::addons::claims(games[1])?.1,
    ];
    let enrolled =
        [left.id(), right.id()].map(|id| ledger.and_then(|ledger| ledger.instances.get(id)));
    if enrolled.iter().flatten().any(|row| !row.enabled) {
        return Err(failure(
            "有实例已经退出共享；要重新参与，请先明确允许再次共享",
        ));
    }
    let common = a.into_iter().filter(|(name, identity)| {
        b.get(name) == Some(identity)
            && !claims
                .iter()
                .any(|paths| paths.contains(&name.to_ascii_lowercase()))
            && !enrolled
                .iter()
                .flatten()
                .any(|row| row.opted_out.contains(name))
    });
    let mut files = Vec::new();
    for (name, (sha, recorded)) in common {
        let bytes = if runtime_path(&name) {
            let p = checked(games[0], Path::new(&name))?;
            match fs::symlink_metadata(p) {
                Ok(m) if m.is_file() && m.len() > 0 => m.len(),
                Ok(_) => continue,
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => return Err(failure(e)),
            }
        } else {
            recorded
        };
        files.push((name, (sha, bytes)));
    }
    Ok(PairMaterials {
        same_release: left_release.is_some() && left_release == right_release,
        files,
    })
}

fn project_pair(
    store: &mut Store,
    left: LoadedInstance,
    right: LoadedInstance,
    archive: Option<&Path>,
    review: Option<&SharingPreview>,
    cache: Option<&Path>,
    automatic: bool,
) -> Result<SharingReport, CommandError> {
    if !cfg!(windows) || (!store.ledger.enabled && review.is_none()) {
        return Err(failure("请先显式开启全局试点（仅本机 NTFS）"));
    }
    let (left_game, left_path) = visible_game(&store.data, &left)?;
    let (right_game, right_path) = visible_game(&store.data, &right)?;
    if review.is_some_and(|p| {
        p.games
            != [
                ReviewedGame::from_game(&left, &left_game),
                ReviewedGame::from_game(&right, &right_game),
            ]
            || p.candidates_by_path.is_empty()
    }) {
        return Err(stale_pair());
    }
    enrollment(
        Some(store),
        left.id(),
        &left_game,
        sharing_marker(&left_game)?,
    )?;
    enrollment(
        Some(store),
        right.id(),
        &right_game,
        sharing_marker(&right_game)?,
    )?;
    let materials = paired_materials(
        &left,
        &right,
        [&left_game, &right_game],
        Some(&store.ledger),
    )?;
    // Back-compatible optional hint; a repair verifies it against its own
    // release. No archive read or existence check happens during deployment.
    let archive = archive
        .map(std::path::absolute)
        .transpose()
        .map_err(failure)?;
    let roots = [
        (left.id(), left_game, left_path),
        (right.id(), right_game, right_path),
    ];
    store.settle_stages()?;
    // Use the volume of the existing pool lease. Creating a ledger just
    // to query its volume would make a failed first approval persistent.
    let pool_volume = deployment::observe_usage(&store.dir.join("lease"))
        .map_err(failure)?
        .id;
    let mut projected = 0;
    let mut pending = Vec::new();
    let mut accepted = 0usize;
    let checkpoint = |completed: usize, writing: bool| -> Result<(), CommandError> {
        if let Some(plan) = review {
            if plan.control.cancelled() {
                return Err(failure(format!(
                    "已停止，已完成 {completed} 组。其余文件未处理。"
                )));
            }
            let total = plan.candidates_by_path.len();
            plan.control.report(if writing {
                SharingProgress::Linking {
                    done: completed,
                    total,
                }
            } else {
                SharingProgress::Checking {
                    done: completed,
                    total,
                }
            });
        }
        Ok(())
    };
    for (name, (sha, size)) in materials.files {
        checkpoint(accepted - pending.len(), false)?;
        if automatic
            && store
                .ledger
                .instances
                .get(left.id())
                .is_some_and(|r| r.files.contains_key(&name))
        {
            continue;
        }
        let expected = review.and_then(|v| v.candidates_by_path.get(&name));
        if review.is_some() && expected.is_none() {
            continue;
        }
        if expected.is_some_and(|p| p.sha1 != sha || p.bytes != size) {
            return Err(stale_pair());
        }
        let paths = roots
            .iter()
            .map(|(_, game, _)| checked(game, Path::new(&name)))
            .collect::<Result<Vec<_>, _>>()?;
        let mut inputs = Vec::new();
        for path in &paths {
            let mut f = match CheckedFile::open(path) {
                Ok(file) => file,
                Err(e) if e.kind() == ErrorKind::NotFound => break,
                Err(e) => return Err(failure(e)),
            };
            let seen = f.state().map_err(failure)?;
            if !seen.id.same_volume(pool_volume) {
                return Err(failure("部署对象与两个游戏必须在同一 NTFS 卷"));
            }
            if seen.len != size || !f.eligible_volume() {
                break;
            }
            let (actual, key) = f.digest().map_err(failure)?;
            if actual != sha {
                break;
            }
            inputs.push((f, seen, key));
        }
        if inputs.len() != 2 || inputs[0].2 != inputs[1].2 {
            if review.is_some() {
                return Err(stale_pair());
            }
            continue;
        }
        if expected.is_some_and(|p| p.ids != [inputs[0].1.id, inputs[1].1.id]) {
            return Err(stale_pair());
        }
        let key = inputs[0].2.clone();
        if expected.is_some_and(|e| e.digest != key) || !recoverable(cache, &name, &sha, size, &key)
        {
            if review.is_some() {
                return Err(stale_pair());
            }
            continue;
        }
        let old_id = store.ledger.objects.get(&key).and_then(|o| o.identity);
        // Refuse aliases outside this game's recorded deployment.
        if inputs.iter().enumerate().any(|(i, (_, s, _))| {
            s.links != 1
                && (Some(s.id) != old_id
                    || store
                        .ledger
                        .instances
                        .get(roots[i].0)
                        .and_then(|r| r.files.get(&name))
                        != Some(&key))
        }) {
            if review.is_some() {
                return Err(stale_pair());
            }
            continue;
        }
        if inputs.iter().all(|(_, seen, _)| Some(seen.id) == old_id) {
            if review.is_some() {
                return Err(stale_pair());
            }
            continue;
        }
        if roots.iter().any(|(id, _, _)| {
            store
                .ledger
                .instances
                .get(*id)
                .and_then(|row| row.files.get(&name))
                .is_some_and(|k| k != &key)
        }) {
            return Err(failure("该文件已有其他部署记录，请先拆分"));
        }
        pending.push(Projection {
            names: vec![name; 2],
            key,
            sha1: sha,
            size,
            paths,
            inputs,
        });
        accepted += 1;
        if pending.len() == BATCH {
            checkpoint(accepted - pending.len(), true)?;
            if projected == 0 {
                start_pair(store, &roots, archive.as_deref(), materials.same_release)?;
            }
            projected += commit_batch(store, &mut pending, &roots)?;
        }
    }
    if review.is_some_and(|p| accepted != p.candidates_by_path.len()) {
        return Err(stale_pair());
    }
    if !pending.is_empty() {
        checkpoint(accepted - pending.len(), true)?;
        if projected == 0 {
            start_pair(store, &roots, archive.as_deref(), materials.same_release)?;
        }
        projected += commit_batch(store, &mut pending, &roots)?;
    }
    if projected > 0 && !store.ledger.enabled {
        store.ledger.enabled = true;
        store.save()?;
    }
    let mut report = store.report(false)?;
    report.projected = projected;
    Ok(report)
}

type PairRoots<'a> = [(&'a str, PathBuf, PathBuf); 2];

/// The first verified batch owns a recovery record before any alias can
/// appear. Rejecting the preview before this point leaves both games alone.
fn start_pair(
    store: &mut Store,
    roots: &[(&str, PathBuf, PathBuf)],
    archive: Option<&Path>,
    same_release: bool,
) -> Result<(), CommandError> {
    for (position, (id, _, relative)) in roots.iter().enumerate() {
        let row = store
            .ledger
            .instances
            .entry((*id).into())
            .or_insert_with(|| Enrollment {
                game: relative.clone(),
                enabled: true,
                files: BTreeMap::new(),
                opted_out: BTreeSet::new(),
                archive_hint: None,
            });
        if row.game != *relative || !row.enabled {
            return Err(failure("该实例已经退出共享，请保留其选择"));
        }
        if archive.is_some() && (position == 0 || same_release) {
            row.archive_hint = archive.map(Path::to_owned);
        }
    }
    store.save()?;
    for (_, game, _) in roots {
        if !sharing_marker(game)? {
            store.mark(game)?;
        }
    }
    fs::create_dir_all(checked(&store.dir, Path::new("objects"))?).map_err(failure)
}

fn commit_batch(
    store: &mut Store,
    pending: &mut Vec<Projection>,
    roots: &[(&str, PathBuf, PathBuf)],
) -> Result<usize, CommandError> {
    for item in pending.iter() {
        if roots.len() < 2
            || item.inputs.len() != roots.len()
            || item.names.len() != roots.len()
            || item.paths.len() != roots.len()
        {
            return Err(stale_pair());
        }
        for ((_, dir, _), (name, path)) in roots.iter().zip(item.names.iter().zip(&item.paths)) {
            if !member_path(name) || checked(dir, Path::new(name))? != *path {
                return Err(stale_pair());
            }
        }
        let object = store
            .ledger
            .objects
            .entry(item.key.clone())
            .or_insert_with(|| Object {
                identity: None,
                size: item.size,
                sha1: item.sha1.clone(),
                source: None,
                release: None,
            });
        for (((id, _, _), (_, state, _)), name) in roots.iter().zip(&item.inputs).zip(&item.names) {
            if Some(state.id) != object.identity {
                store
                    .ledger
                    .instances
                    .get_mut(*id)
                    .expect("pair registered")
                    .files
                    .insert(name.clone(), item.key.clone());
            }
        }
    }
    // Two durable barriers per batch: first own the intended names and any
    // new anchor paths, then own every new file identity before publishing
    // aliases. A crash anywhere between these barriers is resumable.
    store.save()?;
    let mut newly_sealed = BTreeSet::new();
    for item in pending.iter_mut() {
        let key = &item.key;
        if store.ledger.objects[key].identity.is_some() {
            continue;
        }
        let anchor = store.anchor(key)?;
        let seen = if anchor.try_exists().map_err(failure)? {
            if !deployment::protected(&anchor).map_err(failure)? {
                return Err(failure("未完成的共享对象无写保护"));
            }
            let mut f = CheckedFile::open(&anchor).map_err(failure)?;
            let seen = f.state().map_err(failure)?;
            if seen.links != 1 || f.digest().map_err(failure)?.1 != *key {
                return Err(failure("未完成的共享对象状态有冲突"));
            }
            seen
        } else {
            deployment::seal(&mut item.inputs[0].0, &anchor, key).map_err(failure)?
        };
        store.ledger.objects.get_mut(key).unwrap().identity = Some(seen.id);
        newly_sealed.insert(key.clone());
    }
    if !newly_sealed.is_empty() {
        store.save()?;
    }
    let mut verified = BTreeMap::new();
    let mut count = 0;
    for item in pending.drain(..) {
        let physical = if let Some(id) = verified.get(&item.key) {
            *id
        } else {
            let id = if newly_sealed.contains(&item.key) {
                store.verify_anchor(&item.key, 1)?
            } else {
                store.verify(&item.key)?
            };
            verified.insert(item.key.clone(), id);
            id
        };
        let anchor = store.anchor(&item.key)?;
        for (((path, (_, state, _)), (_, game, _)), name) in item
            .paths
            .iter()
            .zip(&item.inputs)
            .zip(roots)
            .zip(&item.names)
        {
            if state.id != physical {
                deployment::project(&anchor, path, &stage_name(game, name)?, physical, state.id)
                    .map_err(failure)?;
                count += 1;
            }
        }
    }
    Ok(count)
}

fn collect(store: &mut Store) -> Result<SharingReport, CommandError> {
    store.settle_stages()?;
    let mut stale = Vec::new();
    for (instance, row) in &store.ledger.instances {
        let game = checked(&store.data, &row.game)?;
        for (name, key) in &row.files {
            let id = store.ledger.objects[key].identity;
            let observed = names_for(&game, name)?;
            let mut independent = true;
            for (_, _, file) in observed {
                let state = file.state().map_err(failure)?;
                independent &= state.links == 1 && Some(state.id) != id;
            }
            if independent {
                stale.push((instance.clone(), name.clone()));
            }
        }
    }
    for (id, name) in stale {
        store
            .ledger
            .instances
            .get_mut(&id)
            .unwrap()
            .files
            .remove(&name);
    }
    store.save()?;
    let used = store
        .ledger
        .instances
        .values()
        .flat_map(|row| row.files.values().cloned())
        .collect::<BTreeSet<_>>();
    let mut reclaimed = 0;
    let removable = store
        .ledger
        .objects
        .keys()
        .filter(|key| !used.contains(*key))
        .cloned()
        .collect::<Vec<_>>();
    for key in removable {
        let path = store.anchor(&key)?;
        match CheckedFile::open(&path) {
            Ok(f) => {
                let seen = f.state().map_err(failure)?;
                if seen.links != 1 || Some(seen.id) != store.ledger.objects[&key].identity {
                    continue;
                }
                drop(f);
                if store.verify(&key).is_err() {
                    continue;
                }
                // Open read-only with delete sharing; no write permission changes.
                fs::remove_file(&path).map_err(failure)?;
                reclaimed += 1;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(failure(e)),
        }
        store.ledger.objects.remove(&key);
    }
    store.save()?;
    let mut report = store.report(false)?;
    report.reclaimed = reclaimed;
    Ok(report)
}

// A batch holds the independent replacements and rollback copies at once.
fn exit_payload_bytes(len: u64) -> u64 {
    len.saturating_mul(2)
}

fn fits_exit_batch(free: Option<u64>, planned: u64, next: u64) -> bool {
    free.is_none_or(|free| planned.saturating_add(next) <= free)
}

fn detach_error(error: StorageError) -> CommandError {
    match &error {
        StorageError::Io { source, .. } | StorageError::AtomicReplace { source, .. }
            if source.kind() == ErrorKind::StorageFull =>
        {
            failure("本卷空间不足，本批未完成。已经完成的批次保留；释放空间后可继续。")
        }
        _ => failure(error),
    }
}

async fn detach(
    data: &Path,
    coordination: &SharedCoordination,
    id: &str,
    one: Option<String>,
    keep_changed: bool,
) -> Result<SharingReport, CommandError> {
    let instance = instances::load(data, id)?;
    let _guard = GameWriteGuard::acquire(
        coordination,
        SessionScope::for_instance(&instance),
        BusyOwner::Install("解除共享".into()),
    )?;
    let (game, _) = in_place::location(data, &instance)?;
    let marked = sharing_marker(&game)?;
    if !marked {
        // A repeated Leave is a no-op only after observing the actual names.
        // It still does not open a pool unrelated to this instance.
        check_unregistered_mods(&game, &BTreeSet::new(), true)?;
        return if one.is_none() {
            Ok(SharingReport::default())
        } else {
            Err(failure("此实例没有需要拆分的受管文件"))
        };
    }
    let mut store = in_place::store(data, &instance, false)?;
    enrollment(store.as_ref(), id, &game, true)?;
    let store = store.as_mut().expect("marked enrollment requires a ledger");
    let row = store
        .ledger
        .instances
        .get_mut(id)
        .expect("enrollment just checked");
    if let Some(name) = &one {
        if !member_path(name) || !row.files.contains_key(name) {
            return Err(failure("请选择已登记的受管文件"));
        }
        row.opted_out.insert(name.clone());
    } else {
        row.enabled = false;
    }
    let targets = row
        .files
        .iter()
        .filter(|(name, _)| one.as_ref().is_none_or(|s| s == *name))
        .take(BATCH)
        .map(|(a, b)| (a.clone(), b.clone()))
        .collect::<Vec<_>>();
    store.save()?;
    if targets.is_empty() {
        store.finish_leave(id, &game)?;
        return store.report(false);
    }
    let _install = ylmcl_orchestrator::lock_client_root(&game)
        .await
        .map_err(crate::install_events::install_error)?;
    // Recovery under the root lock can free abandoned staging before this check.
    let free = deployment::available_space(&game).map_err(failure)?;
    let mut planned_bytes = 0_u64;
    let mut planned = Vec::new();
    for (name, key) in targets {
        let object = &store.ledger.objects[&key];
        let mut members = Vec::new();
        let mut bytes = 0_u64;
        for (path, source, f) in names_for(&game, &name)? {
            let seen = f.state().map_err(failure)?;
            if Some(seen.id) != object.identity {
                if seen.links > 1 {
                    return Err(failure(format!("{path} 存在未知别名，未修改")));
                }
                continue;
            }
            bytes = bytes.saturating_add(exit_payload_bytes(seen.len));
            members.push((path, source, f, seen));
        }
        if !fits_exit_batch(free, planned_bytes, bytes) {
            if planned.is_empty() {
                let free = free.expect("a limited batch has a free-space estimate");
                return Err(failure(format!(
                    "本卷空间不足：下一项及临时回退约需 {bytes} 字节，当前可用 {free} 字节。已停止新增共享；释放空间后可继续。"
                )));
            }
            break;
        }
        // Remove only this batch's interrupted aliases, never a peer's.
        store.settle_stage(&game, &name, &key)?;
        planned_bytes += bytes;
        planned.push((name, key, members));
    }

    let mut tx = InstallTransaction::begin(&game)
        .await
        .map_err(detach_error)?;
    let mut clear = Vec::with_capacity(planned.len());
    let mut detached = 0;
    let staged = async {
        for (name, key, members) in planned {
            let object = &store.ledger.objects[&key];
            for (path, source, mut f, seen) in members {
                let relative = Path::new(&path);
                if keep_changed && one.is_some() {
                    // Keep actual bytes, not the distribution default.
                    let (sha, _) = f.digest().map_err(failure)?;
                    tx.stage_independent(
                        relative,
                        Integrity::sha1(&sha, Some(seen.len)).map_err(failure)?,
                    )
                    .await
                    .map_err(detach_error)?;
                } else {
                    // Verify both digests while copying, without another read.
                    let integrity =
                        Integrity::sha1(&object.sha1, Some(object.size)).map_err(failure)?;
                    if let Err(error) = tx
                        .stage_path(relative, &source, integrity, Some(&key))
                        .await
                    {
                        return Err(match error {
                            StorageError::ChecksumMismatch { .. }
                            | StorageError::SizeMismatch { .. } => failure(format!(
                                "{path} 已改变；如要保留现有内容，请单独将此文件转为独立文件。"
                            )),
                            error => detach_error(error),
                        });
                    }
                    tx.require_current(relative, Some(object.sha1.clone()))
                        .map_err(failure)?;
                }
                tx.require_observed_file(relative, seen.id)
                    .map_err(failure)?;
                detached += 1;
            }
            clear.push(name);
        }
        if detached != 0 {
            tx.stage_json(".ylmcl/sharing-detached.json", &clear)
                .await
                .map_err(detach_error)?;
        }
        Ok(())
    }
    .await;
    if let Err(error) = staged {
        tx.abort().await.map_err(detach_error)?;
        return Err(error);
    }
    if detached > 0 {
        tx.commit_retained()
            .await
            .map_err(detach_error)?
            .cleanup()
            .await
            .map_err(failure)?;
    } else {
        tx.abort().await.map_err(detach_error)?;
    }
    let row = store.ledger.instances.get_mut(id).unwrap();
    for name in clear {
        row.files.remove(&name);
    }
    store.save()?;
    store.finish_leave(id, &game)?;
    let mut result = store.report(false)?;
    result.detached = detached;
    Ok(result)
}

/// A player-selected JAR replacement is now independent storage. Persist
/// that choice before changing the directory entry. If publication fails,
/// the old alias stays valid; the preference only prevents future projection.
/// Call under the existing game-writer guard.
pub(crate) fn remember_local_replacement(
    data: &Path,
    instance: &str,
    game: &Path,
    relative: &str,
) -> Result<(), CommandError> {
    if !member_path(relative) || !sharing_marker(game)? {
        return Ok(());
    }
    let owner = instances::load(data, instance)?;
    let (expected, _) = in_place::location(data, &owner)?;
    if local(game)? != expected {
        return Err(stale_pair());
    }
    let local_name;
    let relative = if owner.is_local() {
        local_name = game
            .strip_prefix(owner.game_dir())
            .ok()
            .and_then(|dir| Path::new(relative).strip_prefix(dir).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|| relative.to_owned());
        local_name.as_str()
    } else {
        relative
    };
    let Some(mut store) = in_place::store(data, &owner, false)? else {
        return Err(failure("找不到共享关系记录"));
    };
    let row = store
        .ledger
        .instances
        .get_mut(instance)
        .ok_or_else(|| failure("找不到实例共享关系记录"))?;
    if checked(&store.data, &row.game)? != local(game)? {
        return Err(failure("实例的运行目录已改变"));
    }
    // Windows accepts a different spelling of the same existing JAR name.
    // Persist using the release's registered spelling, not the source name.
    let relative_folded = relative.to_lowercase();
    if let Some(path) = row
        .files
        .keys()
        .find(|path| path.to_lowercase() == relative_folded)
    {
        if row.opted_out.insert(path.clone()) {
            store.save()?;
        }
    }
    Ok(())
}

async fn repair(
    service: &AppService,
    data: &Path,
    coordination: &SharedCoordination,
    id: &str,
    name: String,
    archive: Option<PathBuf>,
    keep_changed: bool,
) -> Result<SharingReport, CommandError> {
    if !member_path(&name) {
        return Err(failure("请选择已登记的受管文件"));
    }
    let instance = instances::load(data, id)?;
    let _guard = GameWriteGuard::acquire(
        coordination,
        SessionScope::for_instance(&instance),
        BusyOwner::Install("独立修复共享文件".into()),
    )?;
    let mut store =
        in_place::store(data, &instance, false)?.ok_or_else(|| failure("缺少共享记录"))?;
    let (game, relative) = in_place::location(data, &instance)?;
    let row = store
        .ledger
        .instances
        .get(id)
        .filter(|row| row.game == relative)
        .ok_or_else(|| failure("实例不在试点记录中"))?;
    let key = row
        .files
        .get(&name)
        .ok_or_else(|| failure("该文件不是已登记的共享文件"))?
        .clone();
    if crate::addons::claims(&game)?
        .1
        .contains(&name.to_ascii_lowercase())
    {
        return Err(failure("附加内容正在管理此路径，请用原有附加内容流程"));
    }
    store.settle_stage(&game, &name, &key)?;
    let object = &store.ledger.objects[&key];
    let runtime = runtime_path(&name) || instance.is_local();
    let member = if instance.is_local() {
        None
    } else if runtime {
        if runtime_materials(&instance, &game)?
            .get(&name)
            .is_none_or(|(sha, _)| sha != &object.sha1)
        {
            return Err(failure("安装记录已改变，请先检查游戏文件"));
        }
        None
    } else {
        Some(crate::modpack::sharing_member(
            &instance,
            &name,
            &object.sha1,
            object.size,
        )?)
    };
    let pool = store.dir.clone();
    let hint = row.archive_hint.clone().or_else(|| {
        (object.release.as_deref() == Some(&member.as_ref()?.release))
            .then(|| object.source.clone())
            .flatten()
    });
    let local_archive = instance.dir.join("pack-materials/source.pack");
    let original = instance.dir.join("pack-materials/blobs").join(&object.sha1);
    let _install = ylmcl_orchestrator::lock_client_root(&game)
        .await
        .map_err(crate::install_events::install_error)?;
    let mut found = names_for(&game, &name)?;
    if found.len() != 1 {
        return Err(failure("原文件已缺失或状态不唯一，请先核对游戏文件"));
    }
    let (relative, path, mut file) = found.pop().unwrap();
    let seen = file.state().map_err(failure)?;
    if Some(seen.id) != object.identity {
        return Err(failure("已有外部独立替换或未知别名，未覆盖玩家文件"));
    }
    let (current_sha, current_strong) = file.digest().map_err(failure)?;
    let size = object.size;
    let sha = object.sha1.clone();
    // A crash after repairing the bytes must not silently re-enroll them.
    store
        .ledger
        .instances
        .get_mut(id)
        .unwrap()
        .opted_out
        .insert(name.clone());
    store.save()?;
    // Downloads and archive reads are not pool mutations. Keep only this
    // instance's writer lease while obtaining its own replacement.
    drop(store);
    let mut tx = InstallTransaction::begin(&game).await.map_err(failure)?;
    let part = tx.scratch_dir().join("original-member");
    let material = async {
        if instance.is_local() && archive.is_none() {
            return in_place::restore(service, &sha, &key, size, &part).await;
        }
        let hash = ylmcl_storage::FileHash::sha1(&sha);
        let asset_url = name.starts_with("assets/objects/").then(|| {
            format!(
                "https://resources.download.minecraft.net/{}/{sha}",
                &sha[..2]
            )
        });
        let url = asset_url
            .as_deref()
            .or_else(|| member.as_ref().and_then(|m| m.url.as_deref()));
        let local_file = if runtime {
            archive.clone()
        } else if archive.is_none() && original.is_file() {
            Some(original)
        } else {
            None
        };
        let acquire = if archive.is_none() && local_file.is_none() {
            let available =
                crate::modpack::RepairAcquisition::discover(service, &game, [hash.clone()]).await?;
            available.may_supply(&hash, url).then_some(available)
        } else {
            None
        };
        if let Some(source) = local_file {
            let dest = part.clone();
            tokio::task::spawn_blocking(move || {
                let mut input = deployment::open_independent_source(&source)
                    .map_err(failure)?
                    .take(size.saturating_add(1));
                if let Some(p) = dest.parent() {
                    fs::create_dir_all(p).map_err(failure)?;
                }
                let mut out = fs::File::create_new(dest).map_err(failure)?;
                if std::io::copy(&mut input, &mut out).map_err(failure)? != size {
                    return Err(failure("提供的原文件长度不符"));
                }
                out.sync_all().map_err(failure)
            })
            .await
            .map_err(failure)??;
        } else if let Some(acquire) = acquire {
            acquire
                .materialize(service, hash, size, url, &part)
                .await
                .map_err(|e| {
                    failure(format!(
                        "无法取得 {name}：{}。可重试或提供本实例原包。",
                        e.message
                    ))
                })?;
        } else {
            let member = member
                .ok_or_else(|| failure("没有独立的修复材料。请提供原文件，或使用补全游戏文件。"))?;
            let archive = archive
                .or_else(|| local_archive.is_file().then_some(local_archive))
                .or(hint)
                .ok_or_else(|| failure(format!("无法取得 {name}，请重新下载或提供本实例原包")))?;
            let entry = member.entry.ok_or_else(|| {
                failure(format!("{name} 不在原包内，且当前没有可用的下载或独立供体"))
            })?;
            let dest = part.to_path_buf();
            tokio::task::spawn_blocking(move || {
                let archive = local(&archive)?;
                if archive.starts_with(&pool)
                    || archive.starts_with(&game)
                    || !deployment::open_independent_source(&archive).is_ok()
                {
                    return Err(failure("请选择独立的原发行档案"));
                }
                fs::create_dir_all(dest.parent().expect("private part parent")).map_err(failure)?;
                let mut pack =
                    ylmcl_orchestrator::zip::VerifiedPackSource::open(&archive, &member.release)
                        .map_err(failure)?
                        .into_archive()
                        .map_err(failure)?;
                pack.copy_member(&entry, &dest, size).map_err(failure)
            })
            .await
            .map_err(failure)??;
        }
        let dest = part.clone();
        let strong = key.clone();
        if tokio::task::spawn_blocking(move || CheckedFile::open(&dest)?.digest())
            .await
            .map_err(failure)?
            .map_err(failure)?
            .1
            != strong
        {
            return Err(failure("独立修复材料与部署证据不同"));
        }
        Ok::<_, CommandError>(())
    }
    .await;
    if let Err(e) = material {
        tx.abort().await.map_err(failure)?;
        return Err(e);
    }
    let mut store = match in_place::store(data, &instance, false) {
        Ok(Some(store))
            if store
                .ledger
                .instances
                .get(id)
                .and_then(|row| row.files.get(&name))
                == Some(&key) =>
        {
            store
        }
        result => {
            tx.abort().await.map_err(failure)?;
            return Err(result
                .err()
                .unwrap_or_else(|| failure("共享记录已改变，请重新核对")));
        }
    };
    let saved = (keep_changed && current_strong != key).then(|| {
        format!(
            ".ylmcl/sharing-preserved/{}/{}",
            tx.id(),
            name.strip_prefix("mods/").unwrap_or(&name)
        )
    });
    let transition = async {
        if let Some(saved) = &saved {
            tx.stage_path(
                Path::new(saved),
                &path,
                Integrity::sha1(&current_sha, Some(seen.len)).map_err(failure)?,
                Some(&current_strong),
            )
            .await
            .map_err(failure)?;
        }
        tx.stage_part(
            &relative,
            &part,
            Integrity::sha1(&sha, Some(size)).map_err(failure)?,
        )
        .await
        .map_err(failure)?;
        tx.require_current(Path::new(&relative), Some(current_sha))
            .map_err(failure)?;
        tx.require_observed_file(Path::new(&relative), seen.id)
            .map_err(failure)?;
        tx.stage_json(".ylmcl/sharing-detached.json", &(&relative, &saved))
            .await
            .map_err(failure)
    }
    .await;
    if let Err(e) = transition {
        tx.abort().await.map_err(failure)?;
        return Err(e);
    }
    tx.commit_retained()
        .await
        .map_err(failure)?
        .cleanup()
        .await
        .map_err(failure)?;
    let row = store.ledger.instances.get_mut(id).unwrap();
    row.files.remove(&name);
    store.save()?;
    let mut result = store.report(false)?;
    result.detached = 1;
    Ok(result)
}

/// Normal CLI and desktop launches share the same admission point. Use the
/// persisted marker to prohibit a raw-directory launch bypass in YLMCL.
pub(crate) fn validate_launch(
    data: Option<&Path>,
    instance: Option<&LoadedInstance>,
    game: &Path,
) -> Result<(), CommandError> {
    // The durable marker is published before the first alias and removed only
    // after independent exit. Ordinary instances do not open the optional pool.
    let working;
    let game = if let Some(local_instance) = instance.filter(|row| row.is_local()) {
        working = crate::game_files::GameDirs::for_instance(local_instance)?.writable;
        working.as_path()
    } else {
        game
    };
    if !sharing_marker(game)? {
        return Ok(());
    }
    let (Some(data), Some(instance)) = (data, instance) else {
        return Err(failure("请使用已登记的实例入口启动，或先独立迁出"));
    };
    let store = in_place::store(data, instance, true)?;
    let row = enrollment(store.as_ref(), instance.id(), game, true)?
        .expect("marked enrollment requires a row");
    let store = store.as_ref().expect("marked enrollment requires a ledger");
    let actual = local(game)?;
    let mut active = BTreeMap::new();
    let mut known = BTreeSet::new();
    for (name, key) in &row.files {
        let path = checked(&actual, Path::new(name))?;
        let file = match CheckedFile::open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(failure(e)),
        };
        let seen = file.state().map_err(failure)?;
        if Some(seen.id) == store.ledger.objects[key].identity {
            active.insert(key.as_str(), seen.id);
        } else if seen.links > 1 {
            return Err(failure(format!("{name} 存在未知别名")));
        }
        known.insert(name.to_ascii_lowercase());
    }
    store.audit_launch_objects(active)?;
    check_unregistered_mods(&actual, &known, false)
}

fn check_unregistered_mods(
    game: &Path,
    known: &BTreeSet<String>,
    include_disabled: bool,
) -> Result<(), CommandError> {
    check_unregistered_during(game, known, include_disabled, None)
}

fn check_unregistered_during(
    game: &Path,
    known: &BTreeSet<String>,
    include_disabled: bool,
    control: Option<&SharingControl>,
) -> Result<(), CommandError> {
    let mods = checked(game, Path::new("mods"))?;
    if mods.try_exists().map_err(failure)? {
        for (count, entry) in fs::read_dir(mods).map_err(failure)?.enumerate() {
            if let Some(c) = control {
                c.check()?;
            }
            if count == 4096 {
                return Err(failure("mods 目录超过试点可验证范围"));
            }
            let entry = entry.map_err(failure)?;
            let basename = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let relative = format!("mods/{basename}");
            let orphan_stage =
                include_disabled && known.is_empty() && is_deployment_stage(&basename);
            if (relative.ends_with(".jar")
                || (include_disabled && relative.ends_with(".jar.disabled"))
                || orphan_stage)
                && !known.contains(relative.strip_suffix(".disabled").unwrap_or(&relative))
                && CheckedFile::open(&entry.path())
                    .and_then(|f| f.state())
                    .map_err(failure)?
                    .links
                    > 1
            {
                return Err(failure(format!("{relative} 有未登记的共享关系")));
            }
        }
    }
    Ok(())
}

impl AppService {
    pub async fn sharing_overview(&self, id: &str) -> Result<SharingOverview, CommandError> {
        let data = self.require_data_dir()?.to_path_buf();
        let id = id.to_owned();
        tokio::task::spawn_blocking(move || {
            let data = local(&data)?;
            let registry = instances::load_registry(&data)?;
            let instance = registry.find(&id).ok_or_else(|| failure("找不到该实例"))?;
            let file = CheckedFile::open(&instance.instance_file()).ok();
            let scoped=in_place::location(&data,instance);
            let supported = cfg!(windows) && scoped.is_ok()
                && (instance.is_local() || file.as_ref().is_some_and(CheckedFile::eligible_volume));
            let block_clone_capable = managed_layout(instance)
                && file.as_ref().is_some_and(CheckedFile::block_clone_capable);
            let has_materials = instance.is_local() || has_receipt(instance);
            let unavailable_reason = if instance.is_local(){
                (!supported).then_some("这个版本没有可单独管理的 NTFS 游戏目录。公共资源已由同一游戏根目录共用，不需要再次去重。")
            }else if !managed_layout(instance) {
                Some("这份游戏使用原目录，文件仍由原启动器或你自己管理。打开版本隔离也不会让它加入硬链接。")
            } else if !instance.dir.starts_with(&data) {
                Some("这份游戏在启动器资料区之外，无法参与受保护的硬链接。更改新游戏位置不会移动它。")
            } else if !supported {
                Some("无法确认这份游戏位于可用的本机 NTFS 目录。")
            } else if !has_materials {
                Some("这份游戏还没有可核对的安装或整合包记录。请先完成安装。")
            } else { None };
            let mut view = SharingOverview {
                original_directory: instance.is_local(),
                comparable: registry.instances.iter().filter(|r| r.is_local() && r.is_installed() && in_place::location(&data,r).is_ok()).map(|r|r.id().to_owned()).collect(),
                unavailable_reason,
                supported,
                block_clone_capable,
                state: SharingState::Independent,
                report: Default::default(),
                choices: Vec::new(),
                affected: Vec::new(),
                files: Vec::new(),
            };
            let game=scoped.as_ref().map(|s|s.0.clone()).unwrap_or_else(|_|instance.game_dir());
            let marked = match sharing_marker(&game) {
                Ok(marked) => marked,
                Err(e) => {
                    view.state = SharingState::Unverified(e.message);
                    return Ok(view);
                }
            };
            if !supported {
                if marked {
                    view.state = SharingState::Unverified(
                        failure("此目录带有共享标记，但无法在这里核对该共享实例").message,
                    );
                }
                return Ok(view);
            }
            let (game, _) = scoped?;
            let store = match in_place::store(&data,instance,true) {
                Ok(store) => store,
                Err(e) => {
                    view.state = SharingState::Unverified(e.message);
                    return Ok(view);
                }
            };
            let row = match enrollment(store.as_ref(), &id, &game, marked) {
                Ok(row) => row,
                Err(e) => {
                    view.state = SharingState::Unverified(e.message);
                    return Ok(view);
                }
            };
            if marked {
                let names = row
                    .expect("marked enrollment requires a row")
                    .files
                    .keys()
                    .map(|name| name.to_ascii_lowercase())
                    .collect();
                if let Err(e) = check_unregistered_mods(&game, &names, true) {
                    view.state = SharingState::Unverified(e.message);
                    return Ok(view);
                }
                view.state = SharingState::Enrolled;
            }
            let peer = |row: &LoadedInstance| SharingPeer {
                id: row.id().to_owned(),
                label: row.display_name().to_owned(),
            };
            if has_materials {
                view.choices = registry
                    .instances
                    .iter()
                    .filter(|row| {
                        row.id() != id
                            && (if instance.is_local(){
                                row.is_local() && row.is_installed() && row.game_dir()==instance.game_dir() && in_place::location(&data,row).is_ok_and(|(path,_)|path!=game)
                            }else{managed_layout(row) && row.dir.starts_with(&data)
                            && has_receipt(row) && visible_game(&data,row).is_ok()})
                            && !store.as_ref().is_some_and(|s| {
                                s.ledger.instances.get(row.id()).is_some_and(|r| !r.enabled)
                            })
                    })
                    .map(peer)
                    .collect();
            }
            let Some(store) = store.as_ref() else {
                view.report.free_bytes = deployment::available_space(&game).map_err(failure)?;
                return Ok(view);
            };
            view.report = store.report(false)?;
            let Some(row) = row else {
                return Ok(view);
            };
            let mut interests = BTreeSet::new();
            for (name, key) in &row.files {
                for (path, _, file) in names_for(&game, name)? {
                    let seen = file.state().map_err(failure)?;
                    if Some(seen.id) == store.ledger.objects[key].identity {
                        if seen.links <= 1 {
                            view.state = SharingState::Unverified(
                                failure(format!("{name} 的链接数与共享记录不符")).message,
                            );
                            return Ok(view);
                        }
                        interests.insert(key.as_str());
                        view.files.push(SharingFile {
                            name: name.to_owned(),
                            disabled: path != *name,
                            size: seen.len,
                        });
                    } else if seen.links > 1 {
                        view.state = SharingState::Unverified(
                            failure(format!("{name} 存在未知别名")).message,
                        );
                        return Ok(view);
                    }
                }
            }
            for (other, row) in &store.ledger.instances {
                if other == &id {
                    continue;
                }
                let mut game = None;
                let mut matched = false;
                for (name, key) in &row.files {
                    if !interests.contains(key.as_str()) {
                        continue;
                    }
                    if game.is_none() {
                        game = Some(checked(&store.data, &row.game)?);
                    }
                    let identity = store.ledger.objects[key].identity;
                    for (_, _, file) in names_for(game.as_deref().unwrap(), name)? {
                        if Some(file.state().map_err(failure)?.id) == identity {
                            matched = true;
                            break;
                        }
                    }
                    if matched {
                        break;
                    }
                }
                if matched {
                    view.affected
                        .push(
                            registry
                                .find(other)
                                .map(peer)
                                .unwrap_or_else(|| SharingPeer {
                                    id: other.clone(),
                                    label: other.clone(),
                                }),
                        );
                }
            }
            Ok(view)
        })
        .await
        .map_err(failure)?
    }

    /// Fast estimate against issued names and live allocation candidates.
    /// Deployment still re-observes and hashes both files under game leases.
    pub async fn preview_sharing(
        &self,
        left: &str,
        right: &str,
    ) -> Result<SharingPreview, CommandError> {
        self.preview_sharing_controlled(left, right, SharingControl::default())
            .await
    }
    pub async fn preview_sharing_controlled(
        &self,
        left: &str,
        right: &str,
        control: SharingControl,
    ) -> Result<SharingPreview, CommandError> {
        let data = self.require_data_dir()?.to_owned();
        let (left, right) = (left.to_owned(), right.to_owned());
        let service = self.clone();
        tokio::task::spawn_blocking(move || {
            let data = local(&data)?;
            let left = instances::load(&data, &left)?;
            let right = instances::load(&data, &right)?;
            let (l, _) = visible_game(&data, &left)?;
            let (r, _) = visible_game(&data, &right)?;
            let store = Store::open_with_lease(&data, false, true)?;
            enrollment(store.as_ref(), left.id(), &l, sharing_marker(&l)?)?;
            enrollment(store.as_ref(), right.id(), &r, sharing_marker(&r)?)?;
            let ledger = store.as_ref().map(|s| &s.ledger);
            let materials = paired_materials(&left, &right, [&l, &r], ledger)?;
            let owner = CheckedFile::open(&left.instance_file()).map_err(failure)?;
            if !owner.eligible_volume() {
                return Err(failure("只支持本机 NTFS 独立实例"));
            }
            let volume = owner.state().map_err(failure)?.id;
            let cache = service.configured_file_cache(None).ok().flatten();
            let mut preview = SharingPreview {
                control,
                recovery: None,
                mods: 0,
                assets: 0,
                packs: 0,
                game_files: 0,
                candidates: 0,
                logical_savings_bytes: 0,
                games: [
                    ReviewedGame::from_game(&left, &l),
                    ReviewedGame::from_game(&right, &r),
                ],
                candidates_by_path: BTreeMap::new(),
                pool_enabled: ledger.is_some_and(|s| s.enabled),
            };
            for (n, (name, (sha1, size))) in materials.files.into_iter().enumerate() {
                preview.control.check()?;
                if n % 16 == 0 {
                    preview.control.report(SharingProgress::Scanning(n));
                }
                let mut ids = Vec::new();
                let mut digest = String::new();
                for (game, id) in [(&l, left.id()), (&r, right.id())] {
                    let mut f = match CheckedFile::open(&checked(game, Path::new(&name))?) {
                        Ok(file) => file,
                        Err(e) if e.kind() == ErrorKind::NotFound => break,
                        Err(e) => return Err(failure(e)),
                    };
                    let seen = f.state().map_err(failure)?;
                    if !seen.id.same_volume(volume) || !f.eligible_volume() {
                        return Err(failure("两实例必须在同一 NTFS 卷"));
                    }
                    if seen.len != size {
                        break;
                    }
                    if seen.links > 1
                        && !ledger.is_some_and(|ledger| {
                            ledger
                                .instances
                                .get(id)
                                .and_then(|row| row.files.get(&name))
                                .and_then(|key| ledger.objects.get(key))
                                .and_then(|o| o.identity)
                                == Some(seen.id)
                        })
                    {
                        break;
                    }
                    let (actual, strong) = f.digest().map_err(failure)?;
                    if actual != sha1 || (!digest.is_empty() && digest != strong) {
                        break;
                    }
                    digest = strong;
                    ids.push(seen.id);
                }
                if ids.len() == 2
                    && ids[0] != ids[1]
                    && recoverable(cache.as_deref(), &name, &sha1, size, &digest)
                {
                    if name.starts_with("assets/") {
                        preview.assets += 1
                    } else if runtime_path(&name) {
                        preview.game_files += 1
                    } else if name.to_ascii_lowercase().ends_with(".zip") {
                        preview.packs += 1
                    } else {
                        preview.mods += 1
                    }
                    preview.candidates_by_path.insert(
                        name,
                        ReviewedFile {
                            sha512: None,
                            digest,
                            sha1,
                            bytes: size,
                            ids: [ids[0], ids[1]],
                        },
                    );
                    preview.candidates += 1;
                    preview.logical_savings_bytes =
                        preview.logical_savings_bytes.saturating_add(size);
                }
            }
            Ok(preview)
        })
        .await
        .map_err(failure)?
    }

    /// The UI authorizes only the pair and the paths it actually presented.
    /// The legacy explicit Enable/Deploy API remains available to scripts.
    pub async fn confirm_sharing(
        &self,
        preview: SharingPreview,
    ) -> Result<SharingReport, CommandError> {
        if preview.recovery.is_some() {
            return Err(failure("原地去重需要逐项勾选确认"));
        }
        let action = SharingAction::Deploy {
            left: preview.games[0].id.clone(),
            right: preview.games[1].id.clone(),
            archive: None,
        };
        self.sharing_action(action, Some(Approval::Pair(Box::new(preview))))
            .await
    }
    pub async fn resume_game_sharing(
        &self,
        instance: String,
        enabled: bool,
    ) -> Result<SharingReport, CommandError> {
        self.sharing_action(
            SharingAction::Resume { instance },
            Some(Approval::Resume { enabled }),
        )
        .await
    }
    pub async fn managed_sharing(
        &self,
        action: SharingAction,
    ) -> Result<SharingReport, CommandError> {
        self.sharing_action(action, None).await
    }
    async fn sharing_action(
        &self,
        action: SharingAction,
        approval: Option<Approval>,
    ) -> Result<SharingReport, CommandError> {
        let data = self.require_data_dir()?.to_owned();
        let coordination = self.coordination.clone();
        let service = self.clone();
        // Do not release writer ownership merely because a caller dropped the response.
        tokio::spawn(async move {
            match action {
                SharingAction::Drain => {
                    let next = {
                        let store = Store::open(&data, false)?;
                        verify_registered_enrollments(&data, store.as_ref())?;
                        let Some(store) = store else {
                            return Ok(SharingReport::default());
                        };
                        if store.ledger.enabled {
                            return Err(failure("请先停用全局共享，再分批解除"));
                        }
                        let mut next = None;
                        for (id, row) in &store.ledger.instances {
                            let game = checked(&store.data, &row.game)?;
                            if !row.files.is_empty()
                                || checked(&game, Path::new(MARK))?
                                    .try_exists()
                                    .map_err(failure)?
                            {
                                next = Some(id.clone());
                                break;
                            }
                        }
                        next
                    };
                    if let Some(id) = next {
                        detach(&data, &coordination, &id, None, false).await
                    } else {
                        Store::open(&data, false)?
                            .map_or_else(|| Ok(SharingReport::default()), |s| s.report(false))
                    }
                }
                SharingAction::Leave { instance } => {
                    detach(&data, &coordination, &instance, None, false).await
                }
                SharingAction::Detach {
                    instance,
                    file,
                    keep_changed,
                } => detach(&data, &coordination, &instance, Some(file), keep_changed).await,
                SharingAction::Repair {
                    instance,
                    file,
                    archive,
                    keep_changed,
                } => {
                    repair(
                        &service,
                        &data,
                        &coordination,
                        &instance,
                        file,
                        archive,
                        keep_changed,
                    )
                    .await
                }
                other => tokio::task::spawn_blocking(move || {
                    let create = matches!(other, SharingAction::Enable)
                        || matches!(&approval,Some(Approval::Pair(p)) if !p.pool_enabled);
                    let store = Store::open(&data, create)?;
                    if approval.as_ref().is_some_and(|a| {
                        store
                            .as_ref()
                            .is_none_or(|s| s.ledger.enabled != a.was_enabled())
                    }) {
                        return Err(stale_pair());
                    }
                    if matches!(other, SharingAction::Status)
                        || create
                        || approval.as_ref().is_some_and(|a| !a.was_enabled())
                    {
                        verify_registered_enrollments(&data, store.as_ref())?;
                    }
                    let Some(mut store) = store else {
                        return if matches!(
                            other,
                            SharingAction::Status | SharingAction::Disable | SharingAction::Collect
                        ) {
                            Ok(SharingReport::default())
                        } else {
                            Err(failure("尚未启用全局共享"))
                        };
                    };
                    match other {
                        SharingAction::Enable | SharingAction::Disable => {
                            if matches!(other, SharingAction::Enable) && !cfg!(windows) {
                                return Err(failure("共享试点仅支持 Windows NTFS"));
                            }
                            if matches!(other, SharingAction::Disable) {
                                automatic::stop(&store.dir)?;
                            }
                            store.ledger.enabled = matches!(other, SharingAction::Enable);
                            store.save()?;
                            store.report(false)
                        }
                        SharingAction::Status => store.report(true),
                        SharingAction::Collect => collect(&mut store),
                        SharingAction::Resume { instance } => {
                            if !store.ledger.enabled && approval.is_none() {
                                return Err(failure("全局共享已停用"));
                            }
                            let current = instances::load(&data, &instance)?;
                            let (game, _) = visible_game(&store.data, &current)?;
                            enrollment(Some(&store), &instance, &game, sharing_marker(&game)?)?;
                            store.ledger.enabled = true;
                            store
                                .ledger
                                .instances
                                .get_mut(&instance)
                                .ok_or_else(|| failure("实例不在共享试点中"))?
                                .enabled = true;
                            store.save()?;
                            store.report(false)
                        }
                        SharingAction::Deploy {
                            left,
                            right,
                            archive,
                        } => {
                            let left = instances::load(&data, &left)?;
                            let right = instances::load(&data, &right)?;
                            let _a = GameWriteGuard::acquire(
                                &coordination,
                                SessionScope::for_instance(&left),
                                BusyOwner::Install("共享部署".into()),
                            )?;
                            let _b = GameWriteGuard::acquire(
                                &coordination,
                                SessionScope::for_instance(&right),
                                BusyOwner::Install("共享部署".into()),
                            )?;
                            let review = match &approval {
                                Some(Approval::Pair(plan)) => Some(plan.as_ref()),
                                _ => None,
                            };
                            let cache = service.configured_file_cache(None).ok().flatten();
                            project_pair(
                                &mut store,
                                left,
                                right,
                                archive.as_deref(),
                                review,
                                cache.as_deref(),
                                false,
                            )
                        }
                        _ => unreachable!("async actions handled before spawning"),
                    }
                })
                .await
                .map_err(failure)?,
            }
        })
        .await
        .map_err(failure)?
    }
}

#[cfg(test)]
mod admission_tests {
    use super::*;
    use crate::AppConfig;
    use ylmcl_contract::CreateInstanceRequest;

    #[test]
    fn launch_uses_marker_before_consulting_an_unavailable_pool() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let app = AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap();
        let tracked = app
            .create_instance(CreateInstanceRequest::new("Tracked", "1.20.1"))
            .unwrap();
        let ordinary = app
            .create_instance(CreateInstanceRequest::new("Ordinary", "1.20.1"))
            .unwrap();
        let loaded = instances::load(&data, &tracked.id).unwrap();
        fs::create_dir_all(tracked.game_dir.join(".ylmcl")).unwrap();
        fs::write(tracked.game_dir.join(MARK), MARK_BYTES).unwrap();

        let admit = || validate_launch(Some(&data), Some(&loaded), &tracked.game_dir);
        assert!(admit().unwrap_err().message.contains("找不到共享关系记录"));
        let pool = data.join(POOL);
        fs::create_dir_all(&pool).unwrap();
        fs::write(pool.join("ledger.json"), b"!").unwrap();
        assert!(admit().is_err());
        fs::write(
            pool.join("ledger.json"),
            br#"{"version":1,"enabled":true,"instances":{},"objects":{}}"#,
        )
        .unwrap();
        assert!(admit().unwrap_err().message.contains("没有此实例的记录"));
        let _lease = FileLease::try_acquire(&pool.join("lease"), false)
            .unwrap()
            .unwrap();
        validate_launch(Some(&data), None, &ordinary.game_dir).unwrap();
        assert!(admit().is_err());
        assert_eq!(fs::read(tracked.game_dir.join(MARK)).unwrap(), MARK_BYTES);
    }
}
