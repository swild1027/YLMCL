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
}
impl Trail {
    pub(crate) fn forget_instance(&mut self, id: &str, cx: &App) {
        let retain = |visit: &Visit| match &visit.surface {
            Surface::Editor { editor, .. } => editor.instance_id(cx) != id,
            _ => true,
        };
        self.back.retain(retain);
        self.forward.retain(retain);
    }
    pub(crate) fn back(&self) -> bool {
        !self.back.is_empty()
    }
    pub(crate) fn forward(&self) -> bool {
        !self.forward.is_empty()
    }
}
impl Desktop {
    fn visit(&self, cx: &App) -> Visit {
        let surface = match self.page {
            Page::Player => Surface::Home(self.search.read(cx).value().to_string()),
            Page::Library => Surface::Library(
                self.library_search.read(cx).value().to_string(),
                self.only_favorites,
                self.discovery.read(cx).source_id().into(),
                self.library_rows.anchor(),
            ),
            Page::Manage => Surface::Editor {
                editor: EditorVisit::capture(self.manager.as_ref().expect("editor"), cx),
                from: self.manage_from,
                origin: self.manage_scroll,
                trigger: self.return_focus.clone(),
            },
            Page::Resources => {
                Surface::Community(self.resources.as_ref().expect("resources").clone())
            }
            Page::Transfers => Surface::Tasks {
                job: self
                    .transfers
                    .as_ref()
                    .and_then(|t| t.read(cx).selected_id()),
                from: self.browse_return,
                origin: self.browse_scroll,
            },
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
        if self.page == next || self.page == Page::Operator || next == Page::Operator {
            return;
        }
        self.remember_visit(cx)
    }
    pub(crate) fn remember_visit(&mut self, cx: &App) {
        let from = self.visit(cx);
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
        let return_instance = if self.page == Page::Manage && v.page == Page::Library {
            self.manager
                .as_ref()
                .map(|m| m.read(cx).instance_id().to_owned())
        } else {
            None
        };
        let current = self.visit(cx);
        if back {
            self.trail.forward.push_back(current)
        } else {
            self.trail.back.push_back(current)
        }
        self.set_page(v.page, cx);
        match v.surface {
            Surface::Home(text) => {
                self.search.update(cx, |i, cx| i.set_value(text, w, cx));
                self.refresh_player(None)
            }
            Surface::Library(text, only, source, anchor) => {
                self.only_favorites = only;
                self.discovery
                    .update(cx, |d, cx| d.select_source(source, w, cx));
                self.library_search
                    .update(cx, |i, cx| i.set_value(text, w, cx));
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
                self.center_scope = view.read(cx).scope.clone();
                self.resources = Some(view)
            }
            Surface::Tasks { job, from, origin } => {
                self.browse_return = from;
                self.browse_scroll = origin;
                self.browse_focus = None;
                self.transfers
                    .as_ref()
                    .expect("task history")
                    .update(cx, |t, cx| t.open(job, cx))
            }
            Surface::Diagnostics(id, record) => {
                self.diagnostics
                    .as_ref()
                    .expect("diagnostic history")
                    .update(cx, |d, cx| d.restore_location(id, record, w, cx));
            }
            Surface::Simple => match self.page {
                Page::Java => self.open_java(w, cx),
                Page::Catalog => self
                    .catalog
                    .as_ref()
                    .expect("catalog")
                    .update(cx, |c, cx| c.enter(w, cx)),
                _ => {}
            },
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
