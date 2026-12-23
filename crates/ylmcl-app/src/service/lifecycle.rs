//! Only this module can pause admission or shut it down permanently.
use crate::{job::Job, AppService};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use ylmcl_contract::CommandError;

#[derive(Default, Clone)]
pub(crate) struct Lifecycle(Arc<Mutex<Admission>>);

#[derive(Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Open,
    HandingOff,
    Closed,
}

#[derive(Default)]
pub(crate) struct Admission {
    phase: Phase,
    // Jobs live in the registry and their workers. A gate must not retain a
    // dismissed installation and all its results just to detect contention.
    current: Weak<Job>,
}

impl Lifecycle {
    pub(crate) fn is_closing(&self) -> bool {
        self.0.lock().unwrap().phase != Phase::Open
    }

    pub(crate) fn check_open(&self) -> Result<(), CommandError> {
        self.admit().map(drop)
    }

    /// Keep this guard until the worker is registered. An idle exit must
    /// not miss a job between the open check and registration.
    pub(crate) fn admit(&self) -> Result<MutexGuard<'_, Admission>, CommandError> {
        let guard = self.0.lock().unwrap();
        if guard.phase != Phase::Open {
            return Err(CommandError::invalid_argument("启动器正在退出。"));
        }
        Ok(guard)
    }

    fn shutdown(&self) -> Option<Arc<Job>> {
        let mut state = self.0.lock().unwrap();
        state.phase = Phase::Closed;
        state.current.upgrade()
    }
}
impl Admission {
    pub(crate) fn busy_install(&self) -> Option<Arc<Job>> {
        let job = self.current.upgrade()?;
        if !job.is_finished() {
            return Some(job);
        }
        // Preserve ordering against the outgoing worker's terminal event.
        let _settled = job.delivery.lock().unwrap();
        None
    }
    pub(crate) fn track_install(&mut self, job: &Arc<Job>) {
        self.current = Arc::downgrade(job);
    }
}

impl AppService {
    /// Stop new work, cancel interactive authorization and await installation
    /// cancellation or durable commit. Games continue running when the launcher exits.
    pub async fn shutdown(&self) {
        let current = self.lifecycle.shutdown();
        if let Some(auth) = self.auth.as_ref() {
            auth.shutdown();
        }
        if let Some(job) = &current {
            job.interrupt();
        }
        self.tasks.shutdown().await;
        if let Some(job) = current {
            job.wait().await;
        }
        self.download_runtime.finish_maintenance().await;
    }

    /// Wait for existing work without asking any task to stop. Sealing idle
    /// admission and checking the live jobs use the same gate as start_download.
    pub async fn wait_for_idle_exit(&self) -> Result<IdleExitPermit, CommandError> {
        let mut changed = self.subscribe_download_changes();
        loop {
            let jobs = {
                let mut state = self.lifecycle.admit()?;
                let mut jobs = self.tasks.active_jobs();
                if let Some(current) = state.current.upgrade() {
                    if !current.is_settled() && !jobs.iter().any(|job| Arc::ptr_eq(job, &current)) {
                        jobs.push(current);
                    }
                }
                if jobs.is_empty() {
                    state.phase = Phase::HandingOff;
                    return Ok(IdleExitPermit {
                        gate: self.lifecycle.clone(),
                    });
                }
                jobs
            };
            if jobs
                .iter()
                .any(|job| job.task_summary().state == ylmcl_contract::DownloadTaskState::Paused)
            {
                return Err(CommandError::invalid_argument(
                    "还有手动暂停的下载，已保留启动器。",
                ));
            }
            for job in jobs {
                tokio::select! {
                    _ = job.wait() => {}
                    _ = changed.changed() => break,
                }
            }
        }
    }

    pub fn background_work_is_running(&self) -> bool {
        let state = self.lifecycle.0.lock().unwrap();
        state.current.upgrade().is_some_and(|job| !job.is_settled())
            || self
                .tasks
                .active_jobs()
                .iter()
                .any(|job| job.task_summary().state == ylmcl_contract::DownloadTaskState::Running)
    }
}

/// Cancelling a tentative handoff reopens admission unless shutdown won the race.
pub struct IdleExitPermit {
    gate: Lifecycle,
}

impl IdleExitPermit {
    pub fn commit(self) {
        self.gate.shutdown();
    }
}
impl Drop for IdleExitPermit {
    fn drop(&mut self) {
        let mut state = self.gate.0.lock().unwrap();
        if state.phase == Phase::HandingOff {
            state.phase = Phase::Open;
        }
    }
}
