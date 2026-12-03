use crate::instances::with_service;
use tauri::AppHandle;
use ylmcl_app::AppService;
use ylmcl_contract::{ChecklistComparison, CommandError, PlayChecklist};

#[tauri::command]
pub async fn play_checklist(
    app: AppHandle,
    instance_id: String,
) -> Result<PlayChecklist, CommandError> {
    with_service(app, move |service| service.play_checklist(&instance_id)).await
}

#[tauri::command]
pub async fn compare_play_checklists(
    local: String,
    other: String,
) -> Result<ChecklistComparison, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        AppService::compare_play_checklists(&local, &other)
    })
    .await
    .map_err(|e| CommandError::invalid_argument(e.to_string()))?
}

#[tauri::command]
pub async fn save_play_checklist(snapshot: String) -> Result<bool, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        // Validate export just as strictly as import, before offering the save dialog.
        AppService::validate_play_checklist(&snapshot)?;
        let Some(path) = rfd::FileDialog::new()
            .add_filter("YLMCL 对单清单", &["json"])
            .set_file_name("Minecraft-对单.json")
            .save_file()
        else {
            return Ok(false);
        };
        ylmcl_storage::write_atomic_blocking(&path, snapshot.as_bytes()).map_err(|e| {
            CommandError::new(ylmcl_contract::ErrorCode::InstallFailed, e.to_string())
        })?;
        Ok(true)
    })
    .await
    .map_err(|e| CommandError::invalid_argument(e.to_string()))?
}

#[tauri::command]
pub async fn save_environment_recipe(
    app: AppHandle,
    instance_id: String,
    token: String,
) -> Result<bool, CommandError> {
    use tauri::Manager;
    let path = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("Modrinth 环境配方", &["mrpack"])
            .set_file_name("Minecraft-environment.mrpack")
            .save_file()
    })
    .await
    .map_err(|e| CommandError::invalid_argument(e.to_string()))?;
    let Some(path) = path else {
        return Ok(false);
    };
    app.state::<std::sync::Arc<AppService>>()
        .export_environment_recipe(&instance_id, &token, &path)
        .await?;
    Ok(true)
}

#[tauri::command]
pub fn compare_extension_snapshots(
    base: serde_json::Value,
    local: serde_json::Value,
    candidate: serde_json::Value,
) -> Result<serde_json::Value, CommandError> {
    serde_json::to_value(ylmcl_contract::compare_extension_snapshots(
        &base, &local, &candidate,
    )?)
    .map_err(|e| CommandError::invalid_argument(e.to_string()))
}
