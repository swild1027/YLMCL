use super::{
    workspace::{Tab, Workspace},
    *,
};
use crate::picker::{self, Choice, Confirm, Field, Picker};
use gpui_kit::{
    assets::IconName as Glyph,
    component::{
        ActiveTheme, Disableable, Icon,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{future::Future, time::Duration};
use tokio::{runtime::Handle, task::AbortHandle};
use ylmcl_contract::{GameCatalogRequest, GameReleaseChannel as Channel, GameVersionEntry};
use ylmcl_desktop_host::suite_creation;

mod create;
mod extensions;
pub(super) use extensions::Target as ExtensionTarget;
mod feed;
mod packs;
mod tasks;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Create,
    Tasks,
    Resources,
}

/// One UI observer for the server library's global acquisition routes. The
/// launcher runtime and signed manager, not this entity, own admitted jobs.
pub(super) struct Intake {
    data: PathBuf,
    service: Arc<AppService>,
    runtime: Handle,
    owner: WeakEntity<Workspace>,
    window: AnyWindowHandle,
    page: Option<Page>,
    task: Option<AbortHandle>,
    read_id: u64,
    waiting: bool,
    writing: bool,
    issue: Option<String>,
    timer: Option<Task<()>>,
    games: Option<Vec<GameVersionEntry>>,
    create: create::Form,
    packs: packs::Packs,
    catalog_back: FocusHandle,
    catalog_list_focus: FocusHandle,
    tasks: tasks::Tasks,
    extensions: extensions::Explorer,
    _bindings: Vec<Subscription>,
}

impl Intake {
    pub(super) fn new(
        data: PathBuf,
        service: Arc<AppService>,
        runtime: Handle,
        owner: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (create, mut bindings) = create::Form::new(window, cx);
        let (packs, pack_bindings) = packs::Packs::new(window, cx);
        bindings.extend(pack_bindings);
        let (extensions, extension_bindings) =
            extensions::Explorer::new(runtime.clone(), window, cx);
        bindings.extend(extension_bindings);
        Self {
            data,
            service,
            runtime,
            owner,
            window: window.window_handle(),
            page: None,
            task: None,
            read_id: 0,
            waiting: false,
            writing: false,
            timer: None,
            games: None,
            issue: None,
            create,
            packs,
            catalog_back: cx.focus_handle(),
            catalog_list_focus: cx.focus_handle(),
            tasks: Default::default(),
            extensions,
            _bindings: bindings,
        }
    }

    pub(super) fn show(&mut self, page: Option<Page>, cx: &mut Context<Self>) {
        if page == self.page {
            return;
        }
        self.stop_read();
        self.packs.suspend(cx);
        self.extensions.suspend(cx);
        self.clear_extension_art(cx);
        self.create.close(cx);
        self.issue = None;
        self.page = page;
        match page {
            Some(Page::Create) => self.load_creation(cx),
            Some(Page::Tasks) => self.refresh_tasks(cx),
            Some(Page::Resources) => self.enter_extensions(cx),
            None => {}
        }
        cx.notify();
    }

    pub(super) fn bind_window(&mut self, w: &Window, cx: &mut Context<Self>) {
        let window = w.window_handle();
        if self.window != window {
            // A game can park the native window without dropping this
            // workspace. Retain the draft and history, not the old callback.
            self.show(None, cx);
            self.window = window;
        }
    }

    fn stop_read(&mut self) {
        self.read_id += 1;
        self.timer = None;
        self.waiting = false;
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }

    fn load<T: Send + 'static>(
        &mut self,
        work: impl Future<Output = Result<T, String>> + Send + 'static,
        accept: impl FnOnce(&mut Self, Result<T, String>, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.stop_read();
        self.waiting = true;
        let id = self.read_id;
        let window = self.window;
        let task = self.runtime.spawn(work);
        self.task = Some(task.abort_handle());
        cx.spawn(async move |entity, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = window.update(cx, |_, w, cx| {
                let _ = entity.update(cx, |s, cx| {
                    if s.read_id == id {
                        s.waiting = false;
                        s.task = None;
                        accept(s, result, w, cx);
                    }
                });
            });
        })
        .detach();
    }

    fn go(&self, tab: Tab, cx: &mut Context<Self>) {
        // The owner may suspend this entity during a route change; finish the
        // current entity update before handing navigation back to the shell.
        let owner = self.owner.clone();
        cx.defer(move |cx| {
            let _ = owner.update(cx, |s, cx| {
                if s.is_open() {
                    s.goto(tab, cx);
                }
            });
        });
    }

    fn write_creation(&mut self, req: Value, starts_creation: bool, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        self.writing = true;
        self.issue = None;
        if self.page == Some(Page::Tasks) {
            self.stop_read();
        }
        let data = self.data.clone();
        let service = self.service.clone();
        let task = self
            .runtime
            .spawn(suite_creation::handle(service, data, req));
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.writing = false;
                match r {
                    Ok(_) if starts_creation => {
                        s.create.accepted = false;
                        if s.page == Some(Page::Create) {
                            s.go(Tab::Tasks, cx);
                        }
                    }
                    Ok(_) => {}
                    Err(e) => s.issue = Some(e),
                }
                if s.page == Some(Page::Tasks) {
                    s.refresh_tasks(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Drop for Intake {
    fn drop(&mut self) {
        self.stop_read();
    }
}

fn back(id: &'static str, label: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .icon(Icon::from(Glyph::ArrowLeft))
        .label(label)
}

fn subtitle(text: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(18.))
        .child(text.into())
}

fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(14.))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

fn panel(cx: &App) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded(px(8.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().secondary)
}

fn error(id: &'static str, text: &str, cx: &App) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Alert)
        .aria_label(text.to_owned())
        .text_color(cx.theme().danger)
        .child(text.to_owned())
}

async fn official_versions(service: &AppService) -> Result<Vec<GameVersionEntry>, String> {
    service
        .game_catalog(GameCatalogRequest::default())
        .await
        .map(|snapshot| snapshot.versions)
        .map_err(|e| e.message)
}

fn version_fact(v: &GameVersionEntry) -> String {
    let channel = if v.channel == Channel::Snapshot {
        "快照 / 测试版"
    } else {
        "正式版"
    };
    let date = chrono::DateTime::parse_from_rfc3339(&v.released)
        .ok()
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%Y/%m/%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| v.released.clone());
    if date.is_empty() {
        channel.into()
    } else {
        format!("{channel} · 发布于 {date}")
    }
}

fn version_choices<'a>(rows: impl IntoIterator<Item = &'a GameVersionEntry>) -> Vec<Choice> {
    rows.into_iter()
        .map(|v| Choice::new(&v.id, &v.id, version_fact(v)))
        .collect()
}

impl Render for Intake {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.page == Some(Page::Resources) {
            return self.extension_view(cx).into_any_element();
        }
        let pack_browse = self.browsing_packs();
        div()
            .id("operator-intake-body")
            .when(self.page == Some(Page::Create), |d| {
                d.flex_1()
                    .min_h_0()
                    .when(!pack_browse, |d| d.overflow_y_scroll())
            })
            .flex()
            .flex_col()
            .gap_4()
            .pb_5()
            .child(
                div().flex().child(
                    back("back-to-server-library", "返回我的服务器")
                        .on_click(cx.listener(|s, _, _, cx| s.go(Tab::Library, cx))),
                ),
            )
            .children(
                self.issue
                    .as_ref()
                    .map(|e| error("creation-action-issue", e, cx)),
            )
            .child(match self.page {
                Some(Page::Create) => self.creation_view(cx),
                Some(Page::Tasks) => self.task_view(cx),
                Some(Page::Resources) | None => div(),
            })
            .into_any_element()
    }
}
