//! ARCH-BOUNDARY(transport): Fixed invoke names, Rust DTOs and AppService only.
//! camelCase outer invoke arguments are Tauri adaptation; DTO payloads stay snake_case.
//! Channel loss/unsubscribe ends observation, never the business job.
//! Transport-only adapters. All job state and installation live in AppService.
use tauri::ipc::Channel;
use tauri::State;

use crate::ShellPaths;
use ylmcl_app::{AppService, JobEvent};
use ylmcl_contract::{
    CancelResponse, CatalogSnapshot, CommandError, ComponentCatalogRequest, GameCatalogRequest,
    GameCatalogSnapshot, ImportModpackResponse, JobEventDto, JobStatusSnapshot,
    ListVersionsResponse, ModpackInstallRequest, ResourceFilesRequest, ResourceFilesResponse,
    ResourceHandleRequest, ResourceInstallRequest, ResourceInstallResponse,
    ResourceInstalledResponse, ResourceQuery, ResourceQueryResult, ResourceReceipt,
    ResourceSetEnabledRequest, StartInstallRequest, StartInstallResponse,
};

#[tauri::command]
pub async fn list_versions(
    service: State<'_, AppService>,
) -> Result<ListVersionsResponse, CommandError> {
    service.list_versions().await
}

#[tauri::command]
pub async fn list_game_catalog(
    service: State<'_, AppService>,
    request: GameCatalogRequest,
) -> Result<GameCatalogSnapshot, CommandError> {
    service.game_catalog(request).await
}

#[tauri::command]
pub async fn query_component_catalog(
    service: State<'_, AppService>,
    request: ComponentCatalogRequest,
) -> Result<CatalogSnapshot, CommandError> {
    service.component_catalog(request).await
}

#[tauri::command]
pub async fn configure_curseforge(
    service: State<'_, AppService>,
    key: String,
) -> Result<(), CommandError> {
    service.configure_curseforge(&key).await
}

#[tauri::command]
pub async fn search_resources(
    service: State<'_, AppService>,
    request: ResourceQuery,
) -> Result<ResourceQueryResult, CommandError> {
    service.search_resources(request).await
}

#[tauri::command]
pub async fn list_resource_files(
    service: State<'_, AppService>,
    request: ResourceFilesRequest,
) -> Result<ResourceFilesResponse, CommandError> {
    service.list_resource_files(request).await
}

#[tauri::command]
pub async fn install_resource_file(
    service: State<'_, AppService>,
    request: ResourceInstallRequest,
    on_progress: Channel<ylmcl_contract::PackImportUpdate>,
) -> Result<ResourceInstallResponse, CommandError> {
    service
        .observe_pack_import(
            move |update| {
                let _ = on_progress.send(update);
            },
            service.install_resource(request),
        )
        .await
}

#[tauri::command]
pub fn control_download(
    service: State<'_, AppService>,
    id: String,
    action: ylmcl_contract::DownloadAction,
) -> Result<bool, CommandError> {
    service.control_download(&id, action)
}

#[tauri::command]
pub async fn list_installed_resources(
    app: tauri::AppHandle,
    instance_id: String,
) -> Result<ResourceInstalledResponse, CommandError> {
    crate::instances::with_service(app, move |service| {
        service.list_installed_resources(&instance_id)
    })
    .await
}
#[tauri::command]
pub async fn list_resource_worlds(
    app: tauri::AppHandle,
    instance_id: String,
) -> Result<Vec<String>, CommandError> {
    crate::instances::with_service(app, move |service| {
        service.list_resource_worlds(&instance_id)
    })
    .await
}
#[tauri::command]
pub async fn set_resource_enabled(
    app: tauri::AppHandle,
    request: ResourceSetEnabledRequest,
) -> Result<ResourceReceipt, CommandError> {
    crate::instances::with_service(app, move |service| service.set_resource_enabled(request)).await
}
#[tauri::command]
pub async fn remove_resource_file(
    app: tauri::AppHandle,
    request: ResourceHandleRequest,
) -> Result<ResourceInstalledResponse, CommandError> {
    crate::instances::with_service(app, move |service| service.remove_resource(request)).await
}

#[tauri::command]
pub async fn start_install(
    service: State<'_, AppService>,
    request: StartInstallRequest,
) -> Result<StartInstallResponse, CommandError> {
    service.start_install(request)
}

