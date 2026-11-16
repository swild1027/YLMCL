//! Owned runtime sessions and the install/run exclusion around one instance.
//!
//! A session outlives the call that started it: the child process, a durable
//! record and a log file belong to one session id. The record names the
//! instance, the launcher process that owned it, the game pid, the lifecycle
//! state and the exit facts. After a restart the record is still readable; the
//! launcher reports `lost` instead of pretending it still owns the process.
//!
//! Exclusion is both in-process and on disk: a coordination map rejects a
//! second owner inside this process, and a share-mode-zero lock file rejects
//! another launcher process. A previous session whose process may still be
//! running also blocks new work on the same instance.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
#[cfg(test)]
use std::process::Command;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::oneshot;
use ylmcl_contract::{
    CommandError, ErrorCode, InstanceIssue, LaunchReport, LaunchRequest, LaunchState,
    ListSessionsResponse, SessionEndReason, SessionReport, SessionState, VersionSettingsOverrides,
};
use ylmcl_storage::write_atomic;

use crate::auth_service::LaunchIdentity;
use crate::instances::{self, LoadedInstance};
use crate::launch::{self, LaunchSpec};
use crate::launch_settings;
use crate::AppConfig;

const SESSION_SCHEMA_VERSION: u32 = 1;
const SESSION_FILE_SUFFIX: &str = ".json";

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
    _lock: ScopeLock,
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

pub(crate) fn acquire_scope(
    coordination: &SharedCoordination,
    scope: &SessionScope,
    owner: BusyOwner,
) -> Result<(), CommandError> {
    let mut state = coordination.lock().expect("coordination lock");
    if let Some(entry) = state.busy.get(&scope.key) {
        return Err(conflict(scope, &entry.owner));
    }
    let lock = ScopeLock::acquire(scope, &owner)?;
    state
        .busy
        .insert(scope.key.clone(), BusyEntry { owner, _lock: lock });
    Ok(())
}

/// Release only when the caller is still the recorded owner. A stale session
/// monitor cannot release a newer install or session.
pub(crate) fn release_scope(
    coordination: &SharedCoordination,
    scope: &SessionScope,
    expected: &BusyOwner,
) {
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

/// Lexical ownership for short operations, including an async operation dropped
/// while waiting for the network. Long-lived jobs keep their existing owner.
pub(crate) struct ScopeGuard {
    coordination: SharedCoordination,
    scope: SessionScope,
    owner: BusyOwner,
}

impl ScopeGuard {
    pub(crate) fn owns(&self, scope: &SessionScope) -> bool {
        self.scope.key == scope.key
    }
    pub(crate) fn acquire(
        coordination: &SharedCoordination,
        scope: SessionScope,
        owner: BusyOwner,
    ) -> Result<Self, CommandError> {
        acquire_scope(coordination, &scope, owner.clone())?;
        Ok(Self {
            coordination: Arc::clone(coordination),
            scope,
            owner,
        })
    }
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

#[derive(Debug)]
struct ScopeLock {
    _file: File,
}

impl ScopeLock {
    fn acquire(scope: &SessionScope, owner: &BusyOwner) -> Result<Self, CommandError> {
        let path = scope.lock_path.clone();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                io_error("create the scope lock directory", parent, error.to_string())
            })?;
        }
        let mut file = match open_exclusive(&path) {
            Ok(file) => file,
            Err(error) if is_busy_error(&error) => {
                return Err(CommandError::new(
                    ErrorCode::InvalidArgument,
                    format!(
                        "instance scope {} is locked by another launcher process; installs and runs on one instance cannot overlap",
                        scope.label()
                    ),
                ))
            }
            Err(error) => {
                return Err(io_error("open the scope lock", &path, error.to_string()));
            }
        };
        let info = serde_json::json!({
            "pid": std::process::id(),
            "owner": owner.describe(),
            "started_unix_ms": now_unix_ms(),
        });
        if let Err(error) = file
            .set_len(0)
            .and_then(|_| file.write_all(info.to_string().as_bytes()))
            .and_then(|_| file.flush())
        {
            return Err(io_error("write the scope lock", &path, error.to_string()));
        }
        Ok(Self { _file: file })
    }
}

#[cfg(windows)]
fn open_exclusive(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(path)
}

