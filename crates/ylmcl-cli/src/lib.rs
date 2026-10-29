use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub mod config;
pub mod update;
pub mod version;

pub use config::{ConcurrencyRequest, DEFAULT_LEVEL};
use std::time::Duration;
pub use update::{FetchFailure, UpdateError, UpdateManifest, UpdateOutcome, Version};
pub use version::{PRODUCT, VERSION};
pub use ylmcl_download::DownloadSourceMode;

use serde_json::{json, Value};
use ylmcl_core::FileRole;
use ylmcl_orchestrator::{
    ConcurrencyDecision, ConcurrencyReport, InstallEvent, InstallOutcome, InstallState, SkipReason,
};

pub const EXIT_OK: i32 = 0;
pub const EXIT_ARGS: i32 = 2;
pub const EXIT_INSTALL: i32 = 3;
pub const EXIT_CANCELLED: i32 = 130;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub version: String,
    pub game_dir: PathBuf,
    pub json: bool,
    pub assets_base: Option<String>,
    pub cache: Option<PathBuf>,
    pub lock_timeout: Duration,
    /// None means no flag was given; the config file (or the built-in fixed
    /// default of 128) decides. Some(Auto) is an explicit guardrail request.
    pub concurrency: Option<ConcurrencyRequest>,
    /// Explicit config file. None means the default beside the executable.
    pub config: Option<PathBuf>,
    /// None means no flag; the config file or the built-in auto decides.
    pub download_source: Option<DownloadSourceMode>,
    /// Print per-attempt download source lines to stderr. Off by default;
    /// this replaces the old YLMCL_TRACE_SOURCES environment variable.
    pub verbose: bool,
    pub help: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    Args(String),
    Install(String),
}

impl CliError {
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Args(_) => EXIT_ARGS,
            Self::Install(_) => EXIT_INSTALL,
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Args(message) => write!(f, "{message}"),
            Self::Install(message) => write!(f, "{message}"),
        }
    }
}

pub fn usage() -> &'static str {
    "ylmcl-cli install --version <VERSION> --game-dir <DIR> [--json] [--assets-base <URL>] [--cache <DIR>] [--lock-timeout <SECS>] [--concurrency <N|auto|low|balanced|fast|max>] [--config <FILE>] [--download-source <auto|official|bmclapi>] [--verbose]\n       ylmcl-cli --version"
}

fn take_value(args: &[String], index: usize, flag: &str) -> Result<String, CliError> {
    let Some(value) = args.get(index + 1) else {
        return Err(CliError::Args(format!("{flag} requires a value")));
    };
    if value.is_empty() {
        return Err(CliError::Args(format!("{flag} requires a value")));
    }
    Ok(value.clone())
}

pub fn parse_args(args: &[String]) -> Result<Args, CliError> {
    let mut version: Option<String> = None;
    let mut game_dir: Option<PathBuf> = None;
    let mut json_output = false;
    let mut assets_base = None;
    let mut cache = None;
    let mut lock_timeout = Duration::from_secs(30);
    let mut concurrency = None;
    let mut config = None;
    let mut download_source = None;
    let mut verbose = false;
    let mut help = false;
    let mut command = false;

    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "install" => {
                command = true;
                index += 1;
            }
            "--help" | "-h" => {
                help = true;
                index += 1;
            }
            "--json" => {
                json_output = true;
                index += 1;
            }
            "--version" => {
                version = Some(take_value(args, index, "--version")?);
                index += 2;
            }
            "--game-dir" => {
                game_dir = Some(PathBuf::from(take_value(args, index, "--game-dir")?));
                index += 2;
            }
            "--assets-base" => {
                assets_base = Some(take_value(args, index, "--assets-base")?);
                index += 2;
            }
            "--cache" => {
                cache = Some(PathBuf::from(take_value(args, index, "--cache")?));
                index += 2;
            }
            "--lock-timeout" => {
                let raw = take_value(args, index, "--lock-timeout")?;
                let seconds = raw.parse::<u64>().map_err(|_| {
                    CliError::Args(format!("--lock-timeout expects whole seconds, got {raw}"))
                })?;
                lock_timeout = Duration::from_secs(seconds);
                index += 2;
            }
            "--concurrency" => {
                concurrency = Some(config::parse_request(&take_value(
                    args,
                    index,
                    "--concurrency",
                )?)?);
                index += 2;
            }
            "--config" => {
                config = Some(PathBuf::from(take_value(args, index, "--config")?));
                index += 2;
            }
            "--download-source" => {
                let raw = take_value(args, index, "--download-source")?;
                download_source = Some(raw.parse::<DownloadSourceMode>().map_err(CliError::Args)?);
                index += 2;
            }
            "--verbose" => {
                verbose = true;
                index += 1;
            }
            other => return Err(CliError::Args(format!("unknown argument: {other}"))),
        }
    }

    if help {
        return Ok(Args {
            version: version.unwrap_or_default(),
            game_dir: game_dir.unwrap_or_default(),
            json: json_output,
            assets_base,
            cache,
            lock_timeout,
            concurrency,
            config,
            download_source,
            verbose,
            help,
        });
    }
    if !command {
        return Err(CliError::Args("expected the install command".to_string()));
    }
    let version = version.ok_or_else(|| CliError::Args("--version is required".to_string()))?;
    let game_dir = game_dir.ok_or_else(|| CliError::Args("--game-dir is required".to_string()))?;
    Ok(Args {
        version,
        game_dir,
        json: json_output,
        assets_base,
        cache,
        lock_timeout,
        concurrency,
        config,
        download_source,
        verbose,
        help,
    })
}

