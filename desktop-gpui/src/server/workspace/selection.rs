//! Persistence for the single workbench selection. Keep only the newest
//! intent. The application waits for its receipt before releasing the profile.
use std::{cell::RefCell, path::PathBuf, rc::Rc};
use tokio::sync::watch;

type Outcome = (u64, Result<(), String>);
struct LastWrite {
    changes: watch::Receiver<SaveSelection>,
    results: watch::Receiver<Outcome>,
}

// Receivers do not keep the workspace or its sender alive. A profile that
// never opens the operator workspace has no writer and nothing to wait for.
#[derive(Clone, Default)]
pub(crate) struct SelectionExit(Rc<RefCell<Option<LastWrite>>>);
impl gpui_kit::Global for SelectionExit {}
impl SelectionExit {
    pub(super) fn observe(
        &self,
        changes: watch::Receiver<SaveSelection>,
        results: watch::Receiver<Outcome>,
    ) {
        *self.0.borrow_mut() = Some(LastWrite { changes, results });
    }
    pub(crate) async fn finish(&self) -> Result<(), String> {
        let Some(mut last) = self.0.take() else {
            return Ok(());
        };
        let target = last.changes.borrow().0;
        let outcome = last
            .results
            .wait_for(|(revision, _)| *revision == target)
            .await
            .map_err(|_| "保存选服的任务意外结束".to_owned())?;
        outcome.1.clone()
    }
}

pub(super) type SaveSelection = (u64, Option<String>);

// A navigation preference has a single current value. Never coalesce
// commands or actual server writes. Finish the last unseen preference
// even if the workspace was closed while a previous write was in flight.
pub(super) async fn save_selections(
    path: PathBuf,
    mut requests: watch::Receiver<SaveSelection>,
    receipt: watch::Sender<Outcome>,
) {
    while requests.changed().await.is_ok() {
        let (revision, id) = requests.borrow_and_update().clone();
        let path = path.clone();
        let result = tokio::task::spawn_blocking(move || {
            if let Some(id) = id {
                let value = serde_json::to_vec(&id).map_err(|e| e.to_string())?;
                ylmcl_storage::write_atomic_blocking(path, &value).map_err(|e| e.to_string())
            } else {
                match std::fs::remove_file(path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                    _ => Ok(()),
                }
            }
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
        let _ = receipt.send_replace((revision, result));
    }
}

#[cfg(test)]
mod selection_writes {
    use super::{SelectionExit, save_selections};
    use tokio::sync::watch;

    #[test]
    fn exit_without_selection_does_not_write_and_errors_are_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let exit = SelectionExit::default();
        runtime.block_on(exit.finish()).unwrap();
        let (sender, changes) = watch::channel((0, None));
        let (done, results) = watch::channel((0, Ok(())));
        exit.observe(changes.clone(), results);
        sender.send_replace((1, Some("not a directory".into())));
        drop(sender);
        runtime.spawn(save_selections(tmp.path().to_owned(), changes, done));
        assert!(runtime.block_on(exit.finish()).is_err());
        assert!(tmp.path().is_dir());
    }

    #[test]
    fn app_exit_flushes_a_change_behind_an_outstanding_write() {
        for last in [Some("second".to_owned()), None] {
            let tmp = tempfile::tempdir().unwrap();
            let path = tmp.path().join("selected.json");
            std::fs::write(&path, br#""previous""#).unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .max_blocking_threads(1)
                .build()
                .unwrap();
            let (entered, occupied) = tokio::sync::oneshot::channel();
            let (release, wait) = std::sync::mpsc::channel();
            let _blocker = runtime.spawn_blocking(move || {
                entered.send(()).unwrap();
                wait.recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap();
            });
            runtime.block_on(occupied).unwrap();
            let (tx, rx) = watch::channel((0, None));
            let (errors, outcomes) = watch::channel((0, Ok(())));
            let exit = SelectionExit::default();
            exit.observe(rx.clone(), outcomes);
            runtime.spawn(save_selections(path.clone(), rx, errors));
            tx.send_replace((1, Some("first".into())));
            // The first replacement is queued on the occupied pool.
            runtime.block_on(async { tokio::task::yield_now().await });
            tx.send_replace((2, last.clone()));
            drop(tx);
            release.send(()).unwrap();
            runtime.block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(5), exit.finish())
                    .await
                    .unwrap()
                    .unwrap();
            });
            drop(runtime);
            let persisted = std::fs::read(&path)
                .ok()
                .map(|bytes| serde_json::from_slice::<String>(&bytes).unwrap());
            assert_eq!(persisted, last);
        }
    }

    #[test]
    fn burst_before_writer_runs_keeps_the_latest_revision_even_after_close() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("selected.json");
        let run = |destination, last| {
            let (tx, rx) = watch::channel((0, None));
            let (errors, observer) = watch::channel((0, Ok(())));
            for n in 1..=4096 {
                tx.send_replace((n, Some(n.to_string())));
            }
            tx.send_replace((4097, last));
            drop(tx);
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(save_selections(destination, rx, errors));
            let (revision, outcome) = observer.borrow().clone();
            outcome.err().map(|e| (revision, e))
        };
        assert!(run(file.clone(), Some("selected".into())).is_none());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), r#""selected""#);
        assert!(run(file.clone(), None).is_none());
        assert!(!file.exists());
        assert_eq!(
            run(tmp.path().to_owned(), Some("closed".into())).unwrap().0,
            4097
        );
    }
}