#[cfg(unix)]
fn open_exclusive(path: &Path) -> std::io::Result<File> {
    use std::os::fd::AsRawFd;

    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;
    extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }

    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    // The kernel releases this advisory lock when the handle closes, so a
    // crashed launcher cannot leave a lock that another process has to guess
    // about (and two reclaimers cannot delete each other's fresh lock).
    let result = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
    if result == 0 {
        Ok(file)
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn is_busy_error(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::WouldBlock
    ) || matches!(
        error.raw_os_error(),
        Some(32) | Some(33) | Some(11) | Some(35)
    )
}

fn io_error(action: &str, path: &Path, detail: String) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!("cannot {action} {}: {detail}", path.display()),
    )
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(windows)]
mod windows_process {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut c_void;
        fn GetExitCodeProcess(process: *mut c_void, exit_code: *mut u32) -> i32;
        fn CloseHandle(object: *mut c_void) -> i32;
    }

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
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
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            let code = std::io::Error::last_os_error().raw_os_error();
            return if code == Some(ERROR_INVALID_PARAMETER) {
                Observation::Exited
            } else {
                Observation::Unknown
            };
        }
        let mut exit_code = 0_u32;
        let ok = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
        unsafe {
            CloseHandle(handle);
        }
        if ok == 0 {
            Observation::Unknown
        } else if exit_code == STILL_ACTIVE {
            Observation::Alive
        } else {
            Observation::Exited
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
    #[serde(default)]
    log_path: PathBuf,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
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

async fn write_session(scope: &SessionScope, record: &SessionRecord) -> Result<(), CommandError> {
    tokio::fs::create_dir_all(&scope.sessions_dir)
        .await
        .map_err(|error| {
            io_error(
                "create the session directory",
                &scope.sessions_dir,
                error.to_string(),
            )
        })?;
    let bytes = serde_json::to_vec_pretty(record).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode session {}: {error}", record.session_id),
        )
    })?;
    let path = session_path(scope, &record.session_id);
    write_atomic(&path, &bytes)
        .await
        .map_err(|error| io_error("write the session record", &path, error.to_string()))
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
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
        .collect();
    paths.sort();
    for path in paths {
        let parsed = std::fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| {
                serde_json::from_slice::<Value>(&bytes).map_err(|error| error.to_string())
            });
        let value = match parsed {
            Ok(value) => value,
            Err(error) => {
                issues.push(InstanceIssue {
                    path,
                    message: format!("session record is not valid JSON ({error}); left unchanged"),
                });
                continue;
            }
        };
        let schema = value
            .get("schema_version")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if schema > SESSION_SCHEMA_VERSION as u64 {
            issues.push(InstanceIssue {
                path,
                message: format!(
                    "session record uses unknown schema_version {schema}; left unchanged"
                ),
            });
            continue;
        }
        let record: SessionRecord = match serde_json::from_value(value) {
            Ok(record) => record,
            Err(error) => {
                issues.push(InstanceIssue {
                    path,
                    message: format!(
                        "session record does not match schema {SESSION_SCHEMA_VERSION} ({error}); left unchanged"
                    ),
                });
                continue;
            }
        };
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
    let owned = active.contains(&record.session_id);
    let mut state = record.state;
    let mut reason = record.reason;
    let mut process_alive = match record.state {
        SessionState::Started if owned => Some(true),
        SessionState::Started => None,
        SessionState::Exited | SessionState::Terminated => Some(false),
        SessionState::Lost => observe_alive(record.pid),
    };
    if record.state == SessionState::Started && !owned {
        // A record left behind by a previous launcher is not a live handle.
        // When its owner is still alive it belongs to another launcher; when
        // the owner is gone this launcher lost ownership.
        let owner = if record.owner_pid == std::process::id() {
            ProcessObservation::Exited
        } else {
            observe_process(record.owner_pid)
        };
        match owner {
            ProcessObservation::Alive => {
                process_alive = observe_alive(record.pid);
            }
            ProcessObservation::Exited | ProcessObservation::Unknown => {
                state = SessionState::Lost;
                reason = Some(SessionEndReason::LauncherLost);
                process_alive = observe_alive(record.pid);
            }
        }
    }
    SessionReport {
        session_id: record.session_id.clone(),
        instance_id: record
            .instance_id
            .clone()
            .or_else(|| scope.instance_id.clone()),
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
    match observe_process(pid) {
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
            .map(|record| derive_report(scope, record, &active))
            .collect(),
        issues,
    })
}

