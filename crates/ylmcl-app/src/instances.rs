//! Persisted launcher instances.
//!
//! An instance lives in `<data>/instances/<stable-id>/`. The directory name is
//! derived from the instance id, never from the display name or the Minecraft
//! version string: renaming an instance only rewrites its document, and a
//! version id such as `1.20.1` (or `CON`) never becomes the instance's
//! identity. The game files stay under `<instance>/game` by default.
//!
//! Schema version 1 is the current document. Schema 0 (a document without
//! `schema_version`) is migrated on read. A newer or malformed document is
//! reported and left byte-for-byte untouched; the launcher never guesses at a
//! shape it does not understand.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ylmcl_contract::{
    CommandError, CreateInstanceRequest, ErrorCode, InstanceComponent, InstanceIssue, InstanceJava,
    InstanceSource, InstanceSourceKind, InstanceSummary, LauncherSettings, LauncherStateDto,
    ListInstancesResponse, OfflineIdentity, RenameInstanceRequest, SelectInstanceRequest,
    SetInstanceIsolationRequest, SetInstanceLoaderRequest, SetLauncherIsolationRequest,
    SetLauncherSettingsRequest, INSTANCE_SCHEMA_VERSION,
};
use ylmcl_core::{offline_uuid, safe_name, IsolationFacts, IsolationPolicy};
use ylmcl_orchestrator::InstallOutcome;
use ylmcl_storage::{write_atomic, write_atomic_blocking};

pub(crate) const INSTANCES_DIR: &str = "instances";
pub(crate) const INSTANCE_FILE: &str = "instance.json";
const LAUNCHER_FILE: &str = "launcher.json";
const LAUNCHER_SCHEMA_VERSION: u32 = 1;
const GAME_COMPONENT: &str = "game";

/// Reading a registry either only observes disk or may finish pending
/// migrations. Listing/status must never write; operations that change an
/// instance (install, launch, rename, config) use `Migrate` so their later
/// write has a schema-1 document to update.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RegistryWrite {
    ReadOnly,
    Migrate,
}
const LEGACY_KEYS: &[&str] = &[
    "schema_version",
    "id",
    "instance_id",
    "name",
    "display_name",
    "title",
    "version",
    "game_version",
    "minecraft_version",
    "gameVersion",
    "java",
    "player_name",
    "player",
    "source",
    "components",
    "identity",
    "memory_mb",
    "layout",
    "isolation_policy",
    "resolved_isolation",
    "install_revision",
    "created_unix_ms",
    "updated_unix_ms",
    "last_install",
];

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredLayout {
    #[serde(default = "default_game_dir_name")]
    game: String,
}

impl Default for StoredLayout {
    fn default() -> Self {
        Self {
            game: default_game_dir_name(),
        }
    }
}

fn default_game_dir_name() -> String {
    "game".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LastInstall {
    transaction_id: String,
    marker: String,
    files_installed: usize,
    files_skipped: usize,
    bytes_downloaded: u64,
    installed_unix_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct StoredInstance {
    pub(crate) schema_version: u32,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) source: InstanceSource,
    pub(crate) components: Vec<InstanceComponent>,
    #[serde(default)]
    pub(crate) java: Option<InstanceJava>,
    pub(crate) identity: OfflineIdentity,
    #[serde(default)]
    pub(crate) memory_mb: Option<i32>,
    /// `None` inherits the launcher default. An explicit `Off` is kept as a
    /// per-instance opt-out, not rewritten back to `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) isolation_policy: Option<IsolationPolicy>,
    /// The decision the last successful install used. Launch prefers this
    /// exact fact, so a later default-policy change cannot move existing
    /// instances without an explicit action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) resolved_isolation: Option<bool>,
    #[serde(default)]
    layout: StoredLayout,
    #[serde(default)]
    pub(crate) install_revision: u64,
    #[serde(default)]
    last_install: Option<LastInstall>,
    #[serde(default)]
    pub(crate) created_unix_ms: u64,
    #[serde(default)]
    pub(crate) updated_unix_ms: u64,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone)]
pub(crate) struct LoadedInstance {
    pub(crate) dir: PathBuf,
    pub(crate) document: StoredInstance,
}

impl LoadedInstance {
    pub(crate) fn id(&self) -> &str {
        &self.document.id
    }

    pub(crate) fn instance_file(&self) -> PathBuf {
        self.dir.join(INSTANCE_FILE)
    }

    pub(crate) fn game_dir(&self) -> PathBuf {
        self.dir.join(&self.document.layout.game)
    }

    pub(crate) fn game_version(&self) -> Result<String, CommandError> {
        let mut games = self
            .document
            .components
            .iter()
            .filter(|component| component.id == GAME_COMPONENT);
        let Some(first) = games.next() else {
            return Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "instance {} has no '{GAME_COMPONENT}' component; its document is missing the base game version",
                    self.id()
                ),
            ));
        };
        if games.next().is_some() {
            return Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "instance {} declares more than one '{GAME_COMPONENT}' component; refusing to guess the base version",
                    self.id()
                ),
            ));
        }
        Ok(first.version.clone())
    }

    /// The id the installed marker was written under. A loader profile gets its
    /// own id, so launching must not assume the base game version. The marker
    /// recorded by the last successful install decides; an older document falls
    /// back to the base game version.
    pub(crate) fn runtime_version(&self) -> Result<String, CommandError> {
        let game_version = self.game_version()?;
        let Some(last) = self.document.last_install.as_ref() else {
            return Ok(game_version);
        };
        let marker = Path::new(&last.marker);
        let Some(stem) = marker.file_stem().and_then(|stem| stem.to_str()) else {
            return Ok(game_version);
        };
        if stem.is_empty() || !self.marker_path(stem).is_file() {
            return Ok(game_version);
        }
        Ok(stem.to_string())
    }

    /// This build can install and launch the base game plus one exact Fabric,
    /// Forge, or NeoForge loader. Any other persisted component is kept in the
    /// document but not executed as if it were vanilla.
    pub(crate) fn ensure_supported_components(&self) -> Result<(), CommandError> {
        for component in &self.document.components {
            let loader = matches!(
                component.id.as_str(),
                crate::source::FABRIC_COMPONENT
                    | crate::source::FORGE_COMPONENT
                    | crate::source::NEOFORGE_COMPONENT
            );
            let supported =
                component.id == GAME_COMPONENT || (loader && !component.version.trim().is_empty());
            if !supported {
                return Err(invalid_argument(format!(
                    "instance {} declares component {} {}, which this build cannot install or launch yet; refusing to run it as vanilla",
                    self.id(),
                    component.id,
                    component.version
                )));
            }
        }
        Ok(())
    }

    /// Installation additionally needs a source adapter this build actually
    /// has: the official manifest, or the Fabric loader profile endpoint.
    pub(crate) fn ensure_supported_install(&self) -> Result<(), CommandError> {
        self.ensure_supported_components()?;
        let supported = crate::source::source_supports_install(&self.document.source);
        if !supported {
            return Err(invalid_argument(format!(
                "instance {} uses source {} ({}), which this build cannot install from; the instance was not treated as an official install",
                self.id(),
                self.document.source.kind,
                self.document.source.id
            )));
        }
        Ok(())
    }

    pub(crate) fn is_installed(&self) -> bool {
        let Ok(version) = self.runtime_version() else {
            return false;
        };
        let marker = self.marker_path(&version);
        if !marker.is_file() {
            return false;
        }
        // The committed marker names the jar it actually installed. A loader
        // instance may inherit its client jar from another version id, so the
        // marker decides instead of assuming the folder equals the version.
        let jar_id = fs::read(&marker)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|value| value.get("jar").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| version.clone());
        self.client_jar_path(&jar_id).is_file()
    }

    pub(crate) fn marker_path(&self, version: &str) -> PathBuf {
        self.game_dir()
            .join("versions")
            .join(safe_name(version))
            .join(format!("{}.json", safe_name(version)))
    }

    fn client_jar_path(&self, jar_id: &str) -> PathBuf {
        self.game_dir()
            .join("versions")
            .join(safe_name(jar_id))
            .join(format!("{}.jar", safe_name(jar_id)))
    }

    /// True when a component that can load mods is present. This is the real
    /// component relation, not a `mods` directory or a version name.
    pub(crate) fn has_mod_capable_component(&self) -> bool {
        self.document.components.iter().any(|component| {
            matches!(
                component.id.as_str(),
                crate::source::FABRIC_COMPONENT
                    | crate::source::FORGE_COMPONENT
                    | crate::source::NEOFORGE_COMPONENT
            )
        })
    }

    /// The version metadata type of the installed marker, when it is readable.
    fn version_is_release(&self) -> Option<bool> {
        let version = self.runtime_version().ok()?;
        let bytes = fs::read(self.marker_path(&version)).ok()?;
        let value: Value = serde_json::from_slice(&bytes).ok()?;
        value
            .get("type")
            .and_then(Value::as_str)
            .map(|value| value.eq_ignore_ascii_case("release"))
    }

    pub(crate) fn isolation_facts(&self) -> IsolationFacts {
        IsolationFacts {
            mod_capable: self.has_mod_capable_component(),
            release: self.version_is_release(),
        }
    }

    /// The effective decision this instance already has: the recorded install
    /// fact first, then an explicitly chosen policy resolved from disk facts.
    /// `None` means the instance never took part in the policy (old layout),
    /// and launch keeps its legacy directory heuristic.
    pub(crate) fn effective_isolation(&self) -> Option<bool> {
        if let Some(decision) = self.document.resolved_isolation {
            return Some(decision);
        }
        let policy = self.document.isolation_policy?;
        policy.resolve(self.isolation_facts()).ok()
    }

    /// The writable layout currently on disk, for change guards.
    pub(crate) fn detected_isolation(&self) -> bool {
        if let Some(decision) = self.document.resolved_isolation {
            return decision;
        }
        let Ok(entries) = fs::read_dir(self.game_dir().join("versions")) else {
            return false;
        };
        entries
            .flatten()
            .any(|entry| entry.path().join("game").is_dir())
    }

    /// True when either candidate layout already holds user-owned data.
    fn has_any_user_files(&self) -> bool {
        if dir_has_user_files(&self.game_dir()) {
            return true;
        }
        let Ok(entries) = fs::read_dir(self.game_dir().join("versions")) else {
            return false;
        };
        entries
            .flatten()
            .any(|entry| dir_has_user_files(&entry.path().join("game")))
    }

    pub(crate) fn summary(&self, selected: bool) -> InstanceSummary {
        InstanceSummary {
            schema_version: self.document.schema_version,
            id: self.document.id.clone(),
            name: self.document.name.clone(),
            game_dir: self.game_dir(),
            source: self.document.source.clone(),
            components: self.document.components.clone(),
            java: self.document.java.clone(),
            identity: self.document.identity.clone(),
            memory_mb: self.document.memory_mb,
            isolation_policy: self.document.isolation_policy,
            effective_isolation: self.effective_isolation(),
            install_revision: self.document.install_revision,
            installed: self.is_installed(),
            selected,
            created_unix_ms: self.document.created_unix_ms,
            updated_unix_ms: self.document.updated_unix_ms,
        }
    }
}

