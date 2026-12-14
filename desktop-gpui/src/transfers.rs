//! A projection of the engine's live and persisted tasks. Leaving this page
//! drops observation, not the download. Never infer success from file presence.
mod launch;
mod link;
mod log;
mod progress;
use progress::{stage_amount, stage_label, task_activity};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        notification::Notification,
        button::{Button, ButtonVariants},
    },
    *,
};
use std::{sync::Arc, time::Duration};
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::{
    DownloadAction, DownloadTaskSnapshot as Snapshot, DownloadTaskState as State,
    DownloadTaskSummary as Summary,
};
#[derive(Clone)]
pub enum TaskNav {
    Home(String),
    Manage(String, bool),
    Launch(String),
    Diagnostics(String),
    Game,
    Import(String),
}
impl EventEmitter<TaskNav> for Transfers {}
#[derive(Default, PartialEq, Eq)]
pub(crate) struct Badge {
    pub count: usize,
    installs: Vec<(String,String,State)>,
    phase: String,
    pub attention: Option<&'static str>,
}
impl Badge {
    pub(crate) fn installation(&self, instance: &str) -> Option<(String, &'static str)> {
        let (_,task,state)=self.installs.iter().find(|(id,_,_)|id==instance)?;
        Some((task.clone(), match state {
            State::Paused => "安装已暂停",
            State::Cancelling => "正在取消",
            _ => "查看安装进度",
        }))
    }
    pub fn description(&self, submitting: bool) -> String {
        if self.count > 0 {
            format!("{} 项任务 · {}", self.count, self.phase)
        } else if submitting {
            "正在提交安装".into()
        } else {
            self.attention.unwrap_or("查看下载任务").into()
        }
    }
}
pub(crate) fn observe_badge(
    svc: Arc<AppService>,
    files: crate::file_work::FileWork,
    cx: &mut Context<crate::Desktop>,
) -> Task<()> {
    let mut changes = svc.subscribe_download_changes();
    let mut success_cursor = svc.download_success_cursor();
    cx.spawn(async move |v, cx| {
        loop {
            let svc = svc.clone();
            let Ok((next, sequence, completed)) = files
                .run(move || {
                    let live = svc.active_downloads();
                    let (sequence, mut completed) = svc.download_successes_since(success_cursor);
                    for item in &mut completed {
                        if item.kind == "url"
                            && let Some(file_name) = svc.download_status(&item.task_id).ok()
                                .and_then(|status| status.result)
                                .and_then(|result| result["path"].as_str().and_then(|path|
                                    std::path::Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned())))
                        {
                            item.title = file_name;
                        }
                    }
                    let next = Badge {
                        count: live.tasks.len(),
                        installs: live.tasks.iter()
                            .filter(|t| matches!(t.kind.as_str(),"install"|"pack"))
                            .filter_map(|t|Some((t.instance_id.clone()?,t.task_id.clone(),t.state)))
                            .collect(),
                        phase: live
                            .tasks
                            .first()
                            .map(|t| task_activity(t.state, &t.kind, &t.phase).to_owned())
                            .unwrap_or_default(),
                        attention: live
                            .latest_finished
                            .as_ref()
                            .filter(|t| matches!(t.state, State::Failed | State::RequiresResume))
                            .map(|t| state(t.state)),
                    };
                    (next, sequence, completed)
                })
                .await
            else {
                break;
            };
            success_cursor = sequence;
            if v.update(cx, |d, cx| {
                if !completed.is_empty() {
                    show_download_completions(d, completed, cx);
                }
                if next != d.badge {
                    d.badge = next;
                    cx.notify()
                }
            })
            .is_err()
                || changes.changed().await.is_err()
            {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
        }
    })
}
fn completion_title(kind: &str) -> &'static str {
    match kind {
        "install" | "pack" | "resource" | "mod_update" => "安装完成",
        "pack_import" => "导入完成",
        "java" => "Java 已准备好",
        _ => "下载完成",
    }
}

fn show_download_completions(
    desktop: &crate::Desktop,
    completed: Vec<Summary>,
    cx: &mut Context<crate::Desktop>,
) {
    let window = desktop.window;
    let owner = cx.weak_entity();
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, w, cx| {
            let newest = completed.last().expect("nonempty completion batch");
            let title = if completed.len() == 1 { completion_title(&newest.kind) } else { "下载中心 · 任务完成" };
            let text = if completed.len() == 1 {
                newest.title.clone()
            } else {
                format!("{} 项任务完成 · {}：{}", completed.len(), completion_title(&newest.kind), newest.title)
            };
            let task_id = (completed.len() == 1).then(|| newest.task_id.clone());
            w.push_notification(Notification::success(text).title(title).on_click(move |_, w, cx| {
                let handle = w.window_handle();
                let owner = owner.clone();
                let task_id = task_id.clone();
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, _, cx| owner.update(cx, |d, cx| {
                        d.open_transfers(task_id, cx);
                    }));
                })
            }), cx);
        });
    });
}

