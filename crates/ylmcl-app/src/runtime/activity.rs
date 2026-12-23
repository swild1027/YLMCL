//! Transient read for consumers that need the state of the game processes,
//! not a rendered library or every historical log. No launch/write decision
//! is authorized by this snapshot.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default)]
pub struct SessionActivity {
    /// Some(true) wins over an uncertain observation. Only Some(false)
    /// confirms that every observed game has stopped.
    pub running: Option<bool>,
    pub follow: BTreeSet<String>,
    pub rescan: bool,
}

impl crate::AppService {
    pub fn session_activity(&self, mut ids: BTreeSet<String>, scan_all: bool) -> SessionActivity {
        let mut rescan = false;
        let data = self.require_data_dir();
        let mut roots = BTreeMap::<PathBuf, Vec<String>>::new();
        if scan_all {
            match data.as_ref().ok().and_then(|data| {
                instances::load_registry(data)
                    .ok()
                    .map(|r| crate::version_pools::filter_visible_instances(data, r))
            }) {
                Some(registry) => {
                    rescan = !registry.issues.is_empty();
                    for instance in registry.instances {
                        ids.remove(instance.id());
                        roots
                            .entry(instance.game_dir())
                            .or_default()
                            .push(instance.document.id);
                    }
                }
                None => rescan = true,
            }
        }
        // Include previously tracked games even if now hidden from the library.
        let mut follow = BTreeSet::new();
        for id in ids {
            if let Some(game) = data
                .as_ref()
                .ok()
                .and_then(|data| instances::load(data, &id).ok())
            {
                roots.entry(game.game_dir()).or_default().push(id);
            } else {
                follow.insert(id);
            }
        }
        let active = active_session_ids(&self.coordination);
        let mut playing = false;
        for (game, owners) in roots {
            // All versions of a traditional game root use this same ledger.
            // Instance identity is only a fallback label on a SessionReport.
            let scope = SessionScope::for_game_dir(&game);
            let mut track;
            match read_session_records(&scope) {
                Ok((records, issues)) => {
                    track = !issues.is_empty();
                    for record in &records {
                        match record.state {
                            SessionState::Exited | SessionState::Terminated => continue,
                            SessionState::Started | SessionState::Lost => {}
                        }
                        let report = derive_report(&scope, record, &active);
                        match report.observed_alive() {
                            Some(true) => {
                                playing = true;
                                track = true;
                                break;
                            }
                            None => track = true,
                            Some(false) => {}
                        }
                    }
                }
                Err(_) => track = true,
            }
            if track {
                follow.extend(owners);
            }
        }
        let running = if playing {
            Some(true)
        } else if rescan || !follow.is_empty() {
            None
        } else {
            Some(false)
        };
        SessionActivity {
            running,
            follow,
            rescan,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppConfig, AppService};
    use std::fs;
    #[test]
    fn one_game_root_keeps_every_id_under_observation_until_the_receipt_settles() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let game = temp.path().join("root");
        let app = AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap();
        let mut ids = BTreeSet::new();
        for id in ["first", "second"] {
            fs::create_dir_all(game.join("versions").join(id)).unwrap();
            ids.insert(app.register_local_version(&game, id, vec![]).unwrap().id);
        }
        assert_eq!(
            app.session_activity(BTreeSet::new(), true).running,
            Some(false)
        );
        let dir = game.join(".ylmcl/runtime/sessions");
        fs::create_dir_all(&dir).unwrap();
        let record = dir.join("broken.json");
        fs::write(&record, b"{").unwrap();
        let status = app.session_activity(BTreeSet::new(), true);
        assert_eq!(status.running, None);
        assert_eq!(status.follow, ids);
        assert!(!status.rescan);
        let mut receipt = serde_json::json!({"schema_version":1,"session_id":"probe","pid":std::process::id(),"owner_pid":std::process::id(),"started_unix_ms":3,"state":"lost","log_path":"logs/probe.log"});
        fs::write(&record, receipt.to_string()).unwrap();
        let tracked = app.session_activity(status.follow, false);
        let actual = app.list_instance_sessions(ids.first().unwrap()).unwrap();
        assert_eq!(tracked.running, actual.sessions[0].observed_alive());
        assert_eq!(tracked.follow, ids);
        receipt["state"] = serde_json::json!("exited");
        fs::write(&record, receipt.to_string()).unwrap();
        let cleared = app.session_activity(tracked.follow, false);
        assert_eq!(cleared.running, Some(false));
        assert!(cleared.follow.is_empty());
        let stale = app.session_activity(BTreeSet::from(["missing".into()]), true);
        assert_eq!(stale.running, None);
        assert!(stale.follow.contains("missing"));
    }

    #[test]
    fn shared_root_coordinates_writes_but_never_mixes_version_logs() {
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path().join("root");
        let app = AppService::new(AppConfig {
            data_dir: Some(temp.path().join("data")),
            ..Default::default()
        })
        .unwrap();
        let register = |name: &str| {
            fs::create_dir_all(game.join("versions").join(name)).unwrap();
            app.register_local_version(&game, name, vec![]).unwrap().id
        };
        let a = register("A");
        let b = register("B");
        let sessions = game.join(".ylmcl/runtime/sessions");
        let logs = game.join(".ylmcl/logs");
        fs::create_dir_all(&logs).unwrap();
        fs::create_dir_all(&sessions).unwrap();
        let record = |game: &str, id: &str, time: u64, log: &str| {
            let value = serde_json::json!({"schema_version":1,"session_id":id,"instance_id":game,
                "pid":1,"owner_pid":1,"started_unix_ms":time,"state":"exited",
                "log_path":format!("logs/{log}.log")});
            fs::write(sessions.join(format!("{id}.json")), value.to_string()).unwrap();
        };
        for (id, owner, time) in [("one", &a, 1), ("two", &b, 2)] {
            record(owner, id, time, id);
            fs::write(
                logs.join(format!("{id}.log")),
                format!("session: {id}\ninstance: {owner}\n{id}-session"),
            )
            .unwrap();
        }
        assert_eq!(app.list_game_sessions(&game).unwrap().sessions.len(), 2);
        assert_eq!(app.list_instance_sessions(&a).unwrap().sessions.len(), 1);
        assert!(app.instance_log_tail(&a).unwrap().contains("one-session"));
        assert!(app.session_log_tail(&a, Some("two")).is_err());
        assert!(app.failed_session_log(&a, "two").is_err());
        record(&a, "one", 1, "two");
        assert!(app.session_log_tail(&a, Some("one")).is_err());
        record(&a, "one", 1, "one");
        fs::copy(logs.join("two.log"), logs.join("one.log")).unwrap();
        assert!(app.session_log_tail(&a, Some("one")).is_err());
        assert!(app.failed_session_log(&a, "one").is_err());
    }
}
