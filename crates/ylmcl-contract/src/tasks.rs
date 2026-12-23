use crate::{
    CommandError, ImportModpackRequest, ModUpdateApplyRequest, ModpackInstallRequest,
    ResourceInstallRequest, StartInstallRequest,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Durable recipes contain source identities. Resolvers obtain fresh download URLs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "request", rename_all = "snake_case")]
pub enum DownloadRecipe {
    Install(StartInstallRequest),
    ImportPack(LocalPackDownloadRequest),
    OnlinePack(OnlinePackDownloadRequest),
    CatalogPack(CatalogPackDownloadRequest),
    PreparePack(ImportModpackRequest),
    PreparePrismCopy(PrismCopyRequest),
    PrepareOnlinePack(ModpackInstallRequest),
    Resource(ResourceInstallRequest),
    ModUpdate(ModUpdateApplyRequest),
    Url(UrlDownloadRequest),
    Java(crate::JavaInstallRequest),
    JavaAuto { major: i32 },
}

/// The user-visible purpose of a task survives the recipe changing from
/// pack import to game installation. Unknown future records are display-only.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DownloadKind {
    Install,
    Pack,
    PackImport,
    Resource,
    ModUpdate,
    Url,
    Java,
    Unknown,
}

impl DownloadKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Pack => "pack",
            Self::PackImport => "pack_import",
            Self::Resource => "resource",
            Self::ModUpdate => "mod_update",
            Self::Java => "java",
            Self::Url => "url",
            Self::Unknown => "unknown",
        }
    }

    pub fn from_wire(value: &str) -> Self {
        match value {
            "install" => Self::Install,
            "pack" => Self::Pack,
            "pack_import" => Self::PackImport,
            "resource" => Self::Resource,
            "mod_update" => Self::ModUpdate,
            "java" => Self::Java,
            "url" => Self::Url,
            _ => Self::Unknown,
        }
    }

    pub fn is_pack(self) -> bool {
        matches!(self, Self::Pack | Self::PackImport)
    }

    pub fn prepares_game(self) -> bool {
        self.is_pack() || self == Self::Install
    }

    pub fn installs_game(self) -> bool {
        matches!(self, Self::Pack | Self::Install)
    }
}

impl DownloadRecipe {
    pub fn task_kind(&self) -> DownloadKind {
        match self {
            Self::Install(_) => DownloadKind::Install,
            Self::ImportPack(_) | Self::OnlinePack(_) | Self::CatalogPack(_) => DownloadKind::Pack,
            Self::PreparePack(_) | Self::PrepareOnlinePack(_) | Self::PreparePrismCopy(_) => {
                DownloadKind::PackImport
            }
            Self::Resource(_) => DownloadKind::Resource,
            Self::ModUpdate(_) => DownloadKind::ModUpdate,
            Self::Url(_) => DownloadKind::Url,
            Self::Java(_) | Self::JavaAuto { .. } => DownloadKind::Java,
        }
    }

    pub fn initial_instance(&self) -> Option<&str> {
        match self {
            Self::Install(req) => req.instance_id(),
            Self::Resource(req) => Some(&req.instance_id),
            Self::ModUpdate(req) => Some(&req.instance_id),
            Self::ImportPack(_)
            | Self::OnlinePack(_)
            | Self::CatalogPack(_)
            | Self::PreparePack(_)
            | Self::PrepareOnlinePack(_)
            | Self::PreparePrismCopy(_)
            | Self::Url(_)
            | Self::Java(_)
            | Self::JavaAuto { .. } => None,
        }
    }
}

// Keep the serialized and public string fields intact for callers and historical rows.
impl DownloadTaskSummary {
    pub fn task_kind(&self) -> DownloadKind {
        DownloadKind::from_wire(&self.kind)
    }
}
impl DownloadTaskSnapshot {
    pub fn task_kind(&self) -> DownloadKind {
        DownloadKind::from_wire(&self.kind)
    }
}

#[cfg(test)]
mod task_kinds {
    use super::DownloadKind::*;
    #[test]
    fn stable_names_and_game_actions() {
        for k in [Install, Pack, PackImport, Resource, ModUpdate, Url, Java] {
            assert_eq!(super::DownloadKind::from_wire(k.as_str()), k);
        }
        assert!(PackImport.prepares_game() && !PackImport.installs_game());
        assert!(Pack.is_pack() && Pack.installs_game());
        assert!(Install.installs_game() && !Install.is_pack());
        let future = super::DownloadKind::from_wire("future");
        assert_eq!(future, Unknown);
        assert!(!future.prepares_game() && !future.installs_game());
    }
}

