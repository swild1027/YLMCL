//! Owned runtime sessions and the install/run exclusion around one instance.
//!
//! A session outlives the call that started it: the child process, a durable
//! record and a log file belong to one session id. The record names the
//! instance, the launcher process that owned it, the game pid, the lifecycle
//! state and the exit facts. After a restart the record is still readable; the
//! launcher reports `lost` instead of pretending it still owns the process.
//!
//! Exclusion is both in-process and on disk: a coordination map rejects a
//! second owner inside this process, and a kernel file lease rejects another
//! launcher process. A previous session whose process may still be
//! running also blocks new work on the same instance.

use crate::unix_ms as now_unix_ms;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::process::Child;

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use ylmcl_contract::{
    CommandError, ErrorCode, InstanceIssue, LaunchReport, LaunchRequest, LaunchState,
    ListSessionsResponse, SessionEndReason, SessionReport, SessionState,
};
use ylmcl_storage::{write_atomic_blocking, FileLease};

use crate::auth_service::LaunchIdentity;
use crate::instances::{self, LoadedInstance};
use crate::launch::{self, LaunchSpec};
use crate::launch_settings;
use crate::session_log::SessionLog;
use crate::AppConfig;

mod handoff;
pub use handoff::{DesktopSessionControl, SessionExit};

pub(crate) struct DesktopStart {
    pub control: DesktopSessionControl,
    pub before_spawn: Option<crate::BeforeGameSpawn>,
}

impl From<DesktopSessionControl> for DesktopStart {
    fn from(control: DesktopSessionControl) -> Self {
        Self {
            control,
            before_spawn: None,
        }
    }
}

const SESSION_SCHEMA_VERSION: u32 = 1;
const SESSION_FILE_SUFFIX: &str = ".json";

mod activity;
pub use activity::SessionActivity;

static SESSION_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProcessObservation {
    Alive,
    Exited,
    Unknown,
}

/// Where one instance's runtime records and lock live.
#[derive(Debug, Clone)]
pub(crate) struct SessionScope {
    /// Stable key used by the in-process coordination map.
    pub(crate) key: String,
    pub(crate) instance_id: Option<String>,
    /// The single `<game>/.ylmcl` runtime directory for every entry point.
    pub(crate) root: PathBuf,
    pub(crate) sessions_dir: PathBuf,
    pub(crate) logs_dir: PathBuf,
    /// The one lock file for the writable game tree. Both the instance and the
    /// legacy entry point resolve the same game directory to this path.
    pub(crate) lock_path: PathBuf,
}

impl SessionScope {
    pub(crate) fn for_instance(instance: &LoadedInstance) -> Self {
        Self::new(Some(instance.id().to_string()), instance.game_dir())
    }

    /// A local registration's settings belong to the launcher data tree.
    pub(crate) fn for_instance_metadata(instance: &LoadedInstance) -> Self {
        if instance.is_local() {
            Self::for_local_metadata(instance.data_dir(), instance.id())
        } else {
            Self::for_instance(instance)
        }
    }

    pub(crate) fn for_local_metadata(data_dir: &Path, id: &str) -> Self {
        Self::new(
            Some(id.to_string()),
            data_dir.join(".ylmcl-instance-locks").join(id),
        )
    }

    pub(crate) fn for_game_dir(game_dir: &Path) -> Self {
        Self::new(None, game_dir.to_path_buf())
    }

    fn new(instance_id: Option<String>, game_dir: PathBuf) -> Self {
        let game_dir = std::fs::canonicalize(&game_dir)
            .unwrap_or_else(|_| std::path::absolute(&game_dir).unwrap_or(game_dir));
        // Both entry points must land on one key for the same game directory:
        // `instance launch` and a legacy `launch --game-dir <instance>/game`
        // are the same writable tree and must never overlap.
        let key = format!("game:{}", normalized_game_key(&game_dir));
        // One durable ledger for every entry point addressing this game tree.
        let root = game_dir.join(".ylmcl");
        let sessions_dir = root.join("runtime").join("sessions");
        let logs_dir = root.join("logs");
        let lock_path = game_dir.join(".ylmcl-runtime.lock");
        Self {
            key,
            instance_id,
            root,
            sessions_dir,
            logs_dir,
            lock_path,
        }
    }

    fn label(&self) -> String {
        self.instance_id
            .clone()
            .unwrap_or_else(|| self.root.display().to_string())
    }
}

/// A stable identity for one writable game tree. Windows paths are
/// case-insensitive and both entry points may spell the same directory with
/// different separators, so the key is canonicalized when possible, lexically
/// cleaned otherwise, and lowercased on Windows.
fn normalized_game_key(game_dir: &Path) -> String {
    let absolute = std::path::absolute(game_dir).unwrap_or_else(|_| game_dir.to_path_buf());
    let canonical = std::fs::canonicalize(&absolute).unwrap_or(absolute);
    let mut normalized = PathBuf::new();
    for component in canonical.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    let text = normalized.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        text.to_ascii_lowercase()
    } else {
        text
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BusyOwner {
    Install(String),
    Session(String),
    Config(String),
}

impl BusyOwner {
    fn describe(&self) -> String {
        match self {
            Self::Install(job_id) => format!("install job {job_id}"),
            Self::Session(session_id) => format!("session {session_id}"),
            Self::Config(operation) => format!("configuration update {operation}"),
        }
    }
}

struct BusyEntry {
    owner: BusyOwner,
    _lock: FileLease,
}

#[derive(Default)]
pub(crate) struct Coordination {
    busy: HashMap<String, BusyEntry>,
}

pub(crate) type SharedCoordination = Arc<Mutex<Coordination>>;

pub(crate) fn new_coordination() -> SharedCoordination {
    Arc::new(Mutex::new(Coordination::default()))
}

fn conflict(scope: &SessionScope, busy: &BusyOwner) -> CommandError {
    CommandError::new(
        ErrorCode::InvalidArgument,
        format!(
            "instance scope {} is busy with {}; installs and runs on one instance cannot overlap",
            scope.label(),
            busy.describe()
        ),
    )
}

fn acquire_scope(
    coordination: &SharedCoordination,
    scope: &SessionScope,
    owner: BusyOwner,
) -> Result<(), CommandError> {
    let mut state = coordination.lock().expect("coordination lock");
    if let Some(entry) = state.busy.get(&scope.key) {
        return Err(conflict(scope, &entry.owner));
    }
    let lock = acquire_scope_lease(scope)?;
    state
        .busy
        .insert(scope.key.clone(), BusyEntry { owner, _lock: lock });
    Ok(())
}

/// Release only when the caller is still the recorded owner. A stale session
/// monitor cannot release a newer install or session.
fn release_scope(coordination: &SharedCoordination, scope: &SessionScope, expected: &BusyOwner) {
    let mut state = coordination.lock().expect("coordination lock");
    let matches = state
        .busy
        .get(&scope.key)
        .map(|entry| &entry.owner == expected)
        .unwrap_or(false);
    if matches {
        state.busy.remove(&scope.key);
    }
}

/// Lexical ownership for metadata operations. A lock alone does not prove
/// the game process died when its launcher lost ownership.
pub(crate) struct ScopeGuard {
    coordination: SharedCoordination,
    scope: SessionScope,
    owner: BusyOwner,
}

impl ScopeGuard {
    pub(crate) fn acquire(
        coordination: &SharedCoordination,
        scope: SessionScope,
        owner: BusyOwner,
    ) -> Result<Self, CommandError> {
        acquire_scope(coordination, &scope, owner.clone())?;
        Ok(Self::acquired(coordination, scope, owner))
    }

    fn acquired(coordination: &SharedCoordination, scope: SessionScope, owner: BusyOwner) -> Self {
        Self {
            coordination: Arc::clone(coordination),
            scope,
            owner,
        }
    }
}

/// Permission to mutate the game tree. Only acquired after both local
/// ownership and the preceding sessions have been checked in that order.
pub(crate) struct GameWriteGuard(ScopeGuard);

impl GameWriteGuard {
    pub(crate) fn acquire(
        coordination: &SharedCoordination,
        scope: SessionScope,
        owner: BusyOwner,
    ) -> Result<Self, CommandError> {
        acquire_game_scope(coordination, &scope, &owner)?;
        Ok(Self(ScopeGuard::acquired(coordination, scope, owner)))
    }

    pub(crate) fn owns(&self, scope: &SessionScope) -> bool {
        self.0.scope.key == scope.key
    }
}

fn acquire_game_scope(
    coordination: &SharedCoordination,
    scope: &SessionScope,
    owner: &BusyOwner,
) -> Result<(), CommandError> {
    acquire_scope(coordination, scope, owner.clone())?;
    ensure_previous_session_is_settled(coordination, scope)
        .map(|rows| {
            if matches!(owner, BusyOwner::Session(_)) {
                prune_records(scope, &rows)
            }
        })
        .inspect_err(|_| release_scope(coordination, scope, owner))
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        release_scope(&self.coordination, &self.scope, &self.owner);
    }
}

fn active_session_ids(coordination: &SharedCoordination) -> std::collections::HashSet<String> {
    let state = coordination.lock().expect("coordination lock");
    state
        .busy
        .values()
        .filter_map(|entry| match &entry.owner {
            BusyOwner::Session(session_id) => Some(session_id.clone()),
            BusyOwner::Install(_) | BusyOwner::Config(_) => None,
        })
        .collect()
}

