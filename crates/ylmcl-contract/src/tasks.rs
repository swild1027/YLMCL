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
    PreparePack(ImportModpackRequest),
    PrepareOnlinePack(ModpackInstallRequest),
    Resource(ResourceInstallRequest),
    ModUpdate(ModUpdateApplyRequest),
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
pub struct DownloadTaskSnapshot {
    pub execution: crate::JobStatusSnapshot,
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
    pub previous_attempts: Vec<DownloadAttempt>,
    pub sources: Vec<ylmcl_download::OriginActivity>,
}