/// A user-confirmed snapshot. Credentials, launch commands and file lists
/// are never part of a durable task record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrismCopyRequest {
    pub source: std::path::PathBuf,
    pub destination: std::path::PathBuf,
    pub name: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrismCopyPreview {
    pub name: String,
    pub minecraft: Option<String>,
    pub loader: Option<String>,
    pub files: u64,
    pub bytes: u64,
    pub worlds: u64,
    pub mods: u64,
    pub excluded: u64,
    /// Source category, file count and logical bytes, without personal filenames.
    pub groups: std::collections::BTreeMap<String, (u64, u64)>,
    pub temporary_bytes: u64,
    pub available_bytes: Option<u64>,
    pub problem: Option<String>,
    pub warnings: Vec<String>,
    pub request: Option<PrismCopyRequest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalPackDownloadRequest {
    pub pack: ImportModpackRequest,
    pub installer_java: Option<std::path::PathBuf>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnlinePackDownloadRequest {
    pub pack: ModpackInstallRequest,
    pub installer_java: Option<std::path::PathBuf>,
}
/// Source-bound release key. No provider responses, arbitrary URLs, or credentials are durable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "snake_case")]
pub enum CatalogPackRelease {
    Gtnh { version: String, java: String },
    Ftb { project: u64, release: u64 },
    Technic { slug: String, build: String },
    AtLauncher { slug: String, version: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogPackDownloadRequest {
    pub release: CatalogPackRelease,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct UrlDownloadRequest {
    /// None only in a restored record whose address must be supplied again.
    pub url: Option<String>,
    pub directory: std::path::PathBuf,
    pub sha1: Option<String>,
}

impl std::fmt::Debug for UrlDownloadRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UrlDownloadRequest")
            .field("directory", &self.directory)
            .field("has_url", &self.url.is_some())
            .field("has_sha1", &self.sha1.is_some())
            .finish()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UrlVerification {
    LocalFingerprint,
    ProvidedChecksum,
    SourceChecksum,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UrlDownloadResult {
    pub path: std::path::PathBuf,
    pub bytes: u64,
    pub sha1: String,
    pub verification: UrlVerification,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackDownloadResult {
    pub task_id: String,
    pub imported: crate::ImportModpackResponse,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadTaskList {
    pub tasks: Vec<DownloadTaskSnapshot>,
    pub issues: Vec<CommandError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadTaskSummary {
    pub task_id: String,
    pub execution_id: String,
    pub kind: String,
    pub title: String,
    pub instance_id: Option<String>,
    pub created_unix_ms: u64,
    pub state: DownloadTaskState,
    pub phase: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadTaskPage {
    pub tasks: Vec<DownloadTaskSummary>,
    pub next_offset: Option<usize>,
    pub issues: Vec<CommandError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveDownloads {
    pub tasks: Vec<DownloadTaskSummary>,
    pub latest_finished: Option<DownloadTaskSummary>,
    pub java_revision: u64,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadOriginActivity {
    pub origin: String,
    pub request_limit: usize,
    pub active_requests: usize,
    pub queued_requests: usize,
    pub network_bytes: u64,
    pub retry_after_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DownloadExecutionDetails {
    pub activity: Option<crate::InstallActivity>,
    pub progress: Option<crate::JobProgress>,
    pub failed_files: Vec<crate::FailedFile>,
    pub failed_files_dropped: u64,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadTaskState {
    Running,
    Paused,
    Cancelling,
    Succeeded,
    Failed,
    Cancelled,
    RequiresResume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStageState {
    Waiting,
    Active,
    Done,
    Incomplete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadStage {
    pub id: String,
    pub state: DownloadStageState,
    pub completed: Option<u64>,
    pub total: Option<u64>,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadAttempt {
    pub execution_id: String,
    pub attempt: u32,
    pub state: DownloadTaskState,
    pub error: Option<CommandError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackRequirement {
    pub unavailable: bool,
    pub path: String,
    pub size: u64,
    pub sha1: String,
    pub project: String,
    pub page: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadTaskSnapshot {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_files: Vec<PackRequirement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_feedback: Option<String>,
    pub execution: DownloadExecutionDetails,
    pub task_id: String,
    pub execution_id: String,
    pub attempt: u32,
    pub kind: String,
    pub title: String,
    pub instance_id: Option<String>,
    pub created_unix_ms: u64,
    pub updated_unix_ms: u64,
    pub state: DownloadTaskState,
    pub phase: String,
    pub stages: Vec<DownloadStage>,
    /// Missing in receipts written before cache-hit accounting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_hits: Option<u64>,
    pub network_bytes: u64,
    pub verified_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub total_bytes_complete: bool,
    pub can_pause: bool,
    pub can_resume: bool,
    pub can_cancel: bool,
    pub can_retry: bool,
    pub control_reason: Option<String>,
    pub error: Option<CommandError>,
    pub persistence_error: Option<String>,
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_page: Option<String>,
    pub previous_attempts: Vec<DownloadAttempt>,
}
