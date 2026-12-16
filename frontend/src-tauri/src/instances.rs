//! ARCH-BOUNDARY(instances transport): Delegate identity/config/locks to AppService.
//! spawn_blocking isolates filesystem IO, not a second persistence or validation layer.
//! Fixed instance commands; persistence and identity belong to AppService.
use std::path::PathBuf;

use tauri::{AppHandle, Manager};
use ylmcl_app::AppService;
use ylmcl_contract::{
    CommandError, CreateAndInstallRequest, CreateAndInstallResponse, CreateInstanceRequest,
    ErrorCode, InstanceSummary, LauncherStateDto, ListInstancesResponse, RenameInstanceRequest,
    SelectInstanceRequest, SetInstanceIsolationRequest, SetInstanceLoaderRequest,
    SetLauncherIsolationRequest, SetLauncherSettingsRequest, StartInstallResponse,
};

// Persistence performs filesystem IO; keep it off the window thread and
// async executor workers. This closure is internal, never an IPC argument.
pub(crate) async fn with_service<T: Send + 'static>(
    app: AppHandle,
    operation: impl FnOnce(&AppService) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        operation(&app.state::<std::sync::Arc<AppService>>())
    })
    .await
    .map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("desktop instance worker failed: {error}"),
        )
    })?
}

#[tauri::command]
pub async fn create_and_install(
    app: AppHandle,
    request: CreateAndInstallRequest,
) -> Result<CreateAndInstallResponse, CommandError> {
    with_service(app, move |service| service.create_and_install(request)).await
}

#[tauri::command]
pub async fn create_instance(
    app: AppHandle,
    request: CreateInstanceRequest,
) -> Result<InstanceSummary, CommandError> {
    with_service(app, move |service| service.create_instance(request)).await
}

#[tauri::command]
pub async fn list_instances(app: AppHandle) -> Result<ListInstancesResponse, CommandError> {
    app.state::<std::sync::Arc<AppService>>()
        .open_instances()
        .await
}

#[tauri::command]
pub async fn rename_instance(
    app: AppHandle,
    request: RenameInstanceRequest,
) -> Result<InstanceSummary, CommandError> {
    with_service(app, move |service| service.rename_instance(request)).await
}

#[tauri::command]
pub async fn select_instance(
    app: AppHandle,
    request: SelectInstanceRequest,
) -> Result<LauncherStateDto, CommandError> {
    with_service(app, move |service| service.select_instance(request)).await
}

#[tauri::command]
pub async fn set_instance_isolation(
    app: AppHandle,
    request: SetInstanceIsolationRequest,
) -> Result<InstanceSummary, CommandError> {
    with_service(app, move |service| service.set_instance_isolation(request)).await
}

#[tauri::command]
pub async fn set_launcher_isolation_policy(
    app: AppHandle,
    request: SetLauncherIsolationRequest,
) -> Result<LauncherStateDto, CommandError> {
    with_service(app, move |service| {
        service.set_launcher_isolation_policy(request)
    })
    .await
}

#[tauri::command]
pub async fn set_launcher_settings(
    app: AppHandle,
    request: SetLauncherSettingsRequest,
) -> Result<LauncherStateDto, CommandError> {
    with_service(app, move |service| service.set_launcher_settings(request)).await
}

#[tauri::command]
pub async fn host_memory_capacity(
    app: AppHandle,
) -> Result<ylmcl_contract::HostMemoryCapacity, CommandError> {
    with_service(app, |service| service.host_memory_capacity()).await
}

#[tauri::command]
pub async fn get_launch_defaults(
    app: AppHandle,
) -> Result<ylmcl_contract::LaunchDefaults, CommandError> {
    with_service(app, |service| service.launch_defaults()).await
}
#[tauri::command]
pub async fn save_launch_defaults(
    app: AppHandle,
    defaults: ylmcl_contract::LaunchDefaults,
    expected: ylmcl_contract::LaunchDefaults,
) -> Result<(), CommandError> {
    with_service(app, move |service| {
        service.save_launch_defaults(defaults, expected)
    })
    .await
}

#[tauri::command]
pub async fn launcher_state(app: AppHandle) -> Result<LauncherStateDto, CommandError> {
    with_service(app, |service| service.launcher_state()).await
}

#[tauri::command]
pub async fn start_instance_install(
    app: AppHandle,
    instance_id: String,
    installer_java: Option<String>,
    installer_sha1: Option<String>,
) -> Result<StartInstallResponse, CommandError> {
    with_service(app, move |service| {
        // The instance document owns version, directory and loader. Only the
        // explicit installer overrides come from this transport request.
        let mut request = ylmcl_contract::StartInstallRequest::for_instance(instance_id);
        request.installer_java = installer_java.map(PathBuf::from);
        request.installer_sha1 = installer_sha1;
        service.start_install(request)
    })
    .await
}

#[tauri::command]
pub async fn set_instance_loader(
    app: AppHandle,
    request: SetInstanceLoaderRequest,
) -> Result<InstanceSummary, CommandError> {
    with_service(app, move |service| service.set_instance_loader(request)).await
}