struct SnapshotPage {
    active: Vec<Summary>,
    history: Vec<Summary>,
    more: bool,
    issues: Vec<String>,
    detail: Option<Result<Snapshot, String>>,
    history_revision: u64,
    origins: Vec<ylmcl_contract::DownloadOriginActivity>,
}
// Membership and control changes arrive via the watch channel. Only
// visible, changing progress and open source counters need a clock.
fn needs_tick(active: &[Summary], selected: Option<&str>, origins: bool) -> bool {
    active.iter().any(|task| {
        task.state == State::Running && (origins || selected.is_none_or(|id| id == task.task_id))
    })
}

pub struct Transfers {
    service: Arc<AppService>,
    runtime: Handle,
    page: Option<SnapshotPage>,
    selected: Option<String>,
    pages: usize,
    visible: bool,
    serial: u64,
    read_busy: bool,
    dirty: bool,
    action_busy: bool,
    note: Option<String>,
    origins: crate::disclosure::Disclosure,
    stage_fold: crate::disclosure::Disclosure,
    previous: crate::disclosure::Disclosure,
    log: log::Log,
    confirm_remove: Option<(String, String)>,
    observe: Option<Task<()>>,
    timer: Option<Task<()>>,
    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) reads: u64,
    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) detail_reads: u64,
}
impl Transfers {
    pub fn new(service: Arc<AppService>, runtime: Handle) -> Self {
        Self {
            service,
            runtime,
            page: None,
            selected: None,
            pages: 1,
            visible: false,
            serial: 0,
            read_busy: false,
            dirty: false,
            action_busy: false,
            note: None,
            origins: Default::default(),
            stage_fold: Default::default(),
            previous: Default::default(),
            log: Default::default(),
            confirm_remove: None,
            observe: None,
            timer: None,
            #[cfg(all(windows, feature = "ui-replay"))]
            reads: 0,
            #[cfg(all(windows, feature = "ui-replay"))]
            detail_reads: 0,
        }
    }
    pub(crate) fn cached(&self) -> bool {
        self.page.is_some()
    }

    pub(crate) fn release_page(&mut self) {
        if !self.visible {
            self.page = None;
        }
    }

    pub fn leave(&mut self) {
        self.log = Default::default();
        self.visible = false;
        self.serial += 1;
        self.read_busy = false;
        self.dirty = false;
        self.observe = None;
        self.timer = None;
    }
    pub(crate) fn selected_id(&self) -> Option<String> {
        self.selected.clone()
    }
    pub fn open(&mut self, selected: Option<String>, cx: &mut Context<Self>) {
        self.selected = selected;
        self.confirm_remove = None;
        self.note = None;
        self.resume(cx);
    }

