//! A local workshop is bound to one verified manager registration. Never
//! construct server paths or perform config/backup writes in the UI.
mod backups;
mod config;
mod document;
mod extensions;
mod handoff;
mod maintenance;
mod points;
mod startup;
use super::{
    decode,
    workspace::{Tab, Workspace},
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
    },
    prelude::FluentBuilder as _,
    *,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};
use tokio::runtime::Handle;
use ylmcl_desktop_host::suite::request;
#[derive(Clone)]
pub(super) struct Binding {
    data: PathBuf,
    id: String,
    caption: String,
    rt: Handle,
}
impl Binding {
    pub(super) fn new(data: PathBuf, id: String, caption: String, rt: Handle) -> Self {
        Self {
            data,
            id,
            caption,
            rt,
        }
    }
    pub(super) fn caption(&self) -> &str {
        &self.caption
    }
    pub(super) fn profile(&self) -> &std::path::Path {
        &self.data
    }
    fn call<T: DeserializeOwned>(&self, op: &str, mut args: Value) -> Result<T, String> {
        let o = args.as_object_mut().ok_or("管理器参数无效")?;
        o.insert("op".into(), op.into());
        o.insert("id".into(), self.id.clone().into());
        decode(request(&self.data, args)?, op)
    }
    pub(super) async fn get<T: DeserializeOwned + Send + 'static>(
        self,
        op: &'static str,
        args: Value,
    ) -> Result<T, String> {
        let rt = self.rt.clone();
        rt.spawn_blocking(move || self.call(op, args))
            .await
            .map_err(|e| e.to_string())?
    }
}
pub(super) struct Workshop {
    window: AnyWindowHandle,
    owner: WeakEntity<Workspace>,
    points: Option<Entity<points::Points>>,
    extensions: Option<Entity<extensions::Extensions>>,
    config: Option<Entity<config::Editor>>,
    maintenance: Option<Entity<maintenance::Plan>>,
    backups: Option<Entity<backups::Archive>>,
    startup: Option<Entity<startup::Editor>>,
}
impl Workshop {
    fn attach(&mut self, w: &mut Window, cx: &mut App) {
        if self.window != w.window_handle() {
            self.window = w.window_handle();
            if let Some(config) = &self.config {
                config.update(cx, |s, cx| s.rebind(w, cx));
            }
            if let Some(backups) = &self.backups {
                backups.update(cx, |s, cx| s.rebind(w, cx));
            }
            if let Some(startup) = &self.startup {
                startup.update(cx, |s, cx| s.rebind(w, cx));
            }
        }
    }
    pub(super) fn receive_material(
        &self,
        path: &std::path::Path,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        self.backups
            .as_ref()
            .is_some_and(|v| v.update(cx, |s, cx| s.receive_material(path, w, cx)))
    }
    pub(super) fn receive_extension(&self, id: &str, path: PathBuf, cx: &mut App) -> bool {
        self.extensions
            .as_ref()
            .is_some_and(|view| view.update(cx, |s, cx| s.dropped(id, path, cx)))
    }
    pub fn suspend(&self, cx: &mut App) {
        if let Some(points) = &self.points {
            points.update(cx, |p, _| p.suspend());
        }
        if let Some(config) = &self.config {
            config.update(cx, |e, _| e.conceal());
        }
        if let Some(maintenance) = &self.maintenance {
            maintenance.update(cx, |p, _| p.suspend());
        }
    }

    pub fn resume_view(&mut self, tab: Tab, w: &mut Window, cx: &mut App) {
        self.attach(w, cx);
        if tab == Tab::Config
            && let Some(config) = &self.config
        {
            config.update(cx, |e, cx| e.enter(w, cx));
        }
    }
    pub fn new(owner: WeakEntity<Workspace>, w: &Window) -> Self {
        Self {
            window: w.window_handle(),
            owner,
            points: None,
            extensions: None,
            config: None,
            maintenance: None,
            backups: None,
            startup: None,
        }
    }

