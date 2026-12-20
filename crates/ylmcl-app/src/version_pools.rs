//! Local game-root discovery, version pools and the background scan task.
//!
//! One owner: this module walks real directories, classifies version documents
//! with the existing `LoaderRegistry`, and persists the roots it confirmed.
//! It never installs, launches or writes into a game root. Managed instances
//! stay owned by `instances`; a managed pool is projected from their `game_dir`
//! instead of being registered a second time.

mod artwork;
pub(crate) mod discovery;

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ylmcl_contract::{
    AddVersionRootRequest, CommandError, ErrorCode, GameLayout, GameLocation, GameSearchReport,
    GameSearchRequest, GameSearchStatus, InstanceComponent, LocalVersionEntry,
    StartVersionScanRequest, VersionCategory, VersionCover, VersionCoverKind, VersionIssue,
    VersionIssueCode, VersionPoolIssue, VersionPoolKind, VersionPoolSnapshot, VersionPoolSummary,
    VersionScanScope, VersionScanState, VersionScanStatus,
};
use ylmcl_core::{LoaderKind, LoaderRegistry, VersionDocument};
use ylmcl_storage::{sha1_hex, write_atomic_blocking};

use crate::{instances, version_settings};

const POOLS_FILE: &str = "version-pools.json";
const POOLS_SCHEMA_VERSION: u32 = 1;
/// Inherited chains are short; the bound also stops a malformed cycle.
const MAX_CHAIN: usize = 8;
#[derive(Debug, Clone, Serialize, Deserialize)]
struct PoolDocument {
    schema_version: u32,
    #[serde(default)]
    roots: Vec<RegisteredRoot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    excluded_roots: Vec<PathBuf>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

impl Default for PoolDocument {
    fn default() -> Self {
        Self {
            schema_version: POOLS_SCHEMA_VERSION,
            roots: Vec::new(),
            excluded_roots: Vec::new(),
            extra: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RegisteredRoot {
    path: PathBuf,
    added_unix_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_scan_unix_ms: Option<u64>,
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn storage_error(path: &Path, action: &str, error: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!("cannot {action} {}: {error}", path.display()),
    )
}

fn invalid_argument(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::InvalidArgument, message)
}

fn pools_file(data_dir: &Path) -> PathBuf {
    data_dir.join(POOLS_FILE)
}

fn normalize(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Case-insensitive comparison key on Windows; the same path written with a
/// different case is the same root, not a second pool.
fn path_key(path: &Path) -> String {
    let text = normalize(path).to_string_lossy().replace('/', "\\");
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

fn pool_id_for_root(root: &Path) -> String {
    let digest = sha1_hex(path_key(root).as_bytes());
    format!("p-{}", &digest[..16])
}

fn pool_name_for_root(root: &Path) -> String {
    root.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("Minecraft")
        .to_string()
}

fn read_document(data_dir: &Path) -> Result<PoolDocument, CommandError> {
    let file = pools_file(data_dir);
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(PoolDocument::default())
        }
        Err(error) => return Err(storage_error(&file, "read version pools", error)),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|error| {
        invalid_argument(format!(
            "version pool registry {} is not valid JSON ({error}); left unchanged",
            file.display()
        ))
    })?;
    let schema = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if schema != POOLS_SCHEMA_VERSION as u64 {
        return Err(invalid_argument(format!(
            "version pool registry {} uses unsupported schema_version {schema} (this build writes {POOLS_SCHEMA_VERSION}); left unchanged",
            file.display()
        )));
    }
    serde_json::from_value(value).map_err(|error| {
        invalid_argument(format!(
            "version pool registry {} has an unknown shape ({error}); left unchanged",
            file.display()
        ))
    })
}

/// Component-aware preference keys. A sibling such as build-old is not
/// hidden by an exclusion for build. Managed instances never use this filter.
#[derive(Default)]
struct RootExclusions(Vec<String>);
impl RootExclusions {
    fn new(roots: &[PathBuf]) -> Self {
        Self(
            roots
                .iter()
                .map(|root| {
                    let mut prefix = path_key(root).trim_end_matches('\\').to_owned();
                    prefix.push('\\');
                    prefix
                })
                .collect(),
        )
    }

    fn contains(&self, path: &Path) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let key = path_key(path);
        let plain = key.trim_end_matches('\\');
        self.0
            .iter()
            .any(|prefix| plain == prefix.trim_end_matches('\\') || key.starts_with(prefix))
    }
}

pub(crate) fn filter_visible_instances(
    data_dir: &Path,
    mut registry: instances::Registry,
) -> instances::Registry {
    match read_document(data_dir) {
        Ok(doc) => {
            let exclusions = RootExclusions::new(&doc.excluded_roots);
            registry
                .instances
                .retain(|row| !row.is_local() || !exclusions.contains(&row.game_dir()));
            if let Some(id) = &registry.selected_instance_id {
                if registry.find(id).is_none() {
                    registry.selected_instance_id = None;
                }
            }
        }
        Err(error) => {
            // A damaged discovery preference is diagnosable, not permission
            // to make the installed library or its selection disappear.
            registry.issues.push(ylmcl_contract::InstanceIssue {
                path: pools_file(data_dir),
                message: error.message,
            });
        }
    }
    registry
}

pub(crate) fn set_excluded_roots(data_dir: &Path, roots: Vec<PathBuf>) -> Result<(), CommandError> {
    if roots.len() > 128 {
        return Err(invalid_argument("最多可排除 128 个扫描目录。"));
    }
    let mut keys = HashSet::new();
    let mut excluded = Vec::with_capacity(roots.len());
    for path in roots {
        if !path.is_absolute() {
            return Err(invalid_argument("排除目录必须是本机的绝对路径。"));
        }
        let path = normalize(&path);
        if keys.insert(path_key(&path)) {
            excluded.push(path);
        }
    }
    let file = pools_file(data_dir);
    let _guard = ylmcl_storage::FileLease::acquire_exclusive(&file.with_extension("lease"))
        .map_err(|error| storage_error(&file, "lock", error))?;
    let mut doc = read_document(data_dir)?;
    if doc.excluded_roots == excluded {
        return Ok(());
    }
    doc.excluded_roots = excluded;
    write_document(data_dir, &doc)
}

fn write_document(data_dir: &Path, doc: &PoolDocument) -> Result<(), CommandError> {
    fs::create_dir_all(data_dir).map_err(|error| storage_error(data_dir, "create", error))?;
    let bytes = serde_json::to_vec_pretty(doc).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode version pool registry: {error}"),
        )
    })?;
    let file = pools_file(data_dir);
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))
}

fn read_registry(data_dir: &Path) -> Result<Vec<RegisteredRoot>, CommandError> {
    Ok(read_document(data_dir)?.roots)
}

pub(crate) fn registered_paths(data_dir: &Path) -> Result<Vec<PathBuf>, CommandError> {
    Ok(read_registry(data_dir)?
        .into_iter()
        .map(|root| root.path)
        .collect())
}

/// Hold the registry lease from the read through the atomic replacement.
fn persist_roots(data_dir: &Path, roots: &[PathBuf]) -> Result<Vec<RegisteredRoot>, CommandError> {
    if roots.is_empty() {
        return read_registry(data_dir);
    }
    let file = pools_file(data_dir);
    let _guard = ylmcl_storage::FileLease::acquire_exclusive(&file.with_extension("lease"))
        .map_err(|error| storage_error(&file, "lock", error))?;
    let mut document = read_document(data_dir)?;
    let exclusions = RootExclusions::new(&document.excluded_roots);
    let mut keys: HashSet<String> = document
        .roots
        .iter()
        .map(|root| path_key(&root.path))
        .collect();
    let now = now_unix_ms();
    for root in roots {
        let root = normalize(root);
        if exclusions.contains(&root) {
            continue;
        }
        let key = path_key(&root);
        if keys.insert(key.clone()) {
            document.roots.push(RegisteredRoot {
                path: root,
                added_unix_ms: now,
                last_scan_unix_ms: Some(now),
            });
        } else if let Some(existing) = document
            .roots
            .iter_mut()
            .find(|existing| path_key(&existing.path) == key)
        {
            existing.last_scan_unix_ms = Some(now);
        }
    }
    write_document(data_dir, &document)?;
    Ok(document.roots)
}

/// A candidate root is a game root only with real structure: a `versions/`
/// directory containing at least one `<name>/<name>.json`. A same-named
/// directory alone is never admitted.
pub(crate) fn is_game_root(root: &Path) -> bool {
    let versions = root.join("versions");
    let Ok(entries) = fs::read_dir(&versions) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false)
            && entry
                .path()
                .join(format!("{}.json", entry.file_name().to_string_lossy()))
                .is_file()
    })
}

/// Roots a launcher-managed instance already owns. Roots registered by the
/// local-version target slice (`source.id = local-version`) are external pools,
/// not managed ones, so they must not seed a second managed pool.
pub(crate) fn managed_roots(
    data_dir: &Path,
) -> Result<Vec<(String, String, PathBuf)>, CommandError> {
    let response = instances::list(data_dir)?;
    Ok(response
        .instances
        .into_iter()
        .filter(|instance| instance.source.id != LOCAL_VERSION_SOURCE)
        .map(|instance| {
            (
                instance.id.clone(),
                instance.name.clone(),
                normalize(&instance.game_dir),
            )
        })
        .collect())
}