fn acquire_scope_lease(scope: &SessionScope) -> Result<FileLease, CommandError> {
    let lease = match FileLease::try_acquire(&scope.lock_path, false) {
        Ok(lease) => lease,
        // A previously released Windows launcher can still hold this name
        // with share mode zero, refusing even the attempt to open a handle.
        Err(error) if cfg!(windows) && matches!(error.raw_os_error(), Some(32) | Some(33)) => None,
        Err(error) => {
            return Err(io_error(
                "acquire the scope lock",
                &scope.lock_path,
                error.to_string(),
            ));
        }
    };
    lease.ok_or_else(|| {
        CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "instance scope {} is locked by another launcher process; installs and runs on one instance cannot overlap",
                scope.label()
            ),
        )
    })
}

fn io_error(action: &str, path: &Path, detail: String) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!("cannot {action} {}: {detail}", path.display()),
    )
}

#[cfg(windows)]
mod windows_process {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, timeout_ms: u32) -> u32;
        fn CloseHandle(object: *mut c_void) -> i32;
    }

    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 258;
    const ERROR_INVALID_PARAMETER: i32 = 87;

    pub(super) enum Observation {
        Alive,
        Exited,
        Unknown,
    }

    pub(super) fn observe(pid: u32) -> Observation {
        if pid == 0 {
            return Observation::Unknown;
        }
        // Signaling tests liveness independently of the application's exit
        // code, which can legitimately be STILL_ACTIVE (259).
        let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
        if handle.is_null() {
            let code = std::io::Error::last_os_error().raw_os_error();
            return if code == Some(ERROR_INVALID_PARAMETER) {
                Observation::Exited
            } else {
                Observation::Unknown
            };
        }
        let signal = unsafe { WaitForSingleObject(handle, 0) };
        unsafe {
            CloseHandle(handle);
        }
        match signal {
            WAIT_OBJECT_0 => Observation::Exited,
            WAIT_TIMEOUT => Observation::Alive,
            _ => Observation::Unknown,
        }
    }
}

pub(crate) fn observe_process(pid: u32) -> ProcessObservation {
    #[cfg(windows)]
    {
        match windows_process::observe(pid) {
            windows_process::Observation::Alive => ProcessObservation::Alive,
            windows_process::Observation::Exited => ProcessObservation::Exited,
            windows_process::Observation::Unknown => ProcessObservation::Unknown,
        }
    }
    #[cfg(all(not(windows), target_os = "linux"))]
    {
        if pid == 0 {
            ProcessObservation::Unknown
        } else if Path::new("/proc").join(pid.to_string()).exists() {
            ProcessObservation::Alive
        } else {
            ProcessObservation::Exited
        }
    }
    #[cfg(all(not(windows), not(target_os = "linux")))]
    {
        let _ = pid;
        ProcessObservation::Unknown
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionRecord {
    schema_version: u32,
    session_id: String,
    #[serde(default)]
    instance_id: Option<String>,
    pid: u32,
    owner_pid: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    process_created: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner_created: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    handoff: Option<handoff::ReceiptOwner>,
    state: SessionState,
    started_unix_ms: u64,
    #[serde(default)]
    ended_unix_ms: Option<u64>,
    #[serde(default)]
    exit_code: Option<i32>,
    #[serde(default)]
    reason: Option<SessionEndReason>,
    /// Relative to the scope root. An absolute or escaping path is ignored on
    /// read and replaced with the session's own log location.
    log_path: PathBuf,
}

fn valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        })
        && id
            .chars()
            .next()
            .map(|first| first.is_ascii_alphanumeric())
            .unwrap_or(false)
}

fn new_session_id(scope: &SessionScope) -> String {
    loop {
        let counter = SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0);
        let id = format!("s-{stamp:x}-{counter:x}");
        if !scope
            .sessions_dir
            .join(format!("{id}{SESSION_FILE_SUFFIX}"))
            .exists()
        {
            return id;
        }
    }
}

fn session_path(scope: &SessionScope, session_id: &str) -> PathBuf {
    scope
        .sessions_dir
        .join(format!("{session_id}{SESSION_FILE_SUFFIX}"))
}

async fn write_session(
    scope: &SessionScope,
    previous: &SessionRecord,
    next: &SessionRecord,
) -> Result<(), CommandError> {
    let observed = session_bytes(previous)?;
    let updated = session_bytes(next)?;
    let path = session_path(scope, &previous.session_id);
    tokio::task::spawn_blocking(move || {
        ylmcl_session::replace_receipt(&path, &observed, &updated)
            .map_err(|error| io_error("write the session record", &path, error.to_string()))
    })
    .await
    .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?
}

fn session_bytes(record: &SessionRecord) -> Result<Vec<u8>, CommandError> {
    serde_json::to_vec_pretty(record).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode session {}: {error}", record.session_id),
        )
    })
}

fn read_session_records(
    scope: &SessionScope,
) -> Result<(Vec<SessionRecord>, Vec<InstanceIssue>), CommandError> {
    let mut records = Vec::new();
    let mut issues = Vec::new();
    let entries = match std::fs::read_dir(&scope.sessions_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok((records, issues)),
        Err(error) => {
            return Err(io_error(
                "read the session directory",
                &scope.sessions_dir,
                error.to_string(),
            ))
        }
    };
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|e| io_error("inspect session entry", &scope.sessions_dir, e.to_string()))?
            .path();
        if path.extension().is_some_and(|ext| ext == "json") {
            paths.push(path);
        }
    }
    paths.sort();
    for path in paths {
        let parsed = std::fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| {
                serde_json::from_slice::<SessionRecord>(&bytes).map_err(|error| error.to_string())
            });
        let record = match parsed {
            Ok(record) => record,
            Err(error) => {
                issues.push(InstanceIssue {
                    path,
                    message: format!("invalid session record ({error}); left unchanged"),
                });
                continue;
            }
        };
        if record.schema_version != SESSION_SCHEMA_VERSION {
            issues.push(InstanceIssue {
                path,
                message: format!(
                    "session record uses unknown schema_version {}; left unchanged",
                    record.schema_version
                ),
            });
            continue;
        }
        if !valid_session_id(&record.session_id) {
            issues.push(InstanceIssue {
                path,
                message: format!(
                    "session record id {:?} is not safe; left unchanged",
                    record.session_id
                ),
            });
            continue;
        }
        records.push(record);
    }
    records.sort_by(|left, right| {
        right
            .started_unix_ms
            .cmp(&left.started_unix_ms)
            .then_with(|| right.session_id.cmp(&left.session_id))
    });
    Ok((records, issues))
}

fn log_path_for(scope: &SessionScope, record: &SessionRecord) -> PathBuf {
    let relative = Path::new(&record.log_path);
    let safe_relative = !relative.as_os_str().is_empty()
        && !relative.is_absolute()
        && relative
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir));
    if safe_relative {
        scope.root.join(relative)
    } else {
        scope.logs_dir.join(format!("{}.log", record.session_id))
    }
}

fn derive_report(
    scope: &SessionScope,
    record: &SessionRecord,
    active: &std::collections::HashSet<String>,
) -> SessionReport {
    session_report_with_probe(scope, record, active, observe_process)
}

fn session_report_with_probe(
    scope: &SessionScope,
    record: &SessionRecord,
    active: &std::collections::HashSet<String>,
    probe: impl Fn(u32) -> ProcessObservation,
) -> SessionReport {
    let owned = active.contains(&record.session_id);
    let mut state = record.state;
    let mut reason = record.reason;
    let probe_game = || handoff::observe_identity(record.pid, record.process_created, &probe);
    let mut process_alive = match record.state {
        SessionState::Started if owned => process_alive_value(probe_game()),
        SessionState::Started => None,
        SessionState::Exited | SessionState::Terminated => Some(false),
        SessionState::Lost => process_alive_value(probe_game()),
    };
    if record.state == SessionState::Started && !owned {
        // A record left behind by a previous launcher is not a live handle.
        // When its owner is still alive it belongs to another launcher; when
        // the owner is gone this launcher lost ownership.
        let owner = if record.owner_pid == std::process::id() {
            ProcessObservation::Exited
        } else {
            handoff::observe_identity(record.owner_pid, record.owner_created, &probe)
        };
        if record.handoff == Some(handoff::ReceiptOwner::Detached) {
            process_alive = process_alive_value(probe_game());
        } else {
            match owner {
                ProcessObservation::Alive => {
                    process_alive = process_alive_value(probe_game());
                }
                ProcessObservation::Exited | ProcessObservation::Unknown => {
                    state = SessionState::Lost;
                    reason = Some(SessionEndReason::LauncherLost);
                    process_alive = process_alive_value(probe_game());
                }
            }
        }
    }
    if state == SessionState::Started
        && process_alive == Some(false)
        && record.handoff != Some(handoff::ReceiptOwner::Supervisor)
    {
        // The monitor has not published its receipt yet. We can report that
        // the process ended, but cannot invent its exit code, time or reason.
        state = SessionState::Exited;
    }
    SessionReport {
        session_id: record.session_id.clone(),
        // An unassigned legacy or standalone receipt does not belong to the currently selected game.
        instance_id: record.instance_id.clone(),
        pid: record.pid,
        owner_pid: record.owner_pid,
        state,
        started_unix_ms: record.started_unix_ms,
        ended_unix_ms: record.ended_unix_ms,
        exit_code: record.exit_code,
        reason,
        process_alive,
        log_path: log_path_for(scope, record),
        owned_by_this_process: owned,
    }
}

fn observe_alive(pid: u32) -> Option<bool> {
    process_alive_value(observe_process(pid))
}

