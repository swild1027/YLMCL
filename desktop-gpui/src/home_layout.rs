//! The player home owns an applied arrangement independently of its artwork.
//! The settings draft is never used as the layout of the running workspace.
pub(crate) mod store;
#[cfg(test)]
mod tests;
mod view;

use crate::file_work::FileWork;
use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};
use std::{path::PathBuf, sync::Arc};
use store::{Config, Source};
pub(crate) use store::{Layout, Shelf};
use tokio::{runtime::Handle, task::AbortHandle};
use ylmcl_app::AppService;

static DEFAULT_LAYOUT: Layout = Layout {
    library: true,
    resources: true,
    order: Shelf::Library,
    note: None,
};

pub(crate) enum Event {
    Changed,
    SubscriptionNotRefreshed,
}
impl EventEmitter<Event> for Panel {}

struct Inputs {
    note: Entity<InputState>,
    address: Entity<InputState>,
    window: AnyWindowHandle,
    _changes: [Subscription; 2],
}

struct Fetch {
    abort: AbortHandle,
    _wait: Task<()>,
    automatic: bool,
}
impl Drop for Fetch {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

pub(crate) struct Panel {
    root: PathBuf,
    files: FileWork,
    svc: Arc<AppService>,
    rt: Handle,
    config: Option<Config>,
    draft: Layout,
    expanded: bool,
    inputs: Option<Inputs>,
    working: Option<&'static str>,
    notice: Option<&'static str>,
    error: Option<String>,
    address_error: Option<String>,
    active: bool,
    refreshed: bool,
    fetch: Option<Fetch>,
}

impl Panel {
    pub(crate) fn new(root: PathBuf, files: FileWork, svc: Arc<AppService>, rt: Handle) -> Self {
        Self {
            root,
            files,
            svc,
            rt,
            config: None,
            draft: Layout::default(),
            expanded: false,
            inputs: None,
            working: None,
            notice: None,
            error: None,
            address_error: None,
            active: false,
            refreshed: false,
            fetch: None,
        }
    }

    pub(crate) fn layout(&self) -> &Layout {
        self.config
            .as_ref()
            .map_or(&DEFAULT_LAYOUT, |saved| &saved.layout)
    }

    pub(crate) fn player_mode(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.active == active {
            return;
        }
        self.active = active;
        if !active {
            self.fetch = None;
        } else if self.config.is_none() && self.error.is_none() {
            self.load(cx);
        } else {
            self.auto_refresh(cx);
        }
    }

    pub(crate) fn prepare(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.inputs.is_some() {
            return;
        }
        let note = cx.new(|cx| InputState::new(w, cx).placeholder("给自己留一句话"));
        let address = cx.new(|cx| InputState::new(w, cx).placeholder("https://…/home.json"));
        let changes = [
            cx.subscribe(&note, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe(&address, |s, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    s.address_error = None;
                    cx.notify();
                }
            }),
        ];
        self.inputs = Some(Inputs {
            note,
            address,
            window: w.window_handle(),
            _changes: changes,
        });
        self.sync_draft(true, cx);
    }

    fn sync_draft(&mut self, sync_address: bool, cx: &mut Context<Self>) {
        self.draft = self.layout().clone();
        let Some(form) = &self.inputs else { return };
        let win = form.window;
        let note = form.note.clone();
        let text = self.draft.note.clone().unwrap_or_default();
        let address = match self.config.as_ref().map(|p| &p.source) {
            Some(Source::Subscription { address }) if sync_address => {
                Some((form.address.clone(), address.clone()))
            }
            _ => None,
        };
        cx.defer(move |cx| {
            let _ = win.update(cx, |_, w, cx| {
                note.update(cx, |i, cx| i.set_value(text, w, cx));
                if let Some((input, url)) = address {
                    input.update(cx, |i, cx| i.set_value(url, w, cx));
                }
            });
        });
    }

    fn form_layout(&self, cx: &App) -> Layout {
        let mut draft = self.draft.clone();
        if let Some(form) = &self.inputs {
            let note = form.note.read(cx).value().to_string();
            draft.note = (!note.trim().is_empty()).then_some(note);
        }
        draft
    }

    pub(crate) fn backup_busy(&self) -> bool {
        self.working.is_some()
    }

