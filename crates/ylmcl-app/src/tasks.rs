//! The existing Job is the execution and terminal owner. This module stores
//! recipes and projects Jobs for reconnect/restart. It never commits an install.
use crate::unix_ms as now_ms;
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
#[cfg(test)]
use ylmcl_contract::PackImportUpdate;
use ylmcl_contract::{
    CommandError, DownloadAttempt, DownloadExecutionDetails, DownloadKind, DownloadRecipe,
    DownloadStage, DownloadStageState as StageState, DownloadTaskSnapshot,
    DownloadTaskState as State, DownloadTaskSummary, ErrorCode, StartInstallRequest,
};
#[cfg(test)]
use ylmcl_orchestrator::{InstallEvent, InstallState};

mod execution;
mod journal;
mod progress;
mod projection;
mod publication;
mod targets;
#[cfg(test)]
mod tests;
use journal::{
    decode_locked_record, decode_record, history_entry, read_completed_record, read_locked_record,
    restore_record,
};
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data_pack_world: Option<Box<crate::DataPackWorld>>,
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
    /// Derive the status of local processor products only from a complete
    /// install receipt. Some earlier receipts counted their FileStaged events
    /// in the global total without identifying the client or library role.
    fn reconcile_local_staging(&mut self) {
        if self.state != State::Succeeded
            || self.phase != "succeeded"
            || self.error.is_some()
            || !self.execution.failed_files.is_empty()
            || self.execution.failed_files_dropped != 0
            || !self
                .stages
                .iter()
                .any(|s| s.id == "committing" && s.state == StageState::Done)
            || !self
                .stages
                .iter()
                .any(|s| s.id == "installing_loader" && s.state == StageState::Done)
            || !self
                .execution
                .progress
                .as_ref()
                .is_some_and(|p| p.completed > 0 && p.total == Some(p.completed))
        {
            return;
        }
        let Some(activity) = self
            .execution
            .activity
            .as_mut()
            .filter(|a| a.files_in_progress == 0)
        else {
            return;
        };
        for group in &mut activity.file_groups {
            if !matches!(group.role.as_str(), "client" | "library")
                || group.in_progress != 0
                || group.completed >= group.total
            {
                continue;
            }
            if let Some(s) = self.stages.iter_mut().find(|s| {
                s.id == group.role
                    && s.state == StageState::Waiting
                    && s.completed == Some(group.completed as u64)
                    && s.total == Some(group.total as u64)
            }) {
                group.completed = group.total;
                s.completed = s.total;
                s.state = StageState::Done;
            }
        }
    }

    fn into_snapshot(mut self) -> DownloadTaskSnapshot {
        self.reconcile_local_staging();
        // Older receipts also identify how the saved file was verified.
        // Never substitute bytes received (a cache hit may receive none).
        let verified_bytes = if DownloadKind::from_wire(&self.kind) == DownloadKind::Url
            && self.state == State::Succeeded
        {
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

#[derive(Default)]
struct HistoryFilter<'a> {
    states: &'a [State],
    query: String,
    games: &'a [String],
}

impl HistoryFilter<'_> {
    fn matches(&self, state: State, title: &str, instance: Option<&String>) -> bool {
        (self.states.is_empty() || self.states.contains(&state))
            && (self.query.is_empty()
                || title.to_lowercase().contains(&self.query)
                || instance.is_some_and(|id| self.games.contains(id)))
    }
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

    fn page(
        &self,
        offset: usize,
        count: usize,
        filter: &HistoryFilter<'_>,
    ) -> (Vec<DownloadTaskSummary>, Option<usize>) {
        let mut history = self
            .order
            .iter()
            .rev()
            .map(|(_, id)| &self.by_id[id])
            .filter(|entry| entry.in_history(filter))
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
    // A task id survives a retry. Check the attempt on the entry we actually
    // consume, never via a separate UI snapshot followed by another lookup.
    fn require_attempt(&self, expected: Option<&str>) -> Result<(), CommandError> {
        let Some(expected) = expected else {
            return Ok(());
        };
        let current = |record: &TaskRecord| record.facts.execution_id == expected;
        let matches = match self {
            Self::Stored(record) => current(record),
            Self::Succeeded { summary, .. } => summary.execution_id == expected,
            Self::Live(job) => job
                .task_record
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(current),
        };
        if matches {
            Ok(())
        } else {
            Err(CommandError::invalid_argument(
                "任务已经重新开始。请核对最新进度后再操作。",
            ))
        }
    }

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
                summary.task_kind() == DownloadKind::Install
                    && summary.instance_id.as_deref() == Some(instance)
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

    fn in_history(&self, filter: &HistoryFilter<'_>) -> bool {
        let matches = |r: &TaskRecord| {
            filter.matches(r.facts.state, &r.facts.title, r.facts.instance_id.as_ref())
        };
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
                    && matches(record)
            }
            Self::Stored(record) => matches(record),
            Self::Succeeded { summary, .. } => {
                filter.matches(summary.state, &summary.title, summary.instance_id.as_ref())
            }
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
        job.cancel.enable_recovery();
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
        if summary.task_kind() == DownloadKind::Java && summary.state == State::Succeeded {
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

    fn attempt(&self, id: &str, expected: Option<&str>) -> Result<TaskEntry, CommandError> {
        let entry = self.entry(id)?;
        entry.require_attempt(expected)?;
        Ok(entry)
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
        self.register_bound(job, recipe, data_dir, cache, None)
    }
    fn register_bound(
        &self,
        job: &Arc<Job>,
        recipe: DownloadRecipe,
        data_dir: Option<&Path>,
        cache: Option<PathBuf>,
        world: Option<crate::DataPackWorld>,
    ) -> Result<(), CommandError> {
        if job.task_record.lock().unwrap().is_some() {
            return Ok(());
        }
        let kind = recipe.task_kind();
        let instance_id = recipe.initial_instance().map(str::to_owned);
        let source_page = crate::url_download::public_source(&recipe);
        let title = job.activity().title;
        let record = TaskRecord {
            data_pack_world: world.map(Box::new),
            pack_root: if kind.is_pack() {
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
                kind: kind.as_str().to_owned(),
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

    fn retry(
        &self,
        id: &str,
        expected: Option<&str>,
    ) -> Result<(Arc<Job>, DownloadRecipe), CommandError> {
        self.history();
        let mut jobs = self.jobs.lock().unwrap();
        let entry = jobs
            .get(id)
            .ok_or_else(|| CommandError::invalid_argument("unknown task"))?;
        entry.require_attempt(expected)?;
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
        expected: Option<&str>,
        config: &crate::AppConfig,
        coordination: &crate::runtime::SharedCoordination,
    ) -> Result<(), CommandError> {
        self.history();
        let mut jobs = self.jobs.lock().unwrap();
        let entry = jobs
            .get(id)
            .ok_or_else(|| CommandError::invalid_argument("unknown task"))?;
        entry.require_attempt(expected)?;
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

impl Job {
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
        self.history_range(offset, limit.clamp(1, 50), &HistoryFilter::default())
    }

    /// The desktop app displays the loaded pages as one snapshot. Read the
    /// prefix under the same registry lock, not as several independent pages.
    pub fn download_history_prefix(&self, pages: usize) -> ylmcl_contract::DownloadTaskPage {
        self.history_range(
            0,
            pages.max(1).saturating_mul(50),
            &HistoryFilter::default(),
        )
    }

    /// Search every recorded summary before paging. A title search may also
    /// match display names on the current shelf. No receipt bodies are opened.
    pub fn search_download_history(
        &self,
        offset: usize,
        limit: usize,
        states: &[State],
        text: &str,
        matching_games: &[String],
    ) -> ylmcl_contract::DownloadTaskPage {
        self.history_range(
            offset,
            limit.clamp(1, 50),
            &HistoryFilter {
                states,
                query: text.trim().to_lowercase(),
                games: matching_games,
            },
        )
    }

    fn history_range(
        &self,
        offset: usize,
        count: usize,
        filter: &HistoryFilter<'_>,
    ) -> ylmcl_contract::DownloadTaskPage {
        let issues = self.tasks.history().to_vec();
        let jobs = self.tasks.jobs.lock().unwrap();
        let (tasks, next_offset) = jobs.page(offset, count, filter);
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
        started: &DownloadTaskSnapshot,
    ) -> Result<T, CommandError> {
        let job = self
            .tasks
            .attempt(&started.task_id, Some(&started.execution_id))?
            .job()?;
        if !job.is_live() && !job.is_finished() {
            return Err(CommandError::invalid_argument(
                "任务已经中断，请在下载任务中核对进度。",
            ));
        }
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
            crate::game_files::GameDirs::load(self.require_data_dir()?, target.instance_id())?;
        crate::resource_install::conflict_folder(dirs, &target, &error)
    }

    pub fn download_status(&self, id: &str) -> Result<DownloadTaskSnapshot, CommandError> {
        self.tasks.entry(id)?.snapshot()
    }
    pub async fn wait_download(&self, id: &str) -> Result<DownloadTaskSnapshot, CommandError> {
        self.wait_download_attempt(id, None).await
    }
    pub async fn wait_download_attempt(
        &self,
        id: &str,
        expected: Option<&str>,
    ) -> Result<DownloadTaskSnapshot, CommandError> {
        let entry = self.tasks.attempt(id, expected)?;
        if let TaskEntry::Live(job) = &entry {
            if job.is_live() {
                job.wait().await;
            }
        }
        entry.snapshot()
    }
    pub fn dismiss_download(&self, id: &str) -> Result<(), CommandError> {
        self.dismiss_download_attempt(id, None)
    }
    pub fn dismiss_download_attempt(
        &self,
        id: &str,
        expected: Option<&str>,
    ) -> Result<(), CommandError> {
        self.tasks
            .dismiss(id, expected, &self.config, &self.coordination)
    }

    /// A hint alone cannot clear server limits or start a new attempt.
    pub fn network_changed() {
        ylmcl_download::network_changed();
    }

    pub fn retry_waiting_download(&self, id: &str, execution: &str) -> Result<bool, CommandError> {
        let job = self.tasks.attempt(id, Some(execution))?.job()?;
        if !job.is_live()
            || job.is_finished()
            || job.cancel.is_cancelled()
            || job.cancel.is_paused()
        {
            return Ok(false);
        }
        Ok(job.cancel.nudge_network())
    }

    pub fn control_download_attempt(
        &self,
        id: &str,
        expected: Option<&str>,
        action: ylmcl_contract::DownloadAction,
    ) -> Result<bool, CommandError> {
        use ylmcl_contract::DownloadAction;
        let job = self.tasks.attempt(id, expected)?.job()?;
        if job.is_finished() || !job.is_live() {
            return Ok(false);
        }
        Ok(match action {
            DownloadAction::Cancel => job.request_cancel(),
            DownloadAction::Pause => job.set_paused(true),
            DownloadAction::Resume => job.set_paused(false),
        })
    }
}
