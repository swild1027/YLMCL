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
    CommandError, ConcurrencyLimit, ErrorCode, EventCoalescer, InstanceComponent, PushOutcome,
    SourceMode, StartInstallRequest,
};
use ylmcl_core::{
    resolve_install_plan, resolve_instance_document, InstallRequest, InstanceOverrides,
    IsolationFacts, IsolationPolicy, LaunchProfile, PlanPaths, RuleEnvironment, VersionGraph,
};
use ylmcl_download::{CancelToken, DownloadManager, DownloadSourceMode};
use ylmcl_orchestrator::installer_java::{InstallerJava, InstallerJavaRequest};
use ylmcl_orchestrator::installer_run::StepProgress;
use ylmcl_orchestrator::{
    AdaptiveConfig, HttpSidecarResolver, InstallEvent, InstallInput, InstallOptions,
    InstallOrchestrator, OrchestratorConfig, OrchestratorError,
};

use crate::source::InstallerMaterial;

use crate::job::Job;
use crate::{AppConfig, JobEvent, JobOutcome};

/// The per-request values, with service defaults applied and invalid values
/// rejected once, at the boundary.
#[derive(Clone)]
pub(crate) struct Settings {
    pub(crate) root: PathBuf,
    /// The base game version the source resolves. A Fabric profile gets its
    /// own installed id, but it still inherits from this version.
    pub(crate) version: String,
    /// Components beyond the base game, taken from the persisted instance.
    pub(crate) components: Vec<InstanceComponent>,
    pub(crate) cache: Option<PathBuf>,
    pub(crate) concurrency: ConcurrencyLimit,
    pub(crate) source_mode: SourceMode,
    /// The persisted instance this job installs for, when it is not an
    /// ad-hoc game directory.
    pub(crate) instance: Option<crate::instances::LoadedInstance>,
    /// The scope whose runtime lock this job owns until it terminates.
    pub(crate) scope: crate::runtime::SessionScope,
    /// An explicit Java for an installer-backed loader; never the game Java
    /// unless the caller named that same path as the installer Java.
    pub(crate) installer_java: Option<PathBuf>,
    /// An explicitly trusted installer SHA-1, used only when the source host
    /// cannot serve a sidecar. The bytes are still verified.
    pub(crate) installer_sha1: Option<String>,
    /// The instance's explicit policy (`None` inherits the launcher default).
    pub(crate) isolation_policy: Option<IsolationPolicy>,
    /// The launcher-level default applied when the instance has no override.
    pub(crate) launcher_isolation_policy: IsolationPolicy,
}

