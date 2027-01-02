//! Navigation only: restoring history reopens UI state, never repeats the
//! command that got there (in particular, never installs or launches again).
use crate::{
    Desktop, Page,
    player::{
        library::Anchor,
        manage::{Manage, ManageBookmark},
        resources::Resources,
    },
};
use gpui_kit::*;
use std::collections::VecDeque;
const LIMIT: usize = 12;
enum EditorVisit {
    Bookmark(Box<ManageBookmark>),
    Session(Entity<Manage>),
}

impl EditorVisit {
    fn capture(view: &Entity<Manage>, cx: &App) -> Self {
        match view.read(cx).bookmark(cx) {
            Some(bookmark) => Self::Bookmark(Box::new(bookmark)),
            None => Self::Session(view.clone()),
        }
    }

    fn instance_id<'a>(&'a self, cx: &'a App) -> &'a str {
        match self {
            Self::Bookmark(bookmark) => bookmark.instance_id(),
            Self::Session(view) => view.read(cx).instance_id(),
        }
    }
}

enum Surface {
    Simple,
    Home(String),
    Settings(crate::settings::Location),
    Library(String, bool, String, Anchor),
    Editor {
        editor: EditorVisit,
        from: Page,
        origin: Point<Pixels>,
        trigger: Option<FocusHandle>,
    },
    Community(Entity<Resources>),
    Tasks {
        job: Option<String>,
        list_offset: Point<Pixels>,
        focus: Option<FocusHandle>,
        from: Page,
        origin: Point<Pixels>,
    },
    Diagnostics(Option<String>, Option<String>),
}
struct Visit {
    page: Page,
    offset: Point<Pixels>,
    surface: Surface,
}
#[derive(Default)]
pub(crate) struct Trail {
    back: VecDeque<Visit>,
    forward: VecDeque<Visit>,
    interrupted: Option<Visit>,
}
impl Trail {
    pub(crate) fn forget_task(&mut self, id: &str) {
        // A navigation bookmark cannot bring a discarded receipt back.
        for visit in self
            .back
            .iter_mut()
            .chain(&mut self.forward)
            .chain(self.interrupted.iter_mut())
        {
            if let Surface::Tasks {
                job, list_offset, ..
            } = &mut visit.surface
                && job.as_deref() == Some(id)
            {
                *job = None;
                visit.offset = *list_offset;
            }
        }
    }
    pub(crate) fn forget_instance(&mut self, id: &str, cx: &App) {
        let retain = |visit: &Visit| match &visit.surface {
            Surface::Editor { editor, .. } => editor.instance_id(cx) != id,
            _ => true,
        };
        self.back.retain(retain);
        self.forward.retain(retain);
        if self.interrupted.as_ref().is_some_and(|v| !retain(v)) {
            self.interrupted = None;
        }
    }
    pub(crate) fn back(&self) -> bool {
        !self.back.is_empty()
    }
    pub(crate) fn forward(&self) -> bool {
        !self.forward.is_empty()
    }
}
impl Desktop {
    /// Parked project pages can hold the receipt for the same task.
    /// Only its exact id can change the pending action on that page.
    pub(crate) fn sync_resource_receipt(
        &self,
        id: &str,
        attempt: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let visits = self
            .trail
            .back
            .iter()
            .chain(&self.trail.forward)
            .chain(&self.trail.interrupted)
            .filter_map(|v| match &v.surface {
                Surface::Community(view) => Some(view),
                _ => None,
            });
        for view in self.resources.iter().chain(visits) {
            if view.read(cx).tracks_delivery(id) {
                view.update(cx, |r, cx| r.sync_delivery(id, attempt, cx));
            }
        }
    }

    fn task_surface(&self, cx: &App) -> Surface {
        let view = self.transfers.as_ref().expect("task visit").read(cx);
        Surface::Tasks {
            job: view.selected_id(),
            list_offset: view.list_offset(),
            focus: self.browse_focus.clone(),
            from: self.browse_return,
            origin: self.browse_scroll,
        }
    }

    /// The operator workspace can itself open task or diagnostic pages.
    /// Keep the player's exact visit apart from either history stack.
    pub(crate) fn resume_player(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Operator {
            return;
        }
        self.player_focus.focus(w, cx);
        if let Some(visit) = self.trail.interrupted.take() {
            self.restore_visit(visit, None, w, cx);
        } else {
            // Its instance may have been removed during the detour.
            self.set_page(Page::Player, cx);
        }
        self.discovery.update(cx, |d, cx| d.bootstrap(cx));
        if self.shelf.is_none() && !self.home_selection.is_reading() {
            self.refresh_player();
        }
        cx.notify();
    }

