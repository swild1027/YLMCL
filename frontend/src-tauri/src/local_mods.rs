use tauri::{AppHandle, Manager, WebviewWindow};
use ylmcl_contract::{
    CheckModUpdatesRequest, CheckModUpdatesResponse, CommandError, ExportVersionZipRequest,
    ExportVersionZipResponse, InstallLocalModRequest, ListLocalModsRequest, ListLocalModsResponse,
    LocalModRow, RemoveLocalModRequest, RemoveLocalModResponse, SetLocalModEnabledRequest,
};

use crate::{
    instances::with_service,
    versions::{choose_path, PickPath},
};

#[tauri::command]
pub async fn list_local_mods(
    app: AppHandle,
    request: ListLocalModsRequest,
) -> Result<ListLocalModsResponse, CommandError> {
    with_service(app, move |service| service.list_local_mods(request)).await
}

#[tauri::command]
pub async fn set_local_mod_enabled(
    app: AppHandle,
    request: SetLocalModEnabledRequest,
) -> Result<LocalModRow, CommandError> {
    with_service(app, move |service| service.set_local_mod_enabled(request)).await
}

#[tauri::command]
pub async fn remove_local_mod(
    app: AppHandle,
    request: RemoveLocalModRequest,
) -> Result<RemoveLocalModResponse, CommandError> {
    with_service(app, move |service| service.remove_local_mod(request)).await
}

#[tauri::command]
pub async fn install_local_mod(
    app: AppHandle,
    request: InstallLocalModRequest,
) -> Result<LocalModRow, CommandError> {
    with_service(app, move |service| service.install_local_mod(request)).await
}

#[tauri::command]
pub async fn check_local_mod_updates(
    app: AppHandle,
    request: CheckModUpdatesRequest,
) -> Result<CheckModUpdatesResponse, CommandError> {
    app.state::<ylmcl_app::AppService>()
        .check_local_mod_updates(request)
        .await
}

#[tauri::command]
pub async fn export_version_zip(
    app: AppHandle,
    request: ExportVersionZipRequest,
) -> Result<ExportVersionZipResponse, CommandError> {
    with_service(app, move |service| service.export_version_zip(request)).await
}

#[tauri::command]
pub async fn choose_local_mod(
    window: WebviewWindow,
) -> Result<Option<std::path::PathBuf>, CommandError> {
    choose_path(window, PickPath::ModJar).await
}

#[tauri::command]
pub async fn choose_version_zip(
    window: WebviewWindow,
) -> Result<Option<std::path::PathBuf>, CommandError> {
    choose_path(window, PickPath::ExportZip).await
}

#[tauri::command]
pub async fn version_mods_shared(
    app: AppHandle,
    instance_id: String,
) -> Result<bool, CommandError> {
    with_service(app, move |service| {
        service
            .instance_directories(&instance_id)
            .map(|dirs| dirs.shared_writable_dir)
    })
    .await
}

#[tauri::command]
pub async fn reveal_local_mod(
    app: AppHandle,
    instance_id: String,
    row_id: String,
) -> Result<(), CommandError> {
    let listing = list_local_mods(app, ListLocalModsRequest { instance_id }).await?;
    let path = listing
        .rows
        .into_iter()
        .find(|row| row.row_id == row_id)
        .map(|row| row.disk_path)
        .ok_or_else(|| CommandError::invalid_argument("此 Mod 的实际文件已不存在，请刷新列表。"))?;
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|error| {
        CommandError::new(
            ylmcl_contract::ErrorCode::InstallFailed,
            format!("无法定位 Mod 文件：{error}"),
        )
    })
}

#[tauri::command]
pub async fn apply_local_mod_update(
    app: AppHandle,
    request: ylmcl_contract::ModUpdateApplyRequest,
    on_progress: tauri::ipc::Channel<ylmcl_contract::PackImportUpdate>,
) -> Result<ylmcl_contract::ModUpdateApplyResponse, CommandError> {
    let service = app.state::<ylmcl_app::AppService>();
    service
        .observe_pack_import(
            move |update| {
                let _ = on_progress.send(update);
            },
            service.apply_local_mod_update(request),
        )
        .await
}
