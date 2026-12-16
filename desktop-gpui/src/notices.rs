//! Player-workspace subscription state. Reads start from lifecycle/input
//! events, not render; only the small settings entity observes their results.
mod feed;
pub(crate) mod store;
#[cfg(test)]
mod tests;
mod view;

use crate::file_work::FileWork;
use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use store::Settings;
use tokio::{runtime::Handle, task::AbortHandle};
use ylmcl_app::AppService;

const SOON: Duration = Duration::from_millis(3500);
const INTERVAL: Duration = Duration::from_secs(4 * 3600);

pub(crate) struct Fresh(pub SharedString);
impl EventEmitter<Fresh> for Panel {}

struct Field {
    input: Entity<InputState>,
    window: AnyWindowHandle,
    _changed: Subscription,
}

struct Request {
    automatic: bool,
    abort: AbortHandle,
    _finish: Task<()>,
}
impl Drop for Request {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

pub(crate) struct Panel {
    pub(crate) official: Option<Entity<crate::releases::Panel>>,
    data: PathBuf,
    service: Arc<AppService>,
    runtime: Handle,
    files: FileWork,
    prefs: Option<Settings>,
    field: Option<Field>,
    report: Option<(feed::Report, String)>,
    info: Option<String>,
    error: Option<String>,
    address_error: Option<String>,
    reading: bool,
    saving: bool,
    expanded: bool,
    publisher_help: bool,
    in_player: bool,
    check_after: Option<Instant>,
    timer: Option<Task<()>>,
    request: Option<Request>,
}

impl Panel {
    pub(crate) fn new(
        data: PathBuf,
        service: Arc<AppService>,
        runtime: Handle,
        files: FileWork,
    ) -> Self {
        Self {
            data,
            service,
            runtime,
            files,
            official:None,
            prefs: None,
            field: None,
            report: None,
            info: None,
            error: None,
            address_error: None,
            reading: false,
            saving: false,
            expanded: true,
            publisher_help:false,
            in_player: false,
            check_after: None,
            timer: None,
            request: None,
        }
    }

