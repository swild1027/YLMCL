//! ARCH-BOUNDARY(accounts transport): AppService owns authentication and accounts.
//! The shell exposes fixed commands for the current authorization attempt.
use tauri::{AppHandle, Manager};
use ylmcl_app::AppService;
use ylmcl_contract::{
    AccountTargetRequest, AccountsResponse, AuthAttemptSnapshot, AuthAttemptTargetRequest,
    AuthState, CommandError, ErrorCode, LittleSkinLogin, SelectLittleSkinProfileRequest,
    StartAuthRequest, StartLittleSkinRequest,
};

#[cfg(windows)]
mod clipboard;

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

fn waiting_verification_uri(snapshot: &AuthAttemptSnapshot) -> Result<&str, CommandError> {
    if snapshot.state != AuthState::WaitingForUser {
        return Err(CommandError::invalid_argument(
            "本次微软授权已不再等待输入代码。",
        ));
    }
    official_verification_uri(&snapshot.verification_uri)
}

#[tauri::command]
pub async fn copy_auth_code(
    window: tauri::WebviewWindow,
    attempt_id: String,
) -> Result<(), CommandError> {
    #[cfg(windows)]
    {
        let error = |cause| {
            CommandError::new(
                ErrorCode::AuthFailed,
                format!("无法复制微软授权代码：{cause}"),
            )
        };
        let hwnd = window.hwnd().map_err(|cause| error(cause.to_string()))?.0 as isize;
        with_service(window.app_handle().clone(), move |service| {
            let snapshot = service.auth_status(&AuthAttemptTargetRequest { attempt_id })?;
            waiting_verification_uri(&snapshot)?;
            if snapshot.user_code.trim().is_empty() || snapshot.user_code.contains('\0') {
                return Err(CommandError::invalid_argument("本次授权没有可复制的代码。"));
            }
            clipboard::write_code(hwnd, &snapshot.user_code)
                .map_err(|cause| error(cause.to_string()))
        })
        .await
    }
    #[cfg(not(windows))]
    {
        let _ = (window, attempt_id);
        Err(CommandError::invalid_argument("请手动选择并复制代码。"))
    }
}

#[tauri::command]
pub async fn open_auth_verification(
    app: AppHandle,
    attempt_id: String,
) -> Result<(), CommandError> {
    with_service(app, move |service| {
        let snapshot = service.auth_status(&AuthAttemptTargetRequest { attempt_id })?;
        let uri = waiting_verification_uri(&snapshot)?;
        tauri_plugin_opener::open_url(uri, None::<&str>).map_err(|error| {
            CommandError::new(
                ErrorCode::AuthFailed,
                format!("cannot open the Microsoft verification page: {error}"),
            )
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verification_actions_require_an_attempt_waiting_on_an_official_page() {
        let mut snapshot = AuthAttemptSnapshot {
            attempt_id: "fixture".into(),
            state: AuthState::WaitingForUser,
            user_code: "TEST-CODE".into(),
            verification_uri: "https://www.microsoft.com/link".into(),
            expires_in_seconds: 900,
            interval_seconds: 5,
            account: None,
            error: None,
        };
        assert!(waiting_verification_uri(&snapshot).is_ok());
        for state in [
            AuthState::Verifying,
            AuthState::Succeeded,
            AuthState::Expired,
            AuthState::Cancelled,
        ] {
            snapshot.state = state;
            assert!(waiting_verification_uri(&snapshot).is_err());
        }
        snapshot.state = AuthState::WaitingForUser;
        snapshot.verification_uri = "https://example.test/link".into();
        assert!(waiting_verification_uri(&snapshot).is_err());
    }
}
