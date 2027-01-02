use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use std::path::{Path, PathBuf};
use tokio::sync::watch;

use crate::install_events::{event_to_json, outcome_to_json, role_name, state_name};
use ylmcl_contract::{
    CommandError, ErrorCode, FailedFile, InstallActivity, InstallActivityFile, InstallFileGroup,
    JobEventDto, JobOutcomeDto, JobProgress,
};
use ylmcl_download::CancelToken;
use ylmcl_orchestrator::{InstallEvent, InstallOutcome};

/// The one terminal state of a job. Every job records exactly one, once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobOutcome {
    Succeeded(Box<InstallOutcome>),
    Completed(Arc<serde_json::Value>),
    Cancelled,
    Failed(CommandError),
}

/// One line on the job stream. The shell filters by `job_id`; a per-job
/// cancellation and terminal outcome never leak into another job.
#[derive(Debug, Clone)]
pub enum JobEvent {
    Progress {
        job_id: String,
        event: InstallEvent,
    },
    /// Some progress events in the batch before this one were coalesced away:
    /// the stream is a bounded sample, not a per-file transcript. Coarse
    /// progress in `status` stays exact. Never terminal; a job still ends with
    /// exactly one `Finished`.
    ProgressDropped {
        job_id: String,
        dropped: u64,
    },
    /// Always the last event for a job, after every progress event it produced.
    Finished {
        job_id: String,
        outcome: JobOutcome,
    },
}

/// How many per-file failures a job keeps for its status snapshot. An install
/// can fail hundreds of files; a shell needs the count and a few examples to
/// act on. The rest are counted, not silently forgotten.
const MAX_FAILED_FILES: usize = 64;

/// The per-file failures of one job, capped, plus the count that did not fit.
/// One entry per target: retry rounds report the same file again, and the
/// snapshot keeps its latest reason instead of repeating the path.
#[derive(Debug, Default)]
struct FailedFiles {
    files: Vec<FailedFile>,
    dropped: u64,
}

/// One install job's identity, cancellation flag, coarse progress and terminal
/// outcome. The orchestrator is created per job, so a failure circuit in one
/// job cannot abort another.
pub(crate) struct Job {
    pub(crate) id: String,
    title: String,
    pub(crate) cancel: CancelToken,
    pub(crate) supplies: crate::curseforge::supply::Inbox,
    pub(crate) installer_files: Mutex<crate::installer::owned::Files>,
    pub(crate) task_record: Mutex<Option<crate::tasks::TaskRecord>>,
    pub(crate) stages: Arc<Mutex<Vec<ylmcl_contract::DownloadStage>>>,
    pub(crate) persistence_error: Mutex<Option<String>>,
    pub(crate) saving: Mutex<()>,
    pub(crate) task_observers: Mutex<std::sync::Weak<crate::tasks::ActiveTasks>>,
    /// Where this job's asset objects land. The event DTO renders
    /// `assets_dir` from it, exactly as the CLI does.
    pub(crate) assets_dir: PathBuf,
    progress: Mutex<Option<JobProgress>>,
    activity: Mutex<Activity>,
    /// Per-file failures, so a snapshot written after the stream is gone still
    /// names what failed and how much of it.
    failed_files: Mutex<FailedFiles>,
    /// Why the job stopped, derived once from its terminal outcome.
    reason: Mutex<Option<String>>,
    /// Claims the one terminal write. A late cancel, a retry wrapper or a
    /// second caller must not rewrite what the job already published.
    finished: AtomicBool,
    pub(crate) delivery: Mutex<()>,
    pub(crate) task_lease: Mutex<Option<ylmcl_storage::FileLease>>,
    pub(crate) installer_digest: Mutex<Option<crate::source::InstallerDigest>>,
    pub(crate) scope_guard: Mutex<Option<crate::runtime::GameWriteGuard>>,
    control: AtomicU8,
    terminal: watch::Sender<Option<Terminal>>,
}

/// Writes are serialized by `Job::delivery`. Readers such as the task
/// checkpoint can observe the decision without acquiring that lock again.
/// The cancellation token carries the wakeup, not the reason or permission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum ControlMode {
    Open,
    Publishing,
    StoppingForShutdown,
    StoppingByUser,
}

impl ControlMode {
    pub(crate) fn stop_requested(self) -> bool {
        matches!(self, Self::StoppingForShutdown | Self::StoppingByUser)
    }
}