const LOCAL_VERSION_SOURCE: &str = "local-version";

/// Known roots for the first screen: registered roots and the conventional
/// per-user Minecraft directories. Launcher-managed instance game directories
/// are projected by the read side, never walked as an external pool.
fn known_roots(registered: &[RegisteredRoot]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut keys: HashSet<String> = HashSet::new();
    let mut push = |path: PathBuf| {
        let path = normalize(&path);
        if keys.insert(path_key(&path)) {
            roots.push(path);
        }
    };
    for root in registered {
        push(root.path.clone());
    }
    for root in default_roots() {
        push(root);
    }
    roots
}

fn default_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(appdata).join(".minecraft"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join(".minecraft"));
    }
    if let Some(user_profile) = std::env::var_os("USERPROFILE") {
        // Cheap high-hit probe; only accepted when the structure is real.
        roots.push(
            PathBuf::from(user_profile)
                .join("Desktop")
                .join(".minecraft"),
        );
    }
    roots
}

fn document_id(document: &Value) -> Option<&str> {
    document
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

fn document_inherits(document: &Value) -> Option<&str> {
    document
        .get("inheritsFrom")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

/// Walk `inheritsFrom` inside this root. A parent that lives in another root
/// is reported instead of guessed: shared-parent resolution belongs to the
/// target-directory slice, not to classification.
fn resolve_chain<T: std::borrow::Borrow<VersionDocument>>(
    version_id: &str,
    mut lookup: impl FnMut(&str) -> Option<T>,
) -> Result<Vec<T>, VersionIssue> {
    let mut chain = Vec::new();
    let mut current = version_id.to_owned();
    loop {
        if chain.iter().any(|doc: &T| doc.borrow().id == current) {
            return Err(VersionIssue {
                code: VersionIssueCode::MissingParent,
                message: format!("version {current} inherits from itself or a cycle"),
            });
        }
        let Some(document) = lookup(&current) else {
            return Err(VersionIssue {
                code: VersionIssueCode::MissingParent,
                message: format!("parent version {current} is not in this game root"),
            });
        };
        let parent = document_inherits(&document.borrow().json).map(str::to_owned);
        chain.push(document);
        let Some(parent) = parent else {
            return Ok(chain);
        };
        if chain.len() >= MAX_CHAIN {
            return Err(VersionIssue { code: VersionIssueCode::MissingParent, message: format!("inherit chain exceeds {MAX_CHAIN} documents; refusing to guess the base version") });
        }
        current = parent;
    }
}

/// One classified pool. Read errors are reported, never converted into a
/// silently empty pool.
/// One classified pool plus the components its version chain proved. The
/// registration step fills each row's stable instance id.
#[derive(Debug)]
pub(crate) struct ClassifiedPool {
    pub snapshot: VersionPoolSnapshot,
    pub components: BTreeMap<String, Vec<InstanceComponent>>,
}

/// Assign a stable identity to every row the chain proved. A failed row stays
/// visible with its own `registration_failed` issue instead of disappearing.
pub(crate) type RegisterFn =
    Arc<dyn Fn(&Path, &str, Vec<InstanceComponent>) -> Result<String, CommandError> + Send + Sync>;

pub(crate) fn register_pool(
    mut classified: ClassifiedPool,
    mut register: impl FnMut(
        &Path,
        &mut LocalVersionEntry,
        Vec<InstanceComponent>,
    ) -> Result<String, CommandError>,
) -> VersionPoolSnapshot {
    let root = &classified.snapshot.pool.root;
    for entry in &mut classified.snapshot.versions {
        let components = classified
            .components
            .remove(&entry.version_id)
            .unwrap_or_default();
        match register(root, entry, components) {
            Ok(instance_id) => entry.instance_id = Some(instance_id),
            Err(error) => entry.issues.push(VersionIssue {
                code: VersionIssueCode::RegistrationFailed,
                message: format!(
                    "cannot register version {} for launch: {}",
                    entry.version_id, error.message
                ),
            }),
        }
    }
    classified.snapshot
}

pub(crate) fn classify_pool(
    root: &Path,
    kind: VersionPoolKind,
    pool_id: String,
    name: String,
    last_scan_unix_ms: Option<u64>,
) -> Result<VersionPoolSnapshot, VersionPoolIssue> {
    classify_pool_detailed(root, kind, pool_id, name, last_scan_unix_ms)
        .map(|classified| classified.snapshot)
}

type VersionDirectories = BTreeMap<String, PathBuf>;

fn version_directories(root: &Path) -> Result<VersionDirectories, VersionPoolIssue> {
    let versions_root = root.join("versions");
    let entries = fs::read_dir(&versions_root).map_err(|error| VersionPoolIssue {
        path: versions_root.clone(),
        message: format!("cannot read version directory: {error}"),
    })?;

    let mut dirs = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|error| VersionPoolIssue {
            path: versions_root.clone(),
            message: format!("cannot read directory entry: {error}"),
        })?;
        let file_type = entry.file_type().map_err(|error| VersionPoolIssue {
            path: entry.path(),
            message: format!("cannot read directory entry type: {error}"),
        })?;
        if !file_type.is_dir() || file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        dirs.insert(name, entry.path());
    }
    Ok(dirs)
}

fn read_version_document(id: &str, dir: &Path) -> Result<VersionDocument, VersionIssue> {
    read_sized_document(id, dir).map(|(doc, _)| doc)
}

fn read_sized_document(id: &str, dir: &Path) -> Result<(VersionDocument, usize), VersionIssue> {
    let bytes = fs::read(dir.join(format!("{id}.json"))).map_err(|error| VersionIssue {
        code: VersionIssueCode::UnreadableVersionJson,
        message: if error.kind() == std::io::ErrorKind::NotFound {
            format!("version directory has no {id}.json document")
        } else {
            format!("cannot read version document: {error}")
        },
    })?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|error| VersionIssue {
        code: VersionIssueCode::InvalidVersionJson,
        message: format!("version document is not valid JSON: {error}"),
    })?;
    if !json.is_object() {
        return Err(VersionIssue {
            code: VersionIssueCode::InvalidVersionJson,
            message: "version document is valid JSON but not an object".into(),
        });
    }
    Ok((
        VersionDocument {
            id: id.into(),
            json,
        },
        bytes.len(),
    ))
}

pub(crate) fn classify_pool_detailed(
    root: &Path,
    kind: VersionPoolKind,
    pool_id: String,
    name: String,
    last_scan_unix_ms: Option<u64>,
) -> Result<ClassifiedPool, VersionPoolIssue> {
    let dirs = version_directories(root)?;

    let mut documents = BTreeMap::new();
    let mut broken_rows: Vec<LocalVersionEntry> = Vec::new();
    for (dir_name, dir) in &dirs {
        match read_version_document(dir_name, dir) {
            Ok(doc) => {
                documents.insert(dir_name.as_str(), doc);
            }
            Err(issue) => broken_rows.push(entry_with_issues(dir_name, dir, vec![issue])),
        }
    }

    let mut versions = Vec::with_capacity(dirs.len());
    let registry = LoaderRegistry::new();
    let mut components: BTreeMap<String, Vec<InstanceComponent>> = BTreeMap::new();
    for (dir_name, dir) in &dirs {
        let Some(document) = documents.get(dir_name.as_str()) else {
            continue;
        };
        let (entry, proved) =
            classify_version(dir_name, dir, &documents, &dirs, &document.json, &registry);
        components.insert(dir_name.clone(), proved);
        versions.push(entry);
    }
    for entry in &broken_rows {
        components.entry(entry.version_id.clone()).or_default();
    }
    versions.extend(broken_rows);
    versions.sort_by(|left, right| left.version_id.cmp(&right.version_id));

    let pool = VersionPoolSummary {
        pool_id,
        kind,
        root: normalize(root),
        name,
        version_count: versions.len(),
        last_scan_unix_ms,
    };
    Ok(ClassifiedPool {
        snapshot: VersionPoolSnapshot { pool, versions },
        components,
    })
}

pub(crate) fn is_cover_image(bytes: &[u8]) -> bool {
    cover_media_type(bytes).is_some()
}

/// Cover filenames from third-party launchers do not always match their content.
pub fn cover_media_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

pub(crate) const COVER_PATHS: &[&str] = &[
    ".ylmcl/cover.png",
    ".ylmcl/cover.jpg",
    ".ylmcl/cover.jpeg",
    ".ylmcl/cover.webp",
    "PCL/Logo.png",
    "cover.png",
    "cover.jpg",
    "cover.webp",
    "icon.png",
    "modpack-icon.png",
    "modpack.png",
    "pack.png",
    "kubejs/config/packicon.png",
    "game/kubejs/config/packicon.png",
    ".minecraft/kubejs/config/packicon.png",
];

pub(crate) fn pack_cover(data_dir: &Path, id: &str) -> PathBuf {
    crate::storage_center::instance_dir(data_dir, id).join("pack-cover.png")
}

