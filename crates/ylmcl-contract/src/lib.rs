//! ARCH-BOUNDARY(contract): Rust serde is wire authority; protocol version and
//! engineering round are distinct. Keep one DTO/error vocabulary across CLI/Tauri.
//! No task/process/persistence owner here; update TS mirrors and compatibility tests
//! together when fields/enums change. See docs/INTERFACES.md.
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

use std::collections::VecDeque;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ylmcl_core::FileRole;
use ylmcl_download::DownloadError;
use ylmcl_orchestrator::{
    ConcurrencyDecision, ConcurrencyReport, InstallOutcome, OrchestratorError, SkipReason,
};

/// The install event and state types travel with the contract: a transport
/// (the CLI, a signal handler, a shell) may render or classify them without
/// depending on the orchestrator crate directly.
pub use ylmcl_orchestrator::{InstallEvent, InstallState};

mod acquisition;
mod appearance;
mod commands;
mod instances;
mod java;
pub use java::{
    InstanceJavaStatus, JavaCatalogRequest, JavaDeletePreview, JavaImageType, JavaInstallRequest,
    JavaInventory, JavaRelease, JavaRuntime,
};
mod mods;
mod settings;
mod tasks;
mod versions;
pub use tasks::{
    DownloadAttempt, DownloadRecipe, DownloadStage, DownloadStageState, DownloadTaskList,
    DownloadTaskSnapshot, DownloadTaskState, LocalPackDownloadRequest, OnlinePackDownloadRequest,
    PackDownloadResult, UrlDownloadRequest, UrlDownloadResult, UrlVerification,
};

