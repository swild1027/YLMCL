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
    InstanceSource, InstanceSourceKind, InstanceSummary, LauncherStateDto, ListInstancesResponse,
    OfflineIdentity, RenameInstanceRequest, SelectInstanceRequest, INSTANCE_SCHEMA_VERSION,
};
use ylmcl_core::{offline_uuid, safe_name};
use ylmcl_orchestrator::InstallOutcome;
use ylmcl_storage::{write_atomic, write_atomic_blocking};

pub(crate) const INSTANCES_DIR: &str = "instances";
pub(crate) const INSTANCE_FILE: &str = "instance.json";
const LAUNCHER_FILE: &str = "launcher.json";
const LAUNCHER_SCHEMA_VERSION: u32 = 1;
const GAME_COMPONENT: &str = "game";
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

    /// This build can install and launch the base game component only. A
    /// persisted loader/local component is kept in the document, but using it
    /// as vanilla would be a silent lie.
    pub(crate) fn ensure_supported_components(&self) -> Result<(), CommandError> {
        if let Some(component) = self
            .document
            .components
            .iter()
            .find(|component| component.id != GAME_COMPONENT)
        {
            return Err(invalid_argument(format!(
                "instance {} declares component {} {}, which this build cannot install or launch yet; refusing to run it as vanilla",
                self.id(),
                component.id,
                component.version
            )));
        }
        Ok(())
    }

    /// Installation additionally needs a source adapter this build actually
    /// has. The official manifest path is the only one implemented in M1.
    pub(crate) fn ensure_supported_install(&self) -> Result<(), CommandError> {
        self.ensure_supported_components()?;
        if self.document.source.kind != InstanceSourceKind::Official {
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
        let Ok(version) = self.game_version() else {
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
            install_revision: self.document.install_revision,
            installed: self.is_installed(),
            selected,
            created_unix_ms: self.document.created_unix_ms,
            updated_unix_ms: self.document.updated_unix_ms,
        }
    }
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

// ARCH(INSTANCE-MIGRATION): legacy read migration currently performs writes.
// Before supporting concurrent imports, move it behind a registry transaction;
// never add more migration writes to list/status or rename active game roots.
fn load_instance_dir(dir: &Path) -> Result<LoadedInstance, InstanceIssue> {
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
        return migrate_schema_zero(dir, &file, value);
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
    let dir = ensure_dir_matches_id(dir, &document)?;
    Ok(LoadedInstance { dir, document })
}

fn migrate_schema_zero(
    dir: &Path,
    file: &Path,
    value: Value,
) -> Result<LoadedInstance, InstanceIssue> {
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

    let parent = dir.parent().ok_or_else(|| {
        issue(
            file,
            format!("legacy instance directory {} has no parent", dir.display()),
        )
    })?;
    let layout = parse_legacy_layout(object.get("layout"))
        .map_err(|message| issue(file, format!("legacy layout is invalid: {message}")))?;
    let requested_id =
        string_field(object, &["id", "instance_id"]).filter(|id| valid_instance_id(id));
    let id = requested_id.unwrap_or_else(|| new_instance_id(parent));
    // Move the directory before writing the upgraded document: a failed move
    // then leaves the old document exactly where it was, and a crash after the
    // move is retried on the next read.
    let dir = rename_dir_to_id(dir, &id)?;
    let file = dir.join(INSTANCE_FILE);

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
    let bytes = serde_json::to_vec_pretty(&document)
        .map_err(|error| issue(&file, format!("cannot encode migrated instance: {error}")))?;
    write_atomic_blocking(&file, &bytes)
        .map_err(|error| issue(&file, format!("cannot write migrated instance: {error}")))?;
    Ok(LoadedInstance { dir, document })
}

pub(crate) fn load_registry(data_dir: &Path) -> Result<Registry, CommandError> {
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
        match load_instance_dir(&dir) {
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
    Ok(LauncherStateDto {
        selected_instance_id: read_launcher_document(data_dir)?
            .and_then(|document| document.selected_instance_id),
    })
}

fn write_launcher_selection(data_dir: &Path, selected: Option<&str>) -> Result<(), CommandError> {
    let file = launcher_file(data_dir);
    // Preserve additive fields written by a compatible peer; an unsupported
    // schema is rejected before this function is called.
    let mut document = read_launcher_document(data_dir)?.unwrap_or(LauncherDocument {
        schema_version: LAUNCHER_SCHEMA_VERSION,
        selected_instance_id: None,
        extra: BTreeMap::new(),
    });
    document.selected_instance_id = selected.map(str::to_string);
    let bytes = serde_json::to_vec_pretty(&document).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode launcher state: {error}"),
        )
    })?;
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))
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
    let now = now_unix_ms();
    let document = StoredInstance {
        schema_version: INSTANCE_SCHEMA_VERSION,
        id,
        name: name.to_string(),
        source: request.source.unwrap_or_default(),
        components: vec![InstanceComponent {
            id: GAME_COMPONENT.to_string(),
            version: version.to_string(),
            source: Some("create-instance".to_string()),
        }],
        java: request.java.map(|path| InstanceJava {
            path: absolute_or_original(path),
            major: None,
        }),
        identity: default_identity(&player_name),
        memory_mb: request.memory_mb,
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
    let registry = load_registry(data_dir)?;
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
    Ok(load_registry(data_dir)?.into_response())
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
    Ok(LauncherStateDto {
        selected_instance_id: Some(request.instance_id),
    })
}

pub(crate) fn launcher_state(data_dir: &Path) -> Result<LauncherStateDto, CommandError> {
    load_launcher_state(data_dir)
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
    fn a_legacy_instance_document_is_migrated_to_the_current_schema() {
        let data = data_dir("legacy");
        let instances = instances_root(data.path());
        let old_dir = instances.join("My Build");
        std::fs::create_dir_all(&old_dir).unwrap();
        std::fs::write(
            old_dir.join(INSTANCE_FILE),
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
        assert!(
            !old_dir.exists(),
            "the legacy directory must move to the id"
        );
        let new_dir = instances.join(&summary.id);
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
        assert_eq!(summary.game_dir, new_dir.join("minecraft"));
        let loaded = find(data.path(), &summary.id).unwrap();
        let loaded = loaded.find(&summary.id).unwrap();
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
    fn a_schema_one_document_moves_to_the_directory_its_id_names() {
        let data = data_dir("dir-mismatch");
        let created = create(data.path(), create_request("Moved", "1.20.1")).unwrap();
        let id = created.id().to_string();
        let wrong = created.dir.with_file_name("some-old-directory");
        std::fs::rename(&created.dir, &wrong).unwrap();

        let response = list(data.path()).unwrap();
        assert!(response.issues.is_empty(), "{:?}", response.issues);
        assert_eq!(response.instances.len(), 1);
        assert_eq!(response.instances[0].id, id);
        let expected = instances_root(data.path()).join(&id);
        assert!(expected.join(INSTANCE_FILE).is_file());
        assert!(!wrong.exists());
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
}
