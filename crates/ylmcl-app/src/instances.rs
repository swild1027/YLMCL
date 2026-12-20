//! Persisted launcher instances.
//!
//! An instance lives in `<data>/instances/<stable-id>/`. The directory name is
//! derived from the instance id, never from the display name or the Minecraft
//! version string: renaming an instance only rewrites its document, and a
//! version id such as `1.20.1` (or `CON`) never becomes the instance's
//! identity. A managed instance owns `<instance>/game`. A local registration
//! stores the game's existing root and the exact version folder.
//!
//! Greenfield: one current document format, with no launcher-history migration.
//! Reading a registry never renames directories or rewrites documents.

use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ylmcl_contract::{
    CommandError, CreateInstanceRequest, ErrorCode, InstanceComponent, InstanceIssue, InstanceJava,
    InstanceSource, InstanceSourceKind, InstanceSummary, JavaSelection, LauncherSettings,
    LauncherStateDto, ListInstancesResponse, MemorySetting, OfflineIdentity, RenameInstanceRequest,
    SelectInstanceRequest, SetInstanceLoaderRequest, SetLauncherIsolationRequest,
    SetLauncherSettingsRequest, VersionSettingsOverrides, INSTANCE_SCHEMA_VERSION,
};
use ylmcl_core::isolation::{detected_writable_game_dir, has_writable_game_data};
use ylmcl_core::launch::local_version_dir;
use ylmcl_core::{offline_uuid, safe_name, IsolationFacts, IsolationPolicy};
use ylmcl_orchestrator::InstallOutcome;
use ylmcl_storage::{sha1_hex, write_atomic, write_atomic_blocking, FileLease};

pub(crate) mod pack_candidate;

pub(crate) const INSTANCES_DIR: &str = "instances";
pub(crate) const INSTANCE_FILE: &str = "instance.json";
const LAUNCHER_FILE: &str = "launcher.json";
const LAUNCHER_SCHEMA_VERSION: u32 = 1;
pub(crate) const GAME_COMPONENT: &str = "game";

/// Recognize instance metadata in another YLMCL data directory during discovery.
pub(crate) fn is_instance_directory(dir: &Path) -> bool {
    if dir
        .parent()
        .and_then(Path::file_name)
        .and_then(|v| v.to_str())
        .is_some_and(|name| {
            name.starts_with("YLMCL-Instances-") || name.starts_with("YLMCL-Trials-")
        })
        && dir.join(INSTANCE_FILE).is_file()
    {
        return true;
    }
    dir.parent()
        .filter(|parent| {
            parent
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(INSTANCES_DIR))
        })
        .and_then(Path::parent)
        .is_some_and(|data| data.join(LAUNCHER_FILE).is_file() && dir.join(INSTANCE_FILE).is_file())
}

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct StoredLayout {
    #[serde(default = "default_game_dir_name")]
    game: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    local_version: Option<String>,
    /// A managed complete-client import keeps its original profile folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    imported_version: Option<String>,
}

impl Default for StoredLayout {
    fn default() -> Self {
        Self {
            game: default_game_dir_name(),
            local_version: None,
            imported_version: None,
        }
    }
}

fn default_game_dir_name() -> PathBuf {
    PathBuf::from("game")
}

/// Independent trial directory: never carry the source's external root,
/// user identity, publication pointer, cover, note, or auto-join instructions.
pub(crate) fn trial_document(
    source: &LoadedInstance,
    dir: &Path,
    id: &str,
    folder: &str,
) -> Result<(), CommandError> {
    independent_document(source, dir, id, folder, None)
}

pub(crate) fn independent_document(
    source: &LoadedInstance,
    dir: &Path,
    id: &str,
    folder: &str,
    playable: Option<(&str, &OfflineIdentity)>,
) -> Result<(), CommandError> {
    let mut document = source.document.clone();
    document.pack_candidate = None;
    document.sharing_ticket = None;
    let settings = &mut document.settings;
    if playable.is_some() {
        settings.pre_launch_command = None;
        settings.pre_launch_wait = None;
        settings.jvm_arguments = Some(vec![]);
        settings.game_arguments = Some(vec![]);
        settings.favorite = None;
        settings.category = None;
        settings.description = None;
        settings.pre_launch_file_check = None;
        if settings.java == JavaSelection::Bundled {
            settings.java = JavaSelection::Auto;
        }
    }
    if settings
        .pre_launch_command
        .as_ref()
        .is_some_and(|s| !s.trim().is_empty())
        || settings
            .game_arguments
            .as_ref()
            .is_some_and(|v| !v.is_empty())
        || settings.jvm_arguments.as_ref().is_some_and(|v| {
            v.iter().any(|s| {
                s.strip_prefix("-XX:").is_none_or(|value| {
                    !value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"=._+-".contains(&b))
                })
            })
        })
    {
        return Err(invalid_argument(
            "自定义启动指令可能访问副本外的文件，请先选择没有外部指令的测试环境。",
        ));
    }
    settings.isolation_policy = Some(IsolationPolicy::Off);
    settings.play_note = None;
    settings.display_name = None;
    settings.auto_join_server = None;
    settings.login = None;
    document.id = id.into();
    if let Some((name, identity)) = playable {
        if name.trim().is_empty() {
            return Err(invalid_argument("请填写副本名称"));
        }
        document.name = name.to_owned();
        document.identity = identity.clone();
    } else {
        document.name = format!("试验 · {}", source.document.name);
        document.identity = default_identity("TrialPlayer");
    }
    document.layout = StoredLayout {
        imported_version: Some(folder.into()),
        ..Default::default()
    };
    document.source.adapter = Some(crate::source::CLIENT_PACK_ADAPTER.into());
    document.last_install = None;
    document.install_revision = 0;
    document.resolved_isolation = Some(false);
    document.created_unix_ms = now_unix_ms();
    document.updated_unix_ms = document.created_unix_ms;
    let bytes =
        serde_json::to_vec_pretty(&document).map_err(|e| invalid_argument(e.to_string()))?;
    write_atomic_blocking(dir.join(INSTANCE_FILE), &bytes)
        .map_err(|e| storage_error(dir, "publish trial", e))
}

pub(crate) fn managed_game_dir(data_dir: &Path, id: &str) -> PathBuf {
    crate::storage_center::instance_dir(data_dir, id).join(default_game_dir_name())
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
    /// An author hint is never a user-selected fixed heap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pack_memory_mb: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sharing_ticket: Option<String>,
    pub(crate) schema_version: u32,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) source: InstanceSource,
    pub(crate) components: Vec<InstanceComponent>,
    pub(crate) identity: OfflineIdentity,
    pub(crate) settings: VersionSettingsOverrides,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pack_candidate: Option<pack_candidate::State>,
    #[serde(default)]
    pub(crate) created_unix_ms: u64,
    #[serde(default)]
    pub(crate) updated_unix_ms: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct LoadedInstance {
    pub(crate) profile: PathBuf,
    pub(crate) dir: PathBuf,
    pub(crate) document: StoredInstance,
}

impl LoadedInstance {
    pub(crate) fn id(&self) -> &str {
        &self.document.id
    }

    pub(crate) fn last_publication(&self) -> Option<&str> {
        self.document
            .last_install
            .as_ref()
            .map(|last| last.transaction_id.as_str())
    }

