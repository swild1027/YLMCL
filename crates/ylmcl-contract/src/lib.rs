//! Serde command, status and settings types for the launcher transports.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt;
use std::path::{Path, PathBuf};

mod acquisition;
mod appearance;
mod checklist;
mod commands;
pub mod player;
pub use checklist::compare_extension_snapshots;
pub use checklist::{ChecklistComparison, ChecklistFile, ChecklistMod, PlayChecklist};
mod instances;
mod java;
pub use java::{
    InstanceJavaStatus, JavaCatalogRequest, JavaDeletePreview, JavaImageType, JavaInstallRequest,
    JavaInventory, JavaRelease, JavaRuntime,
};
mod mods;
mod server_creation;
pub mod server_jvm;
mod settings;
pub use server_creation::{
    HangarPluginRelease, HangarPluginSelection, HangarSavedExtension, ServerExtensionChoice,
    ServerPackChoice, ServerPackCompanion, ServerPackDownload, ServerShelfChoice,
};
mod tasks;
mod versions;
pub use tasks::{
    ActiveDownloads, CatalogPackDownloadRequest, CatalogPackRelease, DownloadAttempt,
    DownloadExecutionDetails, DownloadKind, DownloadOriginActivity, DownloadRecipe, DownloadStage,
    DownloadStageState, DownloadTaskList, DownloadTaskPage, DownloadTaskSnapshot,
    DownloadTaskState, DownloadTaskSummary, LocalPackDownloadRequest, OnlinePackDownloadRequest,
    PackDownloadResult, PackRequirement, PrismCopyPreview, PrismCopyRequest, UrlDownloadRequest,
    UrlDownloadResult, UrlVerification,
};