fn process_alive_value(observation: ProcessObservation) -> Option<bool> {
    match observation {
        ProcessObservation::Alive => Some(true),
        ProcessObservation::Exited => Some(false),
        ProcessObservation::Unknown => None,
    }
}

pub(crate) fn list_sessions(
    coordination: &SharedCoordination,
    scope: &SessionScope,
) -> Result<ListSessionsResponse, CommandError> {
    let active = active_session_ids(coordination);
    let (records, issues) = read_session_records(scope)?;
    Ok(ListSessionsResponse {
        sessions: records
            .iter()
            // This is a view, not the exclusion check. All versions sharing a
            // physical game tree still coordinate through its complete ledger.
            .filter(
                |r| !matches!((&scope.instance_id, &r.instance_id), (Some(a),Some(b)) if a != b),
            )
            .map(|record| derive_report(scope, record, &active))
            .collect(),
        issues,
    })
}

fn ensure_previous_session_is_settled(
    coordination: &SharedCoordination,
    scope: &SessionScope,
) -> Result<Vec<SessionRecord>, CommandError> {
    let active = active_session_ids(coordination);
    let (records, issues) = read_session_records(scope)?;
    if let Some(issue) = issues.first() {
        return Err(CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "instance scope {} contains an unreadable session record at {} ({}); leave it in place and confirm no game process is running before retrying",
                scope.label(),
                issue.path.display(),
                issue.message
            ),
        ));
    }
    for record in records
        .iter()
        .filter(|record| matches!(record.state, SessionState::Started | SessionState::Lost))
    {
        ensure_session_is_settled(scope, &derive_report(scope, record, &active))?;
    }
    Ok(records)
}

fn ensure_session_is_settled(
    scope: &SessionScope,
    report: &SessionReport,
) -> Result<(), CommandError> {
    match report.state {
        SessionState::Started if !report.owned_by_this_process => Err(CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "instance scope {} is still owned by session {} from launcher process {}; wait for it to finish",
                scope.label(),
                report.session_id,
                report.owner_pid
            ),
        ).with_problem(ylmcl_contract::CommandProblem::GameBusy)),
        SessionState::Started => Err(CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "instance scope {} already has running session {}",
                scope.label(),
                report.session_id
            ),
        ).with_problem(ylmcl_contract::CommandProblem::GameBusy)),
        SessionState::Lost => match report.process_alive {
            Some(false) => Ok(()),
            Some(true) => Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "instance scope {} has lost session {} but its game process {} is still running; installs and runs on one instance cannot overlap",
                    scope.label(),
                    report.session_id,
                    report.pid
                ),
            ).with_problem(ylmcl_contract::CommandProblem::GameBusy)),
            None => Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "instance scope {} has lost session {} and this build cannot confirm whether process {} exited; refusing to modify the instance",
                    scope.label(),
                    report.session_id,
                    report.pid
                ),
            )),
        },
        SessionState::Exited | SessionState::Terminated => Ok(()),
    }
}

// Check the fully expanded game argv, including pack literals and user
// extras, before Java preparation or scripts. Never rewrite saved options.
fn validate_game_target(
    args: &[String],
    port: Option<u16>,
    game: Option<&Path>,
) -> Result<(), CommandError> {
    if game.is_none() && port.is_none() {
        return Ok(());
    }
    let conflict = || {
        CommandError::invalid_argument(
            "启动参数与本次直连目标冲突，请检查版本和自定义连接参数，或普通启动后手动连接。",
        )
    };
    let directory = || {
        CommandError::invalid_argument(
            "游戏目录参数与当前实例不一致，请检查版本及自定义 --gameDir。未启动游戏。",
        )
    };
    let mut dirs = 0;
    let (mut hosts, mut ports, mut quick) = (0, 0, 0);
    for (index, arg) in args.iter().enumerate() {
        if arg == "--" {
            return Err(if port.is_some() {
                conflict()
            } else {
                directory()
            });
        }
        let Some(flag) = arg.strip_prefix("--").or_else(|| arg.strip_prefix('-')) else {
            continue;
        };
        let (name, inline) = flag
            .split_once('=')
            .map_or((flag, None), |(k, v)| (k, Some(v)));
        let value = inline
            .or_else(|| args.get(index + 1).map(String::as_str))
            .unwrap_or_default();
        if let Some(root) = game {
            if name == "gameDir" {
                dirs += 1;
                let p = Path::new(value);
                // Java starts with current_dir(root). A literal "." is
                // equivalent even before the writable directory is created.
                let same = p == Path::new(".")
                    || p == root
                    || p == ylmcl_core::jvm::argument_path(root)
                    || (p.is_absolute()
                        && matches!((p.canonicalize(),root.canonicalize()), (Ok(a),Ok(b)) if a==b));
                if !same {
                    return Err(directory());
                }
            }
        }
        if let Some(expected) = port {
            match name {
                "server" if value == "127.0.0.1" => hosts += 1,
                "port" if value == expected.to_string() => ports += 1,
                "quickPlayMultiplayer" if value == format!("127.0.0.1:{expected}") => quick += 1,
                "server"
                | "port"
                | "quickPlayMultiplayer"
                | "quickPlaySingleplayer"
                | "quickPlayRealms" => return Err(conflict()),
                _ => {}
            }
        }
    }
    if game.is_some() && dirs != 1 {
        return Err(directory());
    }
    if port.is_some() && !matches!((hosts, ports, quick), (1, 1, 0) | (0, 0, 1)) {
        return Err(conflict());
    }
    Ok(())
}

#[test]
fn bound_game_arguments_reject_conflicting_final_values() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.to_str().unwrap();
    let check = |args: &[&str], port| {
        validate_game_target(
            &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            port,
            Some(root),
        )
    };
    let good = [
        "--gameDir",
        path,
        "--server",
        "127.0.0.1",
        "--port",
        "25566",
    ];
    check(&good, Some(25566)).unwrap();
    check(&["--gameDir", "."], None).unwrap();
    check(
        &[
            "--gameDir",
            path,
            "--quickPlayMultiplayer",
            "127.0.0.1:25566",
        ],
        Some(25566),
    )
    .unwrap();
    for extra in [
        "--server=B",
        "--port=1",
        "--quickPlayMultiplayer=other",
        "--quickPlaySingleplayer",
        "--quickPlayRealms",
        "-server",
        "--",
        "--gameDir",
    ] {
        assert!(check(&[good.as_slice(), &[extra]].concat(), Some(25566)).is_err());
    }
    for wrong in ["", "relative", "--other"] {
        assert!(check(&["--gameDir", wrong], None).is_err());
    }
    check(&["--gameDir", path, "--server", "legacy"], None).unwrap();
}

struct LaunchTarget {
    local_port: Option<u16>,
    global_action: Option<String>,
    global_wait: bool,
    scope: SessionScope,
    instance: Option<LoadedInstance>,
    spec: LaunchSpec,
}

#[cfg(test)]
pub(crate) fn resolved_player(
    instance: LoadedInstance,
    identity: Option<&LaunchIdentity>,
) -> (String, Option<String>) {
    let request = LaunchRequest::for_instance(instance.id());
    let spec = resolve_target(&request, identity, Some(instance))
        .unwrap()
        .spec;
    (spec.player_name, spec.uuid)
}