/// User-owned entries whose presence means a layout change must not happen
/// implicitly. Launcher-managed libraries, assets and caches are not listed.
const USER_FILE_NAMES: &[&str] = &[
    "mods",
    "config",
    "saves",
    "options.txt",
    "servers.dat",
    "resourcepacks",
    "shaderpacks",
];

fn dir_has_user_files(path: &Path) -> bool {
    USER_FILE_NAMES.iter().any(|name| path.join(name).exists())
}

/// Refuse to switch an instance to a different writable layout while user
/// files exist. No file is ever moved or merged automatically.
pub(crate) fn ensure_isolation_change(
    instance: &LoadedInstance,
    decision: bool,
) -> Result<(), CommandError> {
    let existing = instance.detected_isolation();
    if existing == decision {
        return Ok(());
    }
    if instance.has_any_user_files() {
        return Err(invalid_argument(format!(
            "instance {} already has user files in its {} layout; switching to an {} layout is \
             not applied automatically and no files are moved or merged. Create a new instance, \
             or choose a policy that keeps the current layout",
            instance.id(),
            if existing { "isolated" } else { "shared" },
            if decision { "isolated" } else { "shared" },
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Registry {
    pub(crate) instances: Vec<LoadedInstance>,
    pub(crate) issues: Vec<InstanceIssue>,
    pub(crate) selected_instance_id: Option<String>,
}

impl Registry {
    pub(crate) fn find(&self, id: &str) -> Option<&LoadedInstance> {
        self.instances
            .iter()
            .find(|instance| instance.document.id == id)
    }

    pub(crate) fn into_response(self) -> ListInstancesResponse {
        let selected = self.selected_instance_id.clone();
        ListInstancesResponse {
            instances: self
                .instances
                .iter()
                .map(|instance| instance.summary(selected.as_deref() == Some(instance.id())))
                .collect::<Vec<_>>(),
            issues: self.issues,
            selected_instance_id: selected,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LauncherDocument {
    schema_version: u32,
    #[serde(default)]
    selected_instance_id: Option<String>,
    #[serde(default)]
    isolation_policy: IsolationPolicy,
    /// Only explicitly saved M5 settings override service defaults. Keep absence
    /// through unrelated writes; display defaults are supplied by the DTO read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    settings: Option<LauncherSettings>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

pub(crate) fn instances_root(data_dir: &Path) -> PathBuf {
    data_dir.join(INSTANCES_DIR)
}

fn launcher_file(data_dir: &Path) -> PathBuf {
    data_dir.join(LAUNCHER_FILE)
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn issue(path: impl Into<PathBuf>, message: impl Into<String>) -> InstanceIssue {
    InstanceIssue {
        path: path.into(),
        message: message.into(),
    }
}

fn invalid_argument(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::InvalidArgument, message)
}

fn storage_error(path: &Path, action: &str, error: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!("cannot {action} {}: {error}", path.display()),
    )
}

fn valid_instance_id(id: &str) -> bool {
    if id.is_empty() || id.len() > 64 {
        return false;
    }
    if !id
        .chars()
        .next()
        .map(|first| first.is_ascii_alphanumeric())
        .unwrap_or(false)
    {
        return false;
    }
    if !id
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_')
    {
        return false;
    }
    let upper = id.to_ascii_uppercase();
    !matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn new_instance_id(parent: &Path) -> String {
    loop {
        let counter = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0);
        let id = format!("i-{stamp:x}-{counter:x}");
        if !parent.join(&id).exists() {
            return id;
        }
    }
}

fn default_identity(name: &str) -> OfflineIdentity {
    OfflineIdentity {
        name: name.to_string(),
        uuid: offline_uuid(name),
    }
}

fn string_field(object: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        object
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    })
}

fn parse_source(value: Option<&Value>) -> InstanceSource {
    match value {
        Some(Value::String(kind)) => match kind.parse::<InstanceSourceKind>() {
            Ok(kind) => InstanceSource {
                kind,
                id: kind.to_string(),
                ..InstanceSource::default()
            },
            // An unrecognised source label is kept as a third-party id rather
            // than silently relabelled as official.
            Err(_) => InstanceSource {
                kind: InstanceSourceKind::ThirdParty,
                id: kind.clone(),
                ..InstanceSource::default()
            },
        },
        Some(value) => {
            serde_json::from_value::<InstanceSource>(value.clone()).unwrap_or_else(|_| {
                // Keep an unrecognised source form instead of relabelling it as
                // the official source.
                InstanceSource {
                    kind: InstanceSourceKind::ThirdParty,
                    id: "unrecognised-source".to_string(),
                    adapter: None,
                    note: Some(value.to_string()),
                }
            })
        }
        None => InstanceSource::default(),
    }
}

fn absolute_or_original(path: PathBuf) -> PathBuf {
    std::path::absolute(&path).unwrap_or(path)
}

fn parse_legacy_java(value: Option<&Value>) -> Option<InstanceJava> {
    match value {
        Some(Value::String(path)) if !path.is_empty() => Some(InstanceJava {
            path: absolute_or_original(PathBuf::from(path)),
            major: None,
        }),
        Some(Value::Object(object)) => {
            let path = object
                .get("path")?
                .as_str()
                .filter(|path| !path.is_empty())?;
            Some(InstanceJava {
                path: absolute_or_original(PathBuf::from(path)),
                major: object
                    .get("major")
                    .and_then(Value::as_i64)
                    .map(|value| value as i32),
            })
        }
        _ => None,
    }
}

fn parse_legacy_layout(value: Option<&Value>) -> Result<Option<StoredLayout>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let game = match value {
        Value::String(game) => game.clone(),
        Value::Object(object) => object
            .get("game")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "legacy layout has no game directory name".to_string())?,
        _ => return Err("legacy layout is neither a string nor an object".to_string()),
    };
    let layout = StoredLayout { game };
    validate_layout(&layout)?;
    Ok(Some(layout))
}

fn validate_layout(layout: &StoredLayout) -> Result<(), String> {
    if layout.game.is_empty() {
        return Err("layout.game must not be empty".to_string());
    }
    let path = Path::new(&layout.game);
    let mut components = path.components();
    let Some(Component::Normal(_)) = components.next() else {
        return Err(format!(
            "layout.game {:?} must be a relative single directory name",
            layout.game
        ));
    };
    if components.next().is_some() {
        return Err(format!(
            "layout.game {:?} must be a relative single directory name",
            layout.game
        ));
    }
    Ok(())
}

fn rename_dir_to_id(dir: &Path, id: &str) -> Result<PathBuf, InstanceIssue> {
    if !valid_instance_id(id) {
        return Err(issue(
            dir,
            format!(
                "instance id {id:?} is not a safe directory name; the document is left unchanged"
            ),
        ));
    }
    let matches = dir
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name == id)
        .unwrap_or(false);
    if matches {
        return Ok(dir.to_path_buf());
    }
    let parent = dir.parent().ok_or_else(|| {
        issue(
            dir,
            format!(
                "instance directory {} has no parent; cannot derive {id}",
                dir.display()
            ),
        )
    })?;
    let target = parent.join(id);
    if target.exists() {
        return Err(issue(
            dir,
            format!(
                "instance {id} is stored in {}, but {} already exists; refusing to overwrite it",
                dir.display(),
                target.display()
            ),
        ));
    }
    fs::rename(dir, &target).map_err(|error| {
        issue(
            dir,
            format!(
                "cannot move instance {id} from {} to {}: {error}",
                dir.display(),
                target.display()
            ),
        )
    })?;
    Ok(target)
}

fn ensure_dir_matches_id(dir: &Path, document: &StoredInstance) -> Result<PathBuf, InstanceIssue> {
    rename_dir_to_id(dir, &document.id)
}

// ARCH(INSTANCE-MIGRATION): a read-only registry never renames a directory or
// rewrites a document; only operations that own an instance use `Migrate`.
// Do not add write fallbacks to list/status, and do not rename an active game
// root from a plain read.
fn load_instance_dir(dir: &Path, write: RegistryWrite) -> Result<LoadedInstance, InstanceIssue> {
    let file = dir.join(INSTANCE_FILE);
    let bytes = fs::read(&file).map_err(|error| {
        issue(
            &file,
            format!(
                "instance directory {} has no readable {INSTANCE_FILE}: {error}",
                dir.display()
            ),
        )
    })?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|error| {
        issue(
            &file,
            format!("instance document is not valid JSON ({error}); left unchanged"),
        )
    })?;
    let object = value.as_object().ok_or_else(|| {
        issue(
            &file,
            "instance document is not a JSON object; left unchanged",
        )
    })?;
    let schema = match object.get("schema_version") {
        None => 0,
        Some(Value::Number(number)) => {
            let value = number.as_u64().ok_or_else(|| {
                issue(
                    &file,
                    "schema_version is not a non-negative integer; left unchanged",
                )
            })?;
            u32::try_from(value).map_err(|_| {
                issue(
                    &file,
                    format!("schema_version {value} is too large; left unchanged"),
                )
            })?
        }
        Some(_) => {
            return Err(issue(
                &file,
                "schema_version is not a non-negative integer; left unchanged",
            ))
        }
    };
    if schema > INSTANCE_SCHEMA_VERSION {
        return Err(issue(
            &file,
            format!(
                "instance document uses unknown schema_version {schema} (this build supports 0..={INSTANCE_SCHEMA_VERSION}); left unchanged"
            ),
        ));
    }
    if schema == 0 {
        return match write {
            RegistryWrite::ReadOnly => read_schema_zero(dir, &file, value),
            RegistryWrite::Migrate => migrate_schema_zero(dir, &file, value),
        };
    }

    let document: StoredInstance = serde_json::from_value(value).map_err(|error| {
        issue(
            &file,
            format!(
                "instance document does not match schema {INSTANCE_SCHEMA_VERSION} ({error}); left unchanged"
            ),
        )
    })?;
    if document.schema_version != INSTANCE_SCHEMA_VERSION {
        return Err(issue(
            &file,
            format!(
                "instance document declares schema {} but was parsed as schema {INSTANCE_SCHEMA_VERSION}; left unchanged",
                document.schema_version
            ),
        ));
    }
    validate_layout(&document.layout).map_err(|message| issue(&file, message))?;
    let dir = match write {
        RegistryWrite::ReadOnly => dir.to_path_buf(),
        RegistryWrite::Migrate => ensure_dir_matches_id(dir, &document)?,
    };
    Ok(LoadedInstance { dir, document })
}

fn migrate_schema_zero(
    dir: &Path,
    file: &Path,
    value: Value,
) -> Result<LoadedInstance, InstanceIssue> {
    let document = parse_schema_zero(dir, file, value)?;
    // Move the directory before writing the upgraded document: a failed move
    // then leaves the old document exactly where it was, and a crash after the
    // move is retried on the next explicit operation.
    let dir = rename_dir_to_id(dir, &document.id)?;
    let file = dir.join(INSTANCE_FILE);
    let bytes = serde_json::to_vec_pretty(&document)
        .map_err(|error| issue(&file, format!("cannot encode migrated instance: {error}")))?;
    write_atomic_blocking(&file, &bytes)
        .map_err(|error| issue(&file, format!("cannot write migrated instance: {error}")))?;
    Ok(LoadedInstance { dir, document })
}

/// A read-only listing parses a legacy document into the current shape in
/// memory. It never renames the directory or writes the file.
fn read_schema_zero(
    dir: &Path,
    file: &Path,
    value: Value,
) -> Result<LoadedInstance, InstanceIssue> {
    let document = parse_schema_zero(dir, file, value)?;
    Ok(LoadedInstance {
        dir: dir.to_path_buf(),
        document,
    })
}

fn parse_schema_zero(
    dir: &Path,
    file: &Path,
    value: Value,
) -> Result<StoredInstance, InstanceIssue> {
    let object = value.as_object().ok_or_else(|| {
        issue(
            file,
            "legacy instance document is not a JSON object; left unchanged",
        )
    })?;
    let name = string_field(object, &["name", "display_name", "title"]).ok_or_else(|| {
        issue(
            file,
            "legacy instance document has no name; left unchanged (add name/display_name and retry)",
        )
    })?;
    let version =
        string_field(object, &["version", "game_version", "minecraft_version", "gameVersion"])
            .ok_or_else(|| {
                issue(
                    file,
                    "legacy instance document has no game version; left unchanged (add version/game_version and retry)",
                )
            })?;

    let layout = parse_legacy_layout(object.get("layout"))
        .map_err(|message| issue(file, format!("legacy layout is invalid: {message}")))?;
    // A document without a safe id gets one derived from its directory and
    // content. The same value is used by a read-only listing and by the later
    // migration, so the id does not change when the directory is renamed.
    let id = string_field(object, &["id", "instance_id"])
        .filter(|id| valid_instance_id(id))
        .unwrap_or_else(|| legacy_instance_id(dir, &name, &version));

    let identity_object = object.get("identity").and_then(Value::as_object);
    let player_name = object
        .get("player_name")
        .and_then(Value::as_str)
        .or_else(|| object.get("player").and_then(Value::as_str))
        .or_else(|| {
            identity_object
                .and_then(|identity| identity.get("name"))
                .and_then(Value::as_str)
        })
        .filter(|name| !name.is_empty())
        .unwrap_or("Player")
        .to_string();
    let uuid = identity_object
        .and_then(|identity| identity.get("uuid"))
        .and_then(Value::as_str)
        .filter(|uuid| !uuid.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| offline_uuid(&player_name));

    let java = parse_legacy_java(object.get("java"));
    let source = parse_source(object.get("source"));
    let parsed_components: Option<Vec<InstanceComponent>> = object
        .get("components")
        .and_then(|value| serde_json::from_value(value.clone()).ok());
    let mut components = parsed_components.clone().unwrap_or_default();
    // The legacy top-level version is the one this migration validated; any
    // loader components are kept, but a conflicting old game component is not
    // allowed to become a second truth.
    components.retain(|component| component.id != GAME_COMPONENT);
    components.insert(
        0,
        InstanceComponent {
            id: GAME_COMPONENT.to_string(),
            version,
            source: Some("legacy-document".to_string()),
        },
    );

    let mut extra = object.clone();
    for key in LEGACY_KEYS {
        extra.remove(*key);
    }
    if parsed_components.is_none() {
        if let Some(raw) = object.get("components") {
            extra.insert("legacy_components".to_string(), raw.clone());
        }
    }
    if java.is_none() {
        if let Some(raw) = object.get("java") {
            extra.insert("legacy_java".to_string(), raw.clone());
        }
    }
    if let Some(raw) = object.get("last_install") {
        extra.insert("legacy_last_install".to_string(), raw.clone());
    }
    let extra: BTreeMap<String, Value> = extra.into_iter().collect();
    let now = now_unix_ms();
    let document = StoredInstance {
        schema_version: INSTANCE_SCHEMA_VERSION,
        id,
        name,
        source,
        components,
        java,
        identity: OfflineIdentity {
            name: player_name,
            uuid,
        },
        memory_mb: object
            .get("memory_mb")
            .and_then(Value::as_i64)
            .map(|value| value as i32),
        isolation_policy: object
            .get("isolation_policy")
            .and_then(|value| serde_json::from_value(value.clone()).ok()),
        resolved_isolation: None,
        layout: layout.unwrap_or_default(),
        install_revision: object
            .get("install_revision")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        last_install: None,
        created_unix_ms: object
            .get("created_unix_ms")
            .and_then(Value::as_u64)
            .unwrap_or(now),
        updated_unix_ms: now,
        extra,
    };
    Ok(document)
}

/// A stable id for a legacy document that did not carry one. It is derived
/// from the old directory name, display name and game version: listing and
/// migration agree on it without touching disk.
fn legacy_instance_id(dir: &Path, name: &str, version: &str) -> String {
    let directory = dir.file_name().and_then(|name| name.to_str()).unwrap_or("");
    let seed = format!("{directory}\u{0}{name}\u{0}{version}");
    let uuid = offline_uuid(&seed);
    let hex: String = uuid
        .chars()
        .filter(|character| character.is_ascii_hexdigit())
        .take(16)
        .collect();
    format!("i-{hex}")
}

pub(crate) fn load_registry(
    data_dir: &Path,
    write: RegistryWrite,
) -> Result<Registry, CommandError> {
    let root = instances_root(data_dir);
    let mut registry = Registry::default();
    match load_launcher_state(data_dir) {
        Ok(state) => registry.selected_instance_id = state.selected_instance_id,
        Err(error) => registry.issues.push(issue(
            launcher_file(data_dir),
            format!("launcher selection could not be read: {}", error.message),
        )),
    }
    let entries = match fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(registry),
        Err(error) => return Err(storage_error(&root, "read instances", error)),
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    for dir in dirs {
        match load_instance_dir(&dir, write) {
            Ok(instance) => {
                if registry.find(instance.id()).is_some() {
                    registry.issues.push(issue(
                        instance.instance_file(),
                        format!(
                            "instance id {} appears more than once; keeping the first document",
                            instance.id()
                        ),
                    ));
                } else {
                    registry.instances.push(instance);
                }
            }
            Err(issue) => registry.issues.push(issue),
        }
    }
    registry
        .instances
        .sort_by(|left, right| left.document.id.cmp(&right.document.id));
    Ok(registry)
}

fn read_launcher_document(data_dir: &Path) -> Result<Option<LauncherDocument>, CommandError> {
    let file = launcher_file(data_dir);
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(storage_error(&file, "read launcher state", error)),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|error| {
        CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "launcher state {} is not valid JSON ({error}); left unchanged",
                file.display()
            ),
        )
    })?;
    let schema = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if schema != LAUNCHER_SCHEMA_VERSION as u64 {
        return Err(CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "launcher state {} uses unsupported schema_version {schema} (this build writes {LAUNCHER_SCHEMA_VERSION}); left unchanged",
                file.display()
            ),
        ));
    }
    let document: LauncherDocument = serde_json::from_value(value).map_err(|error| {
        CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "launcher state {} has an unknown shape ({error}); left unchanged",
                file.display()
            ),
        )
    })?;
    Ok(Some(document))
}

