//! ARCH-BOUNDARY(app): Single business entry for CLI/GPUI. Job owns terminal
//! truth; runtime owns Child/scope; instances owns persistence. Transports must
//! not reconstruct these states. shutdown awaits install, not all in-flight launches.
//! The shared application service: one place that turns command DTOs
//! into real work.
//!
//! The CLI and GPUI shell call this crate instead of composing
//! the metadata fetch, the plan, the downloader and the orchestrator
//! themselves. It deliberately owns no transport of its own: the shell passes
//! DTOs in, receives DTOs and a job event stream out, and does not depend on
//! a UI runtime or a CLI subprocess.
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
pub mod addons;
mod appearance;
pub use appearance::wardrobe;
mod auth;
mod auth_service;
mod bookmarks;
mod cache_maintenance;
mod catalog;
mod catalog_install;
pub mod catalog_provider;
mod checklist;
mod credentials;
mod curseforge;
mod download_problem;
mod environment;
mod export;
mod game_files;
pub mod storage_center;
pub use export::migration::selection as export_selection;
mod install;
pub mod install_events;
mod install_request;
mod installer;
mod installer_fingerprint;
mod instance_service;
pub use instance_service::InstanceShelf;
mod instances;
mod java;
mod java_catalog;
mod java_install;
pub mod keys;
use ylmcl_orchestrator::java_probe;
#[cfg(windows)]
mod java_process;
mod java_remove;
mod java_settings;
#[cfg(windows)]
mod java_windows;
mod job;
mod launch;
mod launch_attempt;
mod launch_settings;
mod littleskin;
mod managed_sharing;
mod material_sources;
mod metadata;
mod modpack;
pub use managed_sharing::{
    SharingAction, SharingOverview, SharingPreview, SharingReport, SharingScan, SharingState,
};
mod server_hangar;
pub use cache_maintenance::{CacheCleanup, CacheCleanupResult, CacheReview, SharedCacheReview};
pub use modpack::{intake, PackMaterialUsage};
mod mods;
pub use mods::{ModBatchReport, ModInventory, ModToggleOutcome};
mod player;
pub use player::world_management as saves;
pub use ylmcl_history as history;
mod raster;
mod recipe;
mod resource_install;
mod resource_names;
mod resource_source;
mod runtime;
pub use runtime::{DesktopSessionControl, SessionActivity, SessionExit};
pub type BeforeGameSpawn = Box<dyn FnOnce() -> Result<(), String> + Send + Sync>;
mod server_creation;
mod session_log;
mod source;
mod tasks;
mod url_download;
mod version_pools;
pub use version_pools::cover_media_type;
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
    ImportModpackResponse, JobStatusSnapshot, LaunchReport, LaunchRequest, ListSessionsResponse,
    ListVersionsResponse, ResourceFilesRequest, ResourceFilesResponse, ResourceQuery,
    ResourceQueryResult, ResourceSource, SetInstanceLoaderRequest, SourceMode, SourcePreference,
    StartAuthRequest, StartInstallRequest, StartInstallResponse,
};
use ylmcl_download::CacheGcPolicy;

pub use auth::AuthSettings;
pub use job::{job_event_to_dto, JobEvent, JobOutcome};
pub use metadata::DEFAULT_MANIFEST_URL;
pub use resource_source::DEFAULT_MODRINTH_API_URL;
pub use source::{DEFAULT_FABRIC_META_URL, DEFAULT_FORGE_MAVEN_URL, DEFAULT_NEOFORGE_MAVEN_URL};
pub use version_service::{GameLogin, InstanceCard};
pub use ylmcl_core::product_version::ProductVersion;
pub use ylmcl_download::{
    download_progress_channel, AdaptiveConfig, CancelToken as ExtensionTransferControl,
};

use job::Job;

/// Service-level configuration shared by every job. Per-request values
/// (version, game directory, cache, concurrency, source) travel in the
/// `StartInstallRequest` DTO instead.
#[derive(Debug, Clone)]
pub struct AppConfig {
    /// Official Java metadata API; a controlled fixture may replace it in tests.
    pub java_api_url: String,
    /// The version manifest host. Tests point this at a local HTTP fixture.
    pub manifest_url: String,
    /// The Fabric loader profile host. Tests point this at a local HTTP fixture.
    pub fabric_meta_url: String,
    /// M2: the community resource source host. Tests point this at a local
    /// HTTP fixture; it is not a second registry or a business rule owner.
    pub modrinth_api_url: String,
    /// Interactive pack clients can wait for verified files. Empty disables directory probing.
    pub pack_inbox: Option<PathBuf>,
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
    #[cfg(any(test, feature = "pack-fixture"))]
    #[doc(hidden)]
    pub pack_fixture: bool,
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
            java_api_url: "https://api.adoptium.net".into(),
            manifest_url: DEFAULT_MANIFEST_URL.to_string(),
            fabric_meta_url: DEFAULT_FABRIC_META_URL.to_string(),
            pack_inbox: None,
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
            #[cfg(any(test, feature = "pack-fixture"))]
            pack_fixture: false,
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
}

