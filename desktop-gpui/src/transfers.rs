//! A projection of the engine's live and persisted tasks. Leaving this page
//! drops observation, not the download. Never infer success from file presence.
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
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
pub struct ShowInstance(pub String);
impl EventEmitter<ShowInstance> for Transfers {}
struct SnapshotPage {
    active: Vec<Summary>,
    history: Vec<Summary>,
    more: bool,
    issues: Vec<String>,
    detail: Option<Result<Snapshot, String>>,
    revision: u64,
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
    observe: Option<Task<()>>,
    timer: Option<Task<()>>,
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
            observe: None,
            timer: None,
        }
    }
    pub fn leave(&mut self) {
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
    pub(crate) fn resume(&mut self, cx: &mut Context<Self>) {
        self.open(self.selected.clone(), cx)
    }
    pub fn open(&mut self, selected: Option<String>, cx: &mut Context<Self>) {
        self.leave();
        self.visible = true;
        self.selected = selected;
        self.note = None;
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
        // Re-sort persisted history only when the engine revision or requested
        // page count changed. Detail progress may change between revisions.
        let known = self.page.as_ref().map(|p| p.revision);
        let task = self.runtime.spawn_blocking(move || {
            let live = svc.active_downloads();
            let history = if known != Some(live.revision) {
                let mut rows = vec![];
                let mut offset = Some(0);
                let mut issues = vec![];
                for _ in 0..pages {
                    let Some(at) = offset else { break };
                    let page = svc.download_history(at, 50);
                    if at == 0 {
                        issues = page.issues.into_iter().map(|e| e.message).collect()
                    }
                    rows.extend(page.tasks);
                    offset = page.next_offset
                }
                Some((rows, offset.is_some(), issues))
            } else {
                None
            };
            let detail = id
                .as_ref()
                .map(|id| svc.download_status(id).map_err(|e| e.message));
            (live, history, detail, id)
        });
        cx.spawn(async move |view, cx| {
            let r = task.await;
            let _ = view.update(cx, |s, cx| {
                if s.serial == serial && s.visible {
                    s.read_busy = false;
                    match r {
                        Ok((live, history, detail, id)) => {
                            let last = s.page.take();
                            let (mut history, more, issues) = history
                                .or_else(|| last.map(|p| (p.history, p.more, p.issues)))
                                .unwrap_or_default();
                            // Membership may change between the two snapshots.
                            // Show each task once until the next engine notification.
                            history.retain(|h| !live.tasks.iter().any(|t| t.task_id == h.task_id));
                            s.page = Some(SnapshotPage {
                                active: live.tasks,
                                revision: live.revision,
                                history,
                                more,
                                issues,
                                detail: if s.selected == id { detail } else { None },
                            });
                            if s.dirty {
                                s.read(cx)
                            } else if s.page.as_ref().is_some_and(|p| !p.active.is_empty()) {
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
        self.selected = id;
        self.note = None;
        if let Some(page) = self.page.as_mut() {
            page.detail = None
        }
        self.read(cx);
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
fn stage_label(id: &str) -> &str {
    match id {
        "preparing" => "准备任务",
        "recovering" => "核对已有文件",
        "planning" => "解析安装计划",
        "prefetching" => "预取元数据",
        "resolving_sidecars" => "解析附加文件",
        "transaction_open" => "建立安装事务",
        "downloading" => "下载文件",
        "hydrating_assets" => "准备游戏资源",
        "client" => "游戏主程序",
        "library" => "运行库",
        "native" => "平台运行库",
        "asset_index" => "资源索引",
        "logging" => "日志配置",
        "retrying" => "重试未完成文件",
        "asset_object" => "资源对象",
        "staging" => "写入暂存区",
        "extracting_natives" => "解压平台运行库",
        "staging_marker" => "准备版本标记",
        "committing" => "提交安装",
        other => other,
    }
}
impl Render for Transfers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div().flex().flex_col().gap_3().child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(30.))
                .child("下载任务"),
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
            if let Some(a) = &detail.execution.activity {
                body = body.child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(a.title.clone()),
                )
            }
            body = body.child(format!(
                "网络接收　{}　　已校验　{}",
                bytes(detail.network_bytes),
                detail
                    .verified_bytes
                    .map(bytes)
                    .unwrap_or_else(|| "—".into())
            ));
            let mut controls = div().flex().gap_2();
            for (allowed, label, action) in [
                (detail.can_pause, "暂停", Some(DownloadAction::Pause)),
                (detail.can_resume, "继续", Some(DownloadAction::Resume)),
                (detail.can_cancel, "取消任务", Some(DownloadAction::Cancel)),
                (detail.can_retry, "重试任务", None),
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
            if let Some(id) = &detail.instance_id {
                let id = id.clone();
                controls = controls.child(
                    Button::new("task-instance")
                        .outline()
                        .label("在首页查看实例")
                        .on_click(
                            cx.listener(move |_, _, _, cx| cx.emit(ShowInstance(id.clone()))),
                        ),
                )
            }
            body = body.child(controls);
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
            for stage in &detail.stages {
                use ylmcl_contract::DownloadStageState::*;
                let (caption, ink) = match stage.state {
                    Waiting => ("等待", cx.theme().muted_foreground),
                    Active => ("进行中", cx.theme().primary),
                    Done => ("完成", cx.theme().foreground),
                    Incomplete => ("未完成", cx.theme().danger),
                };
                let progress = match (stage.completed, stage.total) {
                    (Some(n), Some(total)) => format!("{n} / {total}"),
                    (Some(n), None) => n.to_string(),
                    _ => String::new(),
                };
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .py_2()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .child(div().flex_1().child(stage_label(&stage.id).to_owned()))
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
                            .child("暂无任务"),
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
        body
    }
}