fn allows_pause(phase: &str) -> bool {
    matches!(
        phase,
        "preparing"
            | "planning"
            | "resolving_sidecars"
            | "downloading"
            | "staging"
            | "retrying"
            | "preparing_loader"
            | "waiting_for_install"
            | "resolving_source"
            | "reading_manifest"
            | "resolving_dependencies"
            | "downloading_archive"
            | "gtnh_archive"
            | "indexing_archive"
            | "extracting_overrides"
            | "processing_files"
            | "downloading_components"
            | "extracting_components"
            | "finalizing_import"
            | "extracting_java"
    )
}

/// An outcome may be observed while its owner is still saving the record and
/// releasing the task's resources. Awaiters must cross the latter boundary.
struct Terminal {
    outcome: JobOutcome,
    settled: bool,
}

struct ActiveFile {
    target: PathBuf,
    role: &'static str,
    logical_name: Option<String>,
    transfer: Option<ylmcl_download::TransferMeter>,
}

struct Activity {
    phase: &'static str,
    reached_phases: Vec<&'static str>,
    loader_progress: Option<JobProgress>,
    file_groups: Vec<InstallFileGroup>,
    active_files: BTreeMap<usize, ActiveFile>,
    network: Vec<(Arc<AtomicU64>, Arc<AtomicU64>)>,
}

impl Activity {
    fn enter(&mut self, phase: &'static str) {
        self.phase = phase;
        if !self.reached_phases.contains(&phase) {
            self.reached_phases.push(phase);
        }
    }

    fn network_bytes(&self) -> u64 {
        self.network
            .iter()
            .map(|(counter, _)| counter.load(Ordering::Relaxed))
            .sum()
    }
}

impl Job {
    pub(crate) fn new(id: String, assets_dir: PathBuf, title: String) -> Self {
        let (terminal, _) = watch::channel(None);
        Self {
            id,
            title,
            cancel: CancelToken::for_task(),
            supplies: Default::default(),
            installer_files: Default::default(),
            task_record: Mutex::new(None),
            stages: Arc::new(Mutex::new(Vec::new())),
            persistence_error: Mutex::new(None),
            saving: Mutex::new(()),
            task_observers: Mutex::new(std::sync::Weak::new()),
            assets_dir,
            progress: Mutex::new(None),
            activity: Mutex::new(Activity {
                phase: "preparing",
                reached_phases: vec!["preparing"],
                loader_progress: None,
                file_groups: Vec::new(),
                active_files: BTreeMap::new(),
                network: Vec::new(),
            }),
            failed_files: Mutex::new(FailedFiles::default()),
            reason: Mutex::new(None),
            finished: AtomicBool::new(false),
            delivery: Mutex::new(()),
            task_lease: Mutex::new(None),
            installer_digest: Mutex::new(None),
            scope_guard: Mutex::new(None),
            control: AtomicU8::new(ControlMode::Open as u8),
            terminal,
        }
    }

    pub(crate) fn track_download(&self, manager: &ylmcl_download::DownloadManager) {
        let counter = manager.network_counter();
        let mut activity = self.activity.lock().unwrap();
        if !activity
            .network
            .iter()
            .any(|(tracked, _)| Arc::ptr_eq(tracked, &counter))
        {
            activity
                .network
                .push((counter, manager.cache_hit_counter()));
        }
    }
    pub(crate) fn cache_hits(&self) -> u64 {
        self.activity
            .lock()
            .unwrap()
            .network
            .iter()
            .map(|(_, hits)| hits.load(Ordering::Relaxed))
            .sum()
    }
    pub(crate) fn transferred_network_bytes(&self) -> u64 {
        self.activity.lock().unwrap().network_bytes()
    }