    pub(crate) fn instance_file(&self) -> PathBuf {
        self.dir.join(INSTANCE_FILE)
    }

    pub(crate) fn data_dir(&self) -> &Path {
        &self.profile
    }

    pub(crate) fn game_dir(&self) -> PathBuf {
        self.dir.join(&self.document.layout.game)
    }

    pub(crate) fn is_local(&self) -> bool {
        self.document.layout.local_version.is_some()
    }

    pub(crate) fn preserves_existing_layout(&self) -> bool {
        self.is_local()
            || self.document.source.adapter.as_deref() == Some(crate::source::CLIENT_PACK_ADAPTER)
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
        if let Some(folder) = self.document.layout.local_version.as_ref().or(self
            .document
            .layout
            .imported_version
            .as_ref())
        {
            return Ok(folder.clone());
        }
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
        if self.is_local() {
            return Ok(());
        }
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
        self.installed_observing(|_, _| {})
    }

    fn installed_observing(&self, observe: impl FnOnce(PathBuf, Value)) -> bool {
        let Ok(version) = self.runtime_version() else {
            return false;
        };
        let marker = self.marker_path(&version);
        if !marker.is_file() {
            return false;
        }
        if self.is_local() {
            // The discovery use case supplies components after inspecting the
            // version and its inheritance chain. Launch checks the actual files.
            return self
                .document
                .components
                .iter()
                .any(|component| component.id == GAME_COMPONENT);
        }
        // The committed marker names the jar it actually installed. A loader
        // instance may inherit its client jar from another version id, so the
        // marker decides instead of assuming the folder equals the version.
        let metadata = fs::read(&marker)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        let jar_id = metadata
            .as_ref()
            .and_then(|v| v.get("jar")?.as_str())
            .unwrap_or(&version);
        let present = self.client_jar_path(jar_id).is_file();
        if let Some(doc) = metadata.filter(Value::is_object) {
            observe(marker, doc);
        }
        if present {
            return true;
        }
        if !self.id().starts_with("copy-i-") || !self.preserves_existing_layout() {
            return false;
        }
        // A copied loader may use its parent's jar without a top-level "jar".
        let root = self.game_dir();
        let paths =
            ylmcl_core::launch::LaunchPaths::new(&root, &root).with_local_writable_dir(&root);
        ylmcl_core::launch::installed_version(&paths, &version)
            .is_ok_and(|v| self.client_jar_path(&v.jar_id).is_file())
    }

    pub(crate) fn marker_path(&self, version: &str) -> PathBuf {
        let dir = self.version_dir(version);
        let name = dir.file_name().expect("version directory has a name");
        dir.join(format!("{}.json", name.to_string_lossy()))
    }

    pub(crate) fn version_dir(&self, version: &str) -> PathBuf {
        let versions = self.game_dir().join("versions");
        if self.preserves_existing_layout() {
            versions.join(version)
        } else {
            versions.join(safe_name(version))
        }
    }

    pub(crate) fn isolation_override(&self) -> Result<Option<bool>, CommandError> {
        self.document
            .settings
            .isolation_policy
            .map(|policy| self.resolve_isolation(policy))
            .transpose()
    }

    pub(crate) fn resolve_isolation(&self, policy: IsolationPolicy) -> Result<bool, CommandError> {
        policy.resolve(self.isolation_facts()).map_err(|error| {
            invalid_argument(format!(
                "cannot decide isolation policy {policy} for instance {}: {error}",
                self.id()
            ))
        })
    }

    pub(crate) fn writable_game_dir(&self, version: &str, isolation: Option<bool>) -> PathBuf {
        let root = self.game_dir();
        let version_dir = self.version_dir(version);
        let isolation = isolation.or_else(|| self.effective_isolation());
        match isolation {
            Some(false) => root,
            Some(true) if !self.preserves_existing_layout() => version_dir.join("game"),
            _ => {
                let detected = detected_writable_game_dir(&root, &version_dir);
                if isolation == Some(true) && detected == root {
                    version_dir.join("game")
                } else {
                    detected
                }
            }
        }
    }

    pub(crate) fn ensure_version_isolation_change(
        &self,
        before: Option<bool>,
        after: Option<bool>,
    ) -> Result<(), CommandError> {
        let version = self.runtime_version()?;
        let current = self.writable_game_dir(&version, before);
        let destination = self.writable_game_dir(&version, after);
        if current == destination {
            return Ok(());
        }
        let would_leave_files = if self.is_local() {
            current != self.game_dir() && has_writable_game_data(&current)
        } else {
            has_writable_game_data(&current) || self.has_any_user_files()
        };
        if would_leave_files {
            return Err(invalid_argument(format!(
                "version {} has game files in {}; keep its current isolation to continue using those files",
                self.id(),
                current.display()
            )));
        }
        Ok(())
    }

    pub(crate) fn detected_version_isolation(&self) -> Result<bool, CommandError> {
        let root = self.game_dir();
        let version_dir = self.version_dir(&self.runtime_version()?);
        Ok(detected_writable_game_dir(&root, &version_dir) != root)
    }

    fn client_jar_path(&self, jar_id: &str) -> PathBuf {
        let file_name = if self.preserves_existing_layout() {
            jar_id.to_string()
        } else {
            safe_name(jar_id)
        };
        self.version_dir(jar_id).join(format!("{file_name}.jar"))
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
        let policy = self.document.settings.isolation_policy?;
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
        if has_writable_game_data(&self.game_dir()) {
            return true;
        }
        let Ok(entries) = fs::read_dir(self.game_dir().join("versions")) else {
            return false;
        };
        entries
            .flatten()
            .any(|entry| has_writable_game_data(&entry.path().join("game")))
    }

    pub(crate) fn display_name(&self) -> &str {
        self.document
            .settings
            .display_name
            .as_deref()
            .unwrap_or(&self.document.name)
    }

    pub(crate) fn summary(&self, selected: bool) -> InstanceSummary {
        self.summary_observing(selected, |_, _| {})
    }

    pub(crate) fn summary_observing(
        &self,
        selected: bool,
        observe: impl FnOnce(PathBuf, Value),
    ) -> InstanceSummary {
        InstanceSummary {
            play_note: self.document.settings.play_note.clone(),
            schema_version: self.document.schema_version,
            id: self.document.id.clone(),
            name: self.display_name().into(),
            game_dir: self.game_dir(),
            source: self.document.source.clone(),
            components: self.document.components.clone(),
            java: self.document.settings.java.path().map(|path| InstanceJava {
                path: path.to_path_buf(),
                major: None,
            }),
            identity: self.document.identity.clone(),
            memory_mb: match self.document.settings.memory {
                Some(MemorySetting::Fixed { megabytes }) => Some(megabytes),
                _ => None,
            },
            isolation_policy: self.document.settings.isolation_policy,
            effective_isolation: self.effective_isolation(),
            install_revision: self.document.install_revision,
            installed: self.installed_observing(observe),
            selected,
            created_unix_ms: self.document.created_unix_ms,
            updated_unix_ms: self.document.updated_unix_ms,
        }
    }
}

