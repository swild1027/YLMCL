//! The existing Job is the execution and terminal owner. This module stores
//! recipes and projects Jobs for reconnect/restart. It never commits an install.
use crate::{
    job::{Job, JobOutcome},
    AppService,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, Mutex},
};
use ylmcl_contract::{
    CommandError, DownloadAttempt, DownloadRecipe, DownloadStage, DownloadStageState as StageState,
    DownloadTaskSnapshot, DownloadTaskState as State, ErrorCode, PackImportUpdate,
    StartInstallRequest,
};
use ylmcl_orchestrator::{InstallEvent, InstallState};

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct TaskRecord {
    recipe: DownloadRecipe,
    snapshot: DownloadTaskSnapshot,
    prepared_result: Option<Value>,
    #[serde(skip)]
    path: Option<PathBuf>,
    #[serde(skip)]
    live: bool,
    cancel_requested: bool,
    owned_instance: Option<String>,
    committed: Option<Value>,
    cache: Option<PathBuf>,
    #[serde(skip)]
    foreign: bool,
}
impl TaskRecord {
    pub(crate) fn release_instance(&mut self) {
        self.owned_instance = None;
    }
}

#[derive(Default)]
pub(crate) struct Tasks {
    jobs: Mutex<BTreeMap<String, Arc<Job>>>,
    issues: Vec<CommandError>,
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

fn acquire_record_lease(job: &Job) -> Result<Option<ylmcl_storage::FileLease>, CommandError> {
    let record = job.task_record.lock().unwrap();
    let Some(path) = record.as_ref().and_then(|record| record.path.as_ref()) else {
        return Ok(None);
    };
    ylmcl_storage::FileLease::try_acquire(&path.with_extension("lease"), false)
        .map_err(|e| error(format!("cannot lock task record: {e}")))?
        .map(Some)
        .ok_or_else(|| CommandError::invalid_argument("另一个启动器仍在执行此任务。"))
}

fn restore_record(record: &mut TaskRecord) {
    record.live = false;
    let path = record.path.as_ref().expect("restored record has a path");
    let unavailable =
        match ylmcl_storage::FileLease::try_acquire(&path.with_extension("lease"), false) {
            Ok(Some(_probe)) => None,
            Ok(None) => Some("此任务由另一个启动器窗口执行，请回到原窗口控制。".into()),
            Err(error) => Some(format!("无法取得任务记录的写入权：{error}")),
        };
    record.foreign = unavailable.is_some();
    if let Some(reason) = unavailable {
        record.snapshot.can_pause = false;
        record.snapshot.can_resume = false;
        record.snapshot.can_cancel = false;
        record.snapshot.can_retry = false;
        record.snapshot.control_reason = Some(reason);
        return;
    }
    if let Some(receipt) = &record.committed {
        record.snapshot.state = State::Succeeded;
        record.snapshot.result = record
            .prepared_result
            .clone()
            .or_else(|| Some(receipt.clone()));
        record.snapshot.error = None;
        record.snapshot.execution.state = ylmcl_contract::JobStatus::Committed;
        record.snapshot.execution.outcome = record
            .snapshot
            .result
            .clone()
            .map(|outcome| ylmcl_contract::JobOutcomeDto::Succeeded { outcome });
        record.owned_instance = None;
    } else if matches!(
        record.snapshot.state,
        State::Running | State::Paused | State::Cancelling
    ) {
        record.snapshot.state = if record.cancel_requested {
            State::Cancelled
        } else {
            State::RequiresResume
        };
        record.snapshot.execution.state = ylmcl_contract::JobStatus::Cancelled;
        record.snapshot.execution.outcome = None;
        record.snapshot.execution.reason = Some(
            if record.cancel_requested {
                "cancelled by request"
            } else {
                "execution interrupted; explicit resume required"
            }
            .into(),
        );
    }
    record.snapshot.can_pause = false;
    record.snapshot.can_resume = false;
    record.snapshot.can_cancel = false;
    record.snapshot.can_retry =
        matches!(record.snapshot.state, State::RequiresResume | State::Failed)
            && !record.cancel_requested
            && crate::url_download::retry_has_source(&record.recipe);
    record.snapshot.control_reason = (record.snapshot.state == State::RequiresResume).then(|| {
        if !crate::url_download::retry_has_source(&record.recipe) {
            "请重新粘贴下载地址。带查询参数的临时地址不会保存在历史中。".into()
        } else {
            "上次执行已中断，确认后继续。已提交文件仍以磁盘记录为准。".into()
        }
    });
}

impl Tasks {
    pub(crate) fn load(data_dir: Option<&Path>) -> Result<Self, CommandError> {
        let mut tasks = Self::default();
        let Some(root) = data_dir.map(|root| root.join("acquisition/tasks")) else {
            return Ok(tasks);
        };
        let entries = match std::fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(tasks),
            Err(e) => {
                tasks
                    .issues
                    .push(error(format!("cannot read task history: {e}")));
                return Ok(tasks);
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    tasks.issues.push(error(e.to_string()));
                    continue;
                }
            };
            if entry
                .path()
                .extension()
                .is_none_or(|extension| extension != "json")
            {
                continue;
            }
            let bytes = match std::fs::read(entry.path()) {
                Ok(bytes) => bytes,
                Err(e) => {
                    tasks.issues.push(error(format!(
                        "cannot read task record {}: {e}",
                        entry.path().display()
                    )));
                    continue;
                }
            };
            let mut record: TaskRecord = match serde_json::from_slice(&bytes) {
                Ok(record) => record,
                Err(e) => {
                    tasks.issues.push(error(format!(
                        "cannot read task record {}: {e}",
                        entry.path().display()
                    )));
                    continue;
                }
            };
            record.path = Some(entry.path());
            record.live = false;
            restore_record(&mut record);
            let job = Arc::new(Job::new(
                record.snapshot.task_id.clone(),
                PathBuf::new(),
                record.snapshot.title.clone(),
            ));
            *job.stages.lock().unwrap() = record.snapshot.stages.clone();
            *job.task_record.lock().unwrap() = Some(record);
            tasks.jobs.lock().unwrap().insert(job.id.clone(), job);
        }
        Ok(tasks)
    }

    pub(crate) fn get(&self, id: &str) -> Option<Arc<Job>> {
        self.jobs.lock().unwrap().get(id).cloned()
    }
    pub(crate) fn all(&self) -> Vec<Arc<Job>> {
        self.jobs.lock().unwrap().values().cloned().collect()
    }
    pub(crate) fn insert(&self, job: Arc<Job>) {
        self.jobs.lock().unwrap().insert(job.id.clone(), job);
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
            recipe,
            snapshot: DownloadTaskSnapshot {
                execution: job.status_snapshot(),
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
                network_bytes: 0,
                verified_bytes: None,
                total_bytes: None,
                total_bytes_complete: false,
                can_pause: true,
                can_resume: false,
                can_cancel: true,
                can_retry: false,
                control_reason: None,
                error: None,
                persistence_error: None,
                result: None,
                source_page,
                previous_attempts: Vec::new(),
                sources: Vec::new(),
            },
            prepared_result: None,
            path: data_dir.map(|dir| {
                dir.join("acquisition/tasks")
                    .join(format!("{}.json", job.id))
            }),
            live: true,
            cancel_requested: false,
            owned_instance: None,
            committed: None,
            cache,
            foreign: false,
        };
        *job.task_record.lock().unwrap() = Some(record);
        job.enter_stage("preparing");
        let lease = acquire_record_lease(job)?;
        job.save_record()?;
        *job.task_lease.lock().unwrap() = lease;
        self.insert(Arc::clone(job));
        Ok(())
    }

    fn retry(&self, id: &str) -> Result<(Arc<Job>, DownloadRecipe), CommandError> {
        let mut jobs = self.jobs.lock().unwrap();
        let old = jobs
            .get(id)
            .cloned()
            .ok_or_else(|| CommandError::invalid_argument("unknown task"))?;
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
        {
            let mut current = old.task_record.lock().unwrap();
            if let Some(path) = current.as_ref().and_then(|record| record.path.clone()) {
                let fresh: TaskRecord = serde_json::from_slice(
                    &std::fs::read(&path).map_err(|e| error(e.to_string()))?,
                )
                .map_err(|e| error(e.to_string()))?;
                if fresh.snapshot.execution_id != snapshot.execution_id {
                    let mut fresh = fresh;
                    fresh.path = Some(path);
                    fresh.foreign = true;
                    fresh.live = false;
                    *current = Some(fresh);
                    return Err(CommandError::invalid_argument(
                        "任务状态已由其他窗口改变，请重新读取。",
                    ));
                }
            }
        }
        let mut record = old.task_record.lock().unwrap().as_ref().unwrap().clone();
        let recipe = record.recipe.clone();
        record.snapshot.previous_attempts.push(DownloadAttempt {
            execution_id: snapshot.execution_id,
            attempt: snapshot.attempt,
            state: snapshot.state,
            error: snapshot.error,
        });
        record.snapshot.attempt += 1;
        record.snapshot.execution_id = crate::job::next_id();
        record.live = true;
        record.foreign = false;
        record.cancel_requested = false;
        record.committed = None;
        let job = Arc::new(Job::new(
            id.into(),
            PathBuf::new(),
            record.snapshot.title.clone(),
        ));
        // A retry creates fresh stage facts. Previous execution results stay in history.
        *job.task_record.lock().unwrap() = Some(record);
        job.save_record()?;
        *job.task_lease.lock().unwrap() = lease;
        jobs.insert(id.into(), Arc::clone(&job));
        Ok((job, recipe))
    }

    pub(crate) async fn shutdown(&self) {
        let active: Vec<_> = self
            .all()
            .into_iter()
            .filter(|job| job.is_live() && !job.is_finished())
            .collect();
        for job in &active {
            job.interrupt();
        }
        for job in active {
            job.wait().await;
        }
    }

    fn dismiss(&self, id: &str) -> Result<(), CommandError> {
        let mut jobs = self.jobs.lock().unwrap();
        let job = jobs
            .get(id)
            .ok_or_else(|| CommandError::invalid_argument("unknown task"))?;
        if job.is_live() && !job.is_finished() {
            return Err(CommandError::invalid_argument("任务仍在执行。"));
        }
        if let Some(path) = job
            .task_record
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|record| record.path.as_ref())
        {
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(error(e.to_string())),
            }
        }
        jobs.remove(id);
        Ok(())
    }
}

