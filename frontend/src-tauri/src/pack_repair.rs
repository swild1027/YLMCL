use std::{path::PathBuf, sync::Arc};
use tauri::{AppHandle, State};
use ylmcl_app::AppService;
use ylmcl_contract::{CommandError, PackRepairPreview, PackReserveEstimate};

#[tauri::command]
pub async fn explain_material(
    service: State<'_, Arc<AppService>>,
    instance_id: String,
    relative: Option<String>,
) -> Result<Option<ylmcl_contract::MaterialExplanation>, CommandError> {
    service
        .explain_material(&instance_id, relative.as_deref())
        .await
}
#[tauri::command]
pub async fn pack_reserve_estimate(
    app: AppHandle,
    path: PathBuf,
) -> Result<PackReserveEstimate, CommandError> {
    crate::instances::with_service(app, move |_| AppService::pack_reserve_estimate(&path)).await
}
#[tauri::command]
pub async fn pack_update_preview(
    service: State<'_, Arc<AppService>>,
    instance_id: String,
    path: PathBuf,
) -> Result<ylmcl_contract::PackUpdatePreview, CommandError> {
    service.pack_update_preview(&instance_id, path).await
}
#[tauri::command]
pub async fn platform_pack_origin(
    app: AppHandle,
    instance_id: String,
) -> Result<Option<ylmcl_contract::PlatformPackOrigin>, CommandError> {
    crate::instances::with_service(app, move |service| {
        service.platform_pack_origin(&instance_id)
    })
    .await
}
#[tauri::command]
pub async fn pack_repair_preview(
    service: State<'_, Arc<AppService>>,
    instance_id: String,
    source: Option<PathBuf>,
) -> Result<Option<PackRepairPreview>, CommandError> {
    service
        .pack_repair_from_preview(&instance_id, source.as_deref())
        .await
}
#[tauri::command]
pub async fn repair_pack_members(
    service: State<'_, Arc<AppService>>,
    instance_id: String,
    token: String,
    request_id: String,
    source: Option<PathBuf>,
) -> Result<usize, CommandError> {
    service
        .repair_pack_from(&instance_id, &token, &request_id, source.as_deref())
        .await
}