fn resolve_target(
    request: &LaunchRequest,
    identity: Option<&LaunchIdentity>,
    instance: Option<LoadedInstance>,
) -> Result<LaunchTarget, CommandError> {
    let account_type = match identity {
        Some(who) if who.access_token.is_none() => "offline",
        Some(who) if who.injector.is_some() => "littleskin",
        Some(_) => "microsoft",
        None => "offline",
    };
    if let Some(instance) = instance {
        let instance_id = instance.id();
        let defaults = crate::instances::launch_defaults(instance.data_dir())?;
        let mut settings = defaults.effective(&instance.document.settings);
        if instance.id().starts_with("trial-")
            && instance.dir.join("trial.json").is_file()
            && [
                defaults.pre_launch_command.as_ref(),
                settings.pre_launch_command.as_ref(),
            ]
            .into_iter()
            .flatten()
            .any(|s| !s.trim().is_empty())
        {
            return Err(CommandError::invalid_argument(
                "诊断副本不能执行启动前命令，请先检查全局与实例设置。",
            ));
        }
        if settings.window == Some(ylmcl_contract::GameWindow::LauncherSize) {
            settings.window =
                request
                    .launcher_size
                    .map(|(w, h)| ylmcl_contract::GameWindow::Sized {
                        width: w.clamp(320, 16384) as i32,
                        height: h.clamp(240, 16384) as i32,
                    });
        }
        if let Some(port) = request.local_server_port {
            if port == 0 {
                return Err(CommandError::invalid_argument(
                    "server port must be positive",
                ));
            }
            settings.auto_join_server = Some(format!("127.0.0.1:{port}"));
        }
        instance.ensure_supported_components()?;
        let version = instance.runtime_version()?;
        let requested_version = request.version.trim();
        if !requested_version.is_empty() && requested_version != version {
            return Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "instance {instance_id} is for version {version}, not {requested_version}; the request was not silently rewritten"
                ),
            ));
        }
        let game_dir = instance.game_dir();
        if !request.game_dir.as_os_str().is_empty() {
            let requested =
                std::path::absolute(&request.game_dir).unwrap_or_else(|_| request.game_dir.clone());
            let expected = std::path::absolute(&game_dir).unwrap_or_else(|_| game_dir.clone());
            if normalized_game_key(&requested) != normalized_game_key(&expected) {
                return Err(CommandError::new(
                    ErrorCode::InvalidArgument,
                    format!(
                        "instance {instance_id} lives at {}, not {}; the request was not silently rewritten",
                        expected.display(),
                        requested.display()
                    ),
                ));
            }
        }
        if !instance.is_local() && !instance.is_installed() {
            return Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "instance {instance_id} is not installed: {} is missing",
                    instance.marker_path(&version).display()
                ),
            ));
        }
        // The offline identity check only applies to an offline launch: an
        // authorized account keeps the instance document untouched and is the
        // identity this launch explicitly asks for.
        if identity.is_none() {
            if let Some(requested) = request.player_name.as_deref() {
                if !requested.is_empty() && requested != instance.document.identity.name {
                    return Err(CommandError::new(
                        ErrorCode::InvalidArgument,
                        format!(
                            "instance {instance_id} uses offline identity {:?}, not {:?}",
                            instance.document.identity.name, requested
                        ),
                    ));
                }
            }
        }
        if let Some(megabytes) = request.memory_mb {
            settings.memory = Some(ylmcl_contract::MemorySetting::Fixed { megabytes });
        }
        let memory_mb =
            launch_settings::memory_mb(request.memory_mb, settings.memory, Some(&instance))?;
        let memory_mb = launch_settings::instance_budget(&settings, memory_mb)?;
        let java = request
            .java
            .clone()
            .or_else(|| settings.java.path().map(Path::to_path_buf));
        let scope = SessionScope::for_instance(&instance);
        Ok(LaunchTarget {
            local_port: request.local_server_port,
            global_action: defaults.pre_launch_command,
            global_wait: defaults.pre_launch_wait.unwrap_or(true),
            scope,
            spec: LaunchSpec {
                game_dir,
                local_writable_dir: None,
                version,
                player_name: identity
                    .map(|who| who.player_name.clone())
                    .unwrap_or_else(|| instance.document.identity.name.clone()),
                memory_mb,
                uuid: Some(
                    identity
                        .map(|who| who.player_uuid.clone())
                        .unwrap_or_else(|| instance.document.identity.uuid.clone()),
                ),
                access_token: identity.and_then(|who| who.access_token.clone()),
                account_type: account_type.to_owned(),
                authlib_injector: identity.and_then(|who| who.injector.clone()),
                client_id: identity
                    .filter(|who| who.access_token.is_some())
                    .map(|who| who.client_id.clone()),
                xuid: identity.and_then(|who| who.xuid.clone()),
                isolation: None,
                java,
                settings,
            },
            instance: Some(instance),
        })
    } else {
        let version = request.version.trim();
        if version.is_empty() {
            return Err(CommandError::new(
                ErrorCode::InvalidArgument,
                "version must not be empty when no instance is named",
            ));
        }
        if request.game_dir.as_os_str().is_empty() {
            return Err(CommandError::new(
                ErrorCode::InvalidArgument,
                "game_dir must not be empty when no instance is named",
            ));
        }
        let game_dir =
            std::path::absolute(&request.game_dir).unwrap_or_else(|_| request.game_dir.clone());
        let scope = SessionScope::for_game_dir(&game_dir);
        Ok(LaunchTarget {
            local_port: request.local_server_port,
            global_action: None,
            global_wait: true,
            scope,
            instance: None,
            spec: LaunchSpec {
                game_dir,
                local_writable_dir: None,
                version: version.to_string(),
                player_name: identity
                    .map(|who| who.player_name.clone())
                    .or_else(|| request.player_name.clone().filter(|name| !name.is_empty()))
                    .unwrap_or_else(|| "Player".to_string()),
                memory_mb: launch_settings::memory_mb(request.memory_mb, None, None)?,
                uuid: identity.map(|who| who.player_uuid.clone()),
                access_token: identity.and_then(|who| who.access_token.clone()),
                account_type: account_type.to_owned(),
                authlib_injector: identity.and_then(|who| who.injector.clone()),
                client_id: identity
                    .filter(|who| who.access_token.is_some())
                    .map(|who| who.client_id.clone()),
                xuid: identity.and_then(|who| who.xuid.clone()),
                isolation: None,
                java: request.java.clone(),
                settings: Default::default(),
            },
        })
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn launch(
    service: &crate::AppService,
    coordination: &SharedCoordination,
    request: LaunchRequest,
    identity: Option<&LaunchIdentity>,
    instance: Option<LoadedInstance>,
    java_mode: crate::java_settings::LaunchJavaMode,
    settled: Option<DesktopStart>,
    observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
    attempt: Option<&mut crate::launch_attempt::Attempt>,
) -> Result<LaunchReport, CommandError> {
    if request.local_server_port.is_some() && instance.is_none() {
        return Err(CommandError::invalid_argument(
            "本机直连需要指定已安装的实例。",
        ));
    }
    if let Some(timeout) = request.timeout_ms {
        if Instant::now()
            .checked_add(std::time::Duration::from_millis(timeout))
            .is_none()
        {
            return Err(CommandError::invalid_argument("timeout is too large"));
        }
    }
    // An ad-hoc directory must pass validation before creating its lock. Registered
    // instances acquire the existing scope before reconciling a late install receipt.
    let (scope, directory_target) = match instance.as_ref() {
        Some(game) => (SessionScope::for_instance(game), None),
        None => {
            let target = resolve_target(&request, identity, None)?;
            (target.scope.clone(), Some(target))
        }
    };
    let started = Instant::now();
    let session_id = new_session_id(&scope);
    let owner = BusyOwner::Session(session_id.clone());
    let guard = GameWriteGuard::acquire(coordination, scope, owner)?;
    let (guard, target) = if let Some(mut game) = instance {
        // Recovery may already be restoring files on disk. Keep the claim
        // with that work if the caller stops before launch preparation.
        let (guard, game) = tokio::spawn(async move {
            if game.preserves_existing_layout() {
                let root = game.game_dir();
                if !ylmcl_storage::transaction_dirs(&ylmcl_storage::state_dir_for(&root)).is_empty()
                {
                    let _recovered = ylmcl_orchestrator::lock_client_root(&root)
                        .await
                        .map_err(crate::install_events::install_error)?;
                }
            }
            crate::instances::reconcile_install(&mut game).await?;
            Ok::<_, CommandError>((guard, game))
        })
        .await
        .map_err(crate::java::error)??;
        (guard, resolve_target(&request, identity, Some(game))?)
    } else {
        (guard, directory_target.expect("validated ad-hoc directory"))
    };
    if !guard.owns(&target.scope) {
        return Err(CommandError::invalid_argument(
            "启动目标目录已改变，请刷新后重试。",
        ));
    }
    launch_owned(
        service,
        coordination,
        target,
        session_id,
        guard,
        started,
        request.wait,
        request.timeout_ms,
        java_mode,
        settled,
        observe,
        attempt,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn launch_owned(
    service: &crate::AppService,
    coordination: &SharedCoordination,
    mut target: LaunchTarget,
    session_id: String,
    guard: GameWriteGuard,
    started: Instant,
    wait: bool,
    timeout_ms: Option<u64>,
    java_mode: crate::java_settings::LaunchJavaMode,
    settled: Option<DesktopStart>,
    observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
    mut attempt: Option<&mut crate::launch_attempt::Attempt>,
) -> Result<LaunchReport, CommandError> {
    use crate::java_settings::LaunchJavaMode;
    use ylmcl_contract::LaunchStage;
    if let Some(attempt) = attempt.as_deref_mut() {
        attempt.identity(&target.spec.player_name);
        attempt.environment("游戏版本", target.spec.version.clone());
        attempt.environment("内存额度", target.spec.memory_mb.to_string());
        if let Some(game) = &target.instance {
            let components = crate::environment::profile(game).components;
            attempt.environment(
                "组件顺序和版本",
                serde_json::to_string(&components).expect("component strings"),
            );
        }
        // Only a change indicator; a pre-launch script can contain account information.
        let commands = serde_json::to_vec(&(
            &target.global_action,
            target.global_wait,
            &target.spec.settings.pre_launch_command,
            target.spec.settings.pre_launch_wait,
        ))
        .expect("command preferences");
        attempt.environment("启动前命令", ylmcl_storage::sha1_hex(&commands));
    }
    if let Some(a) = attempt.as_deref_mut() {
        a.observe(LaunchStage::ResolvingVersion);
    }
    observe(LaunchStage::ResolvingVersion);
    let config = &service.config;
    if let Some(instance) = &target.instance {
        let isolation = instance.isolation_override()?;
        target.spec.isolation = isolation.or_else(|| instance.effective_isolation());
        target.spec.local_writable_dir = instance
            .preserves_existing_layout()
            .then(|| instance.writable_game_dir(&target.spec.version, isolation));
    }
    let prepared_config = config.clone();
    let prepared_spec = target.spec.clone();
    let check_directory = target.instance.as_ref().is_some_and(|i| !i.is_local());
    let port = target.local_port;
    let plan = tokio::task::spawn_blocking(move || {
        let plan = launch::plan(&prepared_config, &prepared_spec)?;
        validate_game_target(
            &plan.game_args,
            port,
            check_directory.then_some(plan.game_dir.as_path()),
        )?;
        Ok::<_, CommandError>(plan)
    })
    .await
    .map_err(crate::java::error)??;
    if let Some(a) = attempt.as_deref_mut() {
        a.observe(LaunchStage::SelectingJava);
    }
    observe(LaunchStage::SelectingJava);
    let selected = if config.launch_test_hook.is_some() {
        None
    } else {
        let c = config.clone();
        let policy = &target.spec.settings.java;
        let bundled =
            *policy == ylmcl_contract::JavaSelection::Bundled && target.spec.java.is_none();
        let explicit = if bundled {
            let instance = target
                .instance
                .as_ref()
                .expect("bundled selection needs a registered game");
            Some(
                instance
                    .version_dir(&target.spec.version)
                    .join("runtime")
                    .join("bin")
                    .join(crate::java::exe()),
            )
        } else {
            target.spec.java.clone()
        };
        let (major, compatible) = if target.spec.java.is_none() {
            crate::java_settings::allowed_versions(
                policy,
                plan.java_major,
                &plan.compatible_java_majors,
            )?
        } else {
            (plan.java_major, plan.compatible_java_majors.clone())
        };
        let constrained = bundled
            || (target.spec.java.is_none()
                && matches!(policy, ylmcl_contract::JavaSelection::Range { .. }));
        let selection = tokio::task::spawn_blocking(move || {
            let selected = crate::java::select_for(
                &c,
                explicit.as_deref(),
                major,
                &compatible,
                java_mode == LaunchJavaMode::Force && !constrained,
            );
            if matches!(
                java_mode,
                LaunchJavaMode::Check | LaunchJavaMode::ReplaceMissing
            ) && !constrained
                && explicit.is_some()
                && selected
                    .as_ref()
                    .is_err_and(|err| err.code == ErrorCode::InvalidArgument)
            {
                return crate::java::select_for(&c, None, major, &compatible, false);
            }
            selected
        })
        .await
        .map_err(crate::java::error)?;
        Some(match selection {
            Ok(selection) => selection,
            Err(e) if bundled => {
                return Err(CommandError::invalid_argument(format!(
                "版本目录中的 runtime/bin/{} 不可用。请补全随包 Java 或更改该实例的选择方式：{}",
                crate::java::exe(),
                e.message
            )))
            }
            Err(e)
                if !bundled
                    && e.code == ErrorCode::JavaNotFound
                    && config.data_dir.is_some()
                    && matches!(
                        java_mode,
                        LaunchJavaMode::Download | LaunchJavaMode::ReplaceMissing
                    ) =>
            {
                if let Some(a) = attempt.as_deref_mut() {
                    a.observe(LaunchStage::DownloadingJava);
                }
                observe(LaunchStage::DownloadingJava);
                let runtime = service
                    .ensure_java_for(major, None, attempt.as_deref_mut())
                    .await?;
                (runtime.path, major, "managed".into(), Vec::new())
            }
            Err(e)
                if java_mode == LaunchJavaMode::Check
                    && matches!(e.code, ErrorCode::InvalidArgument | ErrorCode::JavaNotFound) =>
            {
                return Err(CommandError::new(ErrorCode::JavaNotFound, e.message));
            }
            Err(e) => return Err(e),
        })
    };
    if let Some(a) = attempt.as_deref_mut() {
        a.observe(LaunchStage::PreparingFiles);
    }
    observe(LaunchStage::PreparingFiles);
    let java_lease = if let Some((path, ..)) = &selected {
        crate::java::runtime_lease(config.data_dir.as_deref(), path)?
    } else {
        None
    };
    let c = config.clone();
    let spec = target.spec.clone();
    let create_game_dir = target.instance.is_some();
    let (mut guard, java_lease, prepared) = tokio::task::spawn_blocking(move || {
        // Native extraction may continue if the caller stops waiting.
        // Keep ownership and the Java lease with that filesystem work.
        let guard = guard;
        let java_lease = java_lease;
        let prepared = launch::prepare_from_plan(&c, &spec, plan, selected)?;
        if create_game_dir {
            std::fs::create_dir_all(&prepared.game_dir).map_err(|error| {
                io_error(
                    "create the game working directory",
                    &prepared.game_dir,
                    error.to_string(),
                )
            })?;
        }
        Ok::<_, CommandError>((guard, java_lease, prepared))
    })
    .await
    .map_err(crate::java::error)??;
    if let Some(a) = attempt.as_deref_mut() {
        if target
            .instance
            .as_ref()
            .is_some_and(|game| game.id().starts_with("trial-"))
        {
            // Only a digest of effective options, never raw JVM flags, secrets
            // or account arguments. Each replica has a different private root.
            let root = ylmcl_core::jvm::argument_path(&target.spec.game_dir).to_string_lossy();
            let java = ylmcl_core::jvm::argument_path(&prepared.java)
                .to_string_lossy()
                .replace(root.as_ref(), "<replica>");
            let args = prepared
                .args
                .iter()
                .take_while(|v| *v != &prepared.main_class)
                .map(|v| v.replace(root.as_ref(), "<replica>"))
                .collect::<Vec<_>>();
            let env = ["JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "_JAVA_OPTIONS"]
                .map(|v| std::env::var(v).ok());
            let facts = serde_json::to_vec(&(
                java,
                prepared.java_major,
                &target.spec.settings,
                target.spec.memory_mb,
                args,
                env,
            ))
            .expect("trial settings");
            a.environment(
                "试跑启动条件",
                ylmcl_storage::hash_bytes(&facts, ylmcl_storage::HashAlgorithm::Sha256),
            );
        }
        a.environment("Java 主版本", prepared.java_major.to_string());
        a.environment("Java 来源", prepared.java_source.clone());
        #[cfg(windows)]
        a.environment(
            "请求的游戏进程优先级",
            format!(
                "{:?}",
                target.spec.settings.process_priority.unwrap_or_default()
            ),
        );
        if let Some(tuning) = prepared.tuning {
            a.environment("垃圾回收器", tuning.description().to_string());
        }
    }
    let log_path = prepare_log(&target.scope, &session_id, &prepared)?;
    let log_file = OpenOptions::new()
        .append(true)
        .open(&log_path)
        .map_err(|error| io_error("open the session log", &log_path, error.to_string()))?;
    let stdout = log_file
        .try_clone()
        .map_err(|error| io_error("clone the session log", &log_path, error.to_string()))?;
    let stderr = log_file
        .try_clone()
        .map_err(|error| io_error("clone the session log", &log_path, error.to_string()))?;
    for (scope, script, wait_for_exit) in [
        ("global", target.global_action.as_ref(), target.global_wait),
        (
            "instance",
            target.spec.settings.pre_launch_command.as_ref(),
            target.spec.settings.pre_launch_wait.unwrap_or(true),
        ),
    ]
    .into_iter()
    .filter_map(|(scope, script, wait)| script.map(|s| (scope, s, wait)))
    {
        if let Some(a) = attempt.as_deref_mut() {
            a.observe(LaunchStage::RunningPreLaunchCommand);
        }
        observe(LaunchStage::RunningPreLaunchCommand);
        let child = launch::spawn_pre_launch_command(
            script,
            &prepared.game_dir,
            &stdout,
            &stderr,
            wait_for_exit,
        )
        .map_err(|error| pre_launch_error(scope, error.message))?;
        if wait_for_exit {
            guard = wait_for_pre_launch(child, guard, scope, &log_path).await?;
        } else {
            // A no-wait script was explicitly allowed to outlive startup.
            tokio::spawn(async move {
                let mut child = child;
                let _ = child.wait().await;
            });
        }
    }
    if let Some(a) = attempt.as_deref_mut() {
        a.observe(LaunchStage::StartingProcess);
    }
    observe(LaunchStage::StartingProcess);
    let mut command = launch::game_command(&prepared.program);
    #[cfg(windows)]
    let priority = target.spec.settings.process_priority.unwrap_or_default();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000 | priority.creation_flag());
    }
    command.args(&prepared.args);
    command.current_dir(&prepared.game_dir);
    command.stdin(Stdio::null());
    if settled
        .as_ref()
        .is_some_and(|control| !control.control.capture_console)
    {
        // No resident log writer remains after an intentional detached launch.
        // Keep startup diagnostics, but don't persist unbounded raw JVM output.
        command.stdout(Stdio::null()).stderr(Stdio::null());
    } else {
        command
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
    }
    drop(log_file);

    let (sender, receiver) = if wait {
        let (sender, receiver) = oneshot::channel();
        (Some(sender), Some(receiver))
    } else {
        (None, None)
    };
    let monitor_id = session_id.clone();
    let monitor_secrets = launch_secrets(&prepared.args);
    #[cfg(windows)]
    let maximize = target.spec.settings.window == Some(ylmcl_contract::GameWindow::Maximized);
    #[cfg(windows)]
    let window_title = target.spec.settings.window_title.as_deref().map(|title| {
        title
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    });
    let runtime = tokio::runtime::Handle::current();
    let data = config.data_dir.clone();
    let instance = target.instance;
    let game_dir = prepared.game_dir.clone();
    // Once submitted, creating the process, writing its initial receipt and
    // handing it to the monitor belong to the worker, not the launch waiter.
    let record = tokio::task::spawn_blocking(move || {
        crate::managed_sharing::validate_launch(data.as_deref(), instance.as_ref(), &game_dir)?;
        // Endpoint checks must survive Java provisioning and user startup scripts.
        // The caller supplies a one-shot check, never a replacement destination.
        let settled = settled
            .map(|start| {
                if let Some(check) = start.before_spawn {
                    check().map_err(CommandError::invalid_argument)?;
                }
                Ok::<_, CommandError>(start.control)
            })
            .transpose()?;
        let session =
            runtime.block_on(start_recorded_session(command, guard, monitor_id, log_path))?;
        let record = session.record.clone();
        runtime.spawn(async move {
            let (settled, exit) = settled
                .map(DesktopSessionControl::split)
                .unwrap_or_default();
            let outcome = monitor_session(
                session,
                monitor_secrets,
                exit,
                java_lease,
                data,
                #[cfg(windows)]
                window_title,
                #[cfg(windows)]
                maximize,
                if wait { timeout_ms } else { None },
                sender,
            )
            .await;
            if let (Some(settled), Some(report)) = (settled, outcome) {
                let _ = settled.send(report);
            }
        });
        Ok::<_, CommandError>(record)
    })
    .await
    .map_err(crate::java::error)??;
    if let Some(attempt) = attempt {
        attempt.session(&session_id).await;
    }

    let awaiting = match receiver {
        Some(receiver) => match receiver.await {
            Ok(report) => report,
            Err(_) => {
                return Err(CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("session {session_id} monitor ended without a result"),
                ))
            }
        },
        None => {
            // The owner keeps the live record until it has published the exit.
            // Only a finished monitor requires a receipt read. Do not reload
            // unrelated historical sessions on the normal launch path.
            let active = active_session_ids(coordination);
            if active.contains(&record.session_id) {
                derive_report(&target.scope, &record, &active)
            } else {
                let latest = read_session_records(&target.scope)?
                    .0
                    .into_iter()
                    .find(|r| r.session_id == record.session_id)
                    .unwrap_or(record.clone());
                derive_report(&target.scope, &latest, &active)
            }
        }
    };
    if awaiting.state == SessionState::Lost {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            format!(
                "session {} lost ownership of process {} before a waiting launch could report an exit",
                awaiting.session_id, awaiting.pid
            ),
        ));
    }

    Ok(report_to_launch(
        &awaiting,
        &prepared,
        &target.scope.instance_id,
        started,
    ))
}

