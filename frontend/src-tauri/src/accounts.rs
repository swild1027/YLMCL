//! ARCH-BOUNDARY(accounts transport): AppService owns authentication and accounts.
//! The shell exposes fixed commands and an attempt-targeted system-browser adapter.
use tauri::{AppHandle, Manager};
use ylmcl_app::AppService;
use ylmcl_contract::{
    AccountTargetRequest, AccountsResponse, AuthAttemptSnapshot, AuthAttemptTargetRequest,
    CommandError, ErrorCode, LittleSkinLogin, SelectLittleSkinProfileRequest, StartAuthRequest,
    StartLittleSkinRequest,
};

async fn with_service<T: Send + 'static>(
    app: AppHandle,
    operation: impl FnOnce(&AppService) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        operation(&app.state::<std::sync::Arc<AppService>>())
    })
    .await
    .map_err(|error| {
        CommandError::new(
            ErrorCode::AuthFailed,
            format!("desktop account worker failed: {error}"),
        )
    })?
}

#[tauri::command]
pub async fn start_auth(
    app: AppHandle,
    request: StartAuthRequest,
) -> Result<AuthAttemptSnapshot, CommandError> {
    app.state::<std::sync::Arc<AppService>>()
        .start_auth(request)
        .await
}

#[tauri::command]
pub async fn start_littleskin(
    app: AppHandle,
    request: StartLittleSkinRequest,
) -> Result<LittleSkinLogin, CommandError> {
    app.state::<std::sync::Arc<AppService>>()
        .start_littleskin(&request)
        .await
}

#[tauri::command]
pub async fn select_littleskin_profile(
    app: AppHandle,
    request: SelectLittleSkinProfileRequest,
) -> Result<LittleSkinLogin, CommandError> {
    app.state::<std::sync::Arc<AppService>>()
        .select_littleskin_profile(&request)
        .await
}

#[tauri::command]
pub async fn auth_status(
    app: AppHandle,
    request: AuthAttemptTargetRequest,
) -> Result<AuthAttemptSnapshot, CommandError> {
    with_service(app, move |service| service.auth_status(&request)).await
}

#[tauri::command]
pub async fn cancel_auth(
    app: AppHandle,
    request: AuthAttemptTargetRequest,
) -> Result<AuthAttemptSnapshot, CommandError> {
    with_service(app, move |service| service.cancel_auth(&request)).await
}

#[tauri::command]
pub async fn list_accounts(app: AppHandle) -> Result<AccountsResponse, CommandError> {
    with_service(app, AppService::accounts).await
}

#[tauri::command]
pub async fn create_offline_account(
    app: AppHandle,
    name: String,
) -> Result<AccountsResponse, CommandError> {
    with_service(app, move |service| service.create_offline_account(&name)).await
}

#[tauri::command]
pub async fn select_account(
    app: AppHandle,
    request: AccountTargetRequest,
) -> Result<AccountsResponse, CommandError> {
    with_service(app, move |service| service.select_account(&request)).await
}

#[tauri::command]
pub async fn remove_account(
    app: AppHandle,
    request: AccountTargetRequest,
) -> Result<AccountsResponse, CommandError> {
    with_service(app, move |service| service.remove_account(&request)).await
}

#[tauri::command]
pub async fn clear_account_selection(app: AppHandle) -> Result<AccountsResponse, CommandError> {
    with_service(app, AppService::clear_account_selection).await
}

pub fn official_verification_uri(uri: &str) -> Result<&str, CommandError> {
    const OFFICIAL: [&str; 4] = [
        "https://www.microsoft.com/link",
        "https://microsoft.com/link",
        "https://www.microsoft.com/devicelogin",
        "https://microsoft.com/devicelogin",
    ];
    if OFFICIAL.contains(&uri) {
        Ok(uri)
    } else {
        Err(CommandError::new(
            ErrorCode::InvalidArgument,
            "the authorization attempt did not return an official Microsoft device page",
        ))
    }
}

#[tauri::command]
pub async fn open_auth_verification(
    app: AppHandle,
    attempt_id: String,
) -> Result<(), CommandError> {
    let snapshot = with_service(app, move |service| {
        service.auth_status(&AuthAttemptTargetRequest { attempt_id })
    })
    .await?;
    let uri = official_verification_uri(&snapshot.verification_uri)?;
    tauri_plugin_opener::open_url(uri, None::<&str>).map_err(|error| {
        CommandError::new(
            ErrorCode::AuthFailed,
            format!("cannot open the Microsoft verification page: {error}"),
        )
    })
}