pub(crate) fn local_cover_file(dir: &Path) -> Option<PathBuf> {
    COVER_PATHS
        .iter()
        .find_map(|name| artwork::picture(dir, name))
        .or_else(|| artwork::discover(dir))
}

pub(crate) fn cover_for(dir: &Path, category: VersionCategory) -> VersionCover {
    if category == VersionCategory::Broken {
        return VersionCover::for_kind(VersionCoverKind::Broken);
    }
    if let Some(path) = local_cover_file(dir) {
        return VersionCover {
            kind: VersionCoverKind::PlayerImage,
            platform: None,
            image_path: Some(path),
        };
    }
    if category == VersionCategory::ModCapable {
        VersionCover::for_kind(VersionCoverKind::LoaderDefault)
    } else {
        VersionCover::for_kind(VersionCoverKind::Vanilla)
    }
}

fn customize_cover(
    instance: &instances::LoadedInstance,
    version_dir: &Path,
    cover: &mut VersionCover,
) {
    if cover.kind == VersionCoverKind::Broken {
        return;
    }
    let custom = version_settings::cover_file(instance.data_dir(), instance.id());
    if custom.is_file() {
        *cover = VersionCover {
            kind: VersionCoverKind::CustomImage,
            platform: None,
            image_path: Some(custom),
        };
        return;
    }
    // A local explicit icon still wins over an imported cover. A title-menu
    // illustration is only a fallback and must not displace the original icon.
    if cover
        .image_path
        .as_ref()
        .is_some_and(|p| COVER_PATHS.iter().any(|name| p == &version_dir.join(name)))
    {
        return;
    }
    let pack = instance.dir.join("pack-cover.png");
    let original = if pack.is_file() {
        Some(pack)
    } else if cover.image_path.is_none() {
        let game = instance.dir.join("game");
        game.is_dir().then(|| local_cover_file(&game)).flatten()
    } else {
        None
    };
    if let Some(path) = original {
        *cover = VersionCover {
            kind: VersionCoverKind::PlayerImage,
            platform: None,
            image_path: Some(path),
        }
    } else if cover.image_path.is_none() {
        cover.platform = crate::modpack::pack_origin(instance).ok().flatten();
    }
}

pub(crate) fn personalize(instance: &instances::LoadedInstance, entry: &mut LocalVersionEntry) {
    customize_cover(instance, &entry.version_dir, &mut entry.cover);
    let settings = &instance.document.settings;
    if let Some(name) = &settings.display_name {
        entry.display_name.clone_from(name);
    }
    entry.description.clone_from(&settings.description);
    entry.favorite = settings.favorite.unwrap_or(false);
    if entry.category != VersionCategory::Broken {
        entry.category = settings.category.unwrap_or(entry.category);
    }
}

/// One shelf refresh only. Many loaders inherit from one vanilla JSON.
#[derive(Default)]
pub(crate) struct CoverDirectories {
    roots: BTreeMap<PathBuf, VersionDirectories>,
    // Retain at most one small, successfully parsed parent, keyed by its
    // full directory and id. Never used for launch, repair or authorization.
    parent: Option<(PathBuf, Arc<VersionDocument>)>,
}

pub(crate) fn instance_cover(
    instance: &instances::LoadedInstance,
    listings: &mut CoverDirectories,
    mut marker: Option<(PathBuf, Value)>,
) -> Result<(VersionCover, VersionCategory), CommandError> {
    let dir = instance.version_dir(&instance.runtime_version()?);
    let root = instance.game_dir();
    let disk_category = if dir.is_dir() {
        let managed;
        let dirs = if instance.is_local() {
            match listings.roots.entry(root) {
                std::collections::btree_map::Entry::Occupied(slot) => Some(&*slot.into_mut()),
                std::collections::btree_map::Entry::Vacant(slot) => version_directories(slot.key())
                    .ok()
                    .map(|dirs| &*slot.insert(dirs)),
            }
        } else {
            managed = version_directories(&root).ok();
            managed.as_ref()
        };
        dirs.and_then(|dirs| {
            let id = dir.file_name()?.to_str()?;
            let (id, _) = dirs.get_key_value(id).or_else(|| {
                dirs.iter()
                    .find(|(_, path)| path_key(path) == path_key(&dir))
            })?;
            let chain = resolve_chain(id, |key| {
                let folder = dirs.get(key)?;
                // The summary can donate its just-read marker to this row only.
                // Exact path match is required, never a same-name file in another root.
                if key == id {
                    if let Some((path, json)) = marker.take() {
                        if path == folder.join(format!("{key}.json")) {
                            return Some(Arc::new(VersionDocument {
                                id: key.into(),
                                json,
                            }));
                        }
                    }
                }
                if let Some((path, doc)) = &listings.parent {
                    if path == folder && doc.id == key {
                        return Some(Arc::clone(doc));
                    }
                }
                let (doc, bytes) = read_sized_document(key, folder).ok()?;
                let doc = Arc::new(doc);
                if instance.is_local() && key != id && bytes <= 256 * 1024 {
                    listings.parent = Some((folder.clone(), Arc::clone(&doc)));
                }
                Some(doc)
            });
            Some(match chain {
                Ok(documents) => {
                    let refs = documents.iter().map(Arc::as_ref).collect::<Vec<_>>();
                    loader_category(LoaderRegistry::new().select(&refs).kind())
                }
                Err(_) => VersionCategory::Broken,
            })
        })
    } else {
        None
    };
    let category = disk_category.unwrap_or_else(|| {
        if instance.has_mod_capable_component() {
            VersionCategory::ModCapable
        } else {
            VersionCategory::Vanilla
        }
    });
    let mut cover = cover_for(&dir, category);
    customize_cover(instance, &dir, &mut cover);
    Ok((cover, category))
}

fn entry_with_issues(version_id: &str, dir: &Path, issues: Vec<VersionIssue>) -> LocalVersionEntry {
    LocalVersionEntry {
        version_id: version_id.to_string(),
        display_name: version_id.to_string(),
        description: None,
        favorite: false,
        version_dir: dir.to_path_buf(),
        instance_id: None,
        cover: VersionCover::for_kind(VersionCoverKind::Broken),
        minecraft_version: None,
        version_type: None,
        loader: None,
        loader_version: None,
        category: VersionCategory::Broken,
        json_valid: false,
        client_jar_present: false,
        supported: false,
        issues,
    }
}

fn loader_category(kind: LoaderKind) -> VersionCategory {
    if matches!(kind, LoaderKind::Standard) {
        VersionCategory::Vanilla
    } else {
        VersionCategory::ModCapable
    }
}

fn classify_version(
    version_id: &str,
    dir: &Path,
    documents: &BTreeMap<&str, VersionDocument>,
    dir_map: &VersionDirectories,
    document: &Value,
    registry: &LoaderRegistry,
) -> (LocalVersionEntry, Vec<InstanceComponent>) {
    let mut issues: Vec<VersionIssue> = Vec::new();
    if document_id(document) != Some(version_id) {
        issues.push(VersionIssue {
            code: VersionIssueCode::IdMismatch,
            message: format!(
                "version document declares id {:?} but its directory is {version_id}",
                document_id(document)
            ),
        });
    }

    let chain = match resolve_chain(version_id, |id| documents.get(id)) {
        Ok(chain) => chain,
        Err(issue) => {
            issues.push(issue);
            return (
                LocalVersionEntry {
                    version_id: version_id.to_string(),
                    display_name: document_id(document).unwrap_or(version_id).to_string(),
                    description: None,
                    favorite: false,
                    version_dir: dir.to_path_buf(),
                    instance_id: None,
                    cover: VersionCover::for_kind(VersionCoverKind::Broken),
                    minecraft_version: None,
                    version_type: document
                        .get("type")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    loader: None,
                    loader_version: None,
                    category: VersionCategory::Broken,
                    json_valid: true,
                    client_jar_present: false,
                    supported: false,
                    issues,
                },
                Vec::new(),
            );
        }
    };

    let kind = registry.select(&chain).kind();
    let loader = kind.to_string();

    let supported = !matches!(kind, LoaderKind::Quilt);
    if !supported {
        issues.push(VersionIssue {
            code: VersionIssueCode::UnsupportedLoader,
            message: format!(
                "this build has no {loader} launch path yet; the version is listed but not launchable"
            ),
        });
    }

    let base = chain.last().expect("a chain has at least one document");
    // PCL's flattened profiles keep their original client version separately
    // from the local profile name. Old Forge packs may instead declare a jar.
    let minecraft_version = base
        .json
        .get("clientVersion")
        .and_then(Value::as_str)
        .or_else(|| game_argument(&base.json, "--fml.mcVersion"))
        .or_else(|| base.json.get("jar").and_then(Value::as_str))
        .or_else(|| document_id(&base.json))
        .unwrap_or(&base.id)
        .to_string();

    let has_jar = |id: &str| {
        dir_map
            .get(id)
            .is_some_and(|dir| dir.join(format!("{id}.jar")).is_file())
    };
    let declared_jar = chain
        .iter()
        .find_map(|doc| doc.json.get("jar").and_then(Value::as_str));
    let client_jar_present = match declared_jar {
        Some(id) => has_jar(id),
        None => chain.iter().any(|doc| has_jar(&doc.id)),
    };
    if !client_jar_present && document_inherits(document).is_none() {
        let jar_id = declared_jar.unwrap_or(version_id);
        issues.push(VersionIssue {
            code: VersionIssueCode::MissingClientJar,
            message: format!(
                "no {jar_id}.jar client jar; this version can be completed by an install"
            ),
        });
    }

    let category = loader_category(kind);

    // The registration components are only what the chain proves: the base
    // game always, one loader component when its version is readable. A
    // version without a provable loader version is not invented.
    let mut components = vec![InstanceComponent {
        id: "game".to_string(),
        version: minecraft_version.clone(),
        source: None,
    }];
    let loader_version = loader_version(kind, &minecraft_version, &chain);
    if let Some(version) = loader_version.as_ref() {
        components.push(InstanceComponent {
            id: loader.clone(),
            version: version.clone(),
            source: None,
        });
    }

    (
        LocalVersionEntry {
            version_id: version_id.to_string(),
            display_name: document_id(document).unwrap_or(version_id).to_string(),
            description: None,
            favorite: false,
            version_dir: dir.to_path_buf(),
            instance_id: None,
            cover: cover_for(dir, category),
            minecraft_version: Some(minecraft_version),
            version_type: document
                .get("type")
                .and_then(Value::as_str)
                .map(str::to_string),
            loader: Some(loader),
            loader_version,
            category,
            json_valid: true,
            client_jar_present,
            supported,
            issues,
        },
        components,
    )
}