    pub fn open(
        &mut self,
        tab: Tab,
        b: Binding,
        linked: Option<&Value>,
        svc: Arc<ylmcl_app::AppService>,
        w: &mut Window,
        cx: &mut App,
    ) {
        self.attach(w, cx);
        let owner = &self.owner;
        match tab {
            Tab::Setup => self
                .startup
                .get_or_insert_with(|| cx.new(|cx| startup::Editor::new(b, svc, w, cx)))
                .update(cx, |s, cx| s.enter(w, cx)),
            Tab::Points => self
                .points
                .get_or_insert_with(|| cx.new(|cx| points::Points::new(b, owner.clone(), w, cx)))
                .update(cx, |s, cx| s.load(w, cx)),
            Tab::Extensions => self
                .extensions
                .get_or_insert_with(|| {
                    cx.new(|cx| extensions::Extensions::new(b, owner.clone(), w, cx))
                })
                .update(cx, |s, cx| {
                    if let Some(id) = linked.and_then(|v| v["id"].as_str()) {
                        s.target(id, w, cx);
                    }
                    s.load(cx);
                }),
            Tab::Config => self
                .config
                .get_or_insert_with(|| cx.new(|cx| config::Editor::new(b, owner.clone(), w, cx)))
                .update(cx, |s, cx| s.enter(w, cx)),
            Tab::Changes => self
                .maintenance
                .get_or_insert_with(|| cx.new(|cx| maintenance::Plan::new(b, owner.clone(), w, cx)))
                .update(cx, |s, cx| {
                    let target = |kind| {
                        linked
                            .filter(|v| v["kind"] == kind)
                            .and_then(|v| v["id"].as_str())
                            .map(str::to_owned)
                    };
                    s.expect_draft(target("draft"));
                    s.load_record(target("maintenance"), w, cx);
                }),
            Tab::Backups => self
                .backups
                .get_or_insert_with(|| cx.new(|cx| backups::Archive::new(b, owner.clone(), w, cx)))
                .update(cx, |s, cx| {
                    if let Some(id) = linked.and_then(|v| v["id"].as_str()) {
                        s.target(id.into());
                    }
                    s.load(w, cx);
                }),
            _ => {}
        }
    }

    pub fn view(&self, tab: Tab) -> Option<AnyElement> {
        match tab {
            Tab::Setup => self.startup.clone().map(IntoElement::into_any_element),
            Tab::Points => self.points.clone().map(IntoElement::into_any_element),
            Tab::Extensions => self.extensions.clone().map(IntoElement::into_any_element),
            Tab::Config => self.config.clone().map(IntoElement::into_any_element),
            Tab::Changes => self.maintenance.clone().map(IntoElement::into_any_element),
            Tab::Backups => self.backups.clone().map(IntoElement::into_any_element),
            _ => None,
        }
    }
}
fn route(owner: &WeakEntity<Workspace>, tab: Tab, cx: &mut App) {
    let owner = owner.clone();
    cx.defer(move |cx| {
        let _ = owner.update(cx, |s, cx| s.goto(tab, cx));
    })
}
fn title(s: impl Into<SharedString>) -> Div {
    crate::ui::section(s)
}
fn quiet(s: impl Into<SharedString>, cx: &App) -> Div {
    crate::ui::note(s, cx)
}
fn row() -> Div {
    crate::ui::row().flex_wrap()
}
fn group(_cx: &App) -> Div {
    crate::ui::column().w_full().pt_1().pb_4()
}
fn message(s: &Option<Result<String, String>>, cx: &App) -> Div {
    div().children(s.as_ref().map(|value| match value {
        Ok(text) => crate::ui::message(text.clone(), false, cx),
        Err(text) => crate::ui::message(text.clone(), true, cx),
    }))
}
fn moment(sec: u64) -> String {
    crate::diagnostics::time(sec.saturating_mul(1000))
}
fn intent() -> String {
    // World-point captures require the same 16-byte lowercase hex intent as
    // the signed console. Hyphenated UUIDs work for maintenance, not capture.
    uuid::Uuid::new_v4().simple().to_string()
}