pub use acquisition::{
    AcquisitionAvailability, AcquisitionCategory, AcquisitionError, AcquisitionFailureReason,
    CatalogSnapshot, CategoryAvailability, CategoryCapability, ComponentCatalogEntry,
    ComponentCatalogRequest, ComponentVersionInfo, CreateAndInstallRequest,
    CreateAndInstallResponse, DependencyKind, DependencyReport, DependencyState,
    GameCatalogRequest, GameCatalogSnapshot, GameReleaseChannel, GameVersionEntry,
    ModpackInstallRequest, PageInfo, PageRequest, ResourceChecksum, ResourceDependency,
    ResourceFile, ResourceFileCheck, ResourceFileLabel, ResourceFilesRequest,
    ResourceFilesResponse, ResourceHandleRequest, ResourceInstallRequest, ResourceInstallResponse,
    ResourceInstallTarget, ResourceInstalledResponse, ResourceProject, ResourceQuery,
    ResourceQueryResult, ResourceReceipt, ResourceSetEnabledRequest, ResourceSource,
    ResourceToggleOutcome, CATALOG_COMPONENT_COMMAND, CATALOG_GAME_COMMAND, GAME_CATALOG_LIMIT_MAX,
    MODPACK_INSTALL_COMMAND, PAGE_LIMIT_DEFAULT, PAGE_LIMIT_MAX, RESOURCE_ENABLED_COMMAND,
    RESOURCE_FILES_COMMAND, RESOURCE_INSTALLED_COMMAND, RESOURCE_INSTALL_COMMAND,
    RESOURCE_REMOVE_COMMAND, RESOURCE_SEARCH_COMMAND, RESOURCE_WORLDS_COMMAND,
};
pub use appearance::{
    AppearanceSnapshot, AppearanceSource, AppearanceTarget, SkinModel, UpdateAppearanceRequest,
};
pub use commands::InstallFileGroup;
pub use commands::{
    AccountSummary, AccountTargetRequest, AccountsResponse, AuthAttemptSnapshot,
    AuthAttemptTargetRequest, AuthState, CancelResponse, ConcurrencyLimit, FailedFile,
    InstallActivity, InstallActivityFile, InstallDestination, JavaCandidate, JobEventDto,
    JobOutcomeDto, JobProgress, JobStatusSnapshot, LaunchReport, LaunchRequest, LaunchStage,
    LaunchState, ListVersionsResponse, LittleSkinLogin, LittleSkinProfile,
    SelectLittleSkinProfileRequest, SourceMode, StartAuthRequest, StartInstallRequest,
    StartInstallResponse, StartLittleSkinRequest,
};
pub use instances::{
    CreateInstanceRequest, DownloadAction, ImportModpackRequest, ImportModpackResponse,
    InstanceComponent, InstanceIssue, InstanceJava, InstanceSource, InstanceSourceKind,
    InstanceSummary, LaunchAttempt, LaunchObservation, LauncherStateDto, ListInstancesResponse,
    ListSessionsResponse, MaterialExplanation, OfflineIdentity, PackAddonOffer, PackAddonSelection,
    PackDeferredChange, PackImportUpdate, PackMemberTransition, PackRepairPreview,
    PackReserveEstimate, PackUpdateBinding, PackUpdatePreview, PlatformPackOrigin,
    RenameInstanceRequest, SelectInstanceRequest, SessionEndReason, SessionReport, SessionState,
    SetInstanceIsolationRequest, SetInstanceLoaderRequest, SetLauncherIsolationRequest,
    UpdateInstanceConfigRequest, INSTANCE_SCHEMA_VERSION,
};
pub use mods::{
    CheckModUpdatesRequest, CheckModUpdatesResponse, ExportVersionLaunchScriptRequest,
    ExportVersionLaunchScriptResponse, ExportVersionZipRequest, ExportVersionZipResponse,
    InstallLocalModRequest, ListLocalModsRequest, ListLocalModsResponse, LocalModMetadata,
    LocalModRemovePreview, LocalModRow, ModIssue, ModIssueCode, ModMetadataSource,
    ModUpdateApplyRequest, ModUpdateApplyResponse, ModUpdateCandidate, ModUpdateRow,
    ModUpdateState, RemoveLocalModRequest, RemoveLocalModResponse, SetLocalModEnabledRequest,
    EXPORT_ENTRY_LIMIT, EXPORT_MANIFEST_ENTRY, EXPORT_TOTAL_LIMIT_BYTES, MODS_APPLY_UPDATE_COMMAND,
    MODS_CHECK_UPDATES_COMMAND, MODS_INSTALL_FILE_COMMAND, MODS_LIST_COMMAND, MODS_REMOVE_COMMAND,
    MODS_SET_ENABLED_COMMAND, VERSION_EXPORT_LAUNCH_SCRIPT_COMMAND, VERSION_EXPORT_ZIP_COMMAND,
};
pub use settings::{
    DownloadSettings, LauncherSettings, PortableSettings, SetLauncherSettingsRequest,
    SourcePreference, SourceSettings, SpeedLimit, CONCURRENCY_MAX, CONCURRENCY_MIN,
};
pub use versions::{
    validate_memory_mb, AddVersionRootRequest, CancelVersionScanRequest, CancelVersionScanResponse,
    DeleteLocalVersionRequest, DeleteLocalVersionResponse, GameLayout, GameLocation,
    GameSearchReport, GameSearchRequest, GameSearchStatus, GameWindow, GcSetting,
    GetVersionSettingsRequest, HostMemoryCapacity, JavaSelection, JvmPolicy, LaunchDefaults,
    ListVersionPoolsResponse, LocalVersionDeletePreview, LocalVersionDeletePreviewRequest,
    LocalVersionEntry, MemorySetting, ProcessPriority, SetVersionSettingsRequest,
    StartVersionScanRequest, StartVersionScanResponse, VersionCategory, VersionCover,
    VersionCoverKind, VersionIssue, VersionIssueCode, VersionLogin, VersionMemoryPreview,
    VersionPoolIssue, VersionPoolKind, VersionPoolSnapshot, VersionPoolSummary,
    VersionScanBootstrapResponse, VersionScanScope, VersionScanState, VersionScanStatus,
    VersionSettingsOverrides, VersionSettingsResponse, DESCRIPTION_MAX, DISPLAY_NAME_MAX,
    MEMORY_MAX_MB, MEMORY_MIN_MB, VERSION_DELETE_COMMAND, VERSION_DELETE_PREVIEW_COMMAND,
    VERSION_POOLS_COMMAND, VERSION_ROOT_ADD_COMMAND, VERSION_SCAN_BOOTSTRAP_COMMAND,
    VERSION_SCAN_CANCEL_COMMAND, VERSION_SCAN_START_COMMAND, VERSION_SCAN_STATUS_COMMAND,
    VERSION_SETTINGS_GET_COMMAND, VERSION_SETTINGS_SET_COMMAND, WINDOW_TITLE_MAX,
};
/// M5-2A frozen acquisition wire shapes: categories/capabilities, query,
/// concrete files, targets, change preview, task references and failures.
pub use ylmcl_core::environment::{EnvironmentSnapshot, FileAction, FileDifference, GroupPlan};
pub use ylmcl_core::IsolationPolicy;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    JavaNotFound,
    InvalidArgument,
    NetworkFailed,
    SourceCooling,
    LinkRequiresAction,
    Cancelled,
    Committed,
    InstallFailed,
    /// A local authorization operation failed before a service result was available.
    AuthFailed,
    /// No Microsoft application registration is configured for this build.
    AuthNotConfigured,
    /// The user refused the Microsoft consent page, or the service rejected the
    /// account outright. A new attempt is required; nothing is retried silently.
    AuthRejected,
    /// The stored credential is no longer usable (revoked, expired, or invalid
    /// grant). The account must be authorized again; its entry stays visible.
    NeedsReauth,
    /// The device-code attempt ran out of time before the user finished.
    AuthExpired,
    /// Xbox Live / XSTS refused the account (no profile, family or age gate).
    XboxRestricted,
    /// Minecraft Services confirms no Java Edition profile or play entitlement.
    NoEntitlement,
    /// The protected credential store refused to read or write the secret.
    CredentialStorageFailed,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::JavaNotFound => "java_not_found",
            Self::InvalidArgument => "invalid_argument",
            Self::NetworkFailed => "network_failed",
            Self::SourceCooling => "source_cooling",
            Self::LinkRequiresAction => "link_requires_action",
            Self::Cancelled => "cancelled",
            Self::Committed => "committed",
            Self::InstallFailed => "install_failed",
            Self::AuthFailed => "auth_failed",
            Self::AuthNotConfigured => "auth_not_configured",
            Self::AuthRejected => "auth_rejected",
            Self::NeedsReauth => "needs_reauth",
            Self::AuthExpired => "auth_expired",
            Self::XboxRestricted => "xbox_restricted",
            Self::NoEntitlement => "no_entitlement",
            Self::CredentialStorageFailed => "credential_storage_failed",
        }
    }
}