impl Settings {
    pub(crate) fn resolve(
        config: &AppConfig,
        request: &StartInstallRequest,
        instance: Option<crate::instances::LoadedInstance>,
    ) -> Result<Self, CommandError> {
        let requested_version = request.version.trim();
        let (root, version, scope) = match instance.as_ref() {
            Some(instance) => {
                let version = instance.game_version()?;
                if !requested_version.is_empty() && requested_version != version {
                    return Err(CommandError::invalid_argument(format!(
                        "instance {} is for version {version}, not {requested_version}; the request was not silently rewritten",
                        instance.id()
                    )));
                }
                let game_dir = instance.game_dir();
                if !request.game_dir.as_os_str().is_empty() {
                    let requested = std::path::absolute(&request.game_dir)
                        .unwrap_or_else(|_| request.game_dir.clone());
                    let expected =
                        std::path::absolute(&game_dir).unwrap_or_else(|_| game_dir.clone());
                    if requested != expected {
                        return Err(CommandError::invalid_argument(format!(
                            "instance {} lives at {}, not {}; the request was not silently rewritten",
                            instance.id(),
                            expected.display(),
                            requested.display()
                        )));
                    }
                }
                (
                    game_dir,
                    version,
                    crate::runtime::SessionScope::for_instance(instance),
                )
            }
            None => {
                if requested_version.is_empty() {
                    return Err(CommandError::invalid_argument(
                        "version must not be empty when no instance is named",
                    ));
                }
                if request.game_dir.as_os_str().is_empty() {
                    return Err(CommandError::invalid_argument(
                        "game_dir must not be empty when no instance is named",
                    ));
                }
                let root = std::path::absolute(&request.game_dir)
                    .unwrap_or_else(|_| request.game_dir.clone());
                let scope = crate::runtime::SessionScope::for_game_dir(&root);
                (root, requested_version.to_string(), scope)
            }
        };
        let concurrency = request.concurrency.unwrap_or(config.default_concurrency);
        if let ConcurrencyLimit::Fixed { level } = concurrency {
            if !(1..=256).contains(&level) {
                return Err(CommandError::invalid_argument(format!(
                    "concurrency must be between 1 and 256, got {level}"
                )));
            }
        }
        let launcher_isolation_policy = config
            .data_dir
            .as_deref()
            .map(crate::instances::launcher_isolation_policy)
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            root,
            version,
            components: instance
                .as_ref()
                .map(|instance| instance.document.components.clone())
                .unwrap_or_default(),
            cache: request.cache.clone().or_else(|| config.cache.clone()),
            concurrency,
            source_mode: request.source_mode.unwrap_or(config.default_source_mode),
            isolation_policy: instance
                .as_ref()
                .and_then(|instance| instance.document.isolation_policy),
            launcher_isolation_policy,
            instance,
            scope,
            installer_java: request.installer_java.clone(),
            installer_sha1: request.installer_sha1.clone(),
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

pub(crate) fn download_source(mode: SourceMode) -> DownloadSourceMode {
    match mode {
        SourceMode::Auto => DownloadSourceMode::Auto,
        SourceMode::Official => DownloadSourceMode::Official,
        SourceMode::Bmclapi => DownloadSourceMode::Bmclapi,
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

/// Everything one job prepared before the first file is staged.
struct PreparedInstall {
    orchestrator: InstallOrchestrator,
    input: InstallInput,
    /// Forge/NeoForge only: the verified installer and the downloader to
    /// fetch its inputs. Vanilla and Fabric have none.
    installer: Option<InstallerPhase>,
}

struct InstallerPhase {
    material: InstallerMaterial,
    download: DownloadManager,
}

/// Fetch metadata, resolve the plan and the asset index, and build the one
/// orchestrator this job uses.
async fn prepare(
    client: &reqwest::Client,
    config: &AppConfig,
    settings: &Settings,
    cancel: &CancelToken,
) -> Result<PreparedInstall, CommandError> {
    let game_dir = prepare_game_dir(&settings.root)?;
    // The source owns which documents a combination needs: the official
    // manifest chain for vanilla, or a Fabric profile plus its inherited game
    // version. The planner stays offline and only sees the finished graph.
    let resolved = crate::source::resolve(
        client,
        config,
        &settings.version,
        &settings.components,
        settings.installer_sha1.as_deref(),
        settings.source_mode,
        cancel,
    )
    .await?;
    let installer_material = resolved.installer;
    let mut graph = VersionGraph::new();
    let mut seen = std::collections::HashSet::new();
    for (loaded, (id, json)) in resolved.documents.iter().enumerate() {
        crate::metadata::accept_chain_document(id, json, &mut seen, loaded)?;
        graph.insert(id.clone(), json.clone()).map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("invalid version {id}: {error}"),
            )
        })?;
    }
    let mut request = InstallRequest {
        root_id: resolved.root_id.clone(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(game_dir.clone(), game_dir.clone()),
        instance: InstanceOverrides::default(),
        checksum_policy: resolved.checksum_policy,
        loader: resolved.loader,
        launch: LaunchProfile::default(),
    };
    // Read the merged version type from the identity facts first: isolation
    // only changes where the writable directory lives, never the identity.
    let probe = resolve_install_plan(&graph, &request).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot plan install: {error}"),
        )
    })?;
    let policy = settings
        .isolation_policy
        .unwrap_or(settings.launcher_isolation_policy);
    // An ad-hoc install names no instance and has no policy; it keeps the
    // legacy layout instead of inheriting the launcher default.
    let isolation = if settings.instance.is_some() {
        let mod_capable = crate::source::loader_component(&settings.components)?.is_some();
        let facts = IsolationFacts {
            mod_capable,
            release: Some(probe.identity.version_type.eq_ignore_ascii_case("release")),
        };
        policy.resolve(facts).map_err(|error| {
            CommandError::new(
                ErrorCode::InvalidArgument,
                format!("cannot decide isolation policy {policy}: {error}"),
            )
        })?
    } else {
        false
    };
    if let Some(instance) = settings.instance.as_ref() {
        crate::instances::ensure_isolation_change(instance, isolation)?;
    }
    request.instance.isolation = isolation;
    let plan = resolve_install_plan(&graph, &request).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot plan install: {error}"),
        )
    })?;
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
    let installer = installer_material.map(|material| InstallerPhase {
        material,
        download: download.clone(),
    });
    Ok(PreparedInstall {
        orchestrator: InstallOrchestrator::new(download, Arc::new(sidecars), orchestrator_config),
        input: InstallInput { plan, instance },
        installer,
    })
}