fn pre_launch_error(scope: &str, message: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!("{scope} pre-launch: {message}"),
    )
    .with_problem(ylmcl_contract::CommandProblem::PreLaunch)
}

async fn wait_for_pre_launch(
    mut child: tokio::process::Child,
    guard: GameWriteGuard,
    scope: &str,
    log_path: &Path,
) -> Result<GameWriteGuard, CommandError> {
    let (mut complete, result) = oneshot::channel();
    tokio::spawn(async move {
        let status = tokio::select! {
            status = child.wait() => status,
            _ = complete.closed() => {
                // Losing the waiter still stops a waited script. Keep the
                // game lock until that direct child has been reaped.
                if let Err(error) = child.kill().await {
                    ylmcl_storage::diagnostic!("could not stop the abandoned pre-launch command: {error}");
                    let _ = child.wait().await;
                }
                return;
            }
        };
        let _ = complete.send((guard, status));
    });
    let (guard, status) = result
        .await
        .map_err(|_| pre_launch_error(scope, "command monitor ended without an exit status"))?;
    let status = status.map_err(|error| pre_launch_error(scope, error))?;
    if !status.success() {
        return Err(pre_launch_error(
            scope,
            format!(
                "pre-launch command failed ({status}); see {}",
                log_path.display()
            ),
        ));
    }
    Ok(guard)
}

