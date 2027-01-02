use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::header::{
    ACCEPT_ENCODING, CONTENT_RANGE, ETAG, IF_RANGE, LAST_MODIFIED, LOCATION, RANGE, RETRY_AFTER,
};
use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use tokio::fs::{self, File, OpenOptions};
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, watch, Semaphore, SemaphorePermit};
use tokio::time::timeout;

use ylmcl_storage::atomic::atomic_replace;
use ylmcl_storage::atomic::AtomicFile;
use ylmcl_storage::{hash_bytes, FileHash, HashAlgorithm, Integrity, StorageError};

use crate::admission::{Admission, RequestClass, RequestPermit, TaskAdmission};
use crate::error::DownloadError;
use crate::health::{SourceHealth, SourceHealthConfig};
use crate::mirror::{expand_sources, DownloadSourceMode};
use crate::rate::RateLimiter;

#[path = "probe.rs"]
mod probe;
#[path = "rescue.rs"]
mod rescue;

/// Suffix of an in-progress partial file. Changed only here and in [`part_path`].
pub const PART_SUFFIX: &str = ".part";
/// Suffix of the metadata file that describes a partial file.
pub const PART_META_SUFFIX: &str = ".part.meta";
pub(crate) const BLOB_SUFFIX: &str = ".blob";
pub(crate) const BLOB_PART_SUFFIX: &str = ".blob.part";
pub(crate) const BLOB_PART_META_SUFFIX: &str = ".blob.part.meta";
const SMALL_FILE_LIMIT: u64 = 64 * 1024;
// All runtimes share an 8 MiB bound on accumulated small-file response bodies.
static SMALL_FILE_SLOTS: Semaphore = Semaphore::const_new(128);
// Coalesce HTTP/2 frames without multiplying the buffer by every queued file.
// The first durable prefix and subsequent checkpoints always flush explicitly.
static BULK_WRITE_SLOTS: Semaphore = Semaphore::const_new(32);
const BULK_BUFFER: usize = 128 * 1024;

/// A cooperative cancellation flag shared by the UI and one download task.
#[derive(Clone, Debug, Default)]
/// ARCH-BOUNDARY(cancel): Cooperative stop signal, not proof that rollback
/// succeeded. App owns cancellation admission and the final business outcome.
pub struct CancelToken {
    abort: AbortHandle,
    pause: Arc<Pause>,
    parents: Arc<[AbortHandle]>,
    probe: Option<Arc<crate::recovery::Probe>>,
    bounded: bool,
}
#[derive(Debug, Default)]
struct Pause {
    tracked: bool,
    retry_at: std::sync::OnceLock<Instant>,
    recovery: std::sync::OnceLock<crate::recovery::Control>,
    discard: std::sync::atomic::AtomicBool,
    part_cleanup_error: std::sync::Mutex<Option<std::io::Error>>,
    ledger: crate::cache::ownership::Ledger,
    paused: std::sync::Mutex<bool>,
    changed: std::sync::Condvar,
    signal: AbortHandle,
}
impl CancelToken {
    /// Only live, user-controlled jobs opt in. Catalog reads, command-line
    /// helpers and maintenance continue to have a bounded lifetime.
    pub fn enable_recovery(&self) {
        self.pause.recovery.get_or_init(Default::default);
    }
    pub(crate) fn recovery_control(&self) -> Option<&crate::recovery::Control> {
        self.pause.recovery.get().filter(|_| !self.bounded)
    }
    pub fn recovery_enabled(&self) -> bool {
        self.recovery_control().is_some()
    }
    pub fn network_wait(&self) -> Option<crate::NetworkWait> {
        self.recovery_control()?.status()
    }
    pub fn nudge_network(&self) -> bool {
        self.recovery_control().is_some_and(|state| state.nudge())
    }
    pub fn bounded(&self) -> Self {
        let mut child = self.clone();
        child.bounded = true;
        child
    }
    pub(crate) fn with_probe(&self, probe: Arc<crate::recovery::Probe>) -> Self {
        let mut child = self.clone();
        child.probe = Some(probe);
        child
    }

    /// Called once when a user explicitly re-executes a failed task.
    pub fn mark_manual_retry(&self) {
        self.pause.retry_at.get_or_init(Instant::now);
    }

    fn retry_at(&self) -> Option<Instant> {
        self.probe
            .as_ref()
            .map(|p| p.at)
            .or_else(|| self.pause.retry_at.get().copied())
    }

