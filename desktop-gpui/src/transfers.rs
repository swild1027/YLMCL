//! A projection of the engine's live and persisted tasks. Leaving this page
//! drops observation, not the download. Never infer success from file presence.
mod history;
mod issue;
pub(crate) use issue::resource_summary;
mod launch;
mod link;
mod log;
mod progress;
mod stages;
mod supply;
use crate::ui;
use gpui_kit::{assets::IconName as Glyph, prelude::FluentBuilder as _};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        notification::Notification,
    },
    *,
};
use progress::{stage_amount, stage_label, task_activity};
use std::{sync::Arc, time::Duration};
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::{
    DownloadAction, DownloadKind as Kind, DownloadTaskSnapshot as Snapshot,
    DownloadTaskState as State, DownloadTaskSummary as Summary,
};
#[derive(Clone)]
pub enum TaskNav {
    Return,
    Observe(String),
    ResourceRetry(String, String),
    Retired(String),
    Library(String),
    Manage(String, bool),
    Inherit(String),
    Launch(String),
    Diagnostics(String),
    Game,
    Import(String),
}
impl EventEmitter<TaskNav> for Transfers {}
#[derive(Default, PartialEq, Eq)]
pub(crate) struct Badge {
    pub count: usize,
    pub waiting: usize,
    pub single_waiting: Option<String>,
    installs: Vec<(String, String, State, bool)>,
    phase: String,
    pub attention: Option<&'static str>,
}
// The engine keeps these jobs live so it can accept files and resume them.
// Count tasks here, never the number of files required by a particular job.
fn needs_files(state: State, phase: &str) -> bool {
    state == State::Running && phase == "awaiting_files"
}

fn waiting(task: &Summary) -> bool {
    needs_files(task.state, &task.phase)
}

pub(crate) fn waiting_ink(cx: &App) -> Hsla {
    if cx.theme().background.l > 0.5 {
        rgb(0x895215).into()
    } else {
        rgb(0xffc984).into()
    }
}

impl Badge {
    fn from_tasks(tasks: &[Summary], latest: Option<&Summary>) -> Self {
        let mut badge = Self {
            attention: latest
                .filter(|t| matches!(t.state, State::Failed | State::RequiresResume))
                .map(|t| state(t.state)),
            ..Self::default()
        };
        for t in tasks {
            if waiting(t) {
                badge.waiting += 1;
                badge.single_waiting = (badge.waiting == 1).then(|| t.task_id.clone());
            } else {
                if badge.count == 0 {
                    badge.phase = task_activity(t.state, t.task_kind(), &t.phase).to_owned();
                }
                badge.count += 1;
            }
            if t.task_kind().prepares_game()
                && let Some(id) = &t.instance_id
            {
                badge
                    .installs
                    .push((id.clone(), t.task_id.clone(), t.state, waiting(t)));
            }
        }
        badge
    }

    pub(crate) fn installation(&self, instance: &str) -> Option<(String, &'static str)> {
        let (_, task, state, pending) = self.installs.iter().find(|(id, ..)| id == instance)?;
        Some((
            task.clone(),
            match state {
                State::Running if *pending => "待补齐文件",
                State::Paused => "安装已暂停",
                State::Cancelling => "正在取消",
                _ => "查看安装进度",
            },
        ))
    }
    pub fn description(&self, submitting: bool) -> String {
        if self.waiting > 0 && self.count > 0 {
            format!(
                "{} 项待补齐 · 另有 {} 项任务 · {}",
                self.waiting, self.count, self.phase
            )
        } else if self.waiting > 0 {
            format!("查看全部任务 · {} 项待补齐文件", self.waiting)
        } else if self.count > 0 {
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
                    let (sequence, completed) = svc.download_successes_since(success_cursor);
                    let next = Badge::from_tasks(&live.tasks, live.latest_finished.as_ref());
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
fn completion_title(kind: Kind) -> &'static str {
    match kind {
        Kind::Install | Kind::Pack | Kind::Resource | Kind::ModUpdate => "安装完成",
        Kind::PackImport => "导入完成",
        Kind::Java => "Java 已准备好",
        _ => "下载完成",
    }
}

// One channel for real completion receipts. Replacing it never dismisses an
// unrelated error and does not discard tasks from the durable history list.
struct DownloadNotice;

fn task_label(title: &str, game: Option<&str>) -> String {
    match game {
        Some(name)
            if name
                .strip_prefix(title)
                .is_some_and(|s| s.starts_with(" · 同名 ")) =>
        {
            name.to_owned()
        }
        Some(name) if name != title => format!("{title} · {name}"),
        _ => title.to_owned(),
    }
}

pub(crate) fn clear_download_notice(w: &mut Window, cx: &mut App) {
    w.remove_notification::<DownloadNotice>(cx);
}

fn already_shown(desktop: &crate::Desktop, job: &str, cx: &App) -> bool {
    match desktop.page {
        crate::Page::Transfers => desktop.transfers.as_ref().is_some_and(|t| {
            t.read(cx)
                .selected
                .as_deref()
                .is_none_or(|current| current == job)
        }),
        crate::Page::Resources => desktop
            .resources
            .as_ref()
            .is_some_and(|r| r.read(cx).shows_delivery(job)),
        _ => false,
    }
}

fn show_download_completions(
    desktop: &crate::Desktop,
    mut completed: Vec<Summary>,
    cx: &mut Context<crate::Desktop>,
) {
    let window = desktop.window;
    let owner = cx.weak_entity();
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, w, cx| {
            // A batch can contain both a receipt already in front of the
            // player and an unrelated background completion. Filter by ID
            // immediately before display, then recount and choose the link.
            let Some(shell) = owner.upgrade() else { return };
            let desktop = shell.read(cx);
            completed.retain(|task| !already_shown(desktop, &task.task_id, cx));
            let Some(newest) = completed.last() else {
                return;
            };
            let game = newest
                .instance_id
                .as_ref()
                .and_then(|id| {
                    desktop
                        .shelf
                        .as_ref()?
                        .rows
                        .iter()
                        .find(|row| &row.instance.id == id)
                })
                .map(crate::player::Row::display_name);
            let title = if completed.len() == 1 {
                completion_title(newest.task_kind())
            } else {
                "下载中心 · 任务完成"
            };
            let label = task_label(
                newest
                    .title
                    .strip_prefix("链接下载 · ")
                    .unwrap_or(&newest.title),
                game.as_deref(),
            );
            let text = if completed.len() == 1 {
                format!("{label} · 查看任务")
            } else {
                format!(
                    "{} 项任务完成 · {}：{}",
                    completed.len(),
                    completion_title(newest.task_kind()),
                    label
                )
            };
            let task_id = (completed.len() == 1).then(|| newest.task_id.clone());
            w.push_notification(
                Notification::success(text)
                    .placement(Anchor::BottomRight)
                    .id::<DownloadNotice>()
                    .title(title)
                    .on_click(move |_, w, cx| {
                        let handle = w.window_handle();
                        let owner = owner.clone();
                        let task_id = task_id.clone();
                        cx.defer(move |cx| {
                            let _ = handle.update(cx, |_, _, cx| {
                                owner.update(cx, |d, cx| {
                                    d.open_transfers(task_id, cx);
                                })
                            });
                        })
                    }),
                cx,
            );
        });
    });
}