#[tauri::command]
pub async fn update_instance_config(
    app: AppHandle,
    request: ylmcl_contract::UpdateInstanceConfigRequest,
) -> Result<InstanceSummary, CommandError> {
    with_service(app, move |service| service.update_instance_config(request)).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn launch_instance(
    app: AppHandle,
    webview: tauri::Webview,
    instance_id: String,
    attempt_id: Option<String>,
    resume_missing_java: Option<bool>,
    account_id: Option<String>,
    local_server_port: Option<u16>,
    download_java: Option<bool>,
    force_java: Option<std::path::PathBuf>,
    close_after_window: Option<bool>,
    minimize_after_window: Option<bool>,
    on_progress: Option<tauri::ipc::JavaScriptChannelId>,
) -> Result<ylmcl_contract::LaunchReport, CommandError> {
    let launcher_size = webview
        .window()
        .inner_size()
        .ok()
        .map(|s| (s.width, s.height));
    let progress = on_progress.map(|id| id.channel_on(webview));
    let service_app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut request = ylmcl_contract::LaunchRequest::for_instance(instance_id.clone());
        request.attempt_id = attempt_id;
        request.launcher_size = launcher_size;
        request.resume_missing_java = resume_missing_java.unwrap_or(false);
        request.account_id = account_id;
        request.local_server_port = local_server_port;
        let (settled, finished) = tokio::sync::oneshot::channel();
        let observe = move |stage| {
            if let Some(channel) = &progress {
                let _ = channel.send(stage);
            }
        };
        let report = service_app
            .state::<std::sync::Arc<AppService>>()
            .launch_desktop_observed(
                request,
                download_java.unwrap_or(false),
                force_java,
                Some(settled),
                &observe,
            )
            .await?;
        let owner = report.instance_id.clone().zip(report.session_id.clone());
        let service = service_app
            .state::<std::sync::Arc<AppService>>()
            .inner()
            .clone();
        let observe_window = move |stage| {
            if let Some((instance, session)) = &owner {
                if let Err(e) = service.record_window_observation(instance, session, stage) {
                    eprintln!("window observation not persisted: {}", e.message);
                }
                if stage == ylmcl_contract::LaunchStage::WindowReady && instance == &instance_id {
                    if let Err(e) = service.remember_game_window(instance) {
                        eprintln!("could not remember opened game: {}", e.message);
                    }
                }
            }
            observe(stage);
        };
        #[cfg(windows)]
        if report.state == ylmcl_contract::LaunchState::ProcessStarted {
            observe_window(ylmcl_contract::LaunchStage::WaitingForWindow);
            crate::window_memory::watch_game(
                service_app,
                report.pid,
                close_after_window.unwrap_or(true),
                minimize_after_window.unwrap_or(false),
                finished,
                observe_window,
            );
        }
        #[cfg(not(windows))]
        {
            let _ = (close_after_window, minimize_after_window);
            drop(finished);
            observe_window(ylmcl_contract::LaunchStage::WindowDetectionUnavailable);
        }
        Ok(report)
    })
    .await
    .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?
}

#[tauri::command]
pub async fn list_instance_sessions(
    app: AppHandle,
    instance_id: String,
) -> Result<ylmcl_contract::ListSessionsResponse, CommandError> {
    with_service(app, move |service| {
        service.list_instance_sessions(&instance_id)
    })
    .await
}

#[tauri::command]
pub async fn instance_log_tail(
    app: AppHandle,
    instance_id: String,
    session_id: Option<String>,
) -> Result<String, CommandError> {
    with_service(app, move |service| {
        service.session_log_tail(&instance_id, session_id.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn launch_attempts(
    app: AppHandle,
    instance_id: String,
) -> Result<Vec<ylmcl_contract::LaunchAttempt>, CommandError> {
    with_service(app, move |service| service.launch_attempts(&instance_id)).await
}

#[tauri::command]
pub async fn set_play_note(
    app: AppHandle,
    instance_id: String,
    previous: Option<String>,
    note: Option<String>,
) -> Result<ylmcl_contract::VersionSettingsResponse, CommandError> {
    with_service(app, move |s| s.set_play_note(&instance_id, previous, note)).await
}

#[tauri::command]
pub async fn resource_bookmarks(
    app: AppHandle,
    instance_id: Option<String>,
    category: ylmcl_contract::AcquisitionCategory,
) -> Result<Vec<ylmcl_contract::ResourceProject>, CommandError> {
    with_service(app, move |service| {
        service.resource_bookmarks(instance_id.as_deref(), category)
    })
    .await
}

#[tauri::command]
pub async fn set_resource_bookmark(
    app: AppHandle,
    instance_id: Option<String>,
    category: ylmcl_contract::AcquisitionCategory,
    project: ylmcl_contract::ResourceProject,
    saved: bool,
) -> Result<(), CommandError> {
    with_service(app, move |service| {
        service.set_resource_bookmark(instance_id.as_deref(), category, project, saved)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use ylmcl_app::AppConfig;

    #[test]
    fn instances_reopen_with_stable_identity_and_selection_without_a_window() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("desktop-instances-{}-{unique}", std::process::id()));
        let config = AppConfig {
            data_dir: Some(data_dir),
            ..Default::default()
        };
        let original = {
            let service = AppService::new(config.clone()).unwrap();
            let original = service
                .create_instance(CreateInstanceRequest::new("Before rename", "1.20.1"))
                .unwrap();
            service
                .select_instance(SelectInstanceRequest {
                    instance_id: original.id.clone(),
                })
                .unwrap();
            service
                .rename_instance(RenameInstanceRequest {
                    instance_id: original.id.clone(),
                    name: "After rename".into(),
                })
                .unwrap();
            original
        };
        let reopened = AppService::new(config).unwrap().list_instances().unwrap();
        assert!(reopened.issues.is_empty());
        assert_eq!(reopened.instances.len(), 1);
        let actual = &reopened.instances[0];
        assert_eq!(actual.id, original.id);
        assert_eq!(actual.game_dir, original.game_dir);
        assert_eq!(actual.identity, original.identity);
        assert_eq!(actual.name, "After rename");
        assert!(actual.selected);
        assert_eq!(
            reopened.selected_instance_id.as_deref(),
            Some(original.id.as_str())
        );
        assert!(!actual.installed);
    }
}
