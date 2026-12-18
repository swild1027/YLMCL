//! Local version pools, on-disk discovery and per-version settings.
//!
//! App owns discovery, registration, and the settings stored with each instance.
//! The launch chain resolves effective settings.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::CommandError;

/// One pool is either a game root this launcher manages (its own instance game
/// directory) or an external root registered in place during discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionPoolKind {
    Managed,
    Discovered,
}

impl VersionPoolKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Managed => "managed",
            Self::Discovered => "discovered",
        }
    }
}

/// A stable pool identity plus the real root it points at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionPoolSummary {
    /// Opaque key: the managed instance id, or a path-derived id for an
    /// external root. The shell never builds paths from it.
    pub pool_id: String,
    pub kind: VersionPoolKind,
    /// The actual game root (the directory that contains `versions/`).
    pub root: PathBuf,
    pub name: String,
    pub version_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_scan_unix_ms: Option<u64>,
}

/// The three collapsible groups: a real mod-capable loader, plain vanilla, and
/// a version whose document cannot be used as-is. Category is a disk fact; it
/// never claims the version is installed or playable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionCategory {
    ModCapable,
    Vanilla,
    Broken,
}

impl VersionCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ModCapable => "mod_capable",
            Self::Vanilla => "vanilla",
            Self::Broken => "broken",
        }
    }
}

/// A concrete reason a row is broken or cannot be used as vanilla. Codes are
/// stable; the message carries the human explanation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionIssueCode {
    /// The `<id>.json` file could not be read.
    UnreadableVersionJson,
    /// The file is not valid JSON or not an object.
    InvalidVersionJson,
    /// The document's `id` disagrees with its directory name.
    IdMismatch,
    /// `inheritsFrom` names a parent that is not in this root.
    MissingParent,
    /// No client jar exists here or in the inherited chain.
    MissingClientJar,
    /// This build has no launch/install path for the detected loader.
    UnsupportedLoader,
    /// The discovered row could not be registered as a stable instance.
    RegistrationFailed,
}

impl VersionIssueCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnreadableVersionJson => "unreadable_version_json",
            Self::InvalidVersionJson => "invalid_version_json",
            Self::IdMismatch => "id_mismatch",
            Self::MissingParent => "missing_parent",
            Self::MissingClientJar => "missing_client_jar",
            Self::UnsupportedLoader => "unsupported_loader",
            Self::RegistrationFailed => "registration_failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionIssue {
    pub code: VersionIssueCode,
    pub message: String,
}

/// Where a row's cover comes from. React maps the built-in image for
/// `broken`/`vanilla`/`loader_default`; Rust only names the source and, for a
/// player image, the real file path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionCoverKind {
    /// Red stone block: the version document cannot be used as-is.
    Broken,
    /// A player-chosen image next to the version (`<version_dir>/.ylmcl/cover.*`).
    PlayerImage,
    /// An image selected in this launcher's version settings.
    CustomImage,
    /// Loader default picture; the row's `loader` string selects it.
    LoaderDefault,
    /// Vanilla crafting-table picture.
    Vanilla,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionCover {
    pub kind: VersionCoverKind,
    /// Present for image covers; a real file authorized for the version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_path: Option<PathBuf>,
    /// Exact source for presentation when no image was retained. Never inferred from a title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<crate::PlatformPackOrigin>,
}

impl VersionCover {
    pub fn for_kind(kind: VersionCoverKind) -> Self {
        Self {
            kind,
            image_path: None,
            platform: None,
        }
    }
}