    fn visit(&self, cx: &App, park: bool) -> Visit {
        let surface = match self.page {
            Page::Settings => self
                .settings_page
                .as_ref()
                .map(|p| Surface::Settings(p.read(cx).location(cx)))
                .unwrap_or(Surface::Simple),
            Page::Player => Surface::Home(self.search.read(cx).value().to_string()),
            Page::Library => Surface::Library(
                self.library_search.read(cx).value().to_string(),
                self.only_favorites,
                self.discovery.read(cx).source_id().into(),
                self.library_rows.anchor(),
            ),
            Page::Manage => Surface::Editor {
                editor: {
                    let view = self.manager.as_ref().expect("editor");
                    if park {
                        // The shell retains this live editor across a role change.
                        EditorVisit::Session(view.clone())
                    } else {
                        EditorVisit::capture(view, cx)
                    }
                },
                from: self.manage_from,
                origin: self.manage_scroll,
                trigger: self.return_focus.clone(),
            },
            Page::Resources => {
                Surface::Community(self.resources.as_ref().expect("resources").clone())
            }
            Page::Transfers => self.task_surface(cx),
            Page::Diagnostics => {
                let (id, record) = self
                    .diagnostics
                    .as_ref()
                    .expect("diagnostics")
                    .read(cx)
                    .location();
                Surface::Diagnostics(id, record)
            }
            _ => Surface::Simple,
        };
        Visit {
            page: self.page,
            offset: self.scroll.offset(),
            surface,
        }
    }
    pub(crate) fn before_page(&mut self, next: Page, cx: &mut Context<Self>) {
        if self.page == next || self.page == Page::Operator {
            return;
        }
        if next == Page::Operator {
            self.trail.interrupted = Some(self.visit(cx, true));
            return;
        }
        self.remember_visit(cx)
    }
    pub(crate) fn remember_visit(&mut self, cx: &App) {
        let from = self.visit(cx, false);
        self.trail.forward.clear();
        if self.trail.back.len() >= LIMIT {
            self.trail.back.pop_front();
        }
        self.trail.back.push_back(from);
    }
    pub(crate) fn history_step(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt;
        if self.page == Page::Operator || w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        let item = if back {
            self.trail.back.pop_back()
        } else {
            self.trail.forward.pop_back()
        };
        let Some(v) = item else { return };
        if let Surface::Editor { editor, .. } = &v.surface
            && self.removing(editor.instance_id(cx))
        {
            if back {
                self.trail.back.push_back(v)
            } else {
                self.trail.forward.push_back(v)
            }
            w.push_notification("这份游戏正在删除，请稍后再试。", cx);
            return;
        }
        let return_instance = if self.page == Page::Manage && v.page == Page::Library {
            self.manager
                .as_ref()
                .map(|m| m.read(cx).instance_id().to_owned())
        } else {
            None
        };
        let current = self.visit(cx, false);
        if back {
            self.trail.forward.push_back(current)
        } else {
            self.trail.back.push_back(current)
        }
        self.restore_visit(v, return_instance, w, cx);
    }

    fn restore_visit(
        &mut self,
        v: Visit,
        return_instance: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from_operator = self.page == Page::Operator;
        self.set_page(v.page, cx);
        match v.surface {
            Surface::Settings(location) => {
                if let Some(p) = &self.settings_page {
                    p.update(cx, |s, cx| s.restore_location(location, w, cx));
                }
            }
            Surface::Home(text) => {
                if self.search.read(cx).value().as_ref() != text {
                    self.search.update(cx, |i, cx| i.set_value(text, w, cx));
                }
                if !from_operator {
                    self.refresh_player()
                }
            }
            Surface::Library(text, only, source, anchor) => {
                self.only_favorites = only;
                self.discovery
                    .update(cx, |d, cx| d.select_source(source, w, cx));
                if self.library_search.read(cx).value().as_ref() != text {
                    self.library_search
                        .update(cx, |i, cx| i.set_value(text, w, cx));
                }
                self.library_rows.restore(anchor);
                if let Some(id) = return_instance {
                    self.restore_library_focus(id, w, cx);
                }
            }
            Surface::Editor {
                editor,
                from,
                origin,
                trigger,
            } => {
                let view = match editor {
                    EditorVisit::Bookmark(bookmark) => self.restore_manager(*bookmark, w, cx),
                    EditorVisit::Session(view) => view,
                };
                view.update(cx, |m, cx| {
                    m.rebind(w, cx);
                    m.focus_back(w, cx);
                });
                self.manager = Some(view);
                self.manage_from = from;
                self.manage_scroll = origin;
                self.return_focus = trigger
            }
            Surface::Community(view) => {
                if let Some(prior) = &self.resources
                    && prior.entity_id() != view.entity_id()
                {
                    prior.update(cx, |view, cx| view.park_catalogue(cx));
                }
                // A parked resource visit was not subscribed to the new
                // library. Restore its own controls, then check the target by ID.
                if let Some(shelf) = self.shelf.as_ref() {
                    view.update(cx, |v, cx| v.refresh_browse_context(shelf, cx));
                }
                self.center_scope = view.read(cx).scope.clone();
                self.resources = Some(view)
            }
            Surface::Tasks {
                job,
                from,
                origin,
                list_offset,
                focus,
            } => {
                let same_route = from_operator && self.browse_return == from;
                self.browse_return = from;
                self.browse_scroll = origin;
                self.browse_focus = focus;
                self.transfers
                    .as_ref()
                    .expect("task history")
                    .update(cx, |t, cx| {
                        if same_route && t.selected_id() == job {
                            t.resume(cx);
                        } else {
                            t.open(job, cx);
                        }
                        t.restore_list_offset(list_offset);
                    });
            }
            Surface::Diagnostics(id, record) => {
                self.diagnostics
                    .as_ref()
                    .expect("diagnostic history")
                    .update(cx, |d, cx| d.restore_location(id, record, w, cx));
            }
            Surface::Simple => self.resume_page(w, cx),
        };
        let scroll = self.scroll.clone();
        w.on_next_frame(move |w, _| {
            scroll.set_offset(v.offset);
            w.refresh()
        });
        cx.notify()
    }
    /// A contextual Back goes to the same entry as the title-bar Back when the
    /// originating page is still on top of the history stack.
    pub(crate) fn return_to_visit(
        &mut self,
        from: Page,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.trail.back.back().is_some_and(|v| v.page == from) {
            self.history_step(true, w, cx);
            true
        } else {
            false
        }
    }
}

