//! One job's install pipeline: metadata, plan, asset index, orchestrator.
//!
//! Everything below happens inside the job, once. The CLI does not fetch the
//! manifest, parse the version document or download the asset index itself; it
//! hands a request to the service and prints the events and the outcome.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::{broadcast, mpsc};
use ylmcl_contract::{
    CommandError, ConcurrencyLimit, ErrorCode, EventCoalescer, PushOutcome, SourceMode,
    StartInstallRequest,
};
use ylmcl_core::{
    apply_asset_index, resolve_install_plan, resolve_instance_document, ChecksumPolicy,
    InstallRequest, InstanceOverrides, LaunchProfile, LoaderSelection, PlanPaths, RuleEnvironment,
    VersionGraph,
};
use ylmcl_download::{CancelToken, DownloadManager, DownloadSourceMode};
use ylmcl_orchestrator::{
    AdaptiveConfig, HttpSidecarResolver, InstallEvent, InstallInput, InstallOptions,
    InstallOrchestrator, OrchestratorConfig, OrchestratorError,
};

use crate::job::Job;
use crate::{AppConfig, JobEvent, JobOutcome};

/// The per-request values, with service defaults applied and invalid values
/// rejected once, at the boundary.
pub(crate) struct Settings {
    pub(crate) root: PathBuf,
    pub(crate) version: String,
    pub(crate) cache: Option<PathBuf>,
    pub(crate) concurrency: ConcurrencyLimit,
    pub(crate) source_mode: SourceMode,
}

impl Settings {
    pub(crate) fn resolve(
        config: &AppConfig,
        request: &StartInstallRequest,
    ) -> Result<Self, CommandError> {
        let version = request.version.trim();
        if version.is_empty() {
            return Err(CommandError::invalid_argument("version must not be empty"));
        }
        if request.game_dir.as_os_str().is_empty() {
            return Err(CommandError::invalid_argument("game_dir must not be empty"));
        }
        let concurrency = request.concurrency.unwrap_or(config.default_concurrency);
        if let ConcurrencyLimit::Fixed { level } = concurrency {
            if !(1..=256).contains(&level) {
                return Err(CommandError::invalid_argument(format!(
                    "concurrency must be between 1 and 256, got {level}"
                )));
            }
        }
        Ok(Self {
            root: request.game_dir.clone(),
            version: version.to_string(),
            cache: request.cache.clone().or_else(|| config.cache.clone()),
            concurrency,
            source_mode: request.source_mode.unwrap_or(config.default_source_mode),
        })
    }
}

impl AppConfig {
    /// Compose the orchestrator settings for one job. A fixed concurrency drives
    /// both limiters and has no controller; a guardrail profile owns an
    /// adaptive controller. Each job builds its own orchestrator, so these
    /// settings (and the failure circuit inside it) are per job.
    fn orchestrator_config(&self, settings: &Settings) -> OrchestratorConfig {
        let mut config = OrchestratorConfig {
            verify_existing: self.verify_existing,
            keep_resumable_parts: self.keep_resumable_parts,
            lock_timeout: self.lock_timeout,
            download_cache: settings.cache.clone(),
            asset_base_url: self.assets_base_url.clone(),
            cache_gc: self.cache_gc.clone(),
            cache_lock_timeout: self.cache_lock_timeout,
            ..OrchestratorConfig::default()
        };
        config.download.source_mode = download_source(settings.source_mode);
        config.download.verbose = self.verbose;
        match settings.concurrency {
            ConcurrencyLimit::Fixed { level } => {
                config.max_concurrency = level;
                config.download.concurrency = level;
                config.adaptive = None;
            }
            ConcurrencyLimit::Guarded | ConcurrencyLimit::Auto => {
                let adaptive = match settings.concurrency {
                    ConcurrencyLimit::Guarded => AdaptiveConfig::guarded(),
                    _ => AdaptiveConfig::default(),
                };
                config.download.concurrency = adaptive.max;
                config.max_concurrency = adaptive.max;
                config.adaptive = Some(adaptive);
            }
        }
        config
    }
}

fn download_source(mode: SourceMode) -> DownloadSourceMode {
    match mode {
        SourceMode::Auto => DownloadSourceMode::Auto,
        SourceMode::Official => DownloadSourceMode::Official,
        SourceMode::Bmclapi => DownloadSourceMode::Bmclapi,
    }
}

/// How often a cancellation watcher re-reads the flag. CancelToken is an
/// atomic flag without a notification hook, so the pipeline polls it while it
/// waits on network work; 25 ms keeps a cancelled job from sitting through a
/// 60 s metadata timeout.
const CANCEL_POLL: Duration = Duration::from_millis(25);