/// A live child with its recorded identity and the authority over its directory.
struct StartedSession {
    child: Child,
    guard: GameWriteGuard,
    record: SessionRecord,
    log_path: PathBuf,
}

async fn start_recorded_session(
    command: Command,
    guard: GameWriteGuard,
    session_id: String,
    log_path: PathBuf,
) -> Result<StartedSession, CommandError> {
    let scope = &guard.0.scope;
    std::fs::create_dir_all(&scope.sessions_dir).map_err(|error| {
        io_error(
            "create the session directory",
            &scope.sessions_dir,
            error.to_string(),
        )
    })?;
    // Explicitly retain the JVM when a supervisor adopts it.
    let mut command = tokio::process::Command::from(command);
    let mut child = command.kill_on_drop(false).spawn().map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!(
                "cannot start {}: {error}",
                Path::new(command.as_std().get_program()).display()
            ),
        )
        .with_problem(ylmcl_contract::CommandProblem::JavaStart)
    })?;
    let record = SessionRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        instance_id: scope.instance_id.clone(),
        pid: child.id().expect("newly spawned child has not been reaped"),
        owner_pid: std::process::id(),
        process_created: handoff::child_creation(&child),
        owner_created: None,
        handoff: None,
        state: SessionState::Started,
        started_unix_ms: now_unix_ms(),
        ended_unix_ms: None,
        exit_code: None,
        reason: None,
        log_path: log_path
            .strip_prefix(&scope.root)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| PathBuf::from("logs").join(format!("{session_id}.log"))),
        session_id,
    };
    let path = session_path(scope, &record.session_id);
    if let Err(error) = session_bytes(&record).and_then(|bytes| {
        write_atomic_blocking(&path, &bytes)
            .map_err(|error| io_error("write the session record", &path, error.to_string()))
    }) {
        let _ = child.start_kill();
        let _ = child.wait().await;
        return Err(error);
    }
    Ok(StartedSession {
        child,
        guard,
        record,
        log_path,
    })
}

fn prepare_log(
    scope: &SessionScope,
    session_id: &str,
    prepared: &launch::PreparedLaunch,
) -> Result<PathBuf, CommandError> {
    std::fs::create_dir_all(&scope.logs_dir).map_err(|error| {
        io_error(
            "create the session log directory",
            &scope.logs_dir,
            error.to_string(),
        )
    })?;
    let path = scope.logs_dir.join(format!("{session_id}.log"));
    let mut file = OpenOptions::new()
        .create_new(true)
        .append(true)
        .open(&path)
        .map_err(|error| io_error("create the session log", &path, error.to_string()))?;
    let header = format!(
        "session: {session_id}\ninstance: {}\nversion: {}\njava: {}\nstarted_unix_ms: {}\n",
        scope.instance_id.as_deref().unwrap_or("-"),
        prepared.version,
        prepared.java.display(),
        now_unix_ms()
    );
    let mut header = header;
    if let Some(tuning) = prepared.tuning {
        header.push_str(&format!("JVM 调优方案: {}\n", tuning.description()));
    }
    file.write_all(header.as_bytes())
        .and_then(|_| file.flush())
        .map_err(|error| io_error("write the session log header", &path, error.to_string()))?;
    Ok(path)
}

#[allow(clippy::too_many_arguments)]
async fn monitor_session(
    session: StartedSession,
    secrets: Vec<String>,
    mut handoff: Option<oneshot::Receiver<SessionExit>>,
    java_lease: Option<crate::java::JavaRuntimeLease>,
    data: Option<PathBuf>,
    #[cfg(windows)] window_title: Option<Vec<u16>>,
    #[cfg(windows)] mut maximize: bool,
    timeout_ms: Option<u64>,
    sender: Option<oneshot::Sender<SessionReport>>,
) -> Option<SessionReport> {
    let StartedSession {
        mut child,
        guard,
        mut record,
        log_path,
    } = session;
    let scope = &guard.0.scope;
    let log = Arc::new(Mutex::new(SessionLog::new(
        log_path.clone(),
        secrets.clone(),
    )));
    let outcome = loop {
        let decision = {
            let waiting = launch::wait_for_exit(&mut child, timeout_ms);
            tokio::pin!(waiting);
            let mut ticker = tokio::time::interval(Duration::from_secs(1));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut title_tick = tokio::time::interval(Duration::from_millis(250));
            title_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            #[cfg(not(windows))]
            let window_title: Option<Vec<u16>> = None;
            #[cfg(not(windows))]
            let maximize = false;
            loop {
                tokio::select! {
                    result = &mut waiting => break Ok(result),
                    exit = async { handoff.as_mut().expect("request receiver").await }, if handoff.is_some() => break Err(exit),
                    _ = title_tick.tick(), if window_title.is_some() || maximize => {
                        #[cfg(windows)]
                        if launch::apply_window_preferences(record.pid, window_title.as_deref(), maximize) { maximize=false; }
                    },
                    _ = ticker.tick() => {
                        maintain_session_log(&log).await;
                    },
                }
            }
        };
        match decision {
            Ok(result) => break result,
            Err(Err(_)) => handoff = None,
            Err(Ok(exit)) => {
                handoff = None;
                maintain_session_log(&log).await;
                let outcome = handoff::commit(
                    exit.restore,
                    &mut child,
                    scope,
                    &mut record,
                    handoff::HandoffResources {
                        log: &log_path,
                        secrets: &secrets,
                        java: java_lease.as_ref(),
                        data: data.as_deref(),
                    },
                )
                .await;
                let success = matches!(outcome, Ok(true));
                // Report only after the process owner's guard has been retired.
                if success {
                    drop(guard);
                    let _ = exit.reply.send(outcome);
                    return None;
                }
                let _ = exit.reply.send(outcome);
            }
        }
    };
    let (state, reason, exit_code, process_alive) = match outcome {
        Ok((_state, exit_code, timed_out)) => {
            if timed_out {
                (
                    SessionState::Terminated,
                    Some(SessionEndReason::Timeout),
                    None,
                    Some(false),
                )
            } else {
                (
                    SessionState::Exited,
                    Some(SessionEndReason::NaturalExit),
                    exit_code,
                    Some(false),
                )
            }
        }
        Err(error) => {
            ylmcl_storage::diagnostic!(
                "session {} could not be waited on: {error}",
                record.session_id
            );
            (
                SessionState::Lost,
                Some(SessionEndReason::LauncherLost),
                None,
                observe_alive(record.pid),
            )
        }
    };
    let previous = record.clone();
    record.state = state;
    record.reason = reason;
    record.exit_code = exit_code;
    record.ended_unix_ms = Some(now_unix_ms());
    if let Err(error) = write_session(scope, &previous, &record).await {
        ylmcl_storage::diagnostic!(
            "session {} could not persist its terminal state: {error}",
            record.session_id
        );
    }
    maintain_session_log(&log).await;
    append_log_footer(&log_path, &record, process_alive);
    prune_terminal_sessions(scope);
    let report = derive_report(scope, &record, &Default::default());
    drop(guard);
    if let Some(sender) = sender {
        let _ = sender.send(report.clone());
    }
    Some(report)
}

