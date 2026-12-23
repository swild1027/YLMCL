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

mod service {
    mod accounts;
    pub(super) mod config;
    mod discovery;
    pub(super) mod install;
    pub(super) mod jobs;
    mod launch;
    pub(super) mod lifecycle;
}
pub use service::{
    config::{AppConfig, LaunchTestHook},
    jobs::CancelHandle,
    lifecycle::IdleExitPermit,
};
use service::{install::InstallAdmission, jobs::unknown_job, lifecycle::Lifecycle};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::sync::broadcast;
use ylmcl_contract::{CommandError, ErrorCode};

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

/// The application service. Cheap to share: every field is either immutable or
/// explicitly synchronized.
#[derive(Clone)]
pub struct AppService {
    client: reqwest::Client,
    curseforge_client: reqwest::Client,
    download_runtime: ylmcl_download::DownloadRuntime,
    config: Arc<AppConfig>,
    events: broadcast::Sender<JobEvent>,
    lifecycle: Lifecycle,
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
            config: Arc::new(config),
            events,
            lifecycle: Lifecycle::default(),
            coordination: runtime::new_coordination(),
            volatile_attempts: Default::default(),
            auth,
            settings_update: Arc::new(Mutex::new(())),
            catalog_manifest: Arc::new(catalog::ManifestCache::default()),
            version_scan: Arc::new(Mutex::new(None)),
            tasks: Arc::new(tasks),
        })
    }

    fn require_data_dir(&self) -> Result<&Path, CommandError> {
        self.config.data_dir.as_deref().ok_or_else(|| {
            CommandError::new(
                ErrorCode::InvalidArgument,
                "this service has no data directory; instance commands require one",
            )
        })
    }
}

/// Timestamps for persisted records. Scheduling uses monotonic Instant.
fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