/// M5-2A frozen acquisition wire shapes: categories/capabilities, query,
/// concrete files, targets, change preview, task references and failures.
pub use acquisition::{
    AcquisitionAvailability, AcquisitionCategory, AcquisitionError, AcquisitionFailureReason,
    AcquisitionTaskKind, AcquisitionTaskRef, CatalogSnapshot, CategoryAvailability,
    CategoryCapability, ChangePreview, ComponentCatalogEntry, ComponentCatalogRequest,
    ComponentVersionInfo, CreateAndInstallRequest, CreateAndInstallResponse, DependencyKind,
    DependencyReport, DependencyState, GameCatalogRequest, GameCatalogSnapshot, GameReleaseChannel,
    GameVersionEntry, InstallTarget, ModpackInstallRequest, PageInfo, PageRequest, PreviewStatus,
    ResourceChecksum, ResourceDependency, ResourceFile, ResourceFileRef, ResourceFilesRequest,
    ResourceFilesResponse, ResourceHandleRequest, ResourceInstallRequest, ResourceInstallResponse,
    ResourceInstallTarget, ResourceInstalledResponse, ResourceProject, ResourceQuery,
    ResourceQueryResult, ResourceReceipt, ResourceSetEnabledRequest, ResourceSource,
    CATALOG_COMPONENT_COMMAND, CATALOG_GAME_COMMAND, GAME_CATALOG_LIMIT_MAX,
    MODPACK_INSTALL_COMMAND, PAGE_LIMIT_DEFAULT, PAGE_LIMIT_MAX, RESOURCE_ENABLED_COMMAND,
    RESOURCE_FILES_COMMAND, RESOURCE_INSTALLED_COMMAND, RESOURCE_INSTALL_COMMAND,
    RESOURCE_REMOVE_COMMAND, RESOURCE_SEARCH_COMMAND, RESOURCE_WORLDS_COMMAND,
};
pub use appearance::{
    AppearanceSnapshot, AppearanceSource, AppearanceTarget, SkinModel, UpdateAppearanceRequest,
};
pub use commands::InstallFileGroup;
pub use commands::{
    check_peer_version, compatibility, AccountSummary, AccountTargetRequest, AccountsResponse,
    AuthAttemptSnapshot, AuthAttemptTargetRequest, AuthState, CancelResponse, Compatibility,
    ConcurrencyLimit, FailedFile, InstallActivity, InstallActivityFile, JavaCandidate, JobEventDto,
    JobOutcomeDto, JobProgress, JobStatusSnapshot, LaunchReport, LaunchRequest, LaunchState,
    ListVersionsResponse, LittleSkinLogin, LittleSkinProfile, SelectLittleSkinProfileRequest,
    SourceMode, StartAuthRequest, StartInstallRequest, StartInstallResponse,
    StartLittleSkinRequest, CONTRACT_VERSION_FIELD, MIN_CONTRACT_VERSION,
};
pub use instances::{
    CreateInstanceRequest, DownloadAction, ImportModpackRequest, ImportModpackResponse,
    InstanceComponent, InstanceIssue, InstanceJava, InstanceSource, InstanceSourceKind,
    InstanceSummary, LauncherStateDto, ListInstancesResponse, ListSessionsResponse,
    OfflineIdentity, PackImportUpdate, RenameInstanceRequest, SelectInstanceRequest,
    SessionEndReason, SessionReport, SessionState, SetInstanceIsolationRequest,
    SetInstanceLoaderRequest, SetLauncherIsolationRequest, UpdateInstanceConfigRequest,
    INSTANCE_SCHEMA_VERSION,
};
pub use mods::{
    CheckModUpdatesRequest, CheckModUpdatesResponse, ExportVersionLaunchScriptRequest,
    ExportVersionLaunchScriptResponse, ExportVersionZipRequest, ExportVersionZipResponse,
    InstallLocalModRequest, ListLocalModsRequest, ListLocalModsResponse, LocalModMetadata,
    LocalModRow, ModIssue, ModIssueCode, ModMetadataSource, ModUpdateApplyRequest,
    ModUpdateApplyResponse, ModUpdateCandidate, ModUpdateRow, ModUpdateState,
    RemoveLocalModRequest, RemoveLocalModResponse, SetLocalModEnabledRequest, EXPORT_ENTRY_LIMIT,
    EXPORT_MANIFEST_ENTRY, EXPORT_TOTAL_LIMIT_BYTES, MODS_APPLY_UPDATE_COMMAND,
    MODS_CHECK_UPDATES_COMMAND, MODS_INSTALL_FILE_COMMAND, MODS_LIST_COMMAND, MODS_REMOVE_COMMAND,
    MODS_SET_ENABLED_COMMAND, VERSION_EXPORT_LAUNCH_SCRIPT_COMMAND, VERSION_EXPORT_ZIP_COMMAND,
};
pub use settings::{
    AnnouncementPolicy, AuxiliarySettings, DisplaySettings, DownloadSettings, GameUpdatePrompts,
    LauncherSettings, LauncherUpdatePolicy, ModNameStyle, SetLauncherSettingsRequest,
    SourcePreference, SourceSettings, SpeedLimit,
};
pub use versions::{
    AddVersionRootRequest, CancelVersionScanRequest, CancelVersionScanResponse,
    DeleteLocalVersionRequest, DeleteLocalVersionResponse, GcSetting, GetVersionSettingsRequest,
    ListVersionPoolsResponse, LocalVersionDeletePreview, LocalVersionDeletePreviewRequest,
    LocalVersionEntry, MemorySetting, SetVersionSettingsRequest, StartVersionScanRequest,
    StartVersionScanResponse, VersionCategory, VersionCover, VersionCoverKind, VersionIssue,
    VersionIssueCode, VersionLogin, VersionMemoryPreview, VersionPoolIssue, VersionPoolKind,
    VersionPoolSnapshot, VersionPoolSummary, VersionScanBootstrapResponse, VersionScanScope,
    VersionScanState, VersionScanStatus, VersionSettingsOverrides, VersionSettingsResponse,
    DESCRIPTION_MAX, DISPLAY_NAME_MAX, MEMORY_MIN_MB, VERSION_DELETE_COMMAND,
    VERSION_DELETE_PREVIEW_COMMAND, VERSION_POOLS_COMMAND, VERSION_ROOT_ADD_COMMAND,
    VERSION_SCAN_BOOTSTRAP_COMMAND, VERSION_SCAN_CANCEL_COMMAND, VERSION_SCAN_START_COMMAND,
    VERSION_SCAN_STATUS_COMMAND, VERSION_SETTINGS_GET_COMMAND, VERSION_SETTINGS_SET_COMMAND,
    WINDOW_TITLE_MAX,
};
pub use ylmcl_core::IsolationPolicy;

/// Bumped when a breaking command/event shape change lands.
pub const CONTRACT_VERSION: u32 = 2;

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
        InstallEvent::CachePreparation { .. }
        | InstallEvent::StateChanged(_)
        | InstallEvent::Recovery(_)
        | InstallEvent::Planned { .. }
        | InstallEvent::FileGroupsPlanned(_)
        | InstallEvent::SidecarResolved { .. }
        | InstallEvent::FileStarted { .. }
        | InstallEvent::FileStaged { .. }
        | InstallEvent::FileSkipped { .. }
        | InstallEvent::FileFailed { .. }
        | InstallEvent::FileSource { .. }
        | InstallEvent::RetryStarted { .. }
        | InstallEvent::RetrySkipped { .. }
        | InstallEvent::NativesExtracted { .. }
        | InstallEvent::InstallerStep { .. }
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