pub(crate) fn ensure_previous_session_is_settled(
    coordination: &SharedCoordination,
    scope: &SessionScope,
) -> Result<(), CommandError> {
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
    let Some(latest) = records
        .iter()
        .find(|record| matches!(record.state, SessionState::Started | SessionState::Lost))
    else {
        return Ok(());
    };
    let report = derive_report(scope, latest, &active);
    match report.state {
        SessionState::Started if !report.owned_by_this_process => Err(CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "instance scope {} is still owned by session {} from launcher process {}; wait for it to finish",
                scope.label(),
                report.session_id,
                report.owner_pid
            ),
        )),
        SessionState::Started => Err(CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "instance scope {} already has running session {}",
                scope.label(),
                report.session_id
            ),
        )),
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
            )),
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

struct LaunchTarget {
    scope: SessionScope,
    instance: Option<LoadedInstance>,
    spec: LaunchSpec,
}

fn resolve_target(
    config: &AppConfig,
    request: &LaunchRequest,
    identity: Option<&LaunchIdentity>,
    settings: VersionSettingsOverrides,
) -> Result<LaunchTarget, CommandError> {
    let account_type = match identity {
        Some(who) if who.injector.is_some() => "littleskin",
        Some(_) => "microsoft",
        None => "offline",
    };
    if let Some(instance_id) = request.instance_id.as_deref() {
        let data_dir = config.data_dir.as_deref().ok_or_else(|| {
            CommandError::new(
                ErrorCode::InvalidArgument,
                "this service has no data directory; instance launches require one",
            )
        })?;
        let registry = instances::find(data_dir, instance_id)?;
        let instance = registry
            .find(instance_id)
            .expect("find returned a registry containing the instance")
            .clone();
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
        let memory_mb = launch_settings::memory_mb(
            request.memory_mb,
            settings.memory,
            instance.document.memory_mb,
        )?;
        let java = request.java.clone().or_else(|| {
            crate::java_settings::configured_path(&settings, instance.document.java.as_ref())
        });
        let scope = SessionScope::for_instance(&instance);
        Ok(LaunchTarget {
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
                access_token: identity.map(|who| who.access_token.clone()),
                account_type: account_type.to_owned(),
                authlib_injector: identity.and_then(|who| who.injector.clone()),
                client_id: identity.map(|who| who.client_id.clone()),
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
                memory_mb: request.memory_mb.unwrap_or(4096),
                uuid: identity.map(|who| who.player_uuid.clone()),
                access_token: identity.map(|who| who.access_token.clone()),
                account_type: account_type.to_owned(),
                authlib_injector: identity.and_then(|who| who.injector.clone()),
                client_id: identity.map(|who| who.client_id.clone()),
                xuid: identity.and_then(|who| who.xuid.clone()),
                isolation: None,
                java: request.java.clone(),
                settings: Default::default(),
            },
        })
    }
}