/// One version row. Identity is the directory name inside the pool; the
/// optional `instance_id` is filled only after the launcher assigns a stable
/// identity to an external version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalVersionEntry {
    pub version_id: String,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favorite: bool,
    pub version_dir: PathBuf,
    /// The stable identity assigned by `register_local_version`, once registered.
    /// A discovered row exists before registration and may briefly lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    /// The cover source Rust observed; the shell never reconstructs priority.
    pub cover: VersionCover,
    /// The base game version after walking `inheritsFrom`, when resolvable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minecraft_version: Option<String>,
    /// The source document's `type` (release/snapshot/old_beta/old_alpha/...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_type: Option<String>,
    /// Detected loader: `standard`, `fabric`, `forge`, `neoforge` or `quilt`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader_version: Option<String>,
    pub category: VersionCategory,
    pub json_valid: bool,
    /// A client jar exists in this directory or in the inherited chain.
    pub client_jar_present: bool,
    /// This build has an install/launch path for the detected composition.
    pub supported: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<VersionIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionPoolSnapshot {
    pub pool: VersionPoolSummary,
    pub versions: Vec<LocalVersionEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionPoolIssue {
    pub path: PathBuf,
    pub message: String,
}

/// A player-initiated, read-only search. The older StartVersionScanRequest
/// remains the refresh/registration API for existing integrations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum GameSearchRequest {
    Common,
    Disks { roots: Vec<PathBuf> },
    Folder { root: PathBuf },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameLayout {
    /// A local versions/<id>/<id>.json tree. Only this can be sent to add_version_root.
    Versions,
    Prism,
    CurseForge,
    AtLauncher,
    Modrinth,
    /// The version store is a link or placeholder. Its target was not read.
    IndirectVersions,
    /// Game content alone cannot establish a release, loader or launch plan.
    GameData,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameLocation {
    pub root: PathBuf,
    pub layout: GameLayout,
    pub name: Option<String>,
    pub minecraft: Option<String>,
    /// Recognizable version descriptors, independent of launch readiness.
    pub versions: usize,
    pub review: bool,
}

/// Additional evidence for native discovery. No session or persisted index.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameSearchReport {
    pub request: Option<GameSearchRequest>,
    pub locations: Vec<GameLocation>,
    pub unreadable: u64,
    pub links_skipped: u64,
    pub pruned: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameSearchStatus {
    pub scan: VersionScanStatus,
    pub report: GameSearchReport,
}

/// What a scan walks. A known-root pass always runs; fixed volumes are the
/// opt-in deep pass described by the local-versions plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionScanScope {
    KnownRoots,
    FixedVolumes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionScanState {
    Scanning,
    Completed,
    Cancelled,
    Failed,
}

impl VersionScanState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Failed)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scanning => "scanning",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}

impl VersionScanScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KnownRoots => "known_roots",
            Self::FixedVolumes => "fixed_volumes",
        }
    }
}

/// A known-root pass runs first; `include_fixed_volumes` adds the parallel
/// deep enumeration. Starting a scan while one runs attaches to the same task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartVersionScanRequest {
    #[serde(default)]
    pub include_fixed_volumes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartVersionScanResponse {
    pub scan_id: String,
    /// True when the caller attached to a scan that was already running.
    pub reused: bool,
}

/// First-launch auto-scan gate. The marker belongs to the launcher data
/// directory: `should_auto_scan` is true for exactly one caller per data dir,
/// so reopening the shell never starts a second automatic scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionScanBootstrapResponse {
    pub should_auto_scan: bool,
    /// The running or most recent scan, when one exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_scan: Option<VersionScanStatus>,
}

/// Known roots become pools; the deep pass reports candidates without registering them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionScanStatus {
    pub scan_id: String,
    pub state: VersionScanState,
    pub scope: VersionScanScope,
    pub started_unix_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_unix_ms: Option<u64>,
    /// The directory currently being enumerated, when the scan is deep.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    pub directories_visited: u64,
    pub pools: Vec<VersionPoolSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<VersionPoolIssue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelVersionScanRequest {
    pub scan_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelVersionScanResponse {
    pub scan_id: String,
    /// True when the scan was still running and the cancellation request was
    /// accepted. False means it was already terminal or unknown; it is not a
    /// claim of success.
    pub cancelled: bool,
}

/// Register (or refresh) one game root chosen by the player. The path must
/// show real structure (`versions/` with at least one version document).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddVersionRootRequest {
    pub path: PathBuf,
}

/// Preview of the external version directory a delete confirmation removes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalVersionDeletePreviewRequest {
    pub instance_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalVersionDeletePreview {
    pub instance_id: String,
    pub version_id: String,
    pub game_root: PathBuf,
    /// The exact external version directory, including its files.
    pub version_dir: PathBuf,
    /// False when the directory is already gone; the registration is still there.
    pub version_dir_exists: bool,
    pub confirmation: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub managed: bool,
}

