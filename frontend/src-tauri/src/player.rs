use tauri::{AppHandle, Manager};
use ylmcl_app::AppService;
use ylmcl_contract::{
    player::{PlayerRequest, PlayerResult},
    CommandError,
};

#[tauri::command]
pub async fn player_tool(
    app: AppHandle,
    request: PlayerRequest,
) -> Result<PlayerResult, CommandError> {
    app.state::<std::sync::Arc<AppService>>()
        .player_tool(request)
        .await
}

/// Screenshots keep the same instance ownership and digest checks as the CLI.
#[tauri::command]
pub async fn moment_image(
    app: AppHandle,
    instance_id: String,
    id: String,
) -> Result<tauri::ipc::Response, CommandError> {
    crate::instances::with_service(app, move |service| {
        service
            .moment_image(&instance_id, &id)
            .map(tauri::ipc::Response::new)
    })
    .await
}