pub(crate) async fn launch(
    service: &crate::AppService,
    coordination: &SharedCoordination,
    request: LaunchRequest,
    identity: Option<&LaunchIdentity>,
    settings: VersionSettingsOverrides,
    java_mode: crate::java_settings::LaunchJavaMode,
) -> Result<LaunchReport, CommandError> {
    let config = &service.config;
    if let Some(timeout) = request.timeout_ms {
        if Instant::now()
            .checked_add(std::time::Duration::from_millis(timeout))
            .is_none()
        {
            return Err(CommandError::invalid_argument("timeout is too large"));
        }
    }
    let target = resolve_target(config, &request, identity, settings)?;
    let scope = target.scope.clone();
    let started = Instant::now();
    let session_id = new_session_id(&scope);
    let owner = BusyOwner::Session(session_id.clone());
    acquire_scope(coordination, &scope, owner.clone())?;
    match launch_owned(
        service,
        coordination,
        target,
        session_id,
        owner.clone(),
        started,
        request.wait,
        request.timeout_ms,
        java_mode,
    )
    .await
    {
        Ok(report) => Ok(report),
        Err(error) => {
            release_scope(coordination, &scope, &owner);
            Err(error)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn launch_owned(
    service: &crate::AppService,
    coordination: &SharedCoordination,
    mut target: LaunchTarget,
    session_id: String,
    owner: BusyOwner,
    started: Instant,
    wait: bool,
    timeout_ms: Option<u64>,
    java_mode: crate::java_settings::LaunchJavaMode,
) -> Result<LaunchReport, CommandError> {
    use crate::java_settings::LaunchJavaMode;
    let config = &service.config;
    ensure_previous_session_is_settled(coordination, &target.scope)?;
    prune_terminal_sessions(&target.scope);
    if let Some(instance) = &target.instance {
        let isolation = instance.isolation_override()?;
        target.spec.isolation = isolation.or_else(|| instance.effective_isolation());
        target.spec.local_writable_dir = instance
            .preserves_existing_layout()
            .then(|| instance.writable_game_dir(&target.spec.version, isolation));
    }
    let prepared_config = config.clone();
    let prepared_spec = target.spec.clone();
    let plan = tokio::task::spawn_blocking(move || launch::plan(&prepared_config, &prepared_spec))
        .await
        .map_err(crate::java::error)??;
    let selected = if config.launch_test_hook.is_some() {
        None
    } else {
        let c = config.clone();
        let explicit = target.spec.java.clone();
        let major = plan.java_major;
        let compatible = plan.compatible_java_majors.clone();
        let selection = tokio::task::spawn_blocking(move || {
            let selected = crate::java::select_for(
                &c,
                explicit.as_deref(),
                major,
                &compatible,
                java_mode == LaunchJavaMode::Force,
            );
            if java_mode == LaunchJavaMode::ReplaceMissing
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
            Err(e)
                if e.code == ErrorCode::JavaNotFound
                    && config.data_dir.is_some()
                    && matches!(
                        java_mode,
                        LaunchJavaMode::Download | LaunchJavaMode::ReplaceMissing
                    ) =>
            {
                let runtime = service.ensure_launch_java(major).await?;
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
    let java_lease = if let Some((path, ..)) = &selected {
        crate::java::runtime_lease(config.data_dir.as_deref(), path)?
    } else {
        None
    };
    let c = config.clone();
    let spec = target.spec.clone();
    let prepared =
        tokio::task::spawn_blocking(move || launch::prepare_from_plan(&c, &spec, plan, selected))
            .await
            .map_err(crate::java::error)??;
    if target.instance.is_some() {
        tokio::fs::create_dir_all(&prepared.game_dir)
            .await
            .map_err(|error| {
                io_error(
                    "create the game working directory",
                    &prepared.game_dir,
                    error.to_string(),
                )
            })?;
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
    if let Some(script) = &target.spec.settings.pre_launch_command {
        launch::run_pre_launch_command(script, &prepared.game_dir, &log_path, &stdout, &stderr)
            .await?;
    }
    let mut command = launch::game_command(&prepared.program);
    command.args(&prepared.args);
    command.current_dir(&prepared.game_dir);
    command.stdin(Stdio::null());
    command.stdout(Stdio::from(stdout));
    command.stderr(Stdio::from(stderr));
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot start {}: {error}", prepared.program.display()),
            ))
        }
    };
    let pid = child.id();
    let record = SessionRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: session_id.clone(),
        instance_id: target.scope.instance_id.clone(),
        pid,
        owner_pid: std::process::id(),
        state: SessionState::Started,
        started_unix_ms: now_unix_ms(),
        ended_unix_ms: None,
        exit_code: None,
        reason: None,
        log_path: log_path
            .strip_prefix(&target.scope.root)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| PathBuf::from("logs").join(format!("{session_id}.log"))),
        extra: BTreeMap::new(),
    };
    if let Err(error) = write_session(&target.scope, &record).await {
        let mut child = child;
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    drop(log_file);

    let (sender, receiver) = if wait {
        let (sender, receiver) = oneshot::channel();
        (Some(sender), Some(receiver))
    } else {
        (None, None)
    };
    let monitor_scope = target.scope.clone();
    let monitor_coordination = Arc::clone(coordination);
    let monitor_owner = owner.clone();
    let monitor_record = record.clone();
    let monitor_log = log_path.clone();
    let monitor_secrets = launch_secrets(&prepared.args);
    #[cfg(windows)]
    let window_title = target.spec.settings.window_title.as_deref().map(|title| {
        title
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    });
    tokio::spawn(async move {
        let _java_lease = java_lease;
        monitor_session(
            child,
            monitor_scope,
            monitor_record,
            monitor_coordination,
            monitor_owner,
            monitor_log,
            monitor_secrets,
            #[cfg(windows)]
            window_title,
            if wait { timeout_ms } else { None },
            sender,
        )
        .await;
    });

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
            // A fast JVM may already have exited; read the monitor's durable state.
            let latest = read_session_records(&target.scope)?
                .0
                .into_iter()
                .find(|r| r.session_id == record.session_id)
                .unwrap_or(record.clone());
            derive_report(&target.scope, &latest, &active_session_ids(coordination))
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
        .create(true)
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
    file.write_all(header.as_bytes())
        .and_then(|_| file.flush())
        .map_err(|error| io_error("write the session log header", &path, error.to_string()))?;
    Ok(path)
}

#[allow(clippy::too_many_arguments)]
async fn monitor_session(
    mut child: Child,
    scope: SessionScope,
    mut record: SessionRecord,
    coordination: SharedCoordination,
    owner: BusyOwner,
    log_path: PathBuf,
    secrets: Vec<String>,
    #[cfg(windows)] window_title: Option<Vec<u16>>,
    timeout_ms: Option<u64>,
    sender: Option<oneshot::Sender<SessionReport>>,
) {
    let outcome = {
        let waiting = launch::wait_for_exit(&mut child, timeout_ms);
        tokio::pin!(waiting);
        let mut ticker = tokio::time::interval(Duration::from_secs(1));
        let mut title_tick = tokio::time::interval(Duration::from_millis(250));
        title_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        #[cfg(not(windows))]
        let window_title: Option<Vec<u16>> = None;
        loop {
            tokio::select! {
                result = &mut waiting => break result,
                _ = title_tick.tick(), if window_title.is_some() => {
                    #[cfg(windows)]
                    launch::set_game_window_title(record.pid, window_title.as_deref().expect("title tick enabled"));
                },
                _ = ticker.tick() => {
                    cap_session_log(&log_path);
                    if let Err(error) = redact_session_log(&log_path, &secrets) {
                        eprintln!("session log redaction failed: {error}");
                    }
                },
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
            eprintln!(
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
    record.state = state;
    record.reason = reason;
    record.exit_code = exit_code;
    record.ended_unix_ms = Some(now_unix_ms());
    if let Err(error) = write_session(&scope, &record).await {
        eprintln!(
            "session {} could not persist its terminal state: {error}",
            record.session_id
        );
    }
    cap_session_log(&log_path);
    if let Err(error) = redact_session_log(&log_path, &secrets) {
        eprintln!("session log redaction failed: {error}");
    }
    append_log_footer(&log_path, &record, process_alive);
    prune_terminal_sessions(&scope);
    release_scope(&coordination, &scope, &owner);
    let active = active_session_ids(&coordination);
    let report = derive_report(&scope, &record, &active);
    if let Some(sender) = sender {
        let _ = sender.send(report);
    }
}

/// Only launcher-owned stdout/stderr. Game/world logs are never pruned here.
const MAX_SESSION_LOG_BYTES: u64 = 8 * 1024 * 1024;
const RETAIN_TERMINAL_SESSIONS: usize = 8;
fn cap_session_log(path: &Path) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_SESSION_LOG_BYTES) {
        if let Ok(mut file) = OpenOptions::new().write(true).open(path) {
            if file.set_len(0).is_ok() {
                let _ = file.write_all(b"[launcher: older session output truncated at 8 MiB]\n");
            }
        }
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

fn redact_session_log(path: &Path, secrets: &[String]) -> std::io::Result<()> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let mut original = Vec::new();
    file.read_to_end(&mut original)?;
    let redacted = redact_bytes(&original, secrets);
    if redacted != original {
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&redacted)?;
        file.flush()?;
    }
    Ok(())
}

pub(crate) fn redact_log_for_display(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&redact_bytes(bytes, &[])).into_owned()
}

fn redact_bytes(original: &[u8], secrets: &[String]) -> Vec<u8> {
    let mut bytes = original.to_vec();
    for secret in secrets.iter().filter(|secret| secret.len() >= 8) {
        replace_bytes(&mut bytes, secret.as_bytes(), b'*');
    }
    for flag in [
        b"--accessToken".as_slice(),
        b"--access_token".as_slice(),
        b"--auth_session".as_slice(),
    ] {
        let mut cursor = 0;
        while cursor < bytes.len() {
            let Some(relative) = find_bytes(&bytes[cursor..], flag) else {
                break;
            };
            let flag_start = cursor + relative;
            let mut start = flag_start + flag.len();
            while start < bytes.len() && matches!(bytes[start], b' ' | b'\t' | b'=' | b'"') {
                start += 1;
            }
            let mut end = start;
            while end < bytes.len()
                && !matches!(bytes[end], b' ' | b'\t' | b'\r' | b'\n' | b',' | b'"')
            {
                end += 1;
            }
            if end > start {
                bytes[start..end].fill(b'*');
            }
            cursor = end.max(flag_start + flag.len());
        }
    }
    bytes
}

fn replace_bytes(bytes: &mut [u8], needle: &[u8], replacement: u8) {
    if needle.is_empty() {
        return;
    }
    let mut cursor = 0;
    while cursor + needle.len() <= bytes.len() {
        let Some(relative) = find_bytes(&bytes[cursor..], needle) else {
            return;
        };
        let start = cursor + relative;
        bytes[start..start + needle.len()].fill(replacement);
        cursor = start + needle.len();
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn prune_terminal_sessions(scope: &SessionScope) {
    let Ok((records, _)) = read_session_records(scope) else {
        return;
    };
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
    let registry = instances::find(data_dir, instance_id)?;
    let instance = registry
        .find(instance_id)
        .expect("find returned a registry containing the instance");
    list_sessions(coordination, &SessionScope::for_instance(instance))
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
        let first = ScopeLock::acquire(&scope, &BusyOwner::Install("j-1".to_string())).unwrap();
        let error = ScopeLock::acquire(&scope, &BusyOwner::Session("s-1".to_string())).unwrap_err();
        assert!(error.message.contains("locked"), "{}", error.message);
        drop(first);
        ScopeLock::acquire(&scope, &BusyOwner::Session("s-2".to_string())).unwrap();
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
            state: SessionState::Started,
            started_unix_ms: 1,
            ended_unix_ms: None,
            exit_code: None,
            reason: None,
            log_path: PathBuf::from("logs/s-dead.log"),
            extra: BTreeMap::new(),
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
        let bytes = br#"{"schema_version":999,"session_id":"s-bad"}"#;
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
}

#[cfg(test)]
mod log_bound_tests {
    use super::*;

    fn temp_dir() -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/runtime");
        std::fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(&base).unwrap()
    }

    #[test]
    fn capped_output_can_continue_appending() {
        let dir = temp_dir();
        let path = dir.path().join("owned.log");
        let mut writer = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_SESSION_LOG_BYTES + 1)
            .unwrap();
        cap_session_log(&path);
        writer.write_all(b"new output").unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() < 1024);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .ends_with("new output"));
    }

    #[test]
    fn game_output_redaction_masks_secrets_and_flag_echoes_without_resizing() {
        let original = b"MC-SECRET --accessToken OTHER-SECRET\n";
        let redacted = redact_bytes(original, &["MC-SECRET".to_string()]);
        assert_eq!(redacted.len(), original.len());
        let text = String::from_utf8(redacted).unwrap();
        assert!(!text.contains("MC-SECRET"), "{text}");
        assert!(!text.contains("OTHER-SECRET"), "{text}");
        assert!(text.contains("--accessToken"), "{text}");
    }

    #[test]
    fn redacted_log_files_accept_later_output_at_the_same_length() {
        let dir = temp_dir();
        let path = dir.path().join("redacted.log");
        std::fs::write(&path, b"MC-SECRET").unwrap();
        redact_session_log(&path, &["MC-SECRET".to_string()]).unwrap();
        let mut writer = OpenOptions::new().append(true).open(&path).unwrap();
        writer.write_all(b"\nnew output").unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len(), b"MC-SECRET\nnew output".len());
        assert!(!String::from_utf8_lossy(&bytes).contains("MC-SECRET"));
        assert!(bytes.ends_with(b"new output"));
    }
}