enum InstallAdmission {
    Started(StartInstallResponse),
    Waiting(Arc<Job>),
}

/// The application service. Cheap to share: every field is either immutable or
/// explicitly synchronized.
#[derive(Clone)]
pub struct AppService {
    client: reqwest::Client,
    curseforge_client: reqwest::Client,
    download_runtime: ylmcl_download::DownloadRuntime,
    config: AppConfig,
    events: broadcast::Sender<JobEvent>,
    inner: Arc<Mutex<ServiceState>>,
    coordination: runtime::SharedCoordination,
    volatile_attempts: Arc<Mutex<Vec<ylmcl_contract::LaunchAttempt>>>,
    /// Microsoft accounts are optional: a service configured without a data
    /// directory keeps working for installs and offline launches, and answers
    /// account commands with an explicit error instead of a fake account.
    auth: Option<Arc<auth_service::OnlineAccounts>>,
    settings_update: Arc<Mutex<()>>,
    catalog_manifest: Arc<catalog::ManifestCache>,
    /// One scan enumerator at a time; the last task stays queryable until a new
    /// scan replaces it.
    version_scan: Arc<Mutex<Option<Arc<version_pools::ScanTask>>>>,
    tasks: Arc<tasks::Tasks>,
}

impl AppService {
    pub fn new(config: AppConfig) -> Result<Self, CommandError> {
        let mut builder = reqwest::Client::builder()
            .use_rustls_tls()
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 10
                    || attempt
                        .previous()
                        .last()
                        .is_none_or(|from| !ylmcl_download::secure_redirect(from, attempt.url()))
                {
                    return attempt.error("invalid redirect or HTTPS downgrade");
                }
                attempt.follow()
            }))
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
        let download_runtime =
            ylmcl_download::DownloadRuntime::new(&install::file_download_config(&config)?)
                .map_err(|error| CommandError::new(ErrorCode::NetworkFailed, error.to_string()))?
                .with_replacement_check(material_sources::replacement_check(
                    config.data_dir.as_deref(),
                ))
                .with_material_library(
                    config
                        .data_dir
                        .as_ref()
                        .map(|p| p.join("material-library.json")),
                );
        let auth = auth_dir.map(|dir| {
            Arc::new(auth_service::OnlineAccounts::new(
                client.clone(),
                strict_client.clone(),
                &dir,
                config.auth.clone(),
                config.data_dir.clone(),
            ))
        });
        let tasks = tasks::Tasks::deferred(config.data_dir.as_deref());
        Ok(Self {
            client,
            curseforge_client: strict_client,
            download_runtime,
            config,
            events,
            inner: Arc::new(Mutex::new(ServiceState {
                shutting_down: false,
                current: None,
            })),
            coordination: runtime::new_coordination(),
            volatile_attempts: Default::default(),
            auth,
            settings_update: Arc::new(Mutex::new(())),
            catalog_manifest: Arc::new(catalog::ManifestCache::default()),
            version_scan: Arc::new(Mutex::new(None)),
            tasks: Arc::new(tasks),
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

    pub fn abandon_littleskin_profile(&self, attempt_id: &str) -> Result<(), CommandError> {
        self.require_auth()?.abandon_littleskin_profile(attempt_id);
        Ok(())
    }

    pub async fn select_littleskin_profile(
        &self,
        request: &ylmcl_contract::SelectLittleSkinProfileRequest,
    ) -> Result<ylmcl_contract::LittleSkinLogin, CommandError> {
        self.require_auth()?
            .select_littleskin_profile(request)
            .await
    }

    pub fn create_offline_account(&self, name: &str) -> Result<AccountsResponse, CommandError> {
        self.require_auth()?.create_offline(name)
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

    /// Explicitly selected, bounded JSON subscription (home layout or release notices).
    pub async fn read_workspace_feed(
        &self,
        address: &str,
    ) -> Result<serde_json::Value, CommandError> {
        let invalid = |msg: &str| CommandError::invalid_argument(msg);
        let url = reqwest::Url::parse(address).map_err(|_| invalid("订阅地址无效"))?;
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(invalid("请输入不含账号密码的 HTTPS 地址"));
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(12))
            .build()
            .map_err(|e| invalid(&e.to_string()))?;
        let mut response = client
            .get(url)
            .send()
            .await
            .map_err(|e| invalid(&e.without_url().to_string()))?;
        if !response.status().is_success() {
            return Err(invalid(&format!("订阅源返回 HTTP {}", response.status())));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| invalid(&e.without_url().to_string()))?
        {
            if bytes.len() + chunk.len() > 65536 {
                return Err(invalid("订阅文件超过 64 KiB"));
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| invalid("订阅源没有返回有效 JSON"))
    }

    /// The version-list manifest, using the persisted `sources.version_list`
    /// preference. Without a data directory it keeps the frozen default.
    pub async fn list_versions(&self) -> Result<ListVersionsResponse, CommandError> {
        let preference = self.version_list_preference()?;
        let manifest = self
            .catalog_manifest
            .load(&self.client, &self.config, preference)
            .await?;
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
        #[cfg(any(test, feature = "pack-fixture"))]
        if self.config.pack_fixture {
            return Ok(curseforge::Api::fixture(&self.curseforge_client));
        }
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
        catalog::game_catalog(
            &self.catalog_manifest,
            &self.client,
            &self.config,
            preference,
            request,
        )
        .await
    }

    /// M5-2B-1: the component catalog for one exact game version. Discovery
    /// only; the one-confirmation install remains a 2B-2 use case.
    pub async fn component_catalog(
        &self,
        request: ComponentCatalogRequest,
    ) -> Result<CatalogSnapshot, CommandError> {
        let preference = self.version_list_preference()?;
        catalog::component_catalog(
            &self.catalog_manifest,
            &self.client,
            &self.config,
            preference,
            request,
        )
        .await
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
        let task = self.start_download(ylmcl_contract::DownloadRecipe::PreparePack(request))?;
        self.download_result(&task.task_id).await
    }

    /// One control endpoint for pack acquisition, resources and install jobs.
    pub fn control_download(
        &self,
        id: &str,
        action: ylmcl_contract::DownloadAction,
    ) -> Result<bool, CommandError> {
        use ylmcl_contract::DownloadAction;
        let job = self.tasks.get(id)?;
        if job.is_finished() || !job.is_live() {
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
        self.launch_recorded(
            request,
            java_settings::LaunchJavaMode::Download,
            None,
            None,
            &|_| {},
        )
        .await
    }

    pub async fn launch_desktop(
        &self,
        request: LaunchRequest,
        download_java: bool,
        force_java: Option<PathBuf>,
    ) -> Result<LaunchReport, CommandError> {
        self.launch_desktop_observed(request, download_java, force_java, None, &|_| {})
            .await
    }

    pub async fn launch_desktop_observed(
        &self,
        request: LaunchRequest,
        download_java: bool,
        force_java: Option<PathBuf>,
        settled: Option<tokio::sync::oneshot::Sender<()>>,
        observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
    ) -> Result<LaunchReport, CommandError> {
        let mode = if force_java.is_some() {
            java_settings::LaunchJavaMode::Force
        } else if download_java {
            java_settings::LaunchJavaMode::ReplaceMissing
        } else {
            java_settings::LaunchJavaMode::Check
        };
        self.launch_recorded(
            request,
            mode,
            force_java,
            settled.map(DesktopSessionControl::observe).map(Into::into),
            observe,
        )
        .await
    }

    pub async fn launch_desktop_session(
        &self,
        request: LaunchRequest,
        download_java: bool,
        force_java: Option<PathBuf>,
        control: DesktopSessionControl,
        observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
    ) -> Result<LaunchReport, CommandError> {
        self.launch_desktop_session_checked(
            request,
            download_java,
            force_java,
            control,
            None,
            observe,
        )
        .await
    }

    pub async fn launch_desktop_session_checked(
        &self,
        request: LaunchRequest,
        download_java: bool,
        force_java: Option<PathBuf>,
        control: DesktopSessionControl,
        before_spawn: Option<BeforeGameSpawn>,
        observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
    ) -> Result<LaunchReport, CommandError> {
        let mode = if force_java.is_some() {
            java_settings::LaunchJavaMode::Force
        } else if download_java {
            java_settings::LaunchJavaMode::ReplaceMissing
        } else {
            java_settings::LaunchJavaMode::Check
        };
        self.launch_recorded(
            request,
            mode,
            force_java,
            Some(runtime::DesktopStart {
                control,
                before_spawn,
            }),
            observe,
        )
        .await
    }

    async fn launch_recorded(
        &self,
        mut request: LaunchRequest,
        mode: java_settings::LaunchJavaMode,
        force_java: Option<PathBuf>,
        settled: Option<runtime::DesktopStart>,
        observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
    ) -> Result<LaunchReport, CommandError> {
        let resume = request.resume_missing_java;
        if resume
            && (request.attempt_id.is_none()
                || !matches!(
                    mode,
                    java_settings::LaunchJavaMode::Force
                        | java_settings::LaunchJavaMode::ReplaceMissing
                ))
        {
            return Err(CommandError::invalid_argument(
                "续接启动需要原启动编号和本次 Java 选择。",
            ));
        }
        let mut attempt = launch_attempt::Attempt::begin(self, &request, resume).await?;
        let result = async {
            if let Some(path) = force_java {
                observe(ylmcl_contract::LaunchStage::SelectingJava);
                if let Some(a) = &mut attempt {
                    a.observe(ylmcl_contract::LaunchStage::SelectingJava);
                }
                request.java = Some(self.java_executable(path).await?);
            }
            self.launch_with_java(request, mode, settled, observe, attempt.as_mut())
                .await
        }
        .await;
        if let Some(attempt) = attempt {
            attempt.finish(&result).await;
        }
        result
    }

    async fn launch_with_java(
        &self,
        request: LaunchRequest,
        java_mode: java_settings::LaunchJavaMode,
        settled: Option<runtime::DesktopStart>,
        observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
        mut attempt: Option<&mut launch_attempt::Attempt>,
    ) -> Result<LaunchReport, CommandError> {
        if let Some(a) = attempt.as_deref_mut() {
            a.observe(ylmcl_contract::LaunchStage::CheckingIdentity);
        }
        observe(ylmcl_contract::LaunchStage::CheckingIdentity);
        if self.inner.lock().unwrap().shutting_down {
            return Err(CommandError::invalid_argument("launcher is shutting down"));
        }
        let instance = request
            .instance_id
            .as_deref()
            .map(|id| instances::load(self.require_data_dir()?, id))
            .transpose()?;
        let saved_login = instance
            .as_ref()
            .and_then(|instance| instance.document.settings.login.as_ref());
        let identity = match self.auth.as_ref() {
            Some(auth) => {
                auth.launch_identity(request.account_id.as_deref(), saved_login)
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
            self,
            &self.coordination,
            request,
            identity.as_ref(),
            instance,
            java_mode,
            settled,
            observe,
            attempt,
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
        self.start_matching_install(request, None)
    }

    /// Continue the exact game produced by "create only". The id is never
    /// inferred from a name. Check the same document the installer consumes.
    pub fn install_created_game(
        &self,
        id: &str,
        expected: &ylmcl_contract::CreateInstanceRequest,
        installer_java: Option<PathBuf>,
    ) -> Result<StartInstallResponse, CommandError> {
        let mut request = StartInstallRequest::for_instance(id);
        request.installer_java = installer_java;
        self.start_matching_install(request, Some(install_request::Expected::Created(expected)))
    }

    /// Fill missing files using the reviewed version. This never changes the
    /// loader declaration. Installer credentials apply only to the current job.
    pub fn start_reviewed_game_install(
        &self,
        shown: &ylmcl_contract::InstanceSummary,
        installer_java: Option<PathBuf>,
        installer_sha1: Option<String>,
    ) -> Result<StartInstallResponse, CommandError> {
        if (installer_java.is_some() || installer_sha1.is_some())
            && !shown
                .components
                .iter()
                .any(|c| matches!(c.id.as_str(), "forge" | "neoforge"))
        {
            return Err(CommandError::invalid_argument(
                "当前版本不需要单独运行加载器安装器。",
            ));
        }
        if installer_sha1
            .as_ref()
            .is_some_and(|s| s.len() != 40 || !s.bytes().all(|v| v.is_ascii_hexdigit()))
        {
            return Err(CommandError::invalid_argument(
                "安装器 SHA-1 应为 40 位十六进制字符。",
            ));
        }
        let mut request = StartInstallRequest::for_instance(&shown.id);
        request.installer_java = installer_java;
        request.installer_sha1 = installer_sha1;
        self.start_matching_install(request, Some(install_request::Expected::Existing(shown)))
    }
    fn start_matching_install(
        &self,
        request: StartInstallRequest,
        expected: Option<install_request::Expected<'_>>,
    ) -> Result<StartInstallResponse, CommandError> {
        match self.start_install_job(request, None, expected)? {
            InstallAdmission::Started(response) => Ok(response),
            InstallAdmission::Waiting(job) => Err(CommandError::invalid_argument(format!(
                "an install job is already running: {}",
                job.id
            ))),
        }
    }

    fn start_install_job(
        &self,
        mut request: StartInstallRequest,
        provided: Option<Arc<Job>>,
        expected: Option<install_request::Expected<'_>>,
    ) -> Result<InstallAdmission, CommandError> {
        let instance = match request.instance_id() {
            Some(instance_id) => {
                let data = self.require_data_dir()?;
                let instance = instances::load(data, instance_id)?;
                if let Some(guard) = &expected {
                    guard.check(&instance)?;
                }
                if let Some(job) = provided.as_ref() {
                    job.check_prepared_target(data, &instance)?;
                }
                instance.ensure_supported_install()?;
                Some(instance)
            }
            None => None,
        };
        let mut settings = install::Settings::resolve(&self.config, &request, instance)?;
        let cache = std::path::absolute(
            settings
                .cache
                .clone()
                .or_else(|| match expected.as_ref() {
                    Some(install_request::Expected::Fresh(_)) => {
                        self.config.data_dir.as_ref().map(|p| p.join("cache"))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| settings.root.join(".ylmcl-download-cache")),
        )
        .map_err(|error| {
            CommandError::invalid_argument(format!("cannot resolve cache: {error}"))
        })?;
        settings.cache = Some(cache.clone());
        request.cache = Some(cache.clone());
        if let ylmcl_contract::InstallDestination::Directory { version, game_dir } =
            &mut request.target
        {
            game_dir.clone_from(&settings.root);
            version.clone_from(&settings.version);
        }
        request.concurrency = Some(settings.concurrency);
        request.source_mode = Some(settings.source_mode);
        let job_id = provided
            .as_ref()
            .map_or_else(job::next_id, |job| job.id.clone());
        let job = {
            let mut state = self.inner.lock().unwrap();
            if state.shutting_down {
                return Err(CommandError::invalid_argument("launcher is shutting down"));
            }
            if let Some(current) = state.current.as_ref() {
                if !current.is_finished() {
                    return Ok(InstallAdmission::Waiting(Arc::clone(current)));
                }
                let _settled = current.delivery.lock().unwrap();
            }
            let title = settings
                .instance
                .as_ref()
                .map(|instance| instance.document.name.clone())
                .unwrap_or_else(|| format!("Minecraft {}", settings.version));
            let job = provided.unwrap_or_else(|| {
                Arc::new(Job::new(
                    job_id,
                    settings.root.join("assets"),
                    title.clone(),
                ))
            });
            job.reserve_scope(&self.coordination, settings.scope.clone())?;
            if let Err(error) = self.tasks.register(
                &job,
                ylmcl_contract::DownloadRecipe::Install(request.clone()),
                self.config.data_dir.as_deref(),
                Some(cache),
            ) {
                job.scope_guard.lock().unwrap().take();
                return Err(error);
            }
            if let (Some(install_request::Expected::Fresh(req)), Some(item)) =
                (expected, settings.instance.as_ref())
            {
                job.note_creation(install_request::Creation::capture(req, item));
            }
            if let Err(error) = job.bind_install(request, &title) {
                job.finish(JobOutcome::Failed(error.clone()));
                return Err(error);
            }
            job.set_phase("preparing");
            state.current = Some(Arc::clone(&job));
            job
        };

        let service = self.clone();
        let events = self.events.clone();
        let coordination = Arc::clone(&self.coordination);
        let job_for_task = Arc::clone(&job);
        let job_id = job.id.clone();
        let cleanup_config = self.config.clone();
        let game_dir = settings.root.clone();
        tokio::spawn(async move {
            // The pipeline runs in its own task so that a panic inside it is
            // observable: a task that panics never returns a value, and a job
            // stuck in `Running` would make `wait` hang forever. The JoinError
            // is turned into a terminal outcome here, which is the only place
            // that knows a job exists at all.
            let pipeline_job = Arc::clone(&job_for_task);
            let pipeline_events = events.clone();
            let pipeline = tokio::spawn(async move {
                install::run(pipeline_job, service, settings, pipeline_events).await
            });
            let mut outcome = match pipeline.await {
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
            if matches!(outcome, JobOutcome::Cancelled) && !job_for_task.preserve_for_exit() {
                if let Err(error) =
                    job_for_task.cleanup_owned_instance(&cleanup_config, &coordination)
                {
                    outcome = JobOutcome::Failed(error);
                }
            }
            job_for_task.finish(outcome.clone());
            // `install::run` awaited its event forwarder, so every progress
            // event is already queued ahead of this terminal notification.
            let _ = events.send(JobEvent::Finished {
                job_id: job_id.clone(),
                outcome,
            });
        });

        Ok(InstallAdmission::Started(StartInstallResponse {
            job_id: job.id.clone(),
            game_dir,
        }))
    }

    /// Ask the running job to stop. `cancelled: false` means the job had
    /// already reached a terminal state; no terminal event is fabricated for
    /// that case, and the caller should read `status` for the real outcome.
    pub fn cancel(&self, job_id: &str) -> Result<CancelResponse, CommandError> {
        let job = self.tasks.get(job_id)?;
        let cancelled = job.is_live() && !job.is_finished() && job.request_cancel();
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
        self.tasks.install_status(job_id)
    }

    /// Wait for one job's terminal outcome. Returns immediately for a finished
    /// job, so a reconnecting shell can recover the result it missed.
    pub async fn wait(&self, job_id: &str) -> Result<JobOutcome, CommandError> {
        let job = self.tasks.get(job_id)?;
        if !job.is_live() && !job.is_finished() {
            return Err(CommandError::invalid_argument(
                "任务执行已中断，请从任务列表继续。",
            ));
        }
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
            job.interrupt();
        }
        self.tasks.shutdown().await;
        if let Some(job) = current {
            job.wait().await;
        }
        self.download_runtime.finish_maintenance().await;
    }

    /// Wait for existing work without asking any task to stop. Sealing idle
    /// admission and checking the live jobs use the same gate as start_download.
    pub async fn wait_for_idle_exit(&self) -> Result<IdleExitPermit, CommandError> {
        let mut changed = self.subscribe_download_changes();
        loop {
            let jobs = {
                let mut state = self.inner.lock().unwrap();
                if state.shutting_down {
                    return Err(CommandError::invalid_argument("启动器正在退出。"));
                }
                let mut jobs = self.tasks.active_jobs();
                if let Some(current) = &state.current {
                    if !current.is_settled() && !jobs.iter().any(|job| Arc::ptr_eq(job, current)) {
                        jobs.push(current.clone());
                    }
                }
                if jobs.is_empty() {
                    state.shutting_down = true;
                    return Ok(IdleExitPermit {
                        service: self.clone(),
                        committed: false,
                    });
                }
                jobs
            };
            if jobs
                .iter()
                .any(|job| job.task_summary().state == ylmcl_contract::DownloadTaskState::Paused)
            {
                return Err(CommandError::invalid_argument(
                    "还有手动暂停的下载，已保留启动器。",
                ));
            }
            for job in jobs {
                tokio::select! {
                    _ = job.wait() => {}
                    _ = changed.changed() => break,
                }
            }
        }
    }

    pub fn background_work_is_running(&self) -> bool {
        let state = self.inner.lock().unwrap();
        state.current.as_ref().is_some_and(|job| !job.is_settled())
            || self
                .tasks
                .active_jobs()
                .iter()
                .any(|job| job.task_summary().state == ylmcl_contract::DownloadTaskState::Running)
    }

    /// The job's cancellation handle, sharing the pre-commit cancellation gate.
    pub fn cancel_handle(&self, job_id: &str) -> Option<CancelHandle> {
        self.tasks.live_job(job_id).map(|job| CancelHandle { job })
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
            .tasks
            .live_job(job_id)
            .map(|job| job.assets_dir.clone())
            .unwrap_or_default();
        job::job_event_to_dto(event, &assets_dir)
    }
}

/// A reversible seal while the final game owner is being handed off.
pub struct IdleExitPermit {
    service: AppService,
    committed: bool,
}

impl IdleExitPermit {
    pub fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for IdleExitPermit {
    fn drop(&mut self) {
        if !self.committed {
            self.service.inner.lock().unwrap().shutting_down = false;
        }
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

/// Timestamps for persisted records. Scheduling uses monotonic Instant.
fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
