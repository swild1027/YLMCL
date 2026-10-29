//! One job's install pipeline: metadata, plan, asset index, orchestrator.
//!
//! Everything below happens inside the job, once. The CLI does not fetch the
//! manifest, parse the version document or download the asset index itself; it
//! hands a request to the service and prints the events and the outcome.

use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::{broadcast, mpsc};
use ylmcl_contract::{CommandError, ConcurrencyLimit, ErrorCode, SourceMode, StartInstallRequest};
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
) -> Result<(InstallOrchestrator, InstallInput), CommandError> {
    let game_dir = prepare_game_dir(&settings.root)?;
    let manifest = crate::metadata::fetch_json(client, &config.manifest_url).await?;
    let version_url = crate::metadata::manifest_version_url(&manifest, &settings.version)?;
    let version_json = crate::metadata::fetch_json(client, &version_url).await?;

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
        let index_json = crate::metadata::fetch_json(client, &source.url).await?;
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

/// Record progress and fan one event out to every subscriber.
async fn forward_events(
    job: Arc<Job>,
    events: broadcast::Sender<JobEvent>,
    mut receiver: mpsc::UnboundedReceiver<InstallEvent>,
) {
    let job_id = job.id.clone();
    while let Some(event) = receiver.recv().await {
        job.record(&event);
        let _ = events.send(JobEvent::Progress {
            job_id: job_id.clone(),
            event,
        });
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
    let (orchestrator, input) = match prepare(&client, &config, &settings).await {
        Ok(prepared) => prepared,
        Err(error) => return JobOutcome::Failed(error),
    };

    let (progress_sender, progress_receiver) = mpsc::unbounded_channel();
    let forwarder = tokio::spawn(forward_events(Arc::clone(&job), events, progress_receiver));
    let options = InstallOptions {
        cancel: job.cancel.clone(),
        progress: Some(progress_sender),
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

/// The cancellation handle is exposed through the service; keep the type
/// visible here so the pipeline's contract is explicit.
#[allow(dead_code)]
fn cancellation_handle(job: &Job) -> CancelToken {
    job.cancel.clone()
}
