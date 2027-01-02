//! Derive views and durable checkpoints from the same job state.
use super::{
    decode_record, error, is_active, now_ms, restore_record, Arc, CommandError, ControlMode,
    DownloadExecutionDetails, DownloadKind, DownloadTaskSnapshot, DownloadTaskSummary, Job,
    JobOutcome, Path, StageState, State, TaskFacts, TaskRecord, Value,
};
fn wait_phase(wait: &ylmcl_download::NetworkWait) -> &'static str {
    if wait.server {
        "waiting_server"
    } else if wait.until.is_some() {
        "waiting_network"
    } else {
        "checking_network"
    }
}
fn wait_message(wait: &ylmcl_download::NetworkWait) -> String {
    let count = if wait.files > 1 {
        format!("，还有 {} 项待重试", wait.files)
    } else {
        String::new()
    };
    let Some(until) = wait.until else {
        return format!("正在等待 {} 的连接结果{count}。", wait.host);
    };
    let seconds = until
        .saturating_duration_since(std::time::Instant::now())
        .as_secs_f64()
        .ceil() as u64;
    let reason = if wait.server {
        "要求稍后再试"
    } else {
        "暂时无法连接"
    };
    let when = if seconds == 0 {
        "正在重新连接".to_string()
    } else {
        format!("{seconds} 秒后自动重试")
    };
    let file = if wait.files == 1 {
        wait.file
            .as_ref()
            .map(|name| format!("「{name}」"))
            .unwrap_or_default()
    } else {
        String::new()
    };
    format!("{} {reason}{count}，{when}{file}。", wait.host)
}
impl Job {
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
                if DownloadKind::from_wire(&facts.kind) == DownloadKind::Url
                    && facts.state == State::Succeeded
                {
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
            if summary.state == State::Running && summary.phase != "awaiting_files" {
                if let Some(wait) = self.cancel.network_wait() {
                    summary.phase = wait_phase(&wait).into();
                }
            }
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
            if snapshot.file_feedback.is_none()
                && snapshot.required_files.is_empty()
                && snapshot.state == State::Running
                && snapshot.task_kind().is_pack()
                && matches!(
                    snapshot.phase.as_str(),
                    "processing_files" | "extracting_overrides"
                )
            {
                snapshot.file_feedback = self.pack_feedback();
            }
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
                Some(
                    match snapshot.phase.as_str() {
                        "preparing_loader" => "准备安装所需文件时可以离开此页，下载会继续。",
                        "installing_loader" => "安装程序正在后台运行，可以离开此页。",
                        _ => "正在处理安装文件，可以离开此页，等待操作完成。",
                    }
                    .into(),
                )
            } else {
                None
            }
        });
        if controllable
            && snapshot.state == State::Running
            && snapshot.phase != "awaiting_files"
            && snapshot.required_files.is_empty()
        {
            if let Some(wait) = self.cancel.network_wait() {
                snapshot.phase = wait_phase(&wait).into();
                snapshot.control_reason = Some(wait_message(&wait));
                snapshot.can_pause = true;
            }
        }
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
}
