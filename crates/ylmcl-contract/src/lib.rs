//! The backend/frontend contract, version 1.
//!
//! This crate is the single place where install events become JSON, where IPC
//! errors get their codes, and where the four commands the shell may call are
//! named. The CLI and the future Tauri shell must both call this crate; neither
//! may hand-write a second serializer.
//!
//! Progress delivery is an EventCoalescer: a bounded queue that merges progress
//! on a 16-50 ms cadence and always keeps the terminal event. The Tauri shell
//! maps its output onto tauri::ipc::Channel, not emit; this crate deliberately
//! has no Tauri dependency so it stays testable and so the Tauri dependency
//! lives only in the shell crate.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use ylmcl_core::FileRole;
use ylmcl_download::DownloadError;
use ylmcl_orchestrator::{
    ConcurrencyDecision, InstallEvent, InstallState, OrchestratorError, SkipReason,
};

/// Bumped when a breaking command/event shape change lands.
pub const CONTRACT_VERSION: u32 = 1;

pub const MIN_COALESCE_MS: u64 = 16;
pub const MAX_COALESCE_MS: u64 = 50;

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

/// Whether an install event ends the stream by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKind {
    Terminal,
    NotTerminal,
}

/// Classify every install event explicitly.
///
/// The match is exhaustive on purpose: adding an InstallEvent variant breaks
/// this function until the table is updated, so a terminal event cannot be
/// forgotten. Only InstallEvent::Failed is terminal today. The CLI adds
/// done / cancelled after the install future resolves.
pub fn classify(event: &InstallEvent) -> TerminalKind {
    match event {
        InstallEvent::Failed { .. } => TerminalKind::Terminal,
        InstallEvent::StateChanged(_)
        | InstallEvent::Recovery(_)
        | InstallEvent::Planned { .. }
        | InstallEvent::SidecarResolved { .. }
        | InstallEvent::FileStarted { .. }
        | InstallEvent::FileStaged { .. }
        | InstallEvent::FileSkipped { .. }
        | InstallEvent::FileFailed { .. }
        | InstallEvent::FileSource { .. }
        | InstallEvent::RetryStarted { .. }
        | InstallEvent::RetrySkipped { .. }
        | InstallEvent::NativesExtracted { .. }
        | InstallEvent::Concurrency(_)
        | InstallEvent::Committed { .. } => TerminalKind::NotTerminal,
    }
}

/// Exactly one terminal line per process. The event writer, the main task, and
/// the panic hook all share one flag.
#[derive(Debug, Clone, Default)]
pub struct TerminalGate {
    emitted: Arc<AtomicBool>,
}

impl TerminalGate {
    pub fn from_observed(emitted: bool) -> Self {
        let gate = Self::default();
        gate.emitted.store(emitted, Ordering::SeqCst);
        gate
    }

    pub fn observe(&self, event: &InstallEvent) {
        if classify(event) == TerminalKind::Terminal {
            self.emitted.store(true, Ordering::SeqCst);
        }
    }

    pub fn emitted(&self) -> bool {
        self.emitted.load(Ordering::SeqCst)
    }

    /// Reserve the single terminal line. Returns false when another writer has
    /// already claimed it.
    pub fn claim(&self) -> bool {
        !self.emitted.swap(true, Ordering::SeqCst)
    }
}

pub fn state_name(state: InstallState) -> &'static str {
    match state {
        InstallState::Recovering => "recovering",
        InstallState::Planning => "planning",
        InstallState::TransactionOpen => "transaction_open",
        InstallState::ResolvingSidecars => "resolving_sidecars",
        InstallState::HydratingAssets => "hydrating_assets",
        InstallState::Downloading => "downloading",
        InstallState::Staging => "staging",
        InstallState::ExtractingNatives => "extracting_natives",
        InstallState::StagingMarker => "staging_marker",
        InstallState::Committing => "committing",
        InstallState::Succeeded => "succeeded",
        InstallState::Aborting => "aborting",
        InstallState::Aborted => "aborted",
        InstallState::Failed => "failed",
    }
}

pub fn role_name(role: FileRole) -> &'static str {
    match role {
        FileRole::ClientJar => "client",
        FileRole::Library => "library",
        FileRole::NativeArchive => "native",
        FileRole::AssetIndex => "asset_index",
        FileRole::AssetObject => "asset_object",
        FileRole::LoggingConfig => "logging",
    }
}

