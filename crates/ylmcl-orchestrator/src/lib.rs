//! ARCH-BOUNDARY(orchestrator): The installation transaction owner. Consume core
//! plans; keep format/loader rules out of this state machine. FactSink records
//! authoritative facts before lossy display delivery; settle natives before receipts.
//! Installation orchestration for YLMCL.
//!
//! The orchestrator owns the order of operations, never the rules of the
//! Minecraft format. It turns a pure [InstallPlan] plus a standalone instance
//! document into an atomic, crash-recoverable installation.

pub mod installer;
pub mod installer_java;
pub mod installer_package;
pub mod installer_run;
pub mod java_probe;
pub mod java_tuning;
mod lock;
pub mod mod_dependencies;
mod natives;
pub mod pack_materials;
mod prefetch;
mod staging;
pub use staging::TailTransfer;
use staging::{ReadyCopies, TransferTail};
mod revision;
pub use prefetch::{CachePreparation, LoaderCacheProgress};
pub mod zip;
pub use natives::materialize_launch_natives;
pub use revision::{lock_client_root, LockedClientRoot};

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::task::JoinSet;

use ylmcl_core::install_plan::apply_asset_index_bytes;
use ylmcl_core::{
    AssetLayout, ChecksumRef, FileRole, InstallPlan, InstallPlanError, InstanceDocument,
    PlannedFile, SafeRelativePath,
};
use ylmcl_download::{
    AbortHandle, CacheGcPolicy, CacheUse, CachedArtifact, CancelToken, DownloadConfig,
    DownloadError, DownloadManager, DownloadSpec,
};
use ylmcl_storage::install::transaction_dirs;
use ylmcl_storage::{sha1_file_blocking, Integrity, RecoveryReport, StorageError};

use lock::InstallLock;
pub use ylmcl_download::{
    AdaptiveConfig, ConcurrencyAction, ConcurrencyDecision, ConcurrencyReport, WindowMetrics,
};

struct InstallTiming {
    started: Instant,
    fetch_nanos: AtomicU64,
    stage_nanos: AtomicU64,
    inventory_nanos: AtomicU64,
    hydrate_nanos: AtomicU64,
    natives_nanos: AtomicU64,
    commit_nanos: AtomicU64,
}

impl InstallTiming {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            fetch_nanos: AtomicU64::new(0),
            stage_nanos: AtomicU64::new(0),
            inventory_nanos: AtomicU64::new(0),
            hydrate_nanos: AtomicU64::new(0),
            natives_nanos: AtomicU64::new(0),
            commit_nanos: AtomicU64::new(0),
        }
    }

    fn add(counter: &AtomicU64, started: Instant) {
        Self::add_nanos(counter, started.elapsed().as_nanos() as u64);
    }

    fn add_nanos(counter: &AtomicU64, nanos: u64) {
        counter.fetch_add(nanos, Ordering::Relaxed);
    }

    fn report(&self) {
        let millis = |nanos: u64| nanos as f64 / 1_000_000.0;
        let (manifest_writes, manifest_nanos) = ylmcl_storage::manifest_timing();
        ylmcl_storage::diagnostic!(
            "ylmcl timing: total={:.1}ms fetch={:.1}ms stage={:.1}ms inventory={:.1}ms hydrate={:.1}ms natives={:.1}ms commit={:.1}ms manifest={:.1}ms/{}writes",
            millis(self.started.elapsed().as_nanos() as u64),
            millis(self.fetch_nanos.load(Ordering::Relaxed)),
            millis(self.stage_nanos.load(Ordering::Relaxed)),
            millis(self.inventory_nanos.load(Ordering::Relaxed)),
            millis(self.hydrate_nanos.load(Ordering::Relaxed)),
            millis(self.natives_nanos.load(Ordering::Relaxed)),
            millis(self.commit_nanos.load(Ordering::Relaxed)),
            millis(manifest_nanos),
            manifest_writes
        );
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OrchestratorError {
    #[error("cannot checkpoint the managed install attempt: {0}")]
    PublicationCheckpoint(String),
    #[error("plan error: {0}")]
    Plan(InstallPlanError),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Download(#[from] DownloadError),

    #[error("sidecar fetch failed: {url}: {reason}")]
    Sidecar { url: String, reason: String },
    #[error("invalid sidecar for {url}: {value}")]
    InvalidSidecar { url: String, value: String },
    #[error("asset index invalid: {url}: {reason}")]
    AssetIndex { url: String, reason: String },
    #[error("asset index {id} is missing but the plan contains asset objects")]
    MissingAssetIndex { id: String },

    #[error("path escapes root: {path} not under {root}")]
    PathEscape { path: PathBuf, root: PathBuf },
    #[error("unsafe virtual asset path {value}: {reason}")]
    UnsafeVirtualPath { value: String, reason: String },

    #[error("target conflict at {target}: {first} vs {second}")]
    TargetConflict {
        target: PathBuf,
        first: Sha1Hex,
        second: Sha1Hex,
    },
    #[error("url conflict at {url}: {first} vs {second}")]
    UrlConflict {
        url: String,
        first: Sha1Hex,
        second: Sha1Hex,
    },

    #[error("layout is not transactable at {path}: {reason}")]
    LayoutNotTransactable { path: PathBuf, reason: String },
    #[error("install lock timeout: {path}")]
    LockTimeout { path: PathBuf },
    #[error("instance document missing")]
    MissingInstanceDocument,
    #[error("cancelled")]
    Cancelled,
    #[error("install worker panicked: {0}")]
    TaskPanicked(String),
    #[error("natives extraction failed for {archive}: {reason}")]
    Natives { archive: PathBuf, reason: String },
    #[error("the natives journal at {journal} cannot be verified: {reason}")]
    NativesJournalUnverified { journal: PathBuf, reason: String },
    #[error(
        "{} file(s) failed; the install was not committed{}",
        .failures.len(),
        circuit_suffix(.circuit_breaker)
    )]
    FilesFailed {
        failures: Vec<FailedFile>,
        /// Set when the run stopped scheduling new files because too many
        /// failures accumulated. The failures above are still the complete
        /// list of every file that was attempted and failed.
        circuit_breaker: Option<String>,
    },
    #[error(
        "{} file(s) still failed after one automatic retry; the install was not committed{}",
        .failures.len(),
        circuit_suffix(.circuit_breaker)
    )]
    RetryFailed {
        failures: Vec<FailedFile>,
        circuit_breaker: Option<String>,
    },
}

/// Stop scheduling new files once this many consecutive files fail, or once
/// this share of the processed sample failed with at least
/// `CIRCUIT_MIN_SAMPLE` files processed. This is a failure circuit, not a
/// cancellation: the install still ends as `FilesFailed` and exits non-zero.
const CIRCUIT_CONSECUTIVE_FAILURES: usize = 10;
const CIRCUIT_MIN_SAMPLE: usize = 10;
const CIRCUIT_FAILURE_RATE_PERCENT: usize = 30;

#[derive(Debug, Default)]
struct FailureCircuit {
    processed: usize,
    consecutive: usize,
    failures: usize,
    reason: Option<String>,
    abort: Option<AbortHandle>,
}

impl FailureCircuit {
    fn with_abort(abort: AbortHandle) -> Self {
        Self {
            abort: Some(abort),
            ..Self::default()
        }
    }

    fn record_success(&mut self) {
        self.processed += 1;
        self.consecutive = 0;
    }

    fn record_failure(&mut self) {
        self.processed += 1;
        self.failures += 1;
        self.consecutive += 1;
        if self.reason.is_some() {
            return;
        }
        if self.consecutive >= CIRCUIT_CONSECUTIVE_FAILURES {
            self.open(format!(
                "{CIRCUIT_CONSECUTIVE_FAILURES} consecutive files failed"
            ));
            return;
        }
        if self.processed >= CIRCUIT_MIN_SAMPLE
            && self.failures * 100 > self.processed * CIRCUIT_FAILURE_RATE_PERCENT
        {
            self.open(format!(
                "{} of {} processed files failed (more than {}%)",
                self.failures, self.processed, CIRCUIT_FAILURE_RATE_PERCENT
            ));
        }
    }

    fn open(&mut self, reason: String) {
        self.reason = Some(reason);
        if let Some(abort) = &self.abort {
            // Stop the requests already in flight instead of waiting out each
            // first-byte or idle timeout. This does not emit a cancellation.
            abort.abort();
        }
    }

    fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

struct InstallWork<'a> {
    transaction: &'a mut Option<ylmcl_storage::InstallTransaction>,
    lock: &'a mut Option<InstallLock>,
    natives: &'a mut Option<natives::NativesJournal>,
    preparation: &'a mut Option<CachePreparation>,
}

struct StageContext<'a> {
    preparation: &'a mut Option<CachePreparation>,
    timing: &'a Option<Arc<InstallTiming>>,
    circuit: &'a mut FailureCircuit,
    tail: &'a mut TransferTail,
    copies: ReadyCopies,
    inventory: &'a InventoryView<'a>,
}

fn circuit_suffix(circuit: &Option<String>) -> String {
    match circuit {
        Some(reason) => format!("; stopped early by the failure circuit breaker: {reason}"),
        None => String::new(),
    }
}

/// One logical file that could not be fetched or materialized. The install
/// continues with the other files, then reports every failure together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedFile {
    pub target: PathBuf,
    pub message: String,
    /// True when the failure was "every source is cooling down", not a
    /// transfer that actually ran and failed. Cooling is recoverable, so it
    /// never feeds the failure circuit.
    pub cooling: bool,
    /// How long until the earliest cooling source returns, when known.
    pub cooling_after: Option<Duration>,
}

impl FailedFile {
    pub fn from_error(target: PathBuf, error: &OrchestratorError) -> Self {
        let (cooling, cooling_after) = match error {
            OrchestratorError::Download(DownloadError::AllSourcesCooling {
                retry_after, ..
            }) => (true, *retry_after),
            _ => (false, None),
        };
        Self {
            target,
            message: error.to_string(),
            cooling,
            cooling_after,
        }
    }
}

impl OrchestratorError {
    pub fn failed_files(&self) -> &[FailedFile] {
        match self {
            Self::FilesFailed { failures, .. } | Self::RetryFailed { failures, .. } => failures,
            _ => &[],
        }
    }
}

