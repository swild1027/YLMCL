//! Project the same session facts as the launcher's run status; losing the
//! monitor does not tell us that it is safe to resume audio.
use std::collections::BTreeSet;
use ylmcl_app::AppService;
use ylmcl_contract::{SessionReport, SessionState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Gate {
    Checking,
    Running,
    Unknown,
    Clear,
}

pub(super) struct Probe {
    pub gate: Gate,
    pub follow: BTreeSet<String>,
    pub rescan: bool,
}

pub(super) fn state(report: &SessionReport) -> Gate {
    if matches!(
        report.state,
        SessionState::Exited | SessionState::Terminated
    ) || report.process_alive == Some(false)
    {
        Gate::Clear
    } else if report.process_alive == Some(true) {
        Gate::Running
    } else {
        Gate::Unknown
    }
}

pub(super) fn probe(service: &AppService, mut ids: BTreeSet<String>, scan_all: bool) -> Probe {
    let mut rescan = false;
    let mut uncertain = false;
    if scan_all {
        match service.list_instances() {
            Ok(list) => {
                rescan = !list.issues.is_empty();
                uncertain = rescan;
                ids.extend(list.instances.into_iter().map(|i| i.id));
            }
            Err(_) => {
                uncertain = true;
                rescan = true;
            }
        }
    }
    let mut playing = false;
    let mut follow = BTreeSet::new();
    for id in ids {
        match service.list_instance_sessions(&id) {
            Ok(r) => {
                let running = r.sessions.iter().any(|s| state(s) == Gate::Running);
                let unknown =
                    !r.issues.is_empty() || r.sessions.iter().any(|s| state(s) == Gate::Unknown);
                playing |= running;
                uncertain |= unknown;
                if running || unknown {
                    follow.insert(id);
                }
            }
            Err(_) => {
                uncertain = true;
                follow.insert(id);
            }
        }
    }
    Probe {
        gate: if playing {
            Gate::Running
        } else if uncertain {
            Gate::Unknown
        } else {
            Gate::Clear
        },
        follow,
        rescan,
    }
}

#[cfg(test)]
mod tests {
    use super::{Gate, state};
    use ylmcl_contract::{SessionReport, SessionState};

    #[test]
    fn a_lost_monitor_is_not_an_exit_and_an_old_start_record_is_not_liveness() {
        let mut report = SessionReport {
            session_id: "fixture".into(),
            instance_id: Some("fixture-instance".into()),
            pid: 1,
            owner_pid: 1,
            state: SessionState::Lost,
            started_unix_ms: 1,
            ended_unix_ms: None,
            exit_code: None,
            reason: None,
            process_alive: None,
            log_path: Default::default(),
            owned_by_this_process: false,
        };
        assert_eq!(state(&report), Gate::Unknown);
        report.process_alive = Some(true);
        assert_eq!(state(&report), Gate::Running);
        report.state = SessionState::Started;
        report.process_alive = Some(false);
        assert_eq!(state(&report), Gate::Clear);
    }
}