fn load_launcher_state(data_dir: &Path) -> Result<LauncherStateDto, CommandError> {
    let document = read_launcher_document(data_dir)?;
    Ok(LauncherStateDto {
        selected_instance_id: document
            .as_ref()
            .and_then(|document| document.selected_instance_id.clone()),
        isolation_policy: document
            .as_ref()
            .map(|document| document.isolation_policy)
            .unwrap_or_default(),
        settings: document
            .and_then(|document| document.settings)
            .unwrap_or_default(),
    })
}

/// Read-modify-write the launcher document, preserving additive fields and the
/// selection. An unsupported schema is rejected before this runs.
fn update_launcher_document(
    data_dir: &Path,
    update: impl FnOnce(&mut LauncherDocument),
) -> Result<(), CommandError> {
    let file = launcher_file(data_dir);
    let mut document = read_launcher_document(data_dir)?.unwrap_or(LauncherDocument {
        schema_version: LAUNCHER_SCHEMA_VERSION,
        selected_instance_id: None,
        isolation_policy: IsolationPolicy::default(),
        settings: None,
        extra: BTreeMap::new(),
    });
    update(&mut document);
    let bytes = serde_json::to_vec_pretty(&document).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode launcher state: {error}"),
        )
    })?;
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))
}

fn write_launcher_selection(data_dir: &Path, selected: Option<&str>) -> Result<(), CommandError> {
    update_launcher_document(data_dir, |document| {
        document.selected_instance_id = selected.map(str::to_string);
    })
}

