//! The existing Job is the execution and terminal owner. This module stores
//! recipes and projects Jobs for reconnect/restart. It never commits an install.
use crate::{
    job::{ControlMode, Job, JobOutcome},
    AppService,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};
use ylmcl_contract::{
    CommandError, DownloadAttempt, DownloadExecutionDetails, DownloadRecipe, DownloadStage,
    DownloadStageState as StageState, DownloadTaskSnapshot, DownloadTaskState as State,
    DownloadTaskSummary, ErrorCode, PackImportUpdate, StartInstallRequest,
};
use ylmcl_orchestrator::{InstallEvent, InstallState};

mod publication;
use publication::PublicationIntent;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct TaskRecord<R = Arc<Value>> {
    recipe: DownloadRecipe,
    schema_version: u32,
    facts: TaskFacts<R>,
    prepared_result: Option<R>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    publication_intent: Option<PublicationIntent>,
    #[serde(skip)]
    path: Option<PathBuf>,
    #[serde(skip)]
    live: bool,
    cancel_requested: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    creation: Option<crate::install_request::Creation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prepared_withdrawal: Option<crate::modpack::PreparedWithdrawal>,
    owned_instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pack_root: Option<crate::storage_center::Location>,
    cache: Option<PathBuf>,
    #[serde(skip)]
    foreign: bool,
    #[serde(skip)]
    foreign_reason: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct TaskFacts<R = Arc<Value>> {
    execution: DownloadExecutionDetails,
    task_id: String,
    execution_id: String,
    attempt: u32,
    kind: String,
    title: String,
    instance_id: Option<String>,
    created_unix_ms: u64,
    updated_unix_ms: u64,
    state: State,
    phase: String,
    stages: Vec<DownloadStage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cache_hits: Option<u64>,
    network_bytes: u64,
    verified_bytes: Option<u64>,
    total_bytes: Option<u64>,
    total_bytes_complete: bool,
    error: Option<CommandError>,
    result: Option<R>,
    source_page: Option<String>,
    previous_attempts: Vec<DownloadAttempt>,
}
impl<R> TaskFacts<R> {
    fn summary(&self) -> DownloadTaskSummary {
        DownloadTaskSummary {
            task_id: self.task_id.clone(),
            execution_id: self.execution_id.clone(),
            kind: self.kind.clone(),
            title: self.title.clone(),
            instance_id: self.instance_id.clone(),
            created_unix_ms: self.created_unix_ms,
            state: self.state,
            phase: self.phase.clone(),
        }
    }
}

impl TaskFacts {
    fn into_snapshot(self) -> DownloadTaskSnapshot {
        // Older receipts also identify how the saved file was verified.
        // Never substitute bytes received (a cache hit may receive none).
        let verified_bytes = if self.kind == "url" && self.state == State::Succeeded {
            self.result.as_deref().and_then(|value| {
                let result = ylmcl_contract::UrlDownloadResult::deserialize(value).ok()?;
                use ylmcl_contract::UrlVerification::*;
                match result.verification {
                    ProvidedChecksum | SourceChecksum => Some(result.bytes),
                    LocalFingerprint => None,
                }
            })
        } else {
            self.verified_bytes
        };
        DownloadTaskSnapshot {
            required_files: Vec::new(),
            file_feedback: None,
            execution: self.execution,
            task_id: self.task_id,
            execution_id: self.execution_id,
            attempt: self.attempt,
            kind: self.kind,
            title: self.title,
            instance_id: self.instance_id,
            created_unix_ms: self.created_unix_ms,
            updated_unix_ms: self.updated_unix_ms,
            state: self.state,
            phase: self.phase,
            stages: self.stages,
            cache_hits: self.cache_hits,
            network_bytes: self.network_bytes,
            verified_bytes,
            total_bytes: self.total_bytes,
            total_bytes_complete: self.total_bytes_complete,
            error: self.error,
            result: self.result.map(Arc::unwrap_or_clone),
            source_page: self.source_page,
            previous_attempts: self.previous_attempts,
            can_pause: false,
            can_resume: false,
            can_cancel: false,
            can_retry: false,
            control_reason: None,
            persistence_error: None,
        }
    }
}

impl TaskRecord {
    fn check_prepared_target(
        &self,
        data: &Path,
        instance: &crate::instances::LoadedInstance,
    ) -> Result<(), CommandError> {
        if let Some(root) = &self.pack_root {
            if instance.dir != root.pack_root(data)?.join(instance.id()) {
                return Err(error("整合包安装目标与原候选位置不一致。"));
            }
        }
        if let Some(result) = &self.prepared_result {
            let original = &result["imported"]["instance"]["game_dir"];
            if let Some(path) = original.as_str() {
                if instance.game_dir() != Path::new(path) {
                    return Err(error("整合包游戏目录已改变，未继续安装。"));
                }
            }
        }
        Ok(())
    }

    fn needs_reconciliation(&self) -> bool {
        is_active(self.facts.state)
            || (self.publication_intent.is_some() && self.facts.state != State::Succeeded)
    }
    pub(crate) fn release_instance(&mut self) {
        self.owned_instance = None;
        self.prepared_withdrawal = None;
        self.creation = None;
    }
}

#[derive(Default)]
pub(crate) struct Tasks {
    jobs: Mutex<TaskIndex>,
    active: Arc<ActiveTasks>,
    history_root: Option<PathBuf>,
    history_issues: std::sync::OnceLock<Vec<CommandError>>,
}

/// Registration owns both lookup and chronology. They change under one lock;
/// reading a history page never builds and sorts all the task summaries.
#[derive(Default)]
struct TaskIndex {
    by_id: BTreeMap<Arc<str>, TaskEntry>,
    order: std::collections::BTreeSet<(u64, Arc<str>)>,
}

impl TaskIndex {
    fn get(&self, id: &str) -> Option<&TaskEntry> {
        self.by_id.get(id)
    }

    fn insert(&mut self, id: String, entry: TaskEntry) {
        let created = entry.created_at();
        let id = if let Some((key, old)) = self.by_id.get_key_value(id.as_str()) {
            let key = key.clone();
            let previous = old.created_at();
            if previous != created {
                self.order.remove(&(previous, key.clone()));
            }
            key
        } else {
            Arc::<str>::from(id)
        };
        self.by_id.insert(id.clone(), entry);
        self.order.insert((created, id));
    }

    fn remove(&mut self, id: &str) {
        if let Some((id, entry)) = self.by_id.remove_entry(id) {
            self.order.remove(&(entry.created_at(), id));
        }
    }

    fn page(&self, offset: usize, count: usize) -> (Vec<DownloadTaskSummary>, Option<usize>) {
        let mut history = self
            .order
            .iter()
            .rev()
            .map(|(_, id)| &self.by_id[id])
            .filter(|entry| entry.in_history())
            .skip(offset);
        let page = history
            .by_ref()
            .take(count)
            .map(TaskEntry::summary)
            .collect();
        (page, history.next().map(|_| offset.saturating_add(count)))
    }
}

#[derive(Clone)]
enum TaskEntry {
    Live(Arc<Job>),
    Stored(Arc<TaskRecord>),
    Succeeded {
        summary: DownloadTaskSummary,
        path: PathBuf,
        completed_here: bool,
    },
}

impl TaskEntry {
    fn is_install_for(&self, instance: &str) -> bool {
        let matches = |record: &TaskRecord| {
            record.facts.instance_id.as_deref() == Some(instance)
                && matches!(&record.recipe, DownloadRecipe::Install(request)
                    if request.instance_id() == Some(instance))
        };
        match self {
            Self::Stored(r) => matches(r),
            Self::Live(job) => job
                .task_record
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(matches),
            Self::Succeeded { summary, .. } => {
                summary.kind == "install" && summary.instance_id.as_deref() == Some(instance)
            }
        }
    }

    fn created_at(&self) -> u64 {
        match self {
            Self::Live(job) => {
                job.task_record
                    .lock()
                    .unwrap()
                    .as_ref()
                    .expect("registered task")
                    .facts
                    .created_unix_ms
            }
            Self::Stored(record) => record.facts.created_unix_ms,
            Self::Succeeded { summary, .. } => summary.created_unix_ms,
        }
    }

    fn in_history(&self) -> bool {
        match self {
            Self::Live(job) => {
                let record = job.task_record.lock().unwrap();
                let record = record.as_ref().expect("registered task");
                // For an active record, task_summary can only refine Running
                // to Paused or Cancelling; these are all still active.
                !is_active(record.facts.state)
                    && !(record.facts.state == State::Cancelled
                        && record.cancel_requested
                        && record.path.is_none())
            }
            Self::Stored(_) | Self::Succeeded { .. } => true,
        }
    }

    fn restored(record: TaskRecord) -> Self {
        if record.facts.state == State::Succeeded {
            if let Some(path) = &record.path {
                return Self::Succeeded {
                    summary: record.facts.summary(),
                    path: path.clone(),
                    completed_here: false,
                };
            }
        }
        Self::Stored(Arc::new(record))
    }

    fn job(&self) -> Result<Arc<Job>, CommandError> {
        let record = match self {
            Self::Live(job) => return Ok(Arc::clone(job)),
            Self::Stored(record) => (**record).clone(),
            Self::Succeeded {
                summary,
                path,
                completed_here,
            } => read_completed_record(summary, path, *completed_here)?,
        };
        let job = Arc::new(Job::new(
            record.facts.task_id.clone(),
            PathBuf::new(),
            record.facts.title.clone(),
        ));
        if matches!(
            self,
            Self::Succeeded {
                completed_here: true,
                ..
            }
        ) {
            let result = record
                .facts
                .result
                .as_ref()
                .expect("validated local completion");
            job.restore_completed_result(Arc::clone(result));
        }
        *job.task_record.lock().unwrap() = Some(record);
        Ok(job)
    }

    fn snapshot(&self) -> Result<DownloadTaskSnapshot, CommandError> {
        match self {
            Self::Live(job) => Ok(job.task_snapshot()),
            Self::Stored(_) => Ok(self.job()?.task_snapshot()),
            Self::Succeeded {
                summary,
                path,
                completed_here,
            } => {
                // A successful history row has no live controls. Transfer the
                // owned receipt into the DTO, rather than giving it to a Job
                // and then cloning it back out.
                Ok(read_completed_record(summary, path, *completed_here)?
                    .facts
                    .into_snapshot())
            }
        }
    }

    fn summary(&self) -> DownloadTaskSummary {
        match self {
            Self::Live(job) => job.task_summary(),
            Self::Stored(record) => record.facts.summary(),
            Self::Succeeded { summary, .. } => summary.clone(),
        }
    }
}

#[derive(Default)]
struct ActiveState {
    jobs: BTreeMap<String, Weak<Job>>,
    latest_finished: Option<DownloadTaskSummary>,
    success_sequence: u64,
    successes: VecDeque<(u64, DownloadTaskSummary)>,
    java_revision: u64,
    cancelled: VecDeque<String>,
}

pub(crate) struct ActiveTasks {
    state: Mutex<ActiveState>,
    revision: tokio::sync::watch::Sender<u64>,
}

impl Default for ActiveTasks {
    fn default() -> Self {
        Self {
            state: Mutex::new(ActiveState::default()),
            revision: tokio::sync::watch::channel(0).0,
        }
    }
}

impl ActiveTasks {
    fn register(self: &Arc<Self>, job: &Arc<Job>) {
        *job.task_observers.lock().unwrap() = Arc::downgrade(self);
        self.state
            .lock()
            .unwrap()
            .jobs
            .insert(job.id.clone(), Arc::downgrade(job));
        self.notify();
    }

    pub(crate) fn settled(&self, job: &Job) {
        let summary = job.task_summary();
        let mut state = self.state.lock().unwrap();
        let live = state.jobs.remove(&summary.task_id).is_some();
        if live && summary.state == State::Succeeded {
            state.success_sequence += 1;
            let sequence = state.success_sequence;
            if state.successes.len() == 64 {
                state.successes.pop_front();
            }
            state.successes.push_back((sequence, summary.clone()));
        }
        if summary.kind == "java" && summary.state == State::Succeeded {
            state.java_revision += 1;
        }
        if job.was_discarded() {
            state.cancelled.push_back(summary.task_id);
        } else {
            state.latest_finished = Some(summary);
        }
        self.notify();
    }

    pub(crate) fn notify(&self) {
        self.revision
            .send_modify(|revision| *revision = revision.wrapping_add(1));
    }

    fn jobs(&self) -> Vec<Arc<Job>> {
        self.state
            .lock()
            .unwrap()
            .jobs
            .values()
            .filter_map(Weak::upgrade)
            .collect()
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn error(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, message)
}

fn completed(result: impl Serialize) -> Result<JobOutcome, CommandError> {
    serde_json::to_value(result)
        .map(|value| JobOutcome::Completed(Arc::new(value)))
        .map_err(|e| error(e.to_string()))
}

fn acquire_record_lease(job: &Job) -> Result<Option<ylmcl_storage::FileLease>, CommandError> {
    let record = job.task_record.lock().unwrap();
    acquire_path_lease(record.as_ref().and_then(|record| record.path.as_deref()))
}

fn acquire_path_lease(
    path: Option<&Path>,
) -> Result<Option<ylmcl_storage::FileLease>, CommandError> {
    let Some(path) = path else {
        return Ok(None);
    };
    ylmcl_storage::FileLease::try_acquire(&path.with_extension("lease"), false)
        .map_err(|e| error(format!("cannot lock task record: {e}")))?
        .map(Some)
        .ok_or_else(|| CommandError::invalid_argument("另一个启动器仍在执行此任务。"))
}

fn is_active(state: State) -> bool {
    matches!(state, State::Running | State::Paused | State::Cancelling)
}

pub(crate) fn restored_install_status(
    task: DownloadTaskSnapshot,
) -> ylmcl_contract::JobStatusSnapshot {
    use ylmcl_contract::{JobOutcomeDto, JobStatus};
    let (state, outcome) = match task.state {
        State::Succeeded => (
            JobStatus::Committed,
            task.result
                .map(|outcome| JobOutcomeDto::Succeeded { outcome }),
        ),
        State::Failed => (
            JobStatus::Failed,
            task.error
                .clone()
                .map(|error| JobOutcomeDto::Failed { error }),
        ),
        State::RequiresResume | State::Cancelled => {
            (JobStatus::Cancelled, Some(JobOutcomeDto::Cancelled))
        }
        _ => (JobStatus::Running, None),
    };
    ylmcl_contract::JobStatusSnapshot {
        job_id: task.task_id,
        state,
        activity: task.execution.activity,
        progress: task.execution.progress,
        error: task.error,
        outcome,
        failed_files: task.execution.failed_files,
        failed_files_dropped: task.execution.failed_files_dropped,
        reason: task.execution.reason,
    }
}

// Successful records dominate cold history. Validate their entire schema once
// without materializing a result tree. Only resumable/failed records need
// the full payload, including any outstanding publication intent.
fn history_entry(bytes: &[u8], path: PathBuf) -> Result<TaskEntry, CommandError> {
    let record: TaskRecord<DiscardJson> = decode_typed_record(bytes)?;
    if record.facts.state == State::Succeeded {
        return Ok(TaskEntry::Succeeded {
            summary: record.facts.summary(),
            path,
            completed_here: false,
        });
    }
    drop(record);
    let mut record = decode_record(bytes)?;
    record.path = Some(path);
    restore_record(&mut record)?;
    Ok(TaskEntry::restored(record))
}

// Unlike IgnoredAny, deserialize_any validates number ranges, UTF-8 and the
// nesting limit just like Value. Do not keep every child of a discarded result.
struct DiscardJson;
impl<'de> Deserialize<'de> for DiscardJson {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_any(Self)
    }
}
impl<'de> serde::de::Visitor<'de> for DiscardJson {
    type Value = Self;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<Self>()?.is_some() {}
        Ok(self)
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        while map.next_entry::<Self, Self>()?.is_some() {}
        Ok(self)
    }
}

