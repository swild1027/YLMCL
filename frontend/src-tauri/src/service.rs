//! ARCH-BOUNDARY(transport): Fixed invoke names, Rust DTOs and AppService only.
//! camelCase outer invoke arguments are Tauri adaptation; DTO payloads stay snake_case.
//! Channel loss/unsubscribe ends observation, never the business job.
//! Transport-only adapters. All job state and installation live in AppService.
use std::{collections::VecDeque, time::Duration};
use tauri::ipc::Channel;
use tauri::State;
use ylmcl_app::install_events::{event_class, EventClass};

use crate::ShellPaths;
use ylmcl_app::{AppService, JobEvent};
use ylmcl_contract::{
    CancelResponse, CatalogSnapshot, CommandError, ComponentCatalogRequest, GameCatalogRequest,
    GameCatalogSnapshot, JobEventDto, JobStatusSnapshot, ListVersionsResponse,
    ResourceFilesRequest, ResourceFilesResponse, ResourceHandleRequest, ResourceInstalledResponse,
    ResourceQuery, ResourceQueryResult, ResourceToggleOutcome, ResourceSetEnabledRequest,
};

type CatalogLane = (String, Option<&'static str>);

#[derive(Default)]
pub(crate) struct CatalogQueries(
    std::sync::Mutex<std::collections::HashMap<CatalogLane, tokio::sync::oneshot::Sender<()>>>,
);

impl CatalogQueries {
    pub(crate) fn close(&self, window: &str) {
        self.0
            .lock()
            .unwrap()
            .retain(|(label, _), _| label != window);
    }
}

#[tauri::command]
pub async fn list_versions(
    service: State<'_, std::sync::Arc<AppService>>,
) -> Result<ListVersionsResponse, CommandError> {
    service.list_versions().await
}

#[tauri::command]
pub async fn list_game_catalog(
    service: State<'_, std::sync::Arc<AppService>>,
    request: GameCatalogRequest,
) -> Result<GameCatalogSnapshot, CommandError> {
    service.game_catalog(request).await
}

#[tauri::command]
pub async fn query_component_catalog(
    service: State<'_, std::sync::Arc<AppService>>,
    window: tauri::WebviewWindow,
    queries: State<'_, CatalogQueries>,
    request: ComponentCatalogRequest,
) -> Result<CatalogSnapshot, CommandError> {
    // A newer game cancels only the superseded lookup for the same loader.
    let lane = match request.component_ids.as_slice() {
        [id] => ["fabric", "forge", "neoforge"]
            .into_iter()
            .find(|known| *known == id),
        _ => None,
    };
    let (stop, cancelled) = tokio::sync::oneshot::channel();
    queries
        .0
        .lock()
        .unwrap()
        .insert((window.label().to_owned(), lane), stop);
    tokio::select! {
        biased;
        _ = cancelled => Err(CommandError::new(ylmcl_contract::ErrorCode::Cancelled, "component selection changed")),
        result = service.component_catalog(request) => result,
    }
}

#[tauri::command]
pub async fn configure_curseforge(
    service: State<'_, std::sync::Arc<AppService>>,
    key: String,
) -> Result<(), CommandError> {
    service.configure_curseforge(&key).await
}

#[tauri::command]
pub async fn search_resources(
    service: State<'_, std::sync::Arc<AppService>>,
    request: ResourceQuery,
) -> Result<ResourceQueryResult, CommandError> {
    service.search_resources(request).await
}

#[tauri::command]
pub async fn list_resource_files(
    service: State<'_, std::sync::Arc<AppService>>,
    request: ResourceFilesRequest,
) -> Result<ResourceFilesResponse, CommandError> {
    service.list_resource_files(request).await
}

#[tauri::command]
pub fn control_download(
    service: State<'_, std::sync::Arc<AppService>>,
    id: String,
    action: ylmcl_contract::DownloadAction,
) -> Result<bool, CommandError> {
    service.control_download(&id, action)
}

#[tauri::command]
pub async fn check_resource_file(
    app: tauri::AppHandle,
    request: ResourceHandleRequest,
) -> Result<ylmcl_contract::ResourceFileCheck, CommandError> {
    crate::instances::with_service(app, move |service| service.check_resource_file(request)).await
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
) -> Result<ResourceToggleOutcome, CommandError> {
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
pub fn cancel(
    service: State<'_, std::sync::Arc<AppService>>,
    job_id: String,
) -> Result<CancelResponse, CommandError> {
    service.cancel(&job_id)
}

#[tauri::command]
pub fn status(
    service: State<'_, std::sync::Arc<AppService>>,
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
    service: State<'_, std::sync::Arc<AppService>>,
    job_id: String,
    on_event: Channel<Vec<JobEventDto>>,
    window: tauri::WebviewWindow,
    subscriptions: State<'_, crate::subscriptions::Subscriptions>,
    subscription_id: u64,
) -> Result<(), CommandError> {
    let mut receiver = service.subscribe();
    service.status(&job_id)?;
    let (mut cancelled, _guard) = subscriptions.open(window.label(), subscription_id)?;
    let terminal = service.wait(&job_id);
    tokio::pin!(terminal);
    let mut pending = VecDeque::with_capacity(JOB_BATCH_LIMIT);
    let mut dropped = 0u64;
    let mut deadline = tokio::time::Instant::now() + job_batch_delay(0, 0);
    loop {
        if *cancelled.borrow() {
            return Ok(());
        }
        let received = tokio::select! {
            biased;
            _ = cancelled.changed() => return Ok(()),
            result = &mut terminal => {
                let event = JobEvent::Finished { job_id: job_id.clone(), outcome: result? };
                let mut batch = drain_events(&service, &mut pending, &mut dropped, &job_id);
                batch.push(service.job_event_dto(&event));
                let _ = on_event.send(batch);
                return Ok(());
            },
            _ = tokio::time::sleep_until(deadline), if !pending.is_empty() || dropped != 0 => {
                let delay = job_batch_delay(pending.len(), dropped);
                if on_event.send(drain_events(&service, &mut pending, &mut dropped, &job_id)).is_err() { return Ok(()); }
                deadline = tokio::time::Instant::now() + delay;
                continue;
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
                match event {
                    JobEvent::Finished { .. } => {
                        let mut batch = drain_events(&service, &mut pending, &mut dropped, &job_id);
                        batch.push(service.job_event_dto(&event));
                        let _ = on_event.send(batch);
                        return Ok(());
                    }
                    JobEvent::ProgressDropped { dropped: lost, .. } => {
                        dropped = dropped.saturating_add(lost);
                    }
                    JobEvent::Progress { .. } => {
                        if pending.len() == JOB_BATCH_LIMIT {
                            if let Some(index) = pending.iter().position(sampled_progress) {
                                pending.remove(index);
                                dropped = dropped.saturating_add(1);
                            } else if sampled_progress(&event) {
                                dropped = dropped.saturating_add(1);
                                continue;
                            } else {
                                let batch =
                                    drain_events(&service, &mut pending, &mut dropped, &job_id);
                                if on_event.send(batch).is_err() {
                                    return Ok(());
                                }
                                deadline = tokio::time::Instant::now() + job_batch_delay(0, 0);
                            }
                        }
                        pending.push_back(event);
                    }
                }
            }
            // The channel lagged behind the broadcast queue: tell the shell how
            // many events it missed instead of silently skipping them.
            Err(tokio::sync::broadcast::error::RecvError::Lagged(missed)) => {
                dropped = dropped.saturating_add(missed);
            }
            Err(tokio::sync::broadcast::error::RecvError::Closed) => return Ok(()),
        }
    }
}

const JOB_BATCH_LIMIT: usize = 64;

fn sampled_progress(event: &JobEvent) -> bool {
    matches!(event, JobEvent::Progress { event, .. } if event_class(event) == EventClass::Progress)
}

fn job_batch_delay(queued: usize, dropped: u64) -> Duration {
    // Keep sparse updates responsive. Under sustained backlog, reduce the
    // number of WebView callbacks rather than shipping every intermediate step.
    Duration::from_millis(if dropped > 0 || queued == JOB_BATCH_LIMIT {
        132
    } else if queued >= JOB_BATCH_LIMIT / 2 {
        66
    } else {
        33
    })
}

fn drain_events(
    service: &AppService,
    pending: &mut VecDeque<JobEvent>,
    dropped: &mut u64,
    job: &str,
) -> Vec<JobEventDto> {
    let mut batch = Vec::with_capacity(pending.len() + 1);
    if *dropped != 0 {
        batch.push(JobEventDto::ProgressDropped {
            job_id: job.to_owned(),
            dropped: std::mem::take(dropped),
        });
    }
    batch.extend(pending.drain(..).map(|event| service.job_event_dto(&event)));
    batch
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
    fn job_batch_cadence_slows_under_pressure_and_recovers() {
        use super::{job_batch_delay, JOB_BATCH_LIMIT};
        assert_eq!(job_batch_delay(1, 0).as_millis(), 33);
        assert_eq!(job_batch_delay(JOB_BATCH_LIMIT / 2, 0).as_millis(), 66);
        assert_eq!(job_batch_delay(JOB_BATCH_LIMIT, 0).as_millis(), 132);
        assert_eq!(job_batch_delay(0, 3).as_millis(), 132);
        assert_eq!(job_batch_delay(2, 0).as_millis(), 33);
    }

    #[test]
    fn job_phase_changes_are_not_sampled_as_file_progress() {
        use super::{sampled_progress, JobEvent};
        use ylmcl_app::install_events::{InstallEvent, InstallState};
        let phase = JobEvent::Progress {
            job_id: "install".into(),
            event: InstallEvent::StateChanged(InstallState::Planning),
        };
        assert!(!sampled_progress(&phase));
    }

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