    pub fn for_task() -> Self {
        Self {
            pause: Arc::new(Pause {
                tracked: true,
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    /// Unlike a transport stop or shutdown, a player explicitly discarded this work.
    pub fn cancel_by_user(&self) {
        self.pause.discard.store(true, Ordering::Release);
        self.cancel();
    }
    pub(crate) fn discarded(&self) -> bool {
        self.pause.discard.load(Ordering::Acquire)
    }
    pub(crate) fn cache_admission(
        &self,
        root: &Path,
        lock: &Path,
    ) -> std::io::Result<Option<ylmcl_storage::FileLease>> {
        self.pause.ledger.acquire(root, lock, self.pause.tracked)
    }
    pub(crate) fn remember_new(&self, root: &Path, path: &Path) {
        if self.pause.tracked {
            self.pause.ledger.added(root, path);
        }
    }
    pub(crate) fn part_cleanup_failed(&self, error: std::io::Error) {
        self.pause
            .part_cleanup_error
            .lock()
            .unwrap()
            .get_or_insert(error);
    }
    pub fn settle_cache(&self, cancelled: bool) -> std::io::Result<()> {
        self.pause.ledger.settle(cancelled && self.discarded())?;
        self.pause
            .part_cleanup_error
            .lock()
            .unwrap()
            .take()
            .map_or(Ok(()), Err)
    }
    pub fn cancel(&self) {
        self.abort.abort();
        if self.parents.is_empty() {
            self.set_paused(false);
        } else {
            self.pause.changed.notify_all();
        }
    }
    /// A bounded preparation lane follows its parent's pause/stop, while its
    /// own stop cannot cancel or resume the owning install.
    pub fn child(&self) -> Self {
        let mut parents = self.parents.to_vec();
        parents.push(self.abort.clone());
        Self {
            abort: AbortHandle::default(),
            pause: Arc::clone(&self.pause),
            parents: parents.into(),
            bounded: self.bounded,
            probe: self.probe.clone(),
        }
    }
    pub fn is_cancelled(&self) -> bool {
        self.abort.is_aborted() || self.parents.iter().any(AbortHandle::is_aborted)
    }
    pub fn wait(&self) -> impl std::future::Future<Output = ()> + Send + 'static {
        let signal = self.abort.clone();
        let parents = Arc::clone(&self.parents);
        async move {
            if parents.is_empty() {
                signal.wait().await;
            } else {
                let waits: Vec<_> = std::iter::once(signal)
                    .chain(parents.iter().cloned())
                    .map(|signal| Box::pin(async move { signal.wait().await }))
                    .collect();
                futures_util::future::select_all(waits).await;
            }
        }
    }
    pub fn set_paused(&self, paused: bool) {
        let mut current = self.pause.paused.lock().unwrap();
        *current = paused;
        if let Some(control) = self.pause.recovery.get().filter(|_| paused) {
            control.pause();
        }
        self.pause.signal.sender.send_replace(paused);
        self.pause.changed.notify_all();
    }
    pub fn is_paused(&self) -> bool {
        *self.pause.paused.lock().unwrap()
    }
    pub async fn paused(&self) {
        self.pause.signal.wait().await
    }
    /// Gate the next network read or write. Cancellation wakes a paused task.
    pub async fn ready(&self) -> bool {
        let mut changed = self.pause.signal.sender.subscribe();
        while *changed.borrow_and_update() && !self.is_cancelled() {
            tokio::select! { _ = self.wait() => return false, _ = changed.changed() => {} }
        }
        !self.is_cancelled()
    }
    pub fn ready_blocking(&self) -> bool {
        let mut paused = self.pause.paused.lock().unwrap();
        while *paused && !self.is_cancelled() {
            paused = self.pause.changed.wait(paused).unwrap();
        }
        !self.is_cancelled()
    }
}

async fn wait_optional_cancel(token: Option<&CancelToken>) {
    match token {
        Some(token) => token.wait().await,
        None => std::future::pending::<()>().await,
    }
}

async fn wait_optional_pause(token: Option<&CancelToken>) {
    match token {
        Some(token) => token.paused().await,
        None => std::future::pending::<()>().await,
    }
}

enum SourceAttempt {
    SwitchTo(usize),
    Complete(DownloadReport),
    Paused,
}

/// A one-way tripwire shared by the failure circuit and every in-flight
/// download. It is separate from CancelToken: a circuit trip is a failed
/// install (exit code 3), never a user cancellation (exit code 130).
#[derive(Clone, Debug)]
pub struct AbortHandle {
    sender: Arc<watch::Sender<bool>>,
}

impl Default for AbortHandle {
    fn default() -> Self {
        Self {
            sender: Arc::new(watch::channel(false).0),
        }
    }
}

impl AbortHandle {
    pub fn abort(&self) {
        self.sender.send_replace(true);
    }

    /// Called once at the start of a run so a previous trip cannot poison it.
    pub fn reset(&self) {
        self.sender.send_replace(false);
    }

    pub fn is_aborted(&self) -> bool {
        *self.sender.borrow()
    }

    /// Resolves as soon as the handle is (or already was) tripped.
    pub async fn wait(&self) {
        if self.is_aborted() {
            return;
        }
        let mut receiver = self.sender.subscribe();
        loop {
            if *receiver.borrow() {
                return;
            }
            if receiver.changed().await.is_err() {
                return;
            }
        }
    }
}

/// Per-file retry state survives re-ranking. A redirect can have its own
/// deadline even though its original URL has no global cooldown.
#[derive(Clone, Default)]
struct SourceRound {
    used: u32,
    checksum_retried: bool,
    deferred: Option<(Instant, Duration, String)>,
}

impl SourceRound {
    fn defer(&mut self, delay: Duration, destination: &str) {
        self.deferred = Some((Instant::now(), delay, destination.to_owned()));
    }

    fn remaining(&self, now: Instant) -> Duration {
        self.deferred
            .as_ref()
            .map_or(Duration::ZERO, |(since, delay, _)| {
                delay.saturating_sub(now.saturating_duration_since(*since))
            })
    }
}

/// One artifact and its authorized routes, in initial preference order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadSpec {
    pub sources: Vec<String>,
    pub checksum: FileHash,
    pub size: Option<u64>,
    /// Whether a mirror may serve this artifact. False when the plan has no
    /// trustworthy SHA-1 for it (for example a Maven sidecar checksum).
    #[serde(default = "default_true")]
    pub mirror_allowed: bool,
}

fn default_true() -> bool {
    true
}

impl DownloadSpec {
    pub fn new(
        sources: impl IntoIterator<Item = impl Into<String>>,
        sha1: impl Into<String>,
        size: Option<u64>,
    ) -> Self {
        Self {
            sources: sources.into_iter().map(Into::into).collect(),
            checksum: FileHash::sha1(sha1),
            size,
            mirror_allowed: true,
        }
    }

    pub fn with_checksum(
        sources: impl IntoIterator<Item = impl Into<String>>,
        checksum: FileHash,
        size: Option<u64>,
    ) -> Self {
        Self {
            sources: sources.into_iter().map(Into::into).collect(),
            mirror_allowed: checksum.algorithm == HashAlgorithm::Sha1,
            checksum,
            size,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DownloadConfig {
    pub concurrency: usize,
    /// Maximum active requests to one scheme/host/port.
    pub origin_concurrency: usize,
    /// Per-origin guardrail. The global request ceiling stays independent.
    pub adaptive: Option<crate::AdaptiveConfig>,
    pub max_attempts: u32,
    pub base_backoff: Duration,
    pub max_backoff: Duration,
    pub idle_timeout: Duration,
    /// Time allowed for the server to send response headers. A slow but
    /// healthy body keeps using [`Self::idle_timeout`] per chunk.
    pub first_byte_timeout: Duration,
    pub connect_timeout: Duration,
    pub user_agent: String,
    /// Official-only, official-first, or mirror-first source ordering.
    pub source_mode: DownloadSourceMode,
    /// Print each source attempt and each cooldown trip. Off by default; the
    /// CLI maps --verbose onto this switch.
    pub verbose: bool,
    /// Longest a request waits for a cooling host before reporting that every
    /// source is unavailable. Cooldowns are recoverable, so a short wait is
    /// better than failing the file; a long one would stall the whole install.
    pub cooldown_wait_limit: Duration,
    /// Aggregate byte rate of the download runtime, or `None` when unlimited.
    pub speed_limit: Option<u64>,
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self {
            concurrency: 128,
            origin_concurrency: 128,
            adaptive: None,
            max_attempts: 3,
            base_backoff: Duration::from_millis(200),
            max_backoff: Duration::from_secs(5),
            idle_timeout: Duration::from_secs(30),
            first_byte_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(10),
            user_agent: concat!("YLMCL/", env!("CARGO_PKG_VERSION")).to_string(),
            source_mode: DownloadSourceMode::Auto,
            verbose: false,
            cooldown_wait_limit: Duration::from_secs(60),
            speed_limit: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct DownloadOptions {
    /// Present only for content-addressed Minecraft asset objects.
    pub asset_objects: Option<crate::materials::AssetObjectSources>,
    /// Opportunistic SHA-1 locations supplied by an installed receipt, never a
    /// substitute for checking the bytes read into an independent destination.
    pub installed_artifacts: crate::materials::InstalledArtifacts,
    /// Maximum response size, including when using the shared artifact cache.
    pub max_bytes: Option<u64>,
    /// Reject web pages when the caller is saving a user-selected artifact.
    pub require_file_response: bool,
    pub cancel: Option<CancelToken>,
    /// Legacy per-sample delivery. UI status should use `progress_observer`.
    pub progress: Option<mpsc::UnboundedSender<DownloadProgress>>,
    /// Replaceable observations from `download_progress_channel`. If set,
    /// this takes precedence over the per-sample sender.
    pub progress_observer: Option<crate::DownloadProgressObserver>,
    /// Per-request override for how long a cooling source may be waited out
    /// before the file is reported as cooling. The retry round raises this to
    /// its own last-ditch budget without changing the first round.
    pub cooldown_wait_limit: Option<Duration>,
    /// A bounded staging worker may return its slot instead of waiting when
    /// local sources missed and no HTTP attempt has begun. The caller owns
    /// the wait and its budget; normal download callers keep waiting here.
    pub defer_initial_cooldown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// Monotonic timestamps for the successful HTTP body, not for local reuse,
/// cache hits, or earlier failed attempts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HttpBodyTiming {
    pub requested: Instant,
    pub first_byte: Instant,
    pub last_byte: Instant,
    pub published: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadReport {
    pub switched_slow_tail: bool,
    pub body_timing: Option<HttpBodyTiming>,
    pub source_index: usize,
    pub attempts: u32,
    pub resumed_from: u64,
    pub bytes: u64,
    /// Response body bytes read in this request, including failed attempts.
    pub network_bytes: u64,
    pub sha1: String,
    /// Transfer time spent by this download, excluding queueing and retry
    /// backoff. Cached artifacts report zero because no network transfer ran.
    pub elapsed: Duration,
    /// The URL that served the bytes, without credentials or query parameters.
    pub source_url: String,
    /// Untrusted response name, for a caller to validate as one path segment.
    pub suggested_file_name: Option<String>,
}

#[derive(Default)]
struct CacheMaintenance {
    worker: Option<tokio::task::JoinHandle<std::io::Result<crate::GcReport>>>,
    recent: std::collections::HashMap<PathBuf, (crate::CacheGcPolicy, Instant)>,
}

const CACHE_SWEEP_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct DownloadRuntime {
    client: Client,
    admission: Arc<Admission>,
    health: Arc<SourceHealth>,
    limiter: watch::Sender<Option<Arc<RateLimiter>>>,
    next_task: Arc<AtomicU64>,
    maintenance: Arc<Mutex<CacheMaintenance>>,
    replacement_check: Option<crate::gc::ReplacementCheck>,
    library: Option<Arc<crate::materials::MaterialLibrary>>,
}

impl DownloadRuntime {
    pub fn with_replacement_check(mut self, check: Option<crate::gc::ReplacementCheck>) -> Self {
        self.replacement_check = check;
        self
    }
    pub fn with_material_library(mut self, library: Option<PathBuf>) -> Self {
        self.library = library
            .map(crate::materials::MaterialLibrary::new)
            .map(Arc::new);
        self
    }
    pub fn origin_activity(&self) -> Vec<crate::OriginActivity> {
        self.admission.snapshots(&self.health)
    }
    /// Settle maintenance after download users have stopped, for launcher exit.
    pub async fn finish_maintenance(&self) -> Option<crate::GcReport> {
        let pending = self.maintenance.lock().unwrap().worker.take();
        match pending {
            Some(pending) => pending.await.ok().and_then(Result::ok),
            None => None,
        }
    }

    /// Advisory sweep request after a transfer batch releases its cache
    /// readers. Never blocks delivery of the user's completed artifact.
    pub fn schedule_cache_gc(
        &self,
        cache: PathBuf,
        policy: crate::CacheGcPolicy,
        keep: std::collections::HashSet<String>,
    ) {
        let cache = std::fs::canonicalize(&cache).unwrap_or(cache);
        let mut maintenance = self.maintenance.lock().unwrap();
        if maintenance
            .worker
            .as_ref()
            .is_some_and(|task| !task.is_finished())
        {
            return;
        }
        maintenance
            .recent
            .retain(|_, (_, last)| last.elapsed() < CACHE_SWEEP_INTERVAL);
        if maintenance
            .recent
            .get(&cache)
            .is_some_and(|(previous, _)| *previous == policy)
        {
            return;
        }
        let check = self.replacement_check.clone();
        let owner = Arc::downgrade(&self.maintenance);
        maintenance.worker = Some(tokio::task::spawn_blocking(move || {
            let result =
                crate::gc::collect_cache(&cache, &policy, &keep, SystemTime::now(), check.as_ref());
            match &result {
                Ok(report) if !report.skipped_in_use => {
                    if let Some(owner) = owner.upgrade() {
                        owner
                            .lock()
                            .unwrap()
                            .recent
                            .insert(cache, (policy, Instant::now()));
                    }
                }
                Err(error) => {
                    ylmcl_storage::diagnostic!("warning: download cache gc failed: {error}")
                }
                _ => {}
            }
            result
        }));
    }

    pub fn new(config: &DownloadConfig) -> Result<Self, DownloadError> {
        Self::with_health(config, SourceHealthConfig::default())
    }

    fn with_health(
        config: &DownloadConfig,
        health: SourceHealthConfig,
    ) -> Result<Self, DownloadError> {
        // Keep the connection budget bounded across concurrent HTTP/2 streams.
        // A smaller window forces a single large jar to wait for credit on long
        // paths even when the socket and disk could both take more bytes.
        let builder = Client::builder().use_rustls_tls();
        #[cfg(any(test, feature = "test-direct"))]
        let builder = builder.no_proxy();
        let mut builder = builder;
        if config.speed_limit.is_none() {
            const WINDOW: u32 = 16 * 1024 * 1024;
            builder = builder
                .http2_initial_stream_window_size(WINDOW)
                .http2_initial_connection_window_size(WINDOW);
        }
        let client = builder
            .connect_timeout(config.connect_timeout)
            .user_agent(config.user_agent.clone())
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(DownloadError::ClientBuild)?;

        let runtime = Self {
            client,
            admission: Arc::new(Admission::new(
                config.concurrency,
                config.origin_concurrency,
            )),
            health: Arc::new(SourceHealth::new(health)),
            limiter: watch::Sender::new(None),
            next_task: Arc::new(AtomicU64::new(0)),
            maintenance: Arc::new(Mutex::new(CacheMaintenance::default())),
            replacement_check: None,
            library: None,
        };
        runtime.configure(config)?;
        Ok(runtime)
    }

    /// Start an isolated task. Opening a task never resets service budgets.
    pub fn manager(&self, mut config: DownloadConfig) -> Result<DownloadManager, DownloadError> {
        if config.concurrency == 0 {
            return Err(DownloadError::InvalidConfig {
                reason: "concurrency must be greater than zero",
            });
        }
        if config.origin_concurrency == 0 {
            return Err(DownloadError::InvalidConfig {
                reason: "origin concurrency must be greater than zero",
            });
        }
        if config.max_attempts == 0 {
            return Err(DownloadError::InvalidConfig {
                reason: "max_attempts must be greater than zero",
            });
        }
        if config.max_backoff < config.base_backoff {
            config.max_backoff = config.base_backoff;
        }
        if config.speed_limit == Some(0) {
            return Err(DownloadError::InvalidConfig {
                reason: "speed_limit must be greater than zero",
            });
        }
        Ok(DownloadManager {
            materials: self
                .library
                .clone()
                .map(crate::materials::TaskMaterials::new)
                .map(Arc::new),
            request_class: RequestClass::Artifact,
            meter: None,
            runtime: self.clone(),
            task: TaskAdmission {
                id: self.next_task.fetch_add(1, Ordering::Relaxed),
                total_limit: config.concurrency,
                origin_limit: config.origin_concurrency,
            },
            network_bytes: Arc::new(AtomicU64::new(0)),
            cache_hits: Arc::new(AtomicU64::new(0)),
            config: Arc::new(config),
            abort: AbortHandle::default(),
        })
    }

    /// The application explicitly changes service policy when settings or an
    /// install request select it. Other tasks cannot change it by opening.
    pub fn configure(&self, config: &DownloadConfig) -> Result<(), DownloadError> {
        if config.concurrency == 0
            || config.origin_concurrency == 0
            || config.speed_limit == Some(0)
        {
            return Err(DownloadError::InvalidConfig {
                reason: "invalid shared download budget",
            });
        }
        self.admission.configure(
            config.concurrency,
            config.origin_concurrency,
            config.adaptive.clone(),
        );
        self.limiter.send_if_modified(|current| {
            if current.as_ref().map(|limiter| limiter.bytes_per_second) == config.speed_limit {
                return false;
            }
            *current = config
                .speed_limit
                .map(|rate| Arc::new(RateLimiter::new(rate)));
            true
        });
        Ok(())
    }
}

#[derive(Clone)]
pub struct DownloadManager {
    pub(crate) materials: Option<Arc<crate::materials::TaskMaterials>>,
    request_class: RequestClass,
    meter: Option<crate::TransferMeter>,
    runtime: DownloadRuntime,
    task: TaskAdmission,
    config: Arc<DownloadConfig>,
    network_bytes: Arc<AtomicU64>,
    pub(crate) cache_hits: Arc<AtomicU64>,
    abort: AbortHandle,
}

impl DownloadManager {
    /// At most one cache sweep runs per shared runtime. GC never owns an
    /// install result and cannot delay publication of a committed instance.
    pub fn schedule_cache_gc(
        &self,
        cache: PathBuf,
        policy: crate::CacheGcPolicy,
        keep: std::collections::HashSet<String>,
    ) {
        self.runtime.schedule_cache_gc(cache, policy, keep);
    }

    pub async fn finish_cache_maintenance(&self) -> Option<crate::GcReport> {
        self.runtime.finish_maintenance().await
    }

    /// Enable pack scheduling and live feedback on a private per-file clone.
    pub fn begin_pack_file(&mut self) -> crate::TransferMeter {
        let meter = crate::TransferMeter::default();
        self.meter = Some(meter.clone());
        meter
    }

    /// Prioritize the small artifact that unlocks the remaining install graph.
    pub fn with_metadata_priority(&self) -> Self {
        let mut manager = self.clone();
        manager.request_class = RequestClass::Metadata;
        manager
    }

    /// A request timeout view shares this task's budgets, counters and controls.
    pub fn with_request_timeout(&self, timeout: Duration) -> Self {
        let mut manager = self.clone();
        let mut config = (*self.config).clone();
        config.idle_timeout = timeout;
        config.first_byte_timeout = timeout;
        manager.config = Arc::new(config);
        manager
    }
    pub fn new(config: DownloadConfig) -> Result<Self, DownloadError> {
        DownloadRuntime::new(&config)?.manager(config)
    }

    /// Bytes read from response bodies, including incomplete attempts.
    pub fn network_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.network_bytes)
    }

    /// Completed reads of verified existing cache objects. This is not a count
    /// of unique objects or avoided requests (prefetch can populate the cache).
    pub fn cache_hit_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.cache_hits)
    }

    /// Build a manager with an explicit host-health policy. Tests use short
    /// cooldowns; production uses the default policy.
    pub fn with_health(
        config: DownloadConfig,
        health: SourceHealthConfig,
    ) -> Result<Self, DownloadError> {
        DownloadRuntime::with_health(&config, health)?.manager(config)
    }

    pub fn health(&self) -> &SourceHealth {
        &self.runtime.health
    }

    /// Free concurrency slots. Tests use this to prove a request waiting on a
    /// cooldown is not holding a permit.
    pub fn available_permits(&self) -> usize {
        self.runtime.admission.available()
    }

    /// Upper bound for the number of files a task prepares concurrently.
    pub fn work_window(&self) -> usize {
        self.config.concurrency
    }

    /// Snapshot for a small speculative window. Never grants a permit, probes
    /// the network, or changes the file's authorized source list.
    pub fn prefetch_headroom(
        &self,
        spec: &DownloadSpec,
        metadata_origins: &std::collections::HashSet<String>,
        during_loader: bool,
    ) -> Option<(String, usize)> {
        let sources = expand_sources(&spec.sources, self.config.source_mode, spec.mirror_allowed);
        let best = self
            .runtime
            .health
            .rank(&sources, Instant::now())
            .into_iter()
            .find(|s| !s.cooling)?;
        let origin = Url::parse(&best.source)
            .ok()?
            .origin()
            .ascii_serialization();
        if !metadata_origins.contains(&origin) {
            return None;
        }
        let slots = self
            .runtime
            .admission
            .prefetch_slots(&origin, self.task, during_loader);
        Some((origin, slots))
    }

    pub fn concurrency_decisions(&self) -> Vec<crate::ConcurrencyDecision> {
        self.runtime.admission.decisions()
    }

    pub fn concurrency_report(&self) -> crate::ConcurrencyReport {
        let windows = self.concurrency_decisions();
        let initial = self.runtime.admission.ceiling();
        crate::ConcurrencyReport {
            initial,
            final_level: initial,
            note: format!("global request ceiling stayed at {initial}; source decisions only change their own origin budget"),
            windows,
        }
    }

    /// The failure circuit trips this handle; every in-flight request polls it
    /// so a trip stops the run quickly instead of waiting out each timeout.
    pub fn abort_handle(&self) -> AbortHandle {
        self.abort.clone()
    }

    /// Retrieve bounded metadata using the same request slots and byte budget
    /// as this task's artifact downloads. The caller owns format validation.
    pub async fn fetch_bytes(
        &self,
        source: &str,
        max_bytes: usize,
        token: &CancelToken,
    ) -> Result<Vec<u8>, DownloadError> {
        let result = self
            .fetch_bytes_inner(source, max_bytes, token, None, &mut 0)
            .await;
        if let Err(error) = &result {
            let origin = match error {
                DownloadError::Http { url, .. } | DownloadError::NetworkTimeout { url, .. } => {
                    self.runtime.admission.pressure(url);
                    Some(url)
                }
                DownloadError::Status { url, status, .. } if *status >= 500 || *status == 429 => {
                    Some(url)
                }
                _ => None,
            };
            if let Some(origin) = origin {
                if self
                    .runtime
                    .health
                    .record_failure(origin, Instant::now())
                    .is_some()
                {
                    self.runtime.admission.cooling(origin);
                }
            }
        }
        result
    }

    pub(crate) async fn fetch_bytes_inner(
        &self,
        source: &str,
        max_bytes: usize,
        token: &CancelToken,
        range: Option<(u64, u64, u64)>,
        received_bytes: &mut u64,
    ) -> Result<Vec<u8>, DownloadError> {
        let url = Url::parse(source).map_err(|error| DownloadError::InvalidSource {
            url: "<invalid URL>".into(),
            reason: error.to_string(),
        })?;
        let url = crate::transport::automatic(url)?;
        let diagnostic = diagnostic_url(&url);
        loop {
            tokio::select! {
                biased;
                _ = self.abort.wait() => return Err(DownloadError::CircuitOpen { url: diagnostic }),
                ready = token.ready() => {
                    if !ready {
                        return Err(DownloadError::Cancelled { url: diagnostic });
                    }
                }
            }
            let Some((mut response, permit, ..)) = self
                .send_file_request(
                    url.clone(),
                    range.map_or(0, |r| r.0),
                    range.map(|r| r.1),
                    None,
                    &Some(token.clone()),
                    if range.is_some() {
                        RequestClass::Artifact
                    } else {
                        RequestClass::Metadata
                    },
                )
                .await?
            else {
                continue;
            };
            if !response.status().is_success() {
                return Err(self.response_error(&response, 1));
            }
            if let Some((lo, hi, len)) = range {
                let expected = format!("bytes {lo}-{hi}/{len}");
                if response.status() != StatusCode::PARTIAL_CONTENT
                    || response
                        .headers()
                        .get(CONTENT_RANGE)
                        .and_then(|v| v.to_str().ok())
                        != Some(expected.as_str())
                {
                    return Err(DownloadError::InvalidSource {
                        url: diagnostic,
                        reason: "source did not serve the requested range".into(),
                    });
                }
            }
            let responding_source = diagnostic_url(response.url());
            let read = async {
                let mut bytes = Vec::new();
                loop {
                    let started = Instant::now();
                    let received = timeout(self.config.idle_timeout, response.chunk())
                        .await
                        .map_err(|_| DownloadError::NetworkTimeout {
                            url: responding_source.clone(),
                            elapsed_ms: started.elapsed().as_millis() as u64,
                        })?;
                    let Some(chunk) = received.map_err(|source| DownloadError::Http {
                        url: responding_source.clone(),
                        source: source.without_url(),
                    })?
                    else {
                        self.runtime.health.record_success(&responding_source);
                        return Ok(bytes);
                    };
                    *received_bytes += chunk.len() as u64;
                    self.network_bytes
                        .fetch_add(chunk.len() as u64, Ordering::Relaxed);
                    permit.received(chunk.len() as u64);
                    if bytes.len().saturating_add(chunk.len()) > max_bytes {
                        return Err(DownloadError::ResponseTooLarge {
                            url: responding_source.clone(),
                            max_bytes,
                        });
                    }
                    self.limit_network_bytes(chunk.len() as u64).await;
                    bytes.extend_from_slice(&chunk);
                }
            };
            tokio::select! {
                biased;
                _ = token.wait() => return Err(DownloadError::Cancelled { url: responding_source }),
                _ = self.abort.wait() => return Err(DownloadError::CircuitOpen { url: responding_source }),
                _ = token.paused() => continue,
                result = read => return result,
            }
        }
    }

    async fn limit_network_bytes(&self, mut remaining: u64) {
        if self.runtime.limiter.borrow().is_none() {
            return;
        }
        let mut rate = self.runtime.limiter.subscribe();
        while remaining > 0 {
            let Some(limiter) = rate.borrow_and_update().clone() else {
                return;
            };
            let slice = remaining.min(crate::rate::slice_size());
            match limiter.reserve(slice) {
                Ok(()) => remaining -= slice,
                Err(wait) => {
                    self.runtime.admission.rate_limited();
                    tokio::select! {
                        _ = tokio::time::sleep(wait) => {}
                        _ = rate.changed() => {}
                    }
                }
            }
        }
    }

    pub async fn download(
        &self,
        spec: &DownloadSpec,
        destination: impl AsRef<Path>,
        options: DownloadOptions,
    ) -> Result<DownloadReport, DownloadError> {
        let maximum = options.max_bytes;
        self.download_inner(spec, destination.as_ref(), options, maximum, None)
            .await
    }

    /// Download an artifact with a hard upper bound even when its exact size
    /// is unknown. Uses the same permits, task byte bucket and integrity gate.
    pub async fn download_bounded(
        &self,
        spec: &DownloadSpec,
        destination: impl AsRef<Path>,
        options: DownloadOptions,
        max_bytes: u64,
    ) -> Result<DownloadReport, DownloadError> {
        self.download_inner(spec, destination.as_ref(), options, Some(max_bytes), None)
            .await
    }

    /// Complete the download into a caller-owned private file while keeping
    /// the existing verified resume prefix and validator for its logical
    /// destination. Both names must be in the same directory.
    pub async fn download_to_stage(
        &self,
        spec: &DownloadSpec,
        stage: &Path,
        resume_for: &Path,
        options: DownloadOptions,
    ) -> Result<DownloadReport, DownloadError> {
        let maximum = options.max_bytes;
        self.download_inner(spec, stage, options, maximum, Some(resume_for.to_owned()))
            .await
    }

    async fn download_inner(
        &self,
        spec: &DownloadSpec,
        destination: &Path,
        options: DownloadOptions,
        max_bytes: Option<u64>,
        resume_for: Option<PathBuf>,
    ) -> Result<DownloadReport, DownloadError> {
        self.retry_file(options, |opts| {
            self.download_once(spec, destination, opts, max_bytes, resume_for.clone())
        })
        .await
    }

    pub(crate) async fn download_once(
        &self,
        spec: &DownloadSpec,
        destination: &Path,
        options: DownloadOptions,
        max_bytes: Option<u64>,
        resume_for: Option<PathBuf>,
    ) -> Result<DownloadReport, DownloadError> {
        self.transfer(
            TransferSpec {
                allow_donors: spec.mirror_allowed,
                sources: expand_sources(
                    &spec.sources,
                    self.config.source_mode,
                    spec.mirror_allowed,
                ),
                checksum: Some(spec.checksum.normalized()?),
                size: spec.size,
                link: options.require_file_response,
                manual: false,
                resume_for,
            },
            destination,
            options,
            max_bytes,
        )
        .await
    }

    /// Fetch a user-selected HTTP(S) file into caller-owned private staging.
    /// With no trusted digest, never reuse a partial or join bytes from two
    /// responses. The reported SHA-1 is a local fingerprint in that case.
    pub async fn download_link(
        &self,
        source: &str,
        checksum: Option<FileHash>,
        size: Option<u64>,
        destination: &Path,
        options: DownloadOptions,
    ) -> Result<DownloadReport, DownloadError> {
        let max_bytes = options.max_bytes;
        let checksum = checksum.map(|hash| hash.normalized()).transpose()?;
        let result = self
            .retry_file(options, |opts| {
                self.transfer(
                    TransferSpec {
                        allow_donors: false,
                        sources: vec![source.to_owned()],
                        checksum: checksum.clone(),
                        size,
                        link: true,
                        manual: true,
                        resume_for: None,
                    },
                    destination,
                    opts,
                    max_bytes,
                )
            })
            .await;
        if result.is_err() {
            let _ = remove_if_exists(&part_path(destination)).await;
            let _ = remove_if_exists(&part_meta_path(destination)).await;
        }
        result
    }

    async fn transfer(
        &self,
        spec: TransferSpec,
        destination: &Path,
        mut options: DownloadOptions,
        max_bytes: Option<u64>,
    ) -> Result<DownloadReport, DownloadError> {
        let requested = destination.to_path_buf();
        let destination = std::path::absolute(&requested).map_err(|source| {
            DownloadError::Storage(StorageError::Io {
                op: "absolute",
                path: requested.clone(),
                source,
            })
        })?;
        let parent = destination.parent().ok_or_else(|| {
            DownloadError::Storage(StorageError::InvalidPath {
                path: destination.clone(),
                reason: "download destination has no parent directory",
            })
        })?;
        let resume_for = match &spec.resume_for {
            Some(path) => {
                let path = std::path::absolute(path).map_err(|source| StorageError::Io {
                    op: "absolute_resume_path",
                    path: path.clone(),
                    source,
                })?;
                if path.parent() != Some(parent)
                    || path == destination
                    || part_path(&path) == destination
                    || part_meta_path(&path) == destination
                {
                    return Err(StorageError::InvalidPath {
                        path,
                        reason: "the resume base must be a distinct sibling of the staged file",
                    }
                    .into());
                }
                path
            }
            None => destination.clone(),
        };
        fs::create_dir_all(parent).await.map_err(|source| {
            DownloadError::Storage(StorageError::Io {
                op: "create_download_parent",
                path: parent.to_path_buf(),
                source,
            })
        })?;

        if spec.sources.is_empty() {
            return Err(DownloadError::NoSources {
                destination: destination.clone(),
            });
        }
        let sources = spec.sources;
        let diagnostics = sources
            .iter()
            .map(|source| {
                let url = Url::parse(source).map_err(|error| DownloadError::InvalidSource {
                    url: "<invalid URL>".into(),
                    reason: error.to_string(),
                })?;
                if spec.link
                    && (!matches!(url.scheme(), "http" | "https")
                        || url.host_str().is_none()
                        || !url.username().is_empty()
                        || url.password().is_some())
                {
                    return Err(DownloadError::InvalidSource {
                        url: "<invalid link>".into(),
                        reason: "expected an HTTP(S) link without embedded credentials".into(),
                    });
                }
                Ok(diagnostic_url(&url))
            })
            .collect::<Result<Vec<_>, _>>()?;

        if spec.link
            || !spec.allow_donors
            || !spec
                .checksum
                .as_ref()
                .is_some_and(|h| h.algorithm == HashAlgorithm::Sha1)
        {
            options.asset_objects = None;
        }
        let mut donor_traffic = crate::materials::MaterialTraffic::default();
        if spec.allow_donors && !spec.link {
            if let Some(hash) = spec
                .checksum
                .as_ref()
                .filter(|h| h.can_identify_installed_material())
            {
                if let Some(report) = self
                    .installed_copy(
                        &options.installed_artifacts,
                        hash,
                        crate::materials::Assembly {
                            sha: &hash.value,
                            size: spec.size,
                            maximum: max_bytes,
                            source: &sources[0],
                            destination: &destination,
                        },
                        &options.cancel.clone().unwrap_or_default(),
                    )
                    .await?
                {
                    return Ok(report);
                }
            }
            if let Some(hash) = spec
                .checksum
                .as_ref()
                .filter(|h| h.algorithm == HashAlgorithm::Sha1)
            {
                let query = crate::materials::Assembly {
                    sha: &hash.value,
                    size: spec.size,
                    maximum: max_bytes,
                    source: &sources[0],
                    destination: &destination,
                };
                if let Some(report) = self
                    .assemble_material(
                        query,
                        options.asset_objects.as_ref(),
                        options.cancel.clone().unwrap_or_default(),
                        &mut donor_traffic,
                    )
                    .await?
                {
                    return Ok(report);
                }
            }
        }
        let recovering = options
            .cancel
            .as_ref()
            .is_some_and(CancelToken::recovery_enabled);
        let checking = options.cancel.as_ref().is_some_and(|t| t.probe.is_some());
        let max_attempts = if checking {
            1
        } else {
            self.config.max_attempts
        };
        let cooldown_wait_limit = if recovering {
            Duration::ZERO
        } else {
            options
                .cooldown_wait_limit
                .unwrap_or(self.config.cooldown_wait_limit)
        };
        let mut state = PartState {
            destination: destination.clone(),
            part: part_path(&resume_for),
            meta: part_meta_path(&resume_for),
            size: spec.size,
            expected: spec.checksum,
            link: spec.link,
            manual: spec.manual,
            options,
            max_bytes,
            network_bytes: donor_traffic.bytes,
            fresh_small: false,
            trial: None,
            winner: None,
        };

        if state.is_cancelled() {
            return Err(DownloadError::Cancelled {
                url: diagnostics[0].clone(),
            });
        }
        if self.abort.is_aborted() {
            return Err(DownloadError::CircuitOpen {
                url: diagnostics[0].clone(),
            });
        }

        state.fresh_small = state
            .size
            .is_some_and(|n| (1..=SMALL_FILE_LIMIT).contains(&n))
            && state.expected.is_some()
            && state.no_partial_files().await;
        let mut part_len = if state.fresh_small {
            0
        } else {
            state.clean_stale_meta().await?;
            state.part_len().await?
        };
        if let Some(maximum) = max_bytes {
            if part_len > maximum {
                state.discard().await?;
                part_len = 0;
            }
        }
        if let Some(expected_size) = state.size {
            if part_len > expected_size {
                state.discard().await?;
                part_len = 0;
            } else if state.expected.is_some() && part_len == expected_size && state.part.is_file()
            {
                match state
                    .verify_and_publish(0, 0, part_len, &diagnostics[0], None)
                    .await
                {
                    Ok(mut report) => {
                        report.elapsed = Duration::ZERO;
                        return Ok(report);
                    }
                    Err(DownloadError::Storage(StorageError::ChecksumMismatch { .. }))
                    | Err(DownloadError::Storage(StorageError::SizeMismatch { .. })) => {
                        part_len = 0;
                    }
                    Err(error) => return Err(error),
                }
            }
        }

        // Eligibility changes over the lifetime of a transfer. The attempt and
        // checksum budgets, in contrast, belong to the original route index.
        let mut rounds = vec![SourceRound::default(); sources.len()];
        let mut cooldown_left = cooldown_wait_limit;
        let mut attempts = 0;
        let mut prefer = None;
        let mut last_error = None;
        let mut switched_slow_tail = false;
        let mut may_switch =
            state.options.asset_objects.is_some() && state.size.is_some_and(|s| s > 64 * 1024);
        let mut may_defer = state.options.defer_initial_cooldown && donor_traffic.requests == 0;

        for host in self.runtime.health.take_announcements(Instant::now()) {
            ylmcl_storage::diagnostic!(
                "download source cooling down: {} for {}s (level {})",
                host.host,
                host.remaining.as_secs(),
                host.level
            );
        }
        loop {
            if state.is_cancelled() {
                return Err(DownloadError::Cancelled {
                    url: diagnostics[0].clone(),
                });
            }
            if self.abort.is_aborted() {
                return Err(DownloadError::CircuitOpen {
                    url: diagnostics[0].clone(),
                });
            }
            let now = Instant::now();
            let ranked = if let Some(size) = state
                .size
                .filter(|_| state.options.asset_objects.is_some() && sources.len() > 1)
            {
                self.runtime.health.rank_for_asset(
                    &sources,
                    now,
                    size.saturating_sub(part_len),
                    &self.runtime.admission.queued_waves(&sources),
                )
            } else {
                self.runtime.health.rank(&sources, now)
            };
            if self.meter.is_some() && sources.len() > 1 && attempts == 0 && prefer.is_none() {
                prefer = spare_pack_route(&ranked, &self.runtime.admission.queued_waves(&sources));
            }
            let mut choice = None;
            let mut earliest = None::<Duration>;
            for route in &ranked {
                let round = &rounds[route.index];
                if round.used >= max_attempts {
                    continue;
                }
                let wait = route
                    .cooldown_remaining
                    .unwrap_or_default()
                    .max(round.remaining(now));
                if wait.is_zero() {
                    if choice.is_none() || prefer == Some(route.index) {
                        choice = Some(route.index);
                    }
                } else {
                    earliest = Some(earliest.map_or(wait, |old| old.min(wait)));
                }
            }
            // Prefer a ready route over testing an outage. The transport
            // coalesces competing probes and checks server deadlines again.
            if choice.is_none()
                && state
                    .options
                    .cancel
                    .as_ref()
                    .and_then(CancelToken::retry_at)
                    .is_some()
            {
                choice = ranked
                    .iter()
                    .find(|r| {
                        r.cooling
                            && rounds[r.index].used < max_attempts
                            && rounds[r.index].remaining(now).is_zero()
                    })
                    .map(|r| r.index);
            }
            let Some(index) = choice else {
                let Some(delay) = earliest else { break };
                if let (Some(meter), Some(until)) = (&self.meter, now.checked_add(delay)) {
                    meter.waiting(until);
                }
                if may_defer && delay <= cooldown_left {
                    return Err(DownloadError::InitialCooldown {
                        until: now + delay,
                        remaining_budget: cooldown_left.saturating_sub(delay),
                    });
                }
                if self
                    .wait_for_cooling(
                        &mut cooldown_left,
                        delay,
                        &state.options.cancel,
                        &diagnostics[0],
                    )
                    .await?
                {
                    continue;
                }
                last_error = Some(DownloadError::AllSourcesCooling {
                    sources: diagnostics
                        .iter()
                        .zip(&rounds)
                        .filter(|(_, r)| r.used < max_attempts)
                        .map(|(url, round)| match &round.deferred {
                            Some((_, _, target)) if !round.remaining(now).is_zero() => {
                                target.clone()
                            }
                            _ => url.clone(),
                        })
                        .collect(),
                    retry_after: Some(delay),
                });
                break;
            };
            may_defer = false;
            prefer = None;
            let diagnostic = &diagnostics[index];
            if self.config.verbose {
                ylmcl_storage::diagnostic!("download source attempt: {diagnostic}");
            }
            let alternatives = if may_switch && rounds[index].used == 0 {
                // tail_route consults current health at the slow-tail decision,
                // not just the start of this (possibly long) body.
                ranked
                    .iter()
                    .filter(|r| {
                        r.index != index
                            && rounds[r.index].used < max_attempts
                            && rounds[r.index].remaining(now).is_zero()
                    })
                    .map(|r| (r.index, r.source.clone()))
                    .collect()
            } else {
                Vec::new()
            };
            // Use only declared routes. Two Forge CDN addresses can converge
            // on the very same endpoint after a redirect.
            let unused = || {
                ranked.iter().filter(|r| {
                    r.index != index
                        && !r.cooling
                        && rounds[r.index].used == 0
                        && rounds[r.index].remaining(now).is_zero()
                })
            };
            let same_cdn = |url: &str| forge_cdn(&sources[index]) && forge_cdn(url);
            // A fresh range can help even when there is only one source.
            let rescue = if state.trial.is_none()
                && self.config.concurrency > 1
                && rounds[index].used + 1 < max_attempts
                && state.size.is_some_and(|n| n >= 256 * 1024)
                && !state.manual
                && !state.link
                && state.options.asset_objects.is_none()
                && state.expected.as_ref().is_some_and(|h| {
                    matches!(
                        h.algorithm,
                        HashAlgorithm::Sha1 | HashAlgorithm::Sha256 | HashAlgorithm::Sha512
                    )
                })
                && self.config.speed_limit.is_none()
                && self.runtime.limiter.borrow().is_none()
            {
                let mut routes = unused()
                    .map(|r| (r.index, r.source.clone()))
                    .collect::<Vec<_>>();
                routes.sort_by_key(|(_, src)| same_cdn(src));
                routes.push((index, sources[index].clone()));
                routes
            } else {
                Vec::new()
            };
            let previous_trial = state.trial;
            let result = loop {
                match self
                    .try_source(
                        &mut state,
                        &sources[index],
                        index,
                        attempts + 1,
                        &alternatives,
                        &rescue,
                    )
                    .await
                {
                    Ok(SourceAttempt::Paused) => continue,
                    result => break result,
                }
            };
            let winner = state.winner.take();
            if let Some(extra) = state.trial.filter(|_| previous_trial.is_none()) {
                // Each request consumes its own route budget. Attribute a
                // subsequent error to the stream that actually supplied it.
                rounds[if winner.is_some() { index } else { extra }].used += 1;
                attempts += 1;
            }
            let index = winner.unwrap_or(index);
            let diagnostic = &diagnostics[index];
            let untried = result.as_ref().err().and_then(|_| {
                ranked
                    .iter()
                    .filter(|other| {
                        other.index != index
                            && !other.cooling
                            && rounds[other.index].used == 0
                            && rounds[other.index].remaining(Instant::now()).is_zero()
                    })
                    .min_by_key(|r| same_cdn(&r.source))
                    .map(|r| r.index)
            });
            let round = &mut rounds[index];
            if let Err(DownloadError::AllSourcesCooling {
                retry_after: Some(delay),
                sources: blocked,
            }) = &result
            {
                // Admission (including a redirect destination) was deferred.
                // This didn't use up a retry; its wait competes with all other
                // unspent routes at the next decision.
                round.defer(*delay, blocked.first().unwrap_or(diagnostic));
                continue;
            }
            attempts += 1;
            round.used += 1;
            match result {
                Ok(SourceAttempt::Paused) => unreachable!(),
                Ok(SourceAttempt::SwitchTo(other)) => {
                    prefer = Some(other);
                    may_switch = false;
                    switched_slow_tail = true;
                }
                Ok(SourceAttempt::Complete(mut report)) => {
                    report.switched_slow_tail |= switched_slow_tail;
                    report.attempts = attempts;
                    if report.switched_slow_tail && state.trial.is_some() {
                        // A mixed transfer is not an unbiased throughput sample.
                        self.runtime.health.record_success(&report.source_url);
                    } else {
                        self.runtime.health.record_success_sample(
                            &report.source_url,
                            Instant::now(),
                            report.elapsed,
                            report.bytes.saturating_sub(report.resumed_from),
                        );
                    }
                    return Ok(report);
                }
                Err(error) => {
                    if matches!(
                        &error,
                        DownloadError::CircuitOpen { .. } | DownloadError::Cancelled { .. }
                    ) {
                        return Err(error);
                    }
                    let checksum_mismatch = matches!(
                        &error,
                        DownloadError::Storage(StorageError::ChecksumMismatch { .. })
                    );
                    let retryable = error.is_retryable();
                    let retry_after = error.retry_after();
                    let affects_host = matches!(
                        &error,
                        DownloadError::Http { .. }
                            | DownloadError::NetworkTimeout { .. }
                            | DownloadError::InterruptedBody { .. }
                    ) || matches!(&error, DownloadError::Status { status, .. } if *status >= 500 || *status == 429);
                    let responding_source = match &error {
                        DownloadError::Http { url, .. }
                        | DownloadError::NetworkTimeout { url, .. }
                        | DownloadError::InterruptedBody { url, .. }
                        | DownloadError::Status { url, .. } => url,
                        _ => diagnostic,
                    };
                    if affects_host && !matches!(&error, DownloadError::Status { .. }) {
                        self.runtime.admission.pressure(responding_source);
                    }
                    let tripped = affects_host
                        .then(|| {
                            self.runtime
                                .health
                                .record_failure(responding_source, Instant::now())
                        })
                        .flatten();
                    if let Some(cooldown) = tripped {
                        self.runtime.admission.cooling(responding_source);
                        ylmcl_storage::diagnostic!(
                            "download source cooled down: {} for {}s after repeated failures",
                            responding_source,
                            cooldown.as_secs()
                        );
                    }
                    if error.is_fatal() {
                        return Err(error);
                    }
                    let retry_checksum = checksum_mismatch && !round.checksum_retried;
                    if tripped.is_some() {
                        // Preserve the existing per-file give-up on a health trip.
                        round.used = max_attempts;
                    } else if let Some(delay) = retry_after.filter(|d| !d.is_zero() && retryable) {
                        let delay = Url::parse(responding_source)
                            .ok()
                            .and_then(|url| self.runtime.health.remaining(&url, Instant::now()))
                            .unwrap_or_default()
                            .max(delay);
                        round.defer(delay, responding_source);
                        last_error = Some(DownloadError::AllSourcesCooling {
                            sources: vec![responding_source.clone()],
                            retry_after: Some(delay),
                        });
                        continue;
                    } else if (retry_checksum || retryable) && round.used < max_attempts {
                        round.checksum_retried |= retry_checksum;
                        // Try an unused route before spending another timeout
                        // on this one. Never bypass an explicit Retry-After.
                        let now = Instant::now();
                        let remaining = |url: &str| {
                            Url::parse(url)
                                .ok()
                                .and_then(|url| self.runtime.health.remaining(&url, now))
                        };
                        let blocked = remaining(responding_source).or_else(|| {
                            (diagnostic != responding_source)
                                .then(|| remaining(diagnostic))
                                .flatten()
                        });
                        if let Some(delay) = blocked {
                            round.defer(delay, responding_source);
                        } else if retryable && untried.is_some() {
                            prefer = untried;
                        } else {
                            self.wait_before_retry(
                                retry_after.unwrap_or_else(|| self.backoff(round.used)),
                                &state.options.cancel,
                                diagnostic,
                            )
                            .await?;
                            prefer = Some(index);
                        }
                    } else {
                        round.used = max_attempts;
                    }
                    last_error = Some(error);
                }
            }
            // A failed body may have extended the checkpoint, or verification
            // may have discarded it. Only the cost estimate uses this length.
            // try_source rechecks the actual file before sending a Range header.
            if sources.len() > 1 && state.options.asset_objects.is_some() && state.size.is_some() {
                part_len = state.part_len().await.unwrap_or(0);
            }
        }

        if state.part_len().await.unwrap_or(0) == 0 {
            let _ = state.discard().await;
        }
        Err(last_error.unwrap_or_else(|| DownloadError::NoSources {
            destination: state.destination.clone(),
        }))
    }

    fn response_error(&self, response: &reqwest::Response, attempts: u32) -> DownloadError {
        let status = response.status();
        let delay = retry_after(response);
        if status.as_u16() >= 500 || status == StatusCode::TOO_MANY_REQUESTS {
            self.runtime.admission.pressure(response.url().as_str());
        }
        if matches!(
            status,
            StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
        ) {
            if let Some(delay) = delay {
                self.runtime
                    .health
                    .defer(response.url(), Instant::now(), delay);
                if !delay.is_zero() {
                    self.runtime.admission.cooling(response.url().as_str());
                }
            }
        }
        DownloadError::Status {
            url: diagnostic_url(response.url()),
            status: status.as_u16(),
            retry_after: delay,
            attempts,
        }
    }

    async fn send_file_request(
        &self,
        mut url: Url,
        part_len: u64,
        end: Option<u64>,
        validator: Option<&str>,
        cancel: &Option<CancelToken>,
        class: RequestClass,
    ) -> Result<Option<(reqwest::Response, RequestPermit, Instant, Duration)>, DownloadError> {
        let mut hops = 0;
        let mut redirects = Duration::ZERO;
        loop {
            let diagnostic_url = diagnostic_url(&url);
            // A paused probe has surrendered its slot. Rejoin the same site
            // queue on resume instead of competing with its replacement.
            if cancel
                .as_ref()
                .and_then(|t| t.probe.as_ref())
                .is_some_and(|p| p.revoked())
            {
                return Err(DownloadError::AllSourcesCooling {
                    sources: vec![diagnostic_url],
                    retry_after: Some(Duration::from_millis(100)),
                });
            }
            let probe = if let Some(at) = cancel.as_ref().and_then(CancelToken::retry_at) {
                tokio::select! {
                    biased;
                    _ = wait_optional_cancel(cancel.as_ref()) => return Err(DownloadError::Cancelled {url: diagnostic_url}),
                    _ = self.abort.wait() => return Err(DownloadError::CircuitOpen {url: diagnostic_url}),
                    _ = wait_optional_pause(cancel.as_ref()) => return Ok(None),
                    guard = self.runtime.health.retry_gate(&url, at) => guard,
                }
            } else {
                None
            };
            let request_class = if probe.is_some() {
                RequestClass::Recovery
            } else if cancel.as_ref().is_some_and(|t| t.probe.is_some()) {
                RequestClass::Background
            } else {
                class
            };
            // A redirect closes this response and releases its permit before
            // the destination competes for the next pair of slots.
            let permit = tokio::select! {
                biased;
                _ = wait_optional_cancel(cancel.as_ref()) => {
                    return Err(DownloadError::Cancelled { url: diagnostic_url });
                }
                _ = self.abort.wait() => {
                    return Err(DownloadError::CircuitOpen { url: diagnostic_url });
                }
                _ = wait_optional_pause(cancel.as_ref()) => return Ok(None),
                permit = self.runtime.admission.acquire(&url, &self.runtime.health, self.task, request_class) => permit,
            }
            .map_err(|delay| DownloadError::AllSourcesCooling {
                sources: vec![diagnostic_url.clone()],
                retry_after: Some(delay),
            })?;

            if let Some(meter) = &self.meter {
                meter.connecting(&url);
            }
            let mut request = self
                .runtime
                .client
                .get(url.clone())
                .header(ACCEPT_ENCODING, "identity");
            if part_len > 0 || end.is_some() {
                let end = end.map(|v| v.to_string()).unwrap_or_default();
                request = request.header(RANGE, format!("bytes={part_len}-{end}"));
                if let Some(validator) = validator {
                    request = request.header(IF_RANGE, validator);
                }
            }
            let started = Instant::now();
            let response = tokio::select! {
                biased;
                _ = wait_optional_cancel(cancel.as_ref()) => {
                    return Err(DownloadError::Cancelled { url: diagnostic_url });
                }
                _ = self.abort.wait() => {
                    return Err(DownloadError::CircuitOpen { url: diagnostic_url });
                }
                _ = wait_optional_pause(cancel.as_ref()) => return Ok(None),
                result = timeout(self.config.first_byte_timeout, request.send()) => match result {
                    Ok(Ok(response)) => response,
                    Ok(Err(source)) => return Err(DownloadError::Http { url: diagnostic_url, source: source.without_url() }),
                    Err(_) => return Err(DownloadError::NetworkTimeout {
                        url: diagnostic_url,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                    }),
                }
            };
            if probe.is_some()
                && !cancel.as_ref().is_some_and(|t| t.probe.is_some())
                && (response.status().is_success()
                    || matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308))
            {
                self.runtime.health.record_success(url.as_str());
            }
            drop(probe);
            if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                return Ok(Some((response, permit, started, redirects)));
            }
            if hops == 10 {
                return Err(DownloadError::Redirect {
                    url: diagnostic_url,
                    reason: "too many hops",
                });
            }
            redirects += started.elapsed();
            hops += 1;
            url = response
                .headers()
                .get(LOCATION)
                .and_then(|header| header.to_str().ok())
                .and_then(|location| url.join(location).ok())
                .filter(|target| crate::secure_redirect(&url, target))
                .ok_or_else(|| DownloadError::Redirect {
                    url: diagnostic_url,
                    reason: "invalid destination or HTTPS downgrade",
                })?;
        }
    }

    async fn try_source(
        &self,
        state: &mut PartState,
        source: &str,
        source_index: usize,
        attempt: u32,
        alternatives: &[(usize, String)],
        rescue_routes: &[(usize, String)],
    ) -> Result<SourceAttempt, DownloadError> {
        let url = Url::parse(source).expect("validated source");
        let url = if state.manual {
            url
        } else {
            crate::transport::automatic(url)?
        };
        let diagnostic = diagnostic_url(&url);
        if let Some(token) = &state.options.cancel {
            if !token.ready().await {
                return Err(DownloadError::Cancelled { url: diagnostic });
            }
        }
        // Only the first attempt can use this observation. Pauses, retries and
        // source changes may have produced a checkpoint since then.
        let fresh_small = std::mem::take(&mut state.fresh_small);
        let initial_part_len = if fresh_small {
            0
        } else if state.expected.is_some() {
            state.part_len().await?
        } else {
            state.discard().await?;
            0
        };
        let validator = if initial_part_len > 0 {
            state.range_validator().await
        } else {
            None
        };
        let Some((mut response, mut permit, started, redirects)) = self
            .send_file_request(
                url,
                initial_part_len,
                None,
                validator.as_deref(),
                &state.options.cancel,
                self.request_class,
            )
            .await?
        else {
            return Ok(SourceAttempt::Paused);
        };
        let header_latency = started.elapsed() + redirects;
        let selected_route = source;
        let mut source = diagnostic_url(response.url());
        let mut source_index = source_index;

        if state.is_cancelled() {
            return Err(DownloadError::Cancelled {
                url: source.to_string(),
            });
        }

        let status = response.status();
        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            let elapsed = started.elapsed();
            drop(response);
            drop(permit);
            if initial_part_len > 0 && state.size == Some(initial_part_len) {
                let mut report = state
                    .verify_and_publish(source_index, attempt, initial_part_len, &source, None)
                    .await?;
                report.elapsed = elapsed;
                return Ok(SourceAttempt::Complete(report));
            }
            state.discard().await?;
            return Err(DownloadError::Status {
                url: source.to_string(),
                status: status.as_u16(),
                retry_after: None,
                attempts: attempt,
            });
        }

        if !status.is_success() {
            return Err(self.response_error(&response, attempt));
        }

        if state.link
            && (crate::link::is_html_response(&response)
                || (status == StatusCode::PARTIAL_CONTENT
                    && (initial_part_len == 0 || content_range(&response).is_none()))
                || status == StatusCode::NO_CONTENT)
        {
            return Err(DownloadError::NotDownloadable { url: source });
        }
        let suggested_file_name = state
            .link
            .then(|| crate::link::suggested_name(&response))
            .flatten();
        let mut resumed_from = initial_part_len;
        let mut append = resumed_from > 0;
        if status == StatusCode::PARTIAL_CONTENT {
            if !content_range(&response).is_some_and(|(start, total)| {
                start == resumed_from && total.zip(state.size).is_none_or(|(a, b)| a == b)
            }) {
                return Err(DownloadError::Status {
                    url: source.to_string(),
                    status: StatusCode::RANGE_NOT_SATISFIABLE.as_u16(),
                    retry_after: None,
                    attempts: attempt,
                });
            }
        } else if resumed_from > 0 {
            append = false;
            resumed_from = 0;
        }

        let etag = header_string(&response, ETAG);
        let last_modified = header_string(&response, LAST_MODIFIED);
        let total = state.size.or_else(|| {
            content_range(&response)
                .and_then(|(_, total)| total)
                .or_else(|| response.content_length())
        });
        let mut meta = state.expected.as_ref().map(|checksum| PartMeta {
            checksum: checksum.clone(),
            etag,
            last_modified,
        });
        let mut sink = match state
            .size
            .filter(|&size| {
                (1..=SMALL_FILE_LIMIT).contains(&size)
                    && initial_part_len == 0
                    && status == StatusCode::OK
                    && state.expected.as_ref().is_some_and(|hash| {
                        matches!(
                            hash.algorithm,
                            HashAlgorithm::Sha1
                                | HashAlgorithm::Sha256
                                | HashAlgorithm::Sha512
                                | HashAlgorithm::Md5
                        )
                    })
            })
            .and_then(BodySink::buffered)
        {
            Some(sink) => sink,
            None => {
                if let Some(meta) = &meta {
                    let _ = state.save_meta(meta).await;
                }
                let slot = state
                    .size
                    .filter(|n| *n >= 512 * 1024)
                    .and_then(|_| BULK_WRITE_SLOTS.try_acquire().ok());
                BodySink::Streaming {
                    file: tokio::io::BufWriter::with_capacity(
                        if slot.is_some() { BULK_BUFFER } else { 0 },
                        state.open_part(append).await?,
                    ),
                    _slot: slot,
                    last_sync: None,
                }
            }
        };

        let mut downloaded = resumed_from;
        state.emit_progress(downloaded, total);
        let extra = AtomicU64::new(0);
        let ranges = status == StatusCode::PARTIAL_CONTENT
            || response
                .headers()
                .get(reqwest::header::ACCEPT_RANGES)
                .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"bytes"));
        let mut race = rescue::Race::new(state.size.unwrap_or_default(), resumed_from, ranges);
        let mut switched = false;
        let mut body_times = None;
        let mut first_chunk_bytes = 0;
        let mut first_read_wait = Duration::ZERO;
        let mut read_wait = Duration::ZERO;
        let mut tail = crate::asset_route::TailWatch::new(Instant::now(), resumed_from);
        let mut prefix = Vec::new();
        let token = state.options.cancel.clone();
        // Retain subscriptions across chunks. A nested cancellation token can
        // otherwise rebuild a set of boxed waiters twice per network frame.
        let pause = wait_optional_pause(token.as_ref());
        let cancel = wait_optional_cancel(token.as_ref());
        let abort = self.abort.wait();
        tokio::pin!(pause, cancel, abort);
        let result = async {
            loop {
                let wait_started = Instant::now();
                let deadline = tokio::time::Instant::now() + self.config.idle_timeout;
                // A peer can close the old connection just as the new one
                // starts delivering its prefix. Let an already pending,
                // contiguous trial finish within its original timeout.
                let mut ended = None;
                let (next, prepaid) = loop {
                    tokio::select! {
                        biased;
                        _ = &mut pause => return Ok(BodyEnd::Paused),
                        _ = &mut cancel => {
                            return Err(DownloadError::Cancelled { url: source.to_string() });
                        }
                        _ = &mut abort => {
                            return Err(DownloadError::CircuitOpen { url: source.to_string() });
                        }
                        result = race.advance(self, rescue_routes, &token, downloaded, read_wait, &extra),
                            if !rescue_routes.is_empty() && !switched && state.trial.is_none() => {
                            let Some(winner) = result else {
                                if let Some(next) = ended.take() {
                                    break (next, false);
                                }
                                continue;
                            };
                            response = winner.response;
                            permit = winner.permit;
                            source = diagnostic_url(response.url());
                            source_index = winner.index;
                            if let Some(meter) = &self.meter {
                                meter.connecting(response.url());
                            }
                            switched = true;
                            if let Some(meta) = meta.as_mut() {
                                meta.etag = header_string(&response, ETAG);
                                meta.last_modified = header_string(&response, LAST_MODIFIED);
                                let _ = state.save_meta(meta).await;
                            }
                            break (Ok(Some(Ok(winner.prefix))), true);
                        }
                        next = tokio::time::timeout_at(deadline, response.chunk()), if ended.is_none() => {
                            let next = next.map(|v| v.transpose());
                            if matches!(next, Ok(None | Some(Err(_)))) && race.can_bridge(downloaded) {
                                ended = Some(next);
                            } else {
                                break (next, false);
                            }
                        }
                    }
                };
                let chunk = match next {
                    Err(_) => {
                        return Err(DownloadError::NetworkTimeout {
                            url: source.to_string(),
                            elapsed_ms: wait_started.elapsed().as_millis() as u64,
                        });
                    }
                    Ok(None) => return Ok(BodyEnd::Complete),
                    Ok(Some(Err(source_error))) => {
                        // Only a premature transport EOF after measurable progress.
                        // A complete body with the wrong length or digest is still
                        // an integrity error. Never trust unverified partial links.
                        if state.expected.is_some() && downloaded>resumed_from && total.is_some_and(|n|downloaded<n) && crate::recovery::premature_eof(&source_error){
                            return Err(DownloadError::InterruptedBody{url:source.to_string(),source:source_error.without_url()});
                        }
                        return Err(DownloadError::Http {
                            url: source.to_string(),
                            source: source_error.without_url(),
                        });
                    }
                    Ok(Some(Ok(chunk))) => chunk,
                };
                if !chunk.is_empty() {
                    let now = Instant::now();
                    read_wait += now.duration_since(wait_started);
                    if body_times.is_none() {
                        first_chunk_bytes = chunk.len() as u64;
                        first_read_wait = read_wait;
                    }
                    let (_, last) = body_times.get_or_insert((now, now));
                    *last = now;
                }
                if let Some(meter) = &self.meter {
                    meter.received(chunk.len() as u64);
                }
                if !prepaid {
                    state.network_bytes += chunk.len() as u64;
                    permit.received(chunk.len() as u64);
                    self.network_bytes.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                }
                if state.link && resumed_from == 0 && prefix.len() < 512 {
                    prefix.extend_from_slice(&chunk[..chunk.len().min(512 - prefix.len())]);
                    if crate::link::looks_like_html(&prefix) {
                        return Err(DownloadError::NotDownloadable {
                            url: source.to_string(),
                        });
                    }
                }
                let end = downloaded.saturating_add(chunk.len() as u64);
                for bound in [state.max_bytes, state.size].into_iter().flatten() {
                    if end > bound {
                        return Err(StorageError::SizeMismatch {
                            target: state.destination.clone(),
                            expected: bound,
                            actual: end,
                        }
                        .into());
                    }
                }
                tokio::select! {
                    biased;
                    _ = &mut cancel => {
                        return Err(DownloadError::Cancelled { url: source.to_string() });
                    }
                    _ = &mut abort => {
                        return Err(DownloadError::CircuitOpen { url: source.to_string() });
                    }
                    _ = &mut pause => return Ok(BodyEnd::Paused),
                    _ = self.limit_network_bytes(if prepaid { 0 } else { chunk.len() as u64 }) => {}
                }
                if state
                    .options
                    .cancel
                    .as_ref()
                    .is_some_and(CancelToken::is_paused)
                {
                    return Ok(BodyEnd::Paused);
                }
                sink.write(state, chunk, end).await?;
                downloaded = end;
                state.emit_progress(downloaded, total);
                if !alternatives.is_empty() {
                    let size = state.size.expect("known asset size before tail switch");
                    if let Some(index) =
                        tail.check(Instant::now(), downloaded, size, read_wait, || {
                            if self.config.speed_limit.is_some()
                                || self.runtime.limiter.borrow().is_some()
                            {
                                return None;
                            }
                            let free = self.runtime.admission.tail_candidates(alternatives);
                            self.runtime.health.tail_route(
                                &free,
                                selected_route,
                                &source,
                                size,
                                Instant::now(),
                            )
                        })
                    {
                        return Ok(BodyEnd::SwitchTo(index));
                    }
                }
            }
        }
        .await;