    pub(crate) fn prepare(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.field.is_some() {
            return;
        }
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("https://…/notices.json"));
        if let Some(settings) = &self.prefs {
            input.update(cx, |i, cx| i.set_value(settings.feed.clone(), w, cx));
        }
        let changed = cx.subscribe(&input, |s, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                s.address_error = None;
                cx.notify();
            }
        });
        self.field = Some(Field {
            input,
            window: w.window_handle(),
            _changed: changed,
        });
    }

    pub(crate) fn player_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.in_player == enabled {
            return;
        }
        self.in_player = enabled;
        if enabled {
            if self.prefs.is_none() && self.error.is_none() {
                self.load(cx);
            } else {
                self.schedule(cx);
            }
        } else {
            self.timer = None;
            self.request = None;
        }
    }

    fn sync_field(&self, cx: &mut Context<Self>) {
        if let (Some(field), Some(prefs)) = (&self.field, &self.prefs) {
            let window = field.window;
            let input = field.input.clone();
            let saved = prefs.feed.clone();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, cx| {
                    input.update(cx, |i, cx| i.set_value(saved, w, cx));
                });
            });
        }
    }

    pub(crate) fn backup_busy(&self) -> bool {
        self.reading || self.saving
    }

    pub(crate) fn reload_after_backup(&mut self, cx: &mut Context<Self>) {
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.reading || self.saving {
            return;
        }
        self.timer = None;
        self.request = None;
        self.reading = true;
        self.error = None;
        self.address_error = None;
        let data = self.data.clone();
        let task = self.files.run(move || store::load(&data));
        cx.spawn(async move |view, cx| {
            let result = task.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.reading = false;
                match result {
                    Ok(prefs) => {
                        if s.prefs.as_ref() != Some(&prefs) {
                            s.report = None;
                            s.check_after = None;
                        }
                        s.prefs = Some(prefs);
                        s.sync_field(cx);
                        s.schedule(cx);
                    }
                    Err(e) => {
                        s.prefs = None;
                        s.report = None;
                        s.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn change(&mut self, field: bool, update: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let Some(previous) = self.prefs.clone().filter(|_| !self.saving && !self.reading) else {
            return;
        };
        let mut next = previous.clone();
        update(&mut next);
        if next == previous {
            self.error = None;
            if field {
                self.sync_field(cx);
            }
            cx.notify();
            return;
        }
        self.saving = true;
        self.timer = None;
        self.request = None;
        self.error = None;
        self.info = None;
        let data = self.data.clone();
        let task = self.files.run(move || store::save(&data, &previous, next));
        cx.spawn(async move |view, cx| {
            let result = task.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.saving = false;
                match result {
                    Ok(prefs) => {
                        s.prefs = Some(prefs);
                        s.report = None;
                        s.info = Some(
                            if field {
                                "发行者通知源已保存。"
                            } else {
                                "订阅偏好已保存。"
                            }
                            .into(),
                        );
                        if field {
                            s.sync_field(cx);
                        }
                        s.check_after = None;
                    }
                    Err(e) => s.error = Some(e),
                }
                s.schedule(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn save_feed(&mut self, cx: &mut Context<Self>) {
        let Some(field) = &self.field else { return };
        match store::normalize_feed(field.input.read(cx).value().as_str()) {
            Ok(feed) => {
                self.address_error = None;
                self.change(true, move |p| p.feed = feed, cx);
            }
            Err(e) => {
                self.address_error = Some(e);
                cx.notify();
            }
        }
    }

    fn schedule(&mut self, cx: &mut Context<Self>) {
        if self.timer.is_some()
            || !self.in_player
            || self.request.is_some()
            || self.saving
            || !self.prefs.as_ref().is_some_and(Settings::scheduled)
        {
            return;
        }
        let now = Instant::now();
        let delay = self
            .check_after
            .map_or(SOON, |then| then.saturating_duration_since(now));
        let timer = cx.background_executor().timer(delay);
        self.timer = Some(cx.spawn(async move |view, cx| {
            timer.await;
            let _ = view.update(cx, |s, cx| {
                s.timer = None;
                s.check(true, cx);
            });
        }));
    }

    fn check(&mut self, automatic: bool, cx: &mut Context<Self>) {
        if !self.in_player
            || self.saving
            || self.reading
            || self
                .request
                .as_ref()
                .is_some_and(|r| automatic || !r.automatic)
        {
            return;
        }
        let Some(prefs) = self.prefs.clone() else {
            return;
        };
        if !prefs.scheduled() && (automatic || !prefs.publisher_enabled()) {
            if !automatic {
                self.info = Some("还没有选择要检查的订阅。".into());
                cx.notify();
            }
            return;
        }
        self.timer = None;
        self.request = None;
        if !automatic {
            self.info = None;
            self.error = None;
        }
        let data = self.data.clone();
        let service = self.service.clone();
        let query = self.runtime.spawn({
            let prefs = prefs.clone();
            async move { feed::check(&service, &prefs).await }
        });
        let abort = query.abort_handle();
        let files = self.files.clone();
        let finish = cx.spawn(async move |view, cx| {
            let result = match query.await {
                Ok(report) => {
                    let (mut report, fresh) = files
                        .run(move || {
                            let fresh = store::remember(&data, &prefs, &report.items, automatic);
                            (report, fresh)
                        })
                        .await
                        .unwrap_or_else(|e| (Default::default(), Err(e)));
                    let fresh = match fresh {
                        Ok(fresh) => fresh,
                        Err(e) => {
                            report.errors.push(format!("未记录本次消息：{e}"));
                            Vec::new()
                        }
                    };
                    Ok((report, fresh))
                }
                Err(e) => Err(format!("检查订阅的任务未完成：{e}")),
            };
            let _ = view.update(cx, |s, cx| {
                s.request = None;
                s.check_after = Some(Instant::now() + INTERVAL);
                match result {
                    Ok((report, fresh)) => {
                        s.report = Some((report, chrono::Local::now().format("%H:%M").to_string()));
                        if automatic && let Some(first) = fresh.first() {
                            let brief = if fresh.len() == 1 {
                                first.clone()
                            } else {
                                format!("{first} 等 {} 条更新", fresh.len())
                            };
                            cx.emit(Fresh(brief.into()));
                        }
                    }
                    Err(e) => s.error = Some(e),
                }
                s.schedule(cx);
                cx.notify();
            });
        });
        self.request = Some(Request {
            automatic,
            abort,
            _finish: finish,
        });
        cx.notify();
    }
}