    pub(crate) fn phase(&self) -> &'static str {
        self.activity.lock().unwrap().phase
    }

    pub(crate) fn set_phase(&self, phase: &'static str) {
        let changed = {
            let mut activity = self.activity.lock().unwrap();
            let changed = activity.phase != phase;
            activity.enter(phase);
            changed
        };
        self.enter_stage(phase);
        if phase != "preparing" {
            self.finish_stage("preparing");
        }
        if changed {
            self.persist();
        }
    }

    pub(crate) fn start_pack_file(
        &self,
        index: usize,
        target: PathBuf,
        meter: ylmcl_download::TransferMeter,
    ) {
        self.activity.lock().unwrap().active_files.insert(
            index,
            ActiveFile {
                target,
                role: "pack_file",
                logical_name: None,
                transfer: Some(meter),
            },
        );
    }
    pub(crate) fn finish_pack_file(&self, index: usize) {
        self.activity.lock().unwrap().active_files.remove(&index);
    }
    pub(crate) fn pack_failure(&self, target: &std::path::Path, error: &CommandError) {
        let mut failed = self.failed_files.lock().unwrap();
        if failed.files.len() < MAX_FAILED_FILES {
            failed.files.push(FailedFile {
                path: target.display().to_string(),
                message: error.message.clone(),
            });
        } else {
            failed.dropped = failed.dropped.saturating_add(1);
        }
    }

    pub(crate) fn pack_feedback(&self) -> Option<String> {
        let activity = self.activity.lock().unwrap();
        let mut waiting: Option<(std::time::Duration, &PathBuf)> = None;
        for file in activity.active_files.values() {
            let transfer = file.transfer.as_ref()?;
            if let Some(left) = transfer.remaining() {
                if waiting.is_none_or(|(prior, _)| left < prior) {
                    waiting = Some((left, &file.target));
                }
                continue;
            }
            let Some((host, speed)) = transfer.sample() else {
                continue;
            };
            let speed = match speed {
                None => "正在连接".to_string(),
                Some(0) => "等待数据".to_string(),
                Some(n) if n >= 1024 * 1024 => format!("{:.1} MiB/s", n as f64 / 1048576.),
                Some(n) if n >= 1024 => format!("{:.1} KiB/s", n as f64 / 1024.),
                Some(n) => format!("{n} B/s"),
            };
            let name = file.target.file_name()?.to_string_lossy();
            return Some(format!("{speed} · {host} · {name}"));
        }
        waiting.map(|(left, target)| {
            format!(
                "等待下载源恢复，约 {} 秒后自动继续 · {}",
                left.as_secs_f64().ceil() as u64,
                target.file_name().unwrap_or_default().to_string_lossy()
            )
        })
    }

    pub(crate) fn activity(&self) -> InstallActivity {
        let activity = self.activity.lock().unwrap();
        InstallActivity {
            paused: self.cancel.is_paused(),
            can_pause: self.control_mode() == ControlMode::Open
                && (allows_pause(activity.phase) || self.cancel.network_wait().is_some()),
            title: self.title.clone(),
            phase: activity.phase.into(),
            reached_phases: activity
                .reached_phases
                .iter()
                .map(|phase| (*phase).into())
                .collect(),
            loader_progress: activity.loader_progress,
            file_groups: activity
                .file_groups
                .iter()
                .cloned()
                .map(|mut group| {
                    group.in_progress = activity
                        .active_files
                        .values()
                        .filter(|file| file.role == group.role)
                        .count();
                    group
                })
                .collect(),
            files_in_progress: activity.active_files.len(),
            current_files: activity
                .active_files
                .values()
                .take(8)
                .map(|file| InstallActivityFile {
                    name: file.logical_name.clone().unwrap_or_else(|| {
                        file.target
                            .file_name()
                            .unwrap_or(file.target.as_os_str())
                            .to_string_lossy()
                            .into_owned()
                    }),
                    role: file.role.into(),
                })
                .collect(),
            network_bytes: activity.network_bytes(),
        }
    }

    /// Coarse progress: completed counts staged or skipped files, total comes
    /// from the planned file count. Detailed progress stays on the event
    /// stream; this snapshot is for a shell that polls.
    pub(crate) fn record(&self, event: &InstallEvent) {
        let _delivery = self.delivery.lock().unwrap();
        if self.finished.load(Ordering::Acquire) {
            return;
        }
        let mut completed_group = None;
        {
            let mut activity = self.activity.lock().unwrap();
            match event {
                InstallEvent::StateChanged(state) => activity.enter(state_name(*state)),
                InstallEvent::RetryStarted { .. } => {
                    activity
                        .reached_phases
                        .retain(|phase| matches!(*phase, "preparing" | "installing_loader"));
                    activity.enter("retrying");
                    activity.active_files.clear();
                    activity.file_groups.clear();
                }
                InstallEvent::InstallerStep { index, total, .. } => {
                    activity.loader_progress = Some(JobProgress {
                        completed: (*index + 1) as u64,
                        total: Some(*total as u64),
                    });
                }
                InstallEvent::FileGroupsPlanned(groups) => {
                    activity.file_groups = groups
                        .iter()
                        .map(|group| InstallFileGroup {
                            role: role_name(group.role).into(),
                            total: group.total,
                            completed: group.reusable,
                            in_progress: 0,
                        })
                        .collect();
                }
                InstallEvent::FileStarted {
                    id,
                    role,
                    target,
                    logical_name,
                    ..
                } => {
                    activity.active_files.insert(
                        *id,
                        ActiveFile {
                            target: target.clone(),
                            role: role_name(*role),
                            logical_name: logical_name.clone(),
                            transfer: None,
                        },
                    );
                }
                InstallEvent::FileStaged { id, .. } => {
                    if let Some(file) = activity.active_files.remove(id) {
                        if let Some(group) = activity
                            .file_groups
                            .iter_mut()
                            .find(|group| group.role == file.role)
                        {
                            group.completed += 1;
                            completed_group = Some(group.clone());
                        }
                    }
                }
                InstallEvent::FileFailed { target, .. } => {
                    activity
                        .active_files
                        .retain(|_, file| file.target != *target);
                }
                _ => {}
            }
        }
        match event {
            InstallEvent::Planned { files, .. } => {
                *self.progress.lock().unwrap() = Some(JobProgress {
                    completed: 0,
                    total: Some(*files as u64),
                });
            }
            InstallEvent::FileStaged { .. } | InstallEvent::FileSkipped { .. } => {
                let mut progress = self.progress.lock().unwrap();
                if let Some(progress) = progress.as_mut() {
                    progress.completed = progress.completed.saturating_add(1);
                }
            }
            InstallEvent::FileFailed { target, message } => {
                let path = target.display().to_string();
                let mut failed = self.failed_files.lock().unwrap();
                if let Some(existing) = failed.files.iter_mut().find(|file| file.path == path) {
                    // A retry round reports the same target again: keep one
                    // entry per file, with its latest reason.
                    existing.message = message.clone();
                } else if failed.files.len() < MAX_FAILED_FILES {
                    failed.files.push(FailedFile {
                        path,
                        message: message.clone(),
                    });
                } else {
                    failed.dropped = failed.dropped.saturating_add(1);
                }
            }
            _ => {}
        }
        // Only one group changed. Do not rebuild every active filename
        // or scan every group for each of thousands of completed objects.
        if let Some(group) = completed_group {
            let active = self
                .activity
                .lock()
                .unwrap()
                .active_files
                .values()
                .any(|f| f.role == group.role);
            let mut stages = self.stages.lock().unwrap();
            if let Some(stage) = stages.iter_mut().find(|s| s.id == group.role) {
                stage.completed = Some(group.completed as u64);
                stage.state = if group.completed == group.total {
                    ylmcl_contract::DownloadStageState::Done
                } else if active {
                    ylmcl_contract::DownloadStageState::Active
                } else {
                    ylmcl_contract::DownloadStageState::Waiting
                };
            }
        }
        self.record_stage_event(event);
        if matches!(
            event,
            InstallEvent::Committed { .. }
                | InstallEvent::StateChanged(_)
                | InstallEvent::FileGroupsPlanned(_)
                | InstallEvent::RetryStarted { .. }
        ) {
            self.persist();
        }
    }

    pub(crate) async fn begin_file_commit(&self) -> Result<(), CommandError> {
        self.admit_publication().await?;
        self.set_phase("committing");
        Ok(())
    }

    pub(crate) fn control_mode(&self) -> ControlMode {
        match self.control.load(Ordering::Acquire) {
            value if value == ControlMode::Open as u8 => ControlMode::Open,
            value if value == ControlMode::Publishing as u8 => ControlMode::Publishing,
            value if value == ControlMode::StoppingForShutdown as u8 => {
                ControlMode::StoppingForShutdown
            }
            value if value == ControlMode::StoppingByUser as u8 => ControlMode::StoppingByUser,
            _ => unreachable!("Job only stores ControlMode"),
        }
    }

    /// The same check-then-close transition is used by staged files and game
    /// installs. No progress observer grants permission to publish.
    pub(crate) async fn admit_publication(&self) -> Result<(), CommandError> {
        self.when_running("transfer cancelled before publish", || {
            self.control
                .store(ControlMode::Publishing as u8, Ordering::Release);
        })
        .await
    }

    /// Accept a pause or admit the first processor under the same lock.
    /// Once the loader owns the job it may still be cancelled, not paused.
    pub(crate) async fn begin_processors(&self, steps: usize) -> Result<(), CommandError> {
        self.when_running("transfer cancelled before running processors", || {
            self.finish_stage("preparing_loader");
            self.set_phase("installing_loader");
            self.stage_count("installing_loader", 0, steps as u64, "steps");
        })
        .await
    }

    async fn when_running(
        &self,
        reason: &'static str,
        transition: impl FnOnce(),
    ) -> Result<(), CommandError> {
        loop {
            self.checkpoint().await?;
            let _delivery = self.delivery.lock().unwrap();
            if self.cancel.is_paused() {
                continue;
            }
            if self.finished.load(Ordering::Acquire)
                || self.control_mode() != ControlMode::Open
                || self.cancel.is_cancelled()
            {
                return Err(crate::source::cancellation_error(reason));
            }
            transition();
            return Ok(());
        }
    }

    pub(crate) async fn checkpoint(&self) -> Result<(), CommandError> {
        if self.cancel.ready().await {
            Ok(())
        } else {
            Err(crate::source::cancellation_error("transfer cancelled"))
        }
    }

    pub(crate) async fn metadata<T, F>(&self, operation: impl Fn() -> F) -> Result<T, CommandError>
    where
        F: std::future::Future<Output = Result<T, CommandError>>,
    {
        crate::metadata::controlled(&self.cancel, operation).await
    }

    // A paused-only download center has no progress timer to wake it.
    pub(crate) fn notify_control_change(&self) {
        if let Some(tasks) = self.task_observers.lock().unwrap().upgrade() {
            tasks.notify();
        }
    }

    pub(crate) fn set_paused(&self, paused: bool) -> bool {
        let _delivery = self.delivery.lock().unwrap();
        if self.finished.load(Ordering::Acquire) || self.control_mode() != ControlMode::Open {
            return false;
        }
        if paused && !allows_pause(self.phase()) && self.cancel.network_wait().is_none() {
            return false;
        }
        let changed = self.cancel.is_paused() != paused;
        self.cancel.set_paused(paused);
        self.persist();
        if changed {
            self.notify_control_change();
        }
        true
    }

    pub(crate) fn request_cancel(&self) -> bool {
        let _delivery = self.delivery.lock().unwrap();
        if self.finished.load(Ordering::Acquire) || self.control_mode() == ControlMode::Publishing {
            return false;
        }
        self.control
            .store(ControlMode::StoppingByUser as u8, Ordering::Release);
        self.cancel.cancel_by_user();
        self.persist();
        self.notify_control_change();
        true
    }

    pub(crate) fn interrupt(&self) {
        // Shutdown can already await a terminal writer asynchronously; do not
        // stop that executor behind the writer's checkpoint lock first.
        if self.is_finished() || self.control_mode() != ControlMode::Open {
            return;
        }
        let _delivery = self.delivery.lock().unwrap();
        if self.finished.load(Ordering::Acquire) || self.control_mode() != ControlMode::Open {
            return;
        }
        self.control
            .store(ControlMode::StoppingForShutdown as u8, Ordering::Release);
        self.cancel.cancel();
        self.persist();
        self.notify_control_change();
    }

    pub(crate) fn progress(&self) -> Option<JobProgress> {
        *self.progress.lock().unwrap()
    }

    /// Final failures come from the business result, including targets that
    /// never entered the display queue. Retried successes are not failures.
    pub(crate) fn settle_failed_files(&self, files: &[ylmcl_orchestrator::FailedFile]) {
        let mut failed = self.failed_files.lock().unwrap();
        failed.files = files
            .iter()
            .take(MAX_FAILED_FILES)
            .map(|file| FailedFile {
                path: file.target.display().to_string(),
                message: file.message.clone(),
            })
            .collect();
        failed.dropped = files.len().saturating_sub(MAX_FAILED_FILES) as u64;
    }

    /// The capped per-file failure list and how many failures did not fit.
    pub(crate) fn failed_files(&self) -> (Vec<FailedFile>, u64) {
        let failed = self.failed_files.lock().unwrap();
        (failed.files.clone(), failed.dropped)
    }

    /// Why the job stopped. Only meaningful once `outcome` is `Some`.
    pub(crate) fn reason(&self) -> Option<String> {
        self.reason.lock().unwrap().clone()
    }

    pub(crate) fn outcome(&self) -> Option<JobOutcome> {
        self.terminal
            .borrow()
            .as_ref()
            .map(|terminal| terminal.outcome.clone())
    }

    pub(crate) fn is_finished(&self) -> bool {
        self.terminal.borrow().is_some()
    }

    pub(crate) fn is_settled(&self) -> bool {
        self.terminal
            .borrow()
            .as_ref()
            .is_some_and(|terminal| terminal.settled)
    }

    pub(crate) fn restore_completed_result(&self, result: Arc<serde_json::Value>) {
        self.finished.store(true, Ordering::Release);
        self.terminal.send_replace(Some(Terminal {
            outcome: JobOutcome::Completed(result),
            settled: true,
        }));
    }

    pub(crate) fn finish(&self, outcome: JobOutcome) {
        let delivery = self.delivery.lock().unwrap();
        // One terminal write per job: the first caller wins, everyone after it
        // is a no-op, so a cancel racing a failure cannot rewrite the answer a
        // subscriber or a snapshot already read.
        if self.finished.swap(true, Ordering::SeqCst) {
            return;
        }
        self.supplies.clear();
        *self.installer_files.lock().unwrap() = Default::default();
        let discarded = self.control_mode() == ControlMode::StoppingByUser
            && matches!(outcome, JobOutcome::Cancelled);
        if let Err(e) = self.cancel.settle_cache(discarded) {
            *self.persistence_error.lock().unwrap() = Some(format!("取消时无法清理部分文件：{e}"));
        }
        if matches!(outcome, JobOutcome::Succeeded(_) | JobOutcome::Completed(_)) {
            if let Some(record) = self.task_record.lock().unwrap().as_mut() {
                record.release_instance();
            }
        }
        self.activity.lock().unwrap().active_files.clear();
        // The reason is written before the outcome is published, and `status`
        // only reports it for a finished job, so a reader never sees a
        // terminal state without the words that explain it.
        let reason = match &outcome {
            JobOutcome::Succeeded(_) | JobOutcome::Completed(_) => None,
            JobOutcome::Cancelled => Some("cancelled by request".to_string()),
            JobOutcome::Failed(error) => Some(error.message.clone()),
        };
        *self.reason.lock().unwrap() = reason;
        self.terminal.send_replace(Some(Terminal {
            outcome,
            settled: false,
        }));
        self.persist();
        if discarded && self.persistence_error.lock().unwrap().is_none() {
            if let Err(error) = self.retire_cancelled() {
                *self.persistence_error.lock().unwrap() = Some(error.message);
            }
        }
        self.task_lease.lock().unwrap().take();
        self.scope_guard.lock().unwrap().take();
        if let Some(tasks) = self.task_observers.lock().unwrap().upgrade() {
            tasks.settled(self);
        }
        drop(delivery);
        self.terminal.send_modify(|terminal| {
            terminal
                .as_mut()
                .expect("published terminal outcome")
                .settled = true;
        });
    }

    /// A detached forwarder may outlive a panicking pipeline. Serialize its
    /// sends with finish so no sampled business event can follow the outcome.
    pub(crate) fn deliver_progress(
        &self,
        events: &tokio::sync::broadcast::Sender<JobEvent>,
        event: JobEvent,
    ) {
        let _delivery = self.delivery.lock().unwrap();
        if !self.finished.load(Ordering::Acquire) {
            let _ = events.send(event);
        }
    }

    pub(crate) async fn wait(&self) -> JobOutcome {
        let mut receiver = self.terminal.subscribe();
        loop {
            // Don't synchronously wait behind the writer's delivery lock;
            // it can be held through a disk checkpoint. Copy out only when
            // settled and release the watch borrow before waiting again.
            let settled = receiver
                .borrow_and_update()
                .as_ref()
                .filter(|terminal| terminal.settled)
                .map(|terminal| terminal.outcome.clone());
            if let Some(outcome) = settled {
                return outcome;
            }
            if receiver.changed().await.is_err() {
                return JobOutcome::Failed(CommandError::new(
                    ErrorCode::InstallFailed,
                    "the job terminal channel closed unexpectedly",
                ));
            }
        }
    }
}