fn decode_record(bytes: &[u8]) -> Result<TaskRecord, CommandError> {
    decode_typed_record(bytes)
}

fn read_completed_record(
    summary: &DownloadTaskSummary,
    path: &Path,
    completed_here: bool,
) -> Result<TaskRecord, CommandError> {
    let bytes = std::fs::read(path)
        .map_err(|e| error(format!("cannot read task record {}: {e}", path.display())))?;
    let mut record = decode_record(&bytes)
        .map_err(|e| error(format!("cannot read task record {}: {e}", path.display())))?;
    if record.facts.task_id != summary.task_id
        || record.facts.execution_id != summary.execution_id
        || record.facts.state != State::Succeeded
    {
        // A compacted receipt lookup may observe a replaced file. It isn't
        // an authority to recover or rewrite a different execution.
        return Err(error("下载历史记录已更改，请重新打开启动器。"));
    }
    if completed_here && record.facts.result.is_none() {
        return Err(error("下载任务缺少已保存的结果。"));
    }
    record.path = Some(path.to_owned());
    Ok(record)
}

fn decode_typed_record<R: serde::de::DeserializeOwned>(
    bytes: &[u8],
) -> Result<TaskRecord<R>, CommandError> {
    let record: TaskRecord<R> = serde_json::from_slice(bytes).map_err(|e| error(e.to_string()))?;
    if record.schema_version != 1 {
        return Err(error(format!(
            "unsupported task schema {}",
            record.schema_version
        )));
    }
    Ok(record)
}

fn restore_record(record: &mut TaskRecord) -> Result<(), CommandError> {
    record.live = false;
    if !record.needs_reconciliation() {
        return Ok(());
    }
    let path = record.path.clone().expect("restored record has a path");
    let _lease = match acquire_path_lease(Some(&path)) {
        Ok(lease) => lease,
        Err(e) => {
            record.foreign = true;
            record.foreign_reason = Some(e.message);
            return Ok(());
        }
    };
    // The first read was outside the lease. Do not overwrite a newer attempt.
    *record = read_locked_record(&path, &record.facts.task_id)?;
    Ok(())
}

fn read_locked_record(path: &Path, expected_id: &str) -> Result<TaskRecord, CommandError> {
    let bytes = std::fs::read(path).map_err(|e| error(e.to_string()))?;
    decode_locked_record(path, &bytes, expected_id)
}

fn decode_locked_record(
    path: &Path,
    bytes: &[u8],
    expected_id: &str,
) -> Result<TaskRecord, CommandError> {
    let mut record = decode_record(bytes)?;
    if record.facts.task_id != expected_id {
        return Err(error("任务记录的身份已改变，请重新核对。"));
    }
    record.path = Some(path.to_owned());
    if record.needs_reconciliation() {
        recover_abandoned_attempt(&mut record)?;
        if record.facts.state == State::Succeeded {
            ylmcl_storage::write_atomic_blocking(
                path,
                &serde_json::to_vec(&record).map_err(|e| error(e.to_string()))?,
            )
            .map_err(|e| error(e.to_string()))?;
        }
    }
    Ok(record)
}

fn recover_abandoned_attempt(record: &mut TaskRecord) -> Result<(), CommandError> {
    publication::recover(record)?;
    if record.facts.result.is_some() {
        record.facts.state = State::Succeeded;
        record.facts.phase = "succeeded".into();
        record.facts.execution.reason = None;
        record.facts.execution.failed_files.clear();
        record.facts.execution.failed_files_dropped = 0;
        // A recovered terminal task has no live workers or resumable controls.
        record.facts.execution.activity = None;
        record.publication_intent = None;
        for stage in &mut record.facts.stages {
            if stage.state == StageState::Active {
                stage.state = StageState::Done;
            }
        }
        if let Some(prepared) = record.prepared_result.take() {
            record.facts.result = Some(prepared);
        }
        record.facts.error = None;
        record.owned_instance = None;
    } else if is_active(record.facts.state) {
        record.facts.state = if record.cancel_requested {
            State::Cancelled
        } else {
            State::RequiresResume
        };
        record.facts.execution.reason = Some(
            if record.cancel_requested {
                "cancelled by request"
            } else {
                "execution interrupted; explicit resume required"
            }
            .into(),
        );
    }
    Ok(())
}

impl Tasks {
    pub(crate) fn deferred(data_dir: Option<&Path>) -> Self {
        Self {
            history_root: data_dir.map(|p| p.join("acquisition/tasks")),
            ..Self::default()
        }
    }

    #[cfg(test)]
    fn load(data_dir: Option<&Path>) -> Result<Self, CommandError> {
        let tasks = Self::deferred(data_dir);
        tasks.history();
        Ok(tasks)
    }

    // Only historical consumers join the first scan. Startup, the badge,
    // registration and progress delivery don't wait on old task files.
    fn history(&self) -> &[CommandError] {
        self.load_history(None)
    }

    fn load_history(
        &self,
        mut requested: Option<&mut BTreeMap<String, DownloadTaskSnapshot>>,
    ) -> &[CommandError] {
        self.history_issues.get_or_init(|| {
            let mut issues = Vec::new();
            let Some(root) = &self.history_root else {
                return issues;
            };
            let entries = match std::fs::read_dir(root) {
                Ok(entries) => entries,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return issues,
                Err(e) => return vec![error(format!("cannot read task history: {e}"))],
            };
            for entry in entries {
                let path = match entry {
                    Ok(entry) => entry.path(),
                    Err(e) => {
                        issues.push(error(e.to_string()));
                        continue;
                    }
                };
                if path.extension().is_none_or(|ext| ext != "json") {
                    continue;
                }
                let mut snapshot = None;
                let task = std::fs::read(&path)
                    .map_err(|e| error(e.to_string()))
                    .and_then(|bytes| {
                        if requested.is_none() {
                            return history_entry(&bytes, path.clone());
                        }
                        // An explicit full list already needs every payload. Move
                        // cold receipts straight to this call, never the index.
                        let mut record = decode_record(&bytes)?;
                        record.path = Some(path.clone());
                        restore_record(&mut record)?;
                        if record.facts.state == State::Succeeded {
                            let summary = record.facts.summary();
                            snapshot = Some(record.facts.into_snapshot());
                            Ok(TaskEntry::Succeeded {
                                summary,
                                path: path.clone(),
                                completed_here: false,
                            })
                        } else {
                            Ok(TaskEntry::restored(record))
                        }
                    });
                let task = match task {
                    Ok(task) => task,
                    Err(e) => {
                        issues.push(error(format!(
                            "cannot read task record {}: {e}",
                            path.display()
                        )));
                        continue;
                    }
                };
                let id = match &task {
                    TaskEntry::Succeeded { summary, .. } => &summary.task_id,
                    TaskEntry::Stored(record) => &record.facts.task_id,
                    TaskEntry::Live(_) => unreachable!("restored entries have no worker"),
                };
                // A local registration (including an already compacted
                // receipt) wins even when its file appeared mid-scan.
                let mut jobs = self.jobs.lock().unwrap();
                if jobs.get(id).is_none() {
                    if let (Some(rows), Some(snapshot)) = (requested.as_deref_mut(), snapshot) {
                        rows.insert(id.clone(), snapshot);
                    }
                    jobs.insert(id.clone(), task);
                }
            }
            issues
        })
    }

    pub(crate) fn live_job(&self, id: &str) -> Option<Arc<Job>> {
        match self.jobs.lock().unwrap().get(id)? {
            TaskEntry::Live(job) => Some(Arc::clone(job)),
            _ => None,
        }
    }

    pub(crate) fn get(&self, id: &str) -> Result<Arc<Job>, CommandError> {
        self.entry(id)?.job()
    }