fn game_argument<'a>(document: &'a Value, key: &str) -> Option<&'a str> {
    document
        .pointer("/arguments/game")?
        .as_array()?
        .windows(2)
        .find_map(|pair| {
            if pair[0].as_str() == Some(key) {
                pair[1].as_str()
            } else {
                None
            }
        })
}

/// Modern Forge and NeoForge explicitly name their release in launch arguments;
/// older profiles record it in the Maven coordinate.
fn loader_version(kind: LoaderKind, minecraft: &str, chain: &[&VersionDocument]) -> Option<String> {
    let argument = match kind {
        LoaderKind::Forge => Some("--fml.forgeVersion"),
        LoaderKind::NeoForge => Some("--fml.neoForgeVersion"),
        _ => None,
    };
    if let Some(version) =
        argument.and_then(|key| chain.iter().find_map(|doc| game_argument(&doc.json, key)))
    {
        return Some(version.to_string());
    }
    let prefixes: &[&str] = match kind {
        LoaderKind::Fabric => &["net.fabricmc:fabric-loader:"],
        LoaderKind::Quilt => &["org.quiltmc:quilt-loader:"],
        LoaderKind::Forge => &["net.minecraftforge:forge:"],
        LoaderKind::NeoForge => &["net.neoforged:neoforge:"],
        LoaderKind::Standard => return None,
    };
    for document in chain {
        let Some(libraries) = document.json.get("libraries").and_then(Value::as_array) else {
            continue;
        };
        for library in libraries {
            let Some(name) = library.get("name").and_then(Value::as_str) else {
                continue;
            };
            for prefix in prefixes {
                if let Some(rest) = name.strip_prefix(prefix) {
                    let rest = rest.split([':', '@']).next().unwrap_or(rest);
                    let rest = if kind == LoaderKind::Forge {
                        let rest = rest.strip_prefix(&format!("{minecraft}-")).unwrap_or(rest);
                        rest.strip_suffix(&format!("-{minecraft}")).unwrap_or(rest)
                    } else {
                        rest
                    };
                    if !rest.is_empty() {
                        return Some(rest.to_string());
                    }
                }
            }
        }
    }
    None
}

/// The background scan task. Starting another scan while this one runs
/// attaches to the same task instead of spawning a second enumerator.
pub(crate) struct ScanTask {
    pub(crate) worker_limit: usize,
    pub(crate) id: String,
    cancel: AtomicBool,
    progress: Mutex<ScanProgress>,
    changed: tokio::sync::watch::Sender<()>,
}

struct ScanProgress {
    state: VersionScanState,
    scope: VersionScanScope,
    started_unix_ms: u64,
    finished_unix_ms: Option<u64>,
    current: Option<String>,
    directories_visited: u64,
    pools: Vec<VersionPoolSnapshot>,
    report: GameSearchReport,
    identities: std::collections::HashMap<PathBuf, discovery::OriginId>,
    issues: Vec<VersionPoolIssue>,
    error: Option<String>,
}

impl ScanTask {
    pub(crate) fn new(id: String, include_fixed_volumes: bool) -> Self {
        Self {
            id,
            worker_limit: 8,
            cancel: AtomicBool::new(false),
            changed: tokio::sync::watch::Sender::new(()),
            progress: Mutex::new(ScanProgress {
                state: VersionScanState::Scanning,
                scope: if include_fixed_volumes {
                    VersionScanScope::FixedVolumes
                } else {
                    VersionScanScope::KnownRoots
                },
                started_unix_ms: now_unix_ms(),
                finished_unix_ms: None,
                current: None,
                directories_visited: 0,
                pools: Vec::new(),
                report: GameSearchReport::default(),
                identities: Default::default(),
                issues: Vec::new(),
                error: None,
            }),
        }
    }

    pub(crate) fn status(&self) -> VersionScanStatus {
        self.snapshot(&self.progress.lock().unwrap(), true)
    }

    pub(crate) fn set_request(&self, request: Option<GameSearchRequest>) {
        self.progress.lock().unwrap().report.request = request;
    }

    pub(crate) fn game_status(&self) -> GameSearchStatus {
        let p = self.progress.lock().unwrap();
        GameSearchStatus {
            scan: self.snapshot(&p, true),
            report: p.report.clone(),
        }
    }

    pub(crate) fn update_since(&self, received: usize) -> Result<GameSearchStatus, CommandError> {
        let p = self.progress.lock().unwrap();
        let r = &p.report;
        let locations = r
            .locations
            .get(received..)
            .ok_or_else(|| invalid_argument("扫描进度已变化，请重新查找。"))?;
        Ok(GameSearchStatus {
            scan: self.snapshot(&p, false),
            report: GameSearchReport {
                request: r.request.clone(),
                locations: locations.to_vec(),
                unreadable: r.unreadable,
                links_skipped: r.links_skipped,
                pruned: r.pruned,
            },
        })
    }

    fn snapshot(&self, progress: &ScanProgress, include_roots: bool) -> VersionScanStatus {
        VersionScanStatus {
            scan_id: self.id.clone(),
            state: progress.state,
            scope: progress.scope,
            started_unix_ms: progress.started_unix_ms,
            finished_unix_ms: progress.finished_unix_ms,
            current: progress.current.clone(),
            directories_visited: progress.directories_visited,
            pools: progress.pools.clone(),
            candidates: if include_roots {
                progress
                    .report
                    .locations
                    .iter()
                    .filter(|v| v.layout == GameLayout::Versions)
                    .map(|v| v.root.clone())
                    .collect()
            } else {
                Vec::new()
            },
            issues: progress.issues.clone(),
            error: progress.error.clone(),
        }
    }

    pub(crate) fn is_running(&self) -> bool {
        !self.progress.lock().unwrap().state.is_terminal()
    }

    pub(crate) fn changes(&self) -> tokio::sync::watch::Receiver<()> {
        self.changed.subscribe()
    }

    /// Returns true while the scan is still running. The worker observes the
    /// flag between enumeration steps and records the terminal state itself; a
    /// request after that terminal state is refused instead of claiming a
    /// cancellation that will not change anything.
    pub(crate) fn cancel(&self) -> bool {
        let progress = self.progress.lock().unwrap();
        if progress.state.is_terminal() {
            return false;
        }
        self.cancel.store(true, Ordering::SeqCst);
        true
    }

    fn push_pool(&self, pool: VersionPoolSnapshot) {
        self.progress.lock().unwrap().pools.push(pool);
        self.changed.send_replace(());
    }

    fn push_candidate(&self, found: GameLocation) {
        let identity = discovery::origin_id(&found.root, found.layout);
        let mut progress = self.progress.lock().unwrap();
        if self.cancelled() || progress.state.is_terminal() {
            return;
        }
        if let Some(identity) = identity {
            progress.identities.insert(found.root.clone(), identity);
        }
        progress.report.locations.push(found);
        drop(progress);
        self.changed.send_replace(());
    }

    fn push_issue(&self, issue: VersionPoolIssue) {
        self.progress.lock().unwrap().issues.push(issue);
        self.changed.send_replace(());
    }