/// Map one job event to the message a shell's channel carries.
///
/// The channel and CLI share the app's `event_to_json` and `outcome_to_json`.
pub fn job_event_to_dto(event: &JobEvent, assets_dir: &Path) -> JobEventDto {
    match event {
        JobEvent::Progress { job_id, event } => JobEventDto::Progress {
            job_id: job_id.clone(),
            event: event_to_json(event, assets_dir),
        },
        JobEvent::ProgressDropped { job_id, dropped } => JobEventDto::ProgressDropped {
            job_id: job_id.clone(),
            dropped: *dropped,
        },
        JobEvent::Finished { job_id, outcome } => JobEventDto::Finished {
            job_id: job_id.clone(),
            outcome: outcome_to_dto(outcome),
        },
    }
}

/// The one place a terminal outcome becomes wire data. `status` and the job
/// channel both call it, so a reconnecting shell sees the same object it
/// would have received live.
pub(crate) fn outcome_to_dto(outcome: &JobOutcome) -> JobOutcomeDto {
    match outcome {
        JobOutcome::Succeeded(result) => JobOutcomeDto::Succeeded {
            outcome: outcome_to_json(result),
        },
        JobOutcome::Completed(result) => JobOutcomeDto::Succeeded {
            outcome: result.as_ref().clone(),
        },
        JobOutcome::Cancelled => JobOutcomeDto::Cancelled,
        JobOutcome::Failed(error) => JobOutcomeDto::Failed {
            error: error.clone(),
        },
    }
}