fn skip_reason_name(reason: SkipReason) -> &'static str {
    match reason {
        SkipReason::AlreadyValid => "already_valid",
        SkipReason::DuplicateTarget => "duplicate_target",
        SkipReason::DuplicateContent => "duplicate_content",
    }
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Limits measured on the JSON-escaped form, so a path full of CJK characters
/// or backslashes cannot blow past the IPC budget. A whole failure line stays
/// well under 4096 bytes: 640 (path) + 1024 (message) + the fixed keys.
const MAX_EVENT_PATH_JSON_BYTES: usize = 640;
const MAX_EVENT_MESSAGE_JSON_BYTES: usize = 1024;

fn truncate_for_json(text: &str, max_encoded_bytes: usize) -> String {
    let mut kept = String::new();
    for character in text.chars() {
        kept.push(character);
        let encoded = serde_json::to_string(&kept).map_or(kept.len(), |value| value.len());
        if encoded > max_encoded_bytes {
            kept.pop();
            break;
        }
    }
    if kept.len() < text.len() {
        kept.push('…');
    }
    kept
}

fn event_path(path: &Path) -> String {
    truncate_for_json(&path_string(path), MAX_EVENT_PATH_JSON_BYTES)
}

fn event_message(message: &str) -> String {
    truncate_for_json(message, MAX_EVENT_MESSAGE_JSON_BYTES)
}

pub fn concurrency_decision_to_json(decision: &ConcurrencyDecision) -> Value {
    json!({
        "event": "concurrency",
        "from": decision.from,
        "to": decision.to,
        "action": decision.action.name(),
        "reason": decision.reason,
        "throughput_bps": decision.throughput_bps,
        "retry_rate_ppm": decision.retry_rate_ppm,
        "local_share_ppm": decision.local_share_ppm,
        "window": {
            "downloads": decision.metrics.downloads,
            "bytes": decision.metrics.bytes,
            "attempts": decision.metrics.attempts,
            "retries": decision.metrics.retries,
            "failures": decision.metrics.failures,
            "local_ms": decision.metrics.local_nanos / 1_000_000,
            "download_ms": decision.metrics.download_nanos / 1_000_000,
            "elapsed_ms": decision.metrics.elapsed_nanos / 1_000_000,
        },
    })
}

/// The one terminal failure line for errors that are not install events (bad
/// arguments, a bad config file, a panic). Bounded like every other line.
pub fn failure_line(message: &str) -> Value {
    json!({"event": "failed", "message": event_message(message)})
}

/// The one and only install-event serializer. Paths become strings here; no
/// PathBuf, Instant, or Duration ever reaches the other side.
pub fn event_to_json(event: &InstallEvent, assets_dir: &Path) -> Value {
    match event {
        InstallEvent::StateChanged(state) => {
            json!({"event": "state", "state": state_name(*state)})
        }
        InstallEvent::Recovery(report) => json!({
            "event": "recovery",
            "cleaned": report.cleaned,
            "rolled_back": report.rolled_back,
            "skipped": report.skipped,
        }),
        InstallEvent::Planned {
            files,
            bytes,
            asset_objects,
        } => json!({
            "event": "planned",
            "files": files,
            "bytes": bytes,
            "asset_objects": asset_objects,
            "assets_dir": path_string(assets_dir),
        }),
        InstallEvent::SidecarResolved { url, sha1 } => json!({
            "event": "sidecar_resolved",
            "url": url,
            "sha1": sha1.to_string(),
        }),
        InstallEvent::FileStarted {
            id,
            role,
            target,
            total,
        } => json!({
            "event": "file_started",
            "id": id,
            "role": role_name(*role),
            "target": path_string(target),
            "total": total,
        }),
        InstallEvent::FileStaged { id, target } => json!({
            "event": "file_staged",
            "id": id,
            "target": path_string(target),
        }),
        InstallEvent::FileSkipped { id, target, reason } => json!({
            "event": "file_skipped",
            "id": id,
            "target": path_string(target),
            "reason": skip_reason_name(*reason),
        }),
        InstallEvent::NativesExtracted { archive, files } => json!({
            "event": "natives_extracted",
            "archive": archive.to_string(),
            "files": files,
        }),
        InstallEvent::Concurrency(decision) => concurrency_decision_to_json(decision),
        InstallEvent::Committed {
            transaction_id,
            marker,
        } => json!({
            "event": "committed",
            "transaction_id": transaction_id,
            "marker": path_string(marker),
        }),
        InstallEvent::FileFailed { target, message } => json!({
            "event": "file_failed",
            "target": event_path(target),
            "message": event_message(message),
        }),
        InstallEvent::FileSource {
            target,
            source_index,
            url,
            attempts,
        } => json!({
            "event": "file_source",
            "target": event_path(target),
            "source_index": source_index,
            "url": event_message(url),
            "attempts": attempts,
        }),
        InstallEvent::RetryStarted { files } => json!({
            "event": "retry_started",
            "files": files,
        }),
        InstallEvent::RetrySkipped { target, reason } => json!({
            "event": "retry_skipped",
            "target": event_path(target),
            "reason": event_message(reason),
        }),
        InstallEvent::Failed {
            message,
            failures,
            circuit_breaker,
        } => json!({
            "event": "failed",
            "message": event_message(message),
            "failures": failures,
            "circuit_breaker": circuit_breaker,
        }),
    }
}