const RETAIN_TERMINAL_SESSIONS: usize = 8;

async fn maintain_session_log(log: &Arc<Mutex<SessionLog>>) {
    let log = Arc::clone(log);
    match tokio::task::spawn_blocking(move || log.lock().unwrap().maintain()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => ylmcl_storage::diagnostic!("session log redaction failed: {error}"),
        Err(error) => ylmcl_storage::diagnostic!("session log worker failed: {error}"),
    }
}

fn launch_secrets(args: &[String]) -> Vec<String> {
    args.windows(2)
        .filter(|pair| {
            matches!(
                pair[0].as_str(),
                "--accessToken" | "--access_token" | "--auth_session"
            )
        })
        .map(|pair| pair[1].clone())
        .filter(|value| value.len() >= 8)
        .collect()
}

fn prune_terminal_sessions(scope: &SessionScope) {
    let Ok((records, _)) = read_session_records(scope) else {
        return;
    };
    prune_records(scope, &records);
}

fn prune_records(scope: &SessionScope, records: &[SessionRecord]) {
    for record in records
        .iter()
        .filter(|r| matches!(r.state, SessionState::Exited | SessionState::Terminated))
        .skip(RETAIN_TERMINAL_SESSIONS)
    {
        // Never follow paths supplied in a record: delete only generated names
        // in this ledger. Corrupt, unknown, active and legacy records survive.
        if valid_session_id(&record.session_id) {
            let path = session_path(scope, &record.session_id);
            if std::fs::remove_file(path).is_ok() {
                let _ =
                    std::fs::remove_file(scope.logs_dir.join(format!("{}.log", record.session_id)));
            }
        }
    }
}

// ARCH(RUNTIME-IDENTITY): PID checks are conservative liveness observations,
// never permission to kill. Add process creation identity before reattachment
// or stop/restart support; PID reuse can otherwise block a stale ledger.
// ARCH(DETACHED-LOG): direct inherited files keep the game alive after launcher
// exit. The 8 MiB cap and same-length token redaction run only while supervised;
// a detached process cannot be bounded or continuously filtered without a persistent
// owner. Public reads also redact flag-shaped echoes. Do not add an unbounded pipe.

fn append_log_footer(path: &Path, record: &SessionRecord, process_alive: Option<bool>) {
    let Ok(mut file) = OpenOptions::new().append(true).open(path) else {
        return;
    };
    let line = format!(
        "ended_unix_ms: {}\nstate: {}\nexit_code: {}\nreason: {}\nprocess_alive: {}\n",
        record.ended_unix_ms.unwrap_or_default(),
        record.state.as_str(),
        record
            .exit_code
            .map(|code| code.to_string())
            .unwrap_or_else(|| "-".to_string()),
        record.reason.map(SessionEndReason::as_str).unwrap_or("-"),
        process_alive
            .map(|alive| alive.to_string())
            .unwrap_or_else(|| "unknown".to_string())
    );
    let _ = file.write_all(line.as_bytes());
    let _ = file.flush();
}

fn report_to_launch(
    report: &SessionReport,
    prepared: &launch::PreparedLaunch,
    instance_id: &Option<String>,
    started: Instant,
) -> LaunchReport {
    LaunchReport {
        version: prepared.version.clone(),
        game_dir: prepared.game_dir.clone(),
        java: prepared.java.clone(),
        java_major: prepared.java_major,
        java_source: prepared.java_source.clone(),
        main_class: prepared.main_class.clone(),
        classpath_entries: prepared.classpath_entries,
        pid: report.pid,
        state: match report.state {
            SessionState::Started => LaunchState::ProcessStarted,
            SessionState::Exited | SessionState::Terminated | SessionState::Lost => {
                LaunchState::Exited
            }
        },
        exit_code: report.exit_code,
        timed_out: report.reason == Some(SessionEndReason::Timeout),
        elapsed_ms: started.elapsed().as_millis() as u64,
        candidates: prepared.candidates.clone(),
        session_id: Some(report.session_id.clone()),
        instance_id: instance_id.clone().or_else(|| report.instance_id.clone()),
        log_path: Some(report.log_path.clone()),
    }
}

/// Session listing for an instance id.
pub(crate) fn list_instance_sessions(
    config: &AppConfig,
    coordination: &SharedCoordination,
    instance_id: &str,
) -> Result<ListSessionsResponse, CommandError> {
    let data_dir = config.data_dir.as_deref().ok_or_else(|| {
        CommandError::new(
            ErrorCode::InvalidArgument,
            "this service has no data directory; instance sessions require one",
        )
    })?;
    // Session observation only reads the current instance document.
    let instance = instances::load(data_dir, instance_id)?;
    list_sessions(coordination, &SessionScope::for_instance(&instance))
}

