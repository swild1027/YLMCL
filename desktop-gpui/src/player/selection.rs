//! Card choices live only in the current window. A confirmed game window
//! is the only launcher event that changes the saved choice.
use super::Shelf;
use crate::{Desktop, Event};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;
use ylmcl_app::AppService;
use ylmcl_contract::{GetVersionSettingsRequest, LaunchStage, VersionLogin};

#[derive(Default)]
pub(crate) struct Selection {
    temporary: Option<String>,
    // A single outstanding read is enough. Keep the latest target and
    // distinguish a real list invalidation from an identity-only change.
    next_focus: Option<String>,
    reload: bool,
    #[cfg(all(windows, feature = "ui-replay"))]
    reads: [u64; 2],
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Publish,
    Reload,
    Focus(String),
}

impl Selection {
    pub(crate) fn removed(&mut self, id: &str) {
        if self.temporary.as_deref() == Some(id) {
            self.temporary = None;
        }
        if self.next_focus.as_deref() == Some(id) {
            self.next_focus = None;
        }
    }
    fn request(&mut self, id: String, opened: bool, busy: bool) {
        self.temporary = (!opened).then(|| id.clone());
        self.next_focus = busy.then_some(id);
    }

    fn finish(&mut self, stale: bool) -> Next {
        let focus = self.next_focus.take();
        if std::mem::take(&mut self.reload) || stale {
            return Next::Reload;
        }
        focus.map_or(Next::Publish, Next::Focus)
    }
    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) fn read_counts(&self) -> [u64; 2] {
        self.reads
    }
}

pub(super) fn login_for(app: &AppService, id: &str) -> Result<Option<VersionLogin>, String> {
    app.version_settings(&GetVersionSettingsRequest {
        instance_id: id.to_owned(),
    })
    .map(|r| r.settings.login)
    .map_err(|e| e.message)
}

impl Shelf {
    // Cover art and account inventory are already present. Only the identity
    // override belongs to the newly highlighted installation.
    fn choose(mut self, app: &AppService, id: String) -> Self {
        self.login = login_for(app, &id);
        self.selected = Some(id);
        self
    }
}

impl Desktop {
    pub(crate) fn refresh_player(&mut self) {
        if self.player_busy {
            self.home_selection.reload = true;
            return;
        }
        #[cfg(all(windows, feature = "ui-replay"))]
        {
            self.home_selection.reads[0] += 1;
        }
        let service = self.service.clone();
        let previous = self.shelf.as_ref().map(|s| s.rows.clone());
        let choice = self.home_selection.temporary.clone();
        self.load_shelf(super::shelf(service, choice, previous));
    }

    pub(crate) fn preview_game(&mut self, id: String) {
        self.focus_game(id, false);
    }

    pub(crate) fn show_opened_game(&mut self, id: String) {
        self.focus_game(id, true);
    }

    fn focus_game(&mut self, id: String, opened: bool) {
        self.home_selection
            .request(id.clone(), opened, self.player_busy);
        if self.player_busy {
            return;
        }
        let Some(shelf) = self.shelf.as_ref() else {
            if !opened {
                self.refresh_player();
            }
            return;
        };
        if shelf.current().is_some_and(|r| r.instance.id == id) {
            return;
        }
        if shelf.rows.iter().any(|r| r.instance.id == id) {
            self.focus_from(shelf.clone(), id);
        } else {
            // A just-installed version may not have reached the shelf.
            self.refresh_player();
        }
    }

    fn focus_from(&mut self, shelf: Shelf, id: String) {
        #[cfg(all(windows, feature = "ui-replay"))]
        {
            self.home_selection.reads[1] += 1;
        }
        let service = self.service.clone();
        self.load_shelf(async move {
            tokio::task::spawn_blocking(move || shelf.choose(&service, id))
                .await
                .map_err(|e| e.to_string())
        });
    }

