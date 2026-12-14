use super::*;
use gpui_kit::{
    base::TestSupportExt as _,
    component::{WindowExt, checkbox::Checkbox},
};
use std::collections::BTreeMap;
mod history;
mod recovery;
#[cfg(all(test, windows, feature = "headless-ui"))]
mod tests;
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PointInfo {
    id: String,
    name: String,
    created_at: u64,
    worlds: BTreeMap<String, String>,
    file_count: u64,
    logical_bytes: u64,
    added_packed_bytes: u64,
    asset_scope: Option<Stores>,
    asset_only: Option<Parts>,
    asset_scope_source: Option<String>,
}
#[derive(Clone, Deserialize, serde::Serialize, PartialEq)]
struct Stores {
    cobblemon: String,
    beconomy: String,
}
#[derive(Clone, Copy, Deserialize, serde::Serialize, PartialEq)]
struct Parts {
    world: bool,
    pokemon: bool,
    balance: bool,
}
#[derive(Deserialize)]
struct RestoreOptions {
    current: Stores,
    available: Parts,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listing {
    points: Vec<PointInfo>,
    repository_bytes: u64,
    #[serde(default)]
    history_export: bool,
    #[serde(default)]
    history_recovery_keys: bool,
}
struct SavedPoints {
    listing: Listing,
    current_scope: Result<Stores, String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pending {
    request_id: String,
    name: String,
    sealed: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mode {
    state: String,
    supported: bool,
    platform: Option<String>,
    installed: bool,
    active: bool,
    enabled: bool,
    probing: bool,
    slow_probe: bool,
    problem: Option<String>,
    pending: Option<Pending>,
    #[serde(default)]
    disable_without_stopping: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Activity {
    request_id: String,
    phase: String,
    error: Option<String>,
    added_packed_bytes: Option<u64>,
}
struct State {
    mode: Mode,
    job: Option<Activity>,
    saved: SavedPoints,
}
fn storage(k: &str) -> &str {
    match k {
        "none" => "未检测到",
        "unknown" => "未核实",
        "nbt" => "本地 NBT",
        "json" | "localJson" => "本地 JSON",
        "sqlite" => "SQLite",
        "mysql" => "MySQL",
        "mongodb" => "MongoDB",
        "postgresql" => "PostgreSQL",
        _ => "未核实",
    }
}

impl Stores {
    fn has_assets(&self) -> bool {
        self.cobblemon != "none" || self.beconomy != "none"
    }
}

fn compare_asset_scope(
    point: &PointInfo,
    current: &Result<Stores, String>,
    cx: &App,
) -> Option<Div> {
    let saved = point.asset_scope.as_ref();
    let known_current = current.as_ref().ok();
    if saved.is_some_and(|scope| !scope.has_assets())
        && known_current.is_some_and(|scope| !scope.has_assets())
    {
        return None;
    }
    let before = saved.map_or_else(
        || "这个旧点未记录资产范围，不能据此确认宝可梦或余额。".into(),
        |scope| {
            let source = match point.asset_scope_source.as_deref() {
                Some("stoppedConfig") => "停服配置",
                Some("runtime") => "当次运行",
                _ => "取点记录",
            };
            if let Some(parts) = point.asset_only {
                match (parts.pokemon, parts.balance) {
                    (true, true) => "留底内容：宝可梦与玩家余额".into(),
                    (true, false) => "留底内容：宝可梦队伍和电脑盒".into(),
                    _ => "留底内容：玩家余额".into(),
                }
            } else {
                format!("取点范围（{source}）：{}", scope_text(scope))
            }
        },
    );
    Some(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(quiet(before, cx))
            .child(match current {
                Ok(scope) => quiet(format!("当前配置：{}", scope_text(scope)), cx),
                Err(e) => quiet(format!("未能读取当前资产配置：{e}"), cx),
            })
            .children(
                saved
                    .zip(known_current)
                    .filter(|(before, now)| before != now)
                    .map(|(before, now)| {
                        let changed = [
                            (before.cobblemon != now.cobblemon).then_some("宝可梦存储"),
                            (before.beconomy != now.beconomy).then_some("余额存储"),
                        ]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join("、");
                        let label = format!("{changed}与取点时不同，恢复前将重新核对可恢复范围。");
                        quiet(label.clone(), cx)
                            .id("world-point-asset-drift")
                            .aria_label(label)
                            .test_support()
                    }),
            ),
    )
}
fn scope_text(s: &Stores) -> String {
    format!(
        "宝可梦：{} · 余额：{}",
        storage(&s.cobblemon),
        storage(&s.beconomy)
    )
}
fn stopped(m: &Mode) -> bool {
    matches!(m.state.as_str(), "stopped" | "failed")
}
pub(in crate::server) struct Points {
    b: Binding,
    owner: WeakEntity<Workspace>,
    name: Entity<InputState>,
    snap: Option<State>,
    selected: Option<String>,
    reading: bool,
    writing: bool,
    seq: u64,
    notice: Option<Result<String, String>>,
    timer: Option<Task<()>>,
}
enum Decision {
    Mode(bool),
    Discard(String),
    Forget(PointInfo),
    Compact,
    Apply(PointInfo, RestoreOptions),
}
struct ConfirmPoint {
    b: Binding,
    owner: WeakEntity<Points>,
    decision: Decision,
    parts: Parts,
    rid: String,
    busy: bool,
    error: Option<String>,
    win: AnyWindowHandle,
}
impl Points {
    pub(super) fn suspend(&mut self) {
        self.timer = None;
        self.seq += 1;
        self.reading = false;
    }
    pub(super) fn new(
        b: Binding,
        owner: WeakEntity<Workspace>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            b,
            owner,
            name: cx.new(|cx| InputState::new(w, cx).placeholder("例如：开荒第一周")),
            snap: None,
            selected: None,
            reading: false,
            writing: false,
            seq: 0,
            notice: None,
            timer: None,
        }
    }
    fn active(&self, cx: &App) -> bool {
        self.owner.upgrade().is_some_and(|o| {
            let s = o.read(cx);
            s.tab == Tab::Points && s.selected.as_ref() == Some(&self.b.id) && s.is_open()
        })
    }
    pub(in crate::server) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.read_state(true, w, cx)
    }
    fn read_state(&mut self, full: bool, w: &Window, cx: &mut Context<Self>) {
        self.timer = None;
        self.seq += 1;
        let seq = self.seq;
        self.reading = true;
        let b = self.b.clone();
        let rt = b.rt.clone();
        let win = w.window_handle();
        let full = full || self.snap.is_none();
        let previous = self
            .snap
            .as_ref()
            .and_then(|s| s.job.as_ref())
            .map(|j| (j.request_id.clone(), j.phase.clone()));
        let task = rt.spawn_blocking(move || {
            let mode: Mode = b.call("onlinePointMode", json!({}))?;
            let job: Option<Activity> = b.call("pointActivity", json!({}))?;
            let key = job
                .as_ref()
                .map(|j| (j.request_id.clone(), j.phase.clone()));
            let in_progress = job
                .as_ref()
                .is_some_and(|j| matches!(j.phase.as_str(), "packing" | "capturing"));
            let saved = if full || (!in_progress && key != previous) {
                Some(SavedPoints {
                    listing: b.call("worldPoints", json!({}))?,
                    // Configuration evidence is independent of the saved
                    // points. A failed read must not hide the time machine.
                    current_scope: b.call("worldPointAssetSettings", json!({})),
                })
            } else {
                None
            };
            Ok::<_, String>((mode, job, saved))
        });
        cx.spawn(async move |v, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = win.update(cx, |_, _, cx| {
                v.update(cx, |s, cx| {
                    if seq != s.seq {
                        return;
                    }
                    s.reading = false;
                    match r {
                        Ok((mode, job, saved)) => {
                            let poll = s.writing
                                || mode.pending.is_some()
                                || mode.probing
                                || matches!(mode.state.as_str(), "starting" | "stopping")
                                || job.as_ref().is_some_and(|j| {
                                    matches!(j.phase.as_str(), "packing" | "capturing")
                                });
                            let delay = if mode.slow_probe {
                                7000
                            } else if s.writing {
                                750
                            } else {
                                2000
                            };
                            if let Some(saved) =
                                saved.or_else(|| s.snap.take().map(|old| old.saved))
                            {
                                if s.selected.is_none() {
                                    s.selected = saved.listing.points.first().map(|p| p.id.clone())
                                }
                                s.snap = Some(State { mode, job, saved })
                            }
                            if poll && s.active(cx) {
                                s.arm(win, delay, cx)
                            }
                        }
                        Err(e) => {
                            s.snap = None;
                            s.notice = Some(Err(e))
                        }
                    }
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }
    fn arm(&mut self, win: AnyWindowHandle, delay: u64, cx: &mut Context<Self>) {
        self.timer = Some(cx.spawn(async move |v, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(delay))
                .await;
            let _ = win.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    if s.active(cx) {
                        s.read_state(false, w, cx)
                    }
                })
            });
        }));
    }
    fn saving(&self) -> bool {
        self.writing
            || self
                .snap
                .as_ref()
                .and_then(|s| s.job.as_ref())
                .is_some_and(|j| matches!(j.phase.as_str(), "packing" | "capturing"))
    }
    fn create(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving() {
            return;
        }
        let Some(m) = self.snap.as_ref().map(|s| &s.mode) else {
            return;
        };
        if !stopped(m) && !m.active && m.pending.is_none() {
            return;
        }
        let (name, rid) = m.pending.as_ref().map_or_else(
            || (self.name.read(cx).value().trim().to_owned(), intent()),
            |p| (p.name.clone(), p.request_id.clone()),
        );
        let op = if m.active || m.pending.is_some() {
            "createOnlinePoint"
        } else {
            "createWorldPoint"
        };
        self.writing = true;
        self.notice = Some(Ok("正在为这台服保存回退点，可以离开本页。".into()));
        let win = w.window_handle();
        self.arm(win, 750, cx);
        let b = self.b.clone();
        cx.spawn(async move |v, cx| {
            let r = b
                .get::<Value>(op, json!({"requestId":rid,"name":name}))
                .await;
            let _ = win.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    s.writing = false;
                    match r {
                        Ok(value) => {
                            s.selected = value["id"].as_str().map(str::to_owned);
                            s.notice = Some(Ok("回退点已保存。".into()));
                            s.name.update(cx, |i, cx| i.set_value("", w, cx));
                        }
                        Err(e) => s.notice = Some(Err(e)),
                    }
                    s.load(w, cx)
                })
            });
        })
        .detach();
        cx.notify()
    }
    fn confirm(&self, d: Decision, w: &mut Window, cx: &mut Context<Self>) {
        let parts = if let Decision::Apply(_, opts) = &d {
            opts.available
        } else {
            Parts {
                world: false,
                pokemon: false,
                balance: false,
            }
        };
        let title = match &d {
            Decision::Apply(p, _) if p.asset_only.is_some() => {
                format!("恢复「{}」的局部资产？", self.b.caption)
            }
            Decision::Apply(..) => format!("回退「{}」？", self.b.caption),
            Decision::Forget(p) => format!("移除「{}」？", p.name),
            Decision::Compact => "整理仓库空间？".into(),
            Decision::Mode(true) => "启用或补装在线取点？".into(),
            Decision::Mode(false) => "关闭在线取点？".into(),
            Decision::Discard(_) => "放弃未完成任务？".into(),
        };
        let b = self.b.clone();
        let owner = cx.weak_entity();
        let win = w.window_handle();
        let form = cx.new(|_| ConfirmPoint {
            b,
            owner,
            decision: d,
            parts,
            rid: intent(),
            busy: false,
            error: None,
            win,
        });
        w.open_dialog(cx, move |dlg, _, cx| {
            let allow = !form.read(cx).busy;
            dlg.centered()
                .title(title.clone())
                .w(px(560.))
                .keyboard(allow)
                .overlay_closable(allow)
                .close_button(allow)
                .child(form.clone())
        })
    }
    fn options(&mut self, p: PointInfo, w: &Window, cx: &mut Context<Self>) {
        if self.saving() {
            return;
        }
        let win = w.window_handle();
        let b = self.b.clone();
        let key = p.id.clone();
        self.writing = true;
        cx.spawn(async move |v, cx| {
            let r = b
                .get::<RestoreOptions>("worldPointRestoreOptions", json!({"point":key}))
                .await;
            let _ = win.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    s.writing = false;
                    if s.selected.as_ref() == Some(&key) && s.active(cx) {
                        match r {
                            Ok(opt) => s.confirm(Decision::Apply(p, opt), w, cx),
                            Err(e) => s.notice = Some(Err(e)),
                        }
                    }
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }
    fn copy(&mut self, p: PointInfo, w: &Window, cx: &mut Context<Self>) {
        if self.saving() {
            return;
        }
        let kind = if p.worlds.is_empty() {
            "资产副本"
        } else {
            "世界副本"
        };
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(format!("选择保存{kind}的目录").into()),
        });
        let win = w.window_handle();
        let b = self.b.clone();
        self.writing = true;
        cx.spawn(async move |v, cx| {
            let dir = dialog
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let r = match dir {
                Ok(Some(ps))
                    if !ps.is_empty()
                        && v.read_with(cx, |s, cx| {
                            s.selected.as_ref() == Some(&p.id) && s.active(cx)
                        })
                        .unwrap_or(false) =>
                {
                    let short = p.id.chars().take(12).collect::<String>();
                    let dest = ps[0].join(format!("{kind}-{short}"));
                    b.get::<Value>(
                        "restoreWorldPoint",
                        json!({"point":p.id,"destination":dest,"requestId":intent()}),
                    )
                    .await
                    .map(|v| {
                        Some(format!(
                            "{kind}已恢复到 {}",
                            v["destination"].as_str().unwrap_or("所选目录")
                        ))
                    })
                }
                Ok(_) => Ok(None),
                Err(e) => Err(e),
            };
            let _ = win.update(cx, |_, _, cx| {
                v.update(cx, |s, cx| {
                    s.writing = false;
                    match r {
                        Ok(Some(m)) => s.notice = Some(Ok(m)),
                        Err(e) => s.notice = Some(Err(e)),
                        Ok(None) => {}
                    }
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }
}
impl ConfirmPoint {
    fn send(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let live = self.owner.upgrade().is_some_and(|o| {
            let p = o.read(cx);
            p.active(cx)
                && (!p.saving() || matches!(self.decision, Decision::Mode(false)))
                && match &self.decision {
                    Decision::Apply(item, _) => {
                        p.selected.as_ref() == Some(&item.id)
                            && p.snap.as_ref().is_some_and(|s| stopped(&s.mode))
                    }
                    Decision::Forget(item) => p.selected.as_ref() == Some(&item.id),
                    _ => true,
                }
        });
        if !live {
            self.error = Some("当前目标或服务器状态已改变，请关闭后重新核对。".into());
            cx.notify();
            return;
        }
        let (op, args) = match &self.decision {
            Decision::Apply(p, opts) => {
                let a = self.parts;
                if !a.world && !a.pokemon && !a.balance {
                    return;
                }
                (
                    "applyWorldPoint",
                    json!({"point":p.id,"name":p.name,"reviewedAssetSettings":opts.current,"restoreParts":a,"requestId":self.rid}),
                )
            }
            Decision::Forget(p) => (
                "forgetWorldPoint",
                json!({"point":p.id,"requestId":self.rid}),
            ),
            Decision::Compact => ("compactWorldPoints", json!({"requestId":self.rid})),
            Decision::Discard(task) => (
                "discardOnlinePoint",
                json!({"task":task,"requestId":self.rid}),
            ),
            Decision::Mode(enabled) => (
                "setOnlinePoints",
                json!({"enabled":enabled,"requestId":self.rid}),
            ),
        };
        self.busy = true;
        self.error = None;
        let b = self.b.clone();
        let win = self.win;
        let owner = self.owner.clone();
        cx.spawn(async move |v, cx| {
            let r = b.get::<Value>(op, args).await;
            let _ = win.update(cx, |_, w, cx| match r {
                Ok(reply) => {
                    w.close_dialog(cx);
                    let _ = owner.update(cx, |s, cx| {
                        s.notice = Some(Ok(match op {
                            "applyWorldPoint" => format!(
                                "已恢复：{}。操作前已自动留底。",
                                ["world", "pokemon", "balance"]
                                    .into_iter()
                                    .zip(["世界", "宝可梦", "余额"])
                                    .filter(|(k, _)| reply["restoredParts"][k] == true)
                                    .map(|(_, l)| l)
                                    .collect::<Vec<_>>()
                                    .join("、")
                            ),
                            "compactWorldPoints" => format!(
                                "整理完成，释放 {}。",
                                crate::transfers::bytes(
                                    reply["releasedBytes"].as_u64().unwrap_or(0)
                                )
                            ),
                            "forgetWorldPoint" => {
                                s.selected = None;
                                "回退点已移除，未改动服务器世界。".into()
                            }
                            _ => "操作已完成。".into(),
                        }));
                        s.load(w, cx)
                    });
                }
                Err(e) => {
                    let _ = v.update(cx, |s, cx| {
                        s.busy = false;
                        s.error = Some(e);
                        cx.notify()
                    });
                }
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for ConfirmPoint {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut d = div().flex().flex_col().gap_3();
        let label = match &self.decision {
            Decision::Apply(p, o) => {
                d = d
                    .child(format!(
                        "{} · {} · {}",
                        self.b.caption,
                        p.name,
                        moment(p.created_at)
                    ))
                    .child(quiet(
                        format!(
                            "当前存储：{}。恢复前将为{}留底。",
                            scope_text(&o.current),
                            if self.parts.world {
                                "完整世界"
                            } else {
                                "所选资产"
                            }
                        ),
                        cx,
                    ));
                if p.asset_scope.as_ref().is_some_and(|s| s != &o.current) {
                    d = d.child("当前存储设置与取点时不同，只能恢复管理器已配对的部分。")
                }
                for (idx, label, available, value) in [
                    (0, "世界与玩家背包", o.available.world, self.parts.world),
                    (1, "宝可梦", o.available.pokemon, self.parts.pokemon),
                    (2, "玩家余额", o.available.balance, self.parts.balance),
                ] {
                    d = d.child(
                        Checkbox::new(("point-part", idx as usize))
                            .label(label)
                            .checked(value)
                            .disabled(self.busy || !available)
                            .on_click(cx.listener(move |s, v, _, cx| {
                                match idx {
                                    0 => s.parts.world = *v,
                                    1 => s.parts.pokemon = *v,
                                    _ => s.parts.balance = *v,
                                }
                                s.rid = intent();
                                cx.notify()
                            })),
                    )
                }
                if self.parts != o.available {
                    d = d.child(quiet("未选项保持现状，背包与交易记录可能不再对应。", cx))
                }
                if !o.available.balance && o.current.beconomy != "none" {
                    d = d.child(quiet("当前账本不会被替换，余额可能与背包不一致。", cx))
                }
                "确认回退"
            }
            Decision::Forget(_) => {
                d = d.child("其他时间点不受影响。整理仓库后才释放不再引用的数据块。");
                "确认移除"
            }
            Decision::Compact => {
                d = d.child("清理未被任何回退点引用的数据块，已保存的点不变。");
                "确认整理"
            }
            Decision::Mode(enabled) => {
                d = d.child(if *enabled {
                    "下次开服验证保存能力，不改写 mods、plugins 或原备份计划。取点临时需要一份存档空间。"
                } else if self.owner.upgrade().and_then(|p| p.read(cx).snap.as_ref().map(|s| s.mode.disable_without_stopping)).unwrap_or(false) {
                    "不再接收新取点，已提交的任务可以完成。不停服，不删除已有回退点。"
                } else {
                    "下次开服不加载组件，已有回退点不受影响。"
                });
                "确认设置"
            }
            Decision::Discard(_) => {
                d = d.child("只清理这次任务的临时文件，不改写世界或已保存的回退点。");
                "确认放弃"
            }
        };
        let none = matches!(self.decision, Decision::Apply(..))
            && !(self.parts.world || self.parts.pokemon || self.parts.balance);
        d.children(
            self.error
                .clone()
                .map(|e| div().text_color(cx.theme().danger).child(e)),
        )
        .child(
            row()
                .justify_end()
                .child(
                    Button::new("cancel-point-confirm")
                        .outline()
                        .label("取消")
                        .disabled(self.busy)
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("point-confirm")
                        .primary()
                        .label(label)
                        .disabled(self.busy || none)
                        .on_click(cx.listener(|s, _, _, cx| s.send(cx))),
                ),
        )
    }
}
impl Render for Points {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut d=group(cx)
            .child(crate::ui::panel(cx).p_4().gap_1()
                .child(row().justify_between()
                    .child(row().child(title("为当前世界留一个回退点"))
                        .child(crate::ui::explain("point-scope","世界回退点","保存世界、维度和玩家数据，重复的数据块只占一份空间。","需要保留程序、模组、插件或配置时，请改用整服备份。外部数据库始终需要另外保存。",cx)))
                    .child(Button::new("reload-points").ghost().label("刷新回退点")
                        .disabled(self.writing||self.reading).on_click(cx.listener(|s,_,w,cx|s.load(w,cx)))))
                .child(quiet("包括地图、维度和玩家背包。服务端程序与外部数据库要另行保存。",cx)))
            .child(message(&self.notice,cx));
        let Some(state) = &self.snap else {
            return d.when(self.reading, |d| d.child("正在读取回退点与在线能力…"));
        };
        let m = &state.mode;
        let busy = self.saving();
        if m.supported || m.enabled || m.pending.is_some() || !stopped(m) {
            let mode = if m.active {
                "在线取点已启用"
            } else if m.enabled {
                "已配置在线取点"
            } else if m.disable_without_stopping && !stopped(m) && m.supported {
                "在线取点已关闭"
            } else if m.supported {
                "可启用在线取点"
            } else {
                "仅支持停服取点"
            };
            let hint = if let Some(problem) = &m.problem {
                problem.clone()
            } else if m.slow_probe {
                "服务器已启动，但尚未确认安全取点边界。仍保留停服路线。".into()
            } else if m.probing {
                "正在与游戏线程核对保存接口，收到有效回执前不会在线读取存档。".into()
            } else if m.active {
                "已确认当前游戏线程的保存接口，不需要停服取点。".into()
            } else if m.enabled {
                "已经保存配置。下次开服时会验证在线保存能力，通过后才能在线取点。".into()
            } else if m.disable_without_stopping && !stopped(m) && m.supported {
                "已有回退点不受影响。如需重新启用，请先正常停服。".into()
            } else if m.supported && stopped(m) {
                format!(
                    "{} · 可在下次开服时验证在线保存能力。",
                    m.platform.as_deref().unwrap_or("已识别核心")
                )
            } else {
                "正常保存并停服后可以取点，不会自动重启。".into()
            };
            d = d.child(
                row()
                    .child(crate::ui::tag(mode, cx.theme().primary))
                    .child(quiet(hint, cx)),
            );
            if let Some(task) = &m.pending {
                let id = task.request_id.clone();
                d = d.child(
                    row().child(
                        Button::new("discard-online")
                            .outline()
                            .label("放弃未完成任务…")
                            .disabled(busy)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.confirm(Decision::Discard(id.clone()), w, cx)
                            })),
                    ),
                )
            }
            if m.pending.is_none() || (m.enabled && m.disable_without_stopping) {
                let on = m.enabled;
                let can = if on && m.disable_without_stopping {
                    true
                } else {
                    !busy && stopped(m) && (m.supported || on)
                };
                d = d.child(
                    row()
                        .child(
                            Button::new("set-online")
                                .outline()
                                .label(if on {
                                    "关闭在线取点…"
                                } else {
                                    "启用在线取点…"
                                })
                                .disabled(!can)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.confirm(Decision::Mode(!on), w, cx)
                                })),
                        )
                        .when(on && !m.installed && m.supported, |d| {
                            d.child(
                                Button::new("repair-online")
                                    .ghost()
                                    .label("补装内置组件")
                                    .disabled(busy || !stopped(m))
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        s.confirm(Decision::Mode(true), w, cx)
                                    })),
                            )
                        }),
                );
            }
        }
        d = d.child(
            row()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(quiet("回退点名称（可选）", cx))
                        .child(
                            Input::new(&self.name)
                                .aria_label("回退点名称（可选）")
                                .disabled(busy || m.pending.is_some()),
                        ),
                )
                .child(
                    Button::new("create-point")
                        .primary()
                        .label(if busy {
                            "正在保存…"
                        } else if let Some(p) = &m.pending {
                            if p.sealed {
                                "继续保存这次回退点"
                            } else {
                                "继续查看这次取点"
                            }
                        } else if m.active {
                            "创建在线回退点"
                        } else {
                            "创建世界回退点"
                        })
                        .disabled(busy || !(stopped(m) || m.active || m.pending.is_some()))
                        .on_click(cx.listener(|s, _, w, cx| s.create(w, cx))),
                ),
        );
        if let Some(job) = &state.job {
            d = d.child(quiet(
                match job.phase.as_str() {
                    "capturing" => "正在等待游戏固定世界和玩家数据，可以离开本页。".into(),
                    "packing" => "正在保存新增数据块，可以离开本页。".into(),
                    "saved" => format!(
                        "回退点已保存 · 新增块数据 {}",
                        crate::transfers::bytes(job.added_packed_bytes.unwrap_or(0))
                    ),
                    "failed" => job.error.clone().unwrap_or_else(|| "保存失败".into()),
                    "interrupted" => "上次保存中断，请核对可继续的任务。".into(),
                    other => other.to_owned(),
                },
                cx,
            ));
        }
        d = d.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(title("已保存的回退点"))
                .child(quiet(
                    format!(
                        "{} 个回退点 · 仓库文件合计 {}",
                        state.saved.listing.points.len(),
                        crate::transfers::bytes(state.saved.listing.repository_bytes)
                    ),
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .when(state.saved.listing.history_export, |row| {
                            row.child(
                                Button::new("export-world-history")
                                    .outline()
                                    .label("导出加密历史…")
                                    .tooltip(
                                        "导出加密仓库，离开这台电脑恢复时还需要相应的恢复口令。",
                                    )
                                    .disabled(busy || state.saved.listing.points.is_empty())
                                    .on_click(cx.listener(|s, _, w, cx| s.export_history(w, cx))),
                            )
                        })
                        .when(state.saved.listing.history_recovery_keys, |row| {
                            row.child(
                                Button::new("world-history-recovery-keys")
                                    .outline()
                                    .label("原仓库恢复口令…")
                                    .tooltip(
                                        "查看原仓库的恢复途径。请将恢复口令和导出文件分开保管。",
                                    )
                                    .disabled(busy)
                                    .on_click(
                                        cx.listener(|s, _, w, cx| s.manage_recovery_keys(w, cx)),
                                    ),
                            )
                        }),
                ),
        );
        let mut choices = div()
            .id("point-choices")
            .max_h(px(220.))
            .overflow_y_scroll()
            .flex()
            .flex_col();
        for (i, p) in state.saved.listing.points.iter().enumerate() {
            let id = p.id.clone();
            choices = choices.child(
                Button::new(("choose-point", i))
                    .ghost()
                    .justify_start()
                    .label(format!("{} · {}", p.name, moment(p.created_at)))
                    .when(self.selected.as_ref() == Some(&id), |b| {
                        b.bg(cx.theme().accent)
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.selected = Some(id.clone());
                        cx.notify()
                    })),
            );
        }
        d = d.child(choices);
        if let Some(p) = state
            .saved
            .listing
            .points
            .iter()
            .find(|p| Some(&p.id) == self.selected.as_ref())
        {
            let copy = p.clone();
            let apply = p.clone();
            let remove = p.clone();
            d = d
                .child(title(p.name.clone()))
                .child(quiet(
                    format!(
                        "{} · {} 个文件",
                        if p.worlds.is_empty() {
                            "局部留底 · 不含世界或背包".into()
                        } else {
                            p.worlds.keys().cloned().collect::<Vec<_>>().join("、")
                        },
                        p.file_count
                    ),
                    cx,
                ))
                .child(quiet(
                    format!(
                        "存档原始大小 {}　　本次新增入库块（含元数据） {}",
                        crate::transfers::bytes(p.logical_bytes),
                        crate::transfers::bytes(p.added_packed_bytes)
                    ),
                    cx,
                ))
                .children(compare_asset_scope(p, &state.saved.current_scope, cx))
                .child(
                    row()
                        .child(
                            Button::new("copy-world")
                                .outline()
                                .label(if p.worlds.is_empty() {
                                    "导出资产副本…"
                                } else {
                                    "恢复世界副本…"
                                })
                                .disabled(busy)
                                .on_click(
                                    cx.listener(move |s, _, w, cx| s.copy(copy.clone(), w, cx)),
                                ),
                        )
                        .child(
                            Button::new("rollback-point")
                                .primary()
                                .label(if p.worlds.is_empty() {
                                    "恢复这些资产…"
                                } else {
                                    "回到这个时间点…"
                                })
                                .disabled(busy || !stopped(m))
                                .on_click(
                                    cx.listener(move |s, _, w, cx| s.options(apply.clone(), w, cx)),
                                ),
                        )
                        .child(
                            Button::new("forget-point")
                                .ghost()
                                .label("移除回退点…")
                                .disabled(busy)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.confirm(Decision::Forget(remove.clone()), w, cx)
                                })),
                        ),
                );
        }
        d.child(
            row().child(
                Button::new("compact-points")
                    .ghost()
                    .label("整理未引用数据…")
                    .disabled(busy)
                    .on_click(cx.listener(|s, _, w, cx| s.confirm(Decision::Compact, w, cx))),
            ),
        )
    }
}