/// How a job actually ended. Exactly one of these is recorded per job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalOutcome {
    /// The install committed. Written as the NDJSON `done` line.
    Done,
    /// Any ordinary failure: a failed install event, a bad argument or config,
    /// a failed download. Written as the `failed` line.
    Failed,
    /// The user cancelled; no `failed` line is written.
    Cancelled,
    /// A worker panicked. Written as an `internal error` `failed` line.
    Panicked,
    /// Nobody is listening any more (the event channel's receiver was dropped,
    /// or stdout broke). No line can be delivered, but the job still has one
    /// terminal state so the producer stops emitting and no later writer can
    /// fabricate a different ending.
    ConsumerClosed,
}

impl TerminalOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Panicked => "panicked",
            Self::ConsumerClosed => "consumer_closed",
        }
    }

    /// The NDJSON event name this outcome writes. A panicked install is still a
    /// failed install line; only the message differs.
    pub fn event_name(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Failed | Self::Panicked => "failed",
            Self::Cancelled => "cancelled",
            Self::ConsumerClosed => "consumer_closed",
        }
    }
}

/// The task-level terminal gate. One shared value decides which of the
/// competing ending paths (the resolved install, a cancellation, a worker
/// panic, the event writer, a closed consumer) writes the one terminal line.
/// Unlike [`TerminalGate`], which only answers "has anything been written",
/// this records which ending won, so tests can prove the winner and the
/// written line agree.
#[derive(Debug, Clone, Default)]
pub struct JobTerminal {
    outcome: Arc<Mutex<Option<TerminalOutcome>>>,
}

impl JobTerminal {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the terminal outcome if none is recorded yet. Exactly one caller
    /// wins; every later caller gets false and must not write a second line.
    pub fn claim(&self, outcome: TerminalOutcome) -> bool {
        let mut slot = self
            .outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.is_some() {
            return false;
        }
        *slot = Some(outcome);
        true
    }

    pub fn outcome(&self) -> Option<TerminalOutcome> {
        let slot = self
            .outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot
    }

    pub fn is_claimed(&self) -> bool {
        self.outcome().is_some()
    }

