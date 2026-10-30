//! The shared application service: one place that turns the four command DTOs
//! into real work.
//!
//! The CLI, and later the desktop shell, call this crate instead of composing
//! the metadata fetch, the plan, the downloader and the orchestrator
//! themselves. It deliberately owns no transport of its own: the shell passes
//! DTOs in, receives DTOs and a job event stream out, and does not depend on
//! Tauri (or on a CLI subprocess).
//!
//! Boundaries kept on purpose:
//! - One install job at a time. A second `start_install` while a job is still
//!   running is rejected instead of being queued, so two jobs can never share
//!   a circuit breaker or a cancellation flag.
//! - Every job owns its own cancel token, its own orchestrator (and therefore
//!   its own failure circuit), and its own terminal outcome.
//! - Known versions come from the same manifest fetch that the install uses;
//!   the orchestrator resolves the asset index once, in the job, instead of the
//!   CLI downloading and parsing it a second time.

mod install;
mod job;
mod launch;
mod metadata;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::broadcast;
use ylmcl_contract::{
    CancelResponse, CommandError, ConcurrencyLimit, ErrorCode, JobStatus, JobStatusSnapshot,
    LaunchReport, LaunchRequest, ListVersionsResponse, SourceMode, StartInstallRequest,
    StartInstallResponse,
};
use ylmcl_download::{CacheGcPolicy, CancelToken};

pub use job::{job_event_to_dto, JobEvent, JobOutcome};
pub use metadata::DEFAULT_MANIFEST_URL;

use job::Job;

/// Service-level configuration shared by every job. Per-request values
/// (version, game directory, cache, concurrency, source) travel in the
/// `StartInstallRequest` DTO instead.
#[derive(Debug, Clone)]
pub struct AppConfig {
    /// The version manifest host. Tests point this at a local HTTP fixture.
    pub manifest_url: String,
    /// Timeout for metadata requests (manifest, version document, index).
    pub http_timeout: Duration,
    /// Timeout for sidecar (Maven metadata) resolution during an install.
    pub sidecar_timeout: Duration,
    /// Optional mirror base for asset objects, forwarded to the orchestrator.
    pub assets_base_url: Option<String>,
    /// Default download cache. A request may override it.
    pub cache: Option<PathBuf>,
    pub lock_timeout: Duration,
    /// Verify targets that already exist before skipping them.
    pub verify_existing: bool,
    pub keep_resumable_parts: bool,
    /// Print per-attempt source lines through the orchestrator.
    pub verbose: bool,
    /// Used when a request leaves `concurrency` unset.
    pub default_concurrency: ConcurrencyLimit,
    /// Used when a request leaves `source_mode` unset.
    pub default_source_mode: SourceMode,
    pub cache_gc: CacheGcPolicy,
    /// How long one job waits for another process's blob lock.
    pub cache_lock_timeout: Duration,
    /// Capacity of the job event broadcast channel.
    pub event_capacity: usize,
    /// Capacity of the bounded progress queue between the orchestrator and the
    /// coalescer. The orchestrator drops (and counts) events instead of growing
    /// this queue, so a stalled consumer cannot pin memory proportional to the
    /// file count.
    pub progress_capacity: usize,
    /// HTTP user agent. The CLI passes its product/version string so the
    /// network identity of an install does not change with this refactor.
    pub user_agent: Option<String>,
    /// Test hook: panic at the start of the pipeline, so tests can prove that a
    /// panicking pipeline still reaches a terminal state. Never set in
    /// production.
    #[doc(hidden)]
    pub test_panic: Option<String>,
    /// Test hook: run this program with these arguments instead of a real JDK,
    /// so process start and exit-code capture can be proven without a game.
    /// Never set outside tests.
    #[doc(hidden)]
    pub launch_test_hook: Option<LaunchTestHook>,
}

/// Test-only replacement for the real Java command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchTestHook {
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            manifest_url: DEFAULT_MANIFEST_URL.to_string(),
            http_timeout: Duration::from_secs(60),
            sidecar_timeout: Duration::from_secs(30),
            assets_base_url: None,
            cache: None,
            lock_timeout: Duration::from_secs(30),
            verify_existing: true,
            keep_resumable_parts: true,
            verbose: false,
            default_concurrency: ConcurrencyLimit::Guarded,
            default_source_mode: SourceMode::Auto,
            cache_gc: CacheGcPolicy::default(),
            cache_lock_timeout: Duration::from_secs(600),
            event_capacity: 4096,
            progress_capacity: 1024,
            user_agent: None,
            test_panic: None,
            launch_test_hook: None,
        }
    }
}