/// Delete only the exact target and scope observed by the removal preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteLocalVersionRequest {
    pub instance_id: String,
    pub confirmed_path: PathBuf,
    #[serde(default)]
    pub confirmation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteLocalVersionResponse {
    pub instance_id: String,
    pub deleted_path: PathBuf,
    pub directory_deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListVersionPoolsResponse {
    pub pools: Vec<VersionPoolSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_roots: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<VersionPoolIssue>,
    /// The last or running scan, when one exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_scan: Option<VersionScanStatus>,
}

/// Memory allocation for one version. `FollowGlobal` and `Auto` are the two
/// resolvable strategies; `Fixed` is the player's explicit heap size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemorySetting {
    FollowGlobal,
    Auto,
    Fixed { megabytes: i32 },
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum JavaSelection {
    #[default]
    Auto,
    GameDefault,
    Range {
        min: i32,
        max: i32,
    },
    Bundled,
    Path {
        path: PathBuf,
    },
}

impl JavaSelection {
    pub fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }

    pub fn path(&self) -> Option<&std::path::Path> {
        match self {
            Self::Auto | Self::GameDefault | Self::Range { .. } | Self::Bundled => None,
            Self::Path { path } => Some(path),
        }
    }
}

/// Applies only to the Java process; never inherited from launcher resource limits.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessPriority {
    BelowNormal,
    #[default]
    Normal,
    AboveNormal,
}
impl ProcessPriority {
    #[cfg(windows)]
    pub fn creation_flag(self) -> u32 {
        match self {
            Self::BelowNormal => 0x4000,
            Self::Normal => 0x20,
            Self::AboveNormal => 0x8000,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct JvmPolicy {
    pub smart: bool,
    pub priority: ProcessPriority,
}

/// Garbage collector choice for this round: inherit, the standard G1GC
/// invocation, or leave the collector to the player's own JVM arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GcSetting {
    FollowGlobal,
    StandardG1,
    GenerationalZgc,
    Unspecified,
}

/// Login choice for one version. `Inherit` keeps the launcher selection;
/// `Online` may name a stored account or leave it to the launcher selection.
/// The launch chain resolves this; persistence only stores the choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionLogin {
    Inherit,
    Offline,
    Online {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account_id: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum GameWindow {
    LauncherSize,
    #[default]
    Default,
    Fullscreen,
    Maximized,
    Sized {
        width: i32,
        height: i32,
    },
}

/// Defaults for registered games. Saved separately from download preferences.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LaunchDefaults {
    pub jvm_policy: JvmPolicy,
    pub memory: Option<MemorySetting>,
    pub java: JavaSelection,
    pub window: GameWindow,
    pub window_title: Option<String>,
    pub gc: Option<GcSetting>,
    pub jvm_arguments: Option<Vec<String>>,
    pub game_arguments: Option<Vec<String>>,
    pub pre_launch_command: Option<String>,
    pub pre_launch_wait: Option<bool>,
}

impl LaunchDefaults {
    pub fn effective(&self, local: &VersionSettingsOverrides) -> VersionSettingsOverrides {
        let mut result = local.clone();
        // The original boolean is accepted in saved documents only.
        result.smart_tuning = None;
        result.process_priority = Some(local.process_priority.unwrap_or(self.jvm_policy.priority));
        let memory = match local.memory {
            None | Some(MemorySetting::FollowGlobal) => self.memory,
            other => other,
        };
        let manual = local
            .jvm_arguments
            .as_ref()
            .or(self.jvm_arguments.as_ref())
            .is_some_and(|args| args.iter().any(|arg| ylmcl_core::jvm::is_heap(arg)));
        result.memory = match memory {
            Some(MemorySetting::Fixed { .. }) => memory,
            _ if manual => None,
            _ => Some(MemorySetting::Auto),
        };
        if local.java.is_auto() {
            result.java = self.java.clone();
        }
        result.window = local.window.or(Some(self.window));
        result.window_title = local
            .window_title
            .clone()
            .or_else(|| self.window_title.clone());
        result.jvm_arguments = local
            .jvm_arguments
            .clone()
            .or_else(|| self.jvm_arguments.clone());
        result.game_arguments = local
            .game_arguments
            .clone()
            .or_else(|| self.game_arguments.clone());
        if matches!(local.gc, None | Some(GcSetting::FollowGlobal)) {
            result.gc = self.gc;
        }
        result
    }

    pub fn validate(&self) -> Result<(), CommandError> {
        if self.memory == Some(MemorySetting::FollowGlobal) || self.java == JavaSelection::Bundled {
            return Err(CommandError::invalid_argument(
                "全局默认值不能继承自身或指定实例内的 Java。",
            ));
        }
        let mut resolved = self.effective(&VersionSettingsOverrides::default());
        resolved
            .pre_launch_command
            .clone_from(&self.pre_launch_command);
        resolved.validate()
    }
}

/// Per-version overrides. Every field is absent until the player saves it;
/// absent means "inherit" and must never be rewritten into a default. The
/// launch chain resolves the effective value; this document only persists the
/// player's explicit choice.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionSettingsOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart_tuning: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_priority: Option<ProcessPriority>,
    /// Overview personalization. These override only the list/detail display;
    /// the real version identity and files never change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorite: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<VersionCategory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation_policy: Option<crate::IsolationPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<GameWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_launch_wait: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_info: Option<String>,
    #[serde(default, skip_serializing_if = "JavaSelection::is_auto")]
    pub java: JavaSelection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<MemorySetting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gc: Option<GcSetting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jvm_arguments: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_arguments: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_launch_command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disable_mod_updates: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java_compat_warning: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_launch_file_check: Option<bool>,
    /// One server address the version joins on launch, when supported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_join_server: Option<String>,
    /// Per-version login choice; absent inherits the launcher selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<VersionLogin>,
}

pub const MEMORY_MIN_MB: i32 = 256;
pub const MEMORY_MAX_MB: i32 = 65536;
pub const WINDOW_TITLE_MAX: usize = 256;
pub const DISPLAY_NAME_MAX: usize = 128;
pub const DESCRIPTION_MAX: usize = 1024;

impl VersionSettingsOverrides {
    /// Validate only real player-input boundaries: a heap smaller than the
    /// existing instance guard, an empty explicit title, an empty launch
    /// command and an empty server address are not meaningful values.
    pub fn validate(&self) -> Result<(), CommandError> {
        if let JavaSelection::Range { min, max } = self.java {
            if min < 1 || max < min || max > 255 {
                return Err(CommandError::invalid_argument(
                    "Java 主版本范围须为 1–255，且下限不能超过上限。",
                ));
            }
        }
        if let Some(GameWindow::Sized { width, height }) = self.window {
            if !(320..=16384).contains(&width) || !(240..=16384).contains(&height) {
                return Err(CommandError::invalid_argument(
                    "游戏窗口宽度须为 320–16384，高度须为 240–16384。",
                ));
            }
        }
        if self.category == Some(VersionCategory::Broken) {
            return Err(CommandError::invalid_argument(
                "only diagnostics can mark a version as broken",
            ));
        }
        if let Some(name) = self.display_name.as_deref() {
            let name = name.trim();
            if name.is_empty() {
                return Err(CommandError::invalid_argument(
                    "display name must not be empty; omit it to use the instance name",
                ));
            }
            if name.chars().count() > DISPLAY_NAME_MAX {
                return Err(CommandError::invalid_argument(format!(
                    "display name must be at most {DISPLAY_NAME_MAX} characters"
                )));
            }
        }
        if self
            .play_note
            .as_deref()
            .is_some_and(|note| note.trim().is_empty() || note.chars().count() > DESCRIPTION_MAX)
        {
            return Err(CommandError::invalid_argument(
                "便签应为 1 到 1024 个字符。清空时请移除便签。",
            ));
        }
        if let Some(description) = self.description.as_deref() {
            if description.chars().count() > DESCRIPTION_MAX {
                return Err(CommandError::invalid_argument(format!(
                    "description must be at most {DESCRIPTION_MAX} characters"
                )));
            }
        }
        if let Some(MemorySetting::Fixed { megabytes }) = self.memory {
            validate_memory_mb(megabytes)?;
        }
        if self
            .java
            .path()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            return Err(CommandError::invalid_argument(
                "explicit Java path must not be empty",
            ));
        }
        if let Some(title) = self.window_title.as_deref() {
            let title = title.trim();
            if title.is_empty() || title.contains('\0') {
                return Err(CommandError::invalid_argument(
                    "window title must be non-empty text; omit it to use the default",
                ));
            }
            if title.chars().count() > WINDOW_TITLE_MAX {
                return Err(CommandError::invalid_argument(format!(
                    "window title must be at most {WINDOW_TITLE_MAX} characters"
                )));
            }
        }
        if self
            .custom_info
            .as_deref()
            .is_some_and(|info| info.trim().is_empty() || info.contains('\0'))
        {
            return Err(CommandError::invalid_argument(
                "custom info must be non-empty text; omit it to use the default",
            ));
        }
        if let Some(command) = self.pre_launch_command.as_deref() {
            if command.trim().is_empty() {
                return Err(CommandError::invalid_argument(
                    "pre-launch command must not be empty; omit it to run nothing",
                ));
            }
        }
        if let Some(server) = self.auto_join_server.as_deref() {
            if server.trim().is_empty() {
                return Err(CommandError::invalid_argument(
                    "auto-join server must not be empty; omit it to join nothing",
                ));
            }
        }
        if let Some(VersionLogin::Online {
            account_id: Some(account_id),
        }) = &self.login
        {
            if account_id.trim().is_empty() {
                return Err(CommandError::invalid_argument(
                    "an online login account id must not be empty; omit it to use the launcher selection",
                ));
            }
        }
        for (name, arguments) in [
            ("jvm_arguments", self.jvm_arguments.as_ref()),
            ("game_arguments", self.game_arguments.as_ref()),
        ] {
            if let Some(arguments) = arguments {
                if arguments.iter().any(|argument| argument.is_empty()) {
                    return Err(CommandError::invalid_argument(format!(
                        "{name} must not contain empty entries"
                    )));
                }
            }
        }
        Ok(())
    }
}