    /// Record that the consumer is gone. A closed consumer is itself terminal:
    /// once discovered, no other ending may claim the job.
    pub fn consumer_closed(&self) -> bool {
        self.claim(TerminalOutcome::ConsumerClosed)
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
        InstallEvent::CachePreparation {
            available,
            total,
            failed,
            settled,
        } => json!({
            "event": "cache_preparation", "available": available, "total": total, "failed": failed, "settled": settled,
        }),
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
        InstallEvent::FileGroupsPlanned(groups) => json!({
            "event": "file_groups_planned",
            "groups": groups.iter().map(|group| json!({
                "role": role_name(group.role),
                "total": group.total,
                "reusable": group.reusable,
            })).collect::<Vec<_>>(),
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
        InstallEvent::InstallerStep {
            index,
            total,
            tool,
            ran,
            outputs,
            output_truncated,
        } => json!({
            "event": "installer_step",
            "index": index,
            "total": total,
            "tool": event_message(tool),
            "ran": ran,
            "outputs": outputs,
            "output_truncated": output_truncated,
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
// Outcome and terminal-line serialization
// ---------------------------------------------------------------------------

/// The one serializer for a resolved install. The CLI's `done` payload and the
/// shell's success view both come from here; there is no second copy.
pub fn concurrency_report_to_json(report: &ConcurrencyReport) -> Value {
    json!({
        "initial": report.initial,
        "final_level": report.final_level,
        "note": report.note,
        "windows": report
            .windows
            .iter()
            .map(concurrency_decision_to_json)
            .collect::<Vec<_>>(),
    })
}

/// The one serializer for a resolved install outcome.
pub fn outcome_to_json(outcome: &InstallOutcome) -> Value {
    json!({
        "transaction_id": outcome.transaction_id,
        "marker": path_string(&outcome.marker),
        "recovery": {
            "cleaned": outcome.recovery.cleaned,
            "rolled_back": outcome.recovery.rolled_back,
            "skipped": outcome.recovery.skipped,
        },
        "files_installed": outcome.files_installed,
        "files_skipped": outcome.files_skipped,
        "skipped_by_reason": {
            "already_valid": outcome.skipped_by_reason.already_valid,
            "duplicate_target": outcome.skipped_by_reason.duplicate_target,
            "duplicate_content": outcome.skipped_by_reason.duplicate_content,
        },
        "bytes_downloaded": outcome.bytes_downloaded,
        "asset_objects": outcome.asset_objects,
        "concurrency": concurrency_report_to_json(&outcome.concurrency),
        "quarantined": outcome.quarantined.iter().map(|path| path_string(path)).collect::<Vec<_>>(),
        "quarantine_left_behind": outcome.quarantine_left_behind.iter().map(|path| path_string(path)).collect::<Vec<_>>(),
    })
}

/// The single successful terminal line. Success is a terminal outcome too: it
/// goes through the same gate as failures, so it can never be written twice.
/// One NDJSON object describing a launch. The state is either
/// "process_started" (the child exists, outcome unknown) or "exited".
pub fn launch_report_to_json(report: &LaunchReport) -> Value {
    let candidates: Vec<Value> = report
        .candidates
        .iter()
        .map(|candidate| {
            json!({
                "path": candidate.path,
                "source": candidate.source,
                "major": candidate.major,
                "note": candidate.note,
            })
        })
        .collect();
    let mut value = json!({
        "state": report.state.as_str(),
        "version": report.version,
        "game_dir": report.game_dir,
        "java": report.java,
        "java_major": report.java_major,
        "java_source": report.java_source,
        "main_class": report.main_class,
        "classpath_entries": report.classpath_entries,
        "pid": report.pid,
        "exit_code": report.exit_code,
        "timed_out": report.timed_out,
        "elapsed_ms": report.elapsed_ms,
        "candidates": candidates,
    });
    if let Some(session_id) = report.session_id.as_deref() {
        value["session_id"] = Value::String(session_id.to_string());
    }
    if let Some(instance_id) = report.instance_id.as_deref() {
        value["instance_id"] = Value::String(instance_id.to_string());
    }
    if let Some(log_path) = report.log_path.as_deref() {
        value["log_path"] = Value::String(log_path.to_string_lossy().into_owned());
    }
    value
}

pub fn done_line(outcome: &InstallOutcome) -> Value {
    json!({"event": "done", "outcome": outcome_to_json(outcome)})
}

/// The single cancelled terminal line; cancellation is not a failure.
pub fn cancelled_line() -> Value {
    json!({"event": "cancelled"})
}

// ---------------------------------------------------------------------------
// Bounded, coalesced progress delivery
// ---------------------------------------------------------------------------

/// The delivery rule an event follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventClass {
    /// Ends the stream; it must never be dropped.
    Terminal,
    /// Intermediate per-file progress; only the latest value matters, so an
    /// older one may be coalesced away under pressure.
    Progress,
    /// State the shell must not miss, but may receive a beat late. It is
    /// neither merged away nor allowed to crowd out a terminal event.
    Control,
}

/// Classify every install event's delivery rule explicitly, mirroring the
/// exhaustive table in [`classify`]. Only `Failed` is a terminal event; the
/// CLI adds done / cancelled after the install future resolves.
pub fn event_class(event: &InstallEvent) -> EventClass {
    match event {
        InstallEvent::Failed { .. } => EventClass::Terminal,
        InstallEvent::CachePreparation { .. } => EventClass::Progress,
        InstallEvent::FileStarted { .. }
        | InstallEvent::FileStaged { .. }
        | InstallEvent::FileSkipped { .. }
        | InstallEvent::FileFailed { .. }
        | InstallEvent::FileSource { .. }
        | InstallEvent::RetryStarted { .. }
        | InstallEvent::RetrySkipped { .. }
        | InstallEvent::NativesExtracted { .. } => EventClass::Progress,
        InstallEvent::StateChanged(_)
        | InstallEvent::Recovery(_)
        | InstallEvent::Planned { .. }
        | InstallEvent::FileGroupsPlanned(_)
        | InstallEvent::SidecarResolved { .. }
        | InstallEvent::InstallerStep { .. }
        | InstallEvent::Concurrency(_)
        | InstallEvent::Committed { .. } => EventClass::Control,
    }
}

/// What [`EventCoalescer::try_push`] did with one event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushOutcome {
    /// Accepted; flush now.
    Flush,
    /// Accepted; still waiting for the next cadence tick.
    Buffered,
    /// This intermediate progress was dropped because the buffer is full of
    /// control events. Losing a progress event is fine; losing state is not.
    Dropped,
    /// A control event was rejected because the buffer is full of control
    /// events. It was not accepted: the caller must flush and retry it.
    Backpressure,
    /// The consumer is gone or the terminal event was already accepted. The
    /// event was not accepted; nothing may be delivered for this job any more.
    Closed,
}

impl PushOutcome {
    /// Whether the event entered the buffer.
    pub fn accepted(self) -> bool {
        matches!(self, Self::Flush | Self::Buffered)
    }

    /// Whether the caller should flush now. Backpressure means "flush and
    /// retry", so it flushes too.
    pub fn should_flush(self) -> bool {
        matches!(self, Self::Flush | Self::Backpressure)
    }
}

/// Coalesces progress for one IPC channel.
///
/// * the interval is clamped to 16-50 ms;
/// * the queue is bounded. Under pressure only *intermediate progress* is
///   coalesced away (the newest value wins); control events are never merged
///   away, and when no progress is left to drop the coalescer reports
///   backpressure instead of silently discarding state;
/// * the terminal event is kept in a reserved slot and is never dropped: it
///   displaces the oldest progress, or, if the buffer holds only control
///   events, the oldest control event;
/// * after the terminal event, and after [`EventCoalescer::disconnect`], every
///   push is rejected as [`PushOutcome::Closed`]; no business event from the
///   same job is accepted after the stream has ended;
/// * [`EventCoalescer::push`] returns true when the caller should flush now,
///   for callers that only need the boolean.
#[derive(Debug)]
pub struct EventCoalescer {
    interval: Duration,
    capacity: usize,
    pending: VecDeque<InstallEvent>,
    /// The terminal event has its own slot so a full queue can never drop it.
    terminal: Option<InstallEvent>,
    last_flush: Option<Instant>,
    dropped: u64,
    terminal_seen: bool,
    disconnected: bool,
}

impl EventCoalescer {
    pub fn new(interval: Duration, capacity: usize) -> Self {
        let millis = interval
            .as_millis()
            .clamp(MIN_COALESCE_MS as u128, MAX_COALESCE_MS as u128) as u64;
        Self {
            interval: Duration::from_millis(millis),
            capacity: capacity.max(1),
            pending: VecDeque::new(),
            terminal: None,
            last_flush: None,
            dropped: 0,
            terminal_seen: false,
            disconnected: false,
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

    /// Queued events, including a buffered terminal event.
    pub fn pending(&self) -> usize {
        self.pending.len() + usize::from(self.terminal.is_some())
    }

    pub fn terminal_seen(&self) -> bool {
        self.terminal_seen
    }

    pub fn is_disconnected(&self) -> bool {
        self.disconnected
    }

    /// The boolean-only form of [`Self::try_push`]: true when the caller should
    /// flush now.
    pub fn push(&mut self, event: InstallEvent, now: Instant) -> bool {
        self.try_push(event, now).should_flush()
    }

    /// Offer one event to the coalescer and report exactly what happened.
    pub fn try_push(&mut self, event: InstallEvent, now: Instant) -> PushOutcome {
        if self.disconnected || self.terminal_seen {
            return PushOutcome::Closed;
        }
        let class = event_class(&event);
        match class {
            EventClass::Terminal => {
                self.admit_terminal(event);
                self.terminal_seen = true;
                self.last_flush = Some(now);
                PushOutcome::Flush
            }
            EventClass::Progress => {
                if self.is_full() {
                    // Coalesce: drop the oldest progress, keep the newest.
                    if let Some(index) = self
                        .pending
                        .iter()
                        .position(|queued| event_class(queued) == EventClass::Progress)
                    {
                        self.pending.remove(index);
                        self.dropped += 1;
                    } else {
                        // The buffer holds only control events; dropping one to
                        // admit progress would lose state. Drop the progress.
                        self.dropped += 1;
                        return PushOutcome::Dropped;
                    }
                }
                self.pending.push_back(event);
                self.after_accept(now)
            }
            EventClass::Control => {
                if self.is_full() {
                    // State may be delivered a beat late, but it must not be
                    // merged away. Drop progress to make room, or backpressure.
                    if let Some(index) = self
                        .pending
                        .iter()
                        .position(|queued| event_class(queued) == EventClass::Progress)
                    {
                        self.pending.remove(index);
                        self.dropped += 1;
                    } else {
                        return PushOutcome::Backpressure;
                    }
                }
                self.pending.push_back(event);
                self.after_accept(now)
            }
        }
    }

    /// Take everything queued. The terminal event, when present, is last.
    pub fn take(&mut self) -> Vec<InstallEvent> {
        let mut batch: Vec<InstallEvent> = self.pending.drain(..).collect();
        if let Some(terminal) = self.terminal.take() {
            batch.push(terminal);
        }
        batch
    }

    /// Force a flush at now.
    pub fn flush(&mut self, now: Instant) -> Vec<InstallEvent> {
        self.last_flush = Some(now);
        self.take()
    }

    /// The consumer is gone (the channel receiver was dropped, the window
    /// closed). Release the buffer and reject every later push: a closed
    /// consumer must never let the producer accumulate events without bound.
    pub fn disconnect(&mut self) {
        self.disconnected = true;
        let released = (self.pending.len() + usize::from(self.terminal.is_some())) as u64;
        self.dropped = self.dropped.saturating_add(released);
        self.pending.clear();
        self.terminal = None;
    }

    fn is_full(&self) -> bool {
        self.pending.len() >= self.capacity
    }

    fn after_accept(&mut self, now: Instant) -> PushOutcome {
        if self.is_full()
            || self.last_flush.is_none_or(|last| {
                now.checked_duration_since(last)
                    .is_some_and(|elapsed| elapsed >= self.interval)
            })
        {
            self.last_flush = Some(now);
            PushOutcome::Flush
        } else {
            PushOutcome::Buffered
        }
    }

    /// Reserve room for the terminal event. It may displace the oldest
    /// progress; if the buffer holds only control events it displaces the
    /// oldest control event rather than be dropped.
    fn admit_terminal(&mut self, terminal: InstallEvent) {
        if self.is_full() {
            if let Some(index) = self
                .pending
                .iter()
                .position(|queued| event_class(queued) == EventClass::Progress)
            {
                self.pending.remove(index);
            } else {
                self.pending.pop_front();
            }
            self.dropped += 1;
        }
        self.terminal = Some(terminal);
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    JavaNotFound,
    InvalidArgument,
    NetworkFailed,
    SourceCooling,
    LinkRequiresAction,
    Cancelled,
    Committed,
    InstallFailed,
    /// A local authorization operation failed before a service result was available.
    AuthFailed,
    /// No Microsoft application registration is configured for this build.
    AuthNotConfigured,
    /// The user refused the Microsoft consent page, or the service rejected the
    /// account outright. A new attempt is required; nothing is retried silently.
    AuthRejected,
    /// The stored credential is no longer usable (revoked, expired, or invalid
    /// grant). The account must be authorized again; its entry stays visible.
    NeedsReauth,
    /// The device-code attempt ran out of time before the user finished.
    AuthExpired,
    /// Xbox Live / XSTS refused the account (no profile, family or age gate).
    XboxRestricted,
    /// Minecraft Services confirms no Java Edition profile or play entitlement.
    NoEntitlement,
    /// The protected credential store refused to read or write the secret.
    CredentialStorageFailed,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::JavaNotFound => "java_not_found",
            Self::InvalidArgument => "invalid_argument",
            Self::NetworkFailed => "network_failed",
            Self::SourceCooling => "source_cooling",
            Self::LinkRequiresAction => "link_requires_action",
            Self::Cancelled => "cancelled",
            Self::Committed => "committed",
            Self::InstallFailed => "install_failed",
            Self::AuthFailed => "auth_failed",
            Self::AuthNotConfigured => "auth_not_configured",
            Self::AuthRejected => "auth_rejected",
            Self::NeedsReauth => "needs_reauth",
            Self::AuthExpired => "auth_expired",
            Self::XboxRestricted => "xbox_restricted",
            Self::NoEntitlement => "no_entitlement",
            Self::CredentialStorageFailed => "credential_storage_failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionSummary {
    pub id: String,
    pub kind: String,
    pub released: String,
}

/// The minimal command surface: versions, start, cancel, status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    ListVersions,
    StartInstall(StartInstallRequest),
    Cancel { job_id: String },
    Status { job_id: String },
    Launch(LaunchRequest),
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Self::ListVersions => "list_versions",
            Self::StartInstall(_) => "start_install",
            Self::Cancel { .. } => "cancel",
            Self::Status { .. } => "status",
            Self::Launch(_) => "launch",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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

    fn state_changed(state: InstallState) -> InstallEvent {
        InstallEvent::StateChanged(state)
    }

    fn sample_outcome() -> InstallOutcome {
        InstallOutcome {
            transaction_id: "tx-1".to_string(),
            marker: PathBuf::from("game/.ylmcl/tx-1.json"),
            recovery: Default::default(),
            files_installed: 2,
            files_skipped: 1,
            skipped_by_reason: Default::default(),
            bytes_downloaded: 10,
            asset_objects: 0,
            concurrency: ConcurrencyReport::fixed(1, "test"),
            quarantined: Vec::new(),
            quarantine_left_behind: Vec::new(),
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
        assert_eq!(CONTRACT_VERSION, 2);
        assert_eq!(Command::ListVersions.name(), "list_versions");
        assert_eq!(
            Command::StartInstall(StartInstallRequest::new("1.8.9", "game")).name(),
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

    #[test]
    fn the_done_line_is_the_shared_outcome_serializer() {
        let done = done_line(&sample_outcome());
        assert_eq!(done["event"], "done");
        assert_eq!(done["outcome"]["transaction_id"], "tx-1");
        assert_eq!(done["outcome"]["files_installed"], 2);
        assert_eq!(done["outcome"]["concurrency"]["initial"], 1);
        assert!(done["outcome"].get("gc").is_none());
        assert_eq!(cancelled_line()["event"], "cancelled");
    }

    #[test]
    fn terminal_outcome_names_map_to_the_ndjson_events() {
        assert_eq!(TerminalOutcome::Done.event_name(), "done");
        assert_eq!(TerminalOutcome::Failed.event_name(), "failed");
        assert_eq!(TerminalOutcome::Panicked.event_name(), "failed");
        assert_eq!(TerminalOutcome::Cancelled.event_name(), "cancelled");
        assert_eq!(TerminalOutcome::Done.as_str(), "done");
    }

    #[test]
    fn a_failure_and_a_panic_race_to_exactly_one_terminal() {
        for _ in 0..32 {
            let gate = JobTerminal::new();
            let barrier = Arc::new(std::sync::Barrier::new(3));
            let mut handles = Vec::new();
            for outcome in [TerminalOutcome::Failed, TerminalOutcome::Panicked] {
                let gate = gate.clone();
                let barrier = Arc::clone(&barrier);
                handles.push(std::thread::spawn(move || {
                    barrier.wait();
                    gate.claim(outcome)
                }));
            }
            barrier.wait();
            let winners: Vec<bool> = handles
                .into_iter()
                .map(|handle| handle.join().expect("worker joins"))
                .collect();
            assert_eq!(winners.iter().filter(|won| **won).count(), 1);
            assert!(gate.outcome().is_some());
            assert!(gate.is_claimed());
        }
    }

    #[test]
    fn a_cancellation_beats_a_later_failure() {
        let gate = JobTerminal::new();
        assert!(gate.claim(TerminalOutcome::Cancelled));
        assert!(!gate.claim(TerminalOutcome::Failed));
        assert!(!gate.claim(TerminalOutcome::Panicked));
        assert_eq!(gate.outcome(), Some(TerminalOutcome::Cancelled));
    }

    #[test]
    fn a_duplicate_done_writes_exactly_one_line() {
        let gate = JobTerminal::new();
        let mut lines = Vec::new();
        if gate.claim(TerminalOutcome::Done) {
            lines.push(done_line(&sample_outcome()));
        }
        if gate.claim(TerminalOutcome::Done) {
            lines.push(done_line(&sample_outcome()));
        }
        assert_eq!(lines.len(), 1);
        assert_eq!(gate.outcome(), Some(TerminalOutcome::Done));
    }

    #[test]
    fn a_closed_consumer_is_itself_terminal() {
        let gate = JobTerminal::new();
        assert!(gate.consumer_closed());
        assert!(!gate.claim(TerminalOutcome::Failed));
        assert!(!gate.claim(TerminalOutcome::Done));
        assert_eq!(gate.outcome(), Some(TerminalOutcome::ConsumerClosed));
    }

    #[test]
    fn capacity_one_still_keeps_the_terminal_event() {
        let mut coalescer = EventCoalescer::new(Duration::from_millis(50), 1);
        let start = Instant::now();
        assert!(coalescer.push(file_failed("a"), start));
        assert!(coalescer.push(file_failed("b"), start));
        assert!(coalescer.push(failed("terminal"), start));

        let batch = coalescer.take();
        assert_eq!(batch.len(), 1);
        assert!(matches!(batch.last(), Some(InstallEvent::Failed { .. })));
        assert!(coalescer.dropped() >= 2);
        assert!(coalescer.terminal_seen());
        assert_eq!(coalescer.pending(), 0);
    }

    #[test]
    fn a_full_buffer_of_control_events_backpressures_and_drops_progress() {
        let mut coalescer = EventCoalescer::new(Duration::from_millis(16), 1);
        let start = Instant::now();
        assert_eq!(
            coalescer.try_push(state_changed(InstallState::Planning), start),
            PushOutcome::Flush
        );
        assert_eq!(
            coalescer.try_push(state_changed(InstallState::Downloading), start),
            PushOutcome::Backpressure
        );
        assert_eq!(
            coalescer.try_push(file_failed("a"), start),
            PushOutcome::Dropped
        );
        assert_eq!(coalescer.pending(), 1);

        // A backpressured control event is not lost: after draining, the same
        // event is accepted. With capacity one, accepting it fills the buffer
        // again, so the answer is Flush rather than Buffered.
        assert_eq!(coalescer.take().len(), 1);
        assert_eq!(
            coalescer.try_push(state_changed(InstallState::Downloading), start),
            PushOutcome::Flush
        );
        assert_eq!(coalescer.take().len(), 1);
    }

    #[test]
    fn a_launch_report_never_claims_the_game_reached_its_menu() {
        let report = LaunchReport {
            version: "1.8.9".to_string(),
            game_dir: std::path::PathBuf::from("C:/game"),
            java: std::path::PathBuf::from("C:/jdk/bin/java.exe"),
            java_major: 8,
            java_source: "explicit --java".to_string(),
            main_class: "net.minecraft.client.main.Main".to_string(),
            classpath_entries: 3,
            pid: 99,
            state: LaunchState::ProcessStarted,
            exit_code: None,
            timed_out: false,
            elapsed_ms: 5,
            candidates: Vec::new(),
            session_id: Some("s-1".to_string()),
            instance_id: Some("i-1".to_string()),
            log_path: Some(std::path::PathBuf::from("C:/data/logs/s-1.log")),
        };
        let value = launch_report_to_json(&report);
        assert_eq!(value["session_id"], "s-1");
        assert_eq!(value["instance_id"], "i-1");
        assert_eq!(value["log_path"], "C:/data/logs/s-1.log");
        assert_eq!(value["state"], "process_started");
        assert_eq!(value["exit_code"], Value::Null);

        let exited = LaunchReport {
            state: LaunchState::Exited,
            exit_code: Some(0),
            ..report.clone()
        };
        assert_eq!(launch_report_to_json(&exited)["state"], "exited");
        for state in [report.state, exited.state] {
            let name = state.as_str();
            assert!(
                name == "process_started" || name == "exited",
                "an unobserved state must not be invented: {name}"
            );
        }
    }

    #[test]
    fn a_slow_consumer_keeps_the_terminal_event_within_capacity() {
        let mut coalescer = EventCoalescer::new(Duration::from_millis(50), 4);
        let start = Instant::now();
        for index in 0..40 {
            coalescer.push(file_failed(&format!("f{index}")), start);
        }
        assert_eq!(coalescer.pending(), 4);
        assert!(coalescer.push(failed("terminal"), start));
        // The terminal event gets its own slot but the buffered total still
        // never exceeds capacity.
        assert_eq!(coalescer.pending(), 4);
        let batch = coalescer.take();
        assert_eq!(batch.len(), 4);
        assert!(matches!(batch.last(), Some(InstallEvent::Failed { .. })));
        assert!(coalescer.dropped() >= 36);
        assert_eq!(coalescer.pending(), 0);
    }

    #[test]
    fn a_terminal_event_displaces_a_control_event_rather_than_being_dropped() {
        let mut coalescer = EventCoalescer::new(Duration::from_millis(16), 2);
        let start = Instant::now();
        coalescer.push(state_changed(InstallState::Planning), start);
        coalescer.push(state_changed(InstallState::Downloading), start);
        assert!(coalescer.push(failed("terminal"), start));
        let batch = coalescer.take();
        assert_eq!(batch.len(), 2);
        assert!(matches!(batch.last(), Some(InstallEvent::Failed { .. })));
    }

    #[test]
    fn a_closed_consumer_releases_the_buffer_and_rejects_later_events() {
        let mut coalescer = EventCoalescer::new(Duration::from_millis(16), 2);
        let start = Instant::now();
        coalescer.push(file_failed("a"), start);
        coalescer.disconnect();
        assert!(coalescer.is_disconnected());
        assert_eq!(coalescer.pending(), 0);
        assert!(coalescer.take().is_empty());
        assert_eq!(
            coalescer.try_push(failed("terminal"), start),
            PushOutcome::Closed
        );
        assert_eq!(
            coalescer.try_push(file_failed("b"), start),
            PushOutcome::Closed
        );
    }

    #[test]
    fn no_business_event_is_accepted_after_the_terminal_event() {
        let mut coalescer = EventCoalescer::new(Duration::from_millis(16), 4);
        let start = Instant::now();
        assert!(coalescer.push(file_failed("a"), start));
        assert!(coalescer.push(failed("terminal"), start));
        assert_eq!(
            coalescer.try_push(state_changed(InstallState::Succeeded), start),
            PushOutcome::Closed
        );
        assert_eq!(
            coalescer.try_push(file_failed("b"), start),
            PushOutcome::Closed
        );
        assert_eq!(coalescer.take().len(), 2);
    }
}