fn cancellation_error(stage: &str) -> CommandError {
    CommandError::new(
        ErrorCode::Cancelled,
        format!("the install was cancelled {stage}"),
    )
}

async fn wait_for_cancel(cancel: &CancelToken) {
    while !cancel.is_cancelled() {
        tokio::time::sleep(CANCEL_POLL).await;
    }
}

fn check_cancel(cancel: &CancelToken, stage: &str) -> Result<(), CommandError> {
    if cancel.is_cancelled() {
        Err(cancellation_error(stage))
    } else {
        Ok(())
    }
}

/// One metadata request that stops as soon as the job is cancelled. Dropping
/// the request future aborts the in-flight HTTP exchange, so a cancelled job
/// does not wait out the client timeout.
async fn fetch_json_cancellable(
    client: &reqwest::Client,
    url: &str,
    cancel: &CancelToken,
) -> Result<serde_json::Value, CommandError> {
    check_cancel(cancel, "before a metadata request")?;
    tokio::select! {
        biased;
        _ = wait_for_cancel(cancel) => Err(cancellation_error("while fetching metadata")),
        result = crate::metadata::fetch_json(client, url) => result,
    }
}

fn prepare_game_dir(path: &std::path::Path) -> Result<PathBuf, CommandError> {
    std::fs::create_dir_all(path).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot create game directory {}: {error}", path.display()),
        )
    })?;
    Ok(std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// Fetch metadata, resolve the plan and the asset index, and build the one
/// orchestrator this job uses.
async fn prepare(
    client: &reqwest::Client,
    config: &AppConfig,
    settings: &Settings,
    cancel: &CancelToken,
) -> Result<(InstallOrchestrator, InstallInput), CommandError> {
    let game_dir = prepare_game_dir(&settings.root)?;
    let manifest = fetch_json_cancellable(client, &config.manifest_url, cancel).await?;
    let version_url = crate::metadata::manifest_version_url(&manifest, &settings.version)?;
    check_cancel(cancel, "before fetching the version document")?;
    let version_json = fetch_json_cancellable(client, &version_url, cancel).await?;

    let mut graph = VersionGraph::new();
    graph
        .insert(settings.version.clone(), version_json)
        .map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("invalid version {}: {error}", settings.version),
            )
        })?;
    let request = InstallRequest {
        root_id: settings.version.clone(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(game_dir.clone(), game_dir.clone()),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: LaunchProfile::default(),
    };
    let mut plan = resolve_install_plan(&graph, &request).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot plan install: {error}"),
        )
    })?;
    if let Some(index) = plan.asset_index.clone() {
        let Some(source) = index.file.sources.first() else {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!("asset index {} has no download url", index.id),
            ));
        };
        let index_json = fetch_json_cancellable(client, &source.url, cancel).await?;
        apply_asset_index(&mut plan, &index_json).map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot read asset index: {error}"),
            )
        })?;
    }
    let instance = resolve_instance_document(&graph, &request).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot build instance: {error}"),
        )
    })?;

    let orchestrator_config = config.orchestrator_config(settings);
    let download = DownloadManager::new(orchestrator_config.download.clone()).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot start downloader: {error}"),
        )
    })?;
    let sidecars = HttpSidecarResolver::new(config.sidecar_timeout).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot start sidecar resolver: {error}"),
        )
    })?;
    Ok((
        InstallOrchestrator::new(download, Arc::new(sidecars), orchestrator_config),
        InstallInput { plan, instance },
    ))
}

/// Delivery cadence for buffered progress. Long enough that a file storm is
/// one batch, short enough that a shell still feels live.
const COALESCE_INTERVAL: Duration = Duration::from_millis(20);
/// Hard bound on one job's pending batch. A fast install must not grow memory
/// with the file count: past this, the oldest intermediate progress is
/// coalesced away (and counted), while control and terminal events are kept.
const COALESCE_CAPACITY: usize = 256;

