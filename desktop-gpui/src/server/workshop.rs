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
    pub points: Entity<points::Points>,
    pub extensions: Entity<extensions::Extensions>,
    pub config: Entity<config::Editor>,
    pub maintenance: Entity<maintenance::Plan>,
    pub backups: Entity<backups::Archive>,
    startup: Option<Entity<startup::Editor>>,
}
impl Workshop {
    pub fn attach(&mut self, w: &mut Window, cx: &mut App) {
        if self.window != w.window_handle() {
            self.window = w.window_handle();
            self.config.update(cx, |s, cx| s.rebind(w, cx));
            self.backups.update(cx, |s, cx| s.rebind(w, cx));
            if let Some(startup) = &self.startup {
                startup.update(cx, |s, cx| s.rebind(w, cx));
            }
        }
    }
    pub fn suspend(&self, cx: &mut App) {
        self.points.update(cx, |p, _| p.suspend());
        self.config.update(cx, |e, _| e.conceal());
        self.maintenance.update(cx, |p, _| p.suspend());
    }
    pub fn new(b: Binding, owner: WeakEntity<Workspace>, w: &mut Window, cx: &mut App) -> Self {
        Self {
            window: w.window_handle(),
            points: cx.new(|cx| points::Points::new(b.clone(), owner.clone(), w, cx)),
            extensions: cx.new(|cx| extensions::Extensions::new(b.clone(), owner.clone(), w, cx)),
            config: cx.new(|cx| config::Editor::new(b.clone(), owner.clone(), w, cx)),
            maintenance: cx.new(|cx| maintenance::Plan::new(b.clone(), owner.clone(), w, cx)),
            backups: cx.new(|cx| backups::Archive::new(b, owner, w, cx)),
            startup: None,
        }
    }

    pub fn open_startup(
        &mut self,
        b: Binding,
        svc: Arc<ylmcl_app::AppService>,
        w: &mut Window,
        cx: &mut App,
    ) {
        let view = self
            .startup
            .get_or_insert_with(|| cx.new(|cx| startup::Editor::new(b, svc, w, cx)));
        view.update(cx, |s, cx| s.enter(w, cx));
    }

    pub fn startup_view(&self) -> Option<AnyElement> {
        self.startup.clone().map(IntoElement::into_any_element)
    }
}
fn route(owner: &WeakEntity<Workspace>, tab: Tab, cx: &mut App) {
    let owner = owner.clone();
    cx.defer(move |cx| {
        let _ = owner.update(cx, |s, cx| s.goto(tab, cx));
    })
}
fn title(s: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(18.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}
fn quiet(s: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(13.))
        .text_color(cx.theme().muted_foreground)
        .child(s.into())
}
fn row() -> Div {
    div().flex().flex_wrap().items_center().gap_2()
}
fn group(cx: &App) -> Div {
    div()
        .w_full()
        .min_w_0()
        .py_4()
        .border_b_1()
        .border_color(cx.theme().border)
        .flex()
        .flex_col()
        .gap_3()
}
fn message(s: &Option<Result<String, String>>, cx: &App) -> Div {
    div().children(s.as_ref().map(|r| {
        match r {
            Ok(s) => quiet(s.clone(), cx),
            Err(s) => div()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(s.clone()),
        }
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
