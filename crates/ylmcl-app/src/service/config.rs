//! Immutable defaults shared by all work in a launcher profile.
use crate::{
    auth, resource_source, DEFAULT_FABRIC_META_URL, DEFAULT_FORGE_MAVEN_URL, DEFAULT_MANIFEST_URL,
    DEFAULT_NEOFORGE_MAVEN_URL,
};
use std::{path::PathBuf, time::Duration};
use ylmcl_contract::{ConcurrencyLimit, SourceMode};
use ylmcl_download::CacheGcPolicy;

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
    /// The community resource source host. Tests point this at a local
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
