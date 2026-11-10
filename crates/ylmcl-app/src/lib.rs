//! ARCH-BOUNDARY(app): Single business entry for CLI/Tauri. Job owns terminal
//! truth; runtime owns Child/scope; instances owns persistence. Transports must
//! not reconstruct these states. shutdown awaits install, not all in-flight launches.
//! The shared application service: one place that turns command DTOs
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

mod accounts;
mod acquisition;
mod appearance;
mod auth;
mod auth_service;
mod catalog;
mod credentials;
mod curseforge;
mod export;
mod install;
mod install_request;
mod installer;
mod instance_service;
mod instances;
mod job;
mod launch;
mod launch_settings;
mod littleskin;
mod metadata;
mod modpack;
mod mods;
mod resource_install;
mod resource_names;
mod resource_source;
mod runtime;
mod source;
mod transfer;
mod version_pools;
mod version_service;
mod version_settings;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::broadcast;
use ylmcl_contract::{
    AccountTargetRequest, AccountsResponse, AuthAttemptSnapshot, AuthAttemptTargetRequest,
    CancelResponse, CatalogSnapshot, CommandError, ComponentCatalogRequest, ConcurrencyLimit,
    ErrorCode, GameCatalogRequest, GameCatalogSnapshot, ImportModpackRequest,
    ImportModpackResponse, JobStatus, JobStatusSnapshot, LaunchReport, LaunchRequest,
    ListSessionsResponse, ListVersionsResponse, ResourceFilesRequest, ResourceFilesResponse,
    ResourceQuery, ResourceQueryResult, ResourceSource, SetInstanceLoaderRequest, SourceMode,
    SourcePreference, StartAuthRequest, StartInstallRequest, StartInstallResponse,
};
use ylmcl_download::CacheGcPolicy;

pub use acquisition::{existing_use_cases, task_ref_from_start_install, validate_target};
pub use auth::AuthSettings;
pub use job::{job_event_to_dto, JobEvent, JobOutcome};
pub use metadata::DEFAULT_MANIFEST_URL;
pub use resource_source::DEFAULT_MODRINTH_API_URL;
pub use source::{DEFAULT_FABRIC_META_URL, DEFAULT_FORGE_MAVEN_URL, DEFAULT_NEOFORGE_MAVEN_URL};

use job::Job;

/// Service-level configuration shared by every job. Per-request values
/// (version, game directory, cache, concurrency, source) travel in the
/// `StartInstallRequest` DTO instead.
#[derive(Debug, Clone)]
pub struct AppConfig {
    /// The version manifest host. Tests point this at a local HTTP fixture.
    pub manifest_url: String,
    /// The Fabric loader profile host. Tests point this at a local HTTP fixture.
    pub fabric_meta_url: String,
    /// M2: the community resource source host. Tests point this at a local
    /// HTTP fixture; it is not a second registry or a business rule owner.
    pub modrinth_api_url: String,
    /// Forge's Maven host; the installer jar lives under
    /// `net/minecraftforge/forge/<game>-<forge>/`.
    pub forge_maven_url: String,
    /// NeoForge's Maven host (including the `releases` segment).
    pub neoforge_maven_url: String,
    /// Timeout for metadata requests (manifest, version document, index).
    pub http_timeout: Duration,
    /// Timeout for sidecar (Maven metadata) resolution during an install.
    pub sidecar_timeout: Duration,
    /// Installer Java candidates, tried in order only when the request names
    /// no explicit installer Java. The game Java is never one of these unless
    /// the operator put the same path here deliberately.
    pub installer_java_candidates: Vec<PathBuf>,
    /// Lifetime of one external installer processor step.
    pub installer_timeout: Duration,
    /// Combined stdout/stderr limit for one installer processor step.
    pub installer_output_limit: usize,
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
    /// Root under which persisted instances live (`<data_dir>/instances/`).
    /// Instance commands require it; the legacy install/launch commands do
    /// not, so the shell can keep its current configuration.
    pub data_dir: Option<PathBuf>,
    /// Microsoft authorization endpoints and the public client id. Production
    /// values are the defaults; tests point them at a local server.
    pub auth: auth::AuthSettings,
    /// Where `accounts.json` and `credentials/` live. Defaults to
    /// `<data_dir>/auth`; set explicitly for a standalone service.
    pub auth_dir: Option<PathBuf>,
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
            fabric_meta_url: DEFAULT_FABRIC_META_URL.to_string(),
            modrinth_api_url: resource_source::DEFAULT_MODRINTH_API_URL.to_string(),
            forge_maven_url: DEFAULT_FORGE_MAVEN_URL.to_string(),
            neoforge_maven_url: DEFAULT_NEOFORGE_MAVEN_URL.to_string(),
            http_timeout: Duration::from_secs(60),
            sidecar_timeout: Duration::from_secs(30),
            installer_java_candidates: Vec::new(),
            installer_timeout: Duration::from_secs(600),
            installer_output_limit: 1024 * 1024,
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
            data_dir: None,
            auth: auth::AuthSettings::default(),
            auth_dir: None,
        }
    }
}