    pub(crate) fn resume(&mut self, cx: &mut Context<Self>) {
        // A control request can fail while the window is parked. Resubscribing
        // to progress must not acknowledge that result on the user's behalf.
        self.leave();
        if let Some(page) = &mut self.page {
            page.detail = None;
        }
        self.visible = true;
        let mut changes = self.service.subscribe_download_changes();
        self.observe = Some(cx.spawn(async move |view, cx| {
            while changes.changed().await.is_ok() {
                cx.background_executor()
                    .timer(Duration::from_millis(180))
                    .await;
                changes.borrow_and_update();
                if view.update(cx, |v, cx| v.read(cx)).is_err() {
                    break;
                }
            }
        }));
        self.read(cx)
    }
    fn read(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        if self.read_busy {
            self.dirty = true;
            return;
        }
        self.read_busy = true;
        self.dirty = false;
        self.timer = None;
        let serial = self.serial;
        let svc = self.service.clone();
        let id = self.selected.clone();
        let pages = self.pages;
        // History only needs a new snapshot when the engine revision or
        // requested count changes. Detail progress can change independently.
        let known = self.page.as_ref().map(|p| p.history_revision);
        let show_origins = self.origins.open();
        let receipt = self
            .page
            .as_ref()
            .and_then(|page| page.detail.as_ref()?.as_ref().ok())
            .is_some_and(|d| Some(&d.task_id) == id.as_ref() && d.state == State::Succeeded);
        let task = self.runtime.spawn_blocking(move || {
            let live = svc.active_downloads();
            let history_revision = live.revision;
            let history = if known != Some(history_revision) {
                let history = svc.download_history_prefix(pages);
                Some((
                    history.tasks,
                    history.next_offset.is_some(),
                    history.issues.into_iter().map(|e| e.message).collect(),
                ))
            } else {
                None
            };
            // Move the existing receipt forward only within one history
            // revision. Reopening, reselecting or replacing it forces a read.
            let reuse = receipt && history.is_none();
            let detail = id
                .as_ref()
                .filter(|_| !reuse)
                .map(|id| task_detail(&svc, id));
            let origins = if show_origins {
                svc.download_origin_activity()
            } else {
                vec![]
            };
            (live, history, history_revision, detail, id, origins, reuse)
        });
        cx.spawn(async move |view, cx| {
            let r = task.await;
            let _ = view.update(cx, |s, cx| {
                if s.serial == serial && s.visible {
                    s.read_busy = false;
                    match r {
                        Ok((live, history, history_revision, detail, id, origins, reuse)) => {
                            #[cfg(all(windows, feature = "ui-replay"))]
                            {
                                s.reads += 1;
                                s.detail_reads += u64::from(detail.is_some());
                            }
                            let mut last = s.page.take();
                            let detail = if reuse {
                                last.as_mut().and_then(|p| p.detail.take())
                            } else {
                                detail
                            };
                            let (mut history, more, issues) = history
                                .or_else(|| last.map(|p| (p.history, p.more, p.issues)))
                                .unwrap_or_default();
                            // Membership may change between the two snapshots.
                            // Show each task once until the next engine notification.
                            history.retain(|h| !live.tasks.iter().any(|t| t.task_id == h.task_id));
                            if let Some(Ok(snap)) = detail.as_ref().filter(|_| s.selected == id) {
                                s.log.bind(snap, s.service.clone(), &s.runtime);
                            }
                            s.page = Some(SnapshotPage {
                                origins,
                                active: live.tasks,
                                history_revision,
                                history,
                                more,
                                issues,
                                detail: if s.selected == id { detail } else { None },
                            });
                            if s.dirty {
                                s.read(cx)
                            } else if s.page.as_ref().is_some_and(|p| {
                                needs_tick(&p.active, s.selected.as_deref(), s.origins.open())
                            }) {
                                let timer =
                                    cx.background_executor().timer(Duration::from_millis(750));
                                s.timer = Some(cx.spawn(async move |view, cx| {
                                    timer.await;
                                    let _ = view.update(cx, |s, cx| s.read(cx));
                                }));
                            }
                        }
                        Err(e) => s.note = Some(e.to_string()),
                    }
                    cx.notify()
                }
            });
        })
        .detach()
    }
    fn select(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.confirm_remove = None;
        self.log = Default::default();
        self.selected = id;
        self.note = None;
        if let Some(page) = self.page.as_mut() {
            page.detail = None
        }
        self.read(cx);
        cx.notify()
    }
    fn check_receipt(&mut self, r: ylmcl_contract::ResourceHandleRequest, cx: &mut Context<Self>) {
        let id = self.selected.clone();
        let svc = self.service.clone();
        let task = self
            .runtime
            .spawn_blocking(move || svc.check_resource_file(r));
        cx.spawn(async move |v, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if s.selected == id {
                    use ylmcl_contract::ResourceFileCheck::*;
                    s.note = Some(r.map_or_else(
                        |e| e,
                        |v| {
                            match v {
                                Verified => "内容与收据一致。",
                                Modified => "文件已改变。",
                                Missing => "未找到文件。",
                                PlacementMismatch => "文件与登记位置不符。",
                            }
                            .into()
                        },
                    ));
                    cx.notify()
                }
            });
        })
        .detach()
    }
    fn confirming(&self, id: &str, execution: &str) -> bool {
        self.confirm_remove.as_ref().is_some_and(|(task, attempt)| task == id && attempt == execution)
    }

    fn dismiss(&mut self, id: String, exec: String, cx: &mut Context<Self>) {
        if self.action_busy || !self.confirming(&id, &exec) {
            return;
        }
        let svc = self.service.clone();
        self.action_busy = true;
        let task = self.runtime.spawn_blocking(move || {
            let snap = svc.download_status(&id).map_err(|e| e.message)?;
            if snap.execution_id != exec {
                return Err("任务执行已变化，请刷新后重试。".into());
            }
            svc.dismiss_download(&id).map_err(|e| e.message)
        });
        cx.spawn(async move |v, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.action_busy = false;
                s.confirm_remove = None;
                match r {
                    Ok(()) => {
                        s.page = None;
                        s.select(None, cx)
                    }
                    Err(e) => s.note = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn act(
        &mut self,
        id: String,
        execution: String,
        action: Option<DownloadAction>,
        cx: &mut Context<Self>,
    ) {
        if self.action_busy || self.selected.as_ref() != Some(&id) {
            return;
        }
        self.action_busy = true;
        let svc = self.service.clone();
        let target = id.clone();
        let task = self.runtime.spawn_blocking(move || {
            let current = svc.download_status(&id).map_err(|e| e.message)?;
            if current.execution_id != execution {
                return Err("任务已经进入下一次尝试，请刷新后重试".into());
            }
            match action {
                Some(action) => match svc.control_download(&id, action).map_err(|e| e.message)? {
                    true => Ok(()),
                    false => Err("此阶段已不能执行该操作，请查看最新状态".to_owned()),
                },
                None => svc.retry_download(&id).map(drop).map_err(|e| e.message),
            }
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.action_busy = false;
                if s.selected.as_ref() == Some(&target) {
                    s.note = r.err()
                }
                s.read(cx);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
// Only the detail panel needs a navigation destination. A reserved ID
// (or a missing stage after a restart) is not proof of publication.
// Resolve interrupted jobs through the same visibility gate as the library,
// on the blocking worker, never from render or the active badge.
fn task_detail(service: &AppService, id: &str) -> Result<Snapshot, String> {
    let mut detail = service.download_status(id).map_err(|e| e.message)?;
    if matches!(detail.kind.as_str(), "pack" | "pack_import")
        && matches!(detail.state, State::RequiresResume | State::Failed | State::Cancelled)
        && let Some(target) = &detail.instance_id
        && service.instance(target).is_err()
    {
        detail.instance_id = None;
    }
    Ok(detail)
}

fn pack_recovery(kind: &str, state: State, can_retry: bool, published: bool) -> Option<&'static str> {
    if !can_retry || state != State::RequiresResume {
        return None;
    }
    match (kind, published) {
        ("pack" | "pack_import", false) => Some("继续导入"),
        ("pack" | "install", true) => Some("继续安装"),
        _ => None,
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::{State, pack_recovery};

    #[test]
    fn only_progress_being_displayed_needs_a_timer() {
        let mut tasks = [super::Summary {
            task_id: "live".into(),
            state: State::Running,
            execution_id: "e".into(),
            kind: "url".into(),
            title: String::new(),
            instance_id: None,
            created_unix_ms: 0,
            phase: String::new(),
        }];
        assert!(super::needs_tick(&tasks, None, false));
        assert!(super::needs_tick(&tasks, Some("live"), false));
        assert!(!super::needs_tick(&tasks, Some("done"), false));
        assert!(super::needs_tick(&tasks, Some("done"), true));
        tasks[0].state = State::Paused;
        assert!(!super::needs_tick(&tasks, None, true));
        assert!(!super::needs_tick(&tasks, Some("live"), false));
    }

    #[test]
    fn publication_and_recovery_are_independent() {
        let interrupted = State::RequiresResume;
        for kind in ["pack", "pack_import"] {
            assert_eq!(pack_recovery(kind, interrupted, true, false), Some("继续导入"));
            assert_eq!(pack_recovery(kind, interrupted, false, false), None);
            assert_eq!(pack_recovery(kind, State::Failed, true, false), None);
        }
        assert_eq!(pack_recovery("pack", interrupted, true, true), Some("继续安装"));
        assert_eq!(pack_recovery("install", interrupted, true, true), Some("继续安装"));
        assert_eq!(pack_recovery("install", interrupted, false, true), None);
        assert_eq!(pack_recovery("url", interrupted, true, false), None);
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod parked_tests {
    use super::{AppService, Arc, Transfers};
    use gpui_kit::{AppContext as _, TestAppContext};

    #[gpui_kit::test]
    async fn resuming_a_parked_task_keeps_the_action_result(cx: &mut TestAppContext) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let service = Arc::new(AppService::new(Default::default()).unwrap());
        cx.update(|cx| {
            let view = cx.new(|_| Transfers::new(service, runtime.handle().clone()));
            view.update(cx, |s, cx| {
                s.open(Some("fixture".into()), cx);
                s.leave();
                s.release_page();
                s.note = Some("操作失败".into());
                s.resume(cx);
                assert_eq!(s.selected.as_deref(), Some("fixture"));
                assert_eq!(s.note.as_deref(), Some("操作失败"));
                assert!(s.observe.is_some());
                s.confirm_remove = Some(("fixture".into(), "old".into()));
                assert!(!s.confirming("fixture", "new"));
                s.open(None, cx);
                assert!(s.confirm_remove.is_none());
                assert!(s.note.is_none());
                s.leave();
            });
        });
    }
}

fn state(s: State) -> &'static str {
    match s {
        State::Running => "进行中",
        State::Paused => "已暂停",
        State::Cancelling => "正在取消",
        State::Succeeded => "已完成",
        State::Failed => "失败",
        State::Cancelled => "已取消",
        State::RequiresResume => "等待继续",
    }
}
pub(crate) fn bytes(n: u64) -> String {
    if n >= 1024 * 1024 * 1024 {
        format!("{:.1} GiB", n as f64 / 1073741824.)
    } else if n >= 1024 * 1024 {
        format!("{:.1} MiB", n as f64 / 1048576.)
    } else if n >= 1024 {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else {
        format!("{n} B")
    }
}
impl Render for Transfers {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div().flex().flex_col().gap_3().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(30.))
                                .child("下载任务"),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child("查看下载到哪一步，以及完成后可以做什么。"),
                        ),
                )
                .child(
                    Button::new("from-link")
                        .outline()
                        .label("从链接下载")
                        .on_click(cx.listener(|s, _, w, cx| s.link(w, cx))),
                ),
        );
        if let Some(note) = &self.note {
            body = body.child(div().text_color(cx.theme().danger).child(note.clone()))
        }
        let Some(page) = &self.page else {
            return body.child("正在读取任务…");
        };
        if self.selected.is_some() {
            body = body.child(
                div().flex().child(
                    Button::new("back-to-tasks")
                        .ghost()
                        .label("返回任务列表")
                        .on_click(cx.listener(|s, _, _, cx| s.select(None, cx))),
                ),
            );
            let detail = match &page.detail {
                None => return body.child("正在读取任务详情…"),
                Some(Err(e)) => return body.child(e.clone()),
                Some(Ok(s)) => s,
            };
            body = body
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .child(detail.title.clone()),
                )
                .child(format!(
                    "{}　·　第 {} 次尝试",
                    state(detail.state),
                    detail.attempt
                ));
            if matches!(detail.state, State::Running | State::Paused) {
                let label = stage_label(&detail.kind, &detail.phase);
                let meter = detail.stages.iter().find(|s| s.id == detail.phase).and_then(stage_amount);
                let line = meter.map_or_else(|| label.to_owned(), |n| format!("{label}　{n}"));
                body = body.child(
                    div()
                        .id("task-current-stage")
                        .role(Role::Status)
                        .test_support()
                        .aria_label(line.clone())
                        .text_color(cx.theme().muted_foreground)
                        .child(line),
                );
            }
            if let Some(progress) = detail.execution.progress {
                let summary = match progress.total {
                    Some(total) => format!("已处理 {} / {total} 个文件", progress.completed),
                    None => format!("已处理 {} 个文件", progress.completed),
                };
                let mut facts = div().flex().flex_col().gap_1().child(summary);
                if let Some(total) = progress.total.filter(|n| *n > 0) {
                    facts = facts.child(
                        div()
                            .h(px(5.))
                            .rounded(px(3.))
                            .bg(cx.theme().secondary)
                            .child(
                                div()
                                    .h_full()
                                    .rounded(px(3.))
                                    .w(relative(
                                        (progress.completed as f32 / total as f32).clamp(0., 1.),
                                    ))
                                    .bg(cx.theme().primary),
                            ),
                    )
                }
                body = body.child(facts)
            }
            let mut volume = format!("网络接收　{}", bytes(detail.network_bytes));
            if let Some(n) = detail.verified_bytes {
                volume.push_str(&format!("　　已校验　{}", bytes(n)));
            }
            body = body.child(volume);
            let pack = matches!(detail.kind.as_str(), "pack" | "pack_import");
            let recovery = pack_recovery(
                &detail.kind, detail.state, detail.can_retry, detail.instance_id.is_some(),
            );
            let recover_import = recovery.is_some() && detail.instance_id.is_none();
            let retry_label = recovery.unwrap_or("重试任务");
            let mut controls = div().flex().gap_2();
            for (allowed, label, action) in [
                (detail.can_pause, "暂停", Some(DownloadAction::Pause)),
                (detail.can_resume, "继续", Some(DownloadAction::Resume)),
                (detail.can_cancel, "取消任务", Some(DownloadAction::Cancel)),
                (detail.can_retry, retry_label, None),
            ] {
                if allowed {
                    let id = detail.task_id.clone();
                    let exec = detail.execution_id.clone();
                    controls = controls.child(
                        Button::new(label)
                            .outline()
                            .label(label)
                            .disabled(self.action_busy)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.act(id.clone(), exec.clone(), action, cx)
                            })),
                    )
                }
            }
            // During import the task already owns an ID, but its private
            // candidate is not a destination the player can open yet.
            let importing = matches!(detail.kind.as_str(), "pack" | "pack_import")
                && matches!(detail.state, State::Running | State::Paused | State::Cancelling)
                && !detail.stages.iter().any(|stage| {
                    stage.id == "finalizing_import"
                        && stage.state == ylmcl_contract::DownloadStageState::Done
                });
            if let Some(id) = &detail.instance_id && !importing {
                let id = id.clone();
                controls = controls.child(
                    Button::new("task-instance")
                        .outline()
                        .label("在首页查看实例")
                        .on_click(
                            cx.listener(move |_, _, _, cx| cx.emit(TaskNav::Home(id.clone()))),
                        ),
                )
            }
            let terminal = !matches!(
                detail.state,
                State::Running | State::Paused | State::Cancelling
            );
            if terminal {
                let task = detail.task_id.clone();
                let execution = detail.execution_id.clone();
                controls = controls.child(
                    Button::new("remove-record")
                        .ghost()
                        .label(if recover_import { "放弃导入" } else { "移除任务记录" })
                        .disabled(self.action_busy)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.confirm_remove = Some((task.clone(), execution.clone()));
                            cx.notify()
                        })),
                );
            }
            if detail.state == State::Succeeded
                && let Some(id) = detail.instance_id.clone()
            {
                if matches!(detail.kind.as_str(), "install" | "pack") {
                    let launch = id.clone();
                    controls = controls.child(
                        Button::new("launch-completed-game")
                            .primary()
                            .label("启动游戏")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(TaskNav::Launch(launch.clone()))
                            })),
                    )
                }
                let mod_result = detail.kind == "mod_update"
                    || detail
                        .result
                        .as_ref()
                        .and_then(|v| v.pointer("/receipt/relative_path"))
                        .and_then(|v| v.as_str())
                        .is_some_and(|p| p.replace('\\', "/").starts_with("mods/"));
                let manage = id.clone();
                controls = controls
                    .child(
                        Button::new("manage-completed")
                            .outline()
                            .label("管理目标实例")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(TaskNav::Manage(manage.clone(), mod_result))
                            })),
                    )
                    .child(
                        Button::new("task-diagnostics")
                            .ghost()
                            .label("查看运行诊断")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(TaskNav::Diagnostics(id.clone()))
                            })),
                    );
            }
            body = body.child(controls);
            if terminal && self.confirming(&detail.task_id, &detail.execution_id) {
                let id = detail.task_id.clone();
                let exec = detail.execution_id.clone();
                body = body
                    .child(if recover_import {
                        "放弃后将清理本次导入的私有暂存内容，无法再从此任务继续导入。已发布的实例不受影响。"
                    } else if pack && detail.can_retry && detail.instance_id.is_some() {
                        "移除记录后无法再从此任务继续。已发布的实例和文件会保留。"
                    } else {
                        "只移除这一条任务记录，不删除已安装文件。"
                    })
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("keep-task")
                                    .outline()
                                    .label("保留记录")
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.confirm_remove = None;
                                        cx.notify()
                                    })),
                            )
                            .child(
                                Button::new("confirm-remove-task")
                                    .danger()
                                    .label(if recover_import { "确认放弃导入" } else { "确认移除记录" })
                                    .disabled(self.action_busy)
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.dismiss(id.clone(), exec.clone(), cx)
                                    })),
                            ),
                    )
            }
            if let Some(imported) = detail
                .result
                .as_ref()
                .map(|v| v.get("imported").unwrap_or(v))
                && let Some(note) = imported["manual_notice"].as_str()
            {
                body = body.child(format!(
                    "包内已交付 {} 个受管文件。{}",
                    imported["managed_files"].as_u64().unwrap_or_default(),
                    note
                ));
            }
            if detail.kind == "url"
                && detail.state == State::Succeeded
                && let Some(result) = detail.result.as_ref().and_then(|v| {
                    serde_json::from_value::<ylmcl_contract::UrlDownloadResult>(v.clone()).ok()
                })
            {
                use ylmcl_contract::UrlVerification::*;
                body = body
                    .child(format!("下载时保存到　{}", crate::java::path_text(&result.path)))
                    .child(match result.verification {
                        LocalFingerprint => "仅计算了本地指纹，未与外部校验值比对。",
                        ProvidedChecksum => "下载时与指定的 SHA-1 一致。",
                        SourceChecksum => "下载时与平台清单的校验值一致。",
                    });
                if result.path.is_absolute() {
                    let mut actions = div().flex().gap_2();
                    if let Ok(path) = crate::player::import::pack_path(&result.path) {
                        let path = path.to_owned();
                        actions = actions.child(
                            Button::new("task-import")
                                .outline()
                                .label("按整合包导入…")
                                .on_click(cx.listener(move |_, _, _, cx| cx.emit(TaskNav::Import(path.clone())))),
                        );
                    }
                    body = body.child(actions.child(
                        Button::new("task-reveal")
                            .outline()
                            .label("定位下载文件")
                            .on_click(move |_, _, cx| cx.reveal_path(&result.path)),
                    ));
                }
            }
            if !recover_import && let Some(url) = detail
                .source_page
                .as_deref()
                .and_then(|s| reqwest::Url::parse(s).ok())
                .filter(|u| {
                    matches!(u.scheme(), "http" | "https")
                        && u.username().is_empty()
                        && u.password().is_none()
                })
            {
                let mut links = div().flex().gap_2()
                        .child(
                            Button::new("task-source")
                                .outline()
                                .label("打开来源")
                                .on_click(move |_, _, cx| cx.open_url(url.as_str())),
                        );
                if matches!(detail.state, State::Failed | State::RequiresResume) {
                    links = links.child(
                            Button::new("task-import")
                                .outline()
                                .label("导入本地整合包")
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(TaskNav::Import(String::new())))),
                        );
                }
                body = body.child(links)
            }
            if detail.kind == "resource"
                && let Some(r) = detail
                    .result
                    .as_ref()
                    .and_then(|v| v.get("receipt"))
                    .and_then(|v| {
                        serde_json::from_value::<ylmcl_contract::ResourceReceipt>(v.clone()).ok()
                    })
                    .filter(|r| Some(&r.instance_id) == detail.instance_id.as_ref())
            {
                let target = ylmcl_contract::ResourceHandleRequest {
                    instance_id: r.instance_id.clone(),
                    receipt_id: r.receipt_id.clone(),
                };
                body = body
                    .child(format!(
                        "安装位置：{} · {}",
                        r.relative_path,
                        bytes(r.size_bytes)
                    ))
                    .child(
                        div().child(
                            Button::new("check-receipt")
                                .outline()
                                .label("核对文件收据")
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.check_receipt(target.clone(), cx)
                                })),
                        ),
                    );
            }
            if let Some(a) = &detail.execution.activity
                && !a.current_files.is_empty()
            {
                body = body.child("当前文件");
                for f in &a.current_files {
                    body = body.child(format!("{} · {}", f.role, f.name))
                }
            }
            body = body.child(self.log.panel(w, cx));
            if !detail.previous_attempts.is_empty() {
                body = body.child(
                    self.previous
                        .button("previous-attempts", "此前的执行", w, cx)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.previous.toggle(cx.reduce_motion());
                            cx.notify()
                        })),
                );
                if self.previous.open() {
                    for a in &detail.previous_attempts {
                        body = body.child(format!(
                            "第 {} 次 · {}",
                            a.attempt,
                            a.error.as_ref().map_or("执行已中断", |e| &e.message)
                        ));
                    }
                }
            }
            for msg in [
                detail.error.as_ref().map(|e| &e.message),
                detail.persistence_error.as_ref(),
                detail.control_reason.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                body = body.child(div().text_sm().child(msg.clone()))
            }
            if !detail.execution.failed_files.is_empty() {
                let files = detail.execution.failed_files.clone();
                let extra = detail.execution.failed_files_dropped;
                body = body.child(
                    Button::new("failure-details")
                        .outline()
                        .label("查看失败文件")
                        .on_click(move |_, w, cx| {
                            use gpui_kit::component::WindowExt;
                            let files = files.clone();
                            w.open_dialog(cx, move |d, _, cx| {
                                let mut items = div()
                                    .id("failed-files")
                                    .max_h(px(370.))
                                    .overflow_y_scroll()
                                    .flex()
                                    .flex_col()
                                    .gap_3();
                                if extra > 0 {
                                    items = items.child(format!(
                                        "另有 {extra} 条未保留，以下是引擎保存的记录。"
                                    ))
                                }
                                for item in &files {
                                    items = items.child(
                                        div()
                                            .pt_2()
                                            .border_t_1()
                                            .border_color(cx.theme().border)
                                            .child(item.path.clone())
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(item.message.clone()),
                                            ),
                                    )
                                }
                                d.centered().w(px(700.)).title("失败文件").child(items)
                            });
                        }),
                );
            }
            if !detail.stages.is_empty() {
                body = body.child(
                    self.stage_fold
                        .button("task-stages", "查看任务明细", w, cx)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.stage_fold.toggle(cx.reduce_motion());
                            cx.notify()
                        })),
                );
            }
            for stage in detail.stages.iter().filter(|_| self.stage_fold.open()) {
                use ylmcl_contract::DownloadStageState::*;
                let (caption, ink) = match stage.state {
                    Waiting if !matches!(detail.state, State::Running | State::Paused | State::Cancelling) =>
                        ("未开始", cx.theme().muted_foreground),
                    Waiting => ("等待", cx.theme().muted_foreground),
                    Active if detail.state != State::Running => (state(detail.state), cx.theme().muted_foreground),
                    Active => ("进行中", cx.theme().primary),
                    Done => ("完成", cx.theme().foreground),
                    Incomplete if matches!(detail.state, State::Cancelled | State::RequiresResume) =>
                        ("未完成", cx.theme().muted_foreground),
                    Incomplete => ("未完成", cx.theme().danger),
                };
                let progress = stage_amount(stage).unwrap_or_default();
                let label = stage_label(&detail.kind, &stage.id);
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .py_2()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .id(SharedString::from(format!("task-stage-{}", stage.id)))
                        .role(Role::Label)
                        .test_support()
                        .aria_label(format!("{label} · {caption} {progress}").trim_end().to_string())
                        .child(div().flex_1().child(label))
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(progress),
                        )
                        .child(div().w(px(68.)).text_sm().text_color(ink).child(caption)),
                );
            }
        } else {
            for (label, rows) in [("正在进行", &page.active), ("历史任务", &page.history)] {
                body = body.child(
                    div()
                        .pt_4()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_lg()
                        .child(format!("{label}　{}", rows.len())),
                );
                if rows.is_empty() {
                    body = body.child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("暂无任务")
                            .child(
                                Button::new("empty-download-game")
                                    .outline()
                                    .label("下载游戏")
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(TaskNav::Game))),
                            ),
                    )
                }
                for task in rows {
                    let id = task.task_id.clone();
                    body = body.child(
                        Button::new(SharedString::from(format!("task-{id}")))
                            .ghost()
                            .accessibility_label(format!("查看任务：{}", task.title))
                            .w_full()
                            .h(px(42.))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(task.title.clone())
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(state(task.state)),
                                    ),
                            )
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.select(Some(id.clone()), cx)),
                            ),
                    );
                }
            }
            if page.more {
                body = body.child(
                    Button::new("older-tasks")
                        .outline()
                        .label("更多历史任务")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.pages += 1;
                            s.page = None;
                            s.serial += 1;
                            s.read_busy = false;
                            s.read(cx);
                            cx.notify()
                        })),
                )
            }
            for msg in &page.issues {
                body = body.child(
                    div()
                        .text_color(cx.theme().danger)
                        .text_sm()
                        .child(msg.clone()),
                )
            }
        }
        body = body.child(
            self.origins
                .button("origins", "下载源活动", w, cx)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.origins.toggle(cx.reduce_motion());
                    if s.origins.open() {
                        s.read(cx)
                    }
                    cx.notify()
                })),
        );
        if self.origins.open() {
            if page.origins.is_empty() {
                body = body.child("暂无来源活动。")
            }
            for r in &page.origins {
                body = body.child(format!(
                    "{}　进行中 {} / {}　等待 {}　已接收 {}{}",
                    r.origin,
                    r.active_requests,
                    r.request_limit,
                    r.queued_requests,
                    bytes(r.network_bytes),
                    r.retry_after_ms
                        .map_or_else(String::new, |v| format!(" · {} 秒后重试", v.div_ceil(1000)))
                ));
            }
        }
        body
    }
}