    fn set_current(&self, path: &Path, visited: u64) {
        let mut progress = self.progress.lock().unwrap();
        progress.current = Some(path.to_string_lossy().into_owned());
        progress.directories_visited = progress.directories_visited.max(visited);
        drop(progress);
        self.changed.send_replace(());
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn finish(&self, state: VersionScanState, error: Option<String>, directories_visited: u64) {
        let mut progress = self.progress.lock().unwrap();
        if progress.state.is_terminal() {
            return;
        }
        progress.state = if state == VersionScanState::Completed && self.cancelled() {
            VersionScanState::Cancelled
        } else {
            state
        };
        progress.finished_unix_ms = Some(now_unix_ms());
        progress.current = None;
        progress.directories_visited = directories_visited;
        progress.error = error;
        drop(progress);
        self.changed.send_replace(());
    }
}

/// One task per service. New location searches are read-only. Older callers
/// retain their known-root refresh and registration semantics.
pub(crate) fn spawn_scan(
    task: Arc<ScanTask>,
    data_dir: PathBuf,
    managed: Vec<(String, String, PathBuf)>,
    include_fixed_volumes: bool,
    search: Option<GameSearchRequest>,
    register: RegisterFn,
) {
    let worker_task = Arc::clone(&task);
    match std::thread::Builder::new()
        .name("ylmcl-version-scan".to_string())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if let Some(request) = search {
                    discovery::search(&worker_task, &data_dir, managed, request);
                } else {
                    run_scan(
                        worker_task.clone(),
                        data_dir,
                        managed,
                        include_fixed_volumes,
                        register,
                    );
                }
            }));
            if result.is_err() {
                let visited = worker_task.progress.lock().unwrap().directories_visited;
                worker_task.finish(
                    VersionScanState::Failed,
                    Some("查找意外中断。已找到的游戏仍可查看。".into()),
                    visited,
                );
            }
        }) {
        Ok(_) => {}
        Err(error) => task.finish(
            VersionScanState::Failed,
            Some(format!("cannot start version scan worker: {error}")),
            0,
        ),
    }
}

fn run_scan(
    task: Arc<ScanTask>,
    data_dir: PathBuf,
    managed: Vec<(String, String, PathBuf)>,
    include_fixed_volumes: bool,

    register: RegisterFn,
) {
    let document = match read_document(&data_dir) {
        Ok(roots) => roots,
        Err(error) => {
            task.finish(VersionScanState::Failed, Some(error.to_string()), 0);
            return;
        }
    };
    let exclusions = RootExclusions::new(&document.excluded_roots);
    let registered = document.roots;
    let registered_keys: HashSet<String> =
        registered.iter().map(|root| path_key(&root.path)).collect();
    let managed_keys: HashSet<String> = managed.iter().map(|(_, _, root)| path_key(root)).collect();
    let mut found: Vec<PathBuf> = Vec::new();
    // Known roots first: registered roots and the conventional Minecraft
    // locations. Launcher-managed instance game directories are never walked.
    // The first screen stays usable while the deep pass continues.
    let mut visited_keys: HashSet<String> = HashSet::new();
    let mut visited = 0;
    for root in known_roots(&registered) {
        if task.cancelled() {
            break;
        }
        let key = path_key(&root);
        if visited_keys.contains(&key) || managed_keys.contains(&key) || exclusions.contains(&root)
        {
            continue;
        }
        if root.is_dir() {
            visited += 1;
            task.set_current(&root, visited);
        }
        if !is_game_root(&root) {
            // A registered root that stopped looking like a game root is
            // reported, not silently dropped.
            if registered_keys.contains(&key) {
                task.push_issue(VersionPoolIssue {
                    path: root.clone(),
                    message: "registered root no longer contains versions/ with a version document"
                        .to_string(),
                });
            }
            continue;
        }
        visited_keys.insert(key);
        match classify_discovered_root(&root) {
            Ok(classified) => {
                found.push(root.clone());
                task.push_pool(register_pool(classified, |root, entry, parts| {
                    register(root, &entry.version_id, parts)
                }));
            }
            Err(issue) => task.push_issue(issue),
        }
    }

    if include_fixed_volumes && !task.cancelled() {
        let mut blocked: Vec<_> = managed.iter().map(|(_, _, root)| root.clone()).collect();
        blocked.extend(registered.iter().map(|r| r.path.clone()));
        blocked.extend(found.iter().cloned());
        blocked.extend(document.excluded_roots);
        blocked.push(data_dir.clone());
        visited = discovery::volumes(&task, fixed_drives(), blocked, visited);
    }

    if let Err(error) = persist_roots(&data_dir, &found) {
        task.push_issue(VersionPoolIssue {
            path: pools_file(&data_dir),
            message: format!("cannot persist discovered roots: {error}"),
        });
    }

    if task.cancelled() {
        task.finish(VersionScanState::Cancelled, None, visited);
    } else {
        task.finish(VersionScanState::Completed, None, visited);
    }
}

fn classify_discovered_root(root: &Path) -> Result<ClassifiedPool, VersionPoolIssue> {
    classify_pool_detailed(
        root,
        VersionPoolKind::Discovered,
        pool_id_for_root(root),
        pool_name_for_root(root),
        Some(now_unix_ms()),
    )
}

#[cfg(windows)]
fn drive_kind(letter: u8) -> u32 {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root_path_name: *const u16) -> u32;
    }
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: the drive root is NUL terminated and remains live through the call.
    unsafe { GetDriveTypeW(root.as_ptr()) }
}

#[cfg(windows)]
pub(crate) fn fixed_drives() -> Vec<PathBuf> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
    }
    const DRIVE_FIXED: u32 = 3;
    let mut drives = Vec::new();
    // The mask avoids touching missing drive letters. GetDriveTypeW
    // distinguishes local disks before any enumeration.
    // SAFETY: no pointer arguments, returns a bit mask.
    let mask = unsafe { GetLogicalDrives() };
    for letter in b'A'..=b'Z' {
        if mask & (1 << (letter - b'A')) == 0 {
            continue;
        }
        if drive_kind(letter) == DRIVE_FIXED {
            drives.push(PathBuf::from(format!("{}:\\", letter as char)));
        }
    }
    drives
}

#[cfg(not(windows))]
pub(crate) fn fixed_drives() -> Vec<PathBuf> {
    // The first package baseline is Windows; other platforms only do the
    // known-root pass instead of claiming a deep scan they did not run.
    Vec::new()
}

/// List projection result: pools, read issues, and the scan the caller is
/// observing.
pub(crate) type PoolList = (
    Vec<VersionPoolSnapshot>,
    Vec<VersionPoolIssue>,
    Option<VersionScanStatus>,
    Vec<PathBuf>,
);

/// Read-side projection used by `list_version_pools`: managed pools first,
/// then registered external roots.
pub(crate) fn list_pools(
    data_dir: &Path,
    active_scan: Option<VersionScanStatus>,
) -> Result<PoolList, CommandError> {
    let registry = instances::load_registry(data_dir)?;
    let mut pools: Vec<VersionPoolSnapshot> = Vec::new();
    let mut issues: Vec<VersionPoolIssue> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for instance in registry
        .instances
        .iter()
        .filter(|instance| !instance.is_local())
    {
        let instance_id = instance.id();
        let instance_name = &instance.document.name;
        let root = normalize(&instance.game_dir());
        seen.insert(path_key(&root));
        let name = format!("实例：{instance_name}");
        match classify_pool(
            &root,
            VersionPoolKind::Managed,
            instance_id.to_string(),
            name,
            None,
        ) {
            Ok(mut pool) => {
                attach_managed_version(instance, &mut pool);
                pools.push(pool);
            }
            Err(issue) => {
                // An instance that was never installed has no versions yet;
                // that is an empty pool, not a broken one. A real read error
                // is reported.
                if root.join("versions").exists() {
                    issues.push(issue);
                }
                pools.push(empty_pool(
                    &root,
                    VersionPoolKind::Managed,
                    instance_id.to_string(),
                    format!("实例：{instance_name}"),
                ));
            }
        }
    }

    let doc = read_document(data_dir)?;
    let exclusions = RootExclusions::new(&doc.excluded_roots);
    for registered in doc.roots {
        let root = normalize(&registered.path);
        if exclusions.contains(&root) {
            continue;
        }
        let key = path_key(&root);
        if !seen.insert(key) {
            continue;
        }
        match classify_pool(
            &root,
            VersionPoolKind::Discovered,
            pool_id_for_root(&root),
            pool_name_for_root(&root),
            registered.last_scan_unix_ms,
        ) {
            Ok(mut pool) => {
                fill_local_ids(&registry, &mut pool);
                pools.push(pool);
            }
            Err(issue) => {
                issues.push(issue);
                pools.push(empty_pool(
                    &root,
                    VersionPoolKind::Discovered,
                    pool_id_for_root(&root),
                    pool_name_for_root(&root),
                ));
            }
        }
    }

    let active_scan = active_scan.map(|mut scan| {
        scan.pools
            .retain(|pool| !exclusions.contains(&pool.pool.root));
        scan.candidates.retain(|path| !exclusions.contains(path));
        scan
    });
    Ok((pools, issues, active_scan, doc.excluded_roots))
}

/// The stable id of a registered local version is derived from its root and
/// folder, so the read side can fill it without writing an instance document.
/// Only ids with an existing registration are exposed: a version folder added
/// after the last scan is listed but must be registered before it can launch.
fn fill_local_ids(registry: &instances::Registry, pool: &mut VersionPoolSnapshot) {
    for entry in &mut pool.versions {
        if entry.instance_id.is_some() {
            continue;
        }
        let Ok((_, id)) = instances::local_layout(&pool.pool.root, &entry.version_id) else {
            continue;
        };
        if let Some(instance) = registry.find(&id) {
            entry.instance_id = Some(id);
            personalize(instance, entry);
        }
    }
}