    pub(crate) fn reload_after_backup(&mut self, cx: &mut Context<Self>) {
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.working.is_some() {
            return;
        }
        self.fetch = None;
        self.working = Some("正在读取首页内容…");
        self.error = None;
        self.notice = None;
        let root = self.root.clone();
        let job = self.files.run(move || store::load(&root));
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.working = None;
                match result {
                    Ok(config) => {
                        s.refreshed = false;
                        s.install(config, true, cx);
                        s.auto_refresh(cx);
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn install(&mut self, next: Config, sync_form: bool, cx: &mut Context<Self>) {
        let changed = self.layout() != &next.layout;
        self.config = Some(next);
        if sync_form {
            self.sync_draft(true, cx);
        }
        if changed {
            cx.emit(Event::Changed);
        }
    }

    fn apply(
        &mut self,
        next: Config,
        description: &'static str,
        automatic: bool,
        cx: &mut Context<Self>,
    ) {
        if self.working.is_some() {
            return;
        }
        let Some(expected) = self.config.clone() else {
            return;
        };
        self.fetch = None;
        self.working = Some("正在应用首页内容…");
        self.error = None;
        self.notice = None;
        let root = self.root.clone();
        let job = self.files.run(move || {
            store::save(&root, &expected, &next)?;
            Ok::<_, String>(next)
        });
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.working = None;
                match result {
                    Ok(config) => {
                        // Don't erase draft edits merely because the saved feed
                        // refreshed while its settings were already open.
                        let sync_form = !automatic || s.form_layout(cx) == *s.layout();
                        s.install(config, sync_form, cx);
                        s.notice = Some(description);
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn choose_local(&mut self, cx: &mut Context<Self>) {
        self.choose_file(None,cx)
    }
    pub(crate) fn choose_file(&mut self,supplied:Option<PathBuf>,cx:&mut Context<Self>){
        if self.working.is_some() {
            return;
        }
        self.working = Some("正在选择主页布局…");
        self.fetch = None;
        self.error = None;
        self.notice = None;
        let picker = crate::intake::select(cx,supplied,PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 ylmcl-home/1 布局文件".into()),
        });
        let files = self.files.clone();
        cx.spawn(async move |view, cx| {
            let selection = picker.await;
            let result = match selection {
                Ok(Some(paths)) => match paths.into_iter().next() {
                    Some(path) => files
                        .run(move || store::read_local(&path))
                        .await
                        .and_then(|r| r)
                        .map(Some),
                    None => Ok(None),
                },
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            };
            let _ = view.update(cx, |s, cx| {
                s.working = None;
                match result {
                    Ok(Some(layout)) => s.apply(
                        Config {
                            layout,
                            source: Source::Local,
                        },
                        "已应用本地布局。",
                        false,
                        cx,
                    ),
                    Ok(None) => s.auto_refresh(cx),
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn auto_refresh(&mut self, cx: &mut Context<Self>) {
        if !self.active || self.refreshed || self.fetch.is_some() || self.working.is_some() {
            return;
        }
        if let Some(Source::Subscription { address }) = self.config.as_ref().map(|s| &s.source) {
            self.subscribe(address.clone(), true, cx);
        }
    }

    fn subscribe(&mut self, address: String, automatic: bool, cx: &mut Context<Self>) {
        if self.working.is_some() {
            return;
        }
        self.fetch = None;
        self.error = None;
        self.address_error = None;
        self.notice = None;
        let svc = self.svc.clone();
        let source = address.clone();
        let request = self.rt.spawn(async move {
            svc.read_workspace_feed(&source)
                .await
                .map_err(|e| e.message)
                .and_then(store::decode)
        });
        let abort = request.abort_handle();
        let wait = cx.spawn(async move |view, cx| {
            let result = request.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.fetch = None;
                s.refreshed = true;
                match result {
                    Ok(layout) => s.apply(
                        Config {
                            layout,
                            source: Source::Subscription { address },
                        },
                        if automatic {
                            "订阅布局已刷新。"
                        } else {
                            "订阅布局已应用。"
                        },
                        automatic,
                        cx,
                    ),
                    Err(e) => {
                        s.address_error = Some(format!("未应用订阅，已保留当前布局。{e}"));
                        if automatic {
                            cx.emit(Event::SubscriptionNotRefreshed);
                        }
                    }
                }
                cx.notify();
            });
        });
        self.fetch = Some(Fetch {
            abort,
            _wait: wait,
            automatic,
        });
        cx.notify();
    }
}