struct ServiceState {
    /// The only job that may be running (or the most recently finished one,
    /// until another job replaces it).
    current: Option<Arc<Job>>,
    /// Recently finished jobs, newest last. Status and wait still answer for
    /// these, so a shell that reconnects can read the result it missed.
    finished: Vec<Arc<Job>>,
}

/// How many finished jobs stay queryable.
const RETAINED_JOBS: usize = 4;

/// The application service. Cheap to share: every field is either immutable or
/// explicitly synchronized.
pub struct AppService {
    client: reqwest::Client,
    config: AppConfig,
    events: broadcast::Sender<JobEvent>,
    inner: Mutex<ServiceState>,
}

impl AppService {
    pub fn new(config: AppConfig) -> Result<Self, CommandError> {
        let mut builder = reqwest::Client::builder()
            .use_rustls_tls()
            .timeout(config.http_timeout);
        if let Some(agent) = config.user_agent.as_deref() {
            builder = builder.user_agent(agent);
        }
        let client = builder.build().map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot build http client: {error}"),
            )
        })?;
        let (events, _) = broadcast::channel(config.event_capacity.max(16));
        Ok(Self {
            client,
            config,
            events,
            inner: Mutex::new(ServiceState {
                current: None,
                finished: Vec::new(),
            }),
        })
    }

    /// The shared manifest fetch used by `list_versions` and `start_install`.
    pub async fn list_versions(&self) -> Result<ListVersionsResponse, CommandError> {
        let manifest = metadata::fetch_json(&self.client, &self.config.manifest_url).await?;
        metadata::list_versions(&manifest)
    }

    /// Start one installed version. Returns after the child is spawned, or
    /// after it exits when the request asked to wait.
    pub async fn launch(&self, request: LaunchRequest) -> Result<LaunchReport, CommandError> {
        launch::launch(&self.config, request).await
    }

    /// Accept one install job and return its id immediately. Call
    /// `subscribe` before this if the caller must not miss events.
    pub fn start_install(
        &self,
        request: StartInstallRequest,
    ) -> Result<StartInstallResponse, CommandError> {
        let settings = install::Settings::resolve(&self.config, &request)?;
        let job = {
            let mut state = self.inner.lock().unwrap();
            if let Some(current) = state.current.as_ref() {
                if !current.is_finished() {
                    return Err(CommandError::invalid_argument(format!(
                        "an install job is already running: {}",
                        current.id
                    )));
                }
            }
            if let Some(finished) = state.current.take() {
                state.finished.push(finished);
                if state.finished.len() > RETAINED_JOBS {
                    state.finished.remove(0);
                }
            }
            let job = Arc::new(Job::new(job::next_id(), settings.root.join("assets")));
            state.current = Some(Arc::clone(&job));
            job
        };

        let client = self.client.clone();
        let config = self.config.clone();
        let events = self.events.clone();
        let job_for_task = Arc::clone(&job);
        let job_id = job.id.clone();
        tokio::spawn(async move {
            // The pipeline runs in its own task so that a panic inside it is
            // observable: a task that panics never returns a value, and a job
            // stuck in `Running` would make `wait` hang forever. The JoinError
            // is turned into a terminal outcome here, which is the only place
            // that knows a job exists at all.
            let pipeline_job = Arc::clone(&job_for_task);
            let pipeline_events = events.clone();
            let pipeline = tokio::spawn(async move {
                install::run(pipeline_job, client, config, settings, pipeline_events).await
            });
            let outcome = match pipeline.await {
                Ok(outcome) => outcome,
                Err(join_error) => {
                    let message = if join_error.is_panic() {
                        format!("internal error: the install pipeline panicked: {join_error}")
                    } else {
                        format!("internal error: the install pipeline was aborted: {join_error}")
                    };
                    JobOutcome::Failed(CommandError::new(ErrorCode::InstallFailed, message))
                }
            };
            job_for_task.finish(outcome.clone());
            // `install::run` awaited its event forwarder, so every progress
            // event is already queued ahead of this terminal notification.
            let _ = events.send(JobEvent::Finished {
                job_id: job_id.clone(),
                outcome,
            });
        });

        Ok(StartInstallResponse {
            job_id: job.id.clone(),
        })
    }

    /// Ask the running job to stop. `cancelled: false` means the job had
    /// already reached a terminal state; no terminal event is fabricated for
    /// that case, and the caller should read `status` for the real outcome.
    pub fn cancel(&self, job_id: &str) -> Result<CancelResponse, CommandError> {
        let job = self.find(job_id).ok_or_else(|| unknown_job(job_id))?;
        let cancelled = if job.is_finished() {
            false
        } else {
            job.cancel.cancel();
            true
        };
        Ok(CancelResponse {
            job_id: job.id.clone(),
            cancelled,
        })
    }

    /// A pollable snapshot. Running jobs report coarse progress; terminal jobs
    /// report the outcome and, when it failed, a structured error.
    ///
    /// The snapshot is the authority after a disconnect: it carries the same
    /// terminal object the last channel message does, the per-file failures
    /// (capped, with the number that did not fit) and the reason the job
    /// stopped, so a shell that never subscribed, or missed events, can still
    /// answer what happened without replaying the stream.
    pub fn status(&self, job_id: &str) -> Result<JobStatusSnapshot, CommandError> {
        let job = self.find(job_id).ok_or_else(|| unknown_job(job_id))?;
        // One read of the terminal slot decides every terminal field: the
        // state, the error, the outcome object and whether a reason exists.
        let outcome = job.outcome();
        let (state, error) = match &outcome {
            None => (JobStatus::Running, None),
            Some(JobOutcome::Succeeded(_)) => (JobStatus::Committed, None),
            Some(JobOutcome::Cancelled) => (JobStatus::Cancelled, None),
            Some(JobOutcome::Failed(error)) => (JobStatus::Failed, Some(error.clone())),
        };
        let (failed_files, failed_files_dropped) = job.failed_files();
        Ok(JobStatusSnapshot {
            job_id: job.id.clone(),
            state,
            progress: job.progress(),
            error,
            outcome: outcome.as_ref().map(crate::job::outcome_to_dto),
            failed_files,
            failed_files_dropped,
            reason: match outcome {
                None => None,
                Some(_) => job.reason(),
            },
        })
    }

    /// Wait for one job's terminal outcome. Returns immediately for a finished
    /// job, so a reconnecting shell can recover the result it missed.
    pub async fn wait(&self, job_id: &str) -> Result<JobOutcome, CommandError> {
        let job = self.find(job_id).ok_or_else(|| unknown_job(job_id))?;
        Ok(job.wait().await)
    }

    /// The job's cancellation flag, for a signal handler that cannot await.
    pub fn cancel_handle(&self, job_id: &str) -> Option<CancelHandle> {
        self.find(job_id)
            .map(|job| CancelHandle::new(job.cancel.clone()))
    }

    /// Subscribe to every job event. The receiver sees events for all jobs and
    /// must filter by `job_id`.
    pub fn subscribe(&self) -> broadcast::Receiver<JobEvent> {
        self.events.subscribe()
    }

    /// Map one job event to its wire form, using that job's own asset
    /// directory. An unknown job still maps (the caller is filtering by id);
    /// only the cosmetic `assets_dir` field falls back to empty.
    pub fn job_event_dto(&self, event: &JobEvent) -> ylmcl_contract::JobEventDto {
        let job_id = match event {
            JobEvent::Progress { job_id, .. }
            | JobEvent::ProgressDropped { job_id, .. }
            | JobEvent::Finished { job_id, .. } => job_id,
        };
        let assets_dir = self
            .find(job_id)
            .map(|job| job.assets_dir.clone())
            .unwrap_or_default();
        job::job_event_to_dto(event, &assets_dir)
    }

    fn find(&self, job_id: &str) -> Option<Arc<Job>> {
        let state = self.inner.lock().unwrap();
        if let Some(current) = state.current.as_ref() {
            if current.id == job_id {
                return Some(Arc::clone(current));
            }
        }
        state
            .finished
            .iter()
            .rev()
            .find(|job| job.id == job_id)
            .map(Arc::clone)
    }
}

/// A cancellation flag that a transport can hand to a signal handler. It wraps
/// the downloader's token instead of exposing it, so the CLI no longer depends
/// on `ylmcl-download` to cancel a service job.
#[derive(Clone)]
pub struct CancelHandle {
    cancel: CancelToken,
}

impl CancelHandle {
    fn new(cancel: CancelToken) -> Self {
        Self { cancel }
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}

fn unknown_job(job_id: &str) -> CommandError {
    CommandError::invalid_argument(format!("unknown job: {job_id}"))
}
