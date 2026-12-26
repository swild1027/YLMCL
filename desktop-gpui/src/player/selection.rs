//! Card choices live only in the current window. A confirmed game window
//! is the only launcher event that changes the saved choice.
use super::Shelf;
use crate::{Desktop, Event};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;
use ylmcl_app::AppService;
use ylmcl_contract::{GetVersionSettingsRequest, LaunchStage, VersionLogin};

#[derive(Clone, Copy, Default)]
pub(crate) struct ReadStamp {
    accounts: u64,
    registry: u64,
}

#[derive(Default)]
pub(crate) struct Selection {
    epoch: ReadStamp,
    reading: bool,
    temporary: Option<String>,
    // Launch and process observation are serialized, card clicks are not.
    // A card picked during play is a preview until this session ends.
    picked_after_launch: bool,
    pub(super) window_seen: bool,
    return_to: Option<String>,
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
    pub(crate) fn accounts_changed(&mut self) {
        self.epoch.accounts += 1;
    }

    pub(crate) fn is_reading(&self) -> bool {
        self.reading
    }

    pub(crate) fn launch_started(&mut self) {
        self.window_seen = false;
        self.return_to = None;
        self.picked_after_launch = false;
    }

    pub(crate) fn removed(&mut self, id: &str) {
        self.epoch.registry += 1;
        if self.return_to.as_deref() == Some(id) {
            self.return_to = None;
        }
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
    // When no game has ever been launched the first visible row is the
    // fallback. A copy sorting ahead of it must not change the play target.
    pub(crate) fn refresh_after_copy(&mut self) {
        if self.home_selection.temporary.is_none()
            && self.home_selection.next_focus.is_none()
            && let Some(shelf) = &self.shelf
            && shelf.selected.is_none()
        {
            self.home_selection.temporary = shelf.current().map(|row| row.instance.id.clone());
        }
        self.refresh_player();
    }
    pub(crate) fn refresh_player(&mut self) {
        if self.home_selection.is_reading() {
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
        self.home_selection.picked_after_launch = true;
        self.focus_game(id, false);
    }

    pub(crate) fn note_window(&mut self, saved: Option<String>) {
        if !self.game_launch.active() {
            return;
        }
        self.home_selection.window_seen = true;
        if let Some(id) = saved
            && self.game_launch.game() == Some(&id)
        {
            self.home_selection.return_to = Some(id.clone());
            if !self.home_selection.picked_after_launch || self.home_selection.temporary.is_none() {
                self.focus_game(id, true);
            }
        }
    }

    // A delayed shelf read can still carry the pre-launch selection. Route
    // the confirmed id through the same queue as normal card changes so the
    // displayed game and its account override always change together.
    pub(crate) fn finish_home_session(&mut self) {
        if let Some(id) = self.home_selection.return_to.take()
            && self.game_launch.game() == Some(&id)
        {
            self.focus_game(id, true);
        }
    }

    fn focus_game(&mut self, id: String, opened: bool) {
        self.home_selection
            .request(id.clone(), opened, self.home_selection.is_reading());
        if self.home_selection.is_reading() {
            return;
        }
        let Some(shelf) = self.shelf.as_ref() else {
            self.refresh_player();
            return;
        };
        if shelf.selected.as_ref() == Some(&id) {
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
        stamp: ReadStamp,
        result: Result<Shelf, String>,
    ) -> Option<Result<Shelf, String>> {
        self.home_selection.reading = false;
        let accounts_changed = self.home_selection.epoch.accounts != stamp.accounts;
        let stale = self.home_selection.epoch.registry != stamp.registry
            || (accounts_changed && self.shelf.is_none());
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
            && shelf.selected.as_ref() != Some(&id)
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
        self.home_selection.reading = true;
        let stamp = self.home_selection.epoch;
        let send = self.send.clone();
        self.runtime.spawn(async move {
            let _ = send.send(Event::Shelf(stamp, task.await));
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

#[cfg(all(test, feature = "headless-ui"))]
#[gpui_kit::test]
async fn confirmed_game_returns_after_the_temporary_preview_and_survives_restart(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::{Page, file_work::FileWork};
    use gpui_kit::{
        AppContext as _, SharedString,
        component::Root,
        px, size,
        test::{TestAppContextExt, TestWindowExt},
    };
    use std::time::Duration;
    use ylmcl_app::AppConfig;
    use ylmcl_contract::{CreateInstanceRequest, SelectInstanceRequest};

    let scratch = tempfile::tempdir().unwrap();
    let data = scratch.path().join("profile");
    let cfg = AppConfig {
        data_dir: Some(data.clone()),
        ..Default::default()
    };
    let app = Arc::new(AppService::new(cfg.clone()).unwrap());
    let add = |name: &str| {
        app.create_instance(CreateInstanceRequest::new(name, "1.21.1"))
            .unwrap()
            .id
    };
    let (a, b, previous) = (add("龙珠"), add("GTNH"), add("山谷"));
    app.select_instance(SelectInstanceRequest {
        instance_id: previous,
    })
    .unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let handle = rt.handle().clone();
    let shelf = rt
        .block_on(crate::player::shelf(app.clone(), None, None))
        .unwrap();
    let (settings, prefs) = crate::preferences::Panel::load(data.clone(), handle.clone());
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        crate::session_window::init(cx);
        cx.set_global(prefs);
        cx.set_reduce_motion(true);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut handle = None;
    let window = cx.open_window(size(px(1200.), px(920.)), |w, cx| {
        let settings = cx.new(|_| settings);
        let files = FileWork::Headless(cx.background_executor().clone());
        let view = cx.new(|cx| {
            let mut d = Desktop::new(
                data,
                app.clone(),
                rt.handle().clone(),
                settings,
                files,
                w,
                cx,
            );
            d.shelf = Some(shelf);
            assert!(d.game_launch.begin(a.clone(), "fixture".into()));
            d.home_selection.launch_started();
            d.game_launch.status("游戏窗口已出现".into());
            d
        });
        handle = Some(view.clone());
        Root::new(view, w, cx)
    });
    let view = handle.unwrap();
    let limit = Duration::from_secs(6);
    let card = SharedString::from(format!("choose-{b}"));
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find(card.clone())
            .is_some_and(|el| el.disabled() != Some(true))
    })
    .await;
    // Complete the actual settings write, but hold its notification at the
    // event boundary until the next pointer action is already in flight.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    rt.block_on(remember_opened(
        &app,
        &a,
        Some(&a),
        LaunchStage::WindowReady,
        &tx,
    ));
    let event = rx.try_recv().unwrap();
    assert!(matches!(&event, Event::GameOpened(Ok(id)) if id==&a));
    cx.update_window(window.into(), |_, w, cx| {
        w.click(card, cx);
        assert!(view.read(cx).home_selection.picked_after_launch);
        view.read(cx).send.send(event).unwrap();
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |_, cx| {
        let d = view.read(cx);
        d.home_selection.window_seen
            && !d.home_selection.is_reading()
            && d.shelf
                .as_ref()
                .and_then(|s| s.current())
                .is_some_and(|r| r.instance.id == b)
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("play").disabled(), Some(true));
        assert_eq!(w.find("play").label(), Some("其他游戏已打开"));
        assert!(
            w.find("home-launch-status")
                .label()
                .unwrap()
                .contains("龙珠")
        );
        let d = view.read(cx);
        assert_eq!(d.home_selection.temporary.as_ref(), Some(&b));
        d.send
            .send(Event::GameDone(Ok("游戏会话已结束".into())))
            .unwrap();
        d.send.send(Event::RefreshShelf).unwrap();
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |w, cx| {
        let d = view.read(cx);
        !d.game_launch.active()
            && !d.home_selection.is_reading()
            && w.try_find("play")
                .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, _, cx| {
        let d = view.read(cx);
        assert!(d.home_selection.temporary.is_none());
        assert_eq!(d.shelf.as_ref().unwrap().selected.as_ref(), Some(&a));
    })
    .unwrap();
    // No explicit refresh this time. A card read is still in flight when
    // the same, already saved game exits. Never publish that older choice.
    cx.update_window(window.into(), |_, _, cx| {
        view.update(cx, |d, _| {
            assert!(d.game_launch.begin(a.clone(), "repeat".into()));
            d.home_selection.launch_started();
            d.note_window(Some(a.clone()));
            d.preview_game(b.clone());
            assert!(d.home_selection.is_reading());
            d.finish_home_session();
            d.game_launch.finish("游戏已退出".into());
        });
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |_, cx| {
        !view.read(cx).home_selection.is_reading()
    })
    .await;
    cx.update_window(window.into(), |_, _, cx| {
        view.update(cx, |d, _| {
            assert_eq!(d.shelf.as_ref().unwrap().selected.as_ref(), Some(&a));
            // A later preview belongs to the player. A failed launch must
            // never replay the previous session's successful receipt.
            d.preview_game(b.clone());
        });
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |_, cx| {
        !view.read(cx).home_selection.is_reading()
    })
    .await;
    cx.update_window(window.into(), |_, _, cx| {
        view.update(cx, |d, _| {
            assert!(d.game_launch.begin(b.clone(), "failed".into()));
            d.home_selection.launch_started();
            d.finish_home_session();
            d.game_launch.finish("启动失败".into());
        });
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |_, cx| {
        !view.read(cx).home_selection.is_reading()
    })
    .await;
    cx.update_window(window.into(), |_, _, cx| {
        let d = view.read(cx);
        assert_eq!(d.shelf.as_ref().unwrap().selected.as_ref(), Some(&b));
    })
    .unwrap();
    let reopened = Arc::new(AppService::new(cfg).unwrap());
    let new_shelf = rt
        .block_on(crate::player::shelf(reopened, None, None))
        .unwrap();
    assert_eq!(new_shelf.current().unwrap().instance.id, a);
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