    fn entry(&self, id: &str) -> Result<TaskEntry, CommandError> {
        if self.history_issues.get().is_none() {
            if let Some(entry) = self.jobs.lock().unwrap().get(id).cloned() {
                return Ok(entry);
            }
            self.history();
        }
        self.jobs
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| crate::unknown_job(id))
    }

    pub(crate) fn install_status(
        &self,
        id: &str,
    ) -> Result<ylmcl_contract::JobStatusSnapshot, CommandError> {
        let entry = self.entry(id)?;
        if let TaskEntry::Live(job) = &entry {
            if job.is_live() {
                return Ok(job.status_snapshot());
            }
        }
        Ok(restored_install_status(entry.snapshot()?))
    }
    fn release_completed_result(&self, job: &Arc<Job>) {
        let mut jobs = self.jobs.lock().unwrap();
        let Some(entry) = jobs.get(&job.id) else {
            return;
        };
        if !matches!(entry, TaskEntry::Live(current) if Arc::ptr_eq(current, job))
            || job.persistence_error.lock().unwrap().is_some()
        {
            return;
        }
        let finished = {
            let record = job.task_record.lock().unwrap();
            record
                .as_ref()
                .filter(|r| r.facts.state == State::Succeeded && r.facts.result.is_some())
                .and_then(|record| {
                    record.path.as_ref().map(|path| TaskEntry::Succeeded {
                        summary: record.facts.summary(),
                        path: path.clone(),
                        completed_here: true,
                    })
                })
        };
        if let Some(entry) = finished {
            jobs.insert(job.id.clone(), entry);
        }
    }
    fn insert(&self, job: &Arc<Job>) {
        // Keep only a bounded, process-local acknowledgement for callers
        // already waiting on a cancellation. It is not a history item.
        let expired = {
            let mut state = self.active.state.lock().unwrap();
            let n = state.cancelled.len().saturating_sub(16);
            state.cancelled.drain(..n).collect::<Vec<_>>()
        };
        if !expired.is_empty() {
            let mut index = self.jobs.lock().unwrap();
            for id in expired {
                index.remove(&id);
            }
        }
        self.jobs
            .lock()
            .unwrap()
            .insert(job.id.clone(), TaskEntry::Live(Arc::clone(job)));
        self.active.register(job);
    }

    pub(crate) fn register(
        &self,
        job: &Arc<Job>,
        recipe: DownloadRecipe,
        data_dir: Option<&Path>,
        cache: Option<PathBuf>,
    ) -> Result<(), CommandError> {
        if job.task_record.lock().unwrap().is_some() {
            return Ok(());
        }
        let (kind, _, instance_id) = recipe_identity(&recipe);
        let source_page = crate::url_download::public_source(&recipe);
        let title = job.activity().title;
        let record = TaskRecord {
            pack_root: if matches!(kind.as_str(), "pack" | "pack_import") {
                data_dir
                    .map(|data| crate::storage_center::bind_pack_root(data, None))
                    .transpose()?
            } else {
                None
            },
            recipe,
            schema_version: 1,
            facts: TaskFacts {
                execution: DownloadExecutionDetails::default(),
                task_id: job.id.clone(),
                execution_id: crate::job::next_id(),
                attempt: 1,
                kind,
                title,
                instance_id,
                created_unix_ms: now_ms(),
                updated_unix_ms: now_ms(),
                state: State::Running,
                phase: "preparing".into(),
                stages: Vec::new(),
                cache_hits: Some(0),
                network_bytes: 0,
                verified_bytes: None,
                total_bytes: None,
                total_bytes_complete: false,
                error: None,
                result: None,
                source_page,
                previous_attempts: Vec::new(),
            },
            prepared_result: None,
            publication_intent: None,
            path: data_dir.map(|dir| {
                dir.join("acquisition/tasks")
                    .join(format!("{}.json", job.id))
            }),
            live: true,
            cancel_requested: false,
            creation: None,
            prepared_withdrawal: None,
            owned_instance: None,
            cache,
            foreign: false,
            foreign_reason: None,
        };
        *job.task_record.lock().unwrap() = Some(record);
        job.enter_stage("preparing");
        let lease = acquire_record_lease(job)?;
        job.save_record()?;
        *job.task_lease.lock().unwrap() = lease;
        self.insert(job);
        Ok(())
    }

    // Only the newest install of this instance can be a continuation. Do not
    // hydrate every receipt and never do file I/O while holding the index.
    fn interrupted_install(&self, instance: &str) -> Option<String> {
        self.history();
        let candidate = {
            let jobs = self.jobs.lock().unwrap();
            jobs.order
                .iter()
                .rev()
                .map(|(_, id)| &jobs.by_id[id])
                .find(|entry| entry.is_install_for(instance))?
                .clone()
        };
        if candidate.summary().state != State::RequiresResume {
            return None;
        }
        let snapshot = candidate.snapshot().ok()?;
        (snapshot.state == State::RequiresResume
            && snapshot.can_retry
            && snapshot.instance_id.as_deref() == Some(instance))
        .then_some(snapshot.task_id)
    }

    fn retry(&self, id: &str) -> Result<(Arc<Job>, DownloadRecipe), CommandError> {
        self.history();
        let mut jobs = self.jobs.lock().unwrap();
        let entry = jobs
            .get(id)
            .ok_or_else(|| CommandError::invalid_argument("unknown task"))?;
        if matches!(entry, TaskEntry::Succeeded { .. }) {
            return Err(CommandError::invalid_argument("当前任务不可重新执行。"));
        }
        let old = entry.job()?;
        let _settled = old.delivery.lock().unwrap();
        let snapshot = old.task_snapshot();
        if !snapshot.can_retry {
            return Err(CommandError::invalid_argument("当前任务不可重新执行。"));
        }
        let lease = match acquire_record_lease(&old) {
            Ok(lease) => lease,
            Err(error) => {
                old.task_record.lock().unwrap().as_mut().unwrap().foreign = true;
                return Err(error);
            }
        };
        let previous = old.task_record.lock().unwrap().as_ref().unwrap().clone();
        let mut record = if let Some(path) = &previous.path {
            let fresh = read_locked_record(path, id)?;
            if fresh.facts.execution_id != snapshot.execution_id
                || !matches!(fresh.facts.state, State::Failed | State::RequiresResume)
            {
                jobs.insert(id.into(), TaskEntry::restored(fresh));
                self.active.notify();
                return Err(CommandError::invalid_argument(
                    "任务状态已改变，请重新读取。",
                ));
            }
            fresh
        } else {
            previous
        };
        record.publication_intent = None;
        let recipe = record.recipe.clone();
        record.facts.previous_attempts.push(DownloadAttempt {
            execution_id: snapshot.execution_id,
            attempt: snapshot.attempt,
            state: snapshot.state,
            error: snapshot.error,
        });
        record.facts.attempt += 1;
        record.facts.execution_id = crate::job::next_id();
        record.live = true;
        record.foreign = false;
        record.cancel_requested = false;
        record.foreign_reason = None;
        record.facts.state = State::Running;
        record.facts.result = None;
        record.facts.error = None;
        record.facts.execution = DownloadExecutionDetails::default();
        let job = Arc::new(Job::new(
            id.into(),
            PathBuf::new(),
            record.facts.title.clone(),
        ));
        // A retry creates fresh stage facts. Previous execution results stay in history.
        *job.task_record.lock().unwrap() = Some(record);
        job.save_record()?;
        *job.task_lease.lock().unwrap() = lease;
        jobs.insert(id.into(), TaskEntry::Live(Arc::clone(&job)));
        self.active.register(&job);
        Ok((job, recipe))
    }

    pub(crate) async fn shutdown(&self) {
        let active = self.active.jobs();
        for job in &active {
            job.interrupt();
        }
        for job in active {
            job.wait().await;
        }
    }

    pub(crate) fn active_jobs(&self) -> Vec<Arc<Job>> {
        self.active.jobs()
    }

    fn dismiss(
        &self,
        id: &str,
        config: &crate::AppConfig,
        coordination: &crate::runtime::SharedCoordination,
    ) -> Result<(), CommandError> {
        self.history();
        let mut jobs = self.jobs.lock().unwrap();
        let entry = jobs
            .get(id)
            .ok_or_else(|| CommandError::invalid_argument("unknown task"))?;
        let (job, path, execution) = match entry {
            TaskEntry::Succeeded { summary, path, .. } => (
                Arc::new(Job::new(id.into(), PathBuf::new(), summary.title.clone())),
                Some(path.clone()),
                summary.execution_id.clone(),
            ),
            _ => {
                let job = entry.job()?;
                if job.is_live() && !job.is_finished() {
                    return Err(CommandError::invalid_argument("任务仍在执行。"));
                }
                let (path, execution) = {
                    let record = job.task_record.lock().unwrap();
                    let record = record.as_ref().expect("registered task");
                    (record.path.clone(), record.facts.execution_id.clone())
                };
                (job, path, execution)
            }
        };
        let _lease = acquire_path_lease(path.as_deref())?;
        if let Some(path) = path {
            // The record lease excludes retries and dismissal while the filesystem
            // work runs. Other tasks can still publish or be queried.
            drop(jobs);
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let fresh = decode_locked_record(&path, &bytes, id)?;
                    if fresh.facts.execution_id != execution {
                        self.jobs
                            .lock()
                            .unwrap()
                            .insert(id.into(), TaskEntry::restored(fresh));
                        self.active.notify();
                        return Err(CommandError::invalid_argument(
                            "任务已由其他窗口重新执行，请核对最新结果后再清除。",
                        ));
                    }
                    *job.task_record.lock().unwrap() = Some(fresh);
                    job.cleanup_owned_instance(config, coordination)?;
                    std::fs::remove_file(path).map_err(|e| error(e.to_string()))?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(error(e.to_string())),
            }
            jobs = self.jobs.lock().unwrap();
        } else {
            job.cleanup_owned_instance(config, coordination)?;
        }
        jobs.remove(id);
        let mut active = self.active.state.lock().unwrap();
        if active
            .latest_finished
            .as_ref()
            .is_some_and(|latest| latest.task_id == id)
        {
            active.latest_finished = None;
        }
        self.active.notify();
        Ok(())
    }
}

fn recipe_identity(recipe: &DownloadRecipe) -> (String, String, Option<String>) {
    match recipe {
        DownloadRecipe::Install(request) => (
            "install".into(),
            match &request.target {
                ylmcl_contract::InstallDestination::Instance { .. } => "Minecraft".into(),
                ylmcl_contract::InstallDestination::Directory { version, .. } => {
                    format!("Minecraft {version}")
                }
            },
            request.instance_id().map(str::to_owned),
        ),
        DownloadRecipe::ImportPack(request) => (
            "pack".into(),
            request
                .pack
                .name
                .clone()
                .unwrap_or_else(|| "本地整合包".into()),
            None,
        ),
        DownloadRecipe::OnlinePack(request) => (
            "pack".into(),
            request
                .pack
                .name
                .clone()
                .unwrap_or_else(|| "在线整合包".into()),
            None,
        ),
        DownloadRecipe::CatalogPack(request) => (
            "pack".into(),
            request
                .name
                .clone()
                .unwrap_or_else(|| "在线目录整合包".into()),
            None,
        ),
        DownloadRecipe::PreparePrismCopy(request) => {
            ("pack_import".into(), request.name.clone(), None)
        }
        DownloadRecipe::PreparePack(request) => (
            "pack_import".into(),
            request
                .name
                .clone()
                .unwrap_or_else(|| "本地整合包导入".into()),
            None,
        ),
        DownloadRecipe::PrepareOnlinePack(request) => (
            "pack_import".into(),
            request
                .name
                .clone()
                .unwrap_or_else(|| "在线整合包导入".into()),
            None,
        ),
        DownloadRecipe::Resource(request) => (
            "resource".into(),
            "资源安装".into(),
            Some(request.instance_id.clone()),
        ),
        DownloadRecipe::Url(request) => ("url".into(), crate::url_download::title(request), None),
        DownloadRecipe::Java(request) => (
            "java".into(),
            format!("Java {}", request.release.major),
            None,
        ),
        DownloadRecipe::JavaAuto { major } => ("java".into(), format!("Java {major}"), None),
        DownloadRecipe::ModUpdate(request) => (
            "mod_update".into(),
            format!("更新 {}", request.file_name),
            Some(request.instance_id.clone()),
        ),
    }
}