        let elapsed = started.elapsed();
        if race.index.is_some() {
            state.trial = race.index;
        }
        if switched && !matches!(result, Ok(BodyEnd::Paused)) {
            state.winner = Some(source_index);
        }
        drop(race);
        state.network_bytes += extra.load(Ordering::Relaxed);
        drop(response);
        drop(permit);
        match result {
            Ok(BodyEnd::Complete) => {}
            Ok(BodyEnd::SwitchTo(index)) => {
                sink.checkpoint(state, meta.as_ref()).await?;
                return Ok(SourceAttempt::SwitchTo(index));
            }
            Ok(BodyEnd::Paused) => {
                sink.checkpoint(state, meta.as_ref()).await?;
                return Ok(SourceAttempt::Paused);
            }
            Err(error @ DownloadError::Storage(_)) => {
                drop(sink);
                state.discard().await?;
                return Err(error);
            }
            Err(error) => {
                let _ = sink.checkpoint(state, meta.as_ref()).await;
                return Err(error);
            }
        }
        let mut report = match sink {
            BodySink::Buffered { bytes, _slot, .. } => {
                let sha1 = state
                    .publish_buffered(bytes.into_bytes(), _slot, fresh_small)
                    .await?;
                state.published(source_index, attempt, 0, &source, downloaded, sha1)
            }
            BodySink::Streaming { mut file, .. } => {
                file.flush()
                    .await
                    .map_err(|source| state.part_error("flush_part", source))?;
                state
                    .verify_and_publish(
                        source_index,
                        attempt,
                        resumed_from,
                        &source,
                        Some(file.into_inner()),
                    )
                    .await?
            }
        };
        report.switched_slow_tail |= switched;
        report.elapsed = elapsed;
        report.body_timing = body_times.map(|(first_byte, last_byte)| HttpBodyTiming {
            requested: started,
            first_byte,
            last_byte,
            published: Instant::now(),
        });
        if state.options.asset_objects.is_some()
            && self.runtime.limiter.borrow().is_none()
            && self.config.speed_limit.is_none()
        {
            if let Some(t) = report.body_timing {
                let span = t.last_byte.duration_since(t.first_byte);
                // Local hashing/writes can stall the reader. Such a window
                // does not establish the transmission rate of the origin.
                let bytes = if read_wait.saturating_sub(first_read_wait) >= span / 2 {
                    downloaded
                        .saturating_sub(resumed_from)
                        .saturating_sub(first_chunk_bytes)
                } else {
                    0
                };
                self.runtime.health.record_asset_sample(
                    selected_route,
                    t.published,
                    header_latency + first_read_wait,
                    span,
                    bytes,
                );
            }
        }
        report.suggested_file_name = suggested_file_name;
        Ok(SourceAttempt::Complete(report))
    }

    // This budget covers deliberate cooldown waits, not transfer, ordinary
    // error backoff, or time already spent independently waiting for a slot.
    async fn wait_for_cooling(
        &self,
        budget: &mut Duration,
        delay: Duration,
        cancel: &Option<CancelToken>,
        url: &str,
    ) -> Result<bool, DownloadError> {
        if delay > *budget {
            return Ok(false);
        }
        if self.config.verbose {
            ylmcl_storage::diagnostic!(
                "waiting {} ms for a cooling download source to return",
                delay.as_millis()
            );
        }
        let started = Instant::now();
        self.wait_before_retry(delay, cancel, url).await?;
        *budget = budget.saturating_sub(started.elapsed());
        Ok(true)
    }

    async fn wait_before_retry(
        &self,
        delay: Duration,
        cancel: &Option<CancelToken>,
        url: &str,
    ) -> Result<(), DownloadError> {
        tokio::select! {
            biased;
            _ = wait_optional_cancel(cancel.as_ref()) => Err(DownloadError::Cancelled { url: url.to_owned() }),
            _ = self.abort.wait() => Err(DownloadError::CircuitOpen { url: url.to_owned() }),
            _ = tokio::time::sleep(delay) => Ok(()),
        }
    }

    fn backoff(&self, attempt: u32) -> Duration {
        let exponent = attempt.saturating_sub(1).min(10);
        let base = self
            .config
            .base_backoff
            .saturating_mul(1_u32 << exponent)
            .min(self.config.max_backoff);
        let jitter_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.subsec_millis() % 25)
            .unwrap_or(0);
        base + Duration::from_millis(u64::from(jitter_ms))
    }
}