fn write_launcher_policy(data_dir: &Path, policy: IsolationPolicy) -> Result<(), CommandError> {
    update_launcher_document(data_dir, |document| {
        document.isolation_policy = policy;
    })
}

pub(crate) fn create(
    data_dir: &Path,
    request: CreateInstanceRequest,
) -> Result<LoadedInstance, CommandError> {
    let name = request.name.trim();
    if name.is_empty() {
        return Err(invalid_argument("instance name must not be empty"));
    }
    let version = request.version.trim();
    if version.is_empty() {
        return Err(invalid_argument("instance version must not be empty"));
    }
    if let Some(memory) = request.memory_mb {
        if memory < 256 {
            return Err(invalid_argument(format!(
                "instance memory must be at least 256 MiB, got {memory}"
            )));
        }
    }
    if let Some(component) = request
        .components
        .iter()
        .find(|component| component.id == GAME_COMPONENT)
    {
        return Err(invalid_argument(format!(
            "component {} {} conflicts with the create request's version {}; the base game comes from `version` only",
            component.id, component.version, version
        )));
    }
    let loader_kind =
        crate::source::loader_component(&request.components)?.map(|component| component.id.clone());
    if let (Some(loader_id), Some(source)) = (loader_kind.as_deref(), request.source.as_ref()) {
        if !crate::source::loader_matches_source(loader_id, source.adapter.as_deref()) {
            let expected = match loader_id {
                crate::source::FORGE_COMPONENT => crate::source::FORGE_SOURCE_ID,
                crate::source::NEOFORGE_COMPONENT => crate::source::NEOFORGE_SOURCE_ID,
                _ => crate::source::FABRIC_SOURCE_ID,
            };
            return Err(invalid_argument(format!(
                "loader {loader_id} comes from {expected}, not from source {} ({}); the instance was not created with a conflicting record",
                source.kind, source.id
            )));
        }
    }
    fs::create_dir_all(data_dir).map_err(|error| storage_error(data_dir, "create", error))?;
    let root = instances_root(data_dir);
    fs::create_dir_all(&root).map_err(|error| storage_error(&root, "create", error))?;
    // Reserve the directory with create-dir, not create-dir-all: two launchers
    // racing on the same generated id must not write one document into the
    // other's instance.
    let dir = loop {
        let candidate = root.join(new_instance_id(&root));
        match fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(storage_error(&candidate, "create", error)),
        }
    };
    let id = dir
        .file_name()
        .and_then(|name| name.to_str())
        .expect("the generated id is valid UTF-8")
        .to_string();
    let game_dir = dir.join(default_game_dir_name());
    if let Err(error) = fs::create_dir_all(&game_dir) {
        let _ = fs::remove_dir_all(&dir);
        return Err(storage_error(&game_dir, "create", error));
    }

    let player_name = request
        .player_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("Player")
        .to_string();
    let mut components = request.components;
    for component in &mut components {
        if component.id == crate::source::FABRIC_COMPONENT && component.source.is_none() {
            component.source = Some(crate::source::FABRIC_SOURCE_ID.to_string());
        }
    }
    let mut all_components = vec![InstanceComponent {
        id: GAME_COMPONENT.to_string(),
        version: version.to_string(),
        source: Some("create-instance".to_string()),
    }];
    all_components.extend(components);
    let source = request
        .source
        .unwrap_or_else(|| match loader_kind.as_deref() {
            Some(crate::source::FABRIC_COMPONENT) => crate::source::fabric_source(),
            Some(crate::source::FORGE_COMPONENT) => {
                crate::source::installer_source(ylmcl_core::LoaderKind::Forge)
            }
            Some(crate::source::NEOFORGE_COMPONENT) => {
                crate::source::installer_source(ylmcl_core::LoaderKind::NeoForge)
            }
            _ => InstanceSource::default(),
        });
    let now = now_unix_ms();
    let document = StoredInstance {
        schema_version: INSTANCE_SCHEMA_VERSION,
        id,
        name: name.to_string(),
        source,
        components: all_components,
        java: request.java.map(|path| InstanceJava {
            path: absolute_or_original(path),
            major: None,
        }),
        identity: default_identity(&player_name),
        memory_mb: request.memory_mb,
        isolation_policy: None,
        resolved_isolation: None,
        layout: StoredLayout::default(),
        install_revision: 0,
        last_install: None,
        created_unix_ms: now,
        updated_unix_ms: now,
        extra: BTreeMap::new(),
    };
    let file = dir.join(INSTANCE_FILE);
    let bytes = serde_json::to_vec_pretty(&document).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode instance: {error}"),
        )
    })?;
    if let Err(error) = write_atomic_blocking(&file, &bytes) {
        let _ = fs::remove_dir_all(&dir);
        return Err(storage_error(&file, "write", error));
    }

    // The first instance becomes the selection. An existing selection is never
    // rewritten by creating another instance.
    match load_launcher_state(data_dir) {
        Ok(state) if state.selected_instance_id.is_none() => {
            let _ = write_launcher_selection(data_dir, Some(&document.id));
        }
        Ok(_) => {}
        Err(_) => {}
    }

    Ok(LoadedInstance { dir, document })
}

pub(crate) fn find(data_dir: &Path, id: &str) -> Result<Registry, CommandError> {
    find_in(data_dir, id, RegistryWrite::Migrate)
}

/// One instance for a read-only view. Show must not finish a migration just
/// because a shell asked for its details.
pub(crate) fn find_read_only(data_dir: &Path, id: &str) -> Result<Registry, CommandError> {
    find_in(data_dir, id, RegistryWrite::ReadOnly)
}

fn find_in(data_dir: &Path, id: &str, write: RegistryWrite) -> Result<Registry, CommandError> {
    let registry = load_registry(data_dir, write)?;
    if registry.find(id).is_some() {
        return Ok(registry);
    }
    if let Some(issue) = registry.issues.iter().find(|issue| {
        issue
            .path
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            .map(|name| name == id)
            .unwrap_or(false)
    }) {
        return Err(invalid_argument(format!(
            "instance {id} could not be loaded: {} (at {})",
            issue.message,
            issue.path.display()
        )));
    }
    Err(invalid_argument(format!("unknown instance: {id}")))
}

pub(crate) fn list(data_dir: &Path) -> Result<ListInstancesResponse, CommandError> {
    Ok(load_registry(data_dir, RegistryWrite::ReadOnly)?.into_response())
}