/// Session listing for an ad-hoc game directory.
pub(crate) fn list_game_sessions(
    coordination: &SharedCoordination,
    game_dir: &Path,
) -> Result<ListSessionsResponse, CommandError> {
    list_sessions(coordination, &SessionScope::for_game_dir(game_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/runtime");
        std::fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(&base).unwrap_or_else(|_| panic!("create {tag} temp dir"))
    }

    fn dead_pid() -> u32 {
        let mut command = if cfg!(windows) {
            let mut command =
                Command::new(std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string()));
            command.args(["/c", "exit", "0"]);
            command
        } else {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", "exit 0"]);
            command
        };
        let mut child = command.spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        pid
    }

    #[test]
    fn process_exit_overrides_an_unfinished_session_receipt() {
        let dir = temp_dir("pending-receipt");
        let scope = SessionScope::for_game_dir(dir.path());
        let owner_pid = if std::process::id() == 1 { 2 } else { 1 };
        let record = SessionRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: "s-pending".into(),
            instance_id: None,
            pid: 3,
            owner_pid,
            process_created: None,
            owner_created: None,
            handoff: None,
            state: SessionState::Started,
            started_unix_ms: 1,
            ended_unix_ms: None,
            exit_code: None,
            reason: None,
            log_path: PathBuf::from("logs/s-pending.log"),
        };
        for active in [Default::default(), [record.session_id.clone()].into()] {
            for (probe, state, alive) in [
                (ProcessObservation::Alive, SessionState::Started, Some(true)),
                (ProcessObservation::Unknown, SessionState::Started, None),
                (
                    ProcessObservation::Exited,
                    SessionState::Exited,
                    Some(false),
                ),
            ] {
                let report = session_report_with_probe(&scope, &record, &active, |pid| {
                    if pid == owner_pid {
                        ProcessObservation::Alive
                    } else {
                        probe
                    }
                });
                assert_eq!(report.state, state);
                assert_eq!(report.process_alive, alive);
                assert_eq!(report.exit_code, None);
                assert_eq!(report.ended_unix_ms, None);
                assert_eq!(report.reason, None);
            }
        }
        assert_eq!(record.state, SessionState::Started);
    }

    #[cfg(windows)]
    #[test]
    fn exit_code_259_does_not_mean_a_process_is_running() {
        let mut child = Command::new(std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into()))
            .args(["/d", "/c", "exit", "259"])
            .spawn()
            .unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(259));
        // Keep the process handle open while probing: an already-disappeared
        // PID would not exercise the STILL_ACTIVE ambiguity.
        assert_eq!(observe_process(child.id()), ProcessObservation::Exited);
    }

    #[test]
    fn an_instance_and_its_game_directory_share_one_scope_key() {
        let data = temp_dir("scope-key");
        let instance = crate::instances::create(
            data.path(),
            ylmcl_contract::CreateInstanceRequest::new("same tree", "1.20.1"),
        )
        .unwrap();
        let by_instance = SessionScope::for_instance(&instance);
        let by_game_dir = SessionScope::for_game_dir(&instance.game_dir());
        assert_eq!(by_instance.key, by_game_dir.key);
        assert_eq!(by_instance.sessions_dir, by_game_dir.sessions_dir);
        assert_eq!(by_instance.logs_dir, by_game_dir.logs_dir);
        assert_eq!(by_instance.root, by_game_dir.root);
    }

    #[test]
    fn dropping_startup_before_a_process_is_created_releases_the_game_scope() {
        use std::{
            future::{poll_fn, Future},
            task::Poll,
        };

        let runtime = tokio::runtime::Builder::new_current_thread()
            .max_blocking_threads(1)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let data = temp_dir("dropped-launch-before-spawn");
            let service = crate::AppService::new(AppConfig::default()).unwrap();
            let scope = SessionScope::for_game_dir(data.path());
            let request = LaunchRequest::new("1.20.1", data.path().to_owned());
            let (ready, started) = oneshot::channel();
            let (release, hold) = oneshot::channel::<()>();
            let worker = tokio::task::spawn_blocking(move || {
                ready.send(()).unwrap();
                let _ = hold.blocking_recv();
            });
            started.await.unwrap();
            {
                let launching = launch(
                    &service,
                    &service.coordination,
                    request,
                    None,
                    None,
                    crate::java_settings::LaunchJavaMode::Check,
                    None,
                    &|_| {},
                    None,
                );
                tokio::pin!(launching);
                // Planning is queued behind the only blocking worker, after
                // admission but before any process can be created.
                assert!(poll_fn(|cx| Poll::Ready(launching.as_mut().poll(cx)))
                    .await
                    .is_pending());
                assert!(GameWriteGuard::acquire(
                    &service.coordination,
                    scope.clone(),
                    BusyOwner::Config("during launch".into())
                )
                .is_err());
            }
            release.send(()).unwrap();
            worker.await.unwrap();
            GameWriteGuard::acquire(
                &service.coordination,
                scope,
                BusyOwner::Config("after dropped launch".into()),
            )
            .expect("a dropped startup must not leave the game directory busy");
        });
    }

    #[test]
    fn a_submitted_process_start_retains_ownership_without_its_waiter() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .max_blocking_threads(1)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let data = temp_dir("dropped-launch-at-handoff");
            let scope = SessionScope::for_game_dir(data.path());
            let version = data.path().join("versions/1.20.1");
            std::fs::create_dir_all(&version).unwrap();
            std::fs::write(
                version.join("1.20.1.json"),
                br#"{"id":"1.20.1","mainClass":"net.minecraft.client.main.Main","assets":"legacy","type":"release"}"#,
            ).unwrap();
            std::fs::write(version.join("1.20.1.jar"), b"fixture").unwrap();
            let (program, args) = if cfg!(windows) {
                (
                    PathBuf::from(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into())),
                    vec!["/d".into(), "/c".into(), "exit".into(), "0".into()],
                )
            } else {
                (PathBuf::from("/bin/sh"), vec!["-c".into(), "exit 0".into()])
            };
            let service = crate::AppService::new(AppConfig {
                launch_test_hook: Some(crate::LaunchTestHook { program, args }),
                ..AppConfig::default()
            }).unwrap();
            let reached = tokio::sync::Notify::new();
            let (release, hold) = oneshot::channel::<()>();
            let hold = Mutex::new(Some(hold));
            let observe = |stage| {
                if stage == ylmcl_contract::LaunchStage::StartingProcess {
                    let hold = hold.lock().unwrap().take().unwrap();
                    let (ready, started) = std::sync::mpsc::channel();
                    tokio::task::spawn_blocking(move || {
                        ready.send(()).unwrap();
                        let _ = hold.blocking_recv();
                    });
                    // Queue the start transaction behind a known hold, not
                    // behind a sleep or a race with the child executable.
                    started.recv_timeout(Duration::from_secs(5)).unwrap();
                    reached.notify_one();
                }
            };
            let (settled, finished) = oneshot::channel();
            {
                let launching = launch(
                    &service, &service.coordination,
                    LaunchRequest::new("1.20.1", data.path().to_owned()), None, None,
                    crate::java_settings::LaunchJavaMode::Check, Some(DesktopSessionControl::observe(settled).into()), &observe, None,
                );
                tokio::pin!(launching);
                tokio::select! {
                    result = &mut launching => panic!("start was not held: {result:?}"),
                    result = tokio::time::timeout(Duration::from_secs(5), reached.notified()) => {
                        result.unwrap();
                    }
                }
            }
            let owner = BusyOwner::Config("probe dropped waiter".into());
            assert!(GameWriteGuard::acquire(&service.coordination, scope.clone(), owner.clone()).is_err());
            release.send(()).unwrap();
            tokio::time::timeout(Duration::from_secs(6), finished).await.unwrap().unwrap();
            let response = list_sessions(&service.coordination, &scope).unwrap();
            assert_eq!(response.sessions.len(), 1);
            assert_eq!(response.sessions[0].state, SessionState::Exited);
            assert_eq!(response.sessions[0].exit_code, Some(0));
            GameWriteGuard::acquire(&service.coordination, scope, owner).unwrap();
        });
    }

    #[test]
    fn one_scope_has_at_most_one_owner() {
        let dir = temp_dir("scope");
        let scope = SessionScope::for_game_dir(dir.path());
        let coordination = new_coordination();
        let owner = BusyOwner::Session("s-one".to_string());
        acquire_scope(&coordination, &scope, owner.clone()).unwrap();
        let error = acquire_scope(
            &coordination,
            &scope,
            BusyOwner::Session("s-two".to_string()),
        )
        .unwrap_err();
        assert!(error.message.contains("s-one"), "{}", error.message);
        release_scope(&coordination, &scope, &owner);
        acquire_scope(
            &coordination,
            &scope,
            BusyOwner::Session("s-two".to_string()),
        )
        .unwrap();
    }

    #[test]
    fn the_scope_lock_rejects_a_second_file_owner() {
        let dir = temp_dir("file-lock");
        let scope = SessionScope::for_game_dir(dir.path());
        let first = acquire_scope_lease(&scope).unwrap();
        let error = acquire_scope_lease(&scope).unwrap_err();
        assert!(error.message.contains("locked"), "{}", error.message);
        drop(first);
        acquire_scope_lease(&scope).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn the_new_scope_lease_and_older_windows_share_mode_are_mutually_exclusive() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = temp_dir("scope-compatibility");
        let scope = SessionScope::for_game_dir(dir.path());
        let open_legacy = || {
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .share_mode(0)
                .open(&scope.lock_path)
        };
        let modern = acquire_scope_lease(&scope).unwrap();
        assert_eq!(open_legacy().unwrap_err().raw_os_error(), Some(32));
        drop(modern);
        let legacy = open_legacy().unwrap();
        let error = acquire_scope_lease(&scope).unwrap_err();
        assert!(
            error.message.contains("locked by another launcher process"),
            "{error}"
        );
        drop(legacy);
        acquire_scope_lease(&scope).unwrap();
    }

    #[test]
    fn a_started_record_without_its_owner_is_reported_lost_after_a_restart() {
        let dir = temp_dir("lost");
        let scope = SessionScope::for_game_dir(dir.path());
        std::fs::create_dir_all(&scope.sessions_dir).unwrap();
        let pid = dead_pid();
        let record = SessionRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: "s-dead".to_string(),
            instance_id: Some("i-test".to_string()),
            pid,
            owner_pid: pid,
            process_created: None,
            owner_created: None,
            handoff: None,
            state: SessionState::Started,
            started_unix_ms: 1,
            ended_unix_ms: None,
            exit_code: None,
            reason: None,
            log_path: PathBuf::from("logs/s-dead.log"),
        };
        std::fs::write(
            session_path(&scope, "s-dead"),
            serde_json::to_vec_pretty(&record).unwrap(),
        )
        .unwrap();

        let response = list_sessions(&new_coordination(), &scope).unwrap();
        assert!(response.issues.is_empty(), "{:?}", response.issues);
        assert_eq!(response.sessions.len(), 1);
        let report = &response.sessions[0];
        assert_eq!(report.state, SessionState::Lost);
        assert_eq!(report.reason, Some(SessionEndReason::LauncherLost));
        assert_eq!(report.process_alive, Some(false));
        assert_eq!(report.exit_code, None);
        assert!(!report.owned_by_this_process);
        assert_eq!(report.instance_id.as_deref(), Some("i-test"));
    }

    #[test]
    fn an_unreadable_session_record_is_preserved_and_reported() {
        let dir = temp_dir("bad-session");
        let scope = SessionScope::for_game_dir(dir.path());
        std::fs::create_dir_all(&scope.sessions_dir).unwrap();
        let path = scope.sessions_dir.join("s-bad.json");
        let bytes = br#"{"schema_version":999,"session_id":"s-bad","pid":1,"owner_pid":1,"state":"started","started_unix_ms":1,"log_path":"logs/s-bad.log"}"#;
        std::fs::write(&path, bytes).unwrap();

        let response = list_sessions(&new_coordination(), &scope).unwrap();
        assert!(response.sessions.is_empty());
        assert_eq!(response.issues.len(), 1);
        assert!(response.issues[0]
            .message
            .contains("unknown schema_version 999"));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let error = ensure_previous_session_is_settled(&new_coordination(), &scope).unwrap_err();
        assert!(
            error.message.contains("unreadable session record"),
            "{}",
            error.message
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_newer_dead_session_cannot_hide_an_older_running_process() {
        let dir = temp_dir("overlapping-history");
        let scope = SessionScope::for_game_dir(dir.path());
        std::fs::create_dir_all(&scope.sessions_dir).unwrap();
        let mut dead = Command::new(std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into()))
            .args(["/d", "/c", "exit", "0"])
            .spawn()
            .unwrap();
        dead.wait().unwrap();
        // Retain the exited handle to make this fixture independent of PID reuse.
        for (session_id, pid, started_unix_ms) in [
            ("s-newer-dead", dead.id(), 2),
            ("s-older-live", std::process::id(), 1),
        ] {
            let record = SessionRecord {
                schema_version: SESSION_SCHEMA_VERSION,
                session_id: session_id.into(),
                instance_id: None,
                pid,
                owner_pid: std::process::id(),
                process_created: None,
                owner_created: None,
                handoff: None,
                state: SessionState::Started,
                started_unix_ms,
                ended_unix_ms: None,
                exit_code: None,
                reason: None,
                log_path: PathBuf::from(format!("logs/{session_id}.log")),
            };
            std::fs::write(
                session_path(&scope, session_id),
                serde_json::to_vec(&record).unwrap(),
            )
            .unwrap();
        }
        let error = ensure_previous_session_is_settled(&new_coordination(), &scope).unwrap_err();
        assert!(error.message.contains("s-older-live"), "{error}");
    }
}