/// Refuse to switch an instance to a different writable layout while user
/// files exist. No file is ever moved or merged automatically.
pub(crate) fn ensure_isolation_change(
    instance: &LoadedInstance,
    decision: bool,
) -> Result<(), CommandError> {
    if let Some(version) = &instance.document.layout.local_version {
        let writable = instance.writable_game_dir(version, None);
        if !decision && writable != instance.game_dir() && has_writable_game_data(&writable) {
            return Err(invalid_argument(format!(
                "version {} has isolated game files in {}; keep isolation to use those files",
                instance.id(),
                writable.display()
            )));
        }
        return Ok(());
    }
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
    /// Native recovery routing. Do not infer a setting or permission from translated prose.
    pub(crate) storage_attention: Option<crate::storage_center::Area>,
    pub(crate) selected_instance_id: Option<String>,
}

impl Registry {
    pub(crate) fn find(&self, id: &str) -> Option<&LoadedInstance> {
        self.instances
            .iter()
            .find(|instance| instance.document.id == id)
    }

    pub(crate) fn into_response(self) -> ListInstancesResponse {
        let selected = self.selected_instance_id.filter(|id| {
            self.instances
                .iter()
                .any(|instance| instance.id() == id.as_str())
        });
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
#[serde(deny_unknown_fields)]
struct LauncherDocument {
    schema_version: u32,
    #[serde(default)]
    selected_instance_id: Option<String>,
    #[serde(default)]
    isolation_policy: IsolationPolicy,
    settings: LauncherSettings,
    #[serde(default)]
    launch_defaults: ylmcl_contract::LaunchDefaults,
}

pub(crate) fn instances_root(data_dir: &Path) -> PathBuf {
    data_dir.join(INSTANCES_DIR)
}

/// Undo one instance directory this process has just created and never handed
/// to the player. It exists for a single case: the create/install dedupe record
/// could not be persisted, so keeping the instance would let an identical
/// retry create a second instance with the same name. The id must be one plain
/// segment, so the removal can never escape the instances root, and a missing
/// directory is already the desired state.
pub(crate) fn remove_fresh(data_dir: &Path, instance_id: &str, game: &Path) -> std::io::Result<()> {
    let plain = !instance_id.is_empty()
        && instance_id.len() <= 64
        && instance_id != "."
        && instance_id != ".."
        && instance_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    if !plain {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{instance_id:?} is not a plain instance id"),
        ));
    }
    // Resolve only the registration returned by this creation, never a
    // similarly named instance that became visible after a root changed.
    let dir = game.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    let roots = crate::storage_center::roots(data_dir, crate::storage_center::Area::Instances)
        .map_err(|e| std::io::Error::other(e.message))?;
    if !roots.iter().any(|root| root.join(instance_id) == dir)
        || dir.join(default_game_dir_name()) != game
    {
        return Err(std::io::Error::other("创建路径已变化，保留原件"));
    }
    match fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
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

pub(crate) fn valid_instance_id(id: &str) -> bool {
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

pub(crate) fn new_instance_id(parent: &Path) -> String {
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

fn absolute_or_original(path: PathBuf) -> PathBuf {
    std::path::absolute(&path).unwrap_or(path)
}

fn validate_layout(layout: &StoredLayout) -> Result<(), String> {
    if let Some(folder) = &layout.local_version {
        if !layout.game.is_absolute() {
            return Err("local version game root must be absolute".to_string());
        }
        local_version_dir(&layout.game, folder).map_err(|error| error.to_string())?;
        return Ok(());
    }
    if layout.game.as_os_str().is_empty() {
        return Err("layout.game must not be empty".to_string());
    }
    let mut components = layout.game.components();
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

pub(crate) fn local_layout(
    game_root: &Path,
    folder: &str,
) -> Result<(StoredLayout, String), CommandError> {
    let game_root = std::path::absolute(game_root)
        .map_err(|error| storage_error(game_root, "resolve", error))?;
    let canonical_root = fs::canonicalize(&game_root)
        .map_err(|error| storage_error(&game_root, "resolve", error))?;
    let version_dir = local_version_dir(&game_root, folder).map_err(|error| {
        invalid_argument(format!("cannot use local version {folder:?}: {error}"))
    })?;
    let versions_dir = game_root.join("versions");
    let canonical_versions = fs::canonicalize(&versions_dir)
        .map_err(|error| storage_error(&versions_dir, "resolve", error))?;
    let canonical_version = fs::canonicalize(&version_dir)
        .map_err(|error| storage_error(&version_dir, "resolve", error))?;
    if canonical_version.parent() != Some(canonical_versions.as_path())
        || !canonical_version.is_dir()
    {
        return Err(invalid_argument(format!(
            "{} must name a version directory in {}",
            version_dir.display(),
            versions_dir.display()
        )));
    }
    let exact_folder = canonical_version
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| invalid_argument("local version directory name is not valid text"))?;
    let id = local_instance_id(&canonical_root, exact_folder);
    Ok((
        StoredLayout {
            game: game_root,
            local_version: Some(exact_folder.to_string()),
            imported_version: None,
        },
        id,
    ))
}

fn local_instance_id(canonical_root: &Path, folder: &str) -> String {
    let identity = canonical_root.join("versions").join(folder);
    format!(
        "local-{}",
        sha1_hex(identity.as_os_str().as_encoded_bytes())
    )
}

pub(crate) fn register_local_version(
    data_dir: &Path,
    layout: StoredLayout,
    id: String,
    components: Vec<InstanceComponent>,
) -> Result<LoadedInstance, CommandError> {
    let folder = layout.local_version.as_ref().expect("local version layout");
    let version_dir = layout.game.join("versions").join(folder);
    if !version_dir.is_dir() {
        return Err(invalid_argument(format!(
            "{} is no longer a version directory",
            version_dir.display()
        )));
    }
    let dir = instances_root(data_dir).join(&id);
    let file = dir.join(INSTANCE_FILE);
    let now = now_unix_ms();
    let _document = crate::version_settings::lock(data_dir, &id)?;
    let document = if file.is_file() {
        let current = load_instance_dir(data_dir, &dir).map_err(|error| {
            invalid_argument(format!("{}: {}", error.path.display(), error.message))
        })?;
        if current.document.components == components {
            return Ok(current);
        }
        let mut document = current.document;
        document.components = components;
        document.updated_unix_ms = now;
        document
    } else {
        StoredInstance {
            pack_memory_mb: None,
            schema_version: INSTANCE_SCHEMA_VERSION,
            id,
            name: layout
                .local_version
                .as_ref()
                .expect("local version layout")
                .clone(),
            source: InstanceSource {
                kind: InstanceSourceKind::Local,
                id: "local-version".to_string(),
                adapter: None,
                note: None,
            },
            components,
            identity: default_identity("Player"),
            settings: VersionSettingsOverrides::default(),
            resolved_isolation: None,
            layout,
            install_revision: 0,
            last_install: None,
            sharing_ticket: None,
            pack_candidate: None,
            created_unix_ms: now,
            updated_unix_ms: now,
        }
    };
    let bytes = serde_json::to_vec_pretty(&document)
        .map_err(|error| storage_error(&file, "encode", error))?;
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))?;
    Ok(LoadedInstance {
        profile: data_dir.into(),
        dir,
        document,
    })
}

pub(crate) fn local_delete_path(instance: &LoadedInstance) -> Result<PathBuf, CommandError> {
    let folder = instance
        .document
        .layout
        .local_version
        .as_deref()
        .ok_or_else(|| invalid_argument("delete target is not an existing local version"))?;
    Ok(instance.version_dir(folder))
}

pub(crate) fn delete_local_version(
    data_dir: &Path,
    id: &str,
    confirmed_path: &Path,
    expected: Option<ylmcl_storage::deployment::Identity>,
) -> Result<(), CommandError> {
    let registry = find(data_dir, id)?;
    let instance = registry.find(id).expect("instance found in registry");
    let version_dir = local_delete_path(instance)?;
    if version_dir != confirmed_path {
        return Err(invalid_argument(
            "the confirmed version directory has changed",
        ));
    }
    let parent = instances_root(data_dir);
    let expected_registration = fs::canonicalize(&parent)
        .map_err(|error| storage_error(&parent, "resolve", error))?
        .join(id);
    let registration = fs::canonicalize(&instance.dir)
        .map_err(|error| storage_error(&instance.dir, "resolve", error))?;
    if registration != expected_registration {
        return Err(invalid_argument(
            "the local registration is outside its expected directory",
        ));
    }
    // Registration-only never enters the recursive delete path, even if
    // another program puts a directory back at this name.
    if let Some(expected) = expected {
        let target = fs::canonicalize(&version_dir)
            .map_err(|error| storage_error(&version_dir, "resolve", error))?;
        let game_root = instance.game_dir();
        let root = fs::canonicalize(&game_root)
            .map_err(|error| storage_error(&game_root, "resolve", error))?;
        let folder = instance
            .document
            .layout
            .local_version
            .as_deref()
            .expect("local version");
        let pool = target.parent().ok_or_else(|| {
            invalid_argument("the version directory no longer belongs to this game root")
        })?;
        if pool.parent() != Some(root.as_path())
            || !pool
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("versions"))
            || target.file_name() != Some(std::ffi::OsStr::new(folder))
            || local_instance_id(&root, folder) != id
        {
            return Err(invalid_argument(
                "the version directory no longer belongs to this game root",
            ));
        }
        ensure_no_local_version_references(pool, folder)?;
        if ylmcl_storage::directory_identity(&target)
            .map_err(|error| storage_error(&target, "inspect", error))?
            != Some(expected)
        {
            return Err(invalid_argument("版本目录已经变化，请重新检查删除范围。"));
        }
        fs::remove_dir_all(&target).map_err(|error| storage_error(&target, "delete", error))?;
    }
    if registry.selected_instance_id.as_deref() == Some(id) {
        update_launcher_document(data_dir, |state| {
            if state.selected_instance_id.as_deref() == Some(id) {
                state.selected_instance_id = None;
            }
        })?;
    }
    fs::remove_dir_all(&registration).map_err(|error| storage_error(&registration, "delete", error))
}

