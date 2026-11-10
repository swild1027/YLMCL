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

#[tauri::command]
pub async fn choose_download_directory(
    window: tauri::WebviewWindow,
) -> Result<Option<std::path::PathBuf>, CommandError> {
    crate::versions::choose_path(window, crate::versions::PickPath::Folder).await
}

#[tauri::command]
pub async fn open_download_source(
    service: State<'_, Arc<AppService>>,
    id: String,
) -> Result<(), CommandError> {
    let task = service.download_status(&id)?;
    let source = task
        .source_page
        .filter(|source| source.starts_with("https://") || source.starts_with("http://"))
        .ok_or_else(|| CommandError::invalid_argument("此任务没有可打开的来源地址。"))?;
    tauri_plugin_opener::open_url(source, None::<&str>).map_err(|error| {
        CommandError::new(
            ylmcl_contract::ErrorCode::InstallFailed,
            format!("无法打开来源：{error}"),
        )
    })
}
