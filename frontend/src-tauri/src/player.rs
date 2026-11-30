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