#[cfg(all(test, windows, feature = "ui-replay"))]
mod tests {
    use super::{Desktop, Page, Surface, Trail, VecDeque, Visit};
    use gpui_kit::{point, px, size};
    #[gpui_kit::test]
    async fn task_detour_restores_operator_then_original_player_task(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use crate::file_work::FileWork;
        use gpui_kit::{AppContext as _, component::Root, test::TestAppContextExt};
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("profile");
        let svc = std::sync::Arc::new(
            ylmcl_app::AppService::new(ylmcl_app::AppConfig {
                data_dir: Some(data.clone()),
                ..Default::default()
            })
            .unwrap(),
        );
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (settings, prefs) = crate::preferences::Panel::load(data.clone(), rt.handle().clone());
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::navigation::init(cx);
            crate::session_window::init(cx);
            cx.set_global(prefs);
            cx.set_reduce_motion(true);
            crate::view::install_theme(Page::Player, cx);
        });
        let mut desktop = None;
        let win = cx.open_window(size(px(1200.), px(860.)), |w, cx| {
            let settings = cx.new(|_| settings);
            let files = FileWork::Headless(cx.background_executor().clone());
            let view =
                cx.new(|cx| Desktop::new(data, svc, rt.handle().clone(), settings, files, w, cx));
            desktop = Some(view.clone());
            Root::new(view, w, cx)
        });
        let view = desktop.unwrap();
        cx.update_window(win.into(), |_, w, cx| {
            view.update(cx, |d, cx| {
                d.open_transfers(Some("original".into()), cx);
                d.open_operator(w, cx);
                let op = d.operator.as_ref().unwrap().clone();
                assert_eq!(op.read(cx).replay_status(cx)["active"], true);
                d.open_transfers(Some("notification".into()), cx);
                assert_eq!(op.read(cx).replay_status(cx)["active"], false);
                d.return_from_tasks(w, cx);
                assert!(d.page == Page::Operator);
                assert_eq!(op.read(cx).replay_status(cx)["active"], true);
                op.update(cx, |_, cx| cx.emit(crate::server::workspace::ToPlayer));
            })
        })
        .unwrap();
        cx.wait_for(win.into(), std::time::Duration::from_secs(3), |_, cx| {
            let d = view.read(cx);
            d.page == Page::Transfers
                && d.browse_return == Page::Player
                && d.transfers
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .selected_id()
                    .as_deref()
                    == Some("original")
        })
        .await;
    }

    #[test]
    fn discarded_receipt_cannot_reappear_in_any_trail() {
        let sample = |task: &str| Visit {
            page: Page::Transfers,
            offset: point(px(0.), px(-84.)),
            surface: Surface::Tasks {
                job: Some(task.into()),
                from: Page::Player,
                origin: Default::default(),
                list_offset: point(px(0.), px(-260.)),
                focus: None,
            },
        };
        let mut trail = Trail {
            back: VecDeque::from([sample("removed")]),
            forward: VecDeque::from([sample("live")]),
            interrupted: Some(sample("removed")),
        };
        trail.forget_task("removed");
        for visit in [
            trail.back.front().unwrap(),
            trail.interrupted.as_ref().unwrap(),
        ] {
            assert!(matches!(visit.surface, Surface::Tasks { job: None, .. }));
            assert_eq!(visit.offset.y, px(-260.));
        }
        assert!(
            matches!(&trail.forward.front().unwrap().surface,Surface::Tasks{job:Some(id),..} if id=="live")
        );
    }
}