/// A managed instance owns its whole registration directory. Leave the game
/// lease in place until the manifest and all game content have been removed.
pub(crate) fn remove_managed_version_contents(
    instance: &LoadedInstance,
    confirmed: &Path,
    lock: &Path,
) -> Result<(), CommandError> {
    let root =
        crate::storage_center::roots(instance.data_dir(), crate::storage_center::Area::Instances)?
            .into_iter()
            .find(|r| r.join(instance.id()) == instance.dir)
            .ok_or_else(|| invalid_argument("实例目录不再属于当前资料区"))?;
    let registration = instance
        .dir
        .canonicalize()
        .map_err(|error| storage_error(&instance.dir, "resolve", error))?;
    let expected = root
        .canonicalize()
        .map_err(|error| storage_error(&root, "resolve", error))?
        .join(instance.id());
    let game = instance.game_dir();
    let expected_game = registration.join("game");
    if instance.is_local()
        || confirmed != instance.dir
        || registration != expected
        || game
            .canonicalize()
            .map_err(|error| storage_error(&game, "resolve", error))?
            != expected_game
    {
        return Err(invalid_argument(
            "the confirmed managed instance directory has changed",
        ));
    }
    fn remove_children_except(dir: &Path, keep: &[&Path]) -> Result<(), CommandError> {
        for entry in fs::read_dir(dir).map_err(|error| storage_error(dir, "read", error))? {
            let entry = entry.map_err(|error| storage_error(dir, "read", error))?;
            let path = entry.path();
            if keep.contains(&path.as_path()) {
                continue;
            }
            let result = if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            result.map_err(|error| storage_error(&path, "delete", error))?;
        }
        Ok(())
    }
    let manifest = registration.join(INSTANCE_FILE);
    remove_children_except(&expected_game, &[lock])?;
    remove_children_except(&registration, &[&expected_game, &manifest])?;
    update_launcher_document(instance.data_dir(), |state| {
        if state.selected_instance_id.as_deref() == Some(instance.id()) {
            state.selected_instance_id = None;
        }
    })?;
    fs::remove_file(&manifest).map_err(|error| storage_error(&manifest, "delete", error))
}

/// A late player file, alternate layout, changed identity or pending recovery
/// vetoes removal. No recursive deletion of a visible game, even after checking.
pub(crate) fn discard_empty_creation(
    instance: &LoadedInstance,
    manifest: &str,
    identity: ylmcl_storage::deployment::Identity,
) -> Result<bool, CommandError> {
    let dir = &instance.dir;
    let game = instance.game_dir();
    let state = game.join(".ylmcl");
    let runtime = game.join(".ylmcl-runtime.lock");
    let install = state.join("install.lock");
    let file = instance.instance_file();
    let fail = |e| storage_error(dir, "clean cancelled install", e);
    if instance.is_local()
        || instance.document.install_revision != 0
        || game != dir.join("game")
        || ylmcl_storage::directory_identity(dir).map_err(fail)? != Some(identity)
        || ylmcl_storage::sha1_hex(&fs::read(&file).map_err(fail)?) != manifest
    {
        return Ok(false);
    }
    for (folder, allowed) in [
        (dir.as_path(), vec![&game, &file]),
        (game.as_path(), vec![&runtime, &state]),
        (state.as_path(), vec![&install]),
    ] {
        if !folder.try_exists().map_err(fail)? {
            continue;
        }
        let meta = fs::symlink_metadata(folder).map_err(fail)?;
        if !meta.is_dir() || meta.is_symlink() {
            return Ok(false);
        }
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
            return Ok(false);
        }
        for child in fs::read_dir(folder).map_err(fail)? {
            let path = child.map_err(fail)?.path();
            if !allowed.contains(&&path) {
                return Ok(false);
            }
            if path != game && path != state {
                let m = fs::symlink_metadata(&path).map_err(fail)?;
                if !m.is_file() || (path != file && m.len() != 0) {
                    return Ok(false);
                }
            }
        }
    }
    if install.try_exists().map_err(fail)? {
        fs::remove_file(&install).map_err(fail)?;
    }
    if state.try_exists().map_err(fail)? {
        fs::remove_dir(&state).map_err(fail)?;
    }
    update_launcher_document(instance.data_dir(), |s| {
        if s.selected_instance_id.as_deref() == Some(instance.id()) {
            s.selected_instance_id = None;
        }
    })?;
    if ylmcl_storage::sha1_hex(&fs::read(&file).map_err(fail)?) != manifest {
        return Ok(false);
    }
    fs::remove_file(file).map_err(fail)?;
    Ok(true)
}