impl From<InstallPlanError> for OrchestratorError {
    fn from(error: InstallPlanError) -> Self {
        Self::Plan(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Sha1Hex(String);

impl Sha1Hex {
    pub fn parse(value: impl AsRef<str>) -> Result<Self, OrchestratorError> {
        let raw = value.as_ref().trim();
        let token = raw.split_whitespace().next().unwrap_or_default();
        if token.len() != 40 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(OrchestratorError::InvalidSidecar {
                url: String::new(),
                value: raw.to_string(),
            });
        }
        Ok(Self(token.to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Sha1Hex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// ARCH-BOUNDARY(sidecar): Resolve declared integrity only; caller owns timeout,
/// cancellation and transaction lifetime. Do not turn unknown checksum into success.
pub trait SidecarResolver: Send + Sync {
    fn resolve_sha1<'a>(
        &'a self,
        url: &'a str,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Sha1Hex, OrchestratorError>> + Send + 'a>,
    >;
}

pub struct HttpSidecarResolver {
    download: DownloadManager,
    cancel: CancelToken,
}
impl HttpSidecarResolver {
    pub fn new(timeout: Duration) -> Result<Self, OrchestratorError> {
        Ok(Self::with_download(
            DownloadManager::new(ylmcl_download::DownloadConfig::default())?,
            CancelToken::default(),
            timeout,
        ))
    }
    pub fn with_download(
        download: DownloadManager,
        cancel: CancelToken,
        timeout: Duration,
    ) -> Self {
        Self {
            download: download.with_request_timeout(timeout),
            cancel,
        }
    }
}
impl SidecarResolver for HttpSidecarResolver {
    fn resolve_sha1<'a>(
        &'a self,
        url: &'a str,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Sha1Hex, OrchestratorError>> + Send + 'a>,
    > {
        Box::pin(async move {
            let bytes = self.download.fetch_bytes(url, 4096, &self.cancel).await?;
            let body = String::from_utf8(bytes).map_err(|error| OrchestratorError::Sidecar {
                url: url.into(),
                reason: error.to_string(),
            })?;
            Sha1Hex::parse(&body).map_err(|_| OrchestratorError::InvalidSidecar {
                url: url.into(),
                value: body,
            })
        })
    }
}

/// Maximum wait for the final retry round.
pub const RETRY_COOLDOWN_WAIT_LIMIT: Duration = Duration::from_secs(240);

#[derive(Debug, Clone)]
pub struct OrchestratorConfig {
    /// Only app-registered managed roots publish a client revision.
    pub managed_instance: Option<String>,
    pub registry_baseline: Option<String>,
    pub registry_revision: u64,
    pub document_digests: Vec<(String, String)>,
    /// Cache-only workers overlapping index/loader preparation. Zero disables.
    pub prefetch_concurrency: usize,
    pub download: DownloadConfig,
    pub verify_existing: bool,
    pub keep_resumable_parts: bool,
    /// Upper bound of prepared files. The download runtime owns request budgets.
    /// Staging itself is serial.
    pub max_concurrency: usize,
    /// When present, the scheduler chooses the level from measured windows
    /// instead of using [`Self::max_concurrency`] as a constant.
    pub lock_timeout: Duration,
    /// Test hook: delay the commit while the install lock is held.
    #[doc(hidden)]
    pub commit_delay: Option<Duration>,
    /// Test hook: pause between staged files so cancellation can be observed.
    #[doc(hidden)]
    pub between_files_delay: Option<Duration>,
    pub download_cache: Option<PathBuf>,
    /// Retention policy for the content-addressed download cache.
    pub cache_gc: CacheGcPolicy,
    /// How long to wait for another process's cache lock on one blob.
    pub cache_lock_timeout: Duration,
    /// Optional mirror base for asset objects (for example BMCLAPI). When set,
    /// the two-character object prefix is appended by the orchestrator.
    pub asset_base_url: Option<String>,
    pub asset_object_sources: ylmcl_download::materials::AssetObjectSources,
    /// Test hook: how long the replay round may wait for a cooling source.
    #[doc(hidden)]
    pub retry_cooldown_limit: Duration,
}

impl Default for OrchestratorConfig {
    fn default() -> Self {
        Self {
            managed_instance: None,
            registry_baseline: None,
            registry_revision: 0,
            document_digests: Vec::new(),
            prefetch_concurrency: 8,
            download: DownloadConfig::default(),
            verify_existing: false,
            keep_resumable_parts: true,
            max_concurrency: 128,
            lock_timeout: Duration::from_secs(30),
            commit_delay: None,
            between_files_delay: None,
            download_cache: None,
            cache_gc: CacheGcPolicy::default(),
            cache_lock_timeout: Duration::from_secs(600),
            asset_base_url: None,
            asset_object_sources: Default::default(),
            retry_cooldown_limit: RETRY_COOLDOWN_WAIT_LIMIT,
        }
    }
}

/// Offer one event to the bounded progress queue.
///
/// Returns false when the event had to be dropped because the consumer was
/// behind. Dropping is the point: the producer must never block or wait on a
/// UI, and the queue has a fixed capacity no matter how many files an install
/// touches. The counter makes the loss visible to whoever reports progress.
pub fn offer_progress(
    sender: &tokio::sync::mpsc::Sender<InstallEvent>,
    dropped: Option<&std::sync::atomic::AtomicU64>,
    event: InstallEvent,
) -> bool {
    match sender.try_send(event) {
        Ok(()) => true,
        Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
            if let Some(dropped) = dropped {
                dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            false
        }
        // The consumer is gone; the install keeps running because its terminal
        // result travels through the outcome, not through this queue.
        Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => false,
    }
}

type OnInstallFact = dyn Fn(&InstallEvent) + Send + Sync;
#[derive(Clone)]
/// ARCH-BOUNDARY(facts): Synchronous narrow callback before sampling; it must not
/// block on UI or call back into the install pipeline. This is not an event bus.
pub struct FactSink(std::sync::Arc<OnInstallFact>);
impl FactSink {
    pub fn new(observer: impl Fn(&InstallEvent) + Send + Sync + 'static) -> Self {
        Self(std::sync::Arc::new(observer))
    }
}

#[derive(Clone, Default)]
pub struct InstallOptions {
    /// Records authoritative facts synchronously, before lossy display sampling.
    pub facts: Option<FactSink>,
    pub cancel: CancelToken,
    /// Bounded progress queue. The orchestrator never blocks on it: when the
    /// consumer falls behind it drops the event and bumps `progress_dropped`,
    /// so a slow shell cannot grow this install's memory with the file count.
    pub progress: Option<tokio::sync::mpsc::Sender<InstallEvent>>,
    /// How many progress events were dropped because the queue above was full.
    /// The consumer reads this to report an honest sample rate instead of
    /// silently showing a shorter transcript.
    pub progress_dropped: Option<std::sync::Arc<std::sync::atomic::AtomicU64>>,
    /// Per-round override for how long a download may wait for a cooling
    /// source. None keeps the downloader's first-round 60s budget; the retry
    /// round sets its own four-minute last-ditch budget.
    pub cooldown_wait_limit: Option<Duration>,
    /// Test/internal hook used by install_with_retry: targets already known
    /// to be blocked by a long cooldown. The retry round reports them as
    /// skipped instead of sending another doomed request.
    #[doc(hidden)]
    pub retry_skip: HashSet<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct InstallInput {
    pub plan: InstallPlan,
    pub instance: InstanceDocument,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOutcome {
    pub transaction_id: String,
    pub marker: PathBuf,
    pub recovery: RecoveryReport,
    pub files_installed: usize,
    pub files_skipped: usize,
    /// Per-reason breakdown; the three fields always sum to files_skipped.
    pub skipped_by_reason: SkipCounts,
    pub bytes_downloaded: u64,
    pub asset_objects: usize,
    /// The level the adaptive scheduler started at, the level it finished at,
    /// and every window decision in between.
    pub concurrency: ConcurrencyReport,
    /// Latest verified HTTP bodies from the physical staging batch, newest first.
    pub tail_transfers: Vec<TailTransfer>,
    /// Transactions that could not be recovered and were moved aside.
    pub quarantined: Vec<PathBuf>,
    /// Transactions that could not even be moved aside; they are still on
    /// disk and must never be treated as quarantined.
    pub quarantine_left_behind: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SkipCounts {
    pub already_valid: usize,
    pub duplicate_target: usize,
    pub duplicate_content: usize,
}

impl SkipCounts {
    fn record(&mut self, reason: SkipReason) {
        match reason {
            SkipReason::AlreadyValid => self.already_valid += 1,
            SkipReason::DuplicateTarget => self.duplicate_target += 1,
            SkipReason::DuplicateContent => self.duplicate_content += 1,
        }
    }

    pub fn total(&self) -> usize {
        self.already_valid + self.duplicate_target + self.duplicate_content
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallState {
    Recovering,
    Planning,
    TransactionOpen,
    ResolvingSidecars,
    HydratingAssets,
    Downloading,
    Staging,
    ExtractingNatives,
    StagingMarker,
    Committing,
    Succeeded,
    Aborting,
    Aborted,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallEvent {
    CachePreparation {
        available: usize,
        total: usize,
        failed: usize,
        settled: bool,
    },
    StateChanged(InstallState),
    Recovery(RecoveryReport),
    Planned {
        files: usize,
        bytes: u64,
        asset_objects: usize,
    },
    FileGroupsPlanned(Vec<FileGroupPlan>),
    SidecarResolved {
        url: String,
        sha1: Sha1Hex,
    },
    FileStarted {
        logical_name: Option<String>,
        id: usize,
        role: FileRole,
        target: PathBuf,
        total: Option<u64>,
    },
    FileStaged {
        id: usize,
        target: PathBuf,
    },
    FileSkipped {
        id: usize,
        target: PathBuf,
        reason: SkipReason,
    },
    /// The bytes came from a fallback source rather than the first source.
    /// `source_index` is the position in the expanded official/mirror list.
    FileSource {
        target: PathBuf,
        source_index: usize,
        url: String,
        attempts: u32,
    },
    /// Round one failed and round two is about to replay the failed files
    /// from the download cache. It separates the two rounds in the stream.
    RetryStarted {
        files: usize,
    },
    /// A first-round failure is not replayed because its only cause was a
    /// source cooldown longer than the retry window. Emitted once per file so
    /// the user can see exactly what was left out and why.
    RetrySkipped {
        target: PathBuf,
        reason: String,
    },
    NativesExtracted {
        archive: Sha1Hex,
        files: usize,
    },
    NativesReused {
        files: usize,
        bytes: u64,
    },
    /// One completed installer processor step. Emitted by the installer
    /// adapter before the install transaction starts; it never carries a
    /// path, tool order is the plan's order.
    InstallerStep {
        index: usize,
        total: usize,
        tool: String,
        /// False when every declared output was already valid.
        ran: bool,
        outputs: usize,
        output_truncated: bool,
    },
    /// One completed adaptive window. Not terminal and not a state change.
    Concurrency(ConcurrencyDecision),
    Committed {
        transaction_id: String,
        marker: PathBuf,
    },
    /// One file that failed while the rest of the install continued. The full
    /// list is the stream of these events, so the terminal event never has to
    /// carry every path in one line.
    FileFailed {
        target: PathBuf,
        message: String,
    },
    Failed {
        message: String,
        /// Number of failed files. The paths are the preceding FileFailed
        /// events; keeping them out of this line keeps one NDJSON line small
        /// enough to hand to the future IPC.
        failures: usize,
        /// Present when the failure circuit stopped scheduling new work.
        circuit_breaker: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileGroupPlan {
    pub role: FileRole,
    pub total: usize,
    pub reusable: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    AlreadyValid,
    DuplicateTarget,
    DuplicateContent,
}

type PublicationCheckpoint =
    dyn Fn(&ylmcl_storage::revision::RevisionHead) -> Result<(), String> + Send + Sync;
type CommitAdmission = dyn Fn() -> futures_util::future::BoxFuture<'static, Result<(), OrchestratorError>>
    + Send
    + Sync;

#[derive(Clone)]
pub struct InstallOrchestrator {
    game_sources: Arc<Vec<PathBuf>>,
    local_first: bool,
    before_managed_publication: Option<Arc<PublicationCheckpoint>>,
    commit_admission: Option<Arc<CommitAdmission>>,
    download: DownloadManager,
    sidecars: Arc<dyn SidecarResolver>,
    config: OrchestratorConfig,
    installer_artifacts: Arc<std::collections::BTreeMap<String, installer_run::InstallerArtifact>>,
    processor_products: Option<Arc<installer_run::VerifiedProducts>>,
}

impl InstallOrchestrator {
    pub fn new(
        download: DownloadManager,
        sidecars: Arc<dyn SidecarResolver>,
        config: OrchestratorConfig,
    ) -> Self {
        Self {
            download,
            sidecars,
            config,
            installer_artifacts: Arc::default(),
            processor_products: None,
            game_sources: Default::default(),
            local_first: false,
            before_managed_publication: None,
            commit_admission: None,
        }
    }

    pub fn with_game_sources(mut self, roots: Vec<PathBuf>, local_first: bool) -> Self {
        self.local_first = local_first;
        self.game_sources = Arc::new(roots);
        self
    }

    /// Same bounded hints for quoting, prefetch and final staging. A match
    /// only authorizes a verified private write, never a link or mutation.
    pub fn planned_donor(
        &self,
        file: &ylmcl_core::PlannedFile,
        plan: &InstallPlan,
    ) -> Option<PathBuf> {
        let ChecksumRef::Sha1 { hex } = &file.checksum else {
            return None;
        };
        if file.role == FileRole::AssetObject {
            return self.config.asset_object_sources.hint(hex, file.size);
        }
        let target = file.path(&plan.layout);
        self.game_donor(
            file.role,
            target.strip_prefix(&plan.layout.root_game_dir).ok()?,
            file.size,
        )
    }

    fn stage_donor(&self, entry: &Entry) -> Option<PathBuf> {
        if entry.role == FileRole::AssetObject && entry.size.is_some_and(|n| n >= 1024 * 1024) {
            return self
                .config
                .asset_object_sources
                .hint(entry.sha.as_str(), entry.size);
        }
        self.game_donor(entry.role, &entry.relative, entry.size)
    }
    fn game_donor(&self, role: FileRole, relative: &Path, size: Option<u64>) -> Option<PathBuf> {
        let root = match role {
            FileRole::Library | FileRole::NativeArchive => "libraries",
            FileRole::ClientJar => "versions",
            _ => return None,
        };
        if !relative.starts_with(root)
            || ensure_relative_safe(relative).is_err()
            || !relative.extension()?.eq_ignore_ascii_case("jar")
        {
            return None;
        }
        self.game_sources.iter().find_map(|base| {
            let path = base.join(relative);
            let meta = std::fs::symlink_metadata(&path).ok()?;
            if !meta.is_file() || size.is_some_and(|len| len != meta.len()) {
                return None;
            }
            let resolved = path.canonicalize().ok()?;
            (resolved == path).then_some(path)
        })
    }

    /// Bind a durable task to the exact proposed revision before any file is published.
    /// This is an intent, not a success signal. Checkpoint failure aborts staging.
    pub fn before_managed_publication(
        &mut self,
        checkpoint: impl Fn(&ylmcl_storage::revision::RevisionHead) -> Result<(), String>
            + Send
            + Sync
            + 'static,
    ) {
        self.before_managed_publication = Some(Arc::new(checkpoint));
    }

    /// Ask a host to close its pause/cancel gate before the first live swap
    /// or transaction commit. This is separate from durable backup intent
    /// and from reporting `Committing` to observers.
    pub fn before_commit<F, Fut>(&mut self, admit: F)
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<(), OrchestratorError>> + Send + 'static,
    {
        self.commit_admission = Some(Arc::new(move || Box::pin(admit())));
    }

    /// These files live in the private processor workspace through both install attempts.
    pub fn use_installer_artifacts(
        &mut self,
        files: Vec<installer_run::InstallerArtifact>,
        marker: &SafeRelativePath,
        products: Option<installer_run::VerifiedProducts>,
    ) -> Result<(), OrchestratorError> {
        let mut prepared = std::collections::BTreeMap::new();
        let marker = path_key(Path::new(marker.as_str()));
        for file in files {
            ensure_relative_safe(&file.relative)?;
            if !file.relative.starts_with("libraries") && !file.relative.starts_with("versions") {
                return Err(OrchestratorError::PathEscape {
                    path: file.relative,
                    root: PathBuf::new(),
                });
            }
            let key = path_key(&file.relative);
            // The flattened version document owns the final game marker.
            if key == marker {
                continue;
            }
            if prepared.contains_key(&key) {
                return Err(StorageError::PathConflict {
                    path: file.relative,
                }
                .into());
            }
            prepared.insert(key, file);
        }
        if let Some(cache) = products {
            if cache.fingerprint.len() != 64
                || !cache.fingerprint.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(StorageError::InvalidChecksum {
                    value: cache.fingerprint,
                }
                .into());
            }
            self.config
                .document_digests
                .push(("processor-input.sha256".into(), cache.fingerprint.clone()));
            self.processor_products = Some(Arc::new(cache));
        }
        self.installer_artifacts = Arc::new(prepared);
        Ok(())
    }

    pub async fn install(
        &self,
        input: InstallInput,
        options: InstallOptions,
    ) -> Result<InstallOutcome, OrchestratorError> {
        self.install_internal(input, options, true, None).await
    }

    /// Install once, and if the first round ends with failed files, replay the
    /// same plan from the download cache. A second failure is still a failed
    /// install (exit code 3), never a cancellation. Each round has its own
    /// circuit, so a trip in round one does not poison round two.
    pub async fn install_with_retry(
        &self,
        input: InstallInput,
        options: InstallOptions,
    ) -> Result<InstallOutcome, OrchestratorError> {
        self.install_prepared(input, options, None).await
    }

    pub async fn install_prepared(
        &self,
        input: InstallInput,
        options: InstallOptions,
        early: Option<CachePreparation>,
    ) -> Result<InstallOutcome, OrchestratorError> {
        let first = self
            .install_internal(input.clone(), options.clone(), false, early)
            .await;
        let failures = match &first {
            Err(OrchestratorError::FilesFailed { failures, .. }) if !failures.is_empty() => {
                failures.clone()
            }
            Err(OrchestratorError::Cancelled) => return first,
            Err(error) => {
                self.emit_failed(&options, error);
                return first;
            }
            Ok(_) => return first,
        };

        // Each file has its own earliest usable source. The staging queue
        // parks a cooling file without occupying a worker. Waiting here for
        // the longest deadline also blocked healthy files and shorter waits.
        let limit = self.config.retry_cooldown_limit;
        let (blocked, retryable): (Vec<FailedFile>, Vec<FailedFile>) =
            failures.iter().cloned().partition(|failure| {
                failure.cooling && failure.cooling_after.is_none_or(|wait| wait > limit)
            });
        for failure in &blocked {
            self.emit(
                &options,
                InstallEvent::RetrySkipped {
                    target: failure.target.clone(),
                    reason: failure.message.clone(),
                },
            );
        }
        if retryable.is_empty() {
            let error = OrchestratorError::RetryFailed {
                failures,
                circuit_breaker: None,
            };
            self.emit_failed(&options, &error);
            return Err(error);
        }

        let mut second_options = options.clone();
        second_options.cooldown_wait_limit = Some(limit);
        second_options.retry_skip = blocked
            .iter()
            .map(|failure| failure.target.clone())
            .collect();
        self.emit(
            &options,
            InstallEvent::RetryStarted {
                files: retryable.len(),
            },
        );
        let second = self
            .install_internal(input, second_options, false, None)
            .await;
        let error = match second {
            Ok(outcome) => return Ok(outcome),
            Err(OrchestratorError::FilesFailed {
                failures,
                circuit_breaker,
            }) => OrchestratorError::RetryFailed {
                failures,
                circuit_breaker,
            },
            Err(error) => error,
        };
        if !matches!(error, OrchestratorError::Cancelled) {
            self.emit_failed(&options, &error);
        }
        Err(error)
    }

    async fn install_internal(
        &self,
        input: InstallInput,
        options: InstallOptions,
        announce_failure: bool,
        mut preparation: Option<CachePreparation>,
    ) -> Result<InstallOutcome, OrchestratorError> {
        let timing =
            std::env::var_os("YLMCL_INSTALL_TIMING").map(|_| Arc::new(InstallTiming::new()));
        ylmcl_storage::set_manifest_timing(timing.is_some());
        // A circuit trip is scoped to this run. Reusing the manager must not
        // start the next install already aborted.
        self.download.abort_handle().reset();
        let mut transaction: Option<ylmcl_storage::InstallTransaction> = None;
        let mut lock: Option<InstallLock> = None;
        let mut natives_slot: Option<natives::NativesJournal> = None;
        let result = self
            .install_inner(
                &input,
                &options,
                InstallWork {
                    transaction: &mut transaction,
                    lock: &mut lock,
                    natives: &mut natives_slot,
                    preparation: &mut preparation,
                },
                &timing,
            )
            .await;
        if let Some(pending) = preparation {
            pending.settle().await;
        }
        match result {
            Ok((outcome, keep_sha1, cache)) => {
                self.emit(
                    &options,
                    InstallEvent::StateChanged(InstallState::Committing),
                );
                let Some(transaction) = transaction.take() else {
                    return Err(OrchestratorError::TaskPanicked(
                        "transaction disappeared before commit".to_string(),
                    ));
                };
                if let Some(delay) = self.config.commit_delay {
                    tokio::time::sleep(delay).await;
                }
                // Keep the lock alive through commit; a second installer must
                // not begin recovering or writing while this one publishes.
                let _lock = lock;
                if options.cancel.is_cancelled() {
                    // Restore the natives before removing the transaction
                    // evidence. If the rollback cannot finish, dropping the
                    // transaction keeps its staging directory so the next
                    // recovery still sees an uncommitted transaction and can
                    // retry the rollback instead of refusing forever.
                    if let Some(journal) = natives_slot.take() {
                        journal.rollback()?;
                    }
                    transaction.abort().await?;
                    return Err(OrchestratorError::Cancelled);
                }
                let commit_started = timing.as_ref().map(|_| Instant::now());
                let committed = match transaction.commit_retained().await {
                    Ok(committed) => committed,
                    Err(source) => {
                        let error = OrchestratorError::from(source);
                        // The marker never landed, so the natives must go back.
                        if let Some(journal) = natives_slot.take() {
                            if let Err(rollback) = journal.rollback() {
                                ylmcl_storage::diagnostic!(
                                    "warning: restoring the previous natives failed: {rollback}"
                                );
                            }
                        }
                        if announce_failure {
                            self.emit_failed(&options, &error);
                        }
                        return Err(error);
                    }
                };
                if let (Some(timing), Some(started)) = (&timing, commit_started) {
                    InstallTiming::add(&timing.commit_nanos, started);
                }
                // The commit is final: the new natives win, the backup goes.
                let mut participants_settled = true;
                if let Some(journal) = natives_slot.take() {
                    if let Err(error) = journal.finish() {
                        participants_settled = false;
                        ylmcl_storage::diagnostic!(
                            "warning: dropping the previous natives failed; the next run                              finishes the cleanup: {error}"
                        );
                    }
                }
                if participants_settled {
                    let _ = committed.cleanup().await;
                }
                self.download.schedule_cache_gc(
                    cache.clone(),
                    self.config.cache_gc.clone(),
                    keep_sha1.into_iter().collect(),
                );
                if let Some(timing) = &timing {
                    timing.report();
                }
                self.emit(
                    &options,
                    InstallEvent::Committed {
                        transaction_id: outcome.transaction_id.clone(),
                        marker: outcome.marker.clone(),
                    },
                );
                self.emit(
                    &options,
                    InstallEvent::StateChanged(InstallState::Succeeded),
                );
                Ok(outcome)
            }
            Err(error) => {
                // A cancel token that was set while a request was in flight can
                // surface as a transport error. User cancellation wins: the
                // terminal event must be `cancelled`, never a download failure.
                let cancelled_by_user = options.cancel.is_cancelled();
                let error = match error {
                    OrchestratorError::Download(DownloadError::Cancelled { .. }) => {
                        OrchestratorError::Cancelled
                    }
                    other
                        if cancelled_by_user
                            && (matches!(other, OrchestratorError::Download(_))
                                || !other.failed_files().is_empty()) =>
                    {
                        OrchestratorError::Cancelled
                    }
                    other => other,
                };
                let had_transaction = transaction.is_some();
                if let Some(transaction) = transaction.take() {
                    self.emit(&options, InstallEvent::StateChanged(InstallState::Aborting));
                    let _ = transaction.abort().await;
                }
                if had_transaction {
                    self.emit(&options, InstallEvent::StateChanged(InstallState::Aborted));
                }
                if let Some(journal) = natives_slot.take() {
                    if let Err(rollback) = journal.rollback() {
                        ylmcl_storage::diagnostic!(
                            "warning: restoring the previous natives failed: {rollback}"
                        );
                    }
                }
                // Cancellation is a first-class terminal outcome, not a
                // failure: the CLI writes the single `cancelled` line.
                if announce_failure && !matches!(error, OrchestratorError::Cancelled) {
                    self.emit_failed(&options, &error);
                }
                Err(error)
            }
        }
    }

    // ARCH(INSTALL-PIPELINE): this is the transaction owner. Format/loader
    // behavior belongs in core adapters. Extract a cohesive phase helper before
    // adding another layout branch; do not duplicate commit/recovery state.
    async fn install_inner(
        &self,
        input: &InstallInput,
        options: &InstallOptions,
        work: InstallWork<'_>,
        timing: &Option<Arc<InstallTiming>>,
    ) -> Result<(InstallOutcome, Vec<String>, PathBuf), OrchestratorError> {
        let InstallWork {
            transaction: transaction_slot,
            lock: lock_slot,
            natives: natives_slot,
            preparation,
        } = work;
        self.emit(
            options,
            InstallEvent::StateChanged(InstallState::Recovering),
        );
        let layout = &input.plan.layout;
        let original_root =
            std::path::absolute(&layout.root_game_dir).map_err(|source| StorageError::Io {
                op: "absolute_root",
                path: layout.root_game_dir.clone(),
                source,
            })?;
        tokio::fs::create_dir_all(&original_root)
            .await
            .map_err(|source| StorageError::Io {
                op: "create_root",
                path: original_root.clone(),
                source,
            })?;
        let root = std::fs::canonicalize(&original_root).map_err(|source| StorageError::Io {
            op: "canonicalize_root",
            path: original_root.clone(),
            source,
        })?;
        let state_dir = ylmcl_storage::state_dir_for(&root);
        tokio::fs::create_dir_all(&state_dir)
            .await
            .map_err(|source| StorageError::Io {
                op: "create_state_dir",
                path: state_dir.clone(),
                source,
            })?;
        let lock = InstallLock::acquire(state_dir.join("install.lock"), self.config.lock_timeout)?;
        *lock_slot = Some(lock);

        // Natives sit outside the transaction, so their journal is settled
        // before the transaction recovery deletes the only record of whether
        // the owning commit landed. Recovery validates the journal's paths
        // against this instance; one that cannot prove itself is left alone and
        // the install later refuses to overwrite it.
        let natives_root = input.plan.layout.cache_dir.join("natives");
        match natives::recover(&state_dir, &natives_root) {
            Ok(Some(natives::NativesRecovery::Committed)) => {
                ylmcl_storage::diagnostic!(
                    "natives recovery: kept the tree the finished commit published"
                );
            }
            Ok(Some(natives::NativesRecovery::RolledBack)) => {
                ylmcl_storage::diagnostic!("natives recovery: restored the previous natives tree");
            }
            Ok(Some(natives::NativesRecovery::Orphaned { journal, .. })) => {
                ylmcl_storage::diagnostic!(
                    "natives recovery: the owning transaction was already settled; kept the live tree \
                     and quarantined the journal at {}",
                    journal.display()
                );
            }
            Ok(None) => {}
            // Do not delete transaction evidence underneath an unsettled
            // participant, or start another installation on an ambiguous tree.
            Err(error) => return Err(error),
        }

        let recovery = ylmcl_storage::InstallTransaction::recover(&state_dir).await?;
        // Recovery may leave transactions it refuses to touch (for example a
        // manifest with a corrupt target root). They must not block the
        // install forever: move them into a quarantine directory and report
        // the paths instead.
        let leftovers = transaction_dirs(&state_dir);
        let quarantine = quarantine_transactions(&leftovers, &state_dir.join("quarantine"));
        self.emit(options, InstallEvent::Recovery(recovery.clone()));

        self.emit(options, InstallEvent::StateChanged(InstallState::Planning));
        if let AssetLayout::Objects = input.plan.assets.layout {
        } else {
            for object in &input.plan.assets.objects {
                validate_virtual_path(&object.virtual_path)?;
            }
        }
        if input.plan.asset_index.is_none() && !input.plan.assets.objects.is_empty() {
            return Err(OrchestratorError::MissingAssetIndex {
                id: input.plan.identity.assets_index.clone(),
            });
        }

        let mut all_planned: Vec<PlannedFile> = Vec::new();
        all_planned.push(input.plan.client.clone());
        all_planned.extend(input.plan.libraries.iter().cloned());
        all_planned.extend(
            input
                .plan
                .natives
                .iter()
                .map(|native| native.archive.clone()),
        );
        if let Some(logging) = &input.plan.logging {
            all_planned.push(logging.file.clone());
        }
        if let Some(index) = &input.plan.asset_index {
            all_planned.push(index.file.clone());
        }
        // Validate every target before any network traffic. A target outside the
        // transaction root cannot be made crash-safe by this transaction.
        let mut known_targets = HashMap::new();
        for file in all_planned.iter().map(std::borrow::Cow::Borrowed).chain(
            input
                .plan
                .assets
                .objects
                .iter()
                .map(|a| std::borrow::Cow::Owned(a.planned_file(None))),
        ) {
            let (relative, target) = resolve_relative(&root, &original_root, layout, &file)?;
            if let ChecksumRef::Sha1 { hex } = &file.checksum {
                let sha = Sha1Hex::parse(hex)?;
                if let Some(first) = known_targets.insert(path_key(&relative), sha.clone()) {
                    if first != sha {
                        return Err(OrchestratorError::TargetConflict {
                            target,
                            first,
                            second: sha,
                        });
                    }
                }
            }
        }

        drop(known_targets);
        let cache = self
            .config
            .download_cache
            .clone()
            .unwrap_or_else(|| root.join(".ylmcl-download-cache"));
        tokio::fs::create_dir_all(&cache)
            .await
            .map_err(|source| StorageError::Io {
                op: "create_download_cache",
                path: cache.clone(),
                source,
            })?;

        // Readers share one cache-use lease; GC must own it exclusively.
        // Keep it through all copies and native extraction, not only download.
        let cache_reader = ylmcl_download::hold_cache_use(&cache, &options.cancel)
            .await
            .map_err(|error| match error {
                DownloadError::Cancelled { .. } => OrchestratorError::Cancelled,
                DownloadError::Storage(error) => error.into(),
                other => other.into(),
            })?;
        if let Some(window) = preparation {
            window.handoff();
        }
        if preparation.is_none() {
            *preparation = self.start_cache_preparation(&input.plan, &cache_reader, options, false);
        }
        self.emit(
            options,
            InstallEvent::StateChanged(InstallState::ResolvingSidecars),
        );
        let sidecars = self.resolve_sidecars(&all_planned, options).await?;
        if input.plan.asset_index.is_none() {
            if let Some(window) = preparation.as_mut() {
                window.metadata_ready();
            }
        }

        // Open the transaction before hydration: the asset index is a planned
        // file too, and the final inventory must include everything this
        // install is going to account for.
        self.emit(
            options,
            InstallEvent::StateChanged(InstallState::TransactionOpen),
        );
        let transaction = ylmcl_storage::InstallTransaction::begin(&root).await?;
        *transaction_slot = Some(transaction);

        self.emit(
            options,
            InstallEvent::StateChanged(InstallState::Downloading),
        );
        let mut bytes_downloaded = 0u64;
        let mut plan = input.plan.clone();
        let mut index_entry: Option<Entry> = None;
        let mut hydrate_started: Option<Instant> = None;
        if let Some(index) = plan.asset_index.clone() {
            let entry = entry_for(
                &root,
                &original_root,
                &plan.layout,
                &index.file,
                &sidecars,
                0,
            )?;
            let blob = if let Some(early) = preparation.as_mut().and_then(|p| p.take(&entry.sha)) {
                let fetched = early.await.map_err(|_| OrchestratorError::Cancelled)??;
                bytes_downloaded += fetched.downloaded_bytes;
                fetched.input
            } else {
                let (blob, _) = self
                    .ensure_blob(
                        &cache_reader,
                        BlobRequest {
                            asset_object: false,
                            purpose: FetchPurpose::Metadata,
                            sha: &entry.sha,
                            size: entry.size,
                            sources: &entry.sources,
                            mirror_allowed: entry.mirror_allowed,
                            target: &entry.target,
                        },
                        options,
                        &mut bytes_downloaded,
                    )
                    .await?;
                StagingInput::Cache(blob)
            };
            if timing.is_some() {
                hydrate_started = Some(Instant::now());
            }
            let index_bytes =
                tokio::fs::read(blob.path())
                    .await
                    .map_err(|source| StorageError::Io {
                        op: "read_asset_index",
                        path: blob.path().to_owned(),
                        source,
                    })?;
            // The blob lock ends with ensure_blob; rehash the bytes actually
            // consumed so a local cache writer cannot swap the index in the
            // window between verification and parsing.
            verified_blob_bytes(&entry.sha, &index_bytes).map_err(|reason| {
                OrchestratorError::AssetIndex {
                    url: entry.sources.first().cloned().unwrap_or_default(),
                    reason,
                }
            })?;
            apply_asset_index_bytes(&mut plan, &index_bytes).map_err(|source| {
                OrchestratorError::AssetIndex {
                    url: entry.sources.first().cloned().unwrap_or_default(),
                    reason: source.to_string(),
                }
            })?;
            self.emit(
                options,
                InstallEvent::StateChanged(InstallState::HydratingAssets),
            );
            Self::validate_asset_paths(&plan)?;
            index_entry = Some(entry);
            if let Some(window) = preparation.as_mut() {
                window.metadata_ready();
            }
        }
        if let (Some(timing), Some(started)) = (&timing, hydrate_started) {
            InstallTiming::add(&timing.hydrate_nanos, started);
        }

        check_cancelled(options)?;
        let inventory_started = timing.as_ref().map(|_| Instant::now());
        let paths = InventoryPaths {
            root: root.clone(),
            // A relocated individual file keeps its validated path instead.
            assets: normalize_path(&plan.layout.assets_dir)
                .ok()
                .and_then(|p| p.strip_prefix(&root).ok().map(Path::to_path_buf)),
        };
        let (plan, sidecars, inventory) = self
            .build_inventory(
                root.clone(),
                original_root.clone(),
                plan,
                paths.clone(),
                all_planned,
                index_entry,
                sidecars,
                options,
                &cache_reader,
                preparation,
            )
            .await?;
        if let (Some(timing), Some(started)) = (&timing, inventory_started) {
            InstallTiming::add(&timing.inventory_nanos, started);
        }
        let view = InventoryView {
            items: &inventory,
            paths: &paths,
            assets: &plan.assets.objects,
        };
        let managed = if let Some(owner) = self.config.managed_instance.as_deref() {
            let transaction = transaction_slot.as_mut().expect("transaction open");
            Some((
                owner,
                revision::review(transaction, owner, input, &view).await?,
            ))
        } else {
            None
        };
        let planned_files = inventory.len();
        let planned_bytes: u64 = inventory
            .iter()
            .filter(|item| {
                item.disposition == Disposition::Stage
                    && item.entry.role() != FileRole::AssetMapping
            })
            .filter_map(|item| item.entry.size(&plan.assets.objects))
            .sum();
        let asset_objects = plan.assets.objects.len();
        self.emit(
            options,
            InstallEvent::Planned {
                files: planned_files,
                bytes: planned_bytes,
                asset_objects,
            },
        );
        let groups = [
            FileRole::ClientJar,
            FileRole::Library,
            FileRole::NativeArchive,
            FileRole::AssetIndex,
            FileRole::AssetObject,
            FileRole::AssetMapping,
            FileRole::LoggingConfig,
        ]
        .into_iter()
        .filter_map(|role| {
            let mut group = FileGroupPlan {
                role,
                total: 0,
                reusable: 0,
            };
            for item in inventory.iter().filter(|item| item.entry.role() == role) {
                // Multiple logical names can refer to the very same object path.
                // They are not separate acquisitions or already-ready transfers.
                if role == FileRole::AssetObject
                    && item.disposition == Disposition::Skip(SkipReason::DuplicateTarget)
                {
                    continue;
                }
                group.total += 1;
                if matches!(item.disposition, Disposition::Skip(_)) {
                    group.reusable += 1;
                }
            }
            (group.total > 0).then_some(group)
        })
        .collect();
        self.emit(options, InstallEvent::FileGroupsPlanned(groups));
        self.emit(options, InstallEvent::StateChanged(InstallState::Staging));

        let mut installed = 0usize;
        let mut skipped = 0usize;
        let mut skipped_by_reason = SkipCounts::default();
        for item in &inventory {
            if let Disposition::Skip(reason) = item.disposition {
                skipped += 1;
                skipped_by_reason.record(reason);
                let entry = item.entry.expand(&paths, &plan.assets.objects);
                self.emit(
                    options,
                    InstallEvent::FileSkipped {
                        id: entry.id,
                        target: entry.target.clone(),
                        reason,
                    },
                );
            }
        }

        let flights = Arc::new(FlightTracker::new());
        let retry_skip = &options.retry_skip;
        let mut retry_blocked = Vec::new();
        let mut physical_entries = Vec::new();
        for (index, item) in inventory.iter().enumerate().filter(|(_, item)| {
            item.disposition == Disposition::Stage && item.entry.role() != FileRole::AssetMapping
        }) {
            if self.installer_artifacts.is_empty() && retry_skip.is_empty() {
                physical_entries.push(index);
                continue;
            }
            let entry = item.entry.expand(&paths, &plan.assets.objects);
            let prepared_file = if self.installer_artifacts.is_empty() {
                None
            } else {
                self.installer_artifacts.get(&entry.key())
            };
            if let Some(local) = prepared_file {
                check_cancelled(options)?;
                // Local processor products enter the same verified staging
                // transaction as network files. Pair their ids before staging
                // so progress can assign each completion to its actual role.
                self.emit(
                    options,
                    InstallEvent::FileStarted {
                        id: entry.id,
                        role: entry.role,
                        target: entry.target.clone(),
                        total: entry.size,
                        logical_name: view.logical_name(entry.id).map(str::to_owned),
                    },
                );
                let mut file = tokio::fs::File::open(&local.path).await.map_err(|source| {
                    StorageError::Io {
                        op: "open_processor_output",
                        path: local.path.clone(),
                        source,
                    }
                })?;
                transaction_slot
                    .as_mut()
                    .expect("transaction open")
                    .stage_file(
                        &entry.relative,
                        &mut file,
                        Integrity::sha1(entry.sha.as_str(), entry.size)?,
                    )
                    .await?;
                installed += 1;
                self.emit(
                    options,
                    InstallEvent::FileStaged {
                        id: entry.id,
                        target: entry.target.clone(),
                    },
                );
            } else if retry_skip.contains(&entry.target) {
                retry_blocked.push(entry.target.clone());
            } else {
                physical_entries.push(index);
            }
        }
        let mut tail = TransferTail::default();
        let copies =
            ReadyCopies::plan(&view, &mut physical_entries, retry_skip, &mut retry_blocked);
        if self.config.between_files_delay.is_none() && self.config.max_concurrency > 1 {
            staging::spread_asset_work(&view, &mut physical_entries);
        }
        let mut circuit = FailureCircuit::with_abort(self.download.abort_handle());
        let (physical_installed, physical_bytes, concurrency, physical_failures) = self
            .stage_entries_concurrently(
                physical_entries.into_iter(),
                transaction_slot,
                &cache_reader,
                options,
                &flights,
                StageContext {
                    preparation,
                    timing,
                    circuit: &mut circuit,
                    copies,
                    tail: &mut tail,
                    inventory: &view,
                },
            )
            .await?;
        installed += physical_installed;
        bytes_downloaded += physical_bytes;
        let mut failures = physical_failures;
        let retry_skipped = retry_blocked.len();
        for target in retry_blocked {
            failures.push(FailedFile {
                target,
                message: "skipped in the retry round: the download source was still cooling down"
                    .to_string(),
                cooling: true,
                cooling_after: None,
            });
        }

        if circuit.reason().is_some() {
            return Err(OrchestratorError::FilesFailed {
                failures,
                circuit_breaker: circuit.reason().map(str::to_string),
            });
        }
        if !failures.is_empty() {
            return Err(OrchestratorError::FilesFailed {
                failures,
                circuit_breaker: None,
            });
        }

        if installed + skipped + retry_skipped != planned_files {
            return Err(OrchestratorError::TaskPanicked(format!(
                "install accounting mismatch: planned {planned_files}, installed {installed}, skipped {skipped}, retry-skipped {retry_skipped}"
            )));
        }

        self.emit(
            options,
            InstallEvent::StateChanged(InstallState::ExtractingNatives),
        );
        let natives_final = plan.layout.natives_dir.clone();
        let native_started = timing.as_ref().map(|_| Instant::now());
        let (native_publication, native_downloads) = self
            .prepare_native_tree(
                &plan,
                &sidecars,
                &view,
                &cache_reader,
                options,
                transaction_slot.as_ref().expect("transaction open"),
            )
            .await?;
        if let (Some(timing), Some(started)) = (&timing, native_started) {
            InstallTiming::add(&timing.natives_nanos, started);
        }
        bytes_downloaded += native_downloads;
        check_cancelled(options)?;
        self.emit(
            options,
            InstallEvent::StateChanged(InstallState::StagingMarker),
        );
        let transaction = transaction_slot.as_mut().expect("transaction open");
        let native_stage = match native_publication {
            natives::Publication::Unchanged => None,
            natives::Publication::Swap(stage) => Some(stage),
            natives::Publication::Receipt(update) => {
                transaction.require_current(&update.relative, Some(update.previous))?;
                transaction
                    .stage_metadata(&update.relative, &update.document)
                    .await?;
                None
            }
        };
        if let Some(cache) = &self.processor_products {
            let rel = PathBuf::from(".ylmcl/installers")
                .join(format!("{}.products.json", cache.fingerprint));
            transaction
                .stage_metadata(&rel, &serde_json::json!({"products":cache.products}))
                .await?;
        }
        if let Some((owner, reviewed)) = managed {
            let head = reviewed
                .stage(
                    transaction,
                    owner,
                    input,
                    &self.config,
                    revision::Counts {
                        written: installed,
                        reused: skipped,
                        network_bytes: bytes_downloaded,
                    },
                )
                .await?;
            if let Some(checkpoint) = &self.before_managed_publication {
                checkpoint(&head).map_err(OrchestratorError::PublicationCheckpoint)?;
            }
        }
        transaction
            .stage_json(input.instance.relative.as_str(), &input.instance.json)
            .await?;
        let marker = root.join(input.instance.relative.as_str());
        let transaction_id = transaction.id().to_string();
        let mut keep_sha1: Vec<String> = inventory
            .iter()
            .map(|item| item.entry.hash(&plan.assets.objects))
            .collect();
        keep_sha1.sort();
        keep_sha1.dedup();

        // Stop unused prefetch lanes before an accepted pause can hold the
        // installer here. Only the owning transaction crosses this gate.
        if let Some(pending) = preparation.take() {
            bytes_downloaded += pending.settle().await;
        }
        self.admit_commit(options).await?;
        if let Some(stage) = native_stage {
            let marker_bytes =
                serde_json::to_vec_pretty(&input.instance.json).map_err(|source| {
                    OrchestratorError::Storage(StorageError::Json {
                        path: marker.clone(),
                        source,
                    })
                })?;
            let record = natives::NativesRecord {
                transaction_id: transaction_id.clone(),
                destination: natives_final.clone(),
                staged: stage.hand_off(),
                previous: natives::previous_dir(&natives_final),
                had_destination: false,
                marker: marker.clone(),
                marker_sha1: ylmcl_storage::sha1_hex(&marker_bytes),
            };
            // Last durable step before the caller can commit: from here on the
            // swap is recoverable either way.
            *natives_slot = Some(natives::NativesJournal::publish(&state_dir, record)?);
        }
        Ok((
            InstallOutcome {
                transaction_id,
                marker,
                recovery,
                files_installed: installed,
                files_skipped: skipped,
                skipped_by_reason,
                bytes_downloaded,
                asset_objects,
                concurrency,
                tail_transfers: tail.into_samples(),
                quarantined: quarantine.moved,
                quarantine_left_behind: quarantine.left_behind,
            },
            keep_sha1,
            cache,
        ))
    }

    async fn admit_commit(&self, options: &InstallOptions) -> Result<(), OrchestratorError> {
        if !options.cancel.ready().await {
            return Err(OrchestratorError::Cancelled);
        }
        if let Some(admit) = &self.commit_admission {
            admit().await?;
        }
        check_cancelled(options)
    }

    fn validate_asset_paths(plan: &InstallPlan) -> Result<(), OrchestratorError> {
        if let AssetLayout::Objects = plan.assets.layout {
        } else {
            for object in &plan.assets.objects {
                validate_virtual_path(&object.virtual_path)?;
            }
        }
        Ok(())
    }

    async fn resolve_sidecars(
        &self,
        planned: &[PlannedFile],
        options: &InstallOptions,
    ) -> Result<HashMap<String, Sha1Hex>, OrchestratorError> {
        let mut seen = HashSet::new();
        let urls: Vec<_> = planned
            .iter()
            .filter_map(|file| match &file.checksum {
                ChecksumRef::MavenSidecarSha1 { sidecar_url }
                    if seen.insert(sidecar_url.clone()) =>
                {
                    Some(sidecar_url.clone())
                }
                _ => None,
            })
            .collect();
        let mut jobs = JoinSet::new();
        let mut next = 0;
        let mut emitted = 0;
        let mut ready = vec![None; urls.len()];
        let mut sidecars = HashMap::with_capacity(urls.len());
        let result = async {
            while next < urls.len() || !jobs.is_empty() {
                check_cancelled(options)?;
                while jobs.len() < 8 && next < urls.len() {
                    let resolver = self.sidecars.clone();
                    let url = urls[next].clone();
                    let index = next;
                    next += 1;
                    jobs.spawn(async move { (index, resolver.resolve_sha1(&url).await) });
                }
                let joined = tokio::select! {
                    biased;
                    _ = options.cancel.wait() => return Err(OrchestratorError::Cancelled),
                    joined = jobs.join_next() => joined.expect("pending sidecar"),
                };
                let (index, sha) =
                    joined.map_err(|error| OrchestratorError::TaskPanicked(error.to_string()))?;
                ready[index] = Some(sha?);
                // Completion may be out of order; facts retain first-seen URL order.
                while emitted < ready.len() {
                    let Some(sha) = ready[emitted].take() else {
                        break;
                    };
                    let url = urls[emitted].clone();
                    self.emit(
                        options,
                        InstallEvent::SidecarResolved {
                            url: url.clone(),
                            sha1: sha.clone(),
                        },
                    );
                    sidecars.insert(url, sha);
                    emitted += 1;
                }
            }
            check_cancelled(options)?;
            Ok(sidecars)
        }
        .await;
        // All exits settle request futures before prefetch or transaction cleanup.
        jobs.abort_all();
        while jobs.join_next().await.is_some() {}
        result
    }

    /// Build the final list of files this install will account for.
    ///
    /// The list is taken after asset hydration so the planned denominator is a
    /// terminal value. Every candidate gets an id, including duplicates: a
    /// target that appears twice is a skipped file, not a silently dropped one.
    #[allow(clippy::too_many_arguments)]
    async fn build_inventory(
        &self,
        root: PathBuf,
        original_root: PathBuf,
        plan: InstallPlan,
        paths: InventoryPaths,
        all_planned: Vec<PlannedFile>,
        index_entry: Option<Entry>,
        sidecars: HashMap<String, Sha1Hex>,
        options: &InstallOptions,
        cache: &CacheUse,
        preparation: &mut Option<CachePreparation>,
    ) -> Result<(InstallPlan, HashMap<String, Sha1Hex>, Vec<InventoryItem>), OrchestratorError>
    {
        // Plan and validate the entire target namespace before any speculative
        // asset fetch. Stat separates proven misses from files needing a hash.
        let cancel = options.cancel.clone();
        let allow_early = self.config.between_files_delay.is_none()
            && self.config.prefetch_concurrency > 0
            && options.retry_skip.is_empty();
        let managed = self.config.managed_instance.is_some();
        let verify_existing = self.config.verify_existing || managed;
        let prepared = self.installer_artifacts.clone();
        let (plan, sidecars, mut items, present, missing) =
            tokio::task::spawn_blocking(move || {
                let (root, original_root, all_planned) =
                    (&root, &original_root, all_planned.as_slice());
                let mut candidates: Vec<InventoryEntry> = Vec::new();
                for file in all_planned {
                    if cancel.is_cancelled() {
                        return Err(OrchestratorError::Cancelled);
                    }
                    if file.role == FileRole::AssetIndex || file.role == FileRole::AssetObject {
                        continue;
                    }
                    let entry = entry_for(root, original_root, &plan.layout, file, &sidecars, 0)?;
                    candidates.push(InventoryEntry::File(Box::new(entry)));
                }
                if let Some(entry) = index_entry {
                    candidates.push(InventoryEntry::File(Box::new(entry)));
                }
                // The canonical object path is derived from a fixed-size digest, never
                // the index's logical name. On a cold install none of its 256 shards
                // exists. Validate the common parent once. For existing objects,
                // require exact resolved identity or keep full relocation handling.
                let objects = plan.layout.assets_dir.join("objects");
                let cold_objects = !plan.assets.objects.is_empty()
                    && matches!(std::fs::symlink_metadata(&objects), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
                    && paths.assets.as_ref().is_some_and(|base| {
                        checked_target(root, original_root, objects.clone())
                            .is_ok_and(|(relative, _)| relative == base.join("objects"))
                    });
                let ordinary_assets = paths.assets.as_ref()
                    .filter(|base| ensure_relative_safe(base).is_ok())
                    .map(|base| root.join(base));
                for (index, object) in plan.assets.objects.iter().enumerate() {
                    if cancel.is_cancelled() {
                        return Err(OrchestratorError::Cancelled);
                    }
                    if cold_objects {
                        candidates.push(InventoryEntry::Asset {
                            index,
                            id: 0,
                            relative: None,
                            role: FileRole::AssetObject,
                        });
                        continue;
                    }
                    let object_path = object.relative_path();
                    let path = plan.layout.assets_dir.join(&object_path);
                    // One exact resolution already proves both containment and
                    // the expected hash path. Do not resolve the same leaf three
                    // times. Hashing and publication still use their own checks.
                    if ordinary_assets.as_ref().is_some_and(|base| {
                        path.canonicalize().is_ok_and(|real| real == base.join(&object_path))
                    }) {
                        candidates.push(InventoryEntry::Asset {
                            index,
                            id: 0,
                            relative: None,
                            role: FileRole::AssetObject,
                        });
                        continue;
                    }
                    let (relative, _) = checked_target(root, original_root, path)?;
                    let standard = paths
                        .assets
                        .as_ref()
                        .is_some_and(|base| base.join(&object_path) == relative);
                    candidates.push(InventoryEntry::Asset {
                        index,
                        id: 0,
                        relative: (!standard).then_some(relative),
                        role: FileRole::AssetObject,
                    });
                }
                for (index, object) in plan.assets.objects.iter().enumerate() {
                    if cancel.is_cancelled() {
                        return Err(OrchestratorError::Cancelled);
                    }
                    if let Some(relative) = virtual_relative(root, &plan, object)? {
                        candidates.push(InventoryEntry::Asset {
                            index,
                            id: 0,
                            relative: Some(relative),
                            role: FileRole::AssetMapping,
                        });
                    }
                }

                if !prepared.is_empty() {
                    let mut present = HashSet::new();
                    for entry in &candidates {
                        let entry = entry.expand(&paths, &plan.assets.objects);
                        let key = entry.key();
                        if let Some(local) = prepared.get(&key) {
                            if local.sha1 != entry.sha.as_str() {
                                return Err(OrchestratorError::TargetConflict {
                                    target: entry.target.clone(),
                                    first: entry.sha.clone(),
                                    second: Sha1Hex::parse(&local.sha1)?,
                                });
                            }
                            present.insert(key);
                        }
                    }
                    for (key, local) in prepared.iter().filter(|(key, _)| !present.contains(*key)) {
                        let target = root.join(&local.relative);
                        ensure_within(root, &target)?;
                        let size = std::fs::metadata(&local.path)
                            .map_err(|source| StorageError::Io {
                                op: "stat_processor_output",
                                path: local.path.clone(),
                                source,
                            })?
                            .len();
                        let entry = Entry {
                            id: 0,
                            role: FileRole::Library,
                            relative: local.relative.clone(),
                            target,
                            sha: Sha1Hex::parse(&local.sha1)?,
                            size: Some(size),
                            sources: Vec::new(),
                            mirror_allowed: false,
                        };
                        debug_assert_eq!(&entry.key(), key);
                        candidates.push(InventoryEntry::File(Box::new(entry)));
                    }
                }
                let mut seen: HashMap<String, Sha1Hex> = HashMap::with_capacity(candidates.len());
                let mut items = Vec::with_capacity(candidates.len());
                for mut candidate in candidates {
                    if cancel.is_cancelled() {
                        return Err(OrchestratorError::Cancelled);
                    }
                    let entry = candidate.expand(&paths, &plan.assets.objects);
                    let key = entry.key();
                    let disposition = match seen.get(&key) {
                        Some(known) if known != &entry.sha => {
                            return Err(OrchestratorError::TargetConflict {
                                target: entry.target.clone(),
                                first: known.clone(),
                                second: entry.sha.clone(),
                            });
                        }
                        Some(_) => Disposition::Skip(SkipReason::DuplicateTarget),
                        None => {
                            seen.insert(key, entry.sha.clone());
                            Disposition::Stage
                        }
                    };
                    candidate.set_id(items.len() + 1);
                    items.push(InventoryItem {
                        observed_sha1: None,
                        entry: candidate,
                        disposition,
                    });
                }
                drop(seen);
                let mut present = Vec::new();
                let mut missing = Vec::new();
                if verify_existing {
                    for (i, item) in items.iter().enumerate() {
                        if cancel.is_cancelled() {
                            return Err(OrchestratorError::Cancelled);
                        }
                        if item.disposition != Disposition::Stage {
                            continue;
                        }
                        let entry = item.entry.expand(&paths, &plan.assets.objects);
                        let meta = if managed {
                            std::fs::symlink_metadata(&entry.target)
                        } else {
                            std::fs::metadata(&entry.target)
                        };
                        match meta {
                            Ok(m) if m.is_file() => present.push((i, entry.target.clone())),
                            Ok(_) if managed => {
                                return Err(OrchestratorError::LayoutNotTransactable {
                                    path: entry.target.clone(),
                                    reason: "目标不是普通文件。".into(),
                                })
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                                if allow_early
                                    && entry.role == FileRole::AssetObject
                                    && (prepared.is_empty() || !prepared.contains_key(&entry.key()))
                                {
                                    if let InventoryEntry::Asset { index, .. } = &item.entry {
                                        missing.push(*index);
                                    }
                                }
                            }
                            Err(source) if managed => {
                                return Err(StorageError::Io {
                                    op: "stat_material",
                                    path: entry.target.clone(),
                                    source,
                                }
                                .into())
                            }
                            _ => {}
                        }
                    }
                }
                Ok((plan, sidecars, items, present, missing))
            })
            .await
            .map_err(|e| OrchestratorError::TaskPanicked(e.to_string()))??;

        if !present.is_empty() {
            // The normal physical stream owns a fully cold install. During a
            // mixed repair only the known-missing assets may fill the cache.
            let missing = missing
                .into_iter()
                .map(|i| plan.assets.objects[i].clone())
                .collect::<Vec<_>>();
            let cancel = options.cancel.clone();
            let hashes = self
                .during_verification(cache, preparation, options, missing, move || {
                    let hash = |(i, path): (usize, PathBuf)| {
                        if cancel.is_cancelled() {
                            return Err(OrchestratorError::Cancelled);
                        }
                        // A non-managed file that disappears is still a normal fetch.
                        let observed = match sha1_file_blocking(&path) {
                            Ok(value) => Some(value),
                            Err(e) if managed => return Err(e.into()),
                            Err(_) => None,
                        };
                        Ok((i, observed))
                    };
                    if present.len() >= 128 {
                        use rayon::prelude::*;
                        let workers = std::thread::available_parallelism()
                            .map_or(1, usize::from)
                            .min(4);
                        let pool = rayon::ThreadPoolBuilder::new()
                            .num_threads(workers)
                            .build()
                            .map_err(|e| OrchestratorError::TaskPanicked(e.to_string()))?;
                        pool.install(|| {
                            present
                                .into_par_iter()
                                .map(hash)
                                .collect::<Result<Vec<_>, _>>()
                        })
                    } else {
                        present.into_iter().map(hash).collect()
                    }
                })
                .await?;
            for (i, observed) in hashes {
                let item = &mut items[i];
                if observed
                    .as_ref()
                    .is_some_and(|value| *value == item.entry.hash(&plan.assets.objects))
                {
                    item.disposition = Disposition::Skip(SkipReason::AlreadyValid);
                }
                if managed {
                    item.observed_sha1 = observed;
                }
            }
        }
        Ok((plan, sidecars, items))
    }

    /// The native result is a merged directory, not a set of independent
    /// archives. Leave it alone on a verified hit; otherwise prepare a
    /// complete replacement to be published by the caller's journal.
    async fn prepare_native_tree(
        &self,
        plan: &InstallPlan,
        sidecars: &HashMap<String, Sha1Hex>,
        inventory: &InventoryView<'_>,
        cache: &CacheUse,
        options: &InstallOptions,
        transaction: &ylmcl_storage::InstallTransaction,
    ) -> Result<(natives::Publication, u64), OrchestratorError> {
        let archives = plan
            .natives
            .iter()
            .map(|native| {
                resolve_checksum(&native.archive.checksum, sidecars).map(|sha| (native, sha))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let inputs: Vec<_> = archives
            .iter()
            .map(|(native, sha)| natives::NativeInput::new(sha.to_string(), &native.excludes))
            .collect();
        let destination = plan.layout.natives_dir.clone();
        let cancel = options.cancel.clone();
        let (inputs, reused) = tokio::task::spawn_blocking(move || {
            let reused = natives::check_reuse(&destination, &inputs, &cancel)?;
            Ok::<_, OrchestratorError>((inputs, reused))
        })
        .await
        .map_err(|e| OrchestratorError::TaskPanicked(e.to_string()))??;
        match reused {
            natives::NativeTree::Reusable(reused) => {
                if !archives.is_empty() {
                    self.emit(
                        options,
                        InstallEvent::NativesReused {
                            files: reused.files,
                            bytes: reused.bytes,
                        },
                    );
                }
                return Ok((natives::Publication::Unchanged, 0));
            }
            // No declared native inputs: keep legacy/unowned paths alone,
            // but retire a previously recorded nonempty tree transactionally.
            natives::NativeTree::Untracked if archives.is_empty() => {
                return Ok((natives::Publication::Unchanged, 0))
            }
            _ => {}
        }

        let staged = natives::StagedTree::begin(&plan.layout.natives_dir).await?;

        // Reuse actual installed archive bytes for a repair. A missing CAS
        // leaf does not matter when the inventory already proved this exact
        // source. The extractor still hashes the same bytes it consumes.
        let installed: HashMap<_, _> = inventory
            .items
            .iter()
            .filter_map(|item| {
                let InventoryEntry::File(entry) = &item.entry else {
                    return None;
                };
                if entry.role != FileRole::NativeArchive {
                    return None;
                }
                let path = if item.disposition == Disposition::Skip(SkipReason::AlreadyValid) {
                    entry.target.clone()
                } else {
                    transaction.staged_material(&entry.relative)?
                };
                Some((&entry.sha, path))
            })
            .collect();
        let mut downloaded = 0;
        for (native, sha) in &archives {
            check_cancelled(options)?;
            let source = if let Some(path) = installed.get(sha) {
                StagingInput::Local((*path).clone())
            } else {
                let target = native.archive.path(&plan.layout);
                let sources = native
                    .archive
                    .sources
                    .iter()
                    .map(|s| s.url.clone())
                    .collect::<Vec<_>>();
                let (blob, _) = self
                    .ensure_blob(
                        cache,
                        BlobRequest {
                            asset_object: false,
                            purpose: FetchPurpose::Immediate,
                            sha,
                            size: native.archive.size,
                            sources: &sources,
                            mirror_allowed: matches!(
                                native.archive.checksum,
                                ChecksumRef::Sha1 { .. }
                            ),
                            target: &target,
                        },
                        options,
                        &mut downloaded,
                    )
                    .await?;
                StagingInput::Cache(blob)
            };
            let files = zip::extract_file(
                source.path(),
                staged.path(),
                &native.excludes,
                Some(sha.as_str()),
            )
            .map_err(|reason| OrchestratorError::Natives {
                archive: source.path().to_owned(),
                reason,
            })?;
            self.emit(
                options,
                InstallEvent::NativesExtracted {
                    archive: sha.clone(),
                    files,
                },
            );
        }
        check_cancelled(options)?;
        let root = plan.layout.root_game_dir.clone();
        let live = plan.layout.natives_dir.clone();
        let cancel = options.cancel.clone();
        let publication = tokio::task::spawn_blocking(move || {
            let cutoff = if natives::record_tree(staged.path(), inputs, &cancel)? {
                natives::publication_cutoff(&live, staged.path(), &root, &cancel)?
            } else {
                None
            };
            if let Some(update) = cutoff {
                ylmcl_storage::diagnostic!("native publication cutoff: ordered inputs changed, verified output tree unchanged");
                return Ok::<_, OrchestratorError>(natives::Publication::Receipt(update));
            }
            Ok(natives::Publication::Swap(staged))
        }).await.map_err(|e| OrchestratorError::TaskPanicked(e.to_string()))??;
        Ok((publication, downloaded))
    }

    /// Fetch one entry into the content-addressed cache. This half never
    /// touches the transaction, so several entries can run it at once.
    async fn fetch_into_cache(
        &self,
        cache: &CacheUse,
        entry: &Entry,
        options: &InstallOptions,
        flights: &FlightTracker,
        timing: &Option<Arc<InstallTiming>>,
        cooldown_left: Option<Duration>,
    ) -> Result<Fetched, OrchestratorError> {
        // Coalesce duplicate content: the second caller waits for the first to
        // finish, then observes the completed blob in the cache.
        let flight = flights.flight(&entry.sha);
        let _guard = flight.lock().await;
        let mut downloaded = 0u64;
        let fetch_started = timing.as_ref().map(|_| Instant::now());
        let (blob, report) = self
            .ensure_blob(
                cache,
                BlobRequest {
                    asset_object: matches!(
                        entry.role,
                        FileRole::AssetObject | FileRole::AssetMapping
                    ),
                    purpose: FetchPurpose::Stage { cooldown_left },
                    sha: &entry.sha,
                    size: entry.size,
                    sources: &entry.sources,
                    mirror_allowed: entry.mirror_allowed,
                    target: &entry.target,
                },
                options,
                &mut downloaded,
            )
            .await?;
        if let (Some(timing), Some(started)) = (timing, fetch_started) {
            InstallTiming::add(&timing.fetch_nanos, started);
        }
        Ok(Fetched {
            input: StagingInput::Cache(blob),
            downloaded_bytes: downloaded,
            source: report,
        })
    }

    /// Publish an already fetched blob. This half needs the single mutable
    /// transaction, so it always runs on the caller's serial staging point.
    async fn stage_from_cache(
        &self,
        transaction: &mut ylmcl_storage::InstallTransaction,
        fetched: &Fetched,
        entry: &Entry,
        options: &InstallOptions,
    ) -> Result<(), OrchestratorError> {
        // The fetched input owns its cache lease through the entire read.
        // Verify the bytes as they become the independent transaction file.
        let integrity = Integrity::sha1(entry.sha.as_str(), entry.size)?;
        transaction
            .stage_path(&entry.relative, fetched.input.path(), integrity, None)
            .await?;
        self.emit(
            options,
            InstallEvent::FileStaged {
                id: entry.id,
                target: entry.target.clone(),
            },
        );
        Ok(())
    }

    async fn stage_entries_concurrently(
        &self,
        entries: impl Iterator<Item = usize> + Send,
        transaction_slot: &mut Option<ylmcl_storage::InstallTransaction>,
        cache: &CacheUse,
        options: &InstallOptions,
        flights: &Arc<FlightTracker>,
        mut control: StageContext<'_>,
    ) -> Result<(usize, u64, ConcurrencyReport, Vec<FailedFile>), OrchestratorError> {
        // The cancellation test relies on observing exactly one file per
        // delay, so the ordered test hook explicitly disables adaptation.
        let serial_hook = self.config.between_files_delay.is_some();
        let level = if serial_hook {
            1
        } else {
            self.config.max_concurrency.max(1)
        };
        use futures_util::{stream::FuturesUnordered, StreamExt};
        use std::sync::atomic::{AtomicBool, Ordering};
        let admission_closed = AtomicBool::new(false);
        let closed = &admission_closed;
        let timing = control.timing;
        let inventory = control.inventory;
        let local_files = &mut control.copies.local;
        let preparation = control.preparation;
        let batch = Instant::now();
        let mut installed = 0usize;
        let mut bytes_downloaded = 0u64;
        let mut failures = Vec::new();
        // One staging consumer, bounded verified handoffs, at most 'level' actual
        // fetches. A file parked on an initial cooldown retains only its index,
        // deadline and budget; no cache lock, expanded paths or worker.
        let (tx, rx) = tokio::sync::mpsc::channel(level.min(32));
        let produce = async move {
            let mut queue = ylmcl_download::FileWorkQueue::new(entries);
            let mut active = FuturesUnordered::new();
            let abort = self.download.abort_handle();
            let stopped = options.cancel.wait();
            tokio::pin!(stopped);
            let mut parked = ylmcl_download::RecoveryQueue::default();
            let mut failures_seen = false;
            let mut resumed = std::collections::VecDeque::<usize>::new();
            let mut wave = None;
            let mut fetch =
                |index: usize,
                 cooldown_left: Option<Duration>,
                 probe: Option<ylmcl_download::CancelToken>| {
                    let entry = inventory.items[index].entry.for_download(
                        inventory.paths,
                        inventory.assets,
                        self.config.asset_base_url.as_deref(),
                    );
                    let prepared = preparation.as_mut().and_then(|p| p.take_for(&entry));
                    let picked = prepared.is_none().then(Instant::now);
                    let local = local_files.remove(&entry.id);
                    async move {
                        if options.cancel.is_cancelled() {
                            return (index, entry, picked, Err(OrchestratorError::Cancelled));
                        }
                        if cooldown_left.is_none() {
                            let logical_name = inventory.logical_name(entry.id).map(str::to_owned);
                            self.emit(
                                options,
                                InstallEvent::FileStarted {
                                    id: entry.id,
                                    role: entry.role,
                                    target: entry.target.clone(),
                                    total: entry.size,
                                    logical_name,
                                },
                            );
                        }
                        let fetched = if let Some(blob) = local {
                            Ok(Fetched {
                                input: StagingInput::Local(blob),
                                downloaded_bytes: 0,
                                source: None,
                            })
                        } else if let Some(prepared) = prepared {
                            match prepared.await {
                                Ok(result) => {
                                    if let Ok(fetched) = &result {
                                        if let Some(report) = &fetched.source {
                                            if report.source_index > 0 {
                                                self.emit(
                                                    options,
                                                    InstallEvent::FileSource {
                                                        target: entry.target.clone(),
                                                        source_index: report.source_index,
                                                        url: report.source_url.clone(),
                                                        attempts: report.attempts,
                                                    },
                                                );
                                            }
                                        }
                                    }
                                    result
                                }
                                Err(error) => {
                                    Err(OrchestratorError::TaskPanicked(error.to_string()))
                                }
                            }
                        } else if let Some(path) = self.stage_donor(&entry) {
                            let cached = if self.local_first
                                && path
                                    .parent()
                                    .and_then(|p| {
                                        ylmcl_storage::directory_identity(p).ok().flatten()
                                    })
                                    .zip(
                                        ylmcl_storage::directory_identity(&inventory.paths.root)
                                            .ok()
                                            .flatten(),
                                    )
                                    .is_some_and(|(a, b)| a.same_volume(b))
                            {
                                None
                            } else {
                                self.download
                                    .verified_cache_hit(cache, entry.sha.as_str(), entry.size)
                                    .await
                            };
                            let input = cached
                                .map(StagingInput::Cache)
                                .unwrap_or(StagingInput::Donor(path));
                            Ok(Fetched {
                                input,
                                downloaded_bytes: 0,
                                source: None,
                            })
                        } else {
                            let probe_options = probe.map(|cancel| InstallOptions {
                                cancel,
                                ..options.clone()
                            });
                            self.fetch_into_cache(
                                cache,
                                &entry,
                                probe_options.as_ref().unwrap_or(options),
                                flights,
                                timing,
                                cooldown_left,
                            )
                            .await
                        };

                        (index, entry, picked, fetched)
                    }
                };
            loop {
                let accepting = !closed.load(Ordering::Relaxed);
                while accepting && active.len() < level {
                    if let Some(index) = resumed.pop_front() {
                        active.push(fetch(index, Some(Duration::ZERO), wave.clone()));
                    } else if let Some((index, cooldown_left)) = queue.next_ready() {
                        active.push(fetch(index, cooldown_left, None));
                    } else {
                        break;
                    }
                }
                let wake = queue
                    .next_wakeup()
                    .filter(|_| accepting && active.len() < level);
                if active.is_empty() && wake.is_none() {
                    if !accepting || parked.is_empty() || failures_seen {
                        break;
                    }
                    // Release the last probe before waiting for another origin.
                    drop(wave.take());
                    let ready = tokio::select! {
                        _ = abort.wait() => return Err(DownloadError::CircuitOpen{url:"install".into()}.into()),
                        ready = parked.next(&options.cancel) => ready,
                    };
                    let (indices, token) = ready.ok_or(OrchestratorError::Cancelled)?;
                    resumed = indices.into();
                    wave = Some(token);
                    continue;
                }
                let (index, entry, picked, fetched) = tokio::select! {
                    biased;
                    _ = &mut stopped => return Err(OrchestratorError::Cancelled),
                    _ = abort.wait(), if wake.is_some() => {
                        if closed.load(Ordering::Relaxed) { continue }
                        return Err(DownloadError::CircuitOpen { url: "install".into() }.into())
                    }
                    item = active.next(), if !active.is_empty() => item.expect("active fetch"),
                    _ = async { tokio::time::sleep_until(wake.expect("parked file").into()).await }, if wake.is_some() => continue,
                };
                if let Err(OrchestratorError::Download(DownloadError::InitialCooldown {
                    until,
                    remaining_budget,
                })) = fetched
                {
                    queue.defer(index, until, remaining_budget);
                    continue;
                }
                if let Err(OrchestratorError::Download(ref error)) = fetched {
                    if let Some(ticket) = self.download.recovery_ticket(&options.cancel, error) {
                        parked.park_named(index, ticket, Some(&entry.target));
                        continue;
                    }
                }
                failures_seen |= fetched.is_err();
                let item = (entry, picked, fetched);
                let (ack, wait) = if serial_hook {
                    let (s, r) = tokio::sync::oneshot::channel();
                    (Some(s), Some(r))
                } else {
                    (None, None)
                };
                if tx.send((item, ack)).await.is_err() {
                    break;
                }
                if let Some(wait) = wait {
                    let _ = wait.await;
                }
                check_cancelled(options)?;
            }
            Ok::<(), OrchestratorError>(())
        };
        let stage = async {
            let mut rx = rx;
            let mut ready = Vec::with_capacity(8);
            let mut batch_staged = false;
            loop {
                if ready.is_empty() {
                    if rx.recv_many(&mut ready, 8).await == 0 {
                        break;
                    }
                    check_cancelled(options)?;
                    batch_staged = false;
                    if ready.len() > 1
                        && ready.iter().all(|((entry, _, fetched), _)| {
                            entry.role == FileRole::AssetObject
                                && fetched
                                    .as_ref()
                                    .is_ok_and(|f| matches!(f.input, StagingInput::Cache(_)))
                        })
                    {
                        let assets = ready
                            .iter()
                            .map(|((entry, _, fetched), _)| {
                                let blob = fetched.as_ref().expect("checked cache result");
                                Ok((
                                    entry.relative.as_path(),
                                    blob.input.path(),
                                    ylmcl_storage::ExpectedSha1::new(
                                        entry.sha.as_str(),
                                        entry.size,
                                    )?,
                                ))
                            })
                            .collect::<Result<Vec<_>, StorageError>>()?;
                        let started = timing.as_ref().map(|_| Instant::now());
                        batch_staged = transaction_slot
                            .as_mut()
                            .expect("transaction open")
                            .try_stage_assets(&assets)
                            .await?;
                        if let (Some(start), Some(timing)) = (started, timing) {
                            InstallTiming::add(&timing.stage_nanos, start);
                        }
                    }
                    ready.reverse();
                }
                let ((entry, picked, fetched), ack) = ready.pop().expect("ready batch");
                check_cancelled(options)?;
                let dependents = control
                    .copies
                    .followers
                    .remove(&entry.id)
                    .unwrap_or_default();
                // A bad or vanished hint has no transaction entry. Rejoin the
                // regular acquisition path including its flight and cache locks.
                let mut staged = batch_staged;
                if staged {
                    self.emit(
                        options,
                        InstallEvent::FileStaged {
                            id: entry.id,
                            target: entry.target.clone(),
                        },
                    );
                }
                let fetched = if let Ok(candidate) = &fetched {
                    if matches!(candidate.input, StagingInput::Donor(_)) {
                        match self
                            .stage_from_cache(
                                transaction_slot.as_mut().expect("transaction open"),
                                candidate,
                                &entry,
                                options,
                            )
                            .await
                        {
                            Ok(()) => {
                                staged = true;
                                fetched
                            }
                            Err(OrchestratorError::Storage(
                                StorageError::ChecksumMismatch { .. }
                                | StorageError::SizeMismatch { .. }
                                | StorageError::Io {
                                    op: "open_material_source" | "read_source",
                                    ..
                                },
                            )) => {
                                check_cancelled(options)?;
                                self.fetch_into_cache(cache, &entry, options, flights, timing, None)
                                    .await
                            }
                            Err(e) => return Err(e),
                        }
                    } else {
                        fetched
                    }
                } else {
                    fetched
                };
                match fetched {
                    Ok(fetched) => {
                        if let Some(report) = &fetched.source {
                            control.tail.observe(report, batch, picked, || {
                                control
                                    .inventory
                                    .logical_name(entry.id)
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| {
                                        entry
                                            .relative
                                            .file_name()
                                            .unwrap_or_default()
                                            .to_string_lossy()
                                            .into_owned()
                                    })
                            });
                        }
                        let start = timing.as_ref().map(|_| Instant::now());
                        if !staged {
                            self.stage_from_cache(
                                transaction_slot.as_mut().expect("transaction open"),
                                &fetched,
                                &entry,
                                options,
                            )
                            .await?;
                        }
                        for index in dependents {
                            check_cancelled(options)?;
                            let copy = control.inventory.items[index]
                                .entry
                                .expand(control.inventory.paths, control.inventory.assets);
                            self.emit(
                                options,
                                InstallEvent::FileStarted {
                                    logical_name: control
                                        .inventory
                                        .logical_name(copy.id)
                                        .map(str::to_owned),
                                    id: copy.id,
                                    role: copy.role,
                                    target: copy.target.clone(),
                                    total: copy.size,
                                },
                            );
                            self.stage_from_cache(
                                transaction_slot.as_mut().expect("transaction open"),
                                &fetched,
                                &copy,
                                options,
                            )
                            .await?;
                            // The install circuit counts processed physical files, not
                            // HTTP requests. Each verified target still counts even if
                            // it reused the owner's fetch. Alias fan-out isn't a new
                            // sample of the physical workload.
                            if copy.role != FileRole::AssetMapping {
                                control.circuit.record_success();
                            }
                            installed += 1;
                        }
                        if let (Some(start), Some(timing)) = (start, timing) {
                            InstallTiming::add_nanos(
                                &timing.stage_nanos,
                                start.elapsed().as_nanos() as u64,
                            );
                        }
                        control.circuit.record_success();
                        installed += 1;
                        bytes_downloaded += fetched.downloaded_bytes;
                    }
                    Err(OrchestratorError::Cancelled) => return Err(OrchestratorError::Cancelled),
                    Err(OrchestratorError::Download(DownloadError::CircuitOpen { .. }))
                        if control.circuit.reason().is_some() =>
                    {
                        continue
                    }
                    Err(error) => {
                        let failure = FailedFile::from_error(entry.target.clone(), &error);
                        if !failure.cooling {
                            control.circuit.record_failure();
                        }
                        if control.circuit.reason().is_some() {
                            admission_closed.store(true, Ordering::Relaxed);
                        }
                        self.emit_file_failed(options, &failure);
                        failures.push(failure);
                        // Each blocked path needs a retry record, but one failed
                        // acquisition is only one signal for the failure circuit.
                        for index in dependents {
                            let copy = control.inventory.items[index]
                                .entry
                                .expand(control.inventory.paths, control.inventory.assets);
                            let failure = FailedFile::from_error(copy.target.clone(), &error);
                            self.emit_file_failed(options, &failure);
                            failures.push(failure);
                        }
                    }
                }
                if let Some(delay) = self.config.between_files_delay {
                    tokio::time::sleep(delay).await;
                }
                if let Some(ack) = ack {
                    let _ = ack.send(());
                }
            }
            Ok::<(), OrchestratorError>(())
        };
        // A cancelled producer must not drop an in-progress group of private
        // copies while the transaction is being cleaned up. The stage owns the
        // receiver, so a failed stage closes the handoff and stops production.
        {
            tokio::pin!(produce, stage);
            tokio::select! {
                result = &mut stage => { result?; produce.await?; }
                result = &mut produce => { let staged = stage.await; result?; staged?; }
            }
        }
        let report = if serial_hook {
            ConcurrencyReport::fixed(1, "between_files_delay keeps the ordered test hook serial")
        } else {
            self.download.concurrency_report()
        };
        Ok((installed, bytes_downloaded, report, failures))
    }

    async fn ensure_blob(
        &self,
        cache: &CacheUse,
        request: BlobRequest<'_>,
        options: &InstallOptions,
        downloaded: &mut u64,
    ) -> Result<(CachedArtifact, Option<ylmcl_download::DownloadReport>), OrchestratorError> {
        let BlobRequest {
            asset_object,
            purpose,
            sha,
            size,
            sources,
            mirror_allowed,
            target,
        } = request;
        let spec = DownloadSpec {
            sources: sources.to_vec(),
            checksum: ylmcl_storage::FileHash::sha1(sha.to_string()),
            size,
            mirror_allowed,
        };
        let download = if matches!(purpose, FetchPurpose::Metadata) {
            self.download.with_metadata_priority()
        } else {
            self.download.clone()
        };
        let (blob, report) = download
            .cache_artifact(
                cache,
                &spec,
                ylmcl_download::DownloadOptions {
                    cancel: Some(options.cancel.clone()),
                    progress: None,
                    asset_objects: asset_object.then(|| self.config.asset_object_sources.clone()),
                    defer_initial_cooldown: matches!(purpose, FetchPurpose::Stage { .. })
                        && self.config.between_files_delay.is_none(),
                    cooldown_wait_limit: match purpose {
                        FetchPurpose::Stage {
                            cooldown_left: Some(left),
                        } => Some(left),
                        _ => options.cooldown_wait_limit,
                    },
                    ..Default::default()
                },
                self.config.cache_lock_timeout,
                self.config.keep_resumable_parts,
            )
            .await
            .map_err(|error| match error {
                DownloadError::Cancelled { .. } => OrchestratorError::Cancelled,
                DownloadError::Storage(
                    error @ StorageError::Io {
                        op: "acquire_cache_lock",
                        ..
                    },
                ) => error.into(),
                other => other.into(),
            })?;
        if let Some(report) = &report {
            *downloaded += report.network_bytes;
            if report.source_index > 0 {
                self.emit(
                    options,
                    InstallEvent::FileSource {
                        target: target.to_path_buf(),
                        source_index: report.source_index,
                        url: report.source_url.clone(),
                        attempts: report.attempts,
                    },
                );
            }
        }
        Ok((blob, report))
    }

    fn emit(&self, options: &InstallOptions, event: InstallEvent) {
        if let Some(facts) = &options.facts {
            (facts.0)(&event);
        }
        if let Some(sender) = &options.progress {
            offer_progress(sender, options.progress_dropped.as_deref(), event);
        }
    }

    fn emit_failed(&self, options: &InstallOptions, error: &OrchestratorError) {
        self.emit(options, InstallEvent::StateChanged(InstallState::Failed));
        let (failures, circuit_breaker) = match error {
            OrchestratorError::FilesFailed {
                failures,
                circuit_breaker,
            }
            | OrchestratorError::RetryFailed {
                failures,
                circuit_breaker,
            } => (failures.len(), circuit_breaker.clone()),
            _ => (0, None),
        };
        self.emit(
            options,
            InstallEvent::Failed {
                message: error.to_string(),
                failures,
                circuit_breaker,
            },
        );
    }

    fn emit_file_failed(&self, options: &InstallOptions, failure: &FailedFile) {
        self.emit(
            options,
            InstallEvent::FileFailed {
                target: failure.target.clone(),
                message: failure.message.clone(),
            },
        );
    }
}

/// Content-addressed in-flight registry. A sha1 owns one async mutex, so two
/// entries with the same bytes never download that blob twice concurrently.
struct FlightTracker {
    flights: std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl FlightTracker {
    fn new() -> Self {
        Self {
            flights: std::sync::Mutex::new(HashMap::new()),
        }
    }

    fn flight(&self, sha: &Sha1Hex) -> Arc<tokio::sync::Mutex<()>> {
        let mut flights = self.flights.lock().expect("flight map poisoned");
        Arc::clone(
            flights
                .entry(sha.to_string())
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        )
    }
}

struct Fetched {
    input: StagingInput,
    downloaded_bytes: u64,
    source: Option<ylmcl_download::DownloadReport>,
}

enum StagingInput {
    Cache(CachedArtifact),
    Local(PathBuf),
    Donor(PathBuf),
}

impl StagingInput {
    fn path(&self) -> &Path {
        match self {
            Self::Cache(artifact) => artifact.path(),
            Self::Local(path) | Self::Donor(path) => path,
        }
    }
}

fn check_cancelled(options: &InstallOptions) -> Result<(), OrchestratorError> {
    if options.cancel.is_cancelled() {
        Err(OrchestratorError::Cancelled)
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Disposition {
    Stage,
    Skip(SkipReason),
}

#[derive(Clone)]
struct InventoryPaths {
    root: PathBuf,
    assets: Option<PathBuf>,
}

// Standard asset entries refer to the hydrated plan; only virtual or
// canonically redirected targets need an individual path in the queue.
enum InventoryEntry {
    File(Box<Entry>),
    Asset {
        role: FileRole,
        index: usize,
        id: usize,
        relative: Option<PathBuf>,
    },
}
impl InventoryEntry {
    fn role(&self) -> FileRole {
        match self {
            Self::File(file) => file.role,
            Self::Asset { role, .. } => *role,
        }
    }
    fn size(&self, assets: &[ylmcl_core::AssetObject]) -> Option<u64> {
        match self {
            Self::File(file) => file.size,
            Self::Asset { index, .. } => assets[*index].size,
        }
    }
    fn hash(&self, assets: &[ylmcl_core::AssetObject]) -> String {
        match self {
            Self::File(file) => file.sha.to_string(),
            Self::Asset { index, .. } => assets[*index].hash_hex(),
        }
    }
    fn set_id(&mut self, value: usize) {
        match self {
            Self::File(file) => file.id = value,
            Self::Asset { id, .. } => *id = value,
        }
    }
    fn for_download(
        &self,
        paths: &InventoryPaths,
        assets: &[ylmcl_core::AssetObject],
        base: Option<&str>,
    ) -> Entry {
        let mut entry = self.expand(paths, assets).into_owned();
        if let Self::Asset { index, .. } = self {
            entry.sources.push(assets[*index].download_url(base));
        }
        entry
    }
    // Inspection and receipts need paths and checksums, not a network URL.
    fn expand<'a>(
        &'a self,
        paths: &InventoryPaths,
        assets: &[ylmcl_core::AssetObject],
    ) -> std::borrow::Cow<'a, Entry> {
        match self {
            Self::File(file) => std::borrow::Cow::Borrowed(file),
            Self::Asset {
                index,
                id,
                relative,
                role,
            } => {
                let asset = &assets[*index];
                let relative = relative.clone().unwrap_or_else(|| {
                    paths
                        .assets
                        .as_ref()
                        .expect("standard asset has a validated shared directory")
                        .join(asset.relative_path())
                });
                std::borrow::Cow::Owned(Entry {
                    id: *id,
                    role: *role,
                    size: asset.size,
                    sha: Sha1Hex(asset.hash_hex()),
                    target: paths.root.join(&relative),
                    relative,
                    sources: Vec::new(),
                    mirror_allowed: true,
                })
            }
        }
    }
}

struct InventoryView<'a> {
    items: &'a [InventoryItem],
    paths: &'a InventoryPaths,
    assets: &'a [ylmcl_core::AssetObject],
}

impl InventoryView<'_> {
    fn logical_name(&self, id: usize) -> Option<&str> {
        match &self.items[id - 1].entry {
            InventoryEntry::Asset { index, .. } => Some(&self.assets[*index].virtual_path),
            InventoryEntry::File(_) => None,
        }
    }
}

struct InventoryItem {
    observed_sha1: Option<String>,
    entry: InventoryEntry,
    disposition: Disposition,
}

enum FetchPurpose {
    Metadata,
    Immediate,
    Stage { cooldown_left: Option<Duration> },
}

struct BlobRequest<'a> {
    asset_object: bool,
    purpose: FetchPurpose,
    sha: &'a Sha1Hex,
    size: Option<u64>,
    sources: &'a [String],
    mirror_allowed: bool,
    target: &'a Path,
}

#[derive(Debug, Clone)]
struct Entry {
    id: usize,
    role: FileRole,
    relative: PathBuf,
    target: PathBuf,
    sha: Sha1Hex,
    size: Option<u64>,
    sources: Vec<String>,
    /// A mirror may only serve artifacts whose plan carries a SHA-1.
    mirror_allowed: bool,
}

impl Entry {
    fn key(&self) -> String {
        path_key(&self.relative)
    }
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn virtual_relative(
    root: &Path,
    plan: &InstallPlan,
    object: &ylmcl_core::AssetObject,
) -> Result<Option<PathBuf>, OrchestratorError> {
    let relative = match &plan.assets.layout {
        AssetLayout::Objects => return Ok(None),
        AssetLayout::Virtual { assets_id } => {
            let virtual_path = SafeRelativePath::parse(&object.virtual_path).map_err(|error| {
                OrchestratorError::UnsafeVirtualPath {
                    value: object.virtual_path.clone(),
                    reason: error.to_string(),
                }
            })?;
            assets_relative(root, &plan.layout)?
                .join("virtual")
                .join(assets_id)
                .join(virtual_path.as_str())
        }
        AssetLayout::MapToResources => {
            let virtual_path = SafeRelativePath::parse(&object.virtual_path).map_err(|error| {
                OrchestratorError::UnsafeVirtualPath {
                    value: object.virtual_path.clone(),
                    reason: error.to_string(),
                }
            })?;
            PathBuf::from("resources").join(virtual_path.as_str())
        }
    };
    ensure_relative_safe(&relative)?;
    Ok(Some(relative))
}

fn entry_for(
    root: &Path,
    original_root: &Path,
    layout: &ylmcl_core::PlanLayout,
    file: &PlannedFile,
    sidecars: &HashMap<String, Sha1Hex>,
    id: usize,
) -> Result<Entry, OrchestratorError> {
    let (relative, target) = resolve_relative(root, original_root, layout, file)?;
    let sha = resolve_checksum(&file.checksum, sidecars)?;
    Ok(Entry {
        id,
        role: file.role,
        relative,
        target,
        sha,
        size: file.size,
        sources: file
            .sources
            .iter()
            .map(|source| source.url.clone())
            .collect(),
        mirror_allowed: matches!(&file.checksum, ChecksumRef::Sha1 { .. }),
    })
}

fn resolve_relative(
    root: &Path,
    original_root: &Path,
    layout: &ylmcl_core::PlanLayout,
    file: &PlannedFile,
) -> Result<(PathBuf, PathBuf), OrchestratorError> {
    checked_target(root, original_root, file.path(layout))
}

fn checked_target(
    root: &Path,
    original_root: &Path,
    path: PathBuf,
) -> Result<(PathBuf, PathBuf), OrchestratorError> {
    let absolute = normalize_path(&path).map_err(|source| StorageError::Io {
        op: "normalize_target",
        path: path.clone(),
        source,
    })?;
    let relative = absolute
        .strip_prefix(root)
        .map_err(|_| OrchestratorError::LayoutNotTransactable {
            path: absolute.clone(),
            reason: format!("target is outside {}", original_root.display()),
        })?
        .to_path_buf();
    ensure_relative_safe(&relative)?;
    let target = root.join(&relative);
    ensure_within(root, &target)?;
    Ok((relative, target))
}

fn normalize_path(path: &Path) -> std::io::Result<PathBuf> {
    let mut missing: Vec<std::ffi::OsString> = Vec::new();
    let mut existing = path;
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            break;
        };
        missing.push(name.to_os_string());
        existing = existing.parent().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "path has no existing ancestor",
            )
        })?;
    }
    let mut normalized = std::fs::canonicalize(existing)?;
    for part in missing.iter().rev() {
        normalized.push(part);
    }
    Ok(normalized)
}

fn assets_relative(
    root: &Path,
    layout: &ylmcl_core::PlanLayout,
) -> Result<PathBuf, OrchestratorError> {
    let absolute = normalize_path(&layout.assets_dir).map_err(|source| StorageError::Io {
        op: "absolute_assets",
        path: layout.assets_dir.clone(),
        source,
    })?;
    let relative = absolute
        .strip_prefix(root)
        .map_err(|_| OrchestratorError::LayoutNotTransactable {
            path: absolute.clone(),
            reason: "assets directory is outside the transaction root".to_string(),
        })?
        .to_path_buf();
    ensure_relative_safe(&relative)?;
    Ok(relative)
}

fn ensure_relative_safe(relative: &Path) -> Result<(), OrchestratorError> {
    if relative.as_os_str().is_empty() {
        return Err(OrchestratorError::PathEscape {
            path: relative.to_path_buf(),
            root: PathBuf::new(),
        });
    }
    for component in relative.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err(OrchestratorError::PathEscape {
                path: relative.to_path_buf(),
                root: PathBuf::new(),
            });
        }
    }
    Ok(())
}

fn ensure_within(root: &Path, target: &Path) -> Result<(), OrchestratorError> {
    let mut ancestor = target;
    while !ancestor.exists() {
        ancestor = ancestor
            .parent()
            .ok_or_else(|| OrchestratorError::PathEscape {
                path: target.to_path_buf(),
                root: root.to_path_buf(),
            })?;
    }
    let canonical = std::fs::canonicalize(ancestor).map_err(|source| StorageError::Io {
        op: "canonicalize_target",
        path: ancestor.to_path_buf(),
        source,
    })?;
    if !canonical.starts_with(root) {
        return Err(OrchestratorError::PathEscape {
            path: canonical,
            root: root.to_path_buf(),
        });
    }
    if target.exists() {
        let canonical_target =
            std::fs::canonicalize(target).map_err(|source| StorageError::Io {
                op: "canonicalize_target",
                path: target.to_path_buf(),
                source,
            })?;
        if !canonical_target.starts_with(root) {
            return Err(OrchestratorError::PathEscape {
                path: canonical_target,
                root: root.to_path_buf(),
            });
        }
    }
    Ok(())
}

fn validate_virtual_path(value: &str) -> Result<(), OrchestratorError> {
    if value.is_empty() || value.contains('\\') {
        return Err(OrchestratorError::UnsafeVirtualPath {
            value: value.to_string(),
            reason: "empty path or backslash separator".to_string(),
        });
    }
    SafeRelativePath::parse(value).map(|_| ()).map_err(|error| {
        OrchestratorError::UnsafeVirtualPath {
            value: value.to_string(),
            reason: error.to_string(),
        }
    })
}

/// Rehash bytes read after the per-sha cache lock was released.
///
/// `ensure_blob` proves the blob while the lock is held, then returns a path.
/// Natives archives and the asset index are parsed or extracted after that, so
/// a writer with local access to the cache could otherwise replace them with
/// same-size bytes. The expected SHA-1 is cheap to recompute against what is
/// actually consumed.
fn verified_blob_bytes(sha: &Sha1Hex, bytes: &[u8]) -> Result<(), String> {
    let actual = ylmcl_storage::sha1_hex(bytes);
    if actual == sha.as_str() {
        Ok(())
    } else {
        Err(format!(
            "the cached bytes changed after verification (expected {}, computed {actual})",
            sha.as_str()
        ))
    }
}

fn resolve_checksum(
    checksum: &ChecksumRef,
    sidecars: &HashMap<String, Sha1Hex>,
) -> Result<Sha1Hex, OrchestratorError> {
    match checksum {
        ChecksumRef::Sha1 { hex } => {
            Sha1Hex::parse(hex).map_err(|_| OrchestratorError::InvalidSidecar {
                url: String::new(),
                value: hex.clone(),
            })
        }
        ChecksumRef::MavenSidecarSha1 { sidecar_url } => sidecars
            .get(sidecar_url)
            .cloned()
            .ok_or_else(|| OrchestratorError::InvalidSidecar {
                url: sidecar_url.clone(),
                value: "not resolved".to_string(),
            }),
    }
}

struct QuarantineResult {
    moved: Vec<PathBuf>,
    left_behind: Vec<PathBuf>,
}

/// Move leftover transactions into `destination`.
///
/// A rename that fails (cross-volume, handle still open) leaves the source in
/// place. Those paths go into `left_behind`, never into `moved`: a caller may
/// delete what it finds in the quarantine directory, so the two outcomes must
/// not share a list.
fn quarantine_transactions(dirs: &[PathBuf], destination: &Path) -> QuarantineResult {
    let mut result = QuarantineResult {
        moved: Vec::new(),
        left_behind: Vec::new(),
    };
    if dirs.is_empty() {
        return result;
    }
    if let Err(error) = std::fs::create_dir_all(destination) {
        ylmcl_storage::diagnostic!(
            "warning: cannot create quarantine {}: {error}",
            destination.display()
        );
        result.left_behind.extend(dirs.iter().cloned());
        return result;
    }
    for source in dirs {
        let Some(name) = source.file_name().map(|name| name.to_os_string()) else {
            continue;
        };
        let mut target = destination.join(&name);
        let mut suffix = 1;
        while target.exists() {
            target = destination.join(format!("{}-{suffix}", name.to_string_lossy()));
            suffix += 1;
        }
        match ylmcl_storage::atomic::atomic_replace_blocking(source, &target) {
            Ok(()) => {
                ylmcl_storage::diagnostic!(
                    "warning: quarantined unrecoverable transaction {} -> {}",
                    source.display(),
                    target.display()
                );
                result.moved.push(target);
            }
            Err(error) => {
                ylmcl_storage::diagnostic!(
                    "warning: cannot quarantine {}: {error}",
                    source.display()
                );
                result.left_behind.push(source.clone());
            }
        }
    }
    result
}

#[cfg(test)]
mod quarantine_tests {
    use super::*;

    #[test]
    fn an_unmovable_leftover_is_reported_separately() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
        std::fs::create_dir_all(&base).unwrap();
        let dir = base.join(format!("quarantine-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let destination = dir.join("quarantine");
        std::fs::write(&destination, b"not a directory").unwrap();
        let leftovers = vec![dir.join(".ylmcl-txn-stuck")];

        let result = quarantine_transactions(&leftovers, &destination);

        assert!(result.moved.is_empty(), "nothing was actually moved");
        assert_eq!(result.left_behind, leftovers);
        drop(std::fs::remove_dir_all(&dir));
    }
}

#[cfg(test)]
mod circuit_tests {
    use super::*;

    #[test]
    fn a_single_failure_does_not_open_the_circuit() {
        let mut circuit = FailureCircuit::default();
        circuit.record_failure();
        assert!(circuit.reason().is_none());
    }

    #[test]
    fn the_circuit_opens_on_consecutive_failures() {
        let mut circuit = FailureCircuit::default();
        for _ in 0..9 {
            circuit.record_failure();
        }
        assert!(circuit.reason().is_none(), "nine is still below the limit");
        circuit.record_failure();
        assert_eq!(
            circuit.reason(),
            Some("10 consecutive files failed"),
            "the tenth consecutive failure opens the circuit"
        );
    }

    #[test]
    fn the_circuit_also_opens_on_a_failure_rate() {
        let mut circuit = FailureCircuit::default();
        for _ in 0..6 {
            circuit.record_success();
        }
        for _ in 0..4 {
            circuit.record_failure();
        }
        assert!(
            circuit
                .reason()
                .is_some_and(|reason| reason.contains("4 of 10")),
            "four failures in ten files is over thirty percent: {:?}",
            circuit.reason()
        );
    }
}

#[cfg(test)]
mod blob_integrity_tests {
    use super::*;

    #[test]
    fn changed_bytes_are_rejected_even_at_the_same_size() {
        let sha = Sha1Hex::parse(ylmcl_storage::sha1_hex(b"good")).unwrap();
        assert!(verified_blob_bytes(&sha, b"good").is_ok());
        assert!(
            verified_blob_bytes(&sha, b"evil").is_err(),
            "same-size replacement after verification must fail"
        );
    }
}