struct TransferSpec {
    resume_for: Option<PathBuf>,
    allow_donors: bool,
    sources: Vec<String>,
    checksum: Option<FileHash>,
    size: Option<u64>,
    link: bool,
    manual: bool,
}

enum BodyEnd {
    SwitchTo(usize),
    Complete,
    Paused,
}

enum AssetBody {
    Single(bytes::Bytes),
    Joined(Vec<u8>),
}

impl AssetBody {
    fn push(&mut self, chunk: bytes::Bytes, capacity: usize) {
        match self {
            Self::Single(first) if first.is_empty() => *first = chunk,
            Self::Single(first) => {
                let mut joined = Vec::with_capacity(capacity);
                joined.extend_from_slice(first);
                joined.extend_from_slice(&chunk);
                *self = Self::Joined(joined);
            }
            Self::Joined(joined) => joined.extend_from_slice(&chunk),
        }
    }

    fn as_slice(&self) -> &[u8] {
        match self {
            Self::Single(bytes) => bytes,
            Self::Joined(bytes) => bytes,
        }
    }
    fn into_bytes(self) -> bytes::Bytes {
        match self {
            Self::Single(bytes) => bytes,
            Self::Joined(bytes) => bytes.into(),
        }
    }
}

enum BodySink {
    Buffered {
        bytes: AssetBody,
        size: usize,
        _slot: SemaphorePermit<'static>,
    },
    Streaming {
        file: tokio::io::BufWriter<File>,
        _slot: Option<SemaphorePermit<'static>>,
        last_sync: Option<(Instant, u64)>,
    },
}