/// Record progress and fan one event out to every subscriber.
///
/// One `InstallEvent` per file is what the orchestrator emits; one line per
/// file is not what a subscriber should have to keep up with. Events go
/// through the contract's coalescer, are delivered every
/// [`COALESCE_INTERVAL`] (or immediately when control events are backed up),
/// and whatever was coalesced away is reported once per batch as
/// [`JobEvent::ProgressDropped`]. The terminal event always survives and is
/// last. Coarse progress is recorded per event, so `status` never depends on
/// the stream.
async fn forward_events(
    job: Arc<Job>,
    events: broadcast::Sender<JobEvent>,
    mut receiver: mpsc::Receiver<InstallEvent>,
    channel_dropped: Arc<std::sync::atomic::AtomicU64>,
) {
    let job_id = job.id.clone();
    let mut coalescer = EventCoalescer::new(COALESCE_INTERVAL, COALESCE_CAPACITY);
    let mut delivered_dropped = 0u64;
    let mut ticker = tokio::time::interval(COALESCE_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            queued = receiver.recv() => match queued {
                Some(event) => {
                    job.record(&event);
                    if !accept_event(
                        &mut coalescer,
                        event,
                        &job_id,
                        &events,
                        &mut delivered_dropped,
                        &channel_dropped,
                    ) {
                        // The terminal event was accepted; nothing may follow it.
                        break;
                    }
                }
                None => break,
            },
            _ = ticker.tick() => {
                flush_batch(
                    &mut coalescer,
                    &job_id,
                    &events,
                    &mut delivered_dropped,
                    &channel_dropped,
                );
            }
        }
    }
    // Flush the tail: the held terminal event and the final drop count.
    flush_batch(
        &mut coalescer,
        &job_id,
        &events,
        &mut delivered_dropped,
        &channel_dropped,
    );
}

/// Offer one event to the coalescer, flushing first only when it reports
/// backpressure (a control event with no progress left to displace). Returns
/// false once the stream is closed to further business events.
fn accept_event(
    coalescer: &mut EventCoalescer,
    event: InstallEvent,
    job_id: &str,
    events: &broadcast::Sender<JobEvent>,
    delivered_dropped: &mut u64,
    channel_dropped: &std::sync::atomic::AtomicU64,
) -> bool {
    loop {
        match coalescer.try_push(event.clone(), Instant::now()) {
            PushOutcome::Closed => return false,
            PushOutcome::Backpressure => {
                flush_batch(
                    coalescer,
                    job_id,
                    events,
                    delivered_dropped,
                    channel_dropped,
                );
            }
            _ => return true,
        }
    }
}

/// Deliver everything queued (the coalescer puts a held terminal event last)
/// followed by the number of progress events coalesced away since the previous
/// flush.
fn flush_batch(
    coalescer: &mut EventCoalescer,
    job_id: &str,
    events: &broadcast::Sender<JobEvent>,
    delivered_dropped: &mut u64,
    channel_dropped: &std::sync::atomic::AtomicU64,
) {
    for event in coalescer.take() {
        let _ = events.send(JobEvent::Progress {
            job_id: job_id.to_string(),
            event,
        });
    }
    // Two loss sources, one report: events the orchestrator could not enqueue
    // (queue full) and events the coalescer displaced. A subscriber that adds
    // delivered + dropped gets the number of events the install produced.
    let dropped = coalescer.dropped() + channel_dropped.load(std::sync::atomic::Ordering::Relaxed);
    if dropped > *delivered_dropped {
        let _ = events.send(JobEvent::ProgressDropped {
            job_id: job_id.to_string(),
            dropped: dropped - *delivered_dropped,
        });
        *delivered_dropped = dropped;
    }
}