struct SnapshotPage {
    active: Vec<Summary>,
    scope: history::Scope,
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
        task.state == State::Running
            && !waiting(task)
            && (origins || selected.is_none_or(|id| id == task.task_id))
    })
}

// A slow checkpoint for one attempt must not disable an unrelated task.
struct PendingAction {
    task: String,
    execution: String,
    label: &'static str,
}

impl PendingAction {
    fn key(&self) -> (&str, &str) {
        (&self.task, &self.execution)
    }
}

pub struct Transfers {
    game_labels: std::collections::HashMap<String, String>,
    service: Arc<AppService>,
    runtime: Handle,
    page: Option<SnapshotPage>,
    selected: Option<String>,
    pending_game: Option<TaskNav>,
    scroll: ScrollHandle,
    list_offset: Point<Pixels>,
    scope: history::Scope,
    search: Option<(Entity<component::input::InputState>, Subscription)>,
    visible: bool,
    serial: u64,
    read_busy: bool,
    dirty: bool,
    actions: Vec<PendingAction>,
    note: Option<String>,
    origins: crate::disclosure::Disclosure,
    stage_fold: crate::disclosure::Disclosure,
    previous: crate::disclosure::Disclosure,
    log: log::Log,
    confirm_remove: Option<(String, String)>,
    error_details: Option<(String, String)>,
    observe: Option<Task<()>>,
    timer: Option<Task<()>>,
    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) reads: u64,
    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) detail_reads: u64,
}
impl Transfers {
    pub(crate) fn game_names(&mut self, shelf: &crate::player::Shelf, cx: &mut Context<Self>) {
        self.game_labels.clear();
        self.game_labels.extend(
            shelf
                .rows
                .iter()
                .map(|row| (row.instance.id.clone(), row.display_name())),
        );
        if self.scope.match_games(&self.game_labels) {
            self.read(cx);
        }
        cx.notify();
    }
    fn label(&self, title: &str, id: Option<&str>) -> String {
        task_label(
            title,
            id.and_then(|value| self.game_labels.get(value))
                .map(String::as_str),
        )
    }
    pub fn new(service: Arc<AppService>, runtime: Handle, scroll: ScrollHandle) -> Self {
        Self {
            game_labels: Default::default(),
            service,
            runtime,
            page: None,
            selected: None,
            pending_game: None,
            scroll,
            list_offset: point(px(0.), px(0.)),
            scope: history::Scope::default(),
            search: None,
            visible: false,
            serial: 0,
            read_busy: false,
            dirty: false,
            actions: Vec::new(),
            note: None,
            origins: Default::default(),
            stage_fold: Default::default(),
            previous: Default::default(),
            log: Default::default(),
            confirm_remove: None,
            error_details: None,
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

    pub(crate) fn cached_bytes(&self) -> usize {
        let Some(p) = &self.page else { return 0 };
        let mut bytes = (p.active.capacity() + p.history.capacity()) * size_of::<Summary>()
            + p.origins.capacity() * size_of::<ylmcl_contract::DownloadOriginActivity>();
        for task in p.active.iter().chain(&p.history) {
            bytes += task.task_id.capacity()
                + task.execution_id.capacity()
                + task.title.capacity()
                + task.kind.capacity()
                + task.phase.capacity()
                + task.instance_id.as_ref().map_or(0, String::capacity);
        }
        if let Some(Ok(detail)) = &p.detail {
            bytes += detail.stages.capacity() * size_of::<ylmcl_contract::DownloadStage>()
                + detail.required_files.capacity() * size_of::<ylmcl_contract::PackRequirement>();
        }
        bytes + p.issues.iter().map(String::capacity).sum::<usize>()
    }

    pub(crate) fn release_page(&mut self) {
        if !self.visible {
            self.page = None;
        }
    }

    pub(crate) fn park(&mut self) {
        self.leave();
    }

    pub(crate) fn leave(&mut self) {
        // Rebuilt from the current shelf on every entry.
        self.game_labels = Default::default();
        self.search = None;
        self.stop_observing();
    }

    fn stop_observing(&mut self) {
        if self.pending_game.take().is_some() {
            self.note = None;
        }
        self.confirm_remove = None;
        self.log = Default::default();
        self.visible = false;
        self.serial += 1;
        self.read_busy = false;
        self.dirty = false;
        self.observe = None;
        self.timer = None;
    }

    pub(crate) fn list_offset(&self) -> Point<Pixels> {
        self.list_offset
    }

    pub(crate) fn restore_list_offset(&mut self, offset: Point<Pixels>) {
        self.list_offset = offset;
    }

    pub(crate) fn selected_id(&self) -> Option<String> {
        self.selected.clone()
    }
    pub fn open(&mut self, selected: Option<String>, cx: &mut Context<Self>) {
        self.list_offset = point(px(0.), px(0.));
        self.scroll.set_offset(self.list_offset);
        if self.selected != selected {
            self.stage_fold = Default::default();
            self.previous = Default::default();
        }
        self.error_details = None;
        self.selected = selected;
        self.confirm_remove = None;
        self.note = None;
        self.resume(cx);
    }

    pub(crate) fn resume(&mut self, cx: &mut Context<Self>) {
        // A control request can fail while the window is parked. Resubscribing
        // to progress must not acknowledge that result on the user's behalf.
        // set_page has just supplied the current display names. Restart the
        // subscription without throwing away what the shelf handed us.
        self.stop_observing();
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
        let scope = self.scope.clone();
        // History only needs a new snapshot when the engine revision or
        // requested count changes. Detail progress can change independently.
        let known = self
            .page
            .as_ref()
            .filter(|p| p.scope == scope)
            .map(|p| p.history_revision);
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
                let history = scope.load(&svc);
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
            (
                live,
                history,
                history_revision,
                scope,
                detail,
                id,
                origins,
                reuse,
            )
        });
        cx.spawn(async move |view, cx| {
            let r = task.await;
            let _ = view.update(cx, |s, cx| {
                if s.serial == serial && s.visible {
                    s.read_busy = false;
                    match r {
                        Ok((
                            live,
                            history,
                            history_revision,
                            scope,
                            detail,
                            id,
                            origins,
                            reuse,
                        )) => {
                            if scope != s.scope {
                                s.read(cx);
                                return;
                            }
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
                            if history.is_empty() && !more && scope.offset > 0 {
                                s.scope.offset = 0;
                                s.read(cx);
                                return;
                            }
                            if s.selected == id
                                && detail.as_ref().is_some_and(|r| {
                                    r.as_ref().is_ok_and(|d| {
                                        d.state == State::Cancelled && d.persistence_error.is_none()
                                    })
                                })
                            {
                                if let Some(id) = id {
                                    cx.emit(TaskNav::Retired(id));
                                }
                                s.select(None, cx);
                                s.note = Some("任务已取消。".into());
                                return;
                            }
                            if let Some(Ok(snap)) = detail.as_ref().filter(|_| s.selected == id) {
                                s.log.bind(snap, s.service.clone(), &s.runtime);
                            }
                            s.page = Some(SnapshotPage {
                                origins,
                                scope,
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
        if self.selected.is_none() && id.is_some() {
            self.list_offset = self.scroll.offset();
        }
        if self.visible {
            self.scroll.set_offset(if id.is_some() {
                point(px(0.), px(0.))
            } else {
                self.list_offset
            });
        }
        self.confirm_remove = None;
        self.stage_fold = Default::default();
        self.previous = Default::default();
        self.log = Default::default();
        self.pending_game = None;
        self.error_details = None;
        self.selected = id;
        self.note = None;
        if let Some(page) = self.page.as_mut() {
            page.detail = None
        }
        self.read(cx);
        cx.notify()
    }
    /// A receipt may be visible a frame before its library row. A departure
    /// or another selection cancels the navigation, never the install.
    pub(crate) fn await_game(&mut self, target: TaskNav, cx: &mut Context<Self>) {
        self.pending_game = Some(target);
        self.note = Some("正在同步游戏库…".into());
        cx.notify();
    }

    pub(crate) fn shelf_ready(
        &mut self,
        shelf: Option<&crate::player::Shelf>,
        cx: &mut Context<Self>,
    ) {
        let Some(next) = self.pending_game.take() else {
            return;
        };
        let id = match &next {
            TaskNav::Manage(id, _) | TaskNav::Library(id) | TaskNav::Inherit(id) => id,
            _ => return,
        };
        if shelf.is_some_and(|s| s.rows.iter().any(|row| &row.instance.id == id)) {
            self.note = None;
            cx.emit(next);
        } else {
            self.note = Some(
                if shelf.is_some() {
                    "游戏库里已找不到这份游戏。请检查它是否已移除或隐藏。"
                } else {
                    "暂时无法读取游戏库，请稍后再试。"
                }
                .into(),
            );
        }
        cx.notify();
    }

    fn active_attempt(&self) -> Option<(&str, &str)> {
        let detail = self.page.as_ref()?.detail.as_ref()?.as_ref().ok()?;
        (self.selected.as_deref() == Some(&detail.task_id))
            .then_some((detail.task_id.as_str(), detail.execution_id.as_str()))
    }

    fn action_pending(&self) -> Option<&'static str> {
        let selected = self.active_attempt()?;
        self.actions
            .iter()
            .find(|p| p.key() == selected)
            .map(|p| p.label)
    }

    fn begin_action(&mut self, id: &str, execution: &str, label: &'static str) -> bool {
        if self.active_attempt() != Some((id, execution)) || self.action_pending().is_some() {
            return false;
        }
        self.note = None;
        self.actions.push(PendingAction {
            task: id.to_owned(),
            execution: execution.to_owned(),
            label,
        });
        true
    }

    fn end_action(&mut self, target: (&str, &str)) -> bool {
        self.actions.retain(|p| p.key() != target);
        self.selected.as_deref() == Some(target.0)
            && self
                .active_attempt()
                .is_none_or(|current| current == target)
    }

    fn check_receipt(&mut self, r: ylmcl_contract::ResourceReceipt, cx: &mut Context<Self>) {
        let Some((task_id, execution_id)) = self.active_attempt() else {
            return;
        };
        let (task_id, execution_id) = (task_id.to_owned(), execution_id.to_owned());
        let svc = self.service.clone();
        let task = self
            .runtime
            .spawn_blocking(move || svc.check_reviewed_resource(&r));
        cx.spawn(async move |v, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if s.active_attempt() == Some((&task_id, &execution_id)) {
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
        self.confirm_remove
            .as_ref()
            .is_some_and(|(task, attempt)| task == id && attempt == execution)
    }

    fn dismiss(&mut self, id: String, exec: String, cx: &mut Context<Self>) {
        if !self.confirming(&id, &exec) || !self.begin_action(&id, &exec, "正在移除记录…") {
            return;
        }
        let svc = self.service.clone();
        let target = (id.clone(), exec.clone());
        let task = self.runtime.spawn_blocking(move || {
            svc.dismiss_download_attempt(&id, Some(&exec))
                .map_err(|e| e.message)
        });
        cx.spawn(async move |v, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.finish_dismiss((&target.0, &target.1), r, cx);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn finish_dismiss(
        &mut self,
        target: (&str, &str),
        result: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        // The disk can finish after the player has opened another receipt.
        // Never reset its confirmation, note or scroll position.
        if result.is_ok() {
            cx.emit(TaskNav::Retired(target.0.to_owned()));
        }
        if !self.end_action(target) {
            if result.is_ok() && self.visible {
                self.read(cx);
            }
            return;
        }
        self.confirm_remove = None;
        match result {
            Ok(()) => {
                self.page = None;
                self.select(None, cx);
            }
            Err(e) => {
                self.note = Some(e);
                self.read(cx);
            }
        }
    }

    fn act(
        &mut self,
        id: String,
        execution: String,
        action: Option<DownloadAction>,
        wake: bool,
        cx: &mut Context<Self>,
    ) {
        let label = match action {
            None if wake => "正在重新连接…",
            Some(DownloadAction::Cancel) => "正在取消…",
            Some(DownloadAction::Pause) => "正在暂停…",
            Some(DownloadAction::Resume) => "正在恢复…",
            None => "正在重新提交…",
        };
        if !self.begin_action(&id, &execution, label) {
            return;
        }
        let svc = self.service.clone();
        let target = (id.clone(), execution.clone());
        let task = self.runtime.spawn_blocking(move || match action {
            Some(action) => match svc
                .control_download_attempt(&id, Some(&execution), action)
                .map_err(|e| e.message)?
            {
                true => Ok(None),
                false => Err("此阶段已不能执行该操作，请查看最新状态".to_owned()),
            },
            None if wake => match svc
                .retry_waiting_download(&id, &execution)
                .map_err(|e| e.message)?
            {
                true => Ok(None),
                false => Err("等待状态已经变化，请查看最新进度。".into()),
            },
            None => svc
                .retry_download_attempt(&id, Some(&execution))
                .map(|job| match job.task_kind() {
                    Kind::Install | Kind::Pack | Kind::PackImport => {
                        Some(TaskNav::Observe(job.task_id))
                    }
                    Kind::Resource => Some(TaskNav::ResourceRetry(job.task_id, job.execution_id)),
                    _ => None,
                })
                .map_err(|e| e.message),
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.end_action((&target.0, &target.1)) {
                    s.note = r.as_ref().err().cloned()
                }
                if let Ok(Some(event)) = r {
                    cx.emit(event);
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
    if detail.task_kind().is_pack()
        && matches!(
            detail.state,
            State::RequiresResume | State::Failed | State::Cancelled
        )
        && let Some(target) = &detail.instance_id
        && service.instance(target).is_err()
    {
        detail.instance_id = None;
    }
    Ok(detail)
}

fn pack_recovery(
    kind: Kind,
    state: State,
    can_retry: bool,
    published: bool,
) -> Option<&'static str> {
    if !can_retry || state != State::RequiresResume {
        return None;
    }
    match (kind, published) {
        (Kind::Pack | Kind::PackImport, false) => Some("继续导入"),
        (Kind::Pack | Kind::Install, true) => Some("继续安装"),
        _ => None,
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::{Kind, State, pack_recovery};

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
    fn pending_files_never_inflate_running_progress_or_link_an_arbitrary_pack() {
        let job = |id: &str, phase: &str| super::Summary {
            task_id: id.to_owned(),
            execution_id: "test".into(),
            kind: "pack".into(),
            title: "same".into(),
            instance_id: Some(id.to_owned()),
            created_unix_ms: 0,
            state: State::Running,
            phase: phase.to_owned(),
        };
        let one = job("one", "awaiting_files");
        let busy = job("two", "downloading");
        let other = job("three", "awaiting_files");
        let badge = super::Badge::from_tasks(&[one.clone(), busy.clone()], None);
        assert_eq!((badge.waiting, badge.count), (1, 1));
        assert_eq!(badge.single_waiting.as_deref(), Some("one"));
        assert_eq!(badge.installation("one").unwrap().1, "待补齐文件");
        assert_eq!(badge.installation("two").unwrap().1, "查看安装进度");
        let mut items = [one, other];
        let badge = super::Badge::from_tasks(&items, None);
        assert_eq!((badge.waiting, badge.count), (2, 0));
        assert!(badge.single_waiting.is_none());
        assert!(!super::needs_tick(&items, None, true));
        items[0].state = State::Cancelling;
        let badge = super::Badge::from_tasks(&items, None);
        assert_eq!(badge.single_waiting.as_deref(), Some("three"));
        items[1].state = State::Failed;
        assert!(!super::waiting(&items[1]));
    }

    #[test]
    fn publication_and_recovery_are_independent() {
        let interrupted = State::RequiresResume;
        for kind in [Kind::Pack, Kind::PackImport] {
            assert_eq!(
                pack_recovery(kind, interrupted, true, false),
                Some("继续导入")
            );
            assert_eq!(pack_recovery(kind, interrupted, false, false), None);
            assert_eq!(pack_recovery(kind, State::Failed, true, false), None);
        }
        assert_eq!(
            pack_recovery(Kind::Pack, interrupted, true, true),
            Some("继续安装")
        );
        assert_eq!(
            pack_recovery(Kind::Install, interrupted, true, true),
            Some("继续安装")
        );
        assert_eq!(pack_recovery(Kind::Install, interrupted, false, true), None);
        assert_eq!(pack_recovery(Kind::Url, interrupted, true, false), None);
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod parked_tests {
    use super::{AppService, Arc, Transfers};
    use gpui_kit::{AppContext as _, TestAppContext};

    #[gpui_kit::test]
    async fn late_removal_and_parked_handoff_never_replace_another_selection(
        cx: &mut TestAppContext,
    ) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let service = Arc::new(AppService::new(Default::default()).unwrap());
        cx.update(|cx| {
            let view =
                cx.new(|_| Transfers::new(service, runtime.handle().clone(), Default::default()));
            view.update(cx, |s, cx| {
                s.open(Some("older".into()), cx);
                s.await_game(super::TaskNav::Manage("from-older".into(), true), cx);
                s.select(Some("newer".into()), cx);
                assert!(s.pending_game.is_none());
                s.confirm_remove = Some(("newer".into(), "current".into()));
                s.note = Some("newer".into());
                s.finish_dismiss(("older", "before"), Ok(()), cx);
                s.finish_dismiss(("older", "before"), Err("older".into()), cx);
                assert_eq!(s.selected.as_deref(), Some("newer"));
                assert!(s.confirming("newer", "current"));
                assert_eq!(s.note.as_deref(), Some("newer"));
                s.await_game(super::TaskNav::Library("gone".into()), cx);
                s.shelf_ready(None, cx);
                assert!(s.note.as_ref().is_some_and(|v| v.contains("游戏库")));
                s.await_game(super::TaskNav::Library("gone".into()), cx);
                s.leave();
                assert!(s.pending_game.is_none());
                assert!(s.note.is_none());
                assert!(s.confirm_remove.is_none());
            });
        });
    }

    #[gpui_kit::test]
    async fn checkpoint_only_disables_its_own_attempt(cx: &mut TestAppContext) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let service = Arc::new(AppService::new(Default::default()).unwrap());
        cx.update(|cx| {
            let view = cx.new(|_| Transfers::new(service, runtime.handle().clone(), Default::default()));
            view.update(cx, |s, cx| {
                let show = |s: &mut Transfers, task: &str, execution: &str| {
                    s.selected = Some(task.into());
                    let detail: super::Snapshot = serde_json::from_value(serde_json::json!({
                        "task_id":task, "execution_id":execution, "execution":ylmcl_contract::DownloadExecutionDetails::default(),
                        "attempt":1, "kind":"pack", "title":task, "state":"running", "phase":"awaiting_files",
                        "created_unix_ms":0, "updated_unix_ms":0, "stages":[], "network_bytes":0, "total_bytes_complete":false,
                        "can_pause":false, "can_resume":false, "can_cancel":true, "can_retry":false, "previous_attempts":[]
                    })).unwrap();
                    s.page = Some(super::SnapshotPage{
                        active:vec![],scope:Default::default(),history:vec![],more:false,issues:vec![],
                        detail:Some(Ok(detail)),history_revision:0,origins:vec![],
                    });
                };
                show(s, "a", "old");
                assert!(s.begin_action("a", "old", "cancel"));
                assert!(!s.begin_action("a", "old", "again"));
                show(s, "b", "other");
                assert!(s.action_pending().is_none());
                assert!(!s.begin_action("a", "old", "stale"));
                assert!(s.begin_action("b", "other", "pause"));
                show(s, "a", "new");
                assert!(s.action_pending().is_none());
                assert!(s.begin_action("a", "new", "new cancel"));
                s.note = Some("new note".into());
                s.finish_dismiss(("a", "old"), Err("stale".into()), cx);
                assert_eq!(s.note.as_deref(), Some("new note"));
                assert_eq!(s.action_pending(), Some("new cancel"));
                assert!(s.end_action(("a", "new")));
                show(s, "b", "other");
                assert_eq!(s.action_pending(), Some("pause"));
                assert!(s.end_action(("b", "other")));
                assert!(s.actions.is_empty());
            });
        });
    }

    #[gpui_kit::test]
    async fn resuming_a_parked_task_keeps_the_action_result(cx: &mut TestAppContext) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let service = Arc::new(AppService::new(Default::default()).unwrap());
        cx.update(|cx| {
            let view =
                cx.new(|_| Transfers::new(service, runtime.handle().clone(), Default::default()));
            view.update(cx, |s, cx| {
                s.open(Some("fixture".into()), cx);
                s.game_labels.insert("game".into(), "label".into());
                s.park();
                assert_eq!(s.game_labels.capacity(), 0);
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
fn state_color(state: State, cx: &App) -> Hsla {
    let t = cx.theme();
    match state {
        State::Running | State::Succeeded => t.primary,
        State::Failed => t.danger,
        State::Paused | State::RequiresResume => waiting_ink(cx),
        State::Cancelled | State::Cancelling => t.muted_foreground,
    }
}

fn kind_icon(kind: Kind) -> Glyph {
    match kind {
        Kind::Install => Glyph::Gamepad2,
        Kind::Pack | Kind::PackImport => Glyph::Package,
        Kind::ModUpdate | Kind::Resource => Glyph::Puzzle,
        Kind::Java => Glyph::Coffee,
        _ => Glyph::CloudDownload,
    }
}
fn received_time(ms: u64) -> Option<String> {
    chrono::DateTime::from_timestamp_millis(i64::try_from(ms).ok()?).map(|time| {
        time.with_timezone(&chrono::Local)
            .format("%Y/%m/%d   %H:%M")
            .to_string()
    })
}

impl Render for Transfers {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.selected.is_none() && self.search.is_none() {
            self.init_search(w, cx);
        }
        let t = cx.theme();
        let back = if self.selected.is_some() {
            Button::new("back-to-tasks")
                .ghost()
                .icon(ui::icon(Glyph::ArrowLeft))
                .label("返回任务列表")
                .on_click(cx.listener(|s, _, _, cx| s.select(None, cx)))
        } else {
            Button::new("back-to-browse")
                .ghost()
                .icon(ui::icon(Glyph::ArrowLeft))
                .accessibility_label("返回浏览")
                .tooltip("返回打开下载任务前的页面")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(TaskNav::Return)))
        };
        let mut body=ui::column().gap_3().child(ui::row().flex_wrap().gap_4()
            .child(ui::row().child(back)
                .when(self.selected.is_none(), |b|b.child(ui::heading("下载任务"))
                    .child(ui::explain("task-guide","任务与安装","离开这页不会停止后台任务。完成后打开任务可以查看结果。",
                        "下载文件后仍需选择是否导入。安装游戏不会自动进入世界。历史记录里可核对来源、文件和日志。",cx))))
            .child(Button::new("from-link").outline().h(px(36.)).label("从链接下载")
                .icon(ui::icon(Glyph::CloudDownload))
                .on_click(cx.listener(|s,_,w,cx|s.link(w,cx)))));
        if let Some(note) = &self.note {
            body = body.child(ui::message(note.clone(), false, cx))
        }
        let Some(page) = &self.page else {
            return body.child("正在读取任务…");
        };
        if self.selected.is_some() {
            let detail = match &page.detail {
                None => return body.child("正在读取任务详情…"),
                Some(Err(e)) => return body.child(e.clone()),
                Some(Ok(s)) => s,
            };
            let file = if detail.task_kind() == Kind::Url && detail.state == State::Succeeded {
                detail
                    .result
                    .as_ref()
                    .and_then(|v| v.get("path"))
                    .and_then(|v| v.as_str())
                    .and_then(|s| std::path::Path::new(s).file_name())
                    .and_then(|s| s.to_str())
            } else {
                None
            };
            let pending = needs_files(detail.state, &detail.phase);
            let ink = if pending {
                waiting_ink(cx)
            } else {
                state_color(detail.state, cx)
            };
            let action = self.action_pending();
            let blurb = if let Some(label) = action {
                label
            } else if pending {
                "待补齐文件"
            } else if detail.state == State::Succeeded {
                completion_title(detail.task_kind())
            } else {
                state(detail.state)
            };
            let title = self.label(file.unwrap_or(&detail.title), detail.instance_id.as_deref());
            let headline = ui::panel(cx).gap_3().child(
                ui::row()
                    .gap_4()
                    .child(
                        div()
                            .size(px(49.))
                            .flex_shrink_0()
                            .rounded(px(12.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(ink.opacity(0.11))
                            .child(
                                component::Icon::from(kind_icon(detail.task_kind()))
                                    .size(px(25.))
                                    .text_color(ink),
                            ),
                    )
                    .child(
                        ui::column()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .id("task-title")
                                    .role(Role::Label)
                                    .aria_label(title.clone())
                                    .test_support()
                                    .text_size(px(22.))
                                    .line_height(px(30.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(title),
                            )
                            .child(
                                ui::row()
                                    .flex_wrap()
                                    .child(ui::tag(blurb, ink))
                                    .children(
                                        received_time(detail.created_unix_ms)
                                            .map(|v| ui::note(format!("创建于 {v}"), cx)),
                                    )
                                    .child(ui::note(format!("第 {} 次尝试", detail.attempt), cx)),
                            ),
                    ),
            );
            body = body.child(headline.child(stages::headline(detail, cx)));
            if let Some(e) = &detail.control_reason {
                body = body.child(ui::note(e.clone(), cx))
            }
            if self.waiting_pack().is_some() {
                body = body.child(Self::supply_panel(detail, action.is_some(), cx));
            }
            let pack = detail.task_kind().is_pack();
            let recovery = pack_recovery(
                detail.task_kind(),
                detail.state,
                detail.can_retry,
                detail.instance_id.is_some(),
            );
            let recover_import = recovery.is_some() && detail.instance_id.is_none();
            let wake = detail.state == State::Running
                && detail.phase == "waiting_network"
                && detail.can_cancel;
            let retry_label = if wake {
                "立即重试"
            } else {
                recovery.unwrap_or("重试任务")
            };
            let mut controls = ui::row().flex_wrap();
            if detail.state == State::Failed
                && detail.task_kind() == Kind::Resource
                && detail
                    .error
                    .as_ref()
                    .and_then(AppService::resource_conflict_name)
                    .is_some()
            {
                controls = controls.child(self.conflict_button(cx));
            }
            for (allowed, label, action) in [
                (detail.can_pause, "暂停", Some(DownloadAction::Pause)),
                (detail.can_resume, "继续", Some(DownloadAction::Resume)),
                (detail.can_cancel, "取消任务", Some(DownloadAction::Cancel)),
                (detail.can_retry || wake, retry_label, None),
            ] {
                if allowed {
                    let id = detail.task_id.clone();
                    let exec = detail.execution_id.clone();
                    controls = controls.child(
                        Button::new(label)
                            .outline()
                            .label(label)
                            .disabled(self.action_pending().is_some())
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.act(id.clone(), exec.clone(), action, wake, cx)
                            })),
                    )
                }
            }
            let terminal = !matches!(
                detail.state,
                State::Running | State::Paused | State::Cancelling
            );
            if detail.state == State::Succeeded
                && let Some(id) = detail.instance_id.clone()
            {
                if detail.task_kind().installs_game() {
                    let launch = id.clone();
                    controls = controls.child(
                        Button::new("launch-completed-game")
                            .primary()
                            .label("启动游戏")
                            .h(px(38.))
                            .icon(ui::icon(Glyph::Play))
                            .tooltip("启动刚安装的这份游戏。游戏窗口打开后，首页会记住它。")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(TaskNav::Launch(launch.clone()))
                            })),
                    )
                }
                if detail.task_kind().prepares_game() {
                    let game = id.clone();
                    controls = controls.child(
                        Button::new("task-keys")
                            .outline()
                            .label("继承快捷键…")
                            .tooltip("从另一份游戏选择要继承的按键，不改变首页选择")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(TaskNav::Inherit(game.clone()))
                            })),
                    );
                }
                if detail.task_kind() == Kind::PackImport {
                    let key = id.clone();
                    controls = controls.child(
                        Button::new("find-imported-game")
                            .primary()
                            .h(px(38.))
                            .label("在游戏库查看")
                            .icon(ui::icon(Glyph::Gamepad2))
                            .tooltip("副本已保存在本机。可以在游戏库继续安装，不会自动启动。")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(TaskNav::Library(key.clone()))
                            })),
                    );
                }
                let mod_result = detail.task_kind() == Kind::ModUpdate
                    || detail
                        .result
                        .as_ref()
                        .and_then(|v| v.pointer("/receipt/relative_path"))
                        .and_then(|v| v.as_str())
                        .is_some_and(|p| p.replace('\\', "/").starts_with("mods/"));
                controls = controls.child(
                    Button::new("manage-completed")
                        .outline()
                        .label(if mod_result {
                            "管理模组"
                        } else {
                            "管理游戏"
                        })
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(TaskNav::Manage(id.clone(), mod_result))
                        })),
                );
            }
            // Only a completed job has a public game target. A paused pack
            // import can already hold an id for an unpublished candidate.
            if detail.error.is_some() || detail.persistence_error.is_some() {
                body = body.child(self.problem_panel(detail, controls, cx));
            } else if !terminal
                || detail.can_retry
                || (detail.state == State::Succeeded && detail.instance_id.is_some())
            {
                body = body.child(controls);
            }
            let imported = detail
                .result
                .as_ref()
                .map(|v| v.get("imported").unwrap_or(v));
            if let Some(note) = imported.and_then(|v| v["launch_notice"].as_str()) {
                body = body.child(
                    ui::note(note.to_owned(), cx)
                        .id("pack-launch-notice")
                        .test_support()
                        .role(Role::Label)
                        .aria_label(note.to_owned()),
                );
            }
            body = body.children(stages::steps(detail, cx));
            if let Some(imported) = imported
                && let Some(note) = imported["manual_notice"].as_str()
            {
                body = body.child(format!(
                    "包内已交付 {} 个受管文件。{}",
                    imported["managed_files"].as_u64().unwrap_or_default(),
                    note
                ));
            }
            if detail.task_kind() == Kind::Url
                && detail.state == State::Succeeded
                && let Some(result) = detail.result.as_ref().and_then(|v| {
                    serde_json::from_value::<ylmcl_contract::UrlDownloadResult>(v.clone()).ok()
                })
            {
                use ylmcl_contract::UrlVerification::*;
                body = body
                    .child(ui::note(
                        format!("保存位置　{}", crate::java::path_text(&result.path)),
                        cx,
                    ))
                    .child(match result.verification {
                        LocalFingerprint => "仅计算了本地指纹，未与外部校验值比对。",
                        ProvidedChecksum => "下载时与指定的 SHA-1 一致。",
                        SourceChecksum => "下载时与平台清单的校验值一致。",
                    });
                if detail.source_page.is_none() {
                    body = body.child(ui::note(
                        "未保存可再次打开的来源页面。临时链接不会保留供重用。",
                        cx,
                    ))
                }
                if result.path.is_absolute() {
                    let mut actions = div().flex().gap_2();
                    if let Ok(path) = crate::player::import::pack_path(&result.path) {
                        let path = path.to_owned();
                        actions = actions.child(
                            Button::new("task-import")
                                .outline()
                                .primary()
                                .icon(ui::icon(Glyph::PackagePlus))
                                .label("按整合包导入…")
                                .tooltip("带着这份文件打开确认窗口，由你决定是否安装")
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(TaskNav::Import(path.clone()))
                                })),
                        );
                    }
                    body = body.child(
                        actions.child(
                            Button::new("task-reveal")
                                .outline()
                                .label("定位下载文件")
                                .icon(ui::icon(Glyph::FolderOpen))
                                .on_click(move |_, _, cx| cx.reveal_path(&result.path)),
                        ),
                    );
                }
            }
            if !recover_import
                && let Some(url) = detail
                    .source_page
                    .as_deref()
                    .and_then(|s| reqwest::Url::parse(s).ok())
                    .filter(|u| {
                        matches!(u.scheme(), "http" | "https")
                            && u.username().is_empty()
                            && u.password().is_none()
                    })
            {
                let mut links = div().flex().gap_2().child(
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
                            .on_click(
                                cx.listener(|_, _, _, cx| cx.emit(TaskNav::Import(String::new()))),
                            ),
                    );
                }
                body = body.child(links)
            }
            if detail.task_kind() == Kind::Resource
                && let Some(r) = detail
                    .result
                    .as_ref()
                    .and_then(|v| v.get("receipt"))
                    .and_then(|v| {
                        serde_json::from_value::<ylmcl_contract::ResourceReceipt>(v.clone()).ok()
                    })
                    .filter(|r| Some(&r.instance_id) == detail.instance_id.as_ref())
            {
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
                                .on_click(
                                    cx.listener(move |s, _, _, cx| s.check_receipt(r.clone(), cx)),
                                ),
                        ),
                    );
            }
            if !pending
                && let Some(a) = &detail.execution.activity
                && !a.current_files.is_empty()
            {
                body = body.child(ui::section("正在处理的文件"));
                for f in &a.current_files {
                    let role = if f.role == "pack_file" {
                        "整合包"
                    } else {
                        &f.role
                    };
                    body = body.child(format!("{role} · {}", f.name))
                }
            }
            if terminal {
                let task = detail.task_id.clone();
                let execution = detail.execution_id.clone();
                body = body.child(
                    div().flex().justify_end().child(
                        Button::new("remove-record")
                            .ghost()
                            .icon(ui::icon(Glyph::Trash))
                            .tooltip(if recover_import {
                                "先查看会清理的暂存范围"
                            } else {
                                "只移除这个任务记录，保留已经安装的文件"
                            })
                            .label(if recover_import {
                                "放弃导入"
                            } else {
                                "移除任务记录"
                            })
                            .disabled(action.is_some())
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.confirm_remove = Some((task.clone(), execution.clone()));
                                cx.notify()
                            })),
                    ),
                );
            }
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
                                    .disabled(action.is_some())
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.confirm_remove = None;
                                        cx.notify()
                                    })),
                            )
                            .child(
                                Button::new("confirm-remove-task")
                                    .danger()
                                    .label(if recover_import { "确认放弃导入" } else { "确认移除记录" })
                                    .disabled(action.is_some())
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.dismiss(id.clone(), exec.clone(), cx)
                                    })),
                            ),
                    )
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
            let diagnostic = detail
                .instance_id
                .clone()
                .filter(|_| detail.state == State::Succeeded);
            if !detail.stages.is_empty() || diagnostic.is_some() {
                body = body.child(
                    self.stage_fold
                        .button("task-stages", "全部步骤与诊断", w, cx)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.stage_fold.toggle(cx.reduce_motion());
                            cx.notify()
                        })),
                );
            }
            if self.stage_fold.open()
                && let Some(id) = diagnostic
            {
                body = body.child(
                    div().child(
                        Button::new("task-diagnostics")
                            .ghost()
                            .label("查看这份游戏的运行诊断")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(TaskNav::Diagnostics(id.clone()))
                            })),
                    ),
                );
            }
            for stage in detail.stages.iter().filter(|_| self.stage_fold.open()) {
                use ylmcl_contract::DownloadStageState::*;
                let (caption, ink) = match stage.state {
                    Waiting
                        if !matches!(
                            detail.state,
                            State::Running | State::Paused | State::Cancelling
                        ) =>
                    {
                        ("未开始", cx.theme().muted_foreground)
                    }
                    Waiting => ("等待", cx.theme().muted_foreground),
                    Active if detail.state != State::Running => {
                        (state(detail.state), cx.theme().muted_foreground)
                    }
                    Active if pending => ("待补齐", waiting_ink(cx)),
                    Active => ("进行中", cx.theme().primary),
                    Done => ("完成", cx.theme().foreground),
                    Incomplete
                        if matches!(detail.state, State::Cancelled | State::RequiresResume) =>
                    {
                        ("未完成", cx.theme().muted_foreground)
                    }
                    Incomplete => ("未完成", cx.theme().danger),
                };
                let progress = stage_amount(stage).unwrap_or_default();
                let label = stage_label(detail.task_kind(), &stage.id);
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
                        .aria_label(
                            format!("{label} · {caption} {progress}")
                                .trim_end()
                                .to_string(),
                        )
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
            let pending = page.active.iter().filter(|t| waiting(t)).count();
            let has_history =
                !page.history.is_empty() || !self.scope.initial() || self.scope != page.scope;
            if page.active.is_empty() && !has_history && page.issues.is_empty() {
                body = body.child(
                    ui::panel(cx)
                        .py_6()
                        .items_center()
                        .child(
                            ui::icon(Glyph::CloudDownload)
                                .size(px(38.))
                                .text_color(t.primary),
                        )
                        .child(ui::section("还没有下载任务"))
                        .child(ui::note(
                            "开始下载或安装后，你可以在这里查看进度、暂停或继续。",
                            cx,
                        ))
                        .child(
                            ui::row().child(
                                Button::new("empty-download-game")
                                    .primary()
                                    .label("下载游戏")
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(TaskNav::Game))),
                            ),
                        ),
                );
            } else if page.active.is_empty() {
                body = body.child(
                    ui::row()
                        .gap_3()
                        .child(ui::icon(Glyph::Check).text_color(t.primary))
                        .child(ui::note("没有进行中的任务", cx))
                        .child(
                            Button::new("empty-download-game")
                                .ghost()
                                .label("下载游戏")
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(TaskNav::Game))),
                        ),
                );
            }
            for (label, rows, count, needs_input) in [
                ("待补齐文件", &page.active, pending, true),
                ("进行中", &page.active, page.active.len() - pending, false),
            ] {
                if count == 0 {
                    continue;
                }
                body = body.child(
                    ui::row()
                        .pt_3()
                        .child(ui::section(label))
                        .child(ui::note(
                            if needs_input {
                                format!("{count} 项安装")
                            } else {
                                count.to_string()
                            },
                            cx,
                        ))
                        .when(needs_input, |r| {
                            r.child(ui::note("补齐后会自动继续安装。", cx))
                        }),
                );
                body = body.children(
                    rows.iter()
                        .filter(|t| waiting(t) == needs_input)
                        .map(|t| self.task_row(t, cx)),
                );
            }
            if has_history {
                body = body.child(self.history_controls(page, cx));
                if self.scope != page.scope {
                    body = body.child(ui::note("正在查找任务…", cx));
                } else if page.history.is_empty() {
                    body = body.child(self.no_matches(cx));
                } else {
                    body = body.children(page.history.iter().map(|task| self.task_row(task, cx)));
                }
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