pub(crate) fn next_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let millis = crate::unix_ms();
    format!(
        "job-{millis}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_groups_track_reuse_and_parallel_work_without_leaking_into_retry() {
        use ylmcl_core::FileRole;
        use ylmcl_orchestrator::FileGroupPlan;

        let job = Job::new("groups".into(), PathBuf::from("assets"), "Fixture".into());
        job.record(&InstallEvent::FileGroupsPlanned(vec![
            FileGroupPlan {
                role: FileRole::Library,
                total: 2,
                reusable: 1,
            },
            FileGroupPlan {
                role: FileRole::AssetObject,
                total: 3,
                reusable: 0,
            },
        ]));
        let library = PathBuf::from("libraries/test.jar");
        job.record(&InstallEvent::FileStarted {
            logical_name: None,
            id: 1,
            role: FileRole::Library,
            target: library.clone(),
            total: Some(20),
        });
        job.record(&InstallEvent::FileStarted {
            logical_name: Some("streaming/ward.mus".into()),
            id: 2,
            role: FileRole::AssetObject,
            target: PathBuf::from("assets/a"),
            total: None,
        });
        let activity = job.activity();
        assert_eq!(activity.current_files[1].name, "streaming/ward.mus");
        assert_eq!(
            (
                activity.file_groups[0].completed,
                activity.file_groups[0].in_progress
            ),
            (1, 1)
        );
        assert_eq!(
            (
                activity.file_groups[1].completed,
                activity.file_groups[1].in_progress
            ),
            (0, 1)
        );
        job.record(&InstallEvent::FileStaged {
            id: 1,
            target: library,
        });
        let activity = job.activity();
        assert_eq!(
            (
                activity.file_groups[0].completed,
                activity.file_groups[0].in_progress
            ),
            (2, 0)
        );
        assert_eq!(activity.file_groups[1].in_progress, 1);
        job.record(&InstallEvent::RetryStarted { files: 1 });
        assert!(job.activity().file_groups.is_empty());
        assert!(job.activity().current_files.is_empty());
    }

    /// The DTO is the shell's whole vocabulary: it must reuse the CLI JSON
    /// shape and the CLI's own asset directory, not invent a second one.
    #[test]
    fn progress_dtos_render_the_jobs_own_asset_directory() {
        let event = JobEvent::Progress {
            job_id: "job-7".to_string(),
            event: InstallEvent::Planned {
                files: 3,
                bytes: 120,
                asset_objects: 1,
            },
        };
        let dto = job_event_to_dto(&event, Path::new("C:/game/assets"));
        match dto {
            JobEventDto::Progress { job_id, ref event } => {
                assert_eq!(job_id, "job-7");
                assert_eq!(event["event"], "planned");
                assert_eq!(event["files"], 3);
                assert_eq!(event["assets_dir"], "C:/game/assets");
            }
            other => panic!("unexpected dto: {other:?}"),
        }
    }

    #[test]
    fn dropped_and_terminal_dtos_keep_their_identity() {
        let dropped = JobEvent::ProgressDropped {
            job_id: "job-7".to_string(),
            dropped: 9,
        };
        match job_event_to_dto(&dropped, Path::new("ignored")) {
            JobEventDto::ProgressDropped { job_id, dropped } => {
                assert_eq!(job_id, "job-7");
                assert_eq!(dropped, 9);
            }
            other => panic!("unexpected dto: {other:?}"),
        }

        let failed = JobEvent::Finished {
            job_id: "job-7".to_string(),
            outcome: JobOutcome::Failed(CommandError::new(ErrorCode::InstallFailed, "boom")),
        };
        match job_event_to_dto(&failed, Path::new("ignored")) {
            JobEventDto::Finished { job_id, outcome } => {
                assert_eq!(job_id, "job-7");
                match outcome {
                    JobOutcomeDto::Failed { error } => {
                        assert_eq!(error.code, ErrorCode::InstallFailed);
                        assert_eq!(error.message, "boom");
                    }
                    other => panic!("unexpected outcome: {other:?}"),
                }
            }
            other => panic!("unexpected dto: {other:?}"),
        }

        let cancelled = JobEvent::Finished {
            job_id: "job-7".to_string(),
            outcome: JobOutcome::Cancelled,
        };
        match job_event_to_dto(&cancelled, Path::new("ignored")) {
            JobEventDto::Finished {
                outcome: JobOutcomeDto::Cancelled,
                ..
            } => {}
            other => panic!("unexpected dto: {other:?}"),
        }
    }

    /// The snapshot keeps a bounded list and counts the rest: a huge failure
    /// storm must not grow one job's memory without limit.
    #[test]
    fn the_snapshot_keeps_sixty_four_failures_and_counts_the_rest() {
        let job = Job::new(
            "job-7".to_string(),
            PathBuf::from("C:/game/assets"),
            "Test instance".into(),
        );
        for index in 0..70 {
            job.record(&InstallEvent::FileFailed {
                target: PathBuf::from(format!("C:/game/libraries/lib-{index}.jar")),
                message: format!("download failed: {index}"),
            });
        }

        let (files, dropped) = job.failed_files();
        assert_eq!(files.len(), MAX_FAILED_FILES);
        assert!(files[0].path.ends_with("lib-0.jar"), "{:?}", files[0]);
        assert_eq!(files[0].message, "download failed: 0");
        assert_eq!(dropped, 6, "the rest are counted, not forgotten");

        // A retry round reports the same target again: one entry, newest text.
        job.record(&InstallEvent::FileFailed {
            target: PathBuf::from("C:/game/libraries/lib-0.jar"),
            message: "download failed: retry".to_string(),
        });
        let (files, dropped) = job.failed_files();
        assert_eq!(files.len(), MAX_FAILED_FILES);
        assert_eq!(files[0].message, "download failed: retry");
        assert_eq!(dropped, 6);
    }

    /// `status` reads the outcome and the reason separately: the reason must
    /// never be visible before the terminal state is, and must never be
    /// written after it.
    #[test]
    fn the_reason_is_in_place_before_the_outcome_is_published() {
        let job = Job::new(
            "job-7".to_string(),
            PathBuf::from("C:/game/assets"),
            "Test instance".into(),
        );
        assert!(job.reason().is_none());

        job.finish(JobOutcome::Cancelled);
        assert_eq!(job.reason().as_deref(), Some("cancelled by request"));
        assert!(matches!(
            job.outcome().as_ref().map(outcome_to_dto),
            Some(JobOutcomeDto::Cancelled)
        ));

        let failed = Job::new(
            "job-8".to_string(),
            PathBuf::from("C:/game/assets"),
            "Test instance".into(),
        );
        failed.finish(JobOutcome::Failed(CommandError::new(
            ErrorCode::InstallFailed,
            "two files failed",
        )));
        assert_eq!(failed.reason().as_deref(), Some("two files failed"));
        match outcome_to_dto(&failed.outcome().expect("terminal")) {
            JobOutcomeDto::Failed { error } => assert_eq!(error.message, "two files failed"),
            other => panic!("unexpected outcome: {other:?}"),
        }
    }
}

/// The terminal state is published once. A cancel that arrives after the
/// job committed, or a second caller, must not rewrite the answer that a
/// subscriber and a snapshot already read.
#[cfg(test)]
#[test]
fn a_second_terminal_write_is_ignored() {
    let job = Job::new(
        "job-7".to_string(),
        PathBuf::from("C:/game/assets"),
        "Test instance".into(),
    );
    job.finish(JobOutcome::Succeeded(Box::new(InstallOutcome {
        transaction_id: "tx-1".to_string(),
        marker: PathBuf::from("game/versions/v.json"),
        recovery: Default::default(),
        files_installed: 1,
        files_skipped: 0,
        skipped_by_reason: Default::default(),
        bytes_downloaded: 10,
        asset_objects: 0,
        tail_transfers: vec![],
        concurrency: ylmcl_orchestrator::ConcurrencyReport::fixed(1, "test"),
        quarantined: Vec::new(),
        quarantine_left_behind: Vec::new(),
    })));
    job.finish(JobOutcome::Cancelled);
    assert!(matches!(job.outcome(), Some(JobOutcome::Succeeded(_))));
    assert!(job.reason().is_none(), "the first outcome's reason stays");
}