impl Job {
    pub(crate) fn reserve_scope(
        &self,
        coordination: &crate::runtime::SharedCoordination,
        scope: crate::runtime::SessionScope,
    ) -> Result<(), CommandError> {
        let mut reservation = self.scope_guard.lock().unwrap();
        if let Some(guard) = reservation.as_ref() {
            return if guard.owns(&scope) {
                Ok(())
            } else {
                Err(CommandError::invalid_argument("任务目标目录已改变。"))
            };
        }
        let guard = crate::runtime::GameWriteGuard::acquire(
            coordination,
            scope,
            crate::runtime::BusyOwner::Install(self.id.clone()),
        )?;
        *reservation = Some(guard);
        Ok(())
    }
    pub(crate) fn pinned_cache(&self) -> Option<Option<PathBuf>> {
        self.task_record
            .lock()
            .unwrap()
            .as_ref()
            .map(|record| record.cache.clone())
    }
    pub(crate) fn bind_install(
        &self,
        request: StartInstallRequest,
        title: &str,
    ) -> Result<(), CommandError> {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            if matches!(&record.recipe, DownloadRecipe::Install(previous) if previous == &request)
                && record.facts.title == title
                && record.cache == request.cache
            {
                return Ok(());
            }
            record.cache = request.cache.clone();
            record.facts.instance_id = request.instance_id().map(str::to_owned);
            if record.facts.kind == "install" {
                record.facts.title = title.into();
            }
            record.recipe = DownloadRecipe::Install(request);
        }
        self.save_record()
    }
    pub(crate) fn owned_instance(&self) -> Option<String> {
        self.task_record
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|record| record.owned_instance.clone())
    }
    pub(crate) fn pack_root(
        &self,
        data: &Path,
    ) -> Result<crate::storage_center::Location, CommandError> {
        let (binding, legacy) = self
            .task_record
            .lock()
            .unwrap()
            .as_ref()
            .map(|r| (r.pack_root.clone(), r.owned_instance.clone()))
            .unwrap_or_default();
        if let Some(binding) = binding {
            binding.pack_root(data)?;
            return Ok(binding);
        }
        let binding = crate::storage_center::bind_pack_root(data, legacy.as_deref())?;
        if let Some(r) = self.task_record.lock().unwrap().as_mut() {
            r.pack_root = Some(binding.clone());
        }
        self.save_record()?;
        Ok(binding)
    }
    pub(crate) fn check_prepared_target(
        &self,
        data: &Path,
        instance: &crate::instances::LoadedInstance,
    ) -> Result<(), CommandError> {
        let record = self.task_record.lock().unwrap();
        let Some(record) = record.as_ref() else {
            return Ok(());
        };
        record.check_prepared_target(data, instance)
    }
    pub(crate) fn remember_instance(&self, id: &str) -> Result<(), CommandError> {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            record.owned_instance = Some(id.into());
            record.facts.instance_id = Some(id.into());
        }
        self.save_record()
    }
    pub(crate) fn forget_instance(&self, removed: Option<&str>) {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            // A published instance is no longer ours to clean up, but it is
            // still a valid destination for the task's "view instance" link.
            if removed.is_some() && record.facts.instance_id.as_deref() == removed {
                record.facts.instance_id = None;
            }
            record.release_instance();
        }
        self.persist();
    }

    async fn resume_prepared_pack(
        &self,
        service: &AppService,
    ) -> Result<Option<ylmcl_contract::ImportModpackResponse>, CommandError> {
        let Some(id) = self.owned_instance() else {
            return Ok(None);
        };
        let data = service.require_data_dir()?;
        let root = self.pack_root(data)?;
        let Some(instance) = crate::instances::pack_candidate::load(data, &id, &root)? else {
            return Ok(None);
        };
        if !crate::instances::pack_candidate::owns(&instance, &self.id) {
            // Legacy jobs still verify their original binding in import.
            return Ok(None);
        }
        let scope = crate::runtime::SessionScope::for_instance(&instance);
        self.reserve_scope(&service.coordination, scope)?;
        let instance = crate::instances::pack_candidate::recover(instance, &self.id, &root).await?;
        Ok(
            crate::instances::pack_candidate::completed_counts(&instance)?.map(
                |(files, overrides)| crate::modpack::pack_response(&instance, files, overrides),
            ),
        )
    }
    pub(crate) fn preserve_for_exit(&self) -> bool {
        self.control_mode() == ControlMode::StoppingForShutdown
            && self.task_record.lock().unwrap().as_ref().is_some()
    }
    pub(crate) fn is_new_install(&self) -> bool {
        self.task_record
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|r| r.creation.is_some() || r.prepared_withdrawal.is_some())
    }
    pub(crate) fn note_prepared(&self, item: &crate::instances::LoadedInstance) {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            if record.facts.kind == "pack" {
                record.prepared_withdrawal = crate::modpack::PreparedWithdrawal::capture(item);
            }
        }
    }
    pub(crate) fn note_creation(&self, creation: Option<crate::install_request::Creation>) {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            record.creation = creation;
        }
        self.persist();
    }
    pub(crate) fn cleanup_owned_instance(
        &self,
        config: &crate::AppConfig,
        coordination: &crate::runtime::SharedCoordination,
    ) -> Result<(), CommandError> {
        if self.control_mode() == ControlMode::StoppingByUser {
            self.installer_files
                .lock()
                .unwrap()
                .discard()
                .map_err(|e| error(format!("未能清理安装器文件：{e}")))?;
            let creation = self
                .task_record
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|r| r.creation.clone());
            if let (Some(data), Some(proof)) = (config.data_dir.as_deref(), creation) {
                if proof.discard(data, self, coordination)? {
                    self.forget_instance(Some(&proof.id));
                }
                return Ok(());
            }
        }
        let Some(id) = self.owned_instance() else {
            return Ok(());
        };
        let Some(data_dir) = config.data_dir.as_deref() else {
            return Ok(());
        };
        let root = self.pack_root(data_dir)?;
        if let Some(instance) = crate::instances::pack_candidate::load(data_dir, &id, &root)? {
            if !crate::instances::pack_candidate::owns(&instance, &self.id) {
                self.forget_instance(None);
                return Ok(());
            }
            // Published (including legacy visible) instances may already have
            // player files. Only the task's private candidate is disposable.
            let scope = crate::runtime::SessionScope::for_instance(&instance);
            self.reserve_scope(coordination, scope)?;
            let live = crate::instances::pack_candidate::load(data_dir, &id, &root)?
                .ok_or_else(|| error("候选实例在核对期间消失"))?;
            if crate::instances::pack_candidate::visible(&live)? {
                let proof = self
                    .task_record
                    .lock()
                    .unwrap()
                    .as_ref()
                    .and_then(|r| r.prepared_withdrawal.clone());
                if self.control_mode() == ControlMode::StoppingByUser
                    && crate::instances::pack_candidate::owns(&live, &self.id)
                {
                    if let Some(proof) = proof {
                        if proof.withdraw(&live)? {
                            let lock = crate::runtime::SessionScope::for_instance(&live).lock_path;
                            drop(self.scope_guard.lock().unwrap().take());
                            crate::instances::finish_managed_version_delete(&lock, &live.dir)?;
                            self.forget_instance(Some(&id));
                            return Ok(());
                        }
                    }
                }
                self.forget_instance(None);
                return Ok(());
            }
            if !crate::instances::pack_candidate::owns(&live, &self.id) {
                return Err(error("候选实例的所有者发生变化，未删除。"));
            }
            if !crate::instances::pack_candidate::is_preparing(&live) {
                // A committed transaction can be interrupted while
                // removing its journal. Settle it before deleting anything.
                return Err(error("候选实例还有未结算的发布记录；请先重试任务以恢复。"));
            }
            let guard = self
                .scope_guard
                .lock()
                .unwrap()
                .take()
                .expect("scope reserved");
            crate::modpack::remove_import_under_guard(&live, guard)?;
        }
        self.forget_instance(Some(&id));
        Ok(())
    }
    pub(crate) fn was_discarded(&self) -> bool {
        self.task_record.lock().unwrap().as_ref().is_some_and(|r| {
            r.cancel_requested && r.facts.state == State::Cancelled && r.path.is_none()
        })
    }

    /// Only the writer holding this execution's lease can retire its journal.
    /// Never retire shutdown, failed cleanup, or a successfully committed task.
    pub(crate) fn retire_cancelled(&self) -> Result<(), CommandError> {
        let _saving = self.saving.lock().unwrap();
        let mut record = self.task_record.lock().unwrap();
        let Some(r) = record.as_mut() else {
            return Ok(());
        };
        let Some(path) = r.path.as_ref() else {
            return Ok(());
        };
        if !r.live
            || !r.cancel_requested
            || r.facts.state != State::Cancelled
            || self.task_lease.lock().unwrap().is_none()
        {
            return Err(error("任务状态已改变，未移除记录。"));
        }
        let current = read_locked_record(path, &self.id)?;
        if current.facts.execution_id != r.facts.execution_id
            || !current.cancel_requested
            || current.facts.state != State::Cancelled
        {
            return Err(error("任务记录已改变，未移除。"));
        }
        std::fs::remove_file(path).map_err(|e| error(format!("未能清除取消记录：{e}")))?;
        let lease_path = path.with_extension("lease");
        r.path = None;
        r.prepared_result = None;
        r.publication_intent = None;
        r.facts.previous_attempts.clear();
        self.task_lease.lock().unwrap().take();
        // IDs are never reused after explicit cancellation. A held lock or
        // a newly created journal is a reason to leave the coordination file.
        if !lease_path
            .with_extension("json")
            .try_exists()
            .unwrap_or(true)
        {
            let _ = std::fs::remove_file(lease_path);
        }
        Ok(())
    }
    pub(crate) fn is_live(&self) -> bool {
        self.task_record
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|record| record.live)
    }
    fn project(&self, record: &TaskRecord) -> TaskFacts {
        let stored = &record.facts;
        if !record.live || (self.is_finished() && !is_active(stored.state)) {
            return stored.clone();
        }
        // This is an owned DTO. Do not deep-clone the previous checkpoint's
        // current files, failure details and stages just to overwrite them.
        let mut facts = TaskFacts {
            execution: Default::default(),
            stages: Vec::new(),
            phase: String::new(),
            task_id: stored.task_id.clone(),
            execution_id: stored.execution_id.clone(),
            attempt: stored.attempt,
            kind: stored.kind.clone(),
            title: stored.title.clone(),
            instance_id: stored.instance_id.clone(),
            created_unix_ms: stored.created_unix_ms,
            updated_unix_ms: stored.updated_unix_ms,
            state: stored.state,
            cache_hits: stored.cache_hits,
            network_bytes: stored.network_bytes,
            verified_bytes: stored.verified_bytes,
            total_bytes: stored.total_bytes,
            total_bytes_complete: stored.total_bytes_complete,
            error: stored.error.clone(),
            result: stored.result.clone(),
            source_page: stored.source_page.clone(),
            previous_attempts: stored.previous_attempts.clone(),
        };
        let outcome = self.outcome();
        let state = self.visible_state(record, outcome.as_ref());
        self.update_facts(&mut facts, state, outcome, &record.prepared_result);
        facts
    }

    fn update_facts(
        &self,
        facts: &mut TaskFacts,
        state: State,
        outcome: Option<JobOutcome>,
        prepared_result: &Option<Arc<Value>>,
    ) {
        let activity = self.activity();
        facts.phase.clone_from(&activity.phase);
        facts.network_bytes = activity.network_bytes;
        facts.cache_hits = Some(self.cache_hits());
        let (failed_files, failed_files_dropped) = self.failed_files();
        facts.execution = DownloadExecutionDetails {
            activity: Some(activity),
            progress: self.progress(),
            failed_files,
            failed_files_dropped,
            reason: outcome.as_ref().and_then(|_| self.reason()),
        };
        facts.stages.clone_from(&self.stages.lock().unwrap());
        facts.state = state;
        match outcome {
            Some(JobOutcome::Succeeded(ref outcome)) => {
                facts.result =
                    Some(prepared_result.clone().unwrap_or_else(|| {
                        Arc::new(crate::install_events::outcome_to_json(outcome))
                    }));
            }
            Some(JobOutcome::Completed(result)) => {
                // A saved basename distinguishes completions from the same host
                // without reopening the payload on every history list or toast.
                // Derive it from the published file, never from a query string.
                if facts.kind == "url" && facts.state == State::Succeeded {
                    if let Some(name) = result
                        .get("path")
                        .and_then(Value::as_str)
                        .and_then(|path| Path::new(path).file_name())
                        .and_then(|name| name.to_str())
                    {
                        let host = facts.title.strip_prefix("链接下载 · ");
                        facts.title = match host {
                            Some(source) => format!("链接下载 · {name} · {source}"),
                            None => format!("链接下载 · {name}"),
                        };
                    }
                }
                facts.result = Some(result);
            }
            Some(JobOutcome::Failed(error)) => facts.error = Some(error),
            _ => {}
        }
        if !is_active(facts.state) {
            for stage in &mut facts.stages {
                if stage.state == StageState::Active {
                    stage.state = if facts.state == State::Succeeded {
                        StageState::Done
                    } else {
                        StageState::Incomplete
                    };
                }
            }
        }
    }

    fn visible_state(&self, record: &TaskRecord, outcome: Option<&JobOutcome>) -> State {
        if !record.live {
            return record.facts.state;
        }
        match outcome {
            Some(JobOutcome::Succeeded(_) | JobOutcome::Completed(_)) => State::Succeeded,
            Some(JobOutcome::Failed(_)) => State::Failed,
            Some(JobOutcome::Cancelled)
                if self.control_mode() == ControlMode::StoppingForShutdown =>
            {
                State::RequiresResume
            }
            Some(JobOutcome::Cancelled) => State::Cancelled,
            None if self.cancel.is_cancelled() => State::Cancelling,
            None if self.cancel.is_paused() => State::Paused,
            None => State::Running,
        }
    }

    pub(crate) fn task_summary(&self) -> DownloadTaskSummary {
        let record = self.task_record.lock().unwrap();
        let record = record.as_ref().expect("registered task");
        let mut summary = record.facts.summary();
        if record.live && is_active(record.facts.state) {
            summary.state = self.visible_state(record, None);
            summary.phase = self.phase().into();
        }
        summary
    }

    pub(crate) fn status_snapshot(&self) -> ylmcl_contract::JobStatusSnapshot {
        use ylmcl_contract::JobStatus;
        let outcome = self.outcome();
        let (state, error) = match &outcome {
            None => (JobStatus::Running, None),
            Some(JobOutcome::Succeeded(_) | JobOutcome::Completed(_)) => {
                (JobStatus::Committed, None)
            }
            Some(JobOutcome::Cancelled) => (JobStatus::Cancelled, None),
            Some(JobOutcome::Failed(error)) => (JobStatus::Failed, Some(error.clone())),
        };
        let (failed_files, failed_files_dropped) = self.failed_files();
        ylmcl_contract::JobStatusSnapshot {
            job_id: self.id.clone(),
            state,
            activity: Some(self.activity()),
            progress: self.progress(),
            error,
            outcome: outcome.as_ref().map(crate::job::outcome_to_dto),
            failed_files,
            failed_files_dropped,
            reason: outcome.and_then(|_| self.reason()),
        }
    }

    pub(crate) fn task_snapshot(&self) -> DownloadTaskSnapshot {
        let mut record = self.task_record.lock().unwrap();
        if let Some(previous) = record.as_ref().filter(|record| record.foreign) {
            let path = previous.path.as_ref().expect("foreign task has a record");
            if let Ok(bytes) = std::fs::read(path) {
                if let Ok(mut fresh) = decode_record(&bytes) {
                    fresh.path = Some(path.clone());
                    match restore_record(&mut fresh) {
                        Ok(()) => *record = Some(fresh),
                        Err(e) => *self.persistence_error.lock().unwrap() = Some(e.message),
                    }
                }
            }
        }
        let record = record.as_ref().expect("registered task");
        let mut snapshot = self.project(record).into_snapshot();
        if record.live && is_active(snapshot.state) {
            (snapshot.required_files, snapshot.file_feedback) = self.supplies.snapshot();
        }
        snapshot.persistence_error = self.persistence_error.lock().unwrap().clone();
        let active = record.live && matches!(snapshot.state, State::Running | State::Paused);
        let control = self.control_mode();
        let controllable = active && control == ControlMode::Open;
        let can_pause = snapshot
            .execution
            .activity
            .as_ref()
            .is_some_and(|a| a.can_pause);
        snapshot.can_pause = controllable && can_pause && snapshot.state == State::Running;
        snapshot.can_resume = controllable && snapshot.state == State::Paused;
        snapshot.can_cancel = controllable;
        let has_source = crate::url_download::retry_has_source(&record.recipe);
        snapshot.can_retry = !record.foreign
            && has_source
            && !record.cancel_requested
            && control != ControlMode::StoppingByUser
            && matches!(snapshot.state, State::Failed | State::RequiresResume);
        snapshot.control_reason = record.foreign_reason.clone().or_else(|| {
            if snapshot.state == State::RequiresResume {
                Some(
                    if has_source {
                        "上次执行已中断，确认后继续。"
                    } else {
                        "请重新粘贴下载地址。带查询参数的临时地址不会保存在历史中。"
                    }
                    .into(),
                )
            } else if active && !can_pause && snapshot.phase != "awaiting_files" {
                Some("当前正在运行安装程序或提交结果，可离开此页，等待操作完成。".into())
            } else {
                None
            }
        });
        if snapshot.state != State::Succeeded {
            snapshot.result = None;
        }
        snapshot
    }

    pub(crate) fn save_record(&self) -> Result<(), CommandError> {
        // Admission and terminal checkpoints are synchronous call sites. On a
        // multithread runtime, hand the worker back while the ordered save runs.
        if tokio::runtime::Handle::try_current().is_ok_and(|handle| {
            handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread
        }) {
            tokio::task::block_in_place(|| self.save_record_blocking())
        } else {
            self.save_record_blocking()
        }
    }

    fn save_record_blocking(&self) -> Result<(), CommandError> {
        let _saving = self.saving.lock().unwrap();
        let checkpoint = {
            let mut record = self.task_record.lock().unwrap();
            let Some(record) = record.as_mut() else {
                return Ok(());
            };
            if !record.live {
                return Ok(());
            }
            // The checkpoint writer already has exclusive access to this
            // record. Preserve immutable fields and reuse its allocations.
            if !self.is_finished() || is_active(record.facts.state) {
                let outcome = self.outcome();
                let state = self.visible_state(record, outcome.as_ref());
                self.update_facts(&mut record.facts, state, outcome, &record.prepared_result);
            }
            record.facts.updated_unix_ms = now_ms();
            if record.facts.state == State::Succeeded {
                record.prepared_result = None;
                record.publication_intent = None;
            }
            record.cancel_requested = self.control_mode() == ControlMode::StoppingByUser;
            if let Some(path) = record.path.clone() {
                let bytes = serde_json::to_vec(record).map_err(|e| error(e.to_string()))?;
                Some((path, bytes))
            } else {
                None
            }
        };
        if let Some((path, bytes)) = checkpoint {
            ylmcl_storage::write_atomic_blocking(path, &bytes)
                .map_err(|e| error(format!("cannot save task checkpoint: {e}")))?;
        }
        Ok(())
    }
    pub(crate) fn persist(&self) {
        if let Err(e) = self.save_record() {
            *self.persistence_error.lock().unwrap() = Some(e.message);
        }
    }
    pub(crate) fn attach_prepared(
        &self,
        response: &ylmcl_contract::ImportModpackResponse,
        data: &Path,
    ) -> Result<StartInstallRequest, CommandError> {
        let mut request = StartInstallRequest::for_instance(&response.instance.id);
        {
            let mut record = self.task_record.lock().unwrap();
            let record = record.as_mut().unwrap();
            request.cache = Some(record.cache.clone().unwrap_or_else(|| data.join("cache")));
            request.installer_java = match &record.recipe {
                DownloadRecipe::ImportPack(pack) => pack.installer_java.clone(),
                DownloadRecipe::OnlinePack(pack) => pack.installer_java.clone(),
                _ => None,
            };
            record.recipe = DownloadRecipe::Install(request.clone());
            record.facts.instance_id = Some(response.instance.id.clone());
            record.prepared_result = Some(
                serde_json::to_value(ylmcl_contract::PackDownloadResult {
                    task_id: self.id.clone(),
                    imported: response.clone(),
                })
                .map(Arc::new)
                .map_err(|e| error(e.to_string()))?,
            );
        }
        self.save_record()?;
        Ok(request)
    }

    pub(crate) fn enter_stage(&self, id: &str) {
        let mut stages = self.stages.lock().unwrap();
        if let Some(stage) = stages.iter_mut().find(|stage| stage.id == id) {
            stage.state = StageState::Active;
        } else {
            stages.push(DownloadStage {
                id: id.into(),
                state: StageState::Active,
                completed: None,
                total: None,
                unit: None,
            });
        }
    }
    pub(crate) fn finish_stage(&self, id: &str) {
        if let Some(stage) = self
            .stages
            .lock()
            .unwrap()
            .iter_mut()
            .find(|stage| stage.id == id)
        {
            stage.state = StageState::Done;
            if stage.unit.as_deref() == Some("steps") && stage.total == Some(1) {
                stage.completed = stage.total;
            }
        }
    }
    pub(crate) fn link_progress(&self, completed: u64, total: Option<u64>) {
        self.byte_progress("downloading", completed, total);
    }
    pub(crate) fn byte_progress(&self, id: &str, completed: u64, total: Option<u64>) {
        if let Some(stage) = self
            .stages
            .lock()
            .unwrap()
            .iter_mut()
            .find(|stage| stage.id == id)
        {
            stage.completed = Some(completed);
            stage.total = total;
            stage.unit = Some("bytes".into());
        }
    }

    pub(crate) fn stage_count(&self, id: &str, completed: u64, total: u64, unit: &str) {
        let mut stages = self.stages.lock().unwrap();
        let stage = if let Some(index) = stages.iter().position(|stage| stage.id == id) {
            &mut stages[index]
        } else {
            stages.push(DownloadStage {
                id: id.into(),
                state: StageState::Waiting,
                completed: None,
                total: None,
                unit: None,
            });
            stages.last_mut().unwrap()
        };
        stage.completed = Some(completed);
        stage.total = Some(total);
        stage.unit = Some(unit.into());
        stage.state = if completed == total {
            StageState::Done
        } else {
            StageState::Active
        };
    }
    pub(crate) fn record_stage_event(&self, event: &InstallEvent) {
        match event {
            InstallEvent::Committed {
                transaction_id,
                marker,
            } => {
                if let Some(record) = self.task_record.lock().unwrap().as_mut() {
                    record.facts.result = Some(Arc::new(
                        serde_json::json!({"transaction_id":transaction_id,"marker":marker,"recovered_commit":true}),
                    ));
                }
                self.finish_stage("committing");
            }
            InstallEvent::CachePreparation {
                available,
                total,
                failed,
                settled,
            } => {
                self.stage_count("prefetching", *available as u64, *total as u64, "files");
                if *settled && (*failed > 0 || available != total) {
                    if let Some(stage) = self
                        .stages
                        .lock()
                        .unwrap()
                        .iter_mut()
                        .find(|stage| stage.id == "prefetching")
                    {
                        stage.state = StageState::Incomplete;
                    }
                }
            }
            InstallEvent::StateChanged(state) => {
                let phase = crate::install_events::state_name(*state);
                match state {
                    InstallState::Recovering => {
                        self.finish_stage("preparing");
                        self.finish_stage("installing_loader");
                    }
                    // Sequential planning phases end when their successor starts.
                    // File groups and prefetch remain independently observable.
                    InstallState::Planning => self.finish_stage("recovering"),
                    InstallState::ResolvingSidecars => self.finish_stage("planning"),
                    InstallState::TransactionOpen => self.finish_stage("resolving_sidecars"),
                    InstallState::Downloading => self.finish_stage("transaction_open"),
                    InstallState::HydratingAssets => self.finish_stage("downloading"),
                    InstallState::Staging => {
                        for id in [
                            "planning",
                            "resolving_sidecars",
                            "transaction_open",
                            "downloading",
                            "hydrating_assets",
                            "recovering",
                        ] {
                            self.finish_stage(id);
                        }
                    }
                    InstallState::ExtractingNatives => self.finish_stage("staging"),
                    InstallState::StagingMarker => self.finish_stage("extracting_natives"),
                    InstallState::Committing => self.finish_stage("staging_marker"),
                    InstallState::Succeeded => self.finish_stage("committing"),
                    _ => {}
                }
                if !matches!(
                    state,
                    InstallState::Aborted
                        | InstallState::Aborting
                        | InstallState::Failed
                        | InstallState::Succeeded
                ) {
                    self.enter_stage(phase);
                }
            }
            InstallEvent::FileGroupsPlanned(groups) => {
                for group in groups {
                    self.stage_count(
                        crate::install_events::role_name(group.role),
                        group.reusable as u64,
                        group.total as u64,
                        "files",
                    );
                    if group.reusable < group.total {
                        if let Some(stage) =
                            self.stages.lock().unwrap().iter_mut().find(|stage| {
                                stage.id == crate::install_events::role_name(group.role)
                            })
                        {
                            stage.state = StageState::Waiting;
                        }
                    }
                }
            }
            InstallEvent::FileStarted { role, .. } => {
                self.enter_stage(crate::install_events::role_name(*role))
            }
            InstallEvent::InstallerStep { index, total, .. } => self.stage_count(
                "installing_loader",
                (*index + 1) as u64,
                *total as u64,
                "steps",
            ),
            InstallEvent::RetryStarted { .. } => {
                self.stages
                    .lock()
                    .unwrap()
                    .retain(|stage| stage.state == StageState::Done);
                self.enter_stage("retrying");
            }
            _ => {}
        }
    }
    pub(crate) fn import_update(&self, update: &PackImportUpdate) {
        match update {
            PackImportUpdate::FilesPlanned {
                extract_overrides,
                files,
                components,
            } => {
                self.finish_stage("reading_manifest");
                self.finish_stage("resolving_dependencies");
                let mut stages = self.stages.lock().unwrap();
                for (id, total, unit) in [
                    (
                        "extracting_overrides",
                        usize::from(*extract_overrides),
                        "steps",
                    ),
                    ("processing_files", *files, "files"),
                    ("downloading_components", *components, "components"),
                    (
                        "extracting_components",
                        usize::from(*components > 0),
                        "steps",
                    ),
                ] {
                    if total > 0 {
                        stages.push(DownloadStage {
                            id: id.into(),
                            state: StageState::Waiting,
                            completed: Some(0),
                            total: Some(total as u64),
                            unit: Some(unit.into()),
                        });
                    }
                }
            }
            PackImportUpdate::DownloadingArchive {
                downloaded, total, ..
            } => {
                self.finish_stage("resolving_source");
                self.set_phase("downloading_archive");
                // A transport count is not proof that the archive has been accepted.
                self.byte_progress("downloading_archive", *downloaded, *total);
            }
            PackImportUpdate::ProcessingFiles { completed, total } => {
                self.set_phase("processing_files");
                self.stage_count(
                    "processing_files",
                    *completed as u64,
                    *total as u64,
                    "files",
                );
            }
            PackImportUpdate::DownloadingComponents { completed, total } => {
                self.set_phase("downloading_components");
                self.stage_count(
                    "downloading_components",
                    *completed as u64,
                    *total as u64,
                    "components",
                );
            }
            PackImportUpdate::ResolvingSource => self.set_phase("resolving_source"),
            PackImportUpdate::ReadingManifest => {
                self.finish_stage("downloading_archive");
                self.finish_stage("resolving_source");
                self.set_phase("reading_manifest");
            }
            PackImportUpdate::ResolvingDependencies => {
                self.finish_stage("reading_manifest");
                self.set_phase("resolving_dependencies");
            }
            PackImportUpdate::ExtractingOverrides => self.set_phase("extracting_overrides"),
            PackImportUpdate::ExtractingComponents => self.set_phase("extracting_components"),
            PackImportUpdate::InstallingResource => {
                self.finish_stage("resolving_source");
                self.finish_stage("downloading_archive");
                self.set_phase("installing_resource");
            }
        }
    }
}

