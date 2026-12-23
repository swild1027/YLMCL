//! Shared live-job controls and wire projections for API and CLI callers.
use crate::{job, job::Job, AppService, JobEvent, JobOutcome};
use std::sync::Arc;
use tokio::sync::broadcast;
use ylmcl_contract::{CancelResponse, CommandError, JobStatusSnapshot};

impl AppService {
    /// One control endpoint for pack acquisition, resources and install jobs.
    pub fn control_download(
        &self,
        id: &str,
        action: ylmcl_contract::DownloadAction,
    ) -> Result<bool, CommandError> {
        use ylmcl_contract::DownloadAction;
        let job = self.tasks.get(id)?;
        if job.is_finished() || !job.is_live() {
            return Ok(false);
        }
        match action {
            DownloadAction::Cancel => Ok(job.request_cancel()),
            DownloadAction::Pause | DownloadAction::Resume => {
                Ok(job.set_paused(matches!(action, DownloadAction::Pause)))
            }
        }
    }

    /// Ask the running job to stop. `cancelled: false` means the job had
    /// already reached a terminal state; no terminal event is fabricated for
    /// that case, and the caller should read `status` for the real outcome.
    pub fn cancel(&self, job_id: &str) -> Result<CancelResponse, CommandError> {
        let job = self.tasks.get(job_id)?;
        let cancelled = job.is_live() && !job.is_finished() && job.request_cancel();
        Ok(CancelResponse {
            job_id: job.id.clone(),
            cancelled,
        })
    }

    /// A pollable snapshot. Running jobs report coarse progress; terminal jobs
    /// report the outcome and, when it failed, a structured error.
    ///
    /// The snapshot is the authority after a disconnect: it carries the same
    /// terminal object the last channel message does, the per-file failures
    /// (capped, with the number that did not fit) and the reason the job
    /// stopped, so a shell that never subscribed, or missed events, can still
    /// answer what happened without replaying the stream.
    pub fn status(&self, job_id: &str) -> Result<JobStatusSnapshot, CommandError> {
        self.tasks.install_status(job_id)
    }

    /// Wait for one job's terminal outcome. Returns immediately for a finished
    /// job, so a reconnecting shell can recover the result it missed.
    pub async fn wait(&self, job_id: &str) -> Result<JobOutcome, CommandError> {
        let job = self.tasks.get(job_id)?;
        if !job.is_live() && !job.is_finished() {
            return Err(CommandError::invalid_argument(
                "任务执行已中断，请从任务列表继续。",
            ));
        }
        Ok(job.wait().await)
    }

    /// The job's cancellation handle, sharing the pre-commit cancellation gate.
    pub fn cancel_handle(&self, job_id: &str) -> Option<CancelHandle> {
        self.tasks.live_job(job_id).map(|job| CancelHandle { job })
    }

    /// Subscribe to every job event. The receiver sees events for all jobs and
    /// must filter by `job_id`.
    pub fn subscribe(&self) -> broadcast::Receiver<JobEvent> {
        self.events.subscribe()
    }

    /// Map one job event to its wire form, using that job's own asset
    /// directory. An unknown job still maps (the caller is filtering by id);
    /// only the cosmetic `assets_dir` field falls back to empty.
    pub fn job_event_dto(&self, event: &JobEvent) -> ylmcl_contract::JobEventDto {
        let job_id = match event {
            JobEvent::Progress { job_id, .. }
            | JobEvent::ProgressDropped { job_id, .. }
            | JobEvent::Finished { job_id, .. } => job_id,
        };
        let assets_dir = self
            .tasks
            .live_job(job_id)
            .map(|job| job.assets_dir.clone())
            .unwrap_or_default();
        job::job_event_to_dto(event, &assets_dir)
    }
}
/// A cancellation flag that a transport can hand to a signal handler. It wraps
/// the downloader's token instead of exposing it, so the CLI no longer depends
/// on `ylmcl-download` to cancel a service job.
#[derive(Clone)]
pub struct CancelHandle {
    job: Arc<Job>,
}

impl CancelHandle {
    pub fn cancel(&self) {
        self.job.request_cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.job.cancel.is_cancelled()
    }
}

pub(crate) fn unknown_job(job_id: &str) -> CommandError {
    CommandError::invalid_argument(format!("unknown job: {job_id}"))
}