pub(crate) fn rename(
    data_dir: &Path,
    request: RenameInstanceRequest,
) -> Result<InstanceSummary, CommandError> {
    let name = request.name.trim();
    if name.is_empty() {
        return Err(invalid_argument("instance name must not be empty"));
    }
    let registry = find(data_dir, &request.instance_id)?;
    let loaded = registry
        .find(&request.instance_id)
        .ok_or_else(|| invalid_argument("instance disappeared; refresh and retry"))?
        .clone();
    let mut document = loaded.document.clone();
    document.name = name.to_string();
    document.updated_unix_ms = now_unix_ms();
    let bytes = serde_json::to_vec_pretty(&document).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode instance: {error}"),
        )
    })?;
    let file = loaded.instance_file();
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))?;
    Ok(LoadedInstance {
        dir: loaded.dir,
        document,
    }
    .summary(registry.selected_instance_id.as_deref() == Some(&request.instance_id)))
}

pub(crate) fn launcher_isolation_policy(data_dir: &Path) -> Result<IsolationPolicy, CommandError> {
    Ok(load_launcher_state(data_dir)?.isolation_policy)
}

pub(crate) fn set_launcher_isolation_policy(
    data_dir: &Path,
    request: SetLauncherIsolationRequest,
) -> Result<LauncherStateDto, CommandError> {
    write_launcher_policy(data_dir, request.policy)?;
    load_launcher_state(data_dir)
}

/// Replace the grouped M5 settings after validating them once. Absent fields
/// were already folded into the old defaults by serde, so an old caller can
/// send `{}` and keep the pre-M5 behaviour. Existing instances are not touched.
pub(crate) fn set_launcher_settings(
    data_dir: &Path,
    request: SetLauncherSettingsRequest,
) -> Result<LauncherStateDto, CommandError> {
    request.settings.validate()?;
    update_launcher_document(data_dir, |document| {
        document.settings = Some(request.settings);
    })?;
    load_launcher_state(data_dir)
}

/// Change one instance's explicit policy (or return it to inheriting the
/// launcher default). The layout change guard refuses to rewrite an instance
/// that already holds user files, so no directory is ever moved implicitly.
pub(crate) fn set_isolation(
    data_dir: &Path,
    request: SetInstanceIsolationRequest,
) -> Result<InstanceSummary, CommandError> {
    let registry = find(data_dir, &request.instance_id)?;
    let loaded = registry
        .find(&request.instance_id)
        .ok_or_else(|| invalid_argument("instance disappeared; refresh and retry"))?
        .clone();
    let default_policy = launcher_isolation_policy(data_dir)?;
    let policy = request.policy.unwrap_or(default_policy);
    let decision = policy.resolve(loaded.isolation_facts()).map_err(|error| {
        invalid_argument(format!(
            "cannot set isolation policy {} for instance {}: {error}",
            policy,
            loaded.id()
        ))
    })?;
    ensure_isolation_change(&loaded, decision)?;
    let mut document = loaded.document.clone();
    document.isolation_policy = request.policy;
    // An installed instance records the exact decision launch must use. An
    // instance that is not installed yet decides at its first install.
    document.resolved_isolation = loaded.is_installed().then_some(decision);
    document.updated_unix_ms = now_unix_ms();
    let bytes = serde_json::to_vec_pretty(&document).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode instance: {error}"),
        )
    })?;
    let file = loaded.instance_file();
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))?;
    Ok(LoadedInstance {
        dir: loaded.dir,
        document,
    }
    .summary(registry.selected_instance_id.as_deref() == Some(&request.instance_id)))
}

pub(crate) fn update_config(
    data_dir: &Path,
    request: ylmcl_contract::UpdateInstanceConfigRequest,
) -> Result<InstanceSummary, CommandError> {
    if !(256..=65536).contains(&request.memory_mb) {
        return Err(invalid_argument("memory must be between 256 and 65536 MiB"));
    }
    let player = request.player_name.trim();
    if player.is_empty() || player.chars().any(char::is_control) {
        return Err(invalid_argument(
            "offline player name must be non-empty and contain no control characters",
        ));
    }
    let registry = find(data_dir, &request.instance_id)?;
    let loaded = registry
        .find(&request.instance_id)
        .ok_or_else(|| invalid_argument("instance disappeared; refresh and retry"))?
        .clone();
    let mut document = loaded.document.clone();
    document.java = request
        .java
        .filter(|p| !p.as_os_str().is_empty())
        .map(|path| InstanceJava {
            path: absolute_or_original(path),
            major: None,
        });
    document.identity = default_identity(player);
    document.memory_mb = Some(request.memory_mb);
    document.updated_unix_ms = now_unix_ms();
    let bytes = serde_json::to_vec_pretty(&document)
        .map_err(|error| invalid_argument(error.to_string()))?;
    let file = loaded.instance_file();
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))?;
    Ok(LoadedInstance {
        dir: loaded.dir,
        document,
    }
    .summary(registry.selected_instance_id.as_deref() == Some(request.instance_id.as_str())))
}

pub(crate) fn select(
    data_dir: &Path,
    request: SelectInstanceRequest,
) -> Result<LauncherStateDto, CommandError> {
    let registry = find(data_dir, &request.instance_id)?;
    if registry.find(&request.instance_id).is_none() {
        return Err(invalid_argument(format!(
            "unknown instance: {}",
            request.instance_id
        )));
    }
    write_launcher_selection(data_dir, Some(&request.instance_id))?;
    load_launcher_state(data_dir)
}

/// Set or clear the one loader component. This rewrites the desired
/// composition and its source record; the installed marker is not touched,
/// so the previous revision keeps launching until the next install commits.
pub(crate) fn set_loader(
    data_dir: &Path,
    request: SetInstanceLoaderRequest,
) -> Result<InstanceSummary, CommandError> {
    let registry = find(data_dir, &request.instance_id)?;
    let loaded = registry
        .find(&request.instance_id)
        .ok_or_else(|| invalid_argument(format!("unknown instance: {}", request.instance_id)))?;
    let game_version = loaded.game_version()?;
    let game_component = loaded
        .document
        .components
        .iter()
        .find(|component| component.id == GAME_COMPONENT)
        .cloned()
        .ok_or_else(|| {
            invalid_argument(format!(
                "instance {} has no '{GAME_COMPONENT}' component",
                loaded.id()
            ))
        })?;
    let (components, source) = match request.loader {
        None => (vec![game_component], InstanceSource::default()),
        Some(loader) => {
            let loader_id = loader.id.trim().to_string();
            if !matches!(
                loader_id.as_str(),
                crate::source::FABRIC_COMPONENT
                    | crate::source::FORGE_COMPONENT
                    | crate::source::NEOFORGE_COMPONENT
            ) {
                return Err(invalid_argument(format!(
                    "loader {loader_id} is not supported by this build; only fabric, forge and neoforge can be selected"
                )));
            }
            if !plain_segment(loader.version.trim()) {
                return Err(invalid_argument(format!(
                    "loader {loader_id} needs one exact version, not {:?}",
                    loader.version
                )));
            }
            let source = match loader_id.as_str() {
                crate::source::FABRIC_COMPONENT => crate::source::fabric_source(),
                crate::source::FORGE_COMPONENT => {
                    crate::source::installer_source(ylmcl_core::LoaderKind::Forge)
                }
                _ => crate::source::installer_source(ylmcl_core::LoaderKind::NeoForge),
            };
            let mut loader = loader;
            loader.id = loader_id;
            loader.version = loader.version.trim().to_string();
            (vec![game_component, loader], source)
        }
    };
    if game_version.trim().is_empty() {
        return Err(invalid_argument(format!(
            "instance {} has an empty game version",
            loaded.id()
        )));
    }
    let mut document = loaded.document.clone();
    document.schema_version = INSTANCE_SCHEMA_VERSION;
    document.components = components;
    document.source = source;
    document.updated_unix_ms = now_unix_ms();
    let bytes = serde_json::to_vec_pretty(&document)
        .map_err(|error| invalid_argument(error.to_string()))?;
    let file = loaded.instance_file();
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))?;
    let updated = LoadedInstance {
        dir: loaded.dir.clone(),
        document,
    };
    Ok(updated
        .summary(registry.selected_instance_id.as_deref() == Some(request.instance_id.as_str())))
}

fn plain_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+'))
}

/// Remove a partially imported instance. Only the importer calls this, and
/// only before the instance can have an install marker.
pub(crate) fn delete_failed_import(data_dir: &Path, id: &str) -> Result<(), CommandError> {
    if !valid_instance_id(id) {
        return Err(invalid_argument(format!("invalid instance id: {id}")));
    }
    let dir = instances_root(data_dir).join(id);
    fs::remove_dir_all(&dir).map_err(|error| storage_error(&dir, "remove", error))
}

pub(crate) fn launcher_state(data_dir: &Path) -> Result<LauncherStateDto, CommandError> {
    load_launcher_state(data_dir)
}

/// The persisted M5 settings, read once when a job starts. A later settings
/// change therefore affects the next job, never one already running.
pub(crate) fn launcher_settings(data_dir: &Path) -> Result<LauncherSettings, CommandError> {
    Ok(load_launcher_state(data_dir)?.settings)
}

/// The actual persisted override, without synthesizing display defaults for
/// new directories or pre-M5 documents.
pub(crate) fn persisted_launcher_settings(
    data_dir: &Path,
) -> Result<Option<LauncherSettings>, CommandError> {
    Ok(read_launcher_document(data_dir)?.and_then(|document| document.settings))
}

