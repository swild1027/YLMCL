//! A diagnostic selection is local to this workspace; it never selects the
//! next game to launch. Attempt id, session id and instance id stay distinct.
mod mod_trials;
mod repair;
mod view;
use crate::{
    Desktop, Page,
    disclosure::Disclosure,
    file_work::FileWork,
    picker::{self, Choice, Confirm, Picker},
    player::Row,
};
use gpui_kit::{
    component::{WindowExt, input::TextareaState},
    *,
};
use std::{sync::Arc, time::Duration};
use ylmcl_app::AppService;
use ylmcl_contract::{LaunchAttempt, ListSessionsResponse, SessionReport, SessionState};
struct Snapshot {
    attempts: Vec<LaunchAttempt>,
    sessions: ListSessionsResponse,
}
pub(crate) struct Diagnostics {
    svc: Arc<AppService>,
    files: FileWork,
    owner: WeakEntity<Desktop>,
    w: AnyWindowHandle,
    rows: Arc<Vec<Row>>,
    issues: Arc<[String]>,
    target: Option<String>,
    record: Option<String>,
    compare: Option<String>,
    model: Option<Snapshot>,
    load_error: Option<String>,
    session_error: Option<String>,
    busy: bool,
    read_id: u64,
    session_watch: Option<Task<()>>,
    activation: Option<Subscription>,
    scope: Picker,
    history: Picker,
    reference: Picker,
    _subs: Vec<Subscription>,
    technical: Disclosure,
    stages: Disclosure,
    broken: Disclosure,
    trial_section: Disclosure,
    mod_trials: Option<Entity<mod_trials::Panel>>,
    log: Option<Entity<TextareaState>>,
    log_text: Option<String>,
    log_error: Option<String>,
    log_busy: bool,
    log_id: u64,
    notice: Option<String>,
    repaired: Option<repair::Plan>,
    command_saved: Option<Subscription>,
}
pub(crate) fn time(at: u64) -> String {
    chrono::DateTime::from_timestamp_millis(at.min(i64::MAX as u64) as i64)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| "时间未记录".into())
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Activity {
    Ended,
    Unknown,
    Running,
}

fn session_activity(s: &SessionReport) -> Activity {
    match s.observed_alive() {
        Some(false) => Activity::Ended,
        Some(true) => Activity::Running,
        None => Activity::Unknown,
    }
}