impl BodySink {
    fn buffered(size: u64) -> Option<Self> {
        let slot = SMALL_FILE_SLOTS.try_acquire().ok()?;
        Some(Self::Buffered {
            bytes: AssetBody::Single(bytes::Bytes::new()),
            size: size as usize,
            _slot: slot,
        })
    }

    async fn write(
        &mut self,
        state: &PartState,
        chunk: bytes::Bytes,
        end: u64,
    ) -> Result<(), StorageError> {
        match self {
            Self::Buffered { bytes, size, .. } => bytes.push(chunk, *size),
            Self::Streaming {
                file, last_sync, ..
            } => {
                file.write_all(&chunk)
                    .await
                    .map_err(|source| state.part_error("write_part", source))?;
                // Keep a durable prefix from the first chunk, then at most
                // once a second or every 4 MiB.
                if last_sync.is_none_or(|(at, bytes)| {
                    at.elapsed() >= Duration::from_secs(1) || end - bytes >= 4 * 1024 * 1024
                }) {
                    file.flush()
                        .await
                        .map_err(|source| state.part_error("flush_part", source))?;
                    file.get_ref()
                        .sync_data()
                        .await
                        .map_err(|source| state.part_error("sync_part", source))?;
                    *last_sync = Some((Instant::now(), end));
                }
            }
        }
        Ok(())
    }