/// Resolve the installer Java and run one verified installer to its staging
/// publish. Step events are sent immediately; the install transaction and its
/// coalesced file events start afterwards.
async fn run_installer_phase(
    job: &Arc<Job>,
    events: &broadcast::Sender<JobEvent>,
    config: &AppConfig,
    settings: &Settings,
    phase: InstallerPhase,
) -> Result<(), CommandError> {
    let java = InstallerJava::resolve(&InstallerJavaRequest {
        explicit: settings.installer_java.clone(),
        candidates: config.installer_java_candidates.clone(),
    })
    .map_err(|error| CommandError::new(ErrorCode::InvalidArgument, error.to_string()))?;
    let job_for_step = Arc::clone(job);
    let events_for_step = events.clone();
    let mut observe = move |step: &StepProgress| {
        let event = InstallEvent::InstallerStep {
            index: step.index,
            total: step.total,
            tool: step.tool.clone(),
            ran: step.ran,
            outputs: step.outputs,
            output_truncated: step.output_truncated,
        };
        job_for_step.record(&event);
        let _ = events_for_step.send(JobEvent::Progress {
            job_id: job_for_step.id.clone(),
            event,
        });
    };
    crate::installer::run(
        config,
        &phase.download,
        crate::installer::InstallerJob {
            game_dir: &settings.root,
            job_id: &job.id,
            material: &phase.material,
            installer_java: java.path(),
        },
        &job.cancel,
        &mut observe,
    )
    .await?;
    Ok(())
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
    let mut coalescer = EventCoalescer::new(COALESCE_INTERVAL, COALESCE_CAPACITY);
    let mut delivered_dropped = 0u64;
    let mut ticker = tokio::time::interval(COALESCE_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            queued = receiver.recv() => match queued {
                Some(event) => {

                    if !accept_event(
                        &mut coalescer,
                        event,
                        &job,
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
                    &job,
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
        &job,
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
    job: &Job,
    events: &broadcast::Sender<JobEvent>,
    delivered_dropped: &mut u64,
    channel_dropped: &std::sync::atomic::AtomicU64,
) -> bool {
    loop {
        match coalescer.try_push(event.clone(), Instant::now()) {
            PushOutcome::Closed => return false,
            PushOutcome::Backpressure => {
                flush_batch(coalescer, job, events, delivered_dropped, channel_dropped);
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
    job: &Job,
    events: &broadcast::Sender<JobEvent>,
    delivered_dropped: &mut u64,
    channel_dropped: &std::sync::atomic::AtomicU64,
) {
    for event in coalescer.take() {
        job.deliver_progress(
            events,
            JobEvent::Progress {
                job_id: job.id.clone(),
                event,
            },
        );
    }
    // Two loss sources, one report: events the orchestrator could not enqueue
    // (queue full) and events the coalescer displaced. A subscriber that adds
    // delivered + dropped gets the number of events the install produced.
    let dropped = coalescer.dropped() + channel_dropped.load(std::sync::atomic::Ordering::Relaxed);
    if dropped > *delivered_dropped {
        job.deliver_progress(
            events,
            JobEvent::ProgressDropped {
                job_id: job.id.clone(),
                dropped: dropped - *delivered_dropped,
            },
        );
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
    let PreparedInstall {
        orchestrator,
        input,
        installer,
    } = match prepare(&client, &config, &settings, &job.cancel).await {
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

    // Forge/NeoForge processors run before the file transaction. They stage
    // their outputs and publish only files under libraries/ and versions/;
    // the normal install below still owns the marker, so a failure here
    // leaves the previous revision usable.
    if let Some(phase) = installer {
        let result = run_installer_phase(&job, &events, &config, &settings, phase).await;
        if let Err(error) = result {
            return if job.cancel.is_cancelled() {
                JobOutcome::Cancelled
            } else {
                JobOutcome::Failed(error)
            };
        }
    }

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
    let fact_job = Arc::clone(&job);
    let options = InstallOptions {
        facts: Some(ylmcl_orchestrator::FactSink::new(move |event| {
            fact_job.record(event)
        })),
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
        Ok(outcome) => {
            job.settle_failed_files(&[]);
            JobOutcome::Succeeded(Box::new(outcome))
        }
        Err(OrchestratorError::Cancelled) => JobOutcome::Cancelled,
        Err(error) => {
            job.settle_failed_files(error.failed_files());
            JobOutcome::Failed(CommandError::from(error))
        }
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

    #[tokio::test]
    async fn a_late_forwarder_cannot_publish_after_the_job_terminal() {
        let job = Arc::new(Job::new("panic-tail".into(), PathBuf::from("assets")));
        let (sender, receiver) = mpsc::channel(4);
        let (events, mut observer) = broadcast::channel(16);
        sender.send(staged(1)).await.unwrap();
        drop(sender);
        job.finish(JobOutcome::Cancelled);
        assert!(
            !job.request_cancel(),
            "terminal jobs cannot acknowledge another cancel"
        );
        events
            .send(JobEvent::Finished {
                job_id: job.id.clone(),
                outcome: JobOutcome::Cancelled,
            })
            .unwrap();
        forward_events(
            job,
            events,
            receiver,
            Arc::new(std::sync::atomic::AtomicU64::new(0)),
        )
        .await;
        assert!(matches!(
            observer.recv().await.unwrap(),
            JobEvent::Finished { .. }
        ));
        assert!(
            observer.try_recv().is_err(),
            "the terminal event must remain last"
        );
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
        job.record(&InstallEvent::Planned {
            files: total,
            bytes: 0,
            asset_objects: 0,
        });
        sender
            .send(InstallEvent::Planned {
                files: total,
                bytes: 0,
                asset_objects: 0,
            })
            .await
            .unwrap();
        for id in 0..total {
            job.record(&staged(id));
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