fn session_label(s: &SessionReport) -> String {
    if let Some(code) = s.exit_code {
        return if code == 0 {
            "游戏进程已正常退出。".into()
        } else {
            format!("游戏进程退出，退出码 {code}。")
        };
    }
    match s.state {
        SessionState::Started => match session_activity(s) {
            Activity::Running => "游戏进程正在运行。",
            Activity::Ended => "游戏进程已结束，退出结果未记录。",
            Activity::Unknown => "游戏进程状态未确认。",
        },
        SessionState::Lost => match s.process_alive {
            Some(true) => "监督连接已中断，游戏进程仍在运行。",
            Some(false) => "监督连接已中断，游戏进程已结束。",
            None => "监督连接已中断，进程状态未知。",
        },
        SessionState::Terminated => "进程已终止。",
        SessionState::Exited => "进程已退出，退出码未记录。",
    }
    .into()
}
fn result_text(record: &LaunchAttempt, sessions: &[SessionReport]) -> String {
    if let Some(e) = &record.error {
        return e.message.clone();
    }
    if let Some(id) = &record.session_id {
        return sessions
            .iter()
            .find(|r| &r.session_id == id)
            .map(session_label)
            .unwrap_or_else(|| "已创建游戏进程，当前状态未确认。".into());
    }
    "已收到启动请求，还没有记录到游戏进程。".into()
}
impl Desktop {
    pub(crate) fn open_launch_diagnostics(
        &mut self,
        id: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_diagnostics(id.clone(), w, cx);
        if id.as_ref() == self.game_launch.game()
            && let (Some(id), Some(attempt), Some(panel)) =
                (id, self.game_launch.attempt().cloned(), &self.diagnostics)
        {
            panel.update(cx, |s, cx| s.follow_attempt(&id, attempt, cx));
        }
    }
    pub(crate) fn open_diagnostics(
        &mut self,
        id: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.before_page(Page::Diagnostics, cx);
        let owner = cx.weak_entity();
        if self.diagnostics.is_none() {
            self.diagnostics =
                Some(cx.new(|cx| {
                    Diagnostics::new(self.service.clone(), self.files.clone(), owner, w, cx)
                }))
        }
        let rows = self
            .shelf
            .as_ref()
            .map(|s| s.rows.clone())
            .unwrap_or_default();
        let issues = self
            .shelf
            .as_ref()
            .map(|s| s.issues.clone())
            .unwrap_or_default();
        let default = self
            .shelf
            .as_ref()
            .and_then(|s| s.current())
            .map(|r| r.instance.id.clone());
        self.set_page(Page::Diagnostics, cx);
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.diagnostics.as_ref().unwrap().update(cx, |s, cx| {
            s.rebind(w, cx);
            s.rows = rows;
            s.issues = issues;
            let target = id.or_else(|| s.target.clone()).or(default);
            if target != s.target {
                s.choose(target, cx)
            } else {
                s.refresh(cx)
            }
            s.sync(w, cx);
        });
        cx.notify()
    }
}
impl Diagnostics {
    pub(crate) fn rebind(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.activation.is_none() || self.w != w.window_handle() {
            self.w = w.window_handle();
            self.activation = Some(cx.observe_window_activation(w, |s, w, cx| {
                if w.is_window_active() && s.is_visible(cx) && !s.busy {
                    if s.model.is_some() {
                        s.watch_sessions(Duration::ZERO, cx);
                    } else {
                        s.refresh(cx);
                    }
                } else if !w.is_window_active() {
                    s.session_watch = None;
                }
            }));
        }
        if self.log_busy {
            self.reset_log()
        }
    }
    pub(crate) fn location(&self) -> (Option<String>, Option<String>) {
        (self.target.clone(), self.record.clone())
    }
    pub(crate) fn restore_location(
        &mut self,
        id: Option<String>,
        record: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rebind(w, cx);
        if self.target != id || self.record != record {
            self.model = None;
            self.reset_log();
            self.compare = None
        }
        if self.target != id {
            self.reset_trials();
        }
        self.target = id;
        self.record = record;
        self.refresh(cx)
    }
    pub(crate) fn has_target(&self, id: &str) -> bool {
        self.target.as_deref() == Some(id)
    }
    pub(crate) fn continue_attempt(
        &mut self,
        id: &str,
        prior: &str,
        next: String,
        cx: &mut Context<Self>,
    ) {
        if self.record.as_deref() == Some(prior) {
            self.follow_attempt(id, next, cx);
        }
    }
    fn follow_attempt(&mut self, id: &str, attempt: String, cx: &mut Context<Self>) {
        if !self.has_target(id) {
            return;
        }
        self.record = Some(attempt);
        self.compare = None;
        self.reset_log();
        self.sync_soon(cx);
        cx.notify();
    }
    fn new(
        svc: Arc<AppService>,
        files: FileWork,
        owner: WeakEntity<Desktop>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let scope = picker::new(w, cx);
        let history = picker::new(w, cx);
        let reference = picker::new(w, cx);
        let subs = vec![
            cx.subscribe(&scope, |s, _, Confirm(id): &Confirm, cx| {
                s.choose(Some(id.clone()), cx)
            }),
            cx.subscribe(&history, |s, _, Confirm(id): &Confirm, cx| {
                s.record = Some(id.clone());
                s.compare = None;
                s.reset_log();
                s.sync_soon(cx);
                cx.notify()
            }),
            cx.subscribe(&reference, |s, _, Confirm(id): &Confirm, cx| {
                s.compare = Some(id.clone());
                cx.notify()
            }),
        ];
        Self {
            svc,
            files,
            owner,
            w: w.window_handle(),
            rows: Arc::default(),
            issues: Arc::default(),
            target: None,
            record: None,
            compare: None,
            model: None,
            load_error: None,
            session_error: None,
            busy: false,
            read_id: 0,
            session_watch: None,
            activation: None,
            scope,
            history,
            reference,
            _subs: subs,
            technical: Default::default(),
            stages: Default::default(),
            broken: Default::default(),
            trial_section: Default::default(),
            mod_trials: None,
            log: None,
            log_text: None,
            log_error: None,
            log_busy: false,
            log_id: 0,
            notice: None,
            repaired: None,
            command_saved: None,
        }
    }
    pub(crate) fn cached_log(&self) -> bool {
        self.log.is_some()
    }
    pub(crate) fn cached_bytes(&self) -> usize {
        // Only the display copy can be rebuilt. Keep the original for copying.
        self.log_text.as_ref().map_or(0, String::len)
    }
    pub(crate) fn release_log_view(&mut self) {
        self.log = None;
    }
    fn reset_log(&mut self) {
        self.release_log_view();
        self.log_id += 1;
        self.log_text = None;
        self.log_error = None;
        self.log_busy = false;
        self.notice = None
    }
    fn choose(&mut self, target: Option<String>, cx: &mut Context<Self>) {
        if self.target != target {
            self.reset_trials();
        }
        self.target = target;
        self.record = None;
        self.compare = None;
        self.technical = Default::default();
        self.stages = Default::default();
        self.model = None;
        self.reset_log();
        self.refresh(cx)
    }
    fn reset_trials(&mut self) {
        self.trial_section = Default::default();
        self.mod_trials = None;
    }
    fn toggle_mod_trials(&mut self, cx: &mut Context<Self>) {
        let Some(instance) = self.target.clone().filter(|id| {
            self.rows
                .iter()
                .any(|row| row.instance.id == *id && row.instance.installed)
        }) else {
            return;
        };
        self.trial_section.toggle(cx.reduce_motion());
        if self.trial_section.open() && self.mod_trials.is_none() {
            self.mod_trials =
                Some(cx.new(|_| {
                    mod_trials::Panel::new(instance, self.svc.clone(), self.files.clone())
                }));
        }
        cx.notify();
    }
    pub(crate) fn update_rows(
        &mut self,
        rows: Arc<Vec<Row>>,
        issues: Arc<[String]>,
        default: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.rows = rows;
        self.issues = issues;
        if self.target.is_none() {
            self.choose(default, cx)
        }
        self.sync_soon(cx);
        cx.notify()
    }
    fn selected(&self) -> Option<&LaunchAttempt> {
        let m = self.model.as_ref()?;
        if let Some(id) = &self.record {
            m.attempts.iter().find(|r| &r.id == id)
        } else {
            m.attempts.first()
        }
    }
    fn sync(&self, w: &mut Window, cx: &mut App) {
        picker::sync(
            &self.scope,
            self.rows
                .iter()
                .map(|r| {
                    Choice::new(
                        &r.instance.id,
                        r.display_name(),
                        crate::player::subtitle(&r.instance),
                    )
                })
                .collect(),
            self.target.as_ref(),
            w,
            cx,
        );
        let mut choices = vec![];
        if let Some(m) = &self.model {
            for r in &m.attempts {
                choices.push(Choice::new(
                    &r.id,
                    time(r.started_unix_ms),
                    if r.error.is_some() {
                        "启动受阻"
                    } else if r.session_id.is_some() {
                        "已创建进程"
                    } else {
                        "已收到请求"
                    },
                ));
            }
        }
        let active = self.selected().map(|r| &r.id);
        picker::sync(&self.history, choices.clone(), active, w, cx);
        choices.retain(|r| Some(&r.value) != active);
        picker::sync(&self.reference, choices, self.compare.as_ref(), w, cx)
    }
    fn sync_soon(&self, cx: &mut Context<Self>) {
        let w = self.w;
        let v = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = w.update(cx, |_, w, cx| v.update(cx, |s, cx| s.sync(w, cx)));
        })
    }
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.session_watch = None;
        self.read_id += 1;
        let epoch = self.read_id;
        self.load_error = None;
        self.session_error = None;
        let Some(id) = self.target.clone() else {
            self.busy = false;
            cx.notify();
            return;
        };
        self.busy = true;
        let svc = self.svc.clone();
        let t = self.files.run(move || {
            let mut attempts = svc.launch_attempts(&id)?;
            attempts.sort_by_key(|a| std::cmp::Reverse(a.started_unix_ms));
            let mut sessions = svc.list_instance_sessions(&id)?;
            sessions
                .sessions
                .sort_by_key(|a| std::cmp::Reverse(a.started_unix_ms));
            Ok::<_, ylmcl_contract::CommandError>(Snapshot { attempts, sessions })
        });
        cx.spawn(async move |v, cx| {
            let r = t
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if epoch != s.read_id {
                    return;
                }
                s.busy = false;
                match r {
                    Ok(m) => {
                        let prev = s.selected().map(|a| a.id.clone());
                        s.model = Some(m);
                        if s.selected().map(|a| &a.id) != prev.as_ref() {
                            s.reset_log()
                        }
                        s.schedule_sessions(cx);
                    }
                    Err(e) => {
                        s.load_error = Some(e);
                        s.model = None;
                        s.reset_log()
                    }
                }
                s.sync_soon(cx);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn is_visible(&self, cx: &App) -> bool {
        self.owner
            .upgrade()
            .is_some_and(|owner| owner.read(cx).page == Page::Diagnostics)
    }
    fn schedule_sessions(&mut self, cx: &mut Context<Self>) {
        let Some(model) = &self.model else { return };
        let delay = if self.session_error.is_some() || !model.sessions.issues.is_empty() {
            Duration::from_secs(3)
        } else if model
            .sessions
            .sessions
            .iter()
            .any(|s| session_activity(s) != Activity::Ended)
        {
            Duration::from_millis(1500)
        } else {
            return;
        };
        self.watch_sessions(delay, cx);
    }
    fn watch_sessions(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let Some(id) = self.target.clone() else {
            return;
        };
        let w = self.w;
        let timer = cx.background_executor().timer(delay);
        let epoch = self.read_id;
        let svc = self.svc.clone();
        let files = self.files.clone();
        // One cancelable observer. No attempt/history reload or rendering on
        // unchanged ticks, and no I/O once the window/page stops observing.
        self.session_watch = Some(cx.spawn(async move |view, cx| {
            timer.await;
            let visible = w
                .update(cx, |_, w, cx| {
                    w.is_window_active()
                        && view.upgrade().is_some_and(|v| v.read(cx).is_visible(cx))
                })
                .unwrap_or(false);
            if !visible {
                return;
            }
            let result = files
                .run(move || {
                    let mut response = svc.list_instance_sessions(&id)?;
                    response
                        .sessions
                        .sort_by_key(|s| std::cmp::Reverse(s.started_unix_ms));
                    Ok::<_, ylmcl_contract::CommandError>(response)
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = view.update(cx, |s, cx| {
                if s.read_id != epoch {
                    return;
                }
                let Some(model) = &mut s.model else { return };
                let changed = match result {
                    Ok(sessions) => {
                        let changed =
                            s.session_error.take().is_some() || model.sessions != sessions;
                        model.sessions = sessions;
                        changed
                    }
                    Err(error) => {
                        let changed = s.session_error.as_ref() != Some(&error);
                        s.session_error = Some(error);
                        model.sessions.sessions.clear();
                        changed
                    }
                };
                s.schedule_sessions(cx);
                if changed {
                    cx.notify();
                }
            });
        }));
    }
    fn read_log(&mut self, cx: &mut Context<Self>) {
        if self.log_busy {
            return;
        }
        let Some(id) = self.target.clone() else {
            return;
        };
        let session = if let Some(r) = self.selected() {
            r.session_id.clone()
        } else if self.record.is_none() {
            self.model
                .as_ref()
                .and_then(|m| m.sessions.sessions.first().map(|r| r.session_id.clone()))
        } else {
            None
        };
        self.reset_log();
        let Some(session) = session else {
            self.log_text = Some(String::new());
            cx.notify();
            return;
        };
        self.log_busy = true;
        let seq = self.log_id;
        let w = self.w;
        let svc = self.svc.clone();
        let task = self
            .files
            .run(move || svc.session_log_tail(&id, Some(&session)));
        cx.spawn(async move |v, cx| {
            let result = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = w.update(cx, |_, _, cx| {
                v.update(cx, |s, cx| {
                    if seq != s.log_id {
                        return;
                    }
                    s.log_busy = false;
                    match result {
                        Ok(text) => s.log_text = Some(text),
                        Err(e) => s.log_error = Some(e),
                    }
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }
    fn help(&self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(rec) = self.selected() else { return };
        let Some(row) = self
            .rows
            .iter()
            .find(|r| Some(&r.instance.id) == self.target.as_ref())
        else {
            return;
        };
        // Never prefill arbitrary native errors, absolute paths, command lines, logs or URLs.
        let result = if rec.error.is_some() {
            "启动时出现错误。".into()
        } else {
            result_text(rec, &self.model.as_ref().unwrap().sessions.sessions)
        };
        let mut fields = vec![
            row.instance.name.clone(),
            crate::player::subtitle(&row.instance),
            time(rec.started_unix_ms),
            result,
        ];
        if let Some(e) = &rec.error {
            fields.push(e.code.as_str().into())
        }
        let draft = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(7)
                .default_value(fields.join("\n"))
        });
        let form = cx.new(|_| Summary {
            draft,
            notice: false,
        });
        w.open_dialog(cx, move |d, _, _| {
            d.centered()
                .w(px(560.))
                .title("准备求助摘要")
                .child(form.clone())
        })
    }
}
struct Summary {
    draft: Entity<TextareaState>,
    notice: bool,
}