    async fn checkpoint(
        &mut self,
        state: &PartState,
        meta: Option<&PartMeta>,
    ) -> Result<(), StorageError> {
        match self {
            Self::Streaming { file, .. } => file.flush().await,
            Self::Buffered { bytes, .. } if bytes.as_slice().is_empty() => Ok(()),
            Self::Buffered { bytes, .. } => {
                state
                    .save_meta(meta.expect("buffered transfers have a checksum"))
                    .await?;
                let mut file = state.open_part(false).await?;
                file.write_all(bytes.as_slice())
                    .await
                    .map_err(|source| state.part_error("write_part", source))?;
                return file
                    .sync_data()
                    .await
                    .map_err(|source| state.part_error("sync_part", source));
            }
        }
        .map_err(|source| state.part_error("flush_part", source))
    }
}

struct PartState {
    fresh_small: bool,
    trial: Option<usize>,
    winner: Option<usize>,
    destination: PathBuf,
    part: PathBuf,
    meta: PathBuf,
    size: Option<u64>,
    expected: Option<FileHash>,
    link: bool,
    manual: bool,
    network_bytes: u64,
    options: DownloadOptions,
    max_bytes: Option<u64>,
}

impl PartState {
    fn part_error(&self, op: &'static str, source: std::io::Error) -> StorageError {
        StorageError::Io {
            op,
            path: self.part.clone(),
            source,
        }
    }