struct ServiceState {
    shutting_down: bool,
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
    curseforge_client: reqwest::Client,
    download_runtime: ylmcl_download::DownloadRuntime,
    config: AppConfig,
    events: broadcast::Sender<JobEvent>,
    inner: Mutex<ServiceState>,
    coordination: runtime::SharedCoordination,
    /// Microsoft accounts are optional: a service configured without a data
    /// directory keeps working for installs and offline launches, and answers
    /// account commands with an explicit error instead of a fake account.
    auth: Option<Arc<auth_service::OnlineAccounts>>,
    /// Serializes confirmations within this service; persisted request records
    /// keep retry identity across restarts. This mutex is not an interprocess
    /// create lock. Install jobs and game-directory locks retain their owners.
    install_request_lock: Mutex<()>,
    /// One scan enumerator at a time; the last task stays queryable until a new
    /// scan replaces it.
    version_scan: Mutex<Option<Arc<version_pools::ScanTask>>>,
    /// Serializes version-pool registry writes between a background scan and a
    /// manual "add folder". Reads stay lock-free and use the atomic file.
    version_pool_lock: Arc<Mutex<()>>,
    transfers: transfer::Transfers,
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
                ErrorCode::NetworkFailed,
                format!("cannot build http client: {error}"),
            )
        })?;
        let (events, _) = broadcast::channel(config.event_capacity.max(16));
        let auth_dir = config
            .auth_dir
            .clone()
            .or_else(|| config.data_dir.as_ref().map(|dir| dir.join("auth")));
        let strict_client = curseforge::client(&config)?;
        let download_runtime = ylmcl_download::DownloadRuntime::new(&Default::default())
            .map_err(|error| CommandError::new(ErrorCode::NetworkFailed, error.to_string()))?;
        let auth = auth_dir.map(|dir| {
            Arc::new(auth_service::OnlineAccounts::new(
                client.clone(),
                strict_client.clone(),
                &dir,
                config.auth.clone(),
            ))
        });
        Ok(Self {
            client,
            curseforge_client: strict_client,
            download_runtime,
            config,
            events,
            inner: Mutex::new(ServiceState {
                shutting_down: false,
                current: None,
                finished: Vec::new(),
            }),
            coordination: runtime::new_coordination(),
            auth,
            install_request_lock: Mutex::new(()),
            version_scan: Mutex::new(None),
            version_pool_lock: Arc::new(Mutex::new(())),
            transfers: transfer::Transfers::default(),
        })
    }

    fn require_auth(&self) -> Result<&Arc<auth_service::OnlineAccounts>, CommandError> {
        self.auth.as_ref().ok_or_else(|| {
            CommandError::new(
                ErrorCode::InvalidArgument,
                "this service has no data directory; online accounts need one",
            )
        })
    }

    /// Start one device-code authorization. At most one attempt is in flight;
    /// starting another cancels the previous one.
    pub async fn start_auth(
        &self,
        request: StartAuthRequest,
    ) -> Result<AuthAttemptSnapshot, CommandError> {
        if self.inner.lock().unwrap().shutting_down {
            return Err(CommandError::new(
                ErrorCode::Cancelled,
                "launcher is shutting down",
            ));
        }
        let auth = self.require_auth()?;
        let snapshot = auth.start(request.client_id.as_deref()).await?;
        if self.inner.lock().unwrap().shutting_down {
            let cancelled = auth.cancel(&snapshot.attempt_id)?;
            return Ok(cancelled);
        }
        Ok(snapshot)
    }

    pub fn auth_status(
        &self,
        request: &AuthAttemptTargetRequest,
    ) -> Result<AuthAttemptSnapshot, CommandError> {
        self.require_auth()?.status(&request.attempt_id)
    }

    pub fn cancel_auth(
        &self,
        request: &AuthAttemptTargetRequest,
    ) -> Result<AuthAttemptSnapshot, CommandError> {
        self.require_auth()?.cancel(&request.attempt_id)
    }

    pub fn accounts(&self) -> Result<AccountsResponse, CommandError> {
        self.require_auth()?.list()
    }

    pub async fn start_littleskin(
        &self,
        request: &ylmcl_contract::StartLittleSkinRequest,
    ) -> Result<ylmcl_contract::LittleSkinLogin, CommandError> {
        self.require_auth()?.start_littleskin(request).await
    }

    pub async fn select_littleskin_profile(
        &self,
        request: &ylmcl_contract::SelectLittleSkinProfileRequest,
    ) -> Result<ylmcl_contract::LittleSkinLogin, CommandError> {
        self.require_auth()?
            .select_littleskin_profile(request)
            .await
    }

    pub fn select_account(
        &self,
        request: &AccountTargetRequest,
    ) -> Result<AccountsResponse, CommandError> {
        self.require_auth()?.select(request)
    }

    pub fn remove_account(
        &self,
        request: &AccountTargetRequest,
    ) -> Result<AccountsResponse, CommandError> {
        self.require_auth()?.remove(request)
    }

    pub fn clear_account_selection(&self) -> Result<AccountsResponse, CommandError> {
        self.require_auth()?.clear_selection()
    }

    /// The persisted `sources.version_list` preference. Without a data
    /// directory the frozen default applies; every catalog reader uses this
    /// one place so the three source families stay independent.
    fn version_list_preference(&self) -> Result<SourcePreference, CommandError> {
        match self.config.data_dir.as_deref() {
            Some(data_dir) => Ok(instances::launcher_settings(data_dir)?.sources.version_list),
            None => Ok(SourcePreference::default()),
        }
    }

    /// The version-list manifest, using the persisted `sources.version_list`
    /// preference. Without a data directory it keeps the frozen default.
    pub async fn list_versions(&self) -> Result<ListVersionsResponse, CommandError> {
        let preference = self.version_list_preference()?;
        let manifest =
            source::fetch_version_manifest(&self.client, &self.config, preference).await?;
        metadata::list_versions(&manifest)
    }

    /// M2 first contact: real community search into the frozen 2A query DTO.
    /// A failed source is an error; an empty result is explained, never faked.
    pub async fn search_resources(
        &self,
        query: ResourceQuery,
    ) -> Result<ResourceQueryResult, CommandError> {
        match query.source {
            ResourceSource::Modrinth => {
                resource_source::search_resources(&self.client, &self.config, query).await
            }
            ResourceSource::CurseForge => {
                query.validate()?;
                self.curseforge()?.search(query).await
            }
        }
    }

    /// M2 first contact: concrete files for one exact game version/loader,
    /// with source-declared hashes and dependencies. Not an install receipt.
    pub async fn list_resource_files(
        &self,
        request: ResourceFilesRequest,
    ) -> Result<ResourceFilesResponse, CommandError> {
        match request.source {
            ResourceSource::Modrinth => {
                resource_source::list_resource_files(&self.client, &self.config, request).await
            }
            ResourceSource::CurseForge => {
                request.validate()?;
                self.curseforge()?.files(request).await
            }
        }
    }

    fn curseforge(&self) -> Result<curseforge::Api<'_>, CommandError> {
        curseforge::Api::configured(&self.curseforge_client)
    }

    /// Validate and store a user-provided API key in Windows' user-scoped store.
    pub async fn configure_curseforge(&self, key: &str) -> Result<(), CommandError> {
        curseforge::configure(&self.curseforge_client, key).await
    }

    /// M5-2B-1: the official game version catalog. The same manifest fetch and
    /// version-list preference as `list_versions`; a failed fetch stays an
    /// error instead of becoming an empty catalog.
    pub async fn game_catalog(
        &self,
        request: GameCatalogRequest,
    ) -> Result<GameCatalogSnapshot, CommandError> {
        let preference = self.version_list_preference()?;
        catalog::game_catalog(&self.client, &self.config, preference, request).await
    }

    /// M5-2B-1: the component catalog for one exact game version. Discovery
    /// only; the one-confirmation install remains a 2B-2 use case.
    pub async fn component_catalog(
        &self,
        request: ComponentCatalogRequest,
    ) -> Result<CatalogSnapshot, CommandError> {
        let preference = self.version_list_preference()?;
        catalog::component_catalog(&self.client, &self.config, preference, request).await
    }

    /// Declare or clear an instance's loader component. The previous marker
    /// keeps launching until the next install commits.
    pub fn set_instance_loader(
        &self,
        request: SetInstanceLoaderRequest,
    ) -> Result<ylmcl_contract::InstanceSummary, CommandError> {
        instances::set_loader(self.require_data_dir()?, request)
    }

    /// Import a local client pack as a new instance. Managed
    /// files are verified and overrides copied; the instance still needs the
    /// normal install job before it can launch.
    pub async fn import_modpack(
        &self,
        request: ImportModpackRequest,
    ) -> Result<ImportModpackResponse, CommandError> {
        modpack::import_local(self, self.require_data_dir()?, request).await
    }

    pub async fn observe_pack_import<T>(
        &self,
        observer: impl Fn(ylmcl_contract::PackImportUpdate) + Send + Sync + 'static,
        operation: impl std::future::Future<Output = Result<T, CommandError>>,
    ) -> Result<T, CommandError> {
        transfer::observe(self, observer, operation).await
    }

    /// One control endpoint for pack acquisition, resources and install jobs.
    pub fn control_download(
        &self,
        id: &str,
        action: ylmcl_contract::DownloadAction,
    ) -> Result<bool, CommandError> {
        use ylmcl_contract::DownloadAction;
        if let Some(task) = self.transfers.get(id) {
            match action {
                DownloadAction::Cancel => task.token.cancel(),
                DownloadAction::Pause => task.token.set_paused(true),
                DownloadAction::Resume => task.token.set_paused(false),
            }
            return Ok(true);
        }
        let job = self.find(id).ok_or_else(|| unknown_job(id))?;
        if job.is_finished() {
            return Ok(false);
        }
        match action {
            DownloadAction::Cancel => Ok(job.request_cancel()),
            DownloadAction::Pause | DownloadAction::Resume => {
                Ok(job.set_paused(matches!(action, DownloadAction::Pause)))
            }
        }
    }

    /// Start one installed version. Returns after the child is spawned, or
    /// after it exits when the request asked to wait. Every launch creates an
    /// owned runtime session, whether it names an instance or an ad-hoc game
    /// directory.
    pub async fn launch(&self, request: LaunchRequest) -> Result<LaunchReport, CommandError> {
        if self.inner.lock().unwrap().shutting_down {
            return Err(CommandError::invalid_argument("launcher is shutting down"));
        }
        let settings = match request.instance_id.as_deref() {
            Some(id) => version_settings::overrides(self.require_data_dir()?, id)?,
            None => Default::default(),
        };
        let identity = match self.auth.as_ref() {
            Some(auth) => {
                auth.launch_identity(request.account_id.as_deref(), settings.login.as_ref())
                    .await?
            }
            None => {
                if request.account_id.is_some() {
                    return Err(CommandError::new(
                        ErrorCode::InvalidArgument,
                        "this service has no data directory; account launches need one",
                    ));
                }
                None
            }
        };
        runtime::launch(
            &self.config,
            &self.coordination,
            request,
            identity.as_ref(),
            settings,
        )
        .await
    }

    /// Runtime sessions of one persisted instance, including terminal records
    /// written by earlier launcher processes.
    pub fn list_instance_sessions(
        &self,
        instance_id: &str,
    ) -> Result<ListSessionsResponse, CommandError> {
        runtime::list_instance_sessions(&self.config, &self.coordination, instance_id)
    }

    /// Runtime sessions of an ad-hoc game directory.
    pub fn list_game_sessions(
        &self,
        game_dir: &Path,
    ) -> Result<ListSessionsResponse, CommandError> {
        runtime::list_game_sessions(&self.coordination, game_dir)
    }

    fn require_data_dir(&self) -> Result<&Path, CommandError> {
        self.config.data_dir.as_deref().ok_or_else(|| {
            CommandError::new(
                ErrorCode::InvalidArgument,
                "this service has no data directory; instance commands require one",
            )
        })
    }

    /// Accept one install job and return its id immediately. Call
    /// `subscribe` before this if the caller must not miss events.
    ///
    /// The job owns the instance/game-directory scope until it terminates. A
    /// launch on the same scope is rejected while it runs, and a previous
    /// session whose game process may still be alive is rejected instead of
    /// being overwritten.
    pub fn start_install(
        &self,
        request: StartInstallRequest,
    ) -> Result<StartInstallResponse, CommandError> {
        let instance = match request.instance_id.as_deref() {
            Some(instance_id) => {
                let registry = instances::find(self.require_data_dir()?, instance_id)?;
                let instance = registry
                    .find(instance_id)
                    .ok_or_else(|| {
                        CommandError::invalid_argument("instance disappeared; refresh and retry")
                    })?
                    .clone();
                instance.ensure_supported_install()?;
                Some(instance)
            }
            None => None,
        };
        let settings = install::Settings::resolve(&self.config, &request, instance)?;
        let job_id = job::next_id();
        let owner = runtime::BusyOwner::Install(job_id.clone());
        let job = {
            let mut state = self.inner.lock().unwrap();
            if state.shutting_down {
                return Err(CommandError::invalid_argument("launcher is shutting down"));
            }
            if let Some(current) = state.current.as_ref() {
                if !current.is_finished() {
                    return Err(CommandError::invalid_argument(format!(
                        "an install job is already running: {}",
                        current.id
                    )));
                }
            }
            runtime::acquire_scope(&self.coordination, &settings.scope, owner.clone())?;
            if let Err(error) =
                runtime::ensure_previous_session_is_settled(&self.coordination, &settings.scope)
            {
                runtime::release_scope(&self.coordination, &settings.scope, &owner);
                return Err(error);
            }
            if let Some(finished) = state.current.take() {
                state.finished.push(finished);
                if state.finished.len() > RETAINED_JOBS {
                    state.finished.remove(0);
                }
            }
            let title = settings
                .instance
                .as_ref()
                .map(|instance| instance.document.name.clone())
                .unwrap_or_else(|| format!("Minecraft {}", settings.version));
            let job = Arc::new(Job::new(job_id, settings.root.join("assets"), title));
            state.current = Some(Arc::clone(&job));
            job
        };

        let config = self.config.clone();
        let events = self.events.clone();
        let download_runtime = self.download_runtime.clone();
        let coordination = Arc::clone(&self.coordination);
        let job_for_task = Arc::clone(&job);
        let job_id = job.id.clone();
        let settings_for_record = settings.clone();
        let scope = settings.scope.clone();
        let owner_for_task = owner.clone();
        tokio::spawn(async move {
            // The pipeline runs in its own task so that a panic inside it is
            // observable: a task that panics never returns a value, and a job
            // stuck in `Running` would make `wait` hang forever. The JoinError
            // is turned into a terminal outcome here, which is the only place
            // that knows a job exists at all.
            let pipeline_job = Arc::clone(&job_for_task);
            let pipeline_events = events.clone();
            let pipeline = tokio::spawn(async move {
                transfer::scope(
                    pipeline_job.cancel.clone(),
                    install::run(
                        pipeline_job,
                        download_runtime,
                        config,
                        settings,
                        pipeline_events,
                    ),
                )
                .await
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
            if let (Some(instance), JobOutcome::Succeeded(install)) =
                (settings_for_record.instance.as_ref(), &outcome)
            {
                if let Err(error) = instances::record_install(instance, install).await {
                    eprintln!(
                        "instance {} installed, but its record could not be updated: {error}",
                        instance.id()
                    );
                }
            }
            runtime::release_scope(&coordination, &scope, &owner_for_task);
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
        let cancelled = !job.is_finished() && job.request_cancel();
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
            activity: Some(job.activity()),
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

    /// Stop new work, cancel interactive authorization and await installation
    /// cancellation or durable commit. Games continue running when the launcher exits.
    pub async fn shutdown(&self) {
        if let Some(auth) = self.auth.as_ref() {
            auth.shutdown();
        }
        let current = {
            let mut state = self.inner.lock().unwrap();
            state.shutting_down = true;
            state.current.clone()
        };
        if let Some(job) = &current {
            job.request_cancel();
        }
        self.transfers.shutdown().await;
        if let Some(job) = current {
            job.wait().await;
        }
    }

    /// The job's cancellation handle, sharing the pre-commit cancellation gate.
    pub fn cancel_handle(&self, job_id: &str) -> Option<CancelHandle> {
        self.find(job_id).map(|job| CancelHandle { job })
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
    job: Arc<Job>,
}

impl CancelHandle {
    pub fn cancel(&self) {
        self.job.request_cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.job.cancel.is_cancelled()
    }
}

fn unknown_job(job_id: &str) -> CommandError {
    CommandError::invalid_argument(format!("unknown job: {job_id}"))
}