pub fn prepare_game_dir(path: &Path) -> Result<PathBuf, CliError> {
    std::fs::create_dir_all(path).map_err(|error| {
        CliError::Install(format!(
            "cannot create game directory {}: {error}",
            path.display()
        ))
    })?;
    Ok(std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

pub fn resolve_version_url(manifest: &Value, version: &str) -> Result<String, CliError> {
    let entries = manifest
        .get("versions")
        .and_then(Value::as_array)
        .ok_or_else(|| CliError::Install("version manifest has no versions array".to_string()))?;
    let entry = entries
        .iter()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some(version))
        .ok_or_else(|| CliError::Args(format!("version {version} is not in the manifest")))?;
    entry
        .get("url")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| CliError::Install(format!("version {version} has no url")))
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

pub fn human_state(state: InstallState) -> Option<&'static str> {
    match state {
        InstallState::Recovering => Some("Recovering"),
        InstallState::Staging => Some("Staging"),
        InstallState::HydratingAssets => Some("Applying assets"),
        InstallState::ExtractingNatives => Some("Applying natives"),
        InstallState::StagingMarker => Some("Applying marker"),
        InstallState::Committing => Some("Committing"),
        InstallState::Succeeded => Some("Committed"),
        InstallState::Failed => Some("Failed"),
        _ => None,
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

/// Keeps one NDJSON line small enough to hand to the future IPC. The limits
/// are measured on the JSON-escaped form, so a path full of CJK characters or
/// backslashes cannot blow past the budget. A whole failure line stays well
/// under 4096 bytes: 640 (path) + 1024 (message) + the fixed keys.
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

/// Whether an install event ends the NDJSON stream by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKind {
    Terminal,
    NotTerminal,
}

/// Classify every install event explicitly.
///
/// The match is exhaustive on purpose: adding an [`InstallEvent`] variant breaks
/// this function until the classification table is updated, so a future
/// terminal event cannot be forgotten. Today only [`InstallEvent::Failed`] is
/// terminal. The orchestrator does not emit an event for cancellation; the CLI
/// writes `cancelled` itself. If cancellation ever becomes an event, update
/// this table and the note above together.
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

/// Tracks whether a terminal NDJSON line (`failed`, `done`, or `cancelled`) has
/// already been written for this process.
///
/// The orchestrator emits [`InstallEvent::Failed`] for install failures, and
/// the CLI adds `done` / `cancelled` after the install future resolves. This
/// gate makes the three terminal lines mutually exclusive: exactly one of
/// `done`, `failed`, `cancelled` may be written per process.
#[derive(Debug, Clone, Default)]
pub struct TerminalGate {
    emitted: Arc<AtomicBool>,
}

impl TerminalGate {
    /// Rebuild the gate from an observer's state.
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

    /// Reserve the single terminal line. Cloneable: the event writer, the main
    /// task, and the panic hook all share one flag, so exactly one of `done`,
    /// `failed`, `cancelled`, or a panic `failed` can win.
    pub fn claim(&self) -> bool {
        !self.emitted.swap(true, Ordering::SeqCst)
    }
}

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
        "gc": outcome.gc.as_ref().map(|gc| json!({
            "deleted": gc.deleted.iter().map(|path| path_string(path)).collect::<Vec<_>>(),
            "bytes_freed": gc.bytes_freed,
            "kept": gc.kept,
        })),
    })
}

pub fn display_target(target: &Path, game_dir: &Path) -> String {
    target
        .strip_prefix(game_dir)
        .map(path_string)
        .unwrap_or_else(|_| path_string(target))
        .replace('\\', "/")
}

pub fn human_target(target: &Path, game_dir: &Path) -> String {
    display_target(target, game_dir)
}

pub fn format_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= MIB {
        format!("{:.1} MiB", value / MIB)
    } else if value >= KIB {
        format!("{:.1} KiB", value / KIB)
    } else {
        format!("{bytes} B")
    }
}