impl AppService {
    /// A navigation hint after an explicit install request. Inspecting it
    /// neither resumes the old execution nor grants permission to retry.
    /// Cold history can require disk access. Do not call from startup or paint.
    pub fn interrupted_instance_install(&self, instance: &str) -> Option<String> {
        self.tasks.interrupted_install(instance)
    }

    pub fn active_downloads(&self) -> ylmcl_contract::ActiveDownloads {
        let active = &self.tasks.active;
        let (jobs, latest_finished, java_revision, revision) = {
            let state = active.state.lock().unwrap();
            (
                state
                    .jobs
                    .values()
                    .filter_map(Weak::upgrade)
                    .collect::<Vec<_>>(),
                state.latest_finished.clone(),
                state.java_revision,
                *active.revision.borrow(),
            )
        };
        let mut tasks: Vec<_> = jobs.iter().map(|job| job.task_summary()).collect();
        tasks.retain(|summary| is_active(summary.state));
        tasks.sort_by_key(|task| std::cmp::Reverse(task.created_unix_ms));
        ylmcl_contract::ActiveDownloads {
            tasks,
            latest_finished,
            java_revision,
            revision,
        }
    }

    /// Completion cursor for live consumers. Restored history is not a notification.
    pub fn download_success_cursor(&self) -> u64 {
        self.tasks.active.state.lock().unwrap().success_sequence
    }

    /// Unlike latest_finished, retain a bounded batch of successes even when a change
    /// subscription coalesces multiple terminal transitions into one wakeup.
    pub fn download_successes_since(&self, after: u64) -> (u64, Vec<DownloadTaskSummary>) {
        let state = self.tasks.active.state.lock().unwrap();
        let completed = state
            .successes
            .iter()
            .filter(|(sequence, _)| *sequence > after)
            .map(|(_, row)| row.clone())
            .collect();
        (state.success_sequence, completed)
    }

