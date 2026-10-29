use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::watch;
use ylmcl_contract::{CommandError, ErrorCode, JobProgress};
use ylmcl_download::CancelToken;
use ylmcl_orchestrator::{InstallEvent, InstallOutcome};

/// The one terminal state of a job. Every job records exactly one, once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobOutcome {
    Succeeded(Box<InstallOutcome>),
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

/// One install job's identity, cancellation flag, coarse progress and terminal
/// outcome. The orchestrator is created per job, so a failure circuit in one
/// job cannot abort another.
pub(crate) struct Job {
    pub(crate) id: String,
    pub(crate) cancel: CancelToken,
    progress: Mutex<Option<JobProgress>>,
    terminal: watch::Sender<Option<JobOutcome>>,
}

impl Job {
    pub(crate) fn new(id: String) -> Self {
        let (terminal, _) = watch::channel(None);
        Self {
            id,
            cancel: CancelToken::default(),
            progress: Mutex::new(None),
            terminal,
        }
    }

    /// Coarse progress: completed counts staged or skipped files, total comes
    /// from the planned file count. Detailed progress stays on the event
    /// stream; this snapshot is for a shell that polls.
    pub(crate) fn record(&self, event: &InstallEvent) {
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
            _ => {}
        }
    }

    pub(crate) fn progress(&self) -> Option<JobProgress> {
        *self.progress.lock().unwrap()
    }

    pub(crate) fn outcome(&self) -> Option<JobOutcome> {
        self.terminal.borrow().clone()
    }

    pub(crate) fn is_finished(&self) -> bool {
        self.outcome().is_some()
    }

    pub(crate) fn finish(&self, outcome: JobOutcome) {
        // send_replace stores the outcome even before anyone subscribes, so a
        // job that finishes before `wait` is called still answers immediately.
        self.terminal.send_replace(Some(outcome));
    }

    pub(crate) async fn wait(&self) -> JobOutcome {
        let mut receiver = self.terminal.subscribe();
        loop {
            if let Some(outcome) = receiver.borrow().clone() {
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

pub(crate) fn next_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0);
    format!("job-{millis}-{}", COUNTER.fetch_add(1, Ordering::Relaxed))
}
