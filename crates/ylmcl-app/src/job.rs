use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use std::path::{Path, PathBuf};
use tokio::sync::watch;

use ylmcl_contract::{
    event_to_json, outcome_to_json, CommandError, ErrorCode, JobEventDto, JobOutcomeDto,
    JobProgress,
};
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
    /// Where this job's asset objects land. The event DTO renders
    /// `assets_dir` from it, exactly as the CLI does.
    pub(crate) assets_dir: PathBuf,
    progress: Mutex<Option<JobProgress>>,
    terminal: watch::Sender<Option<JobOutcome>>,
}

impl Job {
    pub(crate) fn new(id: String, assets_dir: PathBuf) -> Self {
        let (terminal, _) = watch::channel(None);
        Self {
            id,
            cancel: CancelToken::default(),
            assets_dir,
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

/// Map one job event to the message a shell's channel carries.
///
/// This is the only place the app's in-process event becomes wire data, so the
/// channel cannot drift from the CLI: both call the contract's classic
/// `event_to_json` / `outcome_to_json`.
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
            outcome: match outcome {
                JobOutcome::Succeeded(result) => JobOutcomeDto::Succeeded {
                    outcome: outcome_to_json(result),
                },
                JobOutcome::Cancelled => JobOutcomeDto::Cancelled,
                JobOutcome::Failed(error) => JobOutcomeDto::Failed {
                    error: error.clone(),
                },
            },
        },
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