    pub fn subscribe_download_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.tasks.active.revision.subscribe()
    }

    pub fn download_history(
        &self,
        offset: usize,
        limit: usize,
    ) -> ylmcl_contract::DownloadTaskPage {
        self.history_range(offset, limit.clamp(1, 50))
    }

    /// The desktop app displays the loaded pages as one snapshot. Read the
    /// prefix under the same registry lock, not as several independent pages.
    pub fn download_history_prefix(&self, pages: usize) -> ylmcl_contract::DownloadTaskPage {
        self.history_range(0, pages.max(1).saturating_mul(50))
    }

    fn history_range(&self, offset: usize, count: usize) -> ylmcl_contract::DownloadTaskPage {
        let issues = self.tasks.history().to_vec();
        let jobs = self.tasks.jobs.lock().unwrap();
        let (tasks, next_offset) = jobs.page(offset, count);
        ylmcl_contract::DownloadTaskPage {
            next_offset,
            tasks,
            issues,
        }
    }

    pub fn download_origin_activity(&self) -> Vec<ylmcl_contract::DownloadOriginActivity> {
        self.download_runtime
            .origin_activity()
            .into_iter()
            .map(|source| ylmcl_contract::DownloadOriginActivity {
                origin: source.origin,
                request_limit: source.request_limit,
                active_requests: source.active_requests,
                queued_requests: source.queued_requests,
                network_bytes: source.network_bytes,
                retry_after_ms: source.retry_after_ms,
            })
            .collect()
    }

    pub(crate) async fn download_result<T: serde::de::DeserializeOwned>(
        &self,
        id: &str,
    ) -> Result<T, CommandError> {
        let job = self.tasks.get(id)?;
        match job.wait().await {
            JobOutcome::Completed(result) => {
                T::deserialize(result.as_ref()).map_err(|e| error(e.to_string()))
            }
            JobOutcome::Failed(error) => Err(error),
            JobOutcome::Cancelled => Err(crate::source::cancellation_error(
                if job.preserve_for_exit() {
                    "download interrupted and saved for resume"
                } else {
                    "download cancelled"
                },
            )),
            JobOutcome::Succeeded(_) => Err(error(
                "task produced an install receipt instead of an acquisition result",
            )),
        }
    }
    async fn install_download_task(
        &self,
        job: &Arc<Job>,
        request: StartInstallRequest,
    ) -> Result<JobOutcome, CommandError> {
        loop {
            if !job.cancel.ready().await {
                return Err(crate::source::cancellation_error("before installation"));
            }
            match self.start_install_job(request.clone(), Some(Arc::clone(job)), None)? {
                crate::InstallAdmission::Started(_) => return Ok(job.wait().await),
                crate::InstallAdmission::Waiting(previous) => {
                    job.set_phase("waiting_for_install");
                    tokio::select! {
                        _ = job.cancel.wait() => return Err(crate::source::cancellation_error("while waiting to install")),
                        _ = previous.wait() => {}
                    }
                }
            }
        }
    }
    pub fn list_downloads(&self) -> ylmcl_contract::DownloadTaskList {
        let mut initial = BTreeMap::new();
        let mut issues = self.tasks.load_history(Some(&mut initial)).to_vec();
        let entries: Vec<_> = self
            .tasks
            .jobs
            .lock()
            .unwrap()
            .by_id
            .values()
            .cloned()
            .collect();
        let mut tasks = Vec::with_capacity(entries.len());
        for entry in entries {
            if matches!(&entry,TaskEntry::Live(job) if job.was_discarded()) {
                continue;
            }
            if let TaskEntry::Succeeded {
                summary,
                completed_here: false,
                ..
            } = &entry
            {
                if let Some(snapshot) = initial.remove(&summary.task_id) {
                    if snapshot.execution_id == summary.execution_id {
                        tasks.push(snapshot);
                        continue;
                    }
                }
            }
            match entry.snapshot() {
                Ok(snapshot) => tasks.push(snapshot),
                Err(error) => issues.push(error),
            }
        }
        tasks.sort_by_key(|task| std::cmp::Reverse(task.created_unix_ms));
        ylmcl_contract::DownloadTaskList { tasks, issues }
    }
    /// A folder shortcut is read-only and belongs to a single failed attempt.
    pub fn download_conflict_folder(
        &self,
        id: &str,
        execution: &str,
    ) -> Result<PathBuf, CommandError> {
        let changed = || CommandError::invalid_argument("任务已变化，请重新核对下载任务。");
        let job = self.tasks.entry(id)?.job()?;
        let (target, error) = {
            let guard = job.task_record.lock().unwrap();
            let record = guard.as_ref().ok_or_else(changed)?;
            let DownloadRecipe::Resource(request) = &record.recipe else {
                return Err(changed());
            };
            if record.foreign
                || record.facts.task_id != id
                || record.facts.execution_id != execution
                || record.facts.state != State::Failed
                || record.facts.instance_id.as_ref() != Some(&request.instance_id)
            {
                return Err(changed());
            }
            request.validate()?;
            let target = request.target.clone().unwrap_or_else(|| {
                ylmcl_contract::ResourceInstallTarget::Mods {
                    instance_id: request.instance_id.clone(),
                }
            });
            (target, record.facts.error.clone().ok_or_else(changed)?)
        };
        let dirs =
            crate::resource_install::resource_root(self.require_data_dir()?, target.instance_id())?;
        crate::resource_install::conflict_folder(dirs, &target, &error)
    }

    pub fn download_status(&self, id: &str) -> Result<DownloadTaskSnapshot, CommandError> {
        self.tasks.entry(id)?.snapshot()
    }
    pub async fn wait_download(&self, id: &str) -> Result<DownloadTaskSnapshot, CommandError> {
        let entry = self.tasks.entry(id)?;
        if let TaskEntry::Live(job) = &entry {
            if job.is_live() {
                job.wait().await;
            }
        }
        entry.snapshot()
    }
    pub fn dismiss_download(&self, id: &str) -> Result<(), CommandError> {
        self.tasks.dismiss(id, &self.config, &self.coordination)
    }
    pub fn start_download(
        &self,
        mut recipe: DownloadRecipe,
    ) -> Result<DownloadTaskSnapshot, CommandError> {
        // Bind legacy callers once at submission. Retry must never rebind.
        if let DownloadRecipe::ModUpdate(request) = &mut recipe {
            self.bind_mod_update(request)?;
        }
        // The next process may have another working directory. Freeze the
        // user's local source before the durable intent becomes observable.
        let local = match &mut recipe {
            DownloadRecipe::ImportPack(request) => Some(&mut request.pack.path),
            DownloadRecipe::PreparePack(request) => Some(&mut request.path),
            _ => None,
        };
        if let Some(path) = local {
            *path = std::path::absolute(&*path)
                .map_err(|e| CommandError::invalid_argument(format!("invalid pack path: {e}")))?;
        }
        if let DownloadRecipe::Install(request) = recipe {
            let started = self.start_install(request)?;
            return self.download_status(&started.job_id);
        }
        if let DownloadRecipe::PreparePrismCopy(request) = &recipe {
            crate::modpack::independent::validate(self.require_data_dir()?, request)?;
        }
        if let DownloadRecipe::CatalogPack(request) = &recipe {
            crate::catalog_install::validate(&request.release)?;
        }
        if let DownloadRecipe::Url(request) = &mut recipe {
            crate::url_download::validate_request(request)?;
        }
        let state = self.inner.lock().unwrap();
        if state.shutting_down {
            return Err(CommandError::invalid_argument("启动器正在退出。"));
        }
        let (_, title, _) = recipe_identity(&recipe);
        let job = Arc::new(Job::new(crate::job::next_id(), PathBuf::new(), title));
        self.tasks.register(
            &job,
            crate::url_download::durable_recipe(&recipe),
            self.config.data_dir.as_deref(),
            self.configured_file_cache(None)?,
        )?;
        let snapshot = job.task_snapshot();
        self.dispatch_download(job, recipe);
        Ok(snapshot)
    }
    pub fn retry_download(&self, id: &str) -> Result<DownloadTaskSnapshot, CommandError> {
        let state = self.inner.lock().unwrap();
        if state.shutting_down {
            return Err(CommandError::invalid_argument("启动器正在退出。"));
        }
        let (job, recipe) = self.tasks.retry(id)?;
        let snapshot = job.task_snapshot();
        self.dispatch_download(job, recipe);
        Ok(snapshot)
    }
    fn dispatch_download(&self, job: Arc<Job>, recipe: DownloadRecipe) {
        let tasks = Arc::clone(&self.tasks);
        let service = self.clone();
        let prepared_only = matches!(
            &recipe,
            DownloadRecipe::PreparePack(_)
                | DownloadRecipe::PrepareOnlinePack(_)
                | DownloadRecipe::PreparePrismCopy(_)
        );
        let sharing = self.clone();
        let maintenance = self.download_runtime.clone();
        let cleanup_config = self.config.clone();
        let cleanup_coordination = Arc::clone(&self.coordination);
        tokio::spawn(async move {
            let task_job = Arc::clone(&job);
            let pipeline = tokio::spawn(async move {
                task_job.checkpoint().await?;
                let ready = if matches!(
                    &recipe,
                    DownloadRecipe::ImportPack(_)
                        | DownloadRecipe::OnlinePack(_)
                        | DownloadRecipe::CatalogPack(_)
                        | DownloadRecipe::PreparePack(_)
                        | DownloadRecipe::PreparePrismCopy(_)
                        | DownloadRecipe::PrepareOnlinePack(_)
                ) {
                    task_job.resume_prepared_pack(&service).await?
                } else {
                    None
                };
                let imported = if let Some(imported) = ready {
                    if matches!(
                        &recipe,
                        DownloadRecipe::PreparePack(_)
                            | DownloadRecipe::PrepareOnlinePack(_)
                            | DownloadRecipe::PreparePrismCopy(_)
                    ) {
                        return completed(imported);
                    }
                    imported
                } else {
                    match recipe {
                        DownloadRecipe::Install(request) => {
                            return service.install_download_task(&task_job, request).await;
                        }
                        DownloadRecipe::ImportPack(request) => {
                            crate::modpack::import_local(
                                &service,
                                &task_job,
                                service.require_data_dir()?,
                                request.pack,
                            )
                            .await?
                        }
                        DownloadRecipe::OnlinePack(request) => {
                            service
                                .run_online_pack_import(&task_job, request.pack)
                                .await?
                        }
                        DownloadRecipe::CatalogPack(request) => {
                            crate::catalog_install::prepare(&service, &task_job, request).await?
                        }
                        DownloadRecipe::PreparePrismCopy(request) => {
                            return completed(
                                crate::modpack::independent::import(&service, &task_job, request)
                                    .await?,
                            );
                        }
                        DownloadRecipe::PreparePack(request) => {
                            let result = crate::modpack::import_local(
                                &service,
                                &task_job,
                                service.require_data_dir()?,
                                request,
                            )
                            .await?;
                            return completed(result);
                        }
                        DownloadRecipe::PrepareOnlinePack(request) => {
                            let result = service.run_online_pack_import(&task_job, request).await?;
                            return completed(result);
                        }
                        DownloadRecipe::Resource(request) => {
                            let result = service.run_resource_install(&task_job, request).await?;
                            return completed(result);
                        }
                        DownloadRecipe::Url(request) => {
                            let result = service.save_download_link(&task_job, request).await?;
                            return completed(result);
                        }
                        DownloadRecipe::Java(request) => {
                            let result = service.install_java_task(&task_job, request).await?;
                            return completed(result);
                        }
                        DownloadRecipe::JavaAuto { major } => {
                            let result = service.install_auto_java_task(&task_job, major).await?;
                            return completed(result);
                        }
                        DownloadRecipe::ModUpdate(request) => {
                            let result = service.run_mod_update(&task_job, request).await?;
                            return completed(result);
                        }
                    }
                };
                // This checkpoint makes a retry reuse the already created instance.
                let request = task_job.attach_prepared(&imported, service.require_data_dir()?)?;
                for stage in &mut *task_job.stages.lock().unwrap() {
                    if stage.state == StageState::Active {
                        stage.state = StageState::Done;
                    }
                }
                service.install_download_task(&task_job, request).await
            });
            let outcome = match pipeline.await {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(e))
                    if e.code == ErrorCode::Cancelled || job.control_mode().stop_requested() =>
                {
                    JobOutcome::Cancelled
                }
                Ok(Err(e)) => JobOutcome::Failed(e),
                Err(e) => JobOutcome::Failed(error(format!("download task failed: {e}"))),
            };
            let mut outcome = outcome;
            if !job.is_finished()
                && matches!(outcome, JobOutcome::Cancelled)
                && !job.preserve_for_exit()
            {
                if let Err(error) =
                    job.cleanup_owned_instance(&cleanup_config, &cleanup_coordination)
                {
                    outcome = JobOutcome::Failed(error);
                }
            }
            let completed = matches!(&outcome, JobOutcome::Completed(_));
            if completed && prepared_only {
                if let Some(id) = job.owned_instance() {
                    sharing.auto_after_publication(&job, id).await;
                }
            }
            // Installs already schedule a sweep after publication. Standalone
            // cache-writing downloads must not have to wait for a base install
            // to enforce the advisory budget. Warm-only and purely local jobs
            // do not schedule extra maintenance.
            if completed && job.transferred_network_bytes() > 0 {
                if let Some(Some(cache)) = job.pinned_cache() {
                    if ylmcl_download::is_download_cache(&cache) {
                        maintenance.schedule_cache_gc(
                            cache,
                            cleanup_config.cache_gc.clone(),
                            Default::default(),
                        );
                    }
                }
            }
            job.finish(outcome);
            if completed {
                tasks.release_completed_result(&job);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn archive_byte_counts_do_not_prove_a_stage_finished_or_invent_a_total() {
        let job = Job::new("pack".into(), PathBuf::new(), "preview".into());
        job.import_update(&PackImportUpdate::ResolvingSource);
        for total in [None, Some(1024)] {
            job.import_update(&PackImportUpdate::DownloadingArchive {
                name: "pack.zip".into(),
                downloaded: 1024,
                total,
            });
            let stages = job.stages.lock().unwrap();
            let archive = stages
                .iter()
                .find(|s| s.id == "downloading_archive")
                .unwrap();
            assert_eq!(archive.unit.as_deref(), Some("bytes"));
            assert_eq!((archive.completed, archive.total), (Some(1024), total));
            assert_eq!(archive.state, StageState::Active);
            assert_eq!(
                stages
                    .iter()
                    .find(|s| s.id == "resolving_source")
                    .unwrap()
                    .state,
                StageState::Done
            );
        }
        job.import_update(&PackImportUpdate::ReadingManifest);
        assert_eq!(
            job.stages
                .lock()
                .unwrap()
                .iter()
                .find(|s| s.id == "downloading_archive")
                .unwrap()
                .state,
            StageState::Done
        );
    }

    #[test]
    fn history_index_preserves_ties_and_tracks_replacement_and_dismissal() {
        let finished = |id: &str, created| TaskEntry::Succeeded {
            summary: DownloadTaskSummary {
                task_id: id.into(),
                execution_id: "attempt".into(),
                kind: "install".into(),
                title: id.into(),
                instance_id: None,
                created_unix_ms: created,
                state: State::Succeeded,
                phase: "done".into(),
            },
            path: PathBuf::from(id),
            completed_here: false,
        };
        let mut jobs = TaskIndex::default();
        for (id, stamp) in [("a", 4), ("b", 4), ("c", 2), ("d", 3)] {
            jobs.insert(id.into(), finished(id, stamp));
        }
        let (page, next) = jobs.page(0, 2);
        assert_eq!(
            page.iter().map(|t| t.task_id.as_str()).collect::<Vec<_>>(),
            ["b", "a"]
        );
        assert_eq!(next, Some(2));
        let (page, next) = jobs.page(2, 2);
        assert_eq!(
            page.iter().map(|t| t.task_id.as_str()).collect::<Vec<_>>(),
            ["d", "c"]
        );
        assert_eq!(next, None);
        jobs.insert("c".into(), finished("c", 5));
        jobs.remove("b");
        let (page, next) = jobs.page(0, 50);
        assert_eq!(
            page.iter().map(|t| t.task_id.as_str()).collect::<Vec<_>>(),
            ["c", "a", "d"]
        );
        assert_eq!(next, None);
        assert!(jobs.page(usize::MAX, 50).0.is_empty());
    }

    #[test]
    fn idle_activity_does_not_include_five_hundred_completed_tasks() {
        let service = AppService::new(crate::AppConfig::default()).unwrap();
        for index in 0..500 {
            let job = Arc::new(Job::new(
                format!("fixture-{index}"),
                PathBuf::new(),
                "fixture".into(),
            ));
            service
                .tasks
                .register(
                    &job,
                    DownloadRecipe::Install(StartInstallRequest::new("fixture", "game")),
                    None,
                    None,
                )
                .unwrap();
            job.finish(completed(json!({"fixture": "large result".repeat(200)})).unwrap());
        }
        let active = service.active_downloads();
        assert!(active.tasks.is_empty());
        assert!(serde_json::to_vec(&active).unwrap().len() < 512);
        let page = service.download_history(0, 20);
        assert_eq!(page.tasks.len(), 20);
        assert_eq!(page.next_offset, Some(20));
        let detail =
            serde_json::to_value(service.download_status(&page.tasks[0].task_id).unwrap()).unwrap();
        assert!(detail["result"]["fixture"].is_string());
        assert!(detail["execution"].get("outcome").is_none());
    }

    fn register(dir: &Path, tasks: &Tasks) -> Arc<Job> {
        let job = Arc::new(Job::new(
            crate::job::next_id(),
            PathBuf::new(),
            "Fixture".into(),
        ));
        tasks
            .register(
                &job,
                DownloadRecipe::Install(StartInstallRequest::new("fixture", dir.join("game"))),
                Some(dir),
                Some(dir.join("cache")),
            )
            .unwrap();
        job
    }

    #[test]
    fn dismissing_a_stale_attempt_keeps_the_new_execution() {
        let dir = tempfile::tempdir().unwrap();
        let config = crate::AppConfig {
            data_dir: Some(dir.path().to_path_buf()),
            ..Default::default()
        };
        let first = AppService::new(config.clone()).unwrap();
        let job = register(dir.path(), &first.tasks);
        job.finish(JobOutcome::Failed(error("first attempt")));
        let second = AppService::new(config).unwrap();
        let (retried, _) = second.tasks.retry(&job.id).unwrap();
        retried.finish(completed(json!({"fixture": "second result"})).unwrap());
        assert!(first.dismiss_download(&job.id).is_err());
        let current = first.download_status(&job.id).unwrap();
        assert_eq!(current.attempt, 2);
        assert_eq!(current.state, State::Succeeded);
        first.dismiss_download(&job.id).unwrap();
    }

    #[test]
    fn history_summary_validates_discarded_results_before_showing_a_success() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = Tasks::default();
        let job = register(dir.path(), &tasks);
        job.finish(completed(json!("payload-marker")).unwrap());
        let path = dir
            .path()
            .join("acquisition/tasks")
            .join(format!("{}.json", job.id));
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("\"payload-marker\""));
        for payload in [
            r#"{"child":[true,null,-1,2.5,"ok"]}"#.to_owned(),
            r#"{"child":[1e999]}"#.to_owned(),
            r#"{"\uD800":1}"#.to_owned(),
            format!("{}0{}", "[".repeat(140), "]".repeat(140)),
        ] {
            let bytes = saved.replace("\"payload-marker\"", &payload);
            let entry = history_entry(bytes.as_bytes(), path.clone());
            assert_eq!(entry.is_ok(), decode_record(bytes.as_bytes()).is_ok());
            if let Ok(entry) = entry {
                assert!(matches!(entry, TaskEntry::Succeeded { .. }));
            }
        }
    }

    #[tokio::test]
    async fn completed_receipts_are_released_and_can_still_be_read_or_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let config = crate::AppConfig {
            data_dir: Some(dir.path().into()),
            ..Default::default()
        };
        let service = AppService::new(config.clone()).unwrap();
        let job = register(dir.path(), &service.tasks);
        let id = job.id.clone();
        let weak_job = Arc::downgrade(&job);
        let receipt = json!({ "content": "abc".repeat(90_000) });
        let outcome = completed(receipt.clone()).unwrap();
        job.finish(outcome.clone());
        let expected = serde_json::to_value(service.download_status(&id).unwrap()).unwrap();
        let status = service.status(&id).unwrap();
        service.tasks.release_completed_result(&job);
        drop(job);
        assert!(weak_job.upgrade().is_none());
        assert_eq!(service.wait(&id).await.unwrap(), outcome);
        assert_eq!(
            service.download_result::<Value>(&id).await.unwrap(),
            receipt
        );
        assert_eq!(
            serde_json::to_value(service.wait_download(&id).await.unwrap()).unwrap(),
            expected
        );
        assert_eq!(
            serde_json::to_value(service.list_downloads().tasks.remove(0)).unwrap(),
            expected
        );
        assert_eq!(service.status(&id).unwrap(), status);
        let reopened = AppService::new(config).unwrap();
        assert_eq!(
            serde_json::to_value(reopened.download_status(&id).unwrap()).unwrap(),
            expected
        );
        assert!(reopened.wait(&id).await.is_err());
        assert!(matches!(
            reopened.tasks.jobs.lock().unwrap().get(&id),
            Some(TaskEntry::Succeeded { .. })
        ));
        reopened.dismiss_download(&id).unwrap();
        assert_eq!(service.download_history(0, 1).tasks[0].task_id, id);
        assert!(service.download_status(&id).is_err());
        assert_eq!(service.list_downloads().issues.len(), 1);
        service.dismiss_download(&id).unwrap();
        assert!(service.download_history(0, 1).tasks.is_empty());
    }

    #[test]
    fn a_compacted_history_observation_rejects_replacement_without_recovering_it() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = Tasks::default();
        let job = register(dir.path(), &tasks);
        job.finish(completed(json!({"fixture":"prior result"})).unwrap());
        tasks.release_completed_result(&job);
        let mut replacement = job.task_record.lock().unwrap().as_ref().unwrap().clone();
        let path = replacement.path.clone().unwrap();
        let entry = tasks.entry(&job.id).unwrap();
        let previous_execution = replacement.facts.execution_id.clone();

        replacement.facts.execution_id = "another-execution".into();
        let bytes = serde_json::to_vec(&replacement).unwrap();
        ylmcl_storage::write_atomic_blocking(&path, &bytes).unwrap();
        assert!(entry.snapshot().is_err());

        // The same ID is not evidence of the indexed terminal state either.
        // Restore/retry can recover active records; this read must not do so.
        replacement.facts.execution_id = previous_execution;
        replacement.facts.state = State::Running;
        let bytes = serde_json::to_vec(&replacement).unwrap();
        ylmcl_storage::write_atomic_blocking(&path, &bytes).unwrap();
        assert!(entry.snapshot().is_err());
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }

    #[test]
    #[ignore = "controlled compacted-receipt observation comparison"]
    fn compacted_observation_experiment() {
        use std::{hint::black_box, time::Instant};

        let root = PathBuf::from(std::env::var_os("YLMCL_TASK_OBSERVATION_DIR").unwrap())
            .join("isolated-history");
        let mode = std::env::var("YLMCL_TASK_OBSERVATION_MODE").unwrap();
        let id_file = root.join("fixture-id.txt");
        if mode == "prepare" {
            if !id_file.exists() {
                std::fs::create_dir_all(&root).unwrap();
                let tasks = Tasks::default();
                let job = register(&root, &tasks);
                let members = (0..8000)
                    .map(|id| {
                        json!({"file":format!("test/archive/member-{id}.jar"),
                        "sha1":"0000000000000000000000000000000000000000",
                        "source":"synthetic", "size":123_456, "warnings":[]})
                    })
                    .collect::<Vec<_>>();
                job.finish(completed(json!({"members":members})).unwrap());
                tasks.release_completed_result(&job);
                std::fs::write(id_file, &job.id).unwrap();
            }
            return;
        }
        assert!(matches!(mode.as_str(), "legacy" | "direct"));
        let id = std::fs::read_to_string(id_file).unwrap();
        let tasks = Tasks::load(Some(&root)).unwrap();
        let entry = tasks.entry(&id).unwrap();
        let TaskEntry::Succeeded { path, .. } = &entry else {
            panic!("fixture expected to be compacted");
        };
        let bytes = std::fs::metadata(path).unwrap().len();
        let query = || {
            if mode == "legacy" {
                entry.job().unwrap().task_snapshot()
            } else {
                entry.snapshot().unwrap()
            }
        };
        assert_eq!(
            query().result.unwrap()["members"].as_array().unwrap().len(),
            8000
        );
        let count = 64;
        let start = Instant::now();
        for _ in 0..count {
            black_box(query());
        }
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        println!("task_probe,{mode},{bytes},{count},{elapsed:.3}");
    }

    #[tokio::test]
    async fn a_failed_checkpoint_keeps_the_completed_result_available() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = Tasks::default();
        let job = register(dir.path(), &tasks);
        let id = job.id.clone();
        // A directory cannot be replaced by the atomic task file.
        let occupied = dir.path().join("occupied");
        std::fs::create_dir(&occupied).unwrap();
        job.task_record.lock().unwrap().as_mut().unwrap().path = Some(occupied);
        let outcome = completed(json!({ "content": "kept in memory" })).unwrap();
        job.finish(outcome.clone());
        tasks.release_completed_result(&job);
        drop(job);
        let retained = tasks.live_job(&id).unwrap();
        assert!(retained.task_snapshot().persistence_error.is_some());
        assert_eq!(retained.wait().await, outcome);
    }

    #[test]
    fn retry_rechecks_the_terminal_decision_even_with_the_same_execution_id() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = Tasks::default();
        let job = register(dir.path(), &tasks);
        job.finish(JobOutcome::Failed(error("initial view")));
        let observer = Tasks::load(Some(dir.path())).unwrap();
        let mut record = job.task_record.lock().unwrap().as_ref().unwrap().clone();
        let path = record.path.clone().unwrap();
        {
            let _lease = acquire_path_lease(Some(&path)).unwrap();
            record.facts.state = State::Succeeded;
            record.facts.result = Some(Arc::new(json!({"authoritative":true})));
            ylmcl_storage::write_atomic_blocking(path, &serde_json::to_vec(&record).unwrap())
                .unwrap();
        }
        assert!(observer.retry(&job.id).is_err());
        let current = observer.get(&job.id).unwrap().task_snapshot();
        assert_eq!(current.state, State::Succeeded);
        assert_eq!(current.execution_id, record.facts.execution_id);
        assert_eq!(current.result.unwrap()["authoritative"], true);
    }

    #[test]
    fn stale_retry_refreshes_the_stored_history_before_another_request() {
        let dir = tempfile::tempdir().unwrap();
        let owner = Tasks::default();
        let job = register(dir.path(), &owner);
        job.finish(JobOutcome::Failed(error("first")));
        let observer = Tasks::load(Some(dir.path())).unwrap();
        let (retry, _) = owner.retry(&job.id).unwrap();
        retry.finish(JobOutcome::Failed(error("second")));
        assert!(observer.retry(&job.id).is_err());
        assert_eq!(observer.get(&job.id).unwrap().task_snapshot().attempt, 2);
        assert_eq!(
            observer.retry(&job.id).unwrap().0.task_snapshot().attempt,
            3
        );
    }

    #[test]
    fn a_second_service_cannot_resume_or_discard_an_active_writer() {
        let dir = tempfile::tempdir().unwrap();
        let owner = Tasks::default();
        let job = register(dir.path(), &owner);
        let observer = Tasks::load(Some(dir.path())).unwrap();
        let observed = observer.get(&job.id).unwrap();
        assert_eq!(observed.task_snapshot().state, State::Running);
        assert!(!observed.task_snapshot().can_retry);
        assert!(observer.retry(&job.id).is_err());
        assert!(acquire_record_lease(&observed).is_err());
        job.finish(JobOutcome::Failed(error("owner settled")));
        assert_eq!(observed.task_snapshot().state, State::Failed);
        let (retry, _) = observer.retry(&job.id).unwrap();
        assert_eq!(retry.task_snapshot().attempt, 2);
        assert!(acquire_record_lease(&job).is_err());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_waits_for_a_terminal_task_to_finish_writing() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = Arc::new(Tasks::default());
        let job = register(dir.path(), &tasks);
        let (blocked, blocked_rx) = tokio::sync::oneshot::channel();
        let (release, release_rx) = tokio::sync::oneshot::channel();
        let blocked_job = Arc::clone(&job);
        let blocker = tokio::task::spawn_blocking(move || {
            let _saving = blocked_job.saving.lock().unwrap();
            blocked.send(()).unwrap();
            let _ = release_rx.blocking_recv();
        });
        blocked_rx.await.unwrap();

        let finishing_job = Arc::clone(&job);
        let finisher = std::thread::spawn(move || {
            finishing_job.finish(completed(json!({"verified": true})).unwrap());
        });
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !job.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();

        let closing = Arc::clone(&tasks);
        let mut shutdown = tokio::spawn(async move { closing.shutdown().await });
        let early =
            tokio::time::timeout(std::time::Duration::from_millis(100), &mut shutdown).await;
        release.send(()).unwrap();
        blocker.await.unwrap();
        finisher.join().unwrap();
        assert!(early.is_err(), "shutdown returned before the checkpoint");
        shutdown.await.unwrap();

        let recovered = Tasks::load(Some(dir.path())).unwrap();
        let snapshot = recovered.get(&job.id).unwrap().task_snapshot();
        assert_eq!(snapshot.state, State::Succeeded);
        assert_eq!(snapshot.result.unwrap()["verified"], true);
        assert!(tasks.active.jobs().is_empty());
    }

    #[test]
    fn waiting_for_a_checkpoint_yields_the_executor_before_the_writer_finishes() {
        use std::{
            future::{poll_fn, Future},
            sync::mpsc,
            task::Poll,
            time::{Duration, Instant},
        };

        let dir = tempfile::tempdir().unwrap();
        let tasks = Tasks::default();
        let job = register(dir.path(), &tasks);
        let saving = job.saving.lock().unwrap();
        let outcome = completed(json!({"verified":true})).unwrap();
        let finisher = std::thread::spawn({
            let job = job.clone();
            let outcome = outcome.clone();
            move || job.finish(outcome)
        });
        let until = Instant::now() + Duration::from_secs(5);
        while !job.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        let observed_result = job.is_finished();
        let (start, started) = mpsc::channel();
        let (send, returned) = mpsc::channel();
        let waiting_job = Arc::clone(&job);
        let waiter = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            runtime.block_on(async {
                let wait = waiting_job.wait();
                tokio::pin!(wait);
                start.send(()).unwrap();
                let first = poll_fn(|cx| Poll::Ready(wait.as_mut().poll(cx))).await;
                send.send(first.is_pending()).unwrap();
                match first {
                    Poll::Ready(result) => result,
                    Poll::Pending => wait.await,
                }
            })
        });
        let start_result = started.recv_timeout(Duration::from_secs(5));
        let polled_while_checkpoint_was_held = returned.recv_timeout(Duration::from_secs(1));
        drop(saving);
        finisher.join().unwrap();
        assert_eq!(waiter.join().unwrap(), outcome);
        assert!(observed_result && start_result.is_ok());
        assert_eq!(polled_while_checkpoint_was_held, Ok(true));
    }

    #[test]
    fn interrupted_recipes_create_a_new_execution_and_keep_the_visible_identity() {
        for recipe in [
            json!({"kind":"install","request":{"target":{"kind":"directory","version":"fixture","game_dir":"game"}}}),
            json!({"kind":"install","request":{"target":{"kind":"instance","instance_id":"fixture"}}}),
            json!({"kind":"import_pack","request":{"pack":{"path":"pack.mrpack"},"installer_java":null}}),
            json!({"kind":"online_pack","request":{"pack":{"project_id":"project","file_id":"file"},"installer_java":null}}),
            json!({"kind":"resource","request":{"instance_id":"instance","project_id":"project","game_version":"fixture","file_id":"file"}}),
            json!({"kind":"mod_update","request":{"instance_id":"instance","row_id":"row","source_id":"modrinth-v2","project_id":"project","version_id":"version","file_id":"file","expected_sha1":"0000000000000000000000000000000000000000","file_name":"mod.jar"}}),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let tasks = Tasks::default();
            let job = Arc::new(Job::new(
                crate::job::next_id(),
                PathBuf::new(),
                "Fixture".into(),
            ));
            let recipe: DownloadRecipe = serde_json::from_value(recipe).unwrap();
            tasks
                .register(
                    &job,
                    recipe.clone(),
                    Some(dir.path()),
                    Some(dir.path().join("cache")),
                )
                .unwrap();
            let before = job.task_snapshot();
            job.task_lease.lock().unwrap().take();
            let recovered = Tasks::load(Some(dir.path())).unwrap();
            let pending = recovered.get(&job.id).unwrap().task_snapshot();
            assert_eq!(pending.state, State::RequiresResume);
            let install =
                matches!(&recipe,DownloadRecipe::Install(r) if r.instance_id()==Some("fixture"));
            assert_eq!(
                recovered.interrupted_install("fixture"),
                install.then(|| job.id.clone())
            );
            assert_eq!(recovered.interrupted_install("a-different-copy"), None);
            let (retried, restored_recipe) = recovered.retry(&job.id).unwrap();
            assert!(recovered.interrupted_install("fixture").is_none());
            let after = retried.task_snapshot();
            assert_eq!(
                serde_json::to_value(restored_recipe).unwrap(),
                serde_json::to_value(recipe).unwrap()
            );
            assert_eq!(after.task_id, before.task_id);
            assert_ne!(after.execution_id, before.execution_id);
            assert_eq!(after.attempt, 2);
            assert_eq!(after.previous_attempts[0].state, State::RequiresResume);
            assert!(after.result.is_none());
        }
    }

    #[test]
    fn explicit_cancel_exit_and_a_late_cancel_keep_their_distinct_results() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = Tasks::default();
        let cancelled = register(dir.path(), &tasks);
        cancelled.request_cancel();
        let interrupted = register(dir.path(), &tasks);
        interrupted.interrupt();
        interrupted.finish(JobOutcome::Cancelled);
        let success = register(dir.path(), &tasks);
        success.finish(completed(json!({"verified":true})).unwrap());
        assert!(!success.request_cancel());
        success.interrupt();
        cancelled.task_lease.lock().unwrap().take();
        let recovered = Tasks::load(Some(dir.path())).unwrap();
        assert_eq!(
            recovered.get(&cancelled.id).unwrap().task_snapshot().state,
            State::Cancelled
        );
        assert!(
            !recovered
                .get(&cancelled.id)
                .unwrap()
                .task_snapshot()
                .can_retry
        );
        assert_eq!(
            recovered
                .get(&interrupted.id)
                .unwrap()
                .task_snapshot()
                .state,
            State::RequiresResume
        );
        assert_eq!(
            recovered.get(&success.id).unwrap().task_snapshot().state,
            State::Succeeded
        );
    }

    #[tokio::test]
    async fn shutdown_cannot_claim_it_interrupted_an_admitted_publication() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = Tasks::default();
        let job = register(dir.path(), &tasks);
        job.begin_file_commit().await.unwrap();
        job.interrupt();
        assert!(!job.cancel.is_cancelled());
        assert!(!job.request_cancel());
        assert!(
            !job.preserve_for_exit(),
            "shutdown did not win the publication gate"
        );
        job.finish(JobOutcome::Failed(error("fixture publication error")));
        assert_eq!(job.task_snapshot().state, State::Failed);
    }

    #[tokio::test]
    async fn a_display_event_does_not_seal_publication_or_override_user_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = Tasks::default();
        let job = register(dir.path(), &tasks);
        job.record(&InstallEvent::StateChanged(InstallState::Committing));
        assert_eq!(job.control_mode(), ControlMode::Open);
        job.interrupt();
        assert!(job.preserve_for_exit());
        assert!(job.request_cancel());
        job.interrupt();
        assert!(!job.preserve_for_exit());
        assert!(job.admit_publication().await.is_err());
        job.finish(JobOutcome::Cancelled);
        assert_eq!(job.task_snapshot().state, State::Cancelled);
    }

    #[test]
    fn old_attempts_cannot_overwrite_a_retry_and_full_progress_is_not_commit() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = Tasks::default();
        let failed = register(dir.path(), &tasks);
        failed.finish(JobOutcome::Failed(error("fixture failure")));
        let (retry, _) = tasks.retry(&failed.id).unwrap();
        let current = retry.task_snapshot();
        failed.finish(completed(json!({"late":true})).unwrap());
        retry.record(&InstallEvent::Planned {
            files: 1,
            bytes: 5,
            asset_objects: 0,
        });
        retry.record(&InstallEvent::FileStaged {
            id: 1,
            target: dir.path().join("game/client.jar"),
        });
        retry.persist();
        retry.task_lease.lock().unwrap().take();
        let loaded = Tasks::load(Some(dir.path()))
            .unwrap()
            .get(&failed.id)
            .unwrap();
        let snapshot = loaded.task_snapshot();
        assert_eq!(snapshot.execution_id, current.execution_id);
        assert_eq!(snapshot.state, State::RequiresResume);
        assert_eq!(
            snapshot.previous_attempts[0]
                .error
                .as_ref()
                .unwrap()
                .message,
            "fixture failure"
        );
        assert!(snapshot.result.is_none());
    }

    #[tokio::test]
    async fn checkpoint_failure_rejects_work_before_dispatch() {
        let dir = tempfile::tempdir().unwrap();
        let service = Arc::new(
            AppService::new(crate::AppConfig {
                data_dir: Some(dir.path().into()),
                ..Default::default()
            })
            .unwrap(),
        );
        std::fs::create_dir_all(dir.path().join("acquisition")).unwrap();
        std::fs::write(
            dir.path().join("acquisition/tasks"),
            b"blocks checkpoint directory",
        )
        .unwrap();
        assert!(service
            .start_download(DownloadRecipe::Install(StartInstallRequest::new(
                "fixture",
                dir.path().join("game")
            )))
            .is_err());
        assert!(service.list_downloads().tasks.is_empty());
        assert!(service.inner.lock().unwrap().current.is_none());
    }

    #[test]
    fn cold_history_is_shared_without_replacing_active_jobs_or_notifying_the_badge() {
        let dir = tempfile::tempdir().unwrap();
        let old = register(dir.path(), &Tasks::default());
        old.finish(completed(json!("old result")).unwrap());
        let service = AppService::new(crate::AppConfig {
            data_dir: Some(dir.path().into()),
            ..Default::default()
        })
        .unwrap();
        let live = register(dir.path(), &service.tasks);
        assert_eq!(service.active_downloads().tasks.len(), 1);
        assert!(service.download_status(&live.id).is_ok());
        assert!(service.tasks.history_issues.get().is_none());
        let revision = service.active_downloads().revision;
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    let page = service.download_history(0, 10);
                    assert_eq!(page.tasks.len(), 1);
                    assert_eq!(page.tasks[0].task_id, old.id);
                    assert!(page.issues.is_empty());
                });
            }
        });
        assert!(Arc::ptr_eq(&service.tasks.get(&live.id).unwrap(), &live));
        assert_eq!(service.active_downloads().revision, revision);
        assert_eq!(service.download_success_cursor(), 0);
        live.finish(completed(json!("new result")).unwrap());
        assert_eq!(service.download_history(0, 10).tasks.len(), 2);
    }

    #[test]
    fn first_complete_list_transfers_results_but_later_reads_revalidate_them() {
        let dir = tempfile::tempdir().unwrap();
        let old = register(dir.path(), &Tasks::default());
        old.finish(completed(json!({"ok": true})).unwrap());
        let service = AppService::new(crate::AppConfig {
            data_dir: Some(dir.path().into()),
            ..Default::default()
        })
        .unwrap();
        let first = service.list_downloads();
        assert_eq!(first.tasks[0].result, Some(json!({"ok":true})));
        let path = old
            .task_record
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .path
            .clone()
            .unwrap();
        std::fs::write(&path, b"changed").unwrap();
        assert_eq!(service.list_downloads().issues.len(), 1);
        assert_eq!(std::fs::read(path).unwrap(), b"changed");
    }

    #[test]
    fn unreadable_history_keeps_instances_available_and_preserves_the_evidence() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("acquisition/tasks")).unwrap();
        let broken = dir.path().join("acquisition/tasks/broken.json");
        std::fs::write(&broken, b"{broken task").unwrap();
        let service = AppService::new(crate::AppConfig {
            data_dir: Some(dir.path().into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(service.list_downloads().issues.len(), 1);
        assert!(service.list_instances().unwrap().instances.is_empty());
        assert_eq!(std::fs::read(broken).unwrap(), b"{broken task");
    }
}