pub(crate) fn finish_managed_version_delete(
    lock: &Path,
    instance_dir: &Path,
) -> Result<(), CommandError> {
    fs::remove_file(lock).map_err(|error| storage_error(lock, "delete", error))?;
    let game = lock.parent().expect("game lock belongs to a directory");
    fs::remove_dir(game).map_err(|error| storage_error(game, "delete", error))?;
    fs::remove_dir(instance_dir).map_err(|error| storage_error(instance_dir, "delete", error))
}

fn ensure_no_local_version_references(pool: &Path, folder: &str) -> Result<(), CommandError> {
    let entries = fs::read_dir(pool).map_err(|error| storage_error(pool, "read", error))?;
    for entry in entries {
        let entry = entry.map_err(|error| storage_error(pool, "read", error))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name == folder || !entry.path().is_dir() {
            continue;
        }
        let manifest = entry.path().join(format!("{name}.json"));
        let bytes = match fs::read(&manifest) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(storage_error(&manifest, "read", error)),
        };
        let Ok(json) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        for key in ["inheritsFrom", "jar"] {
            if json
                .get(key)
                .and_then(Value::as_str)
                .is_some_and(|reference| {
                    if cfg!(windows) {
                        reference.eq_ignore_ascii_case(folder)
                    } else {
                        reference == folder
                    }
                })
            {
                return Err(invalid_argument(format!(
                    "cannot delete {folder:?}: {name:?} references it through {key}"
                )));
            }
        }
    }
    Ok(())
}

// ARCH-BOUNDARY: one current persisted shape. Reads have no repair/migration side effects.
pub(crate) fn load_instance_dir(
    data_dir: &Path,
    dir: &Path,
) -> Result<LoadedInstance, InstanceIssue> {
    let file = dir.join(INSTANCE_FILE);
    let bytes =
        fs::read(&file).map_err(|error| issue(&file, format!("cannot read instance: {error}")))?;
    let document: StoredInstance = serde_json::from_slice(&bytes).map_err(|error| {
        issue(
            &file,
            format!("invalid instance document ({error}); left unchanged"),
        )
    })?;
    if document.schema_version != INSTANCE_SCHEMA_VERSION {
        return Err(issue(
            &file,
            format!(
                "instance document uses unknown schema_version {}; left unchanged",
                document.schema_version
            ),
        ));
    }
    if !valid_instance_id(&document.id) {
        return Err(issue(&file, "instance id is not a safe directory name"));
    }
    validate_layout(&document.layout).map_err(|message| issue(&file, message))?;
    Ok(LoadedInstance {
        profile: data_dir.into(),
        dir: dir.to_path_buf(),
        document,
    })
}

fn registry_with_selection(data_dir: &Path) -> Registry {
    let mut registry = Registry::default();
    match load_launcher_state(data_dir) {
        Ok(state) => registry.selected_instance_id = state.selected_instance_id,
        Err(error) => registry.issues.push(issue(
            launcher_file(data_dir),
            format!("launcher selection could not be read: {}", error.message),
        )),
    }
    registry
}

pub(crate) fn load_registry(data_dir: &Path) -> Result<Registry, CommandError> {
    let root = instances_root(data_dir);
    let mut registry = registry_with_selection(data_dir);
    let mut dirs = Vec::new();
    let folders = crate::storage_center::roots_with_status(
        data_dir,
        crate::storage_center::Area::Instances,
        |area, path| {
            registry.storage_attention.get_or_insert(area);
            let hint = if area == crate::storage_center::Area::Trials {
                "诊断试跑位置已离线或被替换。这里的试跑副本暂不可用，其他位置的游戏不受此项影响。"
                    .to_owned()
            } else {
                format!(
                    "部分{}位置已离线或被替换。请连接原磁盘后再核对。",
                    area.label()
                )
            };
            registry.issues.push(issue(path, hint))
        },
    )
    .unwrap_or_else(|e| {
        registry
            .issues
            .push(issue(data_dir.join("storage-locations.json"), e.message));
        vec![root.clone()]
    });
    for folder in folders {
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(storage_error(&folder, "read instances", error)),
        };
        let start = dirs.len();
        dirs.extend(
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_dir()),
        );
        // Cross-root precedence must match storage_center::instance_dir.
        // A global path sort can show a different copy than load(id) opens.
        dirs[start..].sort();
    }
    let mut by_id = HashMap::<String, usize>::new();
    for dir in dirs {
        match load_instance_dir(data_dir, &dir) {
            Ok(mut instance) => {
                match pack_candidate::visible(&instance) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(error) => {
                        registry
                            .issues
                            .push(issue(instance.instance_file(), error.message));
                        continue;
                    }
                }
                if let Some(&index) = by_id.get(instance.id()) {
                    // As in load(), an exact registration precedes a moved one.
                    let exact = |row: &LoadedInstance| {
                        row.dir.file_name() == Some(std::ffi::OsStr::new(row.id()))
                    };
                    if exact(&instance) && !exact(&registry.instances[index]) {
                        std::mem::swap(&mut registry.instances[index], &mut instance);
                    }
                    registry.issues.push(issue(
                        instance.instance_file(),
                        format!(
                            "实例编号 {} 重复，未载入 {}，请核对保留的副本。",
                            instance.id(),
                            instance.dir.display()
                        ),
                    ));
                } else {
                    by_id.insert(instance.id().to_string(), registry.instances.len());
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
    let document: LauncherDocument = serde_json::from_slice(&bytes).map_err(|error| {
        invalid_argument(format!(
            "launcher state {} has an invalid shape ({error}); left unchanged",
            file.display()
        ))
    })?;
    if document.schema_version != LAUNCHER_SCHEMA_VERSION {
        return Err(invalid_argument(format!(
            "launcher state {} uses unsupported schema_version {}; left unchanged",
            file.display(),
            document.schema_version,
        )));
    }
    document.settings.validate()?;
    document.launch_defaults.validate()?;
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
            .map(|document| document.settings)
            .unwrap_or_default(),
    })
}

/// Read-modify-write the launcher document, preserving additive fields and the
/// selection. An unsupported schema is rejected before this runs.
fn update_launcher_document(
    data_dir: &Path,
    update: impl FnOnce(&mut LauncherDocument),
) -> Result<(), CommandError> {
    try_update_launcher_document(data_dir, |doc| {
        update(doc);
        Ok(())
    })
}

fn try_update_launcher_document(
    data_dir: &Path,
    update: impl FnOnce(&mut LauncherDocument) -> Result<(), CommandError>,
) -> Result<(), CommandError> {
    let lock = data_dir.join("launcher.lock");
    let _lease = FileLease::try_acquire(&lock, false)
        .map_err(|error| storage_error(&lock, "lock", error))?
        .ok_or_else(|| {
            invalid_argument("launcher settings are being updated; retry the operation")
        })?;
    let file = launcher_file(data_dir);
    let mut document = read_launcher_document(data_dir)?.unwrap_or(LauncherDocument {
        schema_version: LAUNCHER_SCHEMA_VERSION,
        selected_instance_id: None,
        isolation_policy: IsolationPolicy::default(),
        settings: LauncherSettings::default(),
        launch_defaults: Default::default(),
    });
    update(&mut document)?;
    let bytes = serde_json::to_vec_pretty(&document).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode launcher state: {error}"),
        )
    })?;
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))
}