    async fn open_part(&self, append: bool) -> Result<File, StorageError> {
        OpenOptions::new()
            .write(true)
            .append(append)
            .create(!append)
            .truncate(!append)
            .open(&self.part)
            .await
            .map_err(|source| {
                let op = if append {
                    "open_part_append"
                } else {
                    "open_part_truncate"
                };
                self.part_error(op, source)
            })
    }

    fn is_cancelled(&self) -> bool {
        self.options
            .cancel
            .as_ref()
            .map(CancelToken::is_cancelled)
            .unwrap_or(false)
    }

    // A cold asset has neither checkpoint. Check both in one blocking dispatch.
    // Any other outcome (including dangling links or errors) uses normal recovery.
    async fn no_partial_files(&self) -> bool {
        let part = self.part.clone();
        let meta = self.meta.clone();
        tokio::task::spawn_blocking(move || {
            [part, meta].iter().all(|p| {
                matches!(std::fs::symlink_metadata(p),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound)
            })
        })
        .await
        .unwrap_or(false)
    }

    async fn part_len(&self) -> Result<u64, StorageError> {
        match fs::metadata(&self.part).await {
            Ok(metadata) => Ok(metadata.len()),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(0),
            Err(source) => Err(StorageError::Io {
                op: "part_metadata",
                path: self.part.clone(),
                source,
            }),
        }
    }

    async fn discard(&self) -> Result<(), DownloadError> {
        remove_if_exists(&self.part).await?;
        remove_if_exists(&self.meta).await?;
        Ok(())
    }

    async fn clean_stale_meta(&self) -> Result<(), DownloadError> {
        let Some(meta) = self.load_meta().await else {
            return Ok(());
        };
        if Some(&meta.checksum) != self.expected.as_ref() {
            self.discard().await?;
        }
        Ok(())
    }

    async fn load_meta(&self) -> Option<PartMeta> {
        let bytes = fs::read(&self.meta).await.ok()?;
        match serde_json::from_slice(&bytes) {
            Ok(meta) => Some(meta),
            Err(_) => {
                let _ = fs::remove_file(&self.meta).await;
                None
            }
        }
    }

    async fn save_meta(&self, meta: &PartMeta) -> Result<(), StorageError> {
        let bytes = serde_json::to_vec(meta).map_err(|source| StorageError::Json {
            path: self.meta.clone(),
            source,
        })?;
        let mut file = AtomicFile::create(&self.meta, Integrity::None).await?;
        file.write_all(&bytes).await?;
        file.commit().await
    }

    async fn range_validator(&self) -> Option<String> {
        let meta = self.load_meta().await?;
        if Some(&meta.checksum) != self.expected.as_ref() {
            return None;
        }
        meta.etag.or(meta.last_modified)
    }

