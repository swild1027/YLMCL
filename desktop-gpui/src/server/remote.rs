use super::{workspace::Workspace, *};
use crate::picker::{self, Choice, Confirm, Field, Picker};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::time::{Duration, Instant};
use tokio::{runtime::Handle, sync::Semaphore};
mod backups;
mod connect;
pub(super) use connect::Connect;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Binding {
    daemon: Option<String>,
    instance: Option<String>,
    power: bool,
    #[serde(default)]
    backup_write: bool,
    can_read_file: Option<bool>,
}

#[derive(Clone)]
pub(super) struct Gateway {
    data: PathBuf,
    runtime: Handle,
    slots: Arc<Semaphore>,
}

impl Gateway {
    pub fn new(data: PathBuf, runtime: Handle) -> Self {
        Self {
            data,
            runtime,
            slots: Arc::new(Semaphore::new(3)),
        }
    }
    fn call<T: DeserializeOwned + Send + 'static>(
        &self,
        op: &'static str,
        mut input: Value,
    ) -> tokio::task::JoinHandle<Result<T, String>> {
        input["op"] = json!(op);
        let data = self.data.clone();
        let slots = self.slots.clone();
        self.runtime.spawn(async move {
            let slot = slots.acquire_owned().await.map_err(|e| e.to_string())?;
            tokio::task::spawn_blocking(move || {
                let _slot = slot;
                decode(request(&data, input)?, op)
            })
            .await
            .map_err(|e| e.to_string())?
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::server) enum Page {
    Overview,
    Logs,
    Config,
    Backups,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Observed {
    state: String,
    online: Option<u64>,
    observed_at: i64,
    actions: Option<Vec<String>>,
    can_log: Option<bool>,
}
impl Observed {
    fn label(&self) -> &'static str {
        match self.state.as_str() {
            "running" => "进程运行中",
            "stopped" => "已停服",
            "starting" => "正在启动",
            "stopping" => "正在停止",
            _ => "进程状态未知",
        }
    }
    fn display_eq(&self, other: &Self) -> bool {
        self.state == other.state
            && self.online == other.online
            && self.actions == other.actions
            && self.can_log == other.can_log
    }
}

#[derive(Deserialize)]
struct ConfigFile {
    text: String,
    sha256: String,
}

pub(super) struct Session {
    row: ServerRow,
    owner: WeakEntity<Workspace>,
    pipe: Gateway,
    page: Page,
    visible: bool,
    polls: Option<Task<()>>,
    pending: Option<(String, Instant)>,
    denied: Vec<&'static str>,
    observed: Option<Observed>,
    offline: Option<String>,
    notice: Option<Result<String, String>>,
    writing: bool,
    managed: bool,
    output: Option<Result<SharedString, String>>,
    config: Option<Result<ConfigFile, String>>,
    generation: u64,
    show_raw: bool,
    reading: bool,
    backups: backups::Backups,
}

impl Session {
    pub fn new(row: ServerRow, pipe: Gateway, owner: WeakEntity<Workspace>) -> Self {
        Self {
            row,
            pipe,
            owner,
            page: Page::Overview,
            visible: false,
            polls: None,
            pending: None,
            denied: Vec::new(),
            observed: None,
            offline: None,
            notice: None,
            writing: false,
            managed: false,
            output: None,
            config: None,
            generation: 0,
            show_raw: false,
            reading: false,
            backups: Default::default(),
        }
    }
    pub fn matches(&self, row: &ServerRow) -> bool {
        self.row == *row
    }
    pub(in crate::server) fn confirmed_running(&self) -> bool {
        self.visible
            && self.offline.is_none()
            && self.pending.is_none()
            && self.observed.as_ref().is_some_and(|s| s.state == "running")
    }

    pub(in crate::server) fn page(&self) -> Page {
        self.page
    }
    fn native_backup(&self) -> bool {
        self.row.provider.as_deref() == Some("pterodactyl")
    }
    pub(in crate::server) fn can_read_file(&self) -> bool {
        self.observed
            .as_ref()
            .and_then(|s| s.can_log)
            .or(self.row.panel.can_read_file)
            .unwrap_or(!self.native_backup())
    }
    pub fn show(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.reset_reads();
        if visible {
            self.load_page(cx);
        }
    }
    fn reset_reads(&mut self) {
        self.polls = None;
        self.generation += 1;
        self.reading = false;
        self.show_raw = false;
    }
    pub(in crate::server) fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.page = page;
        self.reset_reads();
        self.notice = None;
        self.load_page(cx);
        cx.notify();
    }
    fn load_page(&mut self, cx: &mut Context<Self>) {
        self.poll(cx);
        match self.page {
            Page::Config => {
                self.config = None;
                self.read_config(cx);
            }
            Page::Backups => self.read_backups(1, cx),
            _ => {}
        }
    }
    fn poll(&mut self, cx: &mut Context<Self>) {
        self.polls = None;
        if !self.visible || !matches!(self.page, Page::Overview | Page::Logs) {
            return;
        }
        let pipe = self.pipe.clone();
        let args = json!({"id":self.row.id});
        let wants_output = self.page == Page::Logs && !self.native_backup();
        let executor = cx.background_executor().clone();
        let turn = self.generation;
        self.polls = Some(cx.spawn(async move |view, cx| {
            loop {
                let status = pipe
                    .call::<Observed>("panelStatus", args.clone())
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);
                let mut read_output = false;
                let Ok(current) = view.update(cx, |s, cx| {
                    if s.generation != turn {
                        return false;
                    }
                    read_output = wants_output && status.is_ok();
                    s.observe(status, cx);
                    true
                }) else {
                    break;
                };
                if !current {
                    break;
                }
                if read_output {
                    let value = pipe
                        .call::<String>("panelLog", args.clone())
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r)
                        .map(SharedString::from);
                    let _ = view.update(cx, |s, cx| {
                        if s.generation == turn && s.output.as_ref() != Some(&value) {
                            s.output = Some(value);
                            cx.notify();
                        }
                    });
                }
                executor.timer(Duration::from_secs(4)).await;
            }
        }));
    }
    fn observe(&mut self, result: Result<Observed, String>, cx: &mut Context<Self>) {
        let changed = match result {
            Ok(next) => {
                let changed = self.offline.take().is_some()
                    || self
                        .observed
                        .as_ref()
                        .is_none_or(|old| !old.display_eq(&next));
                if let Some((prior, at)) = &self.pending
                    && (*prior != next.state || at.elapsed() >= Duration::from_secs(15))
                {
                    self.notice = Some(Ok(if *prior != next.state {
                        "已观察到进程状态变化。"
                    } else {
                        "面板已接受，但未观察到状态转换。请核对输出；不会自动重发。"
                    }
                    .into()));
                    self.pending = None;
                    self.observed = Some(next);
                    cx.notify();
                    return;
                }
                if changed {
                    self.observed = Some(next);
                }
                changed
            }
            Err(e) => {
                let changed = self.offline.as_ref() != Some(&e);
                self.offline = Some(e);
                changed
            }
        };
        if changed {
            cx.notify();
        }
    }
    fn allows(&self, action: &str) -> bool {
        self.row.panel.power
            && !self.writing
            && self.pending.is_none()
            && self.offline.is_none()
            && !self.denied.contains(&action)
            && self.observed.as_ref().is_some_and(|s| {
                matches!(
                    (action, s.state.as_str()),
                    ("start", "stopped") | ("restart" | "stop", "running")
                ) && s.actions.as_ref().map_or(!self.native_backup(), |allowed| {
                    allowed.iter().any(|x| x == action)
                })
            })
    }
    fn power(&mut self, action: &'static str, cx: &mut Context<Self>) {
        if !self.allows(action) {
            return;
        }
        let before = self.observed.as_ref().unwrap().state.clone();
        self.writing = true;
        self.polls = None;
        self.notice = None;
        let task = self.pipe.call::<Value>(
            "panelPower",
            json!({"id":self.row.id,"action":action,"requestId":intent()}),
        );
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.writing = false;
                s.notice = Some(match r {
                    Ok(_) => {
                        s.pending = Some((before, Instant::now()));
                        Ok("面板已接受请求，等待进程状态更新。".into())
                    }
                    Err(e) => {
                        if e.contains("403") {
                            s.denied.push(action);
                        }
                        Err(e)
                    }
                });
                s.poll(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn forget(&mut self, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        self.writing = true;
        self.polls = None;
        let id = self.row.id.clone();
        let task = self.pipe.call::<Value>("panelForget", json!({"id":id}));
        let owner = self.owner.clone();
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            match result {
                Ok(_) => {
                    let _ = owner.update(cx, |w, cx| w.panel_forgotten(&id, cx));
                }
                Err(e) => {
                    let _ = view.update(cx, |s, cx| {
                        s.writing = false;
                        s.notice = Some(Err(e));
                        s.poll(cx);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }
    fn read_config(&mut self, cx: &mut Context<Self>) {
        if self.reading || !self.can_read_file() {
            return;
        }
        self.show_raw = false;
        self.reading = true;
        let turn = self.generation;
        let task = self
            .pipe
            .call::<ConfigFile>("panelConfig", json!({"id":self.row.id}));
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|x| x);
            let _ = view.update(cx, |s, cx| {
                if s.generation == turn {
                    s.reading = false;
                    s.config = Some(r);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
    fn read_log(&mut self, cx: &mut Context<Self>) {
        if self.reading || self.offline.is_some() || !self.can_read_file() {
            return;
        }
        self.reading = true;
        let turn = self.generation;
        let task = self
            .pipe
            .call::<String>("panelLog", json!({"id":self.row.id}));
        cx.spawn(async move |view, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|x| x)
                .map(SharedString::from);
            let _ = view.update(cx, |s, cx| {
                if s.generation == turn {
                    s.reading = false;
                    s.output = Some(r);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
    fn export_config(&mut self, cx: &mut Context<Self>) {
        let Some(Ok(file)) = &self.config else {
            return;
        };
        if self.writing || self.reading {
            return;
        }
        self.writing = true;
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择保存配置的本机文件夹".into()),
        });
        let pipe = self.pipe.clone();
        let id = self.row.id.clone();
        let hash = file.sha256.clone();
        cx.spawn(async move |view, cx| {
            let result = async {
                let folder = pick
                    .await
                    .map_err(|_| "文件选择器已关闭".to_owned())?
                    .map_err(|e| e.to_string())?
                    .and_then(|mut rows| rows.pop());
                let Some(folder) = folder else {
                    return Ok(None);
                };
                let r = pipe
                    .call::<Value>(
                        "panelSaveConfig",
                        json!({"id":id,"folder":folder,"sha256":hash}),
                    )
                    .await
                    .map_err(|e| e.to_string())??;
                let text = r["destination"]
                    .as_str()
                    .ok_or("管理器未返回本机配置路径")?;
                Ok::<_, String>(Some(format!("已核对并另存到 {text}，远端未更改。")))
            }
            .await;
            let _ = view.update(cx, |s, cx| {
                s.writing = false;
                match result {
                    Ok(Some(v)) => s.notice = Some(Ok(v)),
                    Err(e) => s.notice = Some(Err(e)),
                    Ok(None) => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn intent() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
fn small(value: impl Into<SharedString>, cx: &App) -> Div {
    crate::ui::note(value, cx)
}
fn heading(value: impl Into<SharedString>) -> Div {
    crate::ui::section(value)
}
fn surface(cx: &App) -> Div {
    crate::ui::panel(cx).w_full()
}
fn inline_notice(value: &Result<String, String>, cx: &App) -> Stateful<Div> {
    let text = match value {
        Ok(v) | Err(v) => v.clone(),
    };
    div()
        .id("panel-feedback")
        .role(if value.is_ok() {
            Role::Status
        } else {
            Role::Alert
        })
        .aria_label(text.clone())
        .text_sm()
        .text_color(if value.is_ok() {
            cx.theme().foreground
        } else {
            cx.theme().danger
        })
        .child(text)
}
fn safe_preview(text: &str) -> String {
    const KEYS: [&str; 8] = [
        "max-players",
        "view-distance",
        "simulation-distance",
        "spawn-protection",
        "online-mode",
        "white-list",
        "difficulty",
        "gamemode",
    ];
    text.lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim();
            (KEYS.contains(&key.as_str())
                && (1..=24).contains(&value.len())
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
            .then(|| format!("{key}={value}"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn text_pane(id: &'static str, text: SharedString, cx: &App) -> Stateful<Div> {
    // One bounded, scrollable text region, not one widget per remote line.
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(if id == "panel-log" {
            "面板日志文本"
        } else {
            "服务器配置文本"
        })
        .min_w_0()
        .max_h(rems(24.))
        .overflow_y_scroll()
        .p_3()
        .rounded(cx.theme().radius)
        .bg(cx.theme().background)
        .font_family("Consolas")
        .text_sm()
        .child(text)
}
impl Session {
    fn confirm(
        &self,
        title: String,
        detail: &'static str,
        label: &'static str,
        apply: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let apply = std::rc::Rc::new(apply);
        w.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, apply) = (owner.clone(), apply.clone());
            dialog
                .confirm()
                .centered()
                .title(title.clone())
                .description(detail)
                .ok_text(label)
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .cancel_text("取消")
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        if s.visible {
                            apply(s, cx);
                        }
                    });
                    true
                })
        });
    }
    fn status_card(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let connected = self.offline.is_none() && self.observed.is_some();
        let mut actions = div().flex().flex_wrap().gap_2().child(
            Button::new("panel-refresh")
                .outline()
                .h(px(40.))
                .when(self.page == Page::Overview, |b| {
                    b.bg(rgb(0x233241)).text_color(white())
                })
                .label(if self.offline.is_some() {
                    "重新连接"
                } else {
                    "刷新状态"
                })
                .disabled(self.writing)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.poll(cx);
                    cx.notify();
                })),
        );
        for (action, label, confirm) in [
            ("start", "启动服务器", "确认启动"),
            ("restart", "重启服务器", "确认重启"),
            ("stop", "停止服务器", "确认停止"),
        ] {
            if self.allows(action) {
                let button =
                    Button::new(action)
.h(px(40.)).label(label).accessibility_label(match action{
  "start"=>"启动这台游戏服","stop"=>"停止这台游戏服",_=>"重启这台游戏服"
})
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if action == "start" {
                                s.power(action, cx);
                            } else {
                                s.confirm(
                                    format!("{label} · {}？", s.row.name),
                                "将向管理面板发送请求，影响当前游戏实例。请先确认玩家和存档已妥善安排。",
                                    confirm,
                                    move |s, cx| s.power(action, cx),
                                    w,
                                    cx,
                                );
                            }
                        }));
                actions = actions.child(if action == "start" {
                    button.primary()
                } else {
                    button.outline().when(self.page == Page::Overview, |b| {
                        b.bg(rgb(0x233241)).text_color(white())
                    })
                });
            }
        }
        let state = if self.offline.is_some() {
            "连接中断 · 状态未知"
        } else {
            self.observed
                .as_ref()
                .map_or("正在读取面板状态…", Observed::label)
        };
        let time = self
            .observed
            .as_ref()
            .and_then(|s| chrono::DateTime::from_timestamp(s.observed_at, 0))
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("%m/%d %H:%M:%S")
                    .to_string()
            });
        let wide = w.viewport_size().width >= px(1080.);
        let mut card = crate::ui::column().gap_2();
        let deck = self.page == Page::Overview;
        let status = if connected && self.observed.as_ref().is_some_and(|s| s.state == "running") {
            0x83e9c2
        } else if self.offline.is_some() {
            0xffb582
        } else {
            0xc7d6e4
        };
        let muted = if deck {
            rgb(0xc4d3e0).into()
        } else {
            cx.theme().muted_foreground
        };
        let ink = if deck {
            rgb(status).into()
        } else {
            cx.theme().foreground
        };
        card=card.child(crate::ui::row().flex_wrap()
            .child(heading(state).text_color(ink)
                .id("panel-process-state").role(Role::Status).aria_label(state))
            .children(self.observed.as_ref().and_then(|s|s.online)
                .filter(|_|connected).map(|n|small(format!("{n} 人在线"),cx).text_color(muted)))
            .child(crate::ui::explain("panel-state-help","远程运行状态","进程运行后，游戏服务还可能处在加载阶段。","面板接受请求后，控制台仍会等待新状态。连接中断时无法确认当前在线人数和游戏是否就绪。",cx)));
        if deck {
            card = card.child(
                Button::new("overview")
                    .p_0()
                    .ghost()
                    .w_full()
                    .min_w_0()
                    .justify_start()
                    .h(px(if wide { 53. } else { 42. }))
                    .accessibility_label(format!("{} · 运行概况", self.row.name))
                    .tooltip(self.row.name.clone())
                    .on_click(cx.listener(|s, _, _, cx| s.poll(cx)))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_color(white())
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(if wide { 39. } else { 30. }))
                            .line_height(px(if wide { 52. } else { 41. }))
                            .child(self.row.name.clone()),
                    ),
            );
        }
        card = card
            .child(
                small(
                    format!(
                        "远程面板    ·    {}{}",
                        self.row.kind,
                        time.map(|t| format!(
                            "    ·    {} {t}",
                            if connected {
                                "状态快照"
                            } else {
                                "上次确认"
                            }
                        ))
                        .unwrap_or_default()
                    ),
                    cx,
                )
                .text_color(muted),
            )
            .children(
                self.offline
                    .as_ref()
                    .map(|e| inline_notice(&Err(e.clone()), cx)),
            )
            .child(actions.mt_2());
        if deck && let Some(owner) = self.owner.upgrade() {
            super::ui::console_stage(
                &owner.read(cx).core,
                f32::from(w.viewport_size().width),
                f32::from(w.viewport_size().height),
                card,
            )
        } else {
            surface(cx).child(card)
        }
    }
    fn connection_actions(&self, cx: &mut Context<Self>) -> Div {
        surface(cx)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(heading("连接与授权"))
                    .child(
                        Button::new("panel-manage")
                            .outline()
                            .label(if self.managed {
                                "收起连接选项"
                            } else {
                                "管理连接"
                            })
                            .accessibility_label("管理这条面板连接")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.managed = !s.managed;
                                cx.notify();
                            })),
                    ),
            )
            .child(small(format!("{} · {}", self.row.kind, self.row.root), cx))
            .child(
                crate::ui::row()
                    .flex_wrap()
                    .child(crate::ui::tag(
                        if self.row.panel.power {
                            "已允许启停"
                        } else {
                            "未授权启停"
                        },
                        cx.theme().muted_foreground,
                    ))
                    .child(crate::ui::tag(
                        if self.row.panel.backup_write {
                            "已允许创建备份"
                        } else {
                            "未授权创建备份"
                        },
                        cx.theme().muted_foreground,
                    )),
            )
            .when(self.managed, |d| {
                d.child(small("移除本地连接不会停服，也不会删除远端文件。", cx))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .when(self.row.panel.instance.is_some(), |b| {
                                b.child(
                                    Button::new("panel-renew")
                                        .outline()
                                        .label("更新密钥与操作权限")
                                        .disabled(self.writing)
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            let owner = s.owner.clone();
                                            let row = s.row.clone();
                                            cx.defer(move |cx| {
                                                let _ = owner.update(cx, |w, cx| {
                                                    w.connect_panel(Some(row), cx)
                                                });
                                            });
                                        })),
                                )
                            })
                            .child(
                                Button::new("panel-forget")
                                    .outline()
                                    .label("移除此连接")
                                    .disabled(self.writing)
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        s.confirm(
                                            format!("移除「{}」的连接？", s.row.name),
                                            "只移除本机记录。远端实例和文件保持原状。",
                                            "确认移除",
                                            Self::forget,
                                            w,
                                            cx,
                                        )
                                    })),
                            ),
                    )
            })
    }
    fn logs(&self, cx: &mut Context<Self>) -> Div {
        let title = if self.native_backup() {
            "logs/latest.log"
        } else {
            "面板最近输出"
        };
        let mut card = surface(cx).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(heading(title))
                .when(
                    self.output
                        .as_ref()
                        .is_some_and(|r| r.as_ref().is_ok_and(|t| !t.is_empty())),
                    |bar| {
                        bar.child(
                            Button::new("panel-copy-output")
                                .outline()
                                .label("复制当前输出")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    if let Some(Ok(text)) = &s.output {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            text.to_string(),
                                        ));
                                    }
                                })),
                        )
                    },
                ),
        );

        if self.native_backup() {
            card = card
                .child(small(
                    if self.can_read_file() {
                        "按需读取日志末尾；远端文件的单次读取上限为 2 MiB。"
                    } else {
                        "面板账号未授予日志文件读取权限。"
                    },
                    cx,
                ))
                .when(self.can_read_file(), |d| {
                    d.child(
                        div().flex().child(
                            Button::new("panel-read-log")
                                .outline()
                                .label(if self.reading {
                                    "正在读取…"
                                } else {
                                    "读取日志文件"
                                })
                                .disabled(self.reading || self.offline.is_some())
                                .on_click(cx.listener(|s, _, _, cx| s.read_log(cx))),
                        ),
                    )
                });
        }
        card.children(self.output.as_ref().map(|r| {
            match r {
                Ok(text) => text_pane(
                    "panel-log",
                    if text.is_empty() {
                        "暂无输出。".into()
                    } else {
                        text.clone()
                    },
                    cx,
                )
                .into_any_element(),
                Err(e) => inline_notice(&Err(e.clone()), cx).into_any_element(),
            }
        }))
    }
    fn config_view(&self, cx: &mut Context<Self>) -> Div {
        let body = surface(cx)
            .child(heading("server.properties"))
            .child(small("来自远程实例 · 只读，不会写回服务器。", cx));
        if !self.can_read_file() {
            return body.child(small("面板账号未授予文件读取权限。", cx));
        }
        let actions = div().flex().flex_wrap().gap_2().child(
            Button::new("panel-re-read-config")
                .outline()
                .label(if self.reading {
                    "正在读取…"
                } else {
                    "重新读取配置"
                })
                .disabled(self.reading || self.writing)
                .on_click(cx.listener(|s, _, _, cx| s.read_config(cx))),
        );
        let Some(Ok(file)) = &self.config else {
            return body
                .children(
                    self.config
                        .as_ref()
                        .and_then(|r| r.as_ref().err())
                        .map(|e| inline_notice(&Err(e.clone()), cx)),
                )
                .child(actions);
        };
        let summary = safe_preview(&file.text);
        let text = if self.show_raw {
            file.text.clone()
        } else if summary.is_empty() {
            "没有可直接摘要的字段，可按需查看原文。".into()
        } else {
            summary
        };
        body.child(text_pane("panel-config-text", text.into(), cx))
            .child(
                actions
                    .child(
                        Button::new("panel-toggle-raw-config")
                            .ghost()
                            .label(if self.show_raw {
                                "隐藏完整原文"
                            } else {
                                "查看完整原文（可能含私密字段）"
                            })
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.show_raw = !s.show_raw;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("panel-save-config")
                            .outline()
                            .label("另存文本到此电脑…")
                            .disabled(self.writing || self.reading)
                            .on_click(cx.listener(|s, _, _, cx| s.export_config(cx))),
                    ),
            )
    }
}
impl Render for Session {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.page {
            Page::Overview => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(self.status_card(w, cx))
                .child(self.connection_actions(cx)),
            Page::Logs => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(self.status_card(w, cx))
                .child(self.logs(cx)),
            Page::Config => self.config_view(cx),
            Page::Backups => self.backup_view(cx),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_4()
            .children(self.notice.as_ref().map(|r| inline_notice(r, cx)))
            .child(
                div()
                    .id(match self.page {
                        Page::Overview => "panel-overview-scroll",
                        Page::Config => "panel-config-scroll",
                        Page::Backups => "panel-backup-scroll",
                        Page::Logs => "panel-log-scroll",
                    })
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body.pb_4()),
            )
    }
}