fn recipe_identity(recipe: &DownloadRecipe) -> (String, String, Option<String>) {
    match recipe {
        DownloadRecipe::Install(request) => (
            "install".into(),
            format!("Minecraft {}", request.version),
            request.instance_id.clone(),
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
        let guard = crate::runtime::ScopeGuard::acquire(
            coordination,
            scope.clone(),
            crate::runtime::BusyOwner::Install(self.id.clone()),
        )?;
        crate::runtime::ensure_previous_session_is_settled(coordination, &scope)?;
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
                && record.snapshot.title == title
                && record.cache == request.cache
            {
                return Ok(());
            }
            record.cache = request.cache.clone();
            record.snapshot.instance_id.clone_from(&request.instance_id);
            if record.snapshot.kind == "install" {
                record.snapshot.title = title.into();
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
    pub(crate) fn remember_instance(&self, id: &str) -> Result<(), CommandError> {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            record.owned_instance = Some(id.into());
            record.snapshot.instance_id = Some(id.into());
        }
        self.save_record()
    }
    pub(crate) fn forget_instance(&self) {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            record.owned_instance = None;
        }
        self.persist();
    }
    pub(crate) fn preserve_for_exit(&self) -> bool {
        self.exiting.load(Ordering::Acquire)
            && !self.cancel_requested.load(Ordering::Acquire)
            && self.task_record.lock().unwrap().as_ref().is_some()
    }
    pub(crate) fn cleanup_owned_instance(
        &self,
        config: &crate::AppConfig,
        coordination: &crate::runtime::SharedCoordination,
    ) -> Result<(), CommandError> {
        let Some(id) = self.owned_instance() else {
            return Ok(());
        };
        let Some(data_dir) = config.data_dir.as_deref() else {
            return Ok(());
        };
        if crate::instances::instances_root(data_dir)
            .join(&id)
            .exists()
        {
            let registry = crate::instances::find(data_dir, &id)?;
            let instance = registry.find(&id).expect("instance was found");
            let scope = crate::runtime::SessionScope::for_instance(instance);
            self.reserve_scope(coordination, scope)?;
            if !instance.is_installed() {
                let guard = self
                    .scope_guard
                    .lock()
                    .unwrap()
                    .take()
                    .expect("scope reserved");
                crate::modpack::remove_import_under_guard(instance, guard)?;
            }
        }
        self.forget_instance();
        Ok(())
    }
    pub(crate) fn is_live(&self) -> bool {
        self.task_record
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|record| record.live)
    }
    pub(crate) fn interrupt(&self) {
        if self.is_finished() {
            return;
        }
        self.exiting.store(true, Ordering::Release);
        // Exit interrupts the writer, preserving an explicit user's cancellation.
        self.interrupt_writer();
        self.persist();
    }

    fn project(&self, record: &TaskRecord) -> DownloadTaskSnapshot {
        if !record.live
            || (self.is_finished()
                && !matches!(
                    record.snapshot.state,
                    State::Running | State::Paused | State::Cancelling
                ))
        {
            let mut snapshot = record.snapshot.clone();
            snapshot.persistence_error = self.persistence_error.lock().unwrap().clone();
            return snapshot;
        }
        let mut snapshot = record.snapshot.clone();
        let outcome = self.outcome();
        let activity = self.activity();
        snapshot.phase = activity.phase;
        snapshot.execution = self.status_snapshot();
        snapshot.network_bytes = activity.network_bytes;
        snapshot.stages = self.stages.lock().unwrap().clone();
        let mut sources = BTreeMap::new();
        for download in &*self.downloads.lock().unwrap() {
            for source in download.origin_activity() {
                sources.insert(source.origin.clone(), source);
            }
        }
        snapshot.sources = sources.into_values().collect();
        snapshot.updated_unix_ms = now_ms();
        snapshot.persistence_error = self.persistence_error.lock().unwrap().clone();
        snapshot.error = None;
        snapshot.result = None;
        snapshot.state = match outcome {
            Some(JobOutcome::Succeeded(ref outcome)) => {
                snapshot.result = Some(
                    record
                        .prepared_result
                        .clone()
                        .unwrap_or_else(|| ylmcl_contract::outcome_to_json(outcome)),
                );
                State::Succeeded
            }
            Some(JobOutcome::Completed(ref result)) => {
                snapshot.result = Some(result.clone());
                State::Succeeded
            }
            Some(JobOutcome::Failed(ref e)) => {
                snapshot.error = Some(e.clone());
                State::Failed
            }
            Some(JobOutcome::Cancelled) => {
                if self.exiting.load(Ordering::Acquire)
                    && !self.cancel_requested.load(Ordering::Acquire)
                {
                    State::RequiresResume
                } else {
                    State::Cancelled
                }
            }
            None if self.cancel.is_cancelled() => State::Cancelling,
            None if activity.paused => State::Paused,
            None => State::Running,
        };
        let active = matches!(snapshot.state, State::Running | State::Paused);
        snapshot.can_pause = active && activity.can_pause && !activity.paused;
        snapshot.can_resume = active && activity.paused;
        snapshot.can_cancel =
            active && !matches!(snapshot.phase.as_str(), "committing" | "succeeded");
        snapshot.can_retry = matches!(snapshot.state, State::Failed | State::RequiresResume)
            && !self.cancel_requested.load(Ordering::Acquire)
            && crate::url_download::retry_has_source(&record.recipe);
        snapshot.control_reason = (!activity.can_pause && active)
            .then(|| "当前正在运行安装程序或提交结果，可离开此页，等待操作完成。".into());
        if !active {
            snapshot.sources.clear();
        }
        if !active && snapshot.state != State::Cancelling {
            for stage in &mut snapshot.stages {
                if stage.state == StageState::Active {
                    stage.state = if snapshot.state == State::Succeeded {
                        StageState::Done
                    } else {
                        StageState::Incomplete
                    };
                }
            }
        }
        snapshot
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
                if let Ok(mut fresh) = serde_json::from_slice::<TaskRecord>(&bytes) {
                    fresh.path = Some(path.clone());
                    restore_record(&mut fresh);
                    *record = Some(fresh);
                }
            }
        }
        self.project(record.as_ref().expect("registered task"))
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
            record.snapshot = self.project(record);
            record.cancel_requested = self.cancel_requested.load(Ordering::Acquire);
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
    ) -> Result<StartInstallRequest, CommandError> {
        let mut request = StartInstallRequest::new("", PathBuf::new());
        request.instance_id = Some(response.instance.id.clone());
        {
            let mut record = self.task_record.lock().unwrap();
            let record = record.as_mut().unwrap();
            request.cache = Some(
                record
                    .cache
                    .clone()
                    .unwrap_or_else(|| response.instance.game_dir.join(".ylmcl-download-cache")),
            );
            request.installer_java = match &record.recipe {
                DownloadRecipe::ImportPack(pack) => pack.installer_java.clone(),
                DownloadRecipe::OnlinePack(pack) => pack.installer_java.clone(),
                _ => None,
            };
            record.recipe = DownloadRecipe::Install(request.clone());
            record.snapshot.instance_id = Some(response.instance.id.clone());
            record.prepared_result = Some(
                serde_json::to_value(ylmcl_contract::PackDownloadResult {
                    task_id: self.id.clone(),
                    imported: response.clone(),
                })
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
        }
    }
    pub(crate) fn link_progress(&self, completed: u64, total: Option<u64>) {
        if let Some(stage) = self
            .stages
            .lock()
            .unwrap()
            .iter_mut()
            .find(|stage| stage.id == "downloading")
        {
            stage.completed = Some(completed);
            stage.total = total;
            stage.unit = Some("bytes".into());
        }
    }

    fn stage_count(&self, id: &str, completed: u64, total: u64, unit: &str) {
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
                    record.committed = Some(
                        serde_json::json!({"transaction_id":transaction_id,"marker":marker,"recovered_commit":true}),
                    );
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
                let phase = ylmcl_contract::state_name(*state);
                match state {
                    InstallState::Recovering => {
                        self.finish_stage("preparing");
                        self.finish_stage("installing_loader");
                    }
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
                        ylmcl_contract::role_name(group.role),
                        group.reusable as u64,
                        group.total as u64,
                        "files",
                    );
                    if group.reusable < group.total {
                        if let Some(stage) = self
                            .stages
                            .lock()
                            .unwrap()
                            .iter_mut()
                            .find(|stage| stage.id == ylmcl_contract::role_name(group.role))
                        {
                            stage.state = StageState::Waiting;
                        }
                    }
                }
            }
            InstallEvent::FileStarted { role, .. } => {
                self.enter_stage(ylmcl_contract::role_name(*role))
            }
            InstallEvent::FileStaged { .. } => {
                for group in self.activity().file_groups {
                    self.stage_count(
                        &group.role,
                        group.completed as u64,
                        group.total as u64,
                        "files",
                    );
                    if group.completed < group.total && group.in_progress == 0 {
                        if let Some(stage) = self
                            .stages
                            .lock()
                            .unwrap()
                            .iter_mut()
                            .find(|stage| stage.id == group.role)
                        {
                            stage.state = StageState::Waiting;
                        }
                    }
                }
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
                self.set_phase("downloading_archive");
                if let Some(total) = total {
                    self.stage_count("downloading_archive", *downloaded, *total, "bytes");
                }
            }
            PackImportUpdate::ProcessingFiles { completed, total } => {
                self.finish_stage("extracting_overrides");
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
    pub(crate) async fn download_result<T: serde::de::DeserializeOwned>(
        &self,
        id: &str,
    ) -> Result<T, CommandError> {
        let task = self.wait_download(id).await?;
        match task.state {
            State::Succeeded => serde_json::from_value(
                task.result
                    .ok_or_else(|| error("completed task has no result"))?,
            )
            .map_err(|e| error(e.to_string())),
            State::Cancelled => Err(crate::source::cancellation_error("download cancelled")),
            State::RequiresResume => Err(crate::source::cancellation_error(
                "download interrupted and saved for resume",
            )),
            _ => Err(task
                .error
                .unwrap_or_else(|| error("download did not complete"))),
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
            match self.start_install_job(request.clone(), Some(Arc::clone(job)))? {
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
        let mut list: Vec<_> = self
            .tasks
            .all()
            .iter()
            .map(|job| job.task_snapshot())
            .collect();
        list.sort_by_key(|task| std::cmp::Reverse(task.created_unix_ms));
        ylmcl_contract::DownloadTaskList {
            tasks: list,
            issues: self.tasks.issues.clone(),
        }
    }
    pub fn download_status(&self, id: &str) -> Result<DownloadTaskSnapshot, CommandError> {
        self.tasks
            .get(id)
            .map(|job| job.task_snapshot())
            .ok_or_else(|| CommandError::invalid_argument("unknown task"))
    }
    pub async fn wait_download(&self, id: &str) -> Result<DownloadTaskSnapshot, CommandError> {
        let job = self
            .tasks
            .get(id)
            .ok_or_else(|| CommandError::invalid_argument("unknown task"))?;
        if job.is_live() {
            job.wait().await;
        }
        Ok(job.task_snapshot())
    }
    pub fn dismiss_download(&self, id: &str) -> Result<(), CommandError> {
        let job = self
            .tasks
            .get(id)
            .ok_or_else(|| CommandError::invalid_argument("unknown task"))?;
        if job.is_live() && !job.is_finished() {
            return Err(CommandError::invalid_argument("任务仍在执行。"));
        }
        let _lease = acquire_record_lease(&job)?;
        job.cleanup_owned_instance(&self.config, &self.coordination)?;
        self.tasks.dismiss(id)
    }
    pub fn start_download(
        &self,
        mut recipe: DownloadRecipe,
    ) -> Result<DownloadTaskSnapshot, CommandError> {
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
            self.configured_file_cache()?,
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
        let service = self.clone();
        let cleanup_config = self.config.clone();
        let cleanup_coordination = Arc::clone(&self.coordination);
        tokio::spawn(async move {
            let task_job = Arc::clone(&job);
            let pipeline = tokio::spawn(async move {
                crate::transfer::scope_job(Arc::clone(&task_job), async {
                    let imported = match recipe {
                        DownloadRecipe::Install(request) => {
                            return service.install_download_task(&task_job, request).await;
                        }
                        DownloadRecipe::ImportPack(request) => {
                            Some(service.import_modpack(request.pack).await?)
                        }
                        DownloadRecipe::OnlinePack(request) => {
                            Some(service.install_modpack(request.pack).await?)
                        }
                        DownloadRecipe::PreparePack(request) => {
                            let result = service.import_modpack(request).await?;
                            return Ok(JobOutcome::Completed(
                                serde_json::to_value(result).map_err(|e| error(e.to_string()))?,
                            ));
                        }
                        DownloadRecipe::PrepareOnlinePack(request) => {
                            let result = service.install_modpack(request).await?;
                            return Ok(JobOutcome::Completed(
                                serde_json::to_value(result).map_err(|e| error(e.to_string()))?,
                            ));
                        }
                        DownloadRecipe::Resource(request) => {
                            let result = service.install_resource(request).await?;
                            return Ok(JobOutcome::Completed(
                                serde_json::to_value(result).map_err(|e| error(e.to_string()))?,
                            ));
                        }
                        DownloadRecipe::Url(request) => {
                            let result = service.save_download_link(&task_job, request).await?;
                            return Ok(JobOutcome::Completed(
                                serde_json::to_value(result).map_err(|e| error(e.to_string()))?,
                            ));
                        }
                        DownloadRecipe::Java(request) => {
                            let result = service.install_java_task(&task_job, request).await?;
                            return Ok(JobOutcome::Completed(
                                serde_json::to_value(result).map_err(|e| error(e.to_string()))?,
                            ));
                        }
                        DownloadRecipe::ModUpdate(request) => {
                            let result = service.apply_local_mod_update(request).await?;
                            return Ok(JobOutcome::Completed(
                                serde_json::to_value(result).map_err(|e| error(e.to_string()))?,
                            ));
                        }
                    };
                    let imported = imported.unwrap();
                    // This checkpoint makes a retry reuse the already created instance.
                    let request = task_job.attach_prepared(&imported)?;
                    for stage in &mut *task_job.stages.lock().unwrap() {
                        if stage.state == StageState::Active {
                            stage.state = StageState::Done;
                        }
                    }
                    service.install_download_task(&task_job, request).await
                })
                .await
            });
            let outcome = match pipeline.await {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(e))
                    if e.code == ErrorCode::Cancelled
                        || job.cancel_requested.load(Ordering::Acquire)
                        || job.exiting.load(Ordering::Acquire) =>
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
            job.finish(outcome);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

    #[test]
    fn interrupted_recipes_create_a_new_execution_and_keep_the_visible_identity() {
        for recipe in [
            json!({"kind":"install","request":{"version":"fixture","game_dir":"game"}}),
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
            let (retried, restored_recipe) = recovered.retry(&job.id).unwrap();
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
        success.finish(JobOutcome::Completed(json!({"verified":true})));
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

    #[test]
    fn old_attempts_cannot_overwrite_a_retry_and_full_progress_is_not_commit() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = Tasks::default();
        let failed = register(dir.path(), &tasks);
        failed.finish(JobOutcome::Failed(error("fixture failure")));
        let (retry, _) = tasks.retry(&failed.id).unwrap();
        let current = retry.task_snapshot();
        failed.finish(JobOutcome::Completed(json!({"late":true})));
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