    async fn publish_buffered(
        &self,
        bytes: bytes::Bytes,
        slot: SemaphorePermit<'static>,
        fresh_small: bool,
    ) -> Result<String, DownloadError> {
        let expected = self
            .expected
            .as_ref()
            .expect("buffered transfers have a checksum");
        let size = self.size.expect("buffered transfers have a known length");
        if bytes.len() as u64 != size {
            return Err(StorageError::SizeMismatch {
                target: self.destination.clone(),
                expected: size,
                actual: bytes.len() as u64,
            }
            .into());
        }
        let md5 = expected.algorithm == HashAlgorithm::Md5;
        let sha1 = ylmcl_storage::sha1_hex(&bytes);
        let other;
        let actual = if md5 || expected.algorithm == HashAlgorithm::Sha1 {
            &sha1
        } else {
            other = hash_bytes(&bytes, expected.algorithm);
            &other
        };
        if !md5 && actual != &expected.value {
            return Err(StorageError::ChecksumMismatch {
                target: self.destination.clone(),
                expected: expected.value.clone(),
                actual: actual.to_owned(),
            }
            .into());
        }
        let parent = self
            .destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new("."));
        // transfer() has already created the destination parent.
        let (temp, md5_result) = crate::asset_writer::write(parent.to_owned(), bytes, slot, md5)
            .await
            .map_err(|e| self.part_error("stage_asset", e))?;
        if let Some(hash) = md5_result {
            let actual = hex::encode(hash);
            if actual != expected.value {
                return Err(StorageError::ChecksumMismatch {
                    target: self.destination.clone(),
                    expected: expected.value.clone(),
                    actual,
                }
                .into());
            }
        }
        ylmcl_storage::atomic::publish_staged(temp, &self.destination).await?;
        if !fresh_small {
            self.cleanup_published().await;
        }
        Ok(sha1)
    }

    async fn verify_and_publish(
        &self,
        source_index: usize,
        attempts: u32,
        resumed_from: u64,
        source_url: &str,
        writer: Option<File>,
    ) -> Result<DownloadReport, DownloadError> {
        // Finish the live writer once. A complete part left by an earlier
        // execution still needs a successful sync before it can be published.
        let file = match writer {
            Some(mut file) => {
                file.flush().await.map_err(|source| StorageError::Io {
                    op: "flush_part",
                    path: self.part.clone(),
                    source,
                })?;
                file
            }
            None => OpenOptions::new()
                .write(true)
                .open(&self.part)
                .await
                .map_err(|source| StorageError::Io {
                    op: "open_part_for_sync",
                    path: self.part.clone(),
                    source,
                })?,
        };
        file.sync_all().await.map_err(|source| StorageError::Io {
            op: "sync_part",
            path: self.part.clone(),
            source,
        })?;
        drop(file);
        let actual_len = self.part_len().await?;
        if let Some(expected_size) = self.size {
            if actual_len != expected_size {
                self.discard().await?;
                return Err(DownloadError::Storage(StorageError::SizeMismatch {
                    target: self.destination.clone(),
                    expected: expected_size,
                    actual: actual_len,
                }));
            }
        }

        let algorithm = self
            .expected
            .as_ref()
            .map_or(HashAlgorithm::Sha1, |hash| hash.algorithm);
        let actual = ylmcl_storage::hash_file(&self.part, algorithm).await?;
        if let Some(expected) = &self.expected {
            if actual.value != expected.value {
                self.discard().await?;
                return Err(DownloadError::Storage(StorageError::ChecksumMismatch {
                    target: self.destination.clone(),
                    expected: format!("{}:{}", expected.algorithm.name(), expected.value),
                    actual: actual.value,
                }));
            }
        }

        atomic_replace(&self.part, &self.destination).await?;
        self.cleanup_published().await;
        Ok(self.published(
            source_index,
            attempts,
            resumed_from,
            source_url,
            actual_len,
            actual.sha1,
        ))
    }

    async fn cleanup_published(&self) {
        if let Err(error) = self.discard().await {
            ylmcl_storage::diagnostic!(
                "warning: downloaded file was published; partial-file cleanup failed: {error}"
            );
        }
    }

    fn published(
        &self,
        source_index: usize,
        attempts: u32,
        resumed_from: u64,
        source_url: &str,
        actual_len: u64,
        sha1: String,
    ) -> DownloadReport {
        self.emit_progress(actual_len, self.size.or(Some(actual_len)));
        DownloadReport {
            source_index,
            attempts,
            resumed_from,
            bytes: actual_len,
            network_bytes: self.network_bytes,
            sha1,
            elapsed: Duration::ZERO,
            source_url: source_url.to_string(),
            switched_slow_tail: false,
            body_timing: None,
            suggested_file_name: None,
        }
    }

    fn emit_progress(&self, downloaded: u64, total: Option<u64>) {
        if let Some(observer) = &self.options.progress_observer {
            observer.publish(DownloadProgress { downloaded, total });
        } else if let Some(sender) = &self.options.progress {
            let _ = sender.send(DownloadProgress { downloaded, total });
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PartMeta {
    checksum: FileHash,
    etag: Option<String>,
    last_modified: Option<String>,
}

pub fn part_path(destination: &Path) -> PathBuf {
    with_suffix(destination, PART_SUFFIX)
}

pub fn part_meta_path(destination: &Path) -> PathBuf {
    with_suffix(destination, PART_META_SUFFIX)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

async fn remove_if_exists(path: &Path) -> Result<(), StorageError> {
    match fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(StorageError::Io {
            op: "remove_download_file",
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn header_string(
    response: &reqwest::Response,
    name: reqwest::header::HeaderName,
) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

fn diagnostic_url(url: &Url) -> String {
    let mut url = url.clone();
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    url.into()
}

fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| parse_retry_after(value, SystemTime::now()))
}

fn parse_retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    httpdate::parse_http_date(value)
        .ok()
        .map(|deadline| deadline.duration_since(now).unwrap_or(Duration::ZERO))
}

// At the head of a pack file, keep the ranked order until a site is
// full. Redirect aliases are not free capacity. Only use a healthy,
// already authorized alternative in the same failure tier.
fn spare_pack_route(
    ranked: &[crate::health::RankedSource],
    load: &std::collections::HashMap<String, f64>,
) -> Option<usize> {
    let first = ranked.first()?;
    let busy = |url: &str| {
        Url::parse(url).is_ok_and(|url| {
            load.get(&url.origin().ascii_serialization())
                .is_some_and(|v| *v > 0.)
        })
    };
    if first.cooling || !busy(&first.source) {
        return None;
    }
    ranked
        .iter()
        .skip(1)
        .find(|r| {
            !r.cooling
                && r.failures == first.failures
                && !(forge_cdn(&first.source) && forge_cdn(&r.source))
                && !busy(&r.source)
        })
        .map(|r| r.index)
}

#[test]
fn spare_routes_do_not_count_a_redirect_alias_as_another_site() {
    let sources = [
        "https://mediafilez.forgecdn.net/files/m",
        "https://edge.forgecdn.net/files/m",
        "https://cdn.modrinth.com/data/m",
    ]
    .map(String::from);
    let health = SourceHealth::new(Default::default());
    let now = Instant::now();
    let load = std::collections::HashMap::from([("https://mediafilez.forgecdn.net".into(), 1.)]);
    let ranked = health.rank(&sources, now);
    assert_eq!(spare_pack_route(&ranked, &Default::default()), None);
    assert_eq!(spare_pack_route(&ranked, &load), Some(2));
    health.record_failure(&sources[2], now);
    assert_eq!(spare_pack_route(&health.rank(&sources, now), &load), None);
}

fn forge_cdn(url: &str) -> bool {
    matches!(
        crate::health::host_of(url).as_deref(),
        Some("edge.forgecdn.net" | "mediafilez.forgecdn.net")
    )
}

fn content_range(response: &reqwest::Response) -> Option<(u64, Option<u64>)> {
    let value = response.headers().get(CONTENT_RANGE)?.to_str().ok()?;
    parse_content_range(value)
}

fn parse_content_range(value: &str) -> Option<(u64, Option<u64>)> {
    let value = value.trim();
    let value = value.strip_prefix("bytes ")?;
    let (range, total) = value.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start = start.parse::<u64>().ok()?;
    let end = end.parse::<u64>().ok()?;
    if end < start {
        return None;
    }
    let total = if total == "*" {
        None
    } else {
        Some(total.parse::<u64>().ok()?)
    };
    if total.is_some_and(|n| end >= n) {
        return None;
    }
    Some((start, total))
}

#[cfg(test)]
mod retry_after_tests {
    use super::*;

    #[tokio::test]
    async fn rerank_the_saved_suffix_after_a_truncated_asset_body() {
        use tokio::{
            io::{AsyncBufReadExt, BufReader},
            net::TcpListener,
        };
        const LEN: usize = 512 * 1024;
        const KEPT: usize = LEN - 8192;
        let manager = DownloadManager::new(DownloadConfig {
            max_attempts: 1,
            ..Default::default()
        })
        .unwrap();
        let mut urls = Vec::new();
        let mut tasks = tokio::task::JoinSet::new();
        // First source wins for a whole file but disconnects. The second has
        // more bandwidth, the third delivers a short remaining suffix sooner.
        for (i, (first, body)) in [(1, 5), (140, 30), (5, 900)].into_iter().enumerate() {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/asset", listener.local_addr().unwrap());
            for _ in 0..3 {
                manager.health().record_asset_sample(
                    &url,
                    Instant::now(),
                    Duration::from_millis(first),
                    Duration::from_millis(body),
                    LEN as u64,
                );
            }
            urls.push(url);
            tasks.spawn(async move {
                let (mut socket,_) = listener.accept().await.unwrap();
                let mut input=BufReader::new(&mut socket);
                let mut headers=String::new();
                while !headers.ends_with("\r\n\r\n") {assert_ne!(input.read_line(&mut headers).await.unwrap(),0);}
                let (status,length)=if i==0 {
                    ("200 OK".to_owned(),KEPT)
                }else{
                    assert!(headers.to_lowercase().contains(&format!("range: bytes={KEPT}-")));
                    (format!("206 Partial Content\r\nContent-Range: bytes {KEPT}-{}/{LEN}",LEN-1),LEN-KEPT)
                };
                let advertised=if i==0 {LEN} else {length};
                socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {advertised}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
                socket.write_all(&vec![42;length]).await.unwrap();
                socket.shutdown().await.unwrap();
            });
        }
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("asset");
        let expected = vec![42; LEN];
        let spec = DownloadSpec::new(urls, ylmcl_storage::sha1_hex(&expected), Some(LEN as u64));
        let result = manager
            .download(
                &spec,
                &target,
                DownloadOptions {
                    asset_objects: Some(Default::default()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(result.resumed_from, KEPT as u64);
        assert_eq!(result.source_index, 2);
        assert_eq!(result.network_bytes, LEN as u64);
        assert_eq!(std::fs::read(target).unwrap(), expected);
        tasks.shutdown().await;
    }

    #[test]
    fn server_deadlines_accept_seconds_and_http_dates() {
        let deadline = httpdate::parse_http_date("Wed, 21 Oct 2015 07:28:00 GMT").unwrap();
        assert_eq!(
            parse_retry_after("60", deadline),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            parse_retry_after(
                "Wed, 21 Oct 2015 07:28:00 GMT",
                deadline - Duration::from_secs(60)
            ),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            parse_retry_after(
                "Wed, 21 Oct 2015 07:28:00 GMT",
                deadline + Duration::from_secs(1)
            ),
            Some(Duration::ZERO)
        );
        assert_eq!(parse_retry_after("not a deadline", deadline), None);
    }
}
