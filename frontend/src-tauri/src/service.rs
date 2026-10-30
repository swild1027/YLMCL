//! Transport-only adapters. All job state and installation live in AppService.
use tauri::State;
use ylmcl_app::AppService;
use ylmcl_contract::{
    CancelResponse, CommandError, JobStatusSnapshot, ListVersionsResponse, StartInstallRequest,
    StartInstallResponse,
};

#[tauri::command]
pub async fn list_versions(
    service: State<'_, AppService>,
) -> Result<ListVersionsResponse, CommandError> {
    service.list_versions().await
}

#[tauri::command]
pub async fn start_install(
    service: State<'_, AppService>,
    request: StartInstallRequest,
) -> Result<StartInstallResponse, CommandError> {
    service.start_install(request)
}

#[tauri::command]
pub fn cancel(
    service: State<'_, AppService>,
    job_id: String,
) -> Result<CancelResponse, CommandError> {
    service.cancel(&job_id)
}

#[tauri::command]
pub fn status(
    service: State<'_, AppService>,
    job_id: String,
) -> Result<JobStatusSnapshot, CommandError> {
    service.status(&job_id)
}
