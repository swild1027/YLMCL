//! Project the same session facts as the launcher's run status; losing the
//! monitor does not tell us that it is safe to resume audio.
use std::collections::BTreeSet;
use ylmcl_app::AppService;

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

fn state(alive: Option<bool>) -> Gate {
    match alive {
        Some(true) => Gate::Running,
        Some(false) => Gate::Clear,
        None => Gate::Unknown,
    }
}

pub(super) fn probe(service: &AppService, ids: BTreeSet<String>, scan_all: bool) -> Probe {
    let activity = service.session_activity(ids, scan_all);
    Probe {
        gate: state(activity.running),
        follow: activity.follow,
        rescan: activity.rescan,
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
        assert_eq!(state(report.observed_alive()), Gate::Unknown);
        report.process_alive = Some(true);
        assert_eq!(state(report.observed_alive()), Gate::Running);
        report.state = SessionState::Started;
        report.process_alive = Some(false);
        assert_eq!(state(report.observed_alive()), Gate::Clear);
    }
}