pub(crate) fn attach_managed_version(
    instance: &instances::LoadedInstance,
    pool: &mut VersionPoolSnapshot,
) {
    if let Ok(version) = instance.runtime_version() {
        let target = path_key(&instance.version_dir(&version));
        if let Some(entry) = pool
            .versions
            .iter_mut()
            .find(|entry| path_key(&entry.version_dir) == target)
        {
            entry.instance_id = Some(instance.id().to_string());
            entry.display_name = instance.document.name.clone();
            personalize(instance, entry);
        }
    }
}

fn empty_pool(
    root: &Path,
    kind: VersionPoolKind,
    pool_id: String,
    name: String,
) -> VersionPoolSnapshot {
    VersionPoolSnapshot {
        pool: VersionPoolSummary {
            pool_id,
            kind,
            root: normalize(root),
            name,
            version_count: 0,
            last_scan_unix_ms: None,
        },
        versions: Vec::new(),
    }
}

/// Handle one manual "add existing folder". The path is validated by real
/// structure and registered with the same identity rules as a scan find.
pub(crate) fn add_root(
    data_dir: &Path,
    request: &AddVersionRootRequest,
) -> Result<ClassifiedPool, CommandError> {
    let raw = &request.path;
    if raw.as_os_str().is_empty() {
        return Err(invalid_argument("path must not be empty"));
    }
    let root = normalize(raw);
    let metadata = fs::metadata(&root)
        .map_err(|error| invalid_argument(format!("cannot access {}: {error}", root.display())))?;
    if !metadata.is_dir() {
        return Err(invalid_argument(format!(
            "{} is a file, not a game directory",
            root.display()
        )));
    }
    if !is_game_root(&root) {
        return Err(invalid_argument(format!(
            "{} does not look like a Minecraft game root: expected versions/ with at least one <name>/<name>.json",
            root.display()
        )));
    }

    let managed = managed_roots(data_dir)?;
    let physical_root = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
    if let Some((instance_id, name, _)) = managed.iter().find(|(_, _, managed_root)| {
        let physical = fs::canonicalize(managed_root).unwrap_or_else(|_| managed_root.clone());
        path_key(&physical) == path_key(&physical_root)
    }) {
        return classify_pool_detailed(
            &root,
            VersionPoolKind::Managed,
            instance_id.clone(),
            format!("实例：{name}"),
            None,
        )
        .map_err(pool_issue_to_error);
    }

    if RootExclusions::new(&read_document(data_dir)?.excluded_roots).contains(&root) {
        return Err(invalid_argument(
            "此目录已在排除范围内，请先在版本库取消排除。",
        ));
    }
    let registered = persist_roots(data_dir, std::slice::from_ref(&root)).map_err(|error| {
        CommandError::new(
            error.code,
            format!("cannot register {}: {}", root.display(), error.message),
        )
    })?;
    if !registered
        .iter()
        .any(|item| path_key(&item.path) == path_key(&root))
    {
        return Err(invalid_argument(
            "此目录已在排除范围内，请先在版本库取消排除。",
        ));
    }
    classify_pool_detailed(
        &root,
        VersionPoolKind::Discovered,
        pool_id_for_root(&root),
        pool_name_for_root(&root),
        Some(now_unix_ms()),
    )
    .map_err(pool_issue_to_error)
}

fn pool_issue_to_error(issue: VersionPoolIssue) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!(
            "cannot read versions in {}: {}",
            issue.path.display(),
            issue.message
        ),
    )
}

const SCAN_MARKER_FILE: &str = "version-scan.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ScanMarker {
    schema_version: u32,
    #[serde(default)]
    automatic_started_unix_ms: Option<u64>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

impl Default for ScanMarker {
    fn default() -> Self {
        Self {
            schema_version: 1,
            automatic_started_unix_ms: None,
            extra: BTreeMap::new(),
        }
    }
}

fn read_scan_marker(data_dir: &Path) -> Result<ScanMarker, CommandError> {
    let file = data_dir.join(SCAN_MARKER_FILE);
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ScanMarker::default())
        }
        Err(error) => return Err(storage_error(&file, "read scan state", error)),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|error| {
        invalid_argument(format!(
            "version scan state {} is not valid JSON ({error}); left unchanged",
            file.display()
        ))
    })?;
    let schema = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if schema != 1 {
        return Err(invalid_argument(format!(
            "version scan state {} uses unsupported schema_version {schema}; left unchanged",
            file.display()
        )));
    }
    serde_json::from_value(value).map_err(|error| {
        invalid_argument(format!(
            "version scan state {} has an unknown shape ({error}); left unchanged",
            file.display()
        ))
    })
}

/// Consume the one automatic first scan for this data directory. The marker is
/// written before returning true, so a crash or a second window cannot trigger
/// another automatic pass. A manual scan remains available at any time.
pub(crate) fn consume_auto_scan_marker(data_dir: &Path) -> Result<bool, CommandError> {
    let file = data_dir.join(SCAN_MARKER_FILE);
    let _guard = ylmcl_storage::FileLease::acquire_exclusive(&file.with_extension("lease"))
        .map_err(|error| storage_error(&file, "lock", error))?;
    let mut marker = read_scan_marker(data_dir)?;
    if marker.automatic_started_unix_ms.is_some() {
        return Ok(false);
    }
    marker.automatic_started_unix_ms = Some(now_unix_ms());
    fs::create_dir_all(data_dir).map_err(|error| storage_error(data_dir, "create", error))?;
    let bytes = serde_json::to_vec_pretty(&marker).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode version scan state: {error}"),
        )
    })?;
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))?;
    Ok(true)
}

