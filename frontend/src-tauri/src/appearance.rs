use tauri::AppHandle;
use ylmcl_contract::{AppearanceSnapshot, AppearanceTarget, CommandError, UpdateAppearanceRequest};

use crate::instances::with_service;

#[tauri::command]
pub async fn get_appearance(
    app: AppHandle,
    target: AppearanceTarget,
) -> Result<AppearanceSnapshot, CommandError> {
    with_service(app, move |service| service.appearance(target)).await
}

#[tauri::command]
pub async fn update_appearance(
    app: AppHandle,
    request: UpdateAppearanceRequest,
) -> Result<AppearanceSnapshot, CommandError> {
    with_service(app, move |service| service.update_appearance(request)).await
}