pub(crate) async fn record_install(
    instance: &LoadedInstance,
    outcome: &InstallOutcome,
) -> Result<(), CommandError> {
    let file = instance.instance_file();
    let bytes = tokio::fs::read(&file)
        .await
        .map_err(|error| storage_error(&file, "read", error))?;
    let mut document: StoredInstance = serde_json::from_slice(&bytes).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!(
                "cannot read instance document {} while recording the install: {error}",
                file.display()
            ),
        )
    })?;
    if document.id != instance.id() {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            format!(
                "instance document {} now names {}, not {}",
                file.display(),
                document.id,
                instance.id()
            ),
        ));
    }
    document.install_revision = document.install_revision.saturating_add(1);
    document.updated_unix_ms = now_unix_ms();
    document.last_install = Some(LastInstall {
        transaction_id: outcome.transaction_id.clone(),
        marker: outcome.marker.to_string_lossy().into_owned(),
        files_installed: outcome.files_installed,
        files_skipped: outcome.files_skipped,
        bytes_downloaded: outcome.bytes_downloaded,
        installed_unix_ms: document.updated_unix_ms,
    });
    // Record the exact layout decision this install used. Launch prefers this
    // fact, so a later default-policy change cannot move the instance without
    // an explicit action.
    if let Some(data_dir) = instance
        .dir
        .parent()
        .and_then(|instances| instances.parent())
    {
        let default_policy = load_launcher_state(data_dir)
            .map(|state| state.isolation_policy)
            .unwrap_or_default();
        let policy = document.isolation_policy.unwrap_or(default_policy);
        let updated = LoadedInstance {
            dir: instance.dir.clone(),
            document: document.clone(),
        };
        if let Ok(decision) = policy.resolve(updated.isolation_facts()) {
            document.resolved_isolation = Some(decision);
        }
    }
    let encoded = serde_json::to_vec_pretty(&document).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode instance: {error}"),
        )
    })?;
    write_atomic(&file, &encoded)
        .await
        .map_err(|error| storage_error(&file, "write", error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn data_dir(tag: &str) -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/instances");
        std::fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(&base).unwrap_or_else(|_| panic!("create {tag} data dir"))
    }

    fn create_request(name: &str, version: &str) -> CreateInstanceRequest {
        CreateInstanceRequest::new(name, version)
    }

    #[test]
    fn instance_id_is_independent_of_name_and_version() {
        let data = data_dir("id-independence");
        let first = create(data.path(), create_request("Same Name", "1.20.1")).unwrap();
        let second = create(data.path(), create_request("Same Name", "1.20.1")).unwrap();
        assert_ne!(
            first.id(),
            second.id(),
            "same name and version need distinct ids"
        );
        assert_ne!(first.id(), "1.20.1");
        assert!(!first.id().contains("1.20.1"));
        assert!(valid_instance_id(first.id()));
        assert_eq!(
            first.dir.file_name().and_then(|name| name.to_str()),
            Some(first.id())
        );
        assert_eq!(first.game_dir(), first.dir.join("game"));
    }

    #[test]
    fn a_non_official_source_is_refused_for_install() {
        let data = data_dir("source");
        let mut created = create(data.path(), create_request("Local source", "1.20.1")).unwrap();
        created.document.source.kind = InstanceSourceKind::Local;
        created.document.source.id = "C:/local".to_string();
        let error = created.ensure_supported_install().unwrap_err();
        assert!(
            error.message.contains("local") && error.message.contains("official"),
            "{}",
            error.message
        );
    }

    #[test]
    fn renaming_an_instance_does_not_move_its_directory() {
        let data = data_dir("rename");
        let created = create(data.path(), create_request("Before", "1.20.1")).unwrap();
        let id = created.id().to_string();
        let dir = created.dir.clone();
        let game_dir = created.game_dir();
        std::fs::write(game_dir.join("sentinel.txt"), b"user data").unwrap();
        let before: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();

        let renamed = rename(
            data.path(),
            RenameInstanceRequest {
                instance_id: id.clone(),
                name: "After".to_string(),
            },
        )
        .unwrap();

        assert_eq!(renamed.id, id);
        assert_eq!(renamed.name, "After");
        assert_eq!(renamed.game_dir, game_dir);
        assert_eq!(renamed.game_version(), Some("1.20.1"));
        assert!(dir.exists());
        assert!(game_dir.join("sentinel.txt").is_file());
        let after: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(before, after, "rename must not add or remove directories");
    }

    #[test]
    fn listing_a_legacy_document_reports_it_without_writing() {
        let data = data_dir("legacy");
        let instances = instances_root(data.path());
        let old_dir = instances.join("My Build");
        std::fs::create_dir_all(&old_dir).unwrap();
        let old_file = old_dir.join(INSTANCE_FILE);
        std::fs::write(
            &old_file,
            serde_json::to_vec_pretty(&json!({
                "name": "My Build",
                "version": "1.20.1",
                "java": "C:/jdk/bin/java.exe",
                "player_name": "Alex",
                "layout": {"game": "minecraft"},
                "components": [
                    {"id": "game", "version": "0.0.0"},
                    {"id": "loader", "version": "0.15.0", "source": "fabric"}
                ],
                "custom_field": {"kept": true}
            }))
            .unwrap(),
        )
        .unwrap();
        let before = std::fs::read(&old_file).unwrap();

        // Listing is a read-only view: the legacy document is projected in
        // memory and its directory name and bytes stay untouched.
        let response = list(data.path()).unwrap();
        assert!(response.issues.is_empty(), "{:?}", response.issues);
        assert_eq!(response.instances.len(), 1);
        let summary = &response.instances[0];
        assert_eq!(summary.schema_version, INSTANCE_SCHEMA_VERSION);
        assert_eq!(summary.name, "My Build");
        assert_eq!(summary.game_version(), Some("1.20.1"));
        assert_eq!(
            summary.java.as_ref().map(|java| java.path.clone()),
            Some(PathBuf::from("C:/jdk/bin/java.exe"))
        );
        assert_eq!(summary.identity.name, "Alex");
        assert_ne!(summary.id, "My Build");
        assert_ne!(summary.id, "1.20.1");
        assert!(old_dir.exists(), "listing must not rename the directory");
        assert_eq!(
            std::fs::read(&old_file).unwrap(),
            before,
            "listing must not rewrite the document"
        );
        let id = summary.id.clone();

        // An explicit operation that owns the instance finishes the migration.
        let registry = find(data.path(), &id).unwrap();
        let loaded = registry.find(&id).unwrap();
        assert!(!old_dir.exists(), "the legacy directory moves to the id");
        let new_dir = instances.join(&id);
        assert!(new_dir.join(INSTANCE_FILE).is_file());
        let stored: StoredInstance =
            serde_json::from_slice(&std::fs::read(new_dir.join(INSTANCE_FILE)).unwrap()).unwrap();
        assert_eq!(stored.extra["custom_field"]["kept"], true);
        assert_eq!(
            stored
                .components
                .iter()
                .filter(|component| component.id == GAME_COMPONENT)
                .count(),
            1,
            "the legacy top-level version replaces a conflicting game component"
        );
        assert!(stored
            .components
            .iter()
            .any(|component| component.id == "loader" && component.version == "0.15.0"));
        assert_eq!(stored.layout.game, "minecraft");
        assert_eq!(loaded.summary(false).game_dir, new_dir.join("minecraft"));
        let error = loaded.ensure_supported_install().unwrap_err();
        assert!(
            error.message.contains("loader") && error.message.contains("0.15.0"),
            "a persisted loader must be refused, not installed as vanilla: {}",
            error.message
        );
    }

    #[test]
    fn an_unknown_instance_schema_is_preserved_and_reported() {
        let data = data_dir("unknown-schema");
        let dir = instances_root(data.path()).join("i-future");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(INSTANCE_FILE);
        let bytes = br#"{"schema_version":999,"id":"i-future","name":"future"}"#;
        std::fs::write(&file, bytes).unwrap();

        let response = list(data.path()).unwrap();
        assert!(response.instances.is_empty());
        assert_eq!(response.issues.len(), 1);
        assert!(
            response.issues[0]
                .message
                .contains("unknown schema_version 999"),
            "{}",
            response.issues[0].message
        );
        assert_eq!(
            std::fs::read(&file).unwrap(),
            bytes,
            "an unknown document must be left byte-for-byte unchanged"
        );
        let error = find(data.path(), "i-future").unwrap_err();
        assert!(error.message.contains("could not be loaded"), "{error}");
    }

    #[test]
    fn a_read_only_listing_does_not_move_a_mismatched_directory() {
        let data = data_dir("dir-mismatch");
        let created = create(data.path(), create_request("Moved", "1.20.1")).unwrap();
        let id = created.id().to_string();
        let wrong = created.dir.with_file_name("some-old-directory");
        std::fs::rename(&created.dir, &wrong).unwrap();
        let expected = instances_root(data.path()).join(&id);

        let response = list(data.path()).unwrap();
        assert!(response.issues.is_empty(), "{:?}", response.issues);
        assert_eq!(response.instances.len(), 1);
        assert_eq!(response.instances[0].id, id);
        assert!(
            wrong.join(INSTANCE_FILE).is_file(),
            "listing must leave the mismatched directory where it is"
        );
        assert!(
            !expected.exists(),
            "listing must not rename a directory it only read"
        );

        // Install/launch own the instance and may finish the move.
        find(data.path(), &id).unwrap();
        assert!(!wrong.exists());
        assert!(expected.join(INSTANCE_FILE).is_file());
    }

    #[test]
    fn an_unknown_launcher_schema_is_not_overwritten_by_select() {
        let data = data_dir("unknown-launcher");
        let created = create(data.path(), create_request("Kept", "1.20.1")).unwrap();
        let file = launcher_file(data.path());
        let bytes = br#"{"schema_version":999,"selected_instance_id":"i-future","extra":true}"#;
        std::fs::write(&file, bytes).unwrap();

        let error = select(
            data.path(),
            SelectInstanceRequest {
                instance_id: created.id().to_string(),
            },
        )
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("schema_version 999"), "{error}");
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }

    #[test]
    fn launcher_selection_survives_a_new_registry_load() {
        let data = data_dir("selection");
        let first = create(data.path(), create_request("First", "1.20.1")).unwrap();
        let second = create(data.path(), create_request("Second", "1.8.9")).unwrap();
        let state = launcher_state(data.path()).unwrap();
        assert_eq!(state.selected_instance_id.as_deref(), Some(first.id()));

        select(
            data.path(),
            SelectInstanceRequest {
                instance_id: second.id().to_string(),
            },
        )
        .unwrap();
        drop(first);
        drop(second);

        let response = list(data.path()).unwrap();
        assert_eq!(
            response.selected_instance_id.as_deref(),
            Some(
                response
                    .instances
                    .iter()
                    .find(|instance| instance.name == "Second")
                    .unwrap()
                    .id
                    .as_str()
            )
        );
        assert!(response
            .instances
            .iter()
            .any(|instance| instance.name == "Second" && instance.selected));
    }

    #[test]
    fn a_fabric_component_is_recorded_with_its_exact_source() {
        let data = data_dir("fabric-component");
        let request = CreateInstanceRequest {
            name: "Fabric".to_string(),
            version: "1.20.1".to_string(),
            source: None,
            java: None,
            player_name: None,
            memory_mb: None,
            components: vec![InstanceComponent {
                id: "fabric".to_string(),
                version: "0.20.1".to_string(),
                source: None,
            }],
        };
        let created = create(data.path(), request).unwrap();
        let summary = created.summary(false);
        assert_eq!(
            summary.game_version(),
            Some("1.20.1"),
            "the base game stays the version"
        );
        let loader = summary
            .components
            .iter()
            .find(|component| component.id == "fabric")
            .expect("the loader component is persisted");
        assert_eq!(loader.version, "0.20.1");
        assert_eq!(loader.source.as_deref(), Some("fabric-meta"));
        assert_eq!(summary.source.kind, InstanceSourceKind::ThirdParty);
        assert_eq!(
            summary.source.adapter.as_deref(),
            Some("fabric-loader-profile-v2")
        );
        assert!(created.ensure_supported_install().is_ok());
    }

    #[test]
    fn a_conflicting_source_record_is_refused_for_a_fabric_component() {
        let data = data_dir("fabric-source-conflict");
        let request = CreateInstanceRequest {
            name: "Confused".to_string(),
            version: "1.20.1".to_string(),
            source: Some(InstanceSource {
                kind: InstanceSourceKind::Official,
                id: "mojang".to_string(),
                adapter: Some("mojang-version-manifest-v2".to_string()),
                note: None,
            }),
            java: None,
            player_name: None,
            memory_mb: None,
            components: vec![InstanceComponent {
                id: "fabric".to_string(),
                version: "0.20.1".to_string(),
                source: None,
            }],
        };
        let error = create(data.path(), request).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("fabric-meta"), "{}", error.message);
        assert!(list(data.path()).unwrap().instances.is_empty());
    }

    #[test]
    fn a_create_request_cannot_duplicate_the_base_game_component() {
        let data = data_dir("duplicate-game");
        let request = CreateInstanceRequest {
            name: "Confused".to_string(),
            version: "1.20.1".to_string(),
            source: None,
            java: None,
            player_name: None,
            memory_mb: None,
            components: vec![InstanceComponent {
                id: "game".to_string(),
                version: "1.8.9".to_string(),
                source: None,
            }],
        };
        let error = create(data.path(), request).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("base game"), "{}", error.message);
    }

    #[test]
    fn an_unknown_component_is_refused_before_a_directory_is_created() {
        let data = data_dir("unknown-component");
        let request = CreateInstanceRequest {
            name: "Forge".to_string(),
            version: "1.20.1".to_string(),
            source: None,
            java: None,
            player_name: None,
            memory_mb: None,
            components: vec![InstanceComponent {
                id: "optifine".to_string(),
                version: "H9".to_string(),
                source: None,
            }],
        };
        let error = create(data.path(), request).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("not supported"), "{}", error.message);
        assert!(list(data.path()).unwrap().instances.is_empty());
    }

    #[test]
    fn runtime_version_follows_the_committed_marker_not_the_base_game() {
        let data = data_dir("runtime-version");
        let created = create(
            data.path(),
            CreateInstanceRequest {
                name: "Fabric".to_string(),
                version: "1.20.1".to_string(),
                source: None,
                java: None,
                player_name: None,
                memory_mb: None,
                components: vec![InstanceComponent {
                    id: "fabric".to_string(),
                    version: "0.20.1".to_string(),
                    source: None,
                }],
            },
        )
        .unwrap();
        let marker = created.marker_path("fabric-loader-0.20.1-1.20.1");
        std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
        std::fs::write(
            &marker,
            br#"{"id":"fabric-loader-0.20.1-1.20.1","jar":"1.20.1"}"#,
        )
        .unwrap();
        let mut document = created.document.clone();
        document.last_install = Some(LastInstall {
            transaction_id: "t-1".to_string(),
            marker: marker.to_string_lossy().into_owned(),
            files_installed: 1,
            files_skipped: 0,
            bytes_downloaded: 1,
            installed_unix_ms: 1,
        });
        std::fs::write(
            created.instance_file(),
            serde_json::to_vec_pretty(&document).unwrap(),
        )
        .unwrap();
        let registry = find(data.path(), created.id()).unwrap();
        let reloaded = registry.find(created.id()).unwrap();
        assert_eq!(
            reloaded.runtime_version().unwrap(),
            "fabric-loader-0.20.1-1.20.1"
        );
    }

    #[test]
    fn selecting_a_forge_loader_updates_the_source_and_keeps_the_old_marker() {
        let data = data_dir("set-loader-forge");
        let created = create(data.path(), create_request("Forge", "1.20.1")).unwrap();
        let registry = find(data.path(), created.id()).unwrap();
        let before = registry.find(created.id()).unwrap();
        assert!(before.document.last_install.is_none());

        let summary = set_loader(
            data.path(),
            SetInstanceLoaderRequest {
                instance_id: created.id().to_string(),
                loader: Some(InstanceComponent {
                    id: "forge".to_string(),
                    version: "47.2.0".to_string(),
                    source: Some("forge-maven".to_string()),
                }),
            },
        )
        .unwrap();
        assert_eq!(summary.components.len(), 2);
        assert_eq!(summary.components[0].id, "game");
        assert_eq!(summary.components[1].id, "forge");
        assert_eq!(summary.components[1].version, "47.2.0");
        assert_eq!(
            summary.source.adapter.as_deref(),
            Some(crate::source::FORGE_PROFILE_ADAPTER)
        );

        let registry = find(data.path(), created.id()).unwrap();
        let reloaded = registry.find(created.id()).unwrap();
        assert_eq!(reloaded.ensure_supported_install(), Ok(()));
        // Declaring the composition does not claim an install: the old marker
        // (here, none) is untouched.
        assert!(reloaded.document.last_install.is_none());
        assert!(!reloaded.is_installed());
    }

    #[test]
    fn clearing_a_loader_returns_to_the_official_source() {
        let data = data_dir("clear-loader");
        let created = create(data.path(), create_request("Fabric", "1.20.1")).unwrap();
        set_loader(
            data.path(),
            SetInstanceLoaderRequest {
                instance_id: created.id().to_string(),
                loader: Some(InstanceComponent {
                    id: "fabric".to_string(),
                    version: "0.20.1".to_string(),
                    source: None,
                }),
            },
        )
        .unwrap();
        let summary = set_loader(
            data.path(),
            SetInstanceLoaderRequest {
                instance_id: created.id().to_string(),
                loader: None,
            },
        )
        .unwrap();
        assert_eq!(summary.components.len(), 1);
        assert_eq!(summary.components[0].id, "game");
        assert_eq!(summary.source.kind, InstanceSourceKind::Official);
        assert_eq!(summary.source.id, "mojang");
    }

    #[test]
    fn an_unsupported_or_unsafe_loader_is_refused() {
        let data = data_dir("unsupported-loader");
        let created = create(data.path(), create_request("Refused", "1.20.1")).unwrap();
        let unknown = set_loader(
            data.path(),
            SetInstanceLoaderRequest {
                instance_id: created.id().to_string(),
                loader: Some(InstanceComponent {
                    id: "optifine".to_string(),
                    version: "H9".to_string(),
                    source: None,
                }),
            },
        )
        .unwrap_err();
        assert_eq!(unknown.code, ErrorCode::InvalidArgument);
        let unsafe_version = set_loader(
            data.path(),
            SetInstanceLoaderRequest {
                instance_id: created.id().to_string(),
                loader: Some(InstanceComponent {
                    id: "forge".to_string(),
                    version: "../escape".to_string(),
                    source: None,
                }),
            },
        )
        .unwrap_err();
        assert_eq!(unsafe_version.code, ErrorCode::InvalidArgument);
    }

    #[test]
    fn an_explicit_isolation_policy_is_persisted_and_reported() {
        let data = data_dir("isolation-policy");
        let created = create(data.path(), create_request("Isolated", "1.20.1")).unwrap();
        let summary = set_isolation(
            data.path(),
            SetInstanceIsolationRequest {
                instance_id: created.id().to_string(),
                policy: Some(IsolationPolicy::All),
            },
        )
        .unwrap();
        assert_eq!(summary.isolation_policy, Some(IsolationPolicy::All));
        assert_eq!(summary.effective_isolation, Some(true));
        let reloaded = find_read_only(data.path(), created.id()).unwrap();
        let summary = reloaded.find(created.id()).unwrap().summary(false);
        assert_eq!(summary.isolation_policy, Some(IsolationPolicy::All));
        assert_eq!(summary.effective_isolation, Some(true));
    }

    #[test]
    fn returning_an_instance_to_the_launcher_default_clears_the_override() {
        let data = data_dir("isolation-inherit");
        let created = create(data.path(), create_request("Inherit", "1.20.1")).unwrap();
        set_isolation(
            data.path(),
            SetInstanceIsolationRequest {
                instance_id: created.id().to_string(),
                policy: Some(IsolationPolicy::All),
            },
        )
        .unwrap();
        let summary = set_isolation(
            data.path(),
            SetInstanceIsolationRequest {
                instance_id: created.id().to_string(),
                policy: None,
            },
        )
        .unwrap();
        assert_eq!(summary.isolation_policy, None);
        assert_eq!(
            summary.effective_isolation, None,
            "an instance without a decision keeps the legacy layout until it installs"
        );
    }

    #[test]
    fn a_policy_change_that_would_move_user_files_is_refused() {
        let data = data_dir("isolation-guard");
        let created = create(data.path(), create_request("Guarded", "1.20.1")).unwrap();
        std::fs::create_dir_all(created.game_dir().join("mods")).unwrap();
        std::fs::write(created.game_dir().join("mods/example.jar"), b"user mod").unwrap();
        let error = set_isolation(
            data.path(),
            SetInstanceIsolationRequest {
                instance_id: created.id().to_string(),
                policy: Some(IsolationPolicy::All),
            },
        )
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(
            error.message.contains("not applied automatically"),
            "{}",
            error.message
        );
        let reloaded = find_read_only(data.path(), created.id()).unwrap();
        let summary = reloaded.find(created.id()).unwrap().summary(false);
        assert_eq!(
            summary.isolation_policy, None,
            "the policy was not rewritten"
        );

        // Once the instance holds no user files, the same policy is allowed.
        std::fs::remove_dir_all(created.game_dir().join("mods")).unwrap();
        set_isolation(
            data.path(),
            SetInstanceIsolationRequest {
                instance_id: created.id().to_string(),
                policy: Some(IsolationPolicy::All),
            },
        )
        .unwrap();
    }

    #[test]
    fn the_launcher_default_is_persisted_without_losing_the_selection() {
        let data = data_dir("isolation-launcher-default");
        let first = create(data.path(), create_request("First", "1.20.1")).unwrap();
        let second = create(data.path(), create_request("Second", "1.20.1")).unwrap();
        select(
            data.path(),
            SelectInstanceRequest {
                instance_id: second.id().to_string(),
            },
        )
        .unwrap();
        let state = set_launcher_isolation_policy(
            data.path(),
            SetLauncherIsolationRequest {
                policy: IsolationPolicy::ModCapable,
            },
        )
        .unwrap();
        assert_eq!(state.isolation_policy, IsolationPolicy::ModCapable);
        assert_eq!(
            state.selected_instance_id.as_deref(),
            Some(second.id()),
            "changing the default must not rewrite the selection"
        );
        assert_ne!(first.id(), second.id());
        let reread = launcher_state(data.path()).unwrap();
        assert_eq!(reread.isolation_policy, IsolationPolicy::ModCapable);
        assert_eq!(reread.selected_instance_id.as_deref(), Some(second.id()));
    }

    #[test]
    fn a_pre_m5_launcher_document_reads_the_old_defaults_without_a_rewrite() {
        use ylmcl_contract::{LauncherSettings, SourcePreference};

        let data = data_dir("m5-old-launcher");
        let file = launcher_file(data.path());
        let original = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/m5/launcher-pre-m5.json"),
        )
        .unwrap();
        std::fs::write(&file, &original).unwrap();

        let state = launcher_state(data.path()).unwrap();
        assert_eq!(state.selected_instance_id.as_deref(), Some("demo-instance"));
        assert_eq!(state.isolation_policy, IsolationPolicy::All);
        assert_eq!(state.settings, LauncherSettings::default());
        assert_eq!(
            state.settings.sources.file_downloads,
            SourcePreference::OfficialFirst
        );
        assert_eq!(
            std::fs::read(&file).unwrap(),
            original,
            "a read must not rewrite or migrate a pre-M5 document"
        );
    }

    #[test]
    fn selection_and_isolation_writes_do_not_materialize_absent_settings() {
        for old_document in [false, true] {
            let data = data_dir("m5-implicit-settings");
            let file = launcher_file(data.path());
            if old_document {
                std::fs::write(
                    &file,
                    br#"{"schema_version":1,"future_field":{"kept":true}}"#,
                )
                .unwrap();
            }
            write_launcher_selection(data.path(), Some("demo-instance")).unwrap();
            write_launcher_policy(data.path(), IsolationPolicy::All).unwrap();
            let document: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            assert!(
                document.get("settings").is_none(),
                "unrelated writes must preserve settings absence"
            );
            assert_eq!(document["selected_instance_id"], "demo-instance");
            assert_eq!(document["isolation_policy"], "all");
            if old_document {
                assert_eq!(document["future_field"]["kept"], true);
            }
            assert_eq!(
                launcher_state(data.path()).unwrap().settings,
                LauncherSettings::default()
            );
        }
    }

    #[test]
    fn the_m5_settings_persist_without_losing_selection_policy_or_unknown_fields() {
        use ylmcl_contract::{
            ConcurrencyLimit, DisplaySettings, DownloadSettings, LauncherSettings, ModNameStyle,
            SourcePreference, SourceSettings, SpeedLimit,
        };

        let data = data_dir("m5-settings-round-trip");
        std::fs::write(
            launcher_file(data.path()),
            serde_json::to_vec_pretty(&json!({
                "schema_version": 1,
                "selected_instance_id": "inst-1",
                "isolation_policy": "mod_capable",
                "future_field": {"kept": true}
            }))
            .unwrap(),
        )
        .unwrap();

        let settings = LauncherSettings {
            sources: SourceSettings {
                file_downloads: SourcePreference::MirrorFirst,
                version_list: SourcePreference::OfficialOnly,
                community_resources: SourcePreference::OfficialFirst,
            },
            download: DownloadSettings {
                concurrency: ConcurrencyLimit::Fixed { level: 64 },
                speed_limit: SpeedLimit::BytesPerSecond {
                    bytes_per_second: 4 * 1024 * 1024,
                },
                target_dir: Some(PathBuf::from("<workspace>/downloads")),
                cache_dir: None,
            },
            display: DisplaySettings {
                mod_name_style: ModNameStyle::TranslatedThenFile,
                hide_quilt_mods: true,
            },
            auxiliary: Default::default(),
        };
        let state = set_launcher_settings(
            data.path(),
            SetLauncherSettingsRequest {
                settings: settings.clone(),
            },
        )
        .unwrap();
        assert_eq!(state.settings, settings);
        assert_eq!(state.selected_instance_id.as_deref(), Some("inst-1"));
        assert_eq!(state.isolation_policy, IsolationPolicy::ModCapable);

        let reread = launcher_state(data.path()).unwrap();
        assert_eq!(reread.settings, settings);
        assert_eq!(reread.selected_instance_id.as_deref(), Some("inst-1"));
        assert_eq!(reread.isolation_policy, IsolationPolicy::ModCapable);

        let document: Value =
            serde_json::from_slice(&std::fs::read(launcher_file(data.path())).unwrap()).unwrap();
        assert_eq!(
            document["future_field"]["kept"], true,
            "an unknown top-level field must survive the settings write"
        );
        assert_eq!(
            document["settings"]["download"]["concurrency"]["fixed"]["level"],
            64
        );
    }

    #[test]
    fn invalid_settings_are_rejected_before_the_document_changes() {
        let data = data_dir("m5-invalid-settings");
        let file = launcher_file(data.path());
        std::fs::write(
            &file,
            serde_json::to_vec_pretty(&json!({
                "schema_version": 1,
                "selected_instance_id": "inst-1",
                "isolation_policy": "off"
            }))
            .unwrap(),
        )
        .unwrap();
        let before = std::fs::read(&file).unwrap();

        let mut settings = LauncherSettings::default();
        settings.download.concurrency = ylmcl_contract::ConcurrencyLimit::Fixed { level: 300 };
        let error = set_launcher_settings(data.path(), SetLauncherSettingsRequest { settings })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("between 1 and 256"), "{error}");
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "a rejected settings request must not rewrite launcher.json"
        );
    }
}
