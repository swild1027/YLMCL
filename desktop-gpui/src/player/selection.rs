//! Home shows a choice for this window. Only a confirmed game window or
//! an explicit “设为首页” replaces the persisted default.
use super::Shelf;
use crate::{Desktop, Event};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;
use ylmcl_app::AppService;
use ylmcl_contract::{GetVersionSettingsRequest, LaunchStage, SelectInstanceRequest, VersionLogin};

pub(crate) enum Choice {
    Preview(String),
    Save(String),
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
    pub(crate) fn refresh_player(&mut self, id: Option<String>) {
        if self.player_busy {
            if id.is_some() || self.player_pending.is_none() {
                self.player_pending = Some(id);
            }
            return;
        }
        let choice = match id {
            Some(id) => {
                self.player_preview = None;
                Some(Choice::Save(id))
            }
            None => self.player_preview.clone().map(Choice::Preview),
        };
        let service = self.service.clone();
        let previous = self.shelf.as_ref().map(|s| s.rows.clone());
        self.load_shelf(super::shelf(service, choice, previous));
    }

    pub(crate) fn preview_game(&mut self, id: String) {
        self.player_preview = Some(id.clone());
        self.focus_game(id);
    }

    pub(crate) fn show_opened_game(&mut self, id: String) {
        // An older choice queued before the game became visible cannot
        // overwrite the just-recorded window when that read finishes.
        self.player_preview = None;
        self.player_pending = None;
        if self.player_busy
            || self
                .shelf
                .as_ref()
                .is_some_and(|s| s.selected.as_ref() != Some(&id))
        {
            self.focus_game(id);
        }
    }

    fn focus_game(&mut self, id: String) {
        if !self.player_busy
            && let Some(shelf) = &self.shelf
            && shelf.rows.iter().any(|row| row.instance.id == id)
        {
            let shelf = shelf.clone();
            let service = self.service.clone();
            self.load_shelf(async move {
                tokio::task::spawn_blocking(move || shelf.choose(&service, id))
                    .await
                    .map_err(|e| e.to_string())
            });
        } else {
            // New installs and external registry changes need a fresh list.
            self.refresh_player(None);
        }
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
    // On platforms without the Windows observer the only available
    // observation is a supervised live process. Never treat a timeout,
    // a download, a request or an early exit as a visible game.
    let opened = stage == LaunchStage::WindowReady
        || (!cfg!(windows) && stage == LaunchStage::WindowDetectionUnavailable);
    if !opened || reported != Some(target) {
        return;
    }
    let service = service.clone();
    let id = target.to_owned();
    // Complete before hiding/exiting the launcher. A missing instance or a
    // settings write error must not stop or invalidate a running game.
    let result = tokio::task::spawn_blocking(move || {
        let current = service.launcher_state().map_err(|e| e.message)?;
        if current.selected_instance_id.as_ref() != Some(&id) {
            service
                .select_instance(SelectInstanceRequest {
                    instance_id: id.clone(),
                })
                .map_err(|e| e.message)?;
        }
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
        CreateInstanceRequest, SetVersionSettingsRequest, VersionSettingsOverrides,
    };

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
            let refreshed = crate::player::shelf(
                app.clone(),
                Some(Choice::Preview(b.clone())),
                Some(picked.rows),
            )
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
            #[cfg(windows)]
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