#[tauri::command]
pub fn cancel(
    service: State<'_, AppService>,
    job_id: String,
) -> Result<CancelResponse, CommandError> {
    service.cancel(&job_id)
}

#[tauri::command]
pub fn status(
    service: State<'_, AppService>,
    job_id: String,
) -> Result<JobStatusSnapshot, CommandError> {
    service.status(&job_id)
}

/// Stream one job's events over a Tauri channel.
///
/// A channel, not `emit`: the stream is per-window, per-subscription, ordered,
/// and ends with exactly one `Finished`. The command returns once that terminal
/// message is delivered or the webview stops listening, so an exited page
/// cannot leave a task behind forever.
#[tauri::command]
pub async fn subscribe_job(
    service: State<'_, AppService>,
    job_id: String,
    on_event: Channel<JobEventDto>,
    window: tauri::WebviewWindow,
    subscriptions: State<'_, crate::subscriptions::Subscriptions>,
    subscription_id: u64,
) -> Result<(), CommandError> {
    let mut receiver = service.subscribe();
    service.status(&job_id)?;
    let (mut cancelled, _guard) = subscriptions.open(window.label(), subscription_id)?;
    let terminal = service.wait(&job_id);
    tokio::pin!(terminal);
    loop {
        if *cancelled.borrow() {
            return Ok(());
        }
        let received = tokio::select! {
            _ = cancelled.changed() => return Ok(()),
            result = &mut terminal => {
                let event = JobEvent::Finished { job_id: job_id.clone(), outcome: result? };
                let _ = on_event.send(service.job_event_dto(&event));
                return Ok(());
            },
            event = receiver.recv() => event,
        };
        match received {
            Ok(event) => {
                let event_job = match &event {
                    JobEvent::Progress { job_id, .. }
                    | JobEvent::ProgressDropped { job_id, .. }
                    | JobEvent::Finished { job_id, .. } => job_id,
                };
                if event_job != &job_id {
                    continue;
                }
                let dto = service.job_event_dto(&event);
                let terminal = matches!(dto, JobEventDto::Finished { .. });
                if on_event.send(dto).is_err() {
                    // The page stopped listening; stop producing for it.
                    return Ok(());
                }
                if terminal {
                    return Ok(());
                }
            }
            // The channel lagged behind the broadcast queue: tell the shell how
            // many events it missed instead of silently skipping them.
            Err(tokio::sync::broadcast::error::RecvError::Lagged(missed)) => {
                if on_event
                    .send(JobEventDto::ProgressDropped {
                        job_id: job_id.clone(),
                        dropped: missed,
                    })
                    .is_err()
                {
                    return Ok(());
                }
            }
            Err(tokio::sync::broadcast::error::RecvError::Closed) => return Ok(()),
        }
    }
}

/// The shell's resolved data directory, so the UI can show where it writes
/// instead of guessing (portable `data-rust` or `%APPDATA%\YLMCL-rust`).
#[tauri::command]
pub fn data_directory(paths: State<'_, ShellPaths>) -> String {
    paths.data_dir.to_string_lossy().into_owned()
}

#[tauri::command]
pub fn unsubscribe_job(
    window: tauri::WebviewWindow,
    subscriptions: State<'_, crate::subscriptions::Subscriptions>,
    subscription_id: u64,
) {
    subscriptions.cancel(window.label(), subscription_id);
}

#[cfg(test)]
mod catalog_tests {
    #[test]
    fn catalog_command_names_match_contract() {
        assert_eq!(
            stringify!(list_game_catalog),
            ylmcl_contract::CATALOG_GAME_COMMAND
        );
        assert_eq!(
            stringify!(query_component_catalog),
            ylmcl_contract::CATALOG_COMPONENT_COMMAND
        );
        assert_eq!(
            stringify!(list_resource_worlds),
            ylmcl_contract::RESOURCE_WORLDS_COMMAND
        );
    }
}

#[tauri::command]
pub async fn install_modpack(
    service: State<'_, AppService>,
    request: ModpackInstallRequest,
    on_progress: tauri::ipc::Channel<ylmcl_contract::PackImportUpdate>,
) -> Result<ImportModpackResponse, CommandError> {
    service
        .observe_pack_import(
            move |update| {
                let _ = on_progress.send(update);
            },
            service.install_modpack(request),
        )
        .await
}