    /// Stale results must never become visible, even for a single frame.
    /// When a newer choice arrived, reuse the rows from the completed read.
    pub(crate) fn finish_shelf_read(
        &mut self,
        epoch: u64,
        registry: u64,
        result: Result<Shelf, String>,
    ) -> Option<Result<Shelf, String>> {
        self.player_busy = false;
        let accounts_changed = self.accounts_epoch != epoch;
        let stale = self.registry_epoch != registry || (accounts_changed && self.shelf.is_none());
        let next = self.home_selection.finish(stale);
        if next == Next::Reload {
            self.refresh_player();
            return None;
        }
        let mut shelf = match result {
            Ok(s) => s,
            Err(e) => return Some(Err(e)),
        };
        if accounts_changed && let Some(now) = &self.shelf {
            shelf.accounts = now.accounts.clone();
        }
        if let Next::Focus(id) = next
            && shelf.current().is_none_or(|r| r.instance.id != id)
        {
            if shelf.rows.iter().any(|r| r.instance.id == id) {
                self.focus_from(shelf, id);
            } else {
                self.refresh_player();
            }
            return None;
        }
        if self.home_selection.temporary.is_some()
            && self.home_selection.temporary != shelf.selected
        {
            // The explicitly highlighted installation no longer exists.
            self.home_selection.temporary = None;
        }
        Some(Ok(shelf))
    }

    fn load_shelf(&mut self, task: impl Future<Output = Result<Shelf, String>> + Send + 'static) {
        self.player_busy = true;
        let epoch = self.accounts_epoch;
        let registry_epoch = self.registry_epoch;
        let send = self.send.clone();
        self.runtime.spawn(async move {
            let _ = send.send(Event::Shelf(epoch, registry_epoch, task.await));
        });
    }
}

