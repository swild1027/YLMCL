use std::sync::Arc;
use tauri::State;
use ylmcl_app::AppService;
use ylmcl_contract::{CommandError, DownloadRecipe, DownloadTaskList, DownloadTaskSnapshot};

#[tauri::command]
pub async fn list_downloads(
    service: State<'_, Arc<AppService>>,
) -> Result<DownloadTaskList, CommandError> {
    Ok(service.list_downloads())
}
#[tauri::command]
pub async fn status_download(
    service: State<'_, Arc<AppService>>,
    id: String,
) -> Result<DownloadTaskSnapshot, CommandError> {
    service.download_status(&id)
}
#[tauri::command]
pub async fn start_download(
    service: State<'_, Arc<AppService>>,
    recipe: DownloadRecipe,
) -> Result<DownloadTaskSnapshot, CommandError> {
    service.inner().start_download(recipe)
}
#[tauri::command]
pub async fn retry_download(
    service: State<'_, Arc<AppService>>,
    id: String,
) -> Result<DownloadTaskSnapshot, CommandError> {
    service.inner().retry_download(&id)
}
#[tauri::command]
pub async fn dismiss_download(
    service: State<'_, Arc<AppService>>,
    id: String,
) -> Result<(), CommandError> {
    service.dismiss_download(&id)
}
#[tauri::command]
pub async fn wait_download(
    service: State<'_, Arc<AppService>>,
    id: String,
) -> Result<DownloadTaskSnapshot, CommandError> {
    service.wait_download(&id).await
}