/// Run one job to its terminal outcome. Never panics for an install failure:
/// metadata errors, orchestrator errors and cancellation all become outcomes.
pub(crate) async fn run(
    job: Arc<Job>,
    client: reqwest::Client,
    config: AppConfig,
    settings: Settings,
    events: broadcast::Sender<JobEvent>,
) -> JobOutcome {
    if let Some(message) = config.test_panic.as_deref() {
        panic!("{message}");
    }
    if job.cancel.is_cancelled() {
        return JobOutcome::Cancelled;
    }
    let (orchestrator, input) = match prepare(&client, &config, &settings, &job.cancel).await {
        Ok(prepared) => prepared,
        // A cancelled job reports Cancelled even when the request that lost the
        // race failed first: the user asked to stop, not to fail.
        Err(error) => {
            return if job.cancel.is_cancelled() {
                JobOutcome::Cancelled
            } else {
                JobOutcome::Failed(error)
            }
        }
    };

    // A bounded queue: the orchestrator drops (and counts) events instead of
    // blocking, so a consumer that stalls cannot grow this install's memory
    // with the number of files. Both drop sources are reported through the same
    // `ProgressDropped` event, so a subscriber can compute the real sample rate.
    let (progress_sender, progress_receiver) = mpsc::channel(config.progress_capacity.max(1));
    let channel_dropped = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let forwarder = tokio::spawn(forward_events(
        Arc::clone(&job),
        events,
        progress_receiver,
        Arc::clone(&channel_dropped),
    ));
    let options = InstallOptions {
        cancel: job.cancel.clone(),
        progress: Some(progress_sender),
        progress_dropped: Some(Arc::clone(&channel_dropped)),
        cooldown_wait_limit: None,
        retry_skip: Default::default(),
    };
    let result = orchestrator.install_with_retry(input, options).await;
    // Drain the event channel before reporting the outcome, so a subscriber
    // that sees `Finished` has already seen every progress event.
    let _ = forwarder.await;
    match result {
        Ok(outcome) => JobOutcome::Succeeded(Box::new(outcome)),
        Err(OrchestratorError::Cancelled) => JobOutcome::Cancelled,
        Err(error) => JobOutcome::Failed(CommandError::from(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use tokio::sync::{broadcast, mpsc};
    use ylmcl_contract::JobProgress;
    use ylmcl_orchestrator::InstallEvent;

    fn staged(id: usize) -> InstallEvent {
        InstallEvent::FileStaged {
            id,
            target: PathBuf::from(format!("libraries/{id}.jar")),
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_file_storm_is_coalesced_into_a_bounded_batch_and_reported() {
        let (sender, receiver) = mpsc::channel(65_536);
        let (events, mut subscriber) = broadcast::channel(4096);
        let job = Arc::new(Job::new("job-storm".to_string(), PathBuf::from("assets")));
        let dropped = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let forwarder = tokio::spawn(forward_events(
            Arc::clone(&job),
            events.clone(),
            receiver,
            Arc::clone(&dropped),
        ));

        let total = 5000usize;
        sender
            .send(InstallEvent::Planned {
                files: total,
                bytes: 0,
                asset_objects: 0,
            })
            .await
            .unwrap();
        for id in 0..total {
            sender.send(staged(id)).await.unwrap();
        }
        sender
            .send(InstallEvent::Failed {
                message: "storm".to_string(),
                failures: total,
                circuit_breaker: None,
            })
            .await
            .unwrap();
        drop(sender);
        forwarder.await.expect("the forwarder does not panic");
        drop(events);

        let mut delivered = 0usize;
        let mut dropped = 0u64;
        let mut terminal = 0usize;
        while let Ok(event) = subscriber.recv().await {
            match event {
                JobEvent::Progress {
                    event: InstallEvent::FileStaged { .. },
                    ..
                } => delivered += 1,
                JobEvent::Progress {
                    event: InstallEvent::Failed { .. },
                    ..
                } => terminal += 1,
                JobEvent::ProgressDropped { dropped: count, .. } => dropped += count,
                JobEvent::Progress { .. } => {}
                JobEvent::Finished { .. } => panic!("forward_events never finishes a job"),
            }
        }

        assert_eq!(terminal, 1, "the terminal event is never coalesced away");
        assert!(
            delivered < total,
            "the stream is coalesced, delivered {delivered} of {total}"
        );
        assert!(dropped > 0, "the batch bound was exceeded with no report");
        assert_eq!(
            delivered + dropped as usize,
            total,
            "every file event is either delivered or counted"
        );
        // Coarse progress never depends on the stream: it counted every event.
        assert_eq!(
            job.progress(),
            Some(JobProgress {
                completed: total as u64,
                total: Some(total as u64),
            })
        );
    }

    /// The queue between the orchestrator and the coalescer has a fixed
    /// capacity: when the consumer stops, the producer never blocks and never
    /// grows memory past that capacity. It reports what it dropped instead.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_stalled_consumer_leaves_a_bounded_queue_and_a_drop_count() {
        let capacity = 8usize;
        let (sender, mut receiver) = mpsc::channel(capacity);
        let dropped = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let total = 500usize;
        let mut accepted = 0usize;
        for id in 0..total {
            if ylmcl_orchestrator::offer_progress(&sender, Some(&dropped), staged(id)) {
                accepted += 1;
            }
        }
        assert_eq!(
            receiver.len(),
            capacity,
            "the stalled consumer holds exactly the queue capacity"
        );
        assert_eq!(
            accepted, capacity,
            "the producer keeps running and returns instead of blocking"
        );
        assert_eq!(
            dropped.load(std::sync::atomic::Ordering::Relaxed) as usize,
            total - capacity,
            "every event the queue could not take is counted"
        );
        drop(sender);
        assert!(receiver.recv().await.is_some());
    }
}