// First registration is a fallback for a profile without a choice. Preserve
// a successful launch that completed between creation and acquiring the lease.
fn initialize_selection(data_dir: &Path, id: &str) {
    if load_launcher_state(data_dir).is_ok_and(|state| state.selected_instance_id.is_none()) {
        let _ = update_launcher_document(data_dir, |state| {
            if state.selected_instance_id.is_none() {
                state.selected_instance_id = Some(id.to_owned());
            }
        });
    }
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
    create_inner(data_dir, request, None)
}

fn create_inner(
    data_dir: &Path,
    request: CreateInstanceRequest,
    candidate: Option<(&str, &str, &crate::storage_center::Location)>,
) -> Result<LoadedInstance, CommandError> {
    let name = request.name.trim();
    if name.is_empty() {
        return Err(invalid_argument("instance name must not be empty"));
    }
    let version = request.version.trim();
    if version.is_empty() {
        return Err(invalid_argument("instance version must not be empty"));
    }
    crate::launch_settings::validate_fixed_setting(
        request
            .memory_mb
            .map(|megabytes| MemorySetting::Fixed { megabytes }),
    )?;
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
    let root = if let Some((_, _, binding)) = candidate {
        binding.pack_root(data_dir)?.to_owned()
    } else {
        let root = crate::storage_center::active(data_dir, crate::storage_center::Area::Instances)?;
        fs::create_dir_all(&root).map_err(|error| storage_error(&root, "create", error))?;
        root
    };
    // A candidate's minimal document must appear all at once, already private
    // and owned by its durable task. No extracted payload goes into this tempdir.
    let draft = candidate
        .map(|_| {
            tempfile::Builder::new()
                .prefix(".pack-draft-")
                .tempdir_in(root.parent().unwrap_or(data_dir))
        })
        .transpose()
        .map_err(|error| storage_error(data_dir, "stage pack candidate", error))?;
    // Reserve ordinary directories with create-dir, not create-dir-all: two launchers
    // racing on the same generated id must not write one document into the
    // other's instance.
    let dir = if let Some(draft) = &draft {
        draft.path().to_owned()
    } else {
        loop {
            let candidate = root.join(new_instance_id(&root));
            match fs::create_dir(&candidate) {
                Ok(()) => break candidate,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(storage_error(&candidate, "create", error)),
            }
        }
    };
    let id = candidate
        .map(|(id, _, _)| id)
        .unwrap_or_else(|| {
            dir.file_name()
                .and_then(|name| name.to_str())
                .expect("the generated id is valid UTF-8")
        })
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
        pack_memory_mb: None,
        sharing_ticket: crate::managed_sharing::automatic::creation_ticket(data_dir, &id),
        schema_version: INSTANCE_SCHEMA_VERSION,
        id,
        name: name.to_string(),
        source,
        components: all_components,
        identity: default_identity(&player_name),
        settings: VersionSettingsOverrides {
            java: request
                .java
                .map_or(JavaSelection::Auto, |path| JavaSelection::Path {
                    path: absolute_or_original(path),
                }),
            memory: request
                .memory_mb
                .map(|megabytes| MemorySetting::Fixed { megabytes }),
            ..Default::default()
        },
        resolved_isolation: None,
        layout: StoredLayout::default(),
        install_revision: 0,
        last_install: None,
        pack_candidate: candidate
            .map(|(_, task, _)| pack_candidate::State::Preparing { task: task.into() }),
        created_unix_ms: now,
        updated_unix_ms: now,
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
    if let Some((_, _, binding)) = candidate {
        let reserved = binding.pack_root(data_dir)?.join(&document.id);
        match fs::symlink_metadata(&reserved) {
            Ok(_) => return Err(invalid_argument("候选实例目录已存在，不覆盖。")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(storage_error(&reserved, "inspect candidate", e)),
        }
        fs::rename(&dir, &reserved)
            .map_err(|e| storage_error(&reserved, "publish private candidate", e))?;
        return Ok(LoadedInstance {
            profile: data_dir.into(),
            dir: reserved,
            document,
        });
    }

    initialize_selection(data_dir, &document.id);

    Ok(LoadedInstance {
        profile: data_dir.into(),
        dir,
        document,
    })
}

pub(crate) fn load(data_dir: &Path, id: &str) -> Result<LoadedInstance, CommandError> {
    if !valid_instance_id(id) {
        return Err(invalid_argument(format!("invalid instance id: {id}")));
    }
    let expected = crate::storage_center::instance_dir(data_dir, id);
    if let Ok(instance) = load_instance_dir(data_dir, &expected) {
        if instance.id() == id {
            return if pack_candidate::visible(&instance)? {
                Ok(instance)
            } else {
                Err(invalid_argument("整合包候选尚未发布，请从下载任务继续。"))
            };
        }
    }
    // A player can move a directory inside the registry without changing its
    // identity. Resolve this exceptional case and report damaged documents.
    let registry = load_registry(data_dir)?;
    if let Some(instance) = registry.find(id) {
        return Ok(instance.clone());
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

pub(crate) fn find(data_dir: &Path, id: &str) -> Result<Registry, CommandError> {
    let instance = load(data_dir, id)?;
    let mut registry = registry_with_selection(data_dir);
    registry.instances.push(instance);
    Ok(registry)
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
    let _document = crate::version_settings::lock(data_dir, &request.instance_id)?;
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
        profile: loaded.profile.clone(),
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

pub(crate) fn save_isolation_policy(
    data: &Path,
    policy: IsolationPolicy,
    expected: IsolationPolicy,
) -> Result<(), CommandError> {
    try_update_launcher_document(data, |d| {
        if d.isolation_policy != expected {
            return Err(invalid_argument("隔离策略已在别处改变，请重新读取。"));
        }
        d.isolation_policy = policy;
        Ok(())
    })
}

/// Validate and replace the launcher preferences in one write.
pub(crate) fn set_launcher_settings(
    data_dir: &Path,
    request: SetLauncherSettingsRequest,
    expected: Option<&LauncherSettings>,
) -> Result<LauncherStateDto, CommandError> {
    request.settings.validate()?;
    try_update_launcher_document(data_dir, |document| {
        if expected.is_some_and(|v| *v != document.settings) {
            return Err(invalid_argument("下载偏好已在别处改变，请重新读取。"));
        }
        document.settings = request.settings;
        Ok(())
    })?;
    load_launcher_state(data_dir)
}

pub(crate) fn launch_preferences(
    data: &Path,
) -> Result<(ylmcl_contract::LaunchDefaults, IsolationPolicy), CommandError> {
    Ok(read_launcher_document(data)?
        .map(|d| (d.launch_defaults, d.isolation_policy))
        .unwrap_or_default())
}

pub(crate) fn launch_defaults(data: &Path) -> Result<ylmcl_contract::LaunchDefaults, CommandError> {
    launch_preferences(data).map(|pair| pair.0)
}

impl LauncherDocument {
    fn portable(&self) -> ylmcl_contract::PortableSettings {
        ylmcl_contract::PortableSettings {
            jvm_policy: Some(self.launch_defaults.jvm_policy),
            transfers: self.settings.clone(),
            isolation: self.isolation_policy,
            memory: self.launch_defaults.memory,
            window: self.launch_defaults.window,
            window_title: self.launch_defaults.window_title.clone(),
            gc: self.launch_defaults.gc,
        }
    }
}
pub(crate) fn portable(data: &Path) -> Result<ylmcl_contract::PortableSettings, CommandError> {
    Ok(read_launcher_document(data)?
        .map(|d| d.portable())
        .unwrap_or_default())
}
pub(crate) fn restore_portable(
    data: &Path,
    v: ylmcl_contract::PortableSettings,
    expected: ylmcl_contract::PortableSettings,
) -> Result<(), CommandError> {
    v.transfers.validate()?;
    crate::launch_settings::validate_fixed_setting(v.memory)?;
    try_update_launcher_document(data, |d| {
        if d.portable() != expected {
            return Err(invalid_argument("本机设置已改变，请重新预览后导入。"));
        }
        for (next, old) in [
            (
                &v.transfers.download.target_dir,
                &d.settings.download.target_dir,
            ),
            (
                &v.transfers.download.cache_dir,
                &d.settings.download.cache_dir,
            ),
        ] {
            if next != old
                && next
                    .as_ref()
                    .is_some_and(|p| !p.is_absolute() || !p.is_dir())
            {
                return Err(invalid_argument("导入目录已失效，请重新预览。"));
            }
        }
        if let Some(policy) = v.jvm_policy {
            d.launch_defaults.jvm_policy = policy;
        }
        d.launch_defaults.memory = v.memory;
        d.launch_defaults.window = v.window;
        d.launch_defaults.gc = v.gc;
        d.launch_defaults.window_title = v.window_title;
        d.launch_defaults.validate()?;
        d.settings = v.transfers;
        d.isolation_policy = v.isolation;
        Ok(())
    })
}

pub(crate) fn save_launch_defaults(
    data: &Path,
    defaults: ylmcl_contract::LaunchDefaults,
    expected: ylmcl_contract::LaunchDefaults,
) -> Result<(), CommandError> {
    defaults.validate()?;
    crate::launch_settings::validate_fixed_setting(defaults.memory)?;
    try_update_launcher_document(data, |d| {
        if d.launch_defaults != expected {
            return Err(invalid_argument(
                "启动默认值已在其他窗口更改，请重新读取后再保存。",
            ));
        }
        d.launch_defaults = defaults;
        Ok(())
    })
}

pub(crate) fn write_document(instance: &mut LoadedInstance) -> Result<(), CommandError> {
    instance.document.updated_unix_ms = now_unix_ms();
    let file = instance.instance_file();
    let bytes = serde_json::to_vec_pretty(&instance.document)
        .map_err(|error| storage_error(&file, "encode instance", error))?;
    write_atomic_blocking(&file, &bytes)
        .map_err(|error| storage_error(&file, "write instance", error))
}

pub(crate) fn edited_identity(name: &str) -> Result<OfflineIdentity, CommandError> {
    let player = name.trim();
    if player.is_empty() || player.chars().any(char::is_control) {
        return Err(invalid_argument("离线玩家名不能为空或包含控制字符。"));
    }
    Ok(default_identity(player))
}

pub(crate) fn update_config(
    data_dir: &Path,
    request: ylmcl_contract::UpdateInstanceConfigRequest,
) -> Result<InstanceSummary, CommandError> {
    let identity = edited_identity(&request.player_name)?;
    let _document = crate::version_settings::lock(data_dir, &request.instance_id)?;
    let registry = find(data_dir, &request.instance_id)?;
    let loaded = registry
        .find(&request.instance_id)
        .ok_or_else(|| invalid_argument("instance disappeared; refresh and retry"))?
        .clone();
    let mut document = loaded.document.clone();
    document.identity = identity;
    document.updated_unix_ms = now_unix_ms();
    let bytes = serde_json::to_vec_pretty(&document)
        .map_err(|error| invalid_argument(error.to_string()))?;
    let file = loaded.instance_file();
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))?;
    Ok(LoadedInstance {
        profile: loaded.profile.clone(),
        dir: loaded.dir,
        document,
    }
    .summary(registry.selected_instance_id.as_deref() == Some(request.instance_id.as_str())))
}

pub(crate) fn select(
    data_dir: &Path,
    request: SelectInstanceRequest,
) -> Result<LauncherStateDto, CommandError> {
    // Validate the target under the caller's metadata guard. No need to
    // construct a one-item registry and read the selection a second time.
    let target = load(data_dir, &request.instance_id)?;
    write_launcher_selection(data_dir, Some(target.id()))?;
    load_launcher_state(data_dir)
}

/// Set or clear the one loader component. This rewrites the desired
/// composition and its source record; the installed marker is not touched,
/// so the previous revision keeps launching until the next install commits.
pub(crate) fn set_loader(
    data_dir: &Path,
    request: SetInstanceLoaderRequest,
) -> Result<InstanceSummary, CommandError> {
    let _document = crate::version_settings::lock(data_dir, &request.instance_id)?;
    let registry = find(data_dir, &request.instance_id)?;
    let loaded = registry
        .find(&request.instance_id)
        .ok_or_else(|| invalid_argument(format!("unknown instance: {}", request.instance_id)))?;
    if loaded.preserves_existing_layout() {
        return Err(invalid_argument(
            "此客户端的加载器由现有版本文件决定；更换加载器请新建实例，保留原客户端的启动配置。",
        ));
    }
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
        profile: loaded.profile.clone(),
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

pub(crate) fn launcher_state(data_dir: &Path) -> Result<LauncherStateDto, CommandError> {
    load_launcher_state(data_dir)
}

/// The persisted M5 settings, read once when a job starts. A later settings
/// change therefore affects the next job, never one already running.
pub(crate) fn launcher_settings(data_dir: &Path) -> Result<LauncherSettings, CommandError> {
    Ok(load_launcher_state(data_dir)?.settings)
}

pub(crate) fn launcher_preferences(
    data_dir: &Path,
) -> Result<(LauncherSettings, IsolationPolicy), CommandError> {
    let state = load_launcher_state(data_dir)?;
    Ok((state.settings, state.isolation_policy))
}

pub(crate) fn pin_imported_client(
    instance: &mut LoadedInstance,
    version: &str,
) -> Result<(), CommandError> {
    let classified = crate::version_pools::classify_pool_detailed(
        &instance.game_dir(),
        ylmcl_contract::VersionPoolKind::Managed,
        instance.id().into(),
        instance.document.name.clone(),
        None,
    )
    .map_err(|issue| invalid_argument(issue.message))?;
    let components = classified
        .components
        .get(version)
        .filter(|components| !components.is_empty())
        .ok_or_else(|| invalid_argument("完整客户端的版本关系无法解析。"))?;
    instance.document.components = components.clone();
    instance.document.layout.imported_version = Some(version.into());
    instance.document.resolved_isolation = Some(
        detected_writable_game_dir(&instance.game_dir(), &instance.version_dir(version))
            != instance.game_dir(),
    );
    Ok(())
}

pub(crate) async fn reconcile_install(instance: &mut LoadedInstance) -> Result<(), CommandError> {
    if instance.preserves_existing_layout() {
        return Ok(());
    }
    let root = instance.game_dir();
    if !root
        .join(".ylmcl")
        .try_exists()
        .map_err(|e| storage_error(&root, "inspect", e))?
    {
        return Ok(());
    }
    let publication = ylmcl_orchestrator::lock_client_root(&root)
        .await
        .map_err(crate::install_events::install_error)?;
    let Some(head) = publication
        .head(instance.id())
        .map_err(crate::install_events::install_error)?
    else {
        return Ok(());
    };
    if instance
        .document
        .last_install
        .as_ref()
        .is_some_and(|last| last.transaction_id == head.publication)
    {
        return Ok(());
    }
    let _lease = crate::version_settings::lock(instance.data_dir(), instance.id())?;
    let mut fresh = load(instance.data_dir(), instance.id())?;
    if fresh.last_publication() == Some(&head.publication) {
        *instance = fresh;
        return Ok(());
    }
    if fresh.last_publication() != head.registry_baseline.as_deref()
        && fresh.last_publication() != head.previous.as_deref()
    {
        return Err(invalid_argument(
            "实例登记与游戏目录记录的发布编号不一致，请核对文件。",
        ));
    }
    fresh.document.install_revision = head.number;
    fresh.document.resolved_isolation = Some(head.isolated);
    fresh.document.updated_unix_ms = now_unix_ms();
    fresh.document.last_install = Some(LastInstall {
        transaction_id: head.publication.clone(),
        marker: root.join(&head.marker).to_string_lossy().into_owned(),
        files_installed: head.written,
        files_skipped: head.reused,
        bytes_downloaded: head.network_bytes,
        installed_unix_ms: head.unix_ms,
    });
    write_document(&mut fresh)?;
    *instance = fresh;
    Ok(())
}

pub(crate) async fn record_install(
    instance: &LoadedInstance,
    outcome: &InstallOutcome,
    isolated: bool,
) -> Result<(), CommandError> {
    if instance.is_local() {
        // Repair leaves the registered layout and the player's version metadata in place.
        return Ok(());
    }
    // Configuration edits and install receipts replace the same document.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(1);
    let _document = loop {
        match crate::version_settings::lock(instance.data_dir(), instance.id()) {
            Ok(lease) => break lease,
            Err(error) if tokio::time::Instant::now() >= deadline => return Err(error),
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
        }
    };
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
    if document
        .last_install
        .as_ref()
        .is_some_and(|last| last.transaction_id == outcome.transaction_id)
    {
        return Ok(());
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
    document.resolved_isolation = Some(isolated);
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
    use ylmcl_contract::{InstanceSourceKind, SetInstanceIsolationRequest};

    fn set_isolation(
        data: &Path,
        request: SetInstanceIsolationRequest,
    ) -> Result<InstanceSummary, CommandError> {
        crate::AppService::new(crate::AppConfig {
            data_dir: Some(data.to_owned()),
            ..Default::default()
        })?
        .set_instance_isolation(request)
    }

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
            response.issues[0].message.contains("left unchanged"),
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
    fn listing_omits_an_unreadable_selection_until_the_record_can_be_read() {
        let data = data_dir("unreadable-selection");
        let first = create(data.path(), create_request("Selected", "1.20.1")).unwrap();
        let second = create(data.path(), create_request("Readable", "1.21.1")).unwrap();
        let file = first.instance_file();
        let original = fs::read(&file).unwrap();
        let mut bad_document: Value = serde_json::from_slice(&original).unwrap();
        bad_document.as_object_mut().unwrap().remove("settings");
        let bad_bytes = serde_json::to_vec(&bad_document).unwrap();
        fs::write(&file, &bad_bytes).unwrap();

        let response = list(data.path()).unwrap();
        assert_eq!(response.instances.len(), 1);
        assert_eq!(response.instances[0].id, second.id());
        assert!(!response.instances[0].selected);
        assert_eq!(response.issues.len(), 1);
        assert_eq!(response.issues[0].path, file);
        assert!(response.selected_instance_id.is_none());
        assert_eq!(
            launcher_state(data.path())
                .unwrap()
                .selected_instance_id
                .as_deref(),
            Some(first.id())
        );
        assert_eq!(fs::read(&file).unwrap(), bad_bytes);

        fs::write(file, original).unwrap();
        let recovered = list(data.path()).unwrap();
        assert!(recovered.issues.is_empty());
        assert_eq!(recovered.selected_instance_id.as_deref(), Some(first.id()));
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

        // Every registry read uses the current directory; no hidden repair pass.
        let registry = find(data.path(), &id).unwrap();
        assert_eq!(registry.find(&id).unwrap().dir, wrong);
        assert!(wrong.join(INSTANCE_FILE).is_file());
        assert!(!expected.exists());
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
        assert!(error.message.contains("left unchanged"), "{error}");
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
        let reloaded = find(data.path(), created.id()).unwrap();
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
        let reloaded = find(data.path(), created.id()).unwrap();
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
    fn an_incomplete_launcher_document_is_rejected_without_rewriting_it() {
        let data = data_dir("incomplete-launcher");
        let file = launcher_file(data.path());
        let bytes = br#"{"schema_version":1,"selected_instance_id":"example"}"#;
        std::fs::write(&file, bytes).unwrap();
        assert!(launcher_state(data.path()).is_err());
        assert!(write_launcher_policy(data.path(), IsolationPolicy::All).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }

    #[test]
    fn settings_persist_without_losing_selection_or_isolation_policy() {
        use ylmcl_contract::{
            ConcurrencyLimit, DownloadSettings, LauncherSettings, SourcePreference, SourceSettings,
            SpeedLimit,
        };

        let data = data_dir("m5-settings-round-trip");
        std::fs::write(
            launcher_file(data.path()),
            serde_json::to_vec_pretty(&json!({
                "schema_version": 1,
                "selected_instance_id": "inst-1",
                "isolation_policy": "mod_capable",
                "settings": LauncherSettings::default()
            }))
            .unwrap(),
        )
        .unwrap();

        let settings = LauncherSettings {
            sources: SourceSettings {
                file_downloads: SourcePreference::MirrorFirst,
                version_list: SourcePreference::OfficialOnly,
            },
            download: DownloadSettings {
                concurrency: ConcurrencyLimit::Fixed { level: 64 },
                speed_limit: SpeedLimit::BytesPerSecond {
                    bytes_per_second: 4 * 1024 * 1024,
                },
                target_dir: Some(PathBuf::from("<workspace>/downloads")),
                cache_dir: None,
            },
        };
        let state = set_launcher_settings(
            data.path(),
            SetLauncherSettingsRequest {
                settings: settings.clone(),
            },
            None,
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
                "isolation_policy": "off",
                "settings": LauncherSettings::default()
            }))
            .unwrap(),
        )
        .unwrap();
        let before = std::fs::read(&file).unwrap();

        let mut settings = LauncherSettings::default();
        settings.download.concurrency = ylmcl_contract::ConcurrencyLimit::Fixed { level: 300 };
        let error =
            set_launcher_settings(data.path(), SetLauncherSettingsRequest { settings }, None)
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