/// Validate a start request before the service records a task.
pub(crate) fn validate_start_request(
    _request: &StartVersionScanRequest,
) -> Result<(), CommandError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write(path: &Path, value: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, value).unwrap();
    }

    #[tokio::test]
    async fn shelf_uses_current_registry_and_rechecks_local_versions_on_refresh() {
        let data = TempDir::new().unwrap();
        let app = crate::AppService::new(crate::AppConfig {
            data_dir: Some(data.path().join("data")),
            ..Default::default()
        })
        .unwrap();
        let root = vanilla_root();
        let count = std::env::var("YLMCL_SHELF_SAMPLE")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(3)
            .clamp(3, 128);
        for n in 1..count {
            let id = format!("game-{n}");
            let dir = root.path().join("versions").join(&id);
            write(
                &dir.join(format!("{id}.json")),
                &format!(
                    r#"{{"id":"{id}","type":"release","mainClass":"net.minecraft.client.main.Main"}}"#
                ),
            );
            write(&dir.join(format!("{id}.jar")), "jar");
        }
        let pool = app
            .add_version_root(AddVersionRootRequest {
                path: root.path().into(),
            })
            .unwrap();
        let chosen = pool
            .versions
            .iter()
            .find(|v| v.version_id == "1.20.1")
            .unwrap()
            .instance_id
            .clone()
            .unwrap();
        app.select_instance(ylmcl_contract::SelectInstanceRequest {
            instance_id: chosen.clone(),
        })
        .unwrap();
        for round in 0..if count > 3 { 6 } else { 2 } {
            let baseline = || async {
                let list = app.open_instances().await.unwrap();
                list.instances
                    .into_iter()
                    .map(|game| {
                        let card = app.instance_card(&game.id).unwrap();
                        (game, card)
                    })
                    .collect::<Vec<_>>()
            };
            let start = std::time::Instant::now();
            let (before, after, first) = if round % 2 == 0 {
                let before = baseline().await;
                let elapsed = start.elapsed();
                (before, app.open_instance_shelf().await.unwrap(), elapsed)
            } else {
                let after = app.open_instance_shelf().await.unwrap();
                let elapsed = start.elapsed();
                (baseline().await, after, elapsed)
            };
            let second = start.elapsed() - first;
            if count > 3 {
                let (old, new) = if round % 2 == 0 {
                    (first, second)
                } else {
                    (second, first)
                };
                eprintln!(
                    "shelf {count} old_us {} new_us {}",
                    old.as_micros(),
                    new.as_micros()
                );
            }
            assert_eq!(before.len(), count);
            assert_eq!(after.rows.len(), count);
            for ((game, card), (old, expected)) in after.rows.into_iter().zip(before) {
                assert_eq!(game, old);
                assert_eq!(game.selected, game.id == chosen);
                let card = card.unwrap();
                assert_eq!(card, expected);
                if game.selected {
                    assert_eq!(
                        card.automatic_category == VersionCategory::Broken,
                        round > 0
                    );
                }
            }
            if round == 0 {
                write(&root.path().join("versions/1.20.1/1.20.1.json"), "{");
            }
        }
    }

    #[tokio::test]
    async fn inherited_covers_do_not_cross_roots_or_outlive_a_refresh() {
        let data = TempDir::new().unwrap();
        let app = crate::AppService::new(crate::AppConfig {
            data_dir: Some(data.path().into()),
            ..Default::default()
        })
        .unwrap();
        let roots = [vanilla_root(), vanilla_root()];
        let mut children = Vec::new();
        for root in &roots {
            for name in ["child-a", "child-b"] {
                let path = root.path().join("versions").join(name);
                write(
                    &path.join(format!("{name}.json")),
                    &format!(r#"{{"id":"{name}","inheritsFrom":"1.20.1"}}"#),
                );
            }
            let pool = app
                .add_version_root(AddVersionRootRequest {
                    path: root.path().to_owned(),
                })
                .unwrap();
            children.push(
                pool.versions
                    .iter()
                    .filter(|v| v.version_id.starts_with("child-"))
                    .map(|v| v.instance_id.clone().unwrap())
                    .collect::<Vec<_>>(),
            );
        }
        for broken in [None, Some(1), Some(0), None] {
            for (i, root) in roots.iter().enumerate() {
                let path = root.path().join("versions/1.20.1/1.20.1.json");
                write(
                    &path,
                    if broken == Some(i) {
                        "{"
                    } else {
                        r#"{"id":"1.20.1","type":"release","mainClass":"net.minecraft.client.main.Main"}"#
                    },
                );
            }
            let shelf = app.open_instance_shelf().await.unwrap();
            for (i, ids) in children.iter().enumerate() {
                assert_eq!(ids.len(), 2);
                for id in ids {
                    let (_, card) = shelf.rows.iter().find(|r| &r.0.id == id).unwrap();
                    let category = card.as_ref().unwrap().automatic_category;
                    assert_eq!(category, app.instance_card(id).unwrap().automatic_category);
                    assert_eq!(category == VersionCategory::Broken, broken == Some(i));
                }
            }
        }
    }

    #[tokio::test]
    async fn managed_cards_use_their_own_marker_and_keep_inherited_jar_semantics() {
        let data = TempDir::new().unwrap();
        let app = crate::AppService::new(crate::AppConfig {
            data_dir: Some(data.path().into()),
            ..Default::default()
        })
        .unwrap();
        let inst = app
            .create_instance(ylmcl_contract::CreateInstanceRequest::new(
                "managed", "1.20.1",
            ))
            .unwrap();
        let dir = inst.game_dir.join("versions");
        write(&dir.join("base/base.jar"), "base");
        for (doc, installed) in [
            (r#"{"id":"1.20.1","jar":"base","type":"release"}"#, true),
            ("{", false),
            (r#"{"id":"1.20.1","jar":"missing"}"#, false),
        ] {
            write(&dir.join("1.20.1/1.20.1.json"), doc);
            let (summary, card) = app.open_instance_shelf().await.unwrap().rows.pop().unwrap();
            assert_eq!(summary.installed, installed);
            assert_eq!(summary, app.instance(&inst.id).unwrap());
            assert_eq!(card.unwrap(), app.instance_card(&inst.id).unwrap());
        }
    }

    fn test_register() -> RegisterFn {
        Arc::new(
            |_root: &Path, folder: &str, _components: Vec<InstanceComponent>| {
                Ok(format!("i-test-{folder}"))
            },
        )
    }

    fn vanilla_root() -> TempDir {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        write(
            &root.join("versions/1.20.1/1.20.1.json"),
            r#"{"id":"1.20.1","type":"release","mainClass":"net.minecraft.client.main.Main"}"#,
        );
        write(&root.join("versions/1.20.1/1.20.1.jar"), "jar");
        temp
    }

    #[test]
    fn a_real_versions_tree_is_a_game_root() {
        let temp = vanilla_root();
        assert!(is_game_root(temp.path()));
        let empty = TempDir::new().unwrap();
        fs::create_dir_all(empty.path().join("versions")).unwrap();
        assert!(!is_game_root(empty.path()));
        fs::create_dir_all(empty.path().join(".minecraft")).unwrap();
        assert!(!is_game_root(&empty.path().join(".minecraft")));
    }

    #[test]
    fn deep_scan_reports_a_nested_candidate_without_registering_it() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("games/custom");
        write(
            &root.join("versions/1.20.1/1.20.1.json"),
            r#"{"id":"1.20.1","type":"release","mainClass":"net.minecraft.client.main.Main"}"#,
        );
        write(&root.join("versions/1.20.1/1.20.1.jar"), "jar");
        let task = Arc::new(ScanTask::new("scan-deep".to_string(), true));
        discovery::volumes(
            &task,
            vec![temp.path().to_owned(), temp.path().to_owned()],
            Vec::new(),
            0,
        );
        let status = task.status();
        assert_eq!(status.candidates, [root]);
        assert!(status.pools.is_empty());
    }

    #[test]
    fn deep_scan_skips_cache_and_test_trees_without_hiding_custom_game_roots() {
        let temp = TempDir::new().unwrap();
        let base = temp.path();
        let player_root = base.join("user-games/cache");
        for root in [
            &player_root,
            &base.join("download/cache/sample"),
            &base.join("project/fixtures/game"),
            &base.join("another-profile/instances/i-123/game"),
        ] {
            write(
                &root.join("versions/1.20.1/1.20.1.json"),
                r#"{"id":"1.20.1","type":"release","mainClass":"net.minecraft.client.main.Main"}"#,
            );
            write(&root.join("versions/1.20.1/1.20.1.jar"), "jar");
        }
        write(&base.join("download/cache/.ylmcl/use.lease"), "");
        write(&base.join("project/Cargo.toml"), "[workspace]");
        write(&base.join("another-profile/launcher.json"), "{}");
        write(
            &base.join("another-profile/instances/i-123/instance.json"),
            "{}",
        );

        let task = Arc::new(ScanTask::new("scan-pruned".to_string(), true));
        discovery::volumes(&task, vec![base.to_owned()], Vec::new(), 0);
        assert_eq!(task.status().candidates, [player_root]);
    }

    #[tokio::test]
    async fn excluded_roots_are_hidden_and_restored_without_editing_instance_files() {
        use ylmcl_contract::AddVersionRootRequest;
        let temp = TempDir::new().unwrap();
        let data = temp.path().join("profile");
        let hidden_parent = temp.path().join("lab");
        let roots = [hidden_parent.join("copies"), temp.path().join("lab-play")];
        let app = crate::AppService::new(crate::AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap();
        let mut ids = Vec::new();
        for root in &roots {
            write(
                &root.join("versions/1.20.1/1.20.1.json"),
                r#"{"id":"1.20.1","type":"release","mainClass":"net.minecraft.client.main.Main"}"#,
            );
            write(&root.join("versions/1.20.1/1.20.1.jar"), "jar");
            let result = app
                .add_version_root(AddVersionRootRequest { path: root.clone() })
                .unwrap();
            ids.push(result.versions[0].instance_id.clone().unwrap());
        }
        let document = data.join("instances").join(&ids[0]).join("instance.json");
        let before = fs::read(&document).unwrap();
        app.set_version_discovery_exclusions(vec![hidden_parent.clone()])
            .unwrap();
        let result = app.open_instances().await.unwrap();
        assert_eq!(
            result.instances.iter().map(|i| &i.id).collect::<Vec<_>>(),
            [&ids[1]]
        );
        assert_eq!(app.list_instances().unwrap().instances.len(), 1);
        let pools = app.list_version_pools().unwrap();
        assert!(app.visible_instance(&ids[0]).is_err());
        assert_eq!(app.visible_instance(&ids[1]).unwrap().id, ids[1]);
        assert_eq!(pools.excluded_roots, [hidden_parent]);
        assert_eq!(pools.pools[0].pool.root, roots[1]);
        assert!(app
            .add_version_root(AddVersionRootRequest {
                path: roots[0].clone()
            })
            .is_err());
        assert_eq!(fs::read(&document).unwrap(), before);
        assert!(roots[0].join("versions/1.20.1/1.20.1.jar").is_file());
        app.set_version_discovery_exclusions(vec![]).unwrap();
        assert_eq!(app.visible_instance(&ids[0]).unwrap().id, ids[0]);
        assert_eq!(app.open_instances().await.unwrap().instances.len(), 2);
        assert_eq!(fs::read(&document).unwrap(), before);
    }

    #[test]
    fn classification_separates_vanilla_loader_and_broken_rows() {
        let temp = vanilla_root();
        let root = temp.path();
        write(
            &root.join("versions/fabric-loader-0.16.9-1.20.1/fabric-loader-0.16.9-1.20.1.json"),
            r#"{"id":"fabric-loader-0.16.9-1.20.1","inheritsFrom":"1.20.1","type":"release",
"mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient",
"libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9"}]}"#,
        );
        write(
            &root.join("versions/broken/broken.json"),
            r#"{"id":"broken","inheritsFrom":"missing-parent"}"#,
        );
        write(&root.join("versions/no-json/readme.txt"), "x");

        let pool = classify_pool(
            root,
            VersionPoolKind::Discovered,
            "pool".to_string(),
            "root".to_string(),
            None,
        )
        .unwrap();

        assert_eq!(pool.versions.len(), 4);
        let vanilla = pool
            .versions
            .iter()
            .find(|entry| entry.version_id == "1.20.1")
            .unwrap();
        assert_eq!(vanilla.category, VersionCategory::Vanilla);
        assert_eq!(vanilla.minecraft_version.as_deref(), Some("1.20.1"));
        assert!(vanilla.client_jar_present);
        assert!(vanilla.supported);

        let fabric = pool
            .versions
            .iter()
            .find(|entry| entry.version_id == "fabric-loader-0.16.9-1.20.1")
            .unwrap();
        assert_eq!(fabric.category, VersionCategory::ModCapable);
        assert_eq!(fabric.loader.as_deref(), Some("fabric"));
        assert_eq!(fabric.minecraft_version.as_deref(), Some("1.20.1"));

        let broken = pool
            .versions
            .iter()
            .find(|entry| entry.version_id == "broken")
            .unwrap();
        assert_eq!(broken.category, VersionCategory::Broken);
        assert!(broken
            .issues
            .iter()
            .any(|issue| issue.code == VersionIssueCode::MissingParent));

        let no_json = pool
            .versions
            .iter()
            .find(|entry| entry.version_id == "no-json")
            .unwrap();
        assert!(no_json
            .issues
            .iter()
            .any(|issue| issue.code == VersionIssueCode::UnreadableVersionJson));
    }

    #[test]
    fn covers_follow_broken_player_loader_and_vanilla_priority() {
        let temp = vanilla_root();
        let root = temp.path();
        write(
            &root.join("versions/fabric-loader-0.16.9-1.20.1/fabric-loader-0.16.9-1.20.1.json"),
            r#"{"id":"fabric-loader-0.16.9-1.20.1","inheritsFrom":"1.20.1","type":"release",
"libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9"}]}"#,
        );
        let pool = classify_pool(
            root,
            VersionPoolKind::Discovered,
            "pool".to_string(),
            "root".to_string(),
            None,
        )
        .unwrap();
        let cover = |id: &str| {
            pool.versions
                .iter()
                .find(|entry| entry.version_id == id)
                .unwrap()
                .cover
                .clone()
        };
        assert_eq!(cover("1.20.1").kind, VersionCoverKind::Vanilla);
        assert_eq!(
            cover("fabric-loader-0.16.9-1.20.1").kind,
            VersionCoverKind::LoaderDefault
        );

        // A player image wins over the loader/vanilla default.
        let image = root.join("versions/1.20.1/.ylmcl/cover.png");
        fs::create_dir_all(image.parent().unwrap()).unwrap();
        fs::write(&image, b"GIF89a-fixture").unwrap();
        let pool = classify_pool(
            root,
            VersionPoolKind::Discovered,
            "pool".to_string(),
            "root".to_string(),
            None,
        )
        .unwrap();
        let vanilla = pool
            .versions
            .iter()
            .find(|entry| entry.version_id == "1.20.1")
            .unwrap();
        assert_eq!(vanilla.cover.kind, VersionCoverKind::PlayerImage);
        assert_eq!(vanilla.cover.image_path.as_deref(), Some(image.as_path()));

        // A broken row keeps the red-stone source even if an image exists.
        write(&root.join("versions/broken/broken.json"), "{ not json }");
        let pool = classify_pool(
            root,
            VersionPoolKind::Discovered,
            "pool".to_string(),
            "root".to_string(),
            None,
        )
        .unwrap();
        let broken = pool
            .versions
            .iter()
            .find(|entry| entry.version_id == "broken")
            .unwrap();
        assert_eq!(broken.cover.kind, VersionCoverKind::Broken);
    }

    #[test]
    fn a_vanilla_version_without_jar_stays_vanilla_but_can_be_completed() {
        let temp = TempDir::new().unwrap();
        write(
            &temp.path().join("versions/1.21/1.21.json"),
            r#"{"id":"1.21","type":"release"}"#,
        );
        let pool = classify_pool(
            temp.path(),
            VersionPoolKind::Discovered,
            "pool".into(),
            "root".into(),
            None,
        )
        .unwrap();
        let entry = &pool.versions[0];
        assert_eq!(entry.category, VersionCategory::Vanilla);
        assert!(!entry.client_jar_present);
        assert!(entry
            .issues
            .iter()
            .any(|issue| issue.code == VersionIssueCode::MissingClientJar));
    }

    #[test]
    fn independent_scanners_claim_once_and_keep_all_registered_roots() {
        const WRITERS: usize = 12;
        let data = TempDir::new().unwrap();
        let barrier = std::sync::Barrier::new(WRITERS);
        let claims: usize = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..WRITERS)
                .map(|index| {
                    let path = data.path();
                    let barrier = &barrier;
                    scope.spawn(move || {
                        barrier.wait();
                        let claimed = consume_auto_scan_marker(path).unwrap();
                        persist_roots(path, &[path.join(index.to_string())]).unwrap();
                        usize::from(claimed)
                    })
                })
                .collect();
            jobs.into_iter().map(|job| job.join().unwrap()).sum()
        });
        assert_eq!(claims, 1);
        assert_eq!(read_registry(data.path()).unwrap().len(), WRITERS);
    }

    #[test]
    fn adding_a_directory_requires_structural_evidence() {
        let data = TempDir::new().unwrap();

        let candidate = TempDir::new().unwrap();
        let error = add_root(
            data.path(),
            &AddVersionRootRequest {
                path: candidate.path().to_path_buf(),
            },
        )
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("versions/"), "{error}");

        let root = vanilla_root();
        let pool = add_root(
            data.path(),
            &AddVersionRootRequest {
                path: root.path().to_path_buf(),
            },
        )
        .unwrap()
        .snapshot;
        assert_eq!(pool.pool.kind, VersionPoolKind::Discovered);
        assert_eq!(pool.versions.len(), 1);
        let registered = read_registry(data.path()).unwrap();
        assert_eq!(registered.len(), 1);
        assert_eq!(path_key(&registered[0].path), path_key(root.path()));
    }

    #[test]
    fn registering_the_same_root_twice_keeps_one_entry() {
        let data = TempDir::new().unwrap();
        let root = vanilla_root();

        for _ in 0..2 {
            add_root(
                data.path(),
                &AddVersionRootRequest {
                    path: root.path().to_path_buf(),
                },
            )
            .unwrap();
        }
        assert_eq!(read_registry(data.path()).unwrap().len(), 1);
    }

    #[test]
    fn scan_watch_coalesces_notifications_and_publishes_terminal_state() {
        let task = ScanTask::new("watch-test".to_owned(), true);
        let mut changes = task.changes();
        assert!(!changes.has_changed().unwrap());
        task.set_current(Path::new("candidate"), 25);
        task.push_candidate(GameLocation {
            root: PathBuf::from("candidate"),
            layout: GameLayout::Versions,
            name: None,
            minecraft: None,
            versions: 1,
            review: false,
        });
        assert!(changes.has_changed().unwrap());
        drop(changes.borrow_and_update());
        assert!(!changes.has_changed().unwrap());
        assert_eq!(task.status().directories_visited, 25);
        assert!(task.cancel());
        assert!(!changes.has_changed().unwrap()); // request is not terminal
        task.finish(VersionScanState::Cancelled, None, 26);
        assert!(changes.has_changed().unwrap());
        assert_eq!(task.status().state, VersionScanState::Cancelled);
        drop(changes.borrow_and_update());
        task.finish(VersionScanState::Completed, None, 27);
        assert!(!changes.has_changed().unwrap());
    }

    #[test]
    fn cancelling_before_any_result_keeps_the_task_terminal() {
        let task = ScanTask::new("scan-1".to_string(), false);
        assert!(task.cancel());
        task.finish(VersionScanState::Cancelled, None, 0);
        assert!(
            !task.cancel(),
            "a terminal scan cannot be cancelled a second time"
        );
        let status = task.status();
        assert_eq!(status.state, VersionScanState::Cancelled);
        assert!(status.finished_unix_ms.is_some());
    }

    #[test]
    fn a_scan_cancelled_before_start_reports_cancelled_and_no_pools() {
        let data = TempDir::new().unwrap();
        let root = vanilla_root();
        persist_roots(data.path(), &[root.path().to_path_buf()]).unwrap();
        let task = Arc::new(ScanTask::new("scan-2".to_string(), false));
        task.cancel();
        run_scan(
            Arc::clone(&task),
            data.path().to_path_buf(),
            Vec::new(),
            false,
            test_register(),
        );
        let status = task.status();
        assert_eq!(status.state, VersionScanState::Cancelled);
        assert!(status.pools.is_empty());
    }

    #[test]
    fn a_known_root_scan_reports_the_registered_pool() {
        let data = TempDir::new().unwrap();
        let root = vanilla_root();
        persist_roots(data.path(), &[root.path().to_path_buf()]).unwrap();
        let task = Arc::new(ScanTask::new("scan-3".to_string(), false));
        run_scan(
            Arc::clone(&task),
            data.path().to_path_buf(),
            Vec::new(),
            false,
            test_register(),
        );
        let status = task.status();
        assert_eq!(status.state, VersionScanState::Completed);
        assert!(status.directories_visited > 0);
        assert!(status
            .pools
            .iter()
            .any(|pool| path_key(&pool.pool.root) == path_key(root.path())));

        let (pools, issues, _, _) = list_pools(data.path(), None).unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert!(pools
            .iter()
            .any(|pool| path_key(&pool.pool.root) == path_key(root.path())));
    }
}