pub fn validate_memory_mb(megabytes: i32) -> Result<(), CommandError> {
    if !(MEMORY_MIN_MB..=MEMORY_MAX_MB).contains(&megabytes) {
        return Err(CommandError::invalid_argument(format!(
            "memory must be between {MEMORY_MIN_MB} and {MEMORY_MAX_MB} MiB, got {megabytes}"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetVersionSettingsRequest {
    pub instance_id: String,
}

/// Replace the whole override document for one version. A field omitted from
/// the request becomes "inherit" again; effective launch values stay owned by
/// the launch chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetVersionSettingsRequest {
    pub instance_id: String,
    pub settings: VersionSettingsOverrides,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionSettingsResponse {
    pub instance_id: String,
    #[serde(default)]
    pub settings: VersionSettingsOverrides,
    /// 0 means nothing was ever saved for this version.
    pub updated_unix_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostMemoryCapacity {
    pub total_mb: u64,
    pub available_mb: u64,
    pub max_fixed_mb: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionMemoryPreview {
    #[serde(flatten)]
    pub capacity: HostMemoryCapacity,
    pub allocated_mb: i32,
    #[serde(default)]
    pub reason: String,
}

// Version command vocabulary used by command transports.
pub const VERSION_POOLS_COMMAND: &str = "list_version_pools";
pub const VERSION_SCAN_BOOTSTRAP_COMMAND: &str = "version_scan_bootstrap";
pub const VERSION_SCAN_START_COMMAND: &str = "start_version_scan";
pub const VERSION_SCAN_STATUS_COMMAND: &str = "version_scan_status";
pub const VERSION_SCAN_CANCEL_COMMAND: &str = "cancel_version_scan";
pub const VERSION_ROOT_ADD_COMMAND: &str = "add_version_root";
pub const VERSION_DELETE_PREVIEW_COMMAND: &str = "local_version_delete_preview";
pub const VERSION_DELETE_COMMAND: &str = "delete_local_version";
pub const VERSION_SETTINGS_GET_COMMAND: &str = "get_version_settings";
pub const VERSION_SETTINGS_SET_COMMAND: &str = "set_version_settings";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn recommended_defaults_respect_explicit_settings_and_independent_priority() {
        let mut defaults = LaunchDefaults::default();
        let mut local = VersionSettingsOverrides::default();
        assert_eq!(defaults.effective(&local).memory, Some(MemorySetting::Auto));
        defaults.jvm_policy.smart = true;
        defaults.jvm_policy.priority = ProcessPriority::AboveNormal;
        assert_eq!(defaults.effective(&local).memory, Some(MemorySetting::Auto));
        local.process_priority = Some(ProcessPriority::Normal);
        local.memory = Some(MemorySetting::Fixed { megabytes: 6144 });
        let effective = defaults.effective(&local);
        assert_eq!(effective.memory, local.memory);
        assert_eq!(effective.process_priority, Some(ProcessPriority::Normal));
        local.memory = None;
        local.jvm_arguments = Some(vec!["-Xmx5G".into()]);
        assert_eq!(defaults.effective(&local).memory, None);
        assert_eq!(defaults.effective(&local).smart_tuning, None);
    }

    #[test]
    fn empty_overrides_stay_absent_on_the_wire() {
        let value = serde_json::to_value(VersionSettingsOverrides::default()).unwrap();
        assert_eq!(value, json!({}));
    }

    #[test]
    fn explicit_values_round_trip_through_serde() {
        let settings = VersionSettingsOverrides {
            smart_tuning: Some(true),
            process_priority: Some(ProcessPriority::Normal),
            display_name: Some("Shown name".to_string()),
            description: Some("note".to_string()),
            play_note: Some("继续造车站".into()),
            favorite: Some(true),
            category: None,
            isolation_policy: Some(crate::IsolationPolicy::All),
            window_title: Some("YLMCL test".to_string()),
            window: None,
            pre_launch_wait: None,
            custom_info: Some("line".to_string()),
            java: JavaSelection::Path {
                path: PathBuf::from("C:/java/bin/java.exe"),
            },
            memory: Some(MemorySetting::Fixed { megabytes: 2048 }),
            gc: Some(GcSetting::StandardG1),
            jvm_arguments: Some(vec!["-XX:+UseG1GC".to_string()]),
            game_arguments: Some(vec!["--fullscreen".to_string()]),
            pre_launch_command: Some("echo pre".to_string()),
            disable_mod_updates: Some(true),
            java_compat_warning: Some(false),
            pre_launch_file_check: Some(true),
            auto_join_server: Some("example.invalid".to_string()),
            login: Some(VersionLogin::Online {
                account_id: Some("acct".to_string()),
            }),
        };
        let value = serde_json::to_value(&settings).unwrap();
        let reread: VersionSettingsOverrides = serde_json::from_value(value).unwrap();
        assert_eq!(reread, settings);
    }

    #[test]
    fn an_unknown_scan_state_string_is_rejected_instead_of_guessed() {
        let error = serde_json::from_value::<VersionScanState>(json!("finished")).unwrap_err();
        assert!(error.is_data(), "{error}");
    }

    #[test]
    fn login_modes_round_trip_and_reject_an_empty_account() {
        for login in [
            VersionLogin::Inherit,
            VersionLogin::Offline,
            VersionLogin::Online { account_id: None },
            VersionLogin::Online {
                account_id: Some("acct".into()),
            },
        ] {
            let settings = VersionSettingsOverrides {
                login: Some(login.clone()),
                ..Default::default()
            };
            settings.validate().unwrap();
            let value = serde_json::to_value(&settings).unwrap();
            let reread: VersionSettingsOverrides = serde_json::from_value(value).unwrap();
            assert_eq!(reread.login, Some(login));
        }
        let empty = VersionSettingsOverrides {
            login: Some(VersionLogin::Online {
                account_id: Some("  ".into()),
            }),
            ..Default::default()
        };
        assert!(empty.validate().is_err());
    }

    #[test]
    fn invalid_memory_and_empty_text_are_rejected() {
        for megabytes in [128, 65537] {
            let memory = VersionSettingsOverrides {
                memory: Some(MemorySetting::Fixed { megabytes }),
                ..Default::default()
            };
            let error = memory.validate().unwrap_err();
            assert!(error.message.contains("between 256 and 65536"), "{error}");
        }

        let title = VersionSettingsOverrides {
            window_title: Some("   ".to_string()),
            ..Default::default()
        };
        let error = title.validate().unwrap_err();
        assert!(error.message.contains("window title"), "{error}");

        let arguments = VersionSettingsOverrides {
            jvm_arguments: Some(vec![String::new()]),
            ..Default::default()
        };
        let error = arguments.validate().unwrap_err();
        assert!(error.message.contains("jvm_arguments"), "{error}");
    }

    #[test]
    fn terminal_scan_states_are_explicit() {
        assert!(!VersionScanState::Scanning.is_terminal());
        for state in [
            VersionScanState::Completed,
            VersionScanState::Cancelled,
            VersionScanState::Failed,
        ] {
            assert!(state.is_terminal(), "{state:?}");
        }
    }
}