/// Specific facts for the player UI. Legacy diagnostics have no problem field
/// and never grant permission to open a path or change a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommandProblem {
    ResourceConflict {
        file_name: String,
        location: String,
    },
    DisabledResource,
    MissingGameFiles,
    InvalidLaunchPlan,
    PreLaunch,
    JavaStart,
    GameBusy,
    LoginRequired,
    Integrity,
    StorageFull,
    AccessDenied,
    Archive,
    InvalidArchive,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<Box<CommandProblem>>,
}

type ErrorObserver = fn(&CommandError, &'static std::panic::Location<'static>);
static ERROR_OBSERVER: std::sync::OnceLock<ErrorObserver> = std::sync::OnceLock::new();
pub fn observe_errors(observer: ErrorObserver) {
    let _ = ERROR_OBSERVER.set(observer);
}

impl CommandError {
    #[track_caller]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        let error = Self {
            code,
            message: message.into(),
            problem: None,
        };
        if let Some(observe) = ERROR_OBSERVER.get() {
            observe(&error, std::panic::Location::caller());
        }
        error
    }

    pub fn with_problem(mut self, problem: CommandProblem) -> Self {
        self.problem = Some(Box::new(problem));
        self
    }

    #[track_caller]
    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidArgument, message)
    }

    pub fn already_committed(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Committed, message)
    }

    pub fn to_json(&self) -> Value {
        json!(self)
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for CommandError {}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// Data returned by the version-list command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionSummary {
    pub id: String,
    pub kind: String,
    pub released: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Running,
    Committed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Committed => "committed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Portable data directory beside the executable.
pub const PORTABLE_DATA_DIR: &str = "data-rust";
/// Per-user data directory under %APPDATA%.
pub const SYSTEM_DATA_DIR: &str = "YLMCL-rust";
/// Game-local metadata stays inside the game directory.
pub const GAME_DATA_DIR: &str = ".ylmcl";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataDirChoice {
    Portable,
    System,
}

pub fn portable_data_dir(executable_dir: &Path) -> PathBuf {
    executable_dir.join(PORTABLE_DATA_DIR)
}

pub fn system_data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|base| base.join(SYSTEM_DATA_DIR))
}

pub fn data_dir(executable_dir: &Path, choice: DataDirChoice) -> Option<PathBuf> {
    match choice {
        DataDirChoice::Portable => Some(portable_data_dir(executable_dir)),
        DataDirChoice::System => system_data_dir(),
    }
}

/// Portable when a data-rust directory already exists beside the exe,
/// otherwise the per-user directory. A first portable run creates the latter
/// only if the caller explicitly asks for it.
pub fn select_data_dir(executable_dir: &Path) -> DataDirChoice {
    if portable_data_dir(executable_dir).is_dir() {
        DataDirChoice::Portable
    } else {
        DataDirChoice::System
    }
}

pub fn game_data_dir(game_dir: &Path) -> PathBuf {
    game_dir.join(GAME_DATA_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_data_directory_carries_the_rust_suffix() {
        assert_eq!(PORTABLE_DATA_DIR, "data-rust");
        assert_eq!(SYSTEM_DATA_DIR, "YLMCL-rust");
        assert_eq!(
            portable_data_dir(Path::new("C:/launcher")),
            PathBuf::from("C:/launcher/data-rust")
        );
        assert_eq!(
            game_data_dir(Path::new("C:/game")),
            PathBuf::from("C:/game/.ylmcl")
        );
        if let Some(system) = system_data_dir() {
            assert!(system.ends_with(SYSTEM_DATA_DIR));
        }
    }

    #[test]
    fn an_existing_portable_directory_wins_the_choice() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/test-tmp/contract-data-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        assert_eq!(select_data_dir(&base), DataDirChoice::System);
        std::fs::create_dir_all(portable_data_dir(&base)).unwrap();
        assert_eq!(select_data_dir(&base), DataDirChoice::Portable);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