pub(crate) async fn remember_opened(
    service: &Arc<AppService>,
    target: &str,
    reported: Option<&str>,
    stage: LaunchStage,
    send: &UnboundedSender<Event>,
) {
    if stage != LaunchStage::WindowReady || reported != Some(target) {
        return;
    }
    let service = service.clone();
    let id = target.to_owned();
    // Finish before hiding or exiting the launcher. A failed settings write
    // reports the error without interrupting a running game.
    let result = tokio::task::spawn_blocking(move || {
        service.remember_game_window(&id).map_err(|e| e.message)?;
        Ok::<_, String>(id)
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    let _ = send.send(Event::GameOpened(result));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tokio::sync::mpsc::unbounded_channel;
    use ylmcl_app::AppConfig;
    use ylmcl_contract::{
        CreateInstanceRequest, SelectInstanceRequest, SetVersionSettingsRequest,
        VersionSettingsOverrides,
    };

    #[test]
    fn the_latest_intent_wins_without_losing_a_list_invalidation() {
        let mut pending = Selection::default();
        pending.request("earlier".into(), false, true);
        pending.request("opened".into(), true, true);
        assert_eq!(pending.temporary, None);
        assert_eq!(pending.finish(false), Next::Focus("opened".into()));
        assert_eq!(pending.finish(false), Next::Publish);
        pending.request("a".into(), false, true);
        pending.request("b".into(), false, true);
        assert_eq!(pending.finish(false), Next::Focus("b".into()));
        assert_eq!(pending.temporary.as_deref(), Some("b"));
        pending.reload = true;
        pending.request("opened".into(), true, true);
        assert_eq!(pending.finish(false), Next::Reload);
        assert_eq!(pending.temporary, None);
        assert_eq!(pending.finish(false), Next::Publish);
        pending.request("ignored".into(), false, true);
        assert_eq!(pending.finish(true), Next::Reload);
        assert_eq!(pending.finish(false), Next::Publish);
    }

    #[test]
    fn last_opened_is_an_exact_installation_across_restarts() {
        let temp = tempfile::tempdir().unwrap();
        let cfg = AppConfig {
            data_dir: Some(temp.path().to_owned()),
            ..Default::default()
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let app = Arc::new(AppService::new(cfg.clone()).unwrap());
            let new = || {
                app.create_instance(CreateInstanceRequest::new("山海", "1.21.1"))
                    .unwrap()
                    .id
            };
            let (a, b) = (new(), new());
            assert_ne!(a, b);
            app.select_instance(SelectInstanceRequest {
                instance_id: a.clone(),
            })
            .unwrap();
            app.set_version_settings(SetVersionSettingsRequest {
                instance_id: b.clone(),
                settings: VersionSettingsOverrides {
                    login: Some(VersionLogin::Offline),
                    ..Default::default()
                },
            })
            .unwrap();
            let file = temp.path().join("launcher.json");
            let original = fs::read(&file).unwrap();

            let first = crate::player::shelf(app.clone(), None, None).await.unwrap();
            let picked = first.clone().choose(&app, b.clone());
            assert!(Arc::ptr_eq(&first.rows, &picked.rows));
            assert_eq!(picked.current().unwrap().instance.id, b);
            assert_eq!(picked.login, Ok(Some(VersionLogin::Offline)));
            let refreshed = crate::player::shelf(app.clone(), Some(b.clone()), Some(picked.rows))
                .await
                .unwrap();
            assert_eq!(refreshed.selected.as_ref(), Some(&b));
            assert_eq!(refreshed.login, Ok(Some(VersionLogin::Offline)));
            assert_eq!(
                crate::player::shelf(app.clone(), None, None)
                    .await
                    .unwrap()
                    .selected
                    .as_ref(),
                Some(&a)
            );

            let (send, mut events) = unbounded_channel();
            use LaunchStage::*;
            for stage in [
                CheckingIdentity,
                SelectingJava,
                DownloadingJava,
                StartingProcess,
                WaitingForWindow,
                WindowSlow,
                ExitedBeforeWindow,
            ] {
                remember_opened(&app, &b, Some(&b), stage, &send).await;
            }
            remember_opened(&app, &b, Some(&b), WindowDetectionUnavailable, &send).await;
            remember_opened(&app, &b, None, WindowReady, &send).await;
            remember_opened(&app, &b, Some(&a), WindowReady, &send).await;
            assert!(events.try_recv().is_err());
            assert_eq!(fs::read(&file).unwrap(), original);
            remember_opened(&app, &b, Some(&b), WindowReady, &send).await;
            assert!(matches!(events.try_recv(),Ok(Event::GameOpened(Ok(id))) if id == b));
            assert_eq!(
                app.launcher_state().unwrap().selected_instance_id.as_ref(),
                Some(&b)
            );

            // A removed target cannot dislodge the last valid game.
            let changed = fs::read(&file).unwrap();
            remember_opened(&app, "missing", Some("missing"), WindowReady, &send).await;
            assert!(matches!(events.try_recv(), Ok(Event::GameOpened(Err(_)))));
            assert_eq!(fs::read(&file).unwrap(), changed);
            drop(app);

            let reopened = Arc::new(AppService::new(cfg).unwrap());
            let second = crate::player::shelf(reopened.clone(), None, None)
                .await
                .unwrap();
            assert_eq!(second.current().unwrap().instance.id, b);
            assert_eq!(second.login, Ok(Some(VersionLogin::Offline)));
            remember_opened(&reopened, &a, Some(&a), WindowReady, &send).await;
            assert!(matches!(events.try_recv(),Ok(Event::GameOpened(Ok(id))) if id == a));
            assert_eq!(
                reopened
                    .launcher_state()
                    .unwrap()
                    .selected_instance_id
                    .as_ref(),
                Some(&a)
            );

            // A newer launcher may own the document. Never repair it here.
            let future = br#"{"schema_version":999,"selected_instance_id":"future","extra":true}"#;
            fs::write(&file, future).unwrap();
            remember_opened(&reopened, &b, Some(&b), WindowReady, &send).await;
            assert!(matches!(events.try_recv(), Ok(Event::GameOpened(Err(_)))));
            assert_eq!(fs::read(&file).unwrap(), future);
        })
    }
}