// ---------------------------------------------------------------------------
// Bounded, coalesced progress delivery
// ---------------------------------------------------------------------------

/// Coalesces progress for one IPC channel.
///
/// * the interval is clamped to 16-50 ms;
/// * the queue is bounded, and the oldest intermediate event is dropped first;
/// * a terminal event is never dropped, even when the queue is full;
/// * push returns true when the caller should flush now.
#[derive(Debug)]
pub struct EventCoalescer {
    interval: Duration,
    capacity: usize,
    pending: Vec<InstallEvent>,
    last_flush: Option<Instant>,
    dropped: u64,
}

impl EventCoalescer {
    pub fn new(interval: Duration, capacity: usize) -> Self {
        let millis = interval
            .as_millis()
            .clamp(MIN_COALESCE_MS as u128, MAX_COALESCE_MS as u128) as u64;
        Self {
            interval: Duration::from_millis(millis),
            capacity: capacity.max(1),
            pending: Vec::new(),
            last_flush: None,
            dropped: 0,
        }
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    pub fn push(&mut self, event: InstallEvent, now: Instant) -> bool {
        let terminal = classify(&event) == TerminalKind::Terminal;
        if self.pending.len() >= self.capacity {
            self.pending.remove(0);
            self.dropped += 1;
        }
        self.pending.push(event);

        let due = terminal
            || self.pending.len() >= self.capacity
            || self
                .last_flush
                .is_none_or(|last| now.duration_since(last) >= self.interval);
        if due {
            self.last_flush = Some(now);
        }
        due
    }

    /// Take everything queued. The terminal event, when present, is last.
    pub fn take(&mut self) -> Vec<InstallEvent> {
        std::mem::take(&mut self.pending)
    }

    /// Force a flush at now.
    pub fn flush(&mut self, now: Instant) -> Vec<InstallEvent> {
        self.last_flush = Some(now);
        self.take()
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    InvalidArgument,
    NetworkFailed,
    SourceCooling,
    Cancelled,
    Committed,
    InstallFailed,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidArgument => "invalid_argument",
            Self::NetworkFailed => "network_failed",
            Self::SourceCooling => "source_cooling",
            Self::Cancelled => "cancelled",
            Self::Committed => "committed",
            Self::InstallFailed => "install_failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandError {
    pub code: ErrorCode,
    pub message: String,
}

impl CommandError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidArgument, message)
    }

    pub fn already_committed(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Committed, message)
    }

    pub fn to_json(&self) -> Value {
        json!({"code": self.code.as_str(), "message": self.message})
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for CommandError {}

impl From<OrchestratorError> for CommandError {
    fn from(error: OrchestratorError) -> Self {
        let code = match &error {
            OrchestratorError::Cancelled => ErrorCode::Cancelled,
            OrchestratorError::Download(download) => match download {
                DownloadError::AllSourcesCooling { .. } => ErrorCode::SourceCooling,
                DownloadError::Http { .. }
                | DownloadError::NetworkTimeout { .. }
                | DownloadError::Status { .. } => ErrorCode::NetworkFailed,
                _ => ErrorCode::InstallFailed,
            },
            OrchestratorError::Sidecar { .. } | OrchestratorError::AssetIndex { .. } => {
                ErrorCode::NetworkFailed
            }
            _ => ErrorCode::InstallFailed,
        };
        Self::new(code, error.to_string())
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// Data returned by the version-list command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionSummary {
    pub id: String,
    pub kind: String,
    pub released: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartInstallRequest {
    pub version: String,
    pub game_dir: PathBuf,
    pub source: Option<String>,
}

/// The minimal command surface: versions, start, cancel, status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    ListVersions,
    StartInstall(StartInstallRequest),
    Cancel { job_id: String },
    Status { job_id: String },
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Self::ListVersions => "list_versions",
            Self::StartInstall(_) => "start_install",
            Self::Cancel { .. } => "cancel",
            Self::Status { .. } => "status",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStatus {
    Running,
    Committed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Committed => "committed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

// ---------------------------------------------------------------------------
// Data directories
// ---------------------------------------------------------------------------

/// Portable data directory beside the executable.
pub const PORTABLE_DATA_DIR: &str = "data-rust";
/// Per-user data directory under %APPDATA%.
pub const SYSTEM_DATA_DIR: &str = "YLMCL-rust";
/// Game-local metadata stays inside the game directory.
pub const GAME_DATA_DIR: &str = ".ylmcl";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataDirChoice {
    Portable,
    System,
}

pub fn portable_data_dir(executable_dir: &Path) -> PathBuf {
    executable_dir.join(PORTABLE_DATA_DIR)
}

pub fn system_data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|base| base.join(SYSTEM_DATA_DIR))
}

pub fn data_dir(executable_dir: &Path, choice: DataDirChoice) -> Option<PathBuf> {
    match choice {
        DataDirChoice::Portable => Some(portable_data_dir(executable_dir)),
        DataDirChoice::System => system_data_dir(),
    }
}

/// Portable when a data-rust directory already exists beside the exe,
/// otherwise the per-user directory. A first portable run creates the latter
/// only if the caller explicitly asks for it.
pub fn select_data_dir(executable_dir: &Path) -> DataDirChoice {
    if portable_data_dir(executable_dir).is_dir() {
        DataDirChoice::Portable
    } else {
        DataDirChoice::System
    }
}

pub fn game_data_dir(game_dir: &Path) -> PathBuf {
    game_dir.join(GAME_DATA_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn failed(message: &str) -> InstallEvent {
        InstallEvent::Failed {
            message: message.to_string(),
            failures: 1,
            circuit_breaker: None,
        }
    }

    fn file_failed(target: &str) -> InstallEvent {
        InstallEvent::FileFailed {
            target: PathBuf::from(target),
            message: "nope".to_string(),
        }
    }

    #[test]
    fn the_contract_has_one_event_serializer_for_the_cli_and_the_shell() {
        let event = InstallEvent::FileStarted {
            id: 7,
            role: FileRole::Library,
            target: PathBuf::from("libraries/a.jar"),
            total: Some(10),
        };
        let value = event_to_json(&event, Path::new("assets"));
        assert_eq!(value["event"], "file_started");
        assert_eq!(value["id"], 7);
        assert_eq!(value["role"], "library");
        assert_eq!(value["target"], "libraries/a.jar");
    }

    #[test]
    fn a_failure_line_keeps_its_structured_fields_and_stays_small() {
        let event = InstallEvent::Failed {
            message: "文件失败".repeat(2000),
            failures: 109,
            circuit_breaker: Some("10 consecutive files failed".to_string()),
        };
        let line = serde_json::to_string(&event_to_json(&event, Path::new("assets"))).unwrap();
        assert!(line.len() < 4096, "{} bytes", line.len());
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["failures"], 109);
        assert_eq!(value["circuit_breaker"], "10 consecutive files failed");
    }

    #[test]
    fn a_non_event_failure_line_uses_the_same_bounded_shape() {
        let line = serde_json::to_string(&failure_line(&"bad argument ".repeat(500))).unwrap();
        assert!(line.len() < 4096, "{} bytes", line.len());
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["event"], "failed");
        assert!(value["message"].as_str().unwrap().ends_with('…'));
    }

    #[test]
    fn the_coalescer_clamps_the_interval_and_keeps_the_terminal_event() {
        let low = EventCoalescer::new(Duration::from_millis(1), 4);
        assert_eq!(low.interval(), Duration::from_millis(16));
        let mut high = EventCoalescer::new(Duration::from_millis(500), 4);
        assert_eq!(high.interval(), Duration::from_millis(50));

        let start = Instant::now();
        assert!(high.push(file_failed("a"), start));
        let batch = high.take();
        assert_eq!(batch.len(), 1);

        assert!(!high.push(file_failed("b"), start + Duration::from_millis(5)));
        assert!(!high.push(file_failed("c"), start + Duration::from_millis(10)));
        assert!(high.push(failed("done"), start + Duration::from_millis(11)));
        let batch = high.take();
        assert_eq!(batch.len(), 3);
        assert!(matches!(batch.last(), Some(InstallEvent::Failed { .. })));
    }

    #[test]
    fn a_full_queue_drops_the_oldest_intermediate_but_never_the_terminal() {
        let mut coalescer = EventCoalescer::new(Duration::from_millis(50), 2);
        let start = Instant::now();
        coalescer.push(file_failed("a"), start);
        coalescer.push(file_failed("b"), start);
        coalescer.push(file_failed("c"), start);
        assert!(coalescer.dropped() >= 1);
        coalescer.push(failed("terminal"), start);
        let batch = coalescer.take();
        assert_eq!(batch.len(), 2);
        assert!(matches!(batch.last(), Some(InstallEvent::Failed { .. })));
    }

    #[test]
    fn errors_have_distinct_codes_for_the_five_shell_outcomes() {
        let cancelled: CommandError = OrchestratorError::Cancelled.into();
        assert_eq!(cancelled.code, ErrorCode::Cancelled);

        let cooling: CommandError = OrchestratorError::Download(DownloadError::AllSourcesCooling {
            sources: vec!["https://example.test/a".to_string()],
            retry_after: None,
        })
        .into();
        assert_eq!(cooling.code, ErrorCode::SourceCooling);

        let network: CommandError = OrchestratorError::Download(DownloadError::NetworkTimeout {
            url: "https://example.test/a".to_string(),
            elapsed_ms: 10_000,
        })
        .into();
        assert_eq!(network.code, ErrorCode::NetworkFailed);

        let argument = CommandError::invalid_argument("bad version");
        assert_eq!(argument.code, ErrorCode::InvalidArgument);
        assert_eq!(argument.to_json()["code"], "invalid_argument");

        let committed = CommandError::already_committed("already committed");
        assert_eq!(committed.code, ErrorCode::Committed);
    }

    #[test]
    fn the_four_commands_are_named_and_versioned() {
        assert_eq!(CONTRACT_VERSION, 1);
        assert_eq!(Command::ListVersions.name(), "list_versions");
        assert_eq!(
            Command::StartInstall(StartInstallRequest {
                version: "1.8.9".to_string(),
                game_dir: PathBuf::from("game"),
                source: None,
            })
            .name(),
            "start_install"
        );
        assert_eq!(
            Command::Cancel {
                job_id: "j".to_string()
            }
            .name(),
            "cancel"
        );
        assert_eq!(
            Command::Status {
                job_id: "j".to_string()
            }
            .name(),
            "status"
        );
    }

    #[test]
    fn every_data_directory_carries_the_rust_suffix() {
        assert_eq!(PORTABLE_DATA_DIR, "data-rust");
        assert_eq!(SYSTEM_DATA_DIR, "YLMCL-rust");
        assert_eq!(
            portable_data_dir(Path::new("C:/launcher")),
            PathBuf::from("C:/launcher/data-rust")
        );
        assert_eq!(
            game_data_dir(Path::new("C:/game")),
            PathBuf::from("C:/game/.ylmcl")
        );
        if let Some(system) = system_data_dir() {
            assert!(system.ends_with(SYSTEM_DATA_DIR));
        }
    }

    #[test]
    fn an_existing_portable_directory_wins_the_choice() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/test-tmp/contract-data-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        assert_eq!(select_data_dir(&base), DataDirChoice::System);
        std::fs::create_dir_all(portable_data_dir(&base)).unwrap();
        assert_eq!(select_data_dir(&base), DataDirChoice::Portable);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
