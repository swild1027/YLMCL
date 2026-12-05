//! Live evidence stays scoped to one registered local server. A chat message
//! and a timeout must never turn into a player count or a permission grant.
use super::{
    Cursor, Ink, Line, Tail, decode, rpc,
    workspace::{Tab, Workspace},
};
use crate::disclosure::Disclosure;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use serde::Deserialize;
use serde_json::json;
use std::{path::PathBuf, time::Duration};
use tokio::runtime::Handle;
use ylmcl_desktop_host::suite::request;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    player: String,
    world: String,
    permission: String,
    decision: Option<String>,
    reason: Option<String>,
    mode: Option<String>,
    rule: Option<String>,
    holder: Option<String>,
    holder_type: Option<String>,
    uuid: Option<String>,
    identity_source: Option<String>,
    plugin_version: Option<String>,
    adapter: Option<String>,
    observed_at: Option<u64>,
    context_at: Option<u64>,
    generation: Option<String>,
    world_id: Option<String>,
    context: Option<serde_json::Value>,
    rule_context: Option<serde_json::Value>,
}
struct Roster {
    online: u32,
    max: u32,
    names: String,
}
fn parse_list(text: &str) -> Option<Roster> {
    // Standard server logs prefix the command reply with time and logger
    // brackets; no arbitrary substring matches inside chat/player text.
    let mut s = text.trim();
    while let Some(rest) = s.strip_prefix('[') {
        let (_, tail) = rest.split_once(']')?;
        s = tail.trim_start()
    }
    let s = s.trim_start_matches(':').trim_start();
    let data = s.strip_prefix("There are ")?;
    let (online, rest) = data.split_once(" of a max")?;
    let rest = rest
        .strip_prefix("imum")
        .unwrap_or(rest)
        .strip_prefix(" of ")?;
    let (max, names) = rest.split_once(" players online:")?;
    Some(Roster {
        online: online.parse().ok()?,
        max: max.parse().ok()?,
        names: names.trim().to_owned(),
    })
}
fn manager_time(sec: u64) -> String {
    if sec == 0 {
        "尚无记录".into()
    } else {
        crate::diagnostics::time(sec.saturating_mul(1000))
    }
}
fn reason(s: &str) -> &'static str {
    match s {
        "not_running" => "先启动这台服，并等控制面板显示已就绪。",
        "missing_plugin" => "目录中未找到 LuckPerms。",
        "missing_bridge" => "需要随套件签名的只读查询插件，安装后须重启一次。",
        "timeout" => "本次运行没有在时限内回答，请核对插件是否已启用。",
        "identity_unknown" => "无法对应这个玩家，请改用已核对的 UUID。",
        "world_unavailable" => "这次运行未载入该世界。",
        "query_failed" => "插件读取用户数据失败。",
        _ => "证据不足，不能据此判断权限。",
    }
}
pub(super) struct Players {
    data: PathBuf,
    id: String,
    rt: Handle,
    owner: WeakEntity<Workspace>,
    name: Entity<InputState>,
    world: Entity<InputState>,
    node: Entity<InputState>,
    serial: u64,
    waiting: bool,
    answer: Option<Result<Answer, String>>,
    details: Disclosure,
    bridge: Disclosure,
    staging: bool,
    note: Option<String>,
    roster_generation: Option<String>,
    roster: Option<Result<Roster, String>>,
    roster_busy: bool,
    _subs: Vec<Subscription>,
}
impl Players {
    pub(super) fn new(
        data: PathBuf,
        id: String,
        rt: Handle,
        owner: WeakEntity<Workspace>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("玩家名或 UUID"));
        let world = cx.new(|cx| InputState::new(w, cx).placeholder("例如 world_nether"));
        let node = cx.new(|cx| InputState::new(w, cx).placeholder("例如 essentials.home"));
        let mut subs = vec![];
        for i in [&name, &world, &node] {
            subs.push(cx.subscribe(i, |s, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    s.serial += 1;
                    s.waiting = false;
                    s.answer = None;
                    cx.notify()
                }
            }))
        }
        Self {
            data,
            id,
            rt,
            owner,
            name,
            world,
            node,
            serial: 0,
            waiting: false,
            answer: None,
            details: Default::default(),
            bridge: Default::default(),
            staging: false,
            note: None,
            roster_generation: None,
            roster: None,
            roster_busy: false,
            _subs: subs,
        }
    }
    fn generation(&self, cx: &App) -> Option<String> {
        let w = self.owner.upgrade()?;
        let s = w.read(cx);
        if s.selected.as_ref() != Some(&self.id) || s.tab != Tab::Players {
            return None;
        }
        s.status
            .as_ref()
            .filter(|s| s.state == "running")?
            .generation
            .clone()
    }
    fn roster(&mut self, cx: &mut Context<Self>) {
        let Some(generation) = self.generation(cx) else {
            return;
        };
        if self.roster_busy {
            return;
        }
        self.roster_busy = true;
        self.roster = None;
        self.roster_generation = Some(generation.clone());
        let id = self.id.clone();
        let data = self.data.clone();
        let task = self.rt.spawn_blocking(move || {
            let first: Tail = rpc(&data, &id, "logTail")?;
            let mut cursor: Cursor = first.cursor;
            if cursor.generation != generation {
                return Err("服务器刚刚重启，请重新查询。".into());
            }
            request(&data, json!({"op":"command","id":id,"line":"list"}))?;
            for i in 0..12 {
                if i > 0 {
                    std::thread::sleep(Duration::from_millis(350))
                }
                let tail: Tail = decode(
                    request(&data, json!({"op":"logTail","id":id,"cursor":cursor}))?,
                    "logTail",
                )?;
                if tail.reset || tail.cursor.generation != generation {
                    break;
                }
                cursor = tail.cursor;
                if let Some(e) = tail.capture_error {
                    return Err(e);
                }
                for (i, text) in tail.lines.iter().enumerate() {
                    let channel = tail
                        .channels
                        .get(i)
                        .map(String::as_str)
                        .unwrap_or("unknown");
                    if matches!(channel, "chat" | "warning") {
                        continue;
                    }
                    let line = Line::parse(text, channel.to_owned(), &mut Ink::default());
                    if let Some(r) = parse_list(&line.text) {
                        return Ok(r);
                    }
                }
            }
            Err("没有读到可识别的名单，人数未知。".into())
        });
        cx.spawn(async move |v, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.roster_busy = false;
                s.roster = Some(r);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn permission(&mut self, cx: &mut Context<Self>) {
        let player = self.name.read(cx).value().trim().to_owned();
        let world = self.world.read(cx).value().trim().to_owned();
        let permission = self.node.read(cx).value().trim().to_owned();
        if self.waiting
            || [&player, &world, &permission]
                .into_iter()
                .any(|s| s.is_empty())
        {
            return;
        }
        self.serial += 1;
        let epoch = self.serial;
        self.waiting = true;
        self.answer = None;
        self.details = Default::default();
        let data = self.data.clone();
        let id = self.id.clone();
        let task=self.rt.spawn_blocking(move||decode::<Answer>(request(&data,json!({"op":"permissions","id":id,"player":player,"world":world,"permission":permission}))?,"permissions"));
        cx.spawn(async move |v, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if epoch == s.serial {
                    s.waiting = false;
                    s.answer = Some(r);
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify()
    }
    fn stage(&mut self, cx: &mut Context<Self>) {
        if self.staging {
            return;
        }
        self.staging = true;
        self.note = None;
        let id = self.id.clone();
        let data = self.data.clone();
        let task = self
            .rt
            .spawn_blocking(move || request(&data, json!({"op":"stagePermissionBridge","id":id})));
        cx.spawn(async move |v, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.staging = false;
                s.note = Some(match r {
                    Ok(_) => "已加入这台服的维护草稿；尚未安装或重启。".into(),
                    Err(e) => e,
                });
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Players {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let muted = t.muted_foreground;
        let rule = t.border;
        let generation = self.generation(cx);
        let ready = generation.is_some();
        let active = self.roster_generation == generation && ready;
        let mut list = div().flex().flex_col().gap_2().child(
            div()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .child("在线玩家"),
        );
        if active && self.roster_busy {
            list = list.child("等待这台服回应…")
        } else if active && self.roster.is_some() {
            list = match self.roster.as_ref().unwrap() {
                Ok(r) => list
                    .child(format!("{} / {} 人在线", r.online, r.max))
                    .child(r.names.clone()),
                Err(e) => list.child(e.clone()).child(
                    div().child(
                        Button::new("player-terminal")
                            .ghost()
                            .label("查看终端输出")
                            .on_click(cx.listener(|s, _, _, cx| {
                                let _ = s.owner.update(cx, |w, cx| w.goto(Tab::Terminal, cx));
                            })),
                    ),
                ),
            }
        } else {
            list = list.child(div().text_sm().text_color(muted).child(if ready {
                "查询此刻的名单，不会离开本页。"
            } else {
                "服务器就绪后可查询在线玩家。"
            }))
        }
        list = list.child(
            div().flex().child(
                Button::new("online-players")
                    .outline()
                    .label("查询在线玩家")
                    .disabled(!ready || self.roster_busy)
                    .on_click(cx.listener(|s, _, _, cx| s.roster(cx))),
            ),
        );
        let enabled = !self.waiting
            && [&self.name, &self.world, &self.node]
                .iter()
                .all(|i| !i.read(cx).value().trim().is_empty());
        let stage = || {
            Button::new("permission-bridge-stage")
                .outline()
                .label("加入插件草稿")
                .disabled(self.staging)
                .on_click(cx.listener(|s, _, _, cx| s.stage(cx)))
        };
        let mut policy=div().pt_4().border_t_1().border_color(rule).flex().flex_col().gap_3().child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("查权限依据")).child(div().text_sm().text_color(muted).child("读取权限系统的回答，不授予权限，也不会执行玩家命令。")).child(div().flex().gap_3().when(w.viewport_size().width<px(1000.),|d|d.flex_col()).children([(&self.name,"玩家名或 UUID"),(&self.world,"世界名"),(&self.node,"权限项")].map(|(i,label)|div().min_w_0().flex_1().child(div().text_sm().child(label)).child(Input::new(i).aria_label(label)))))
 .child(self.bridge.button("permission-bridge","准备只读查询插件",w,cx).on_click(cx.listener(|s,_,_,cx|{s.bridge.toggle(cx.reduce_motion());cx.notify()})))
 .when(self.bridge.open(),|d|d.child("适用于 Paper 和 LuckPerms。可先把签名查询插件放进维护草稿，由服主决定何时重启。").child(div().flex().child(stage())))
 .child(div().child(Button::new("query-permission").primary().label("查询这项权限").disabled(!enabled).on_click(cx.listener(|s,_,_,cx|s.permission(cx)))));
        if self.waiting {
            policy = policy.child("等待这台服务器上的权限插件回答…")
        }
        if let Some(r) = &self.answer {
            match r {
                Err(e) => policy = policy.child(div().text_color(t.danger).child(e.clone())),
                Ok(a) => {
                    let verdict = match (a.reason.as_deref(), a.decision.as_deref()) {
                        (None, Some("true")) => "允许",
                        (None, Some("false")) => "明确拒绝",
                        (None, Some("undefined")) => "未定义",
                        _ => "未知",
                    };
                    policy = policy
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{verdict} · {}", a.permission)),
                        )
                        .child(format!(
                            "{} · {} · {}",
                            a.player,
                            a.world,
                            a.observed_at
                                .map(manager_time)
                                .unwrap_or_else(|| "时间未记录".into())
                        ));
                    if let Some(r) = &a.reason {
                        policy = policy.child(reason(r));
                        if r == "missing_bridge" && !self.bridge.open() {
                            policy = policy.child(div().flex().child(stage()))
                        }
                    } else {
                        policy = policy
                            .child(match a.mode.as_deref() {
                                Some("current") => "查询时玩家就在这个世界。",
                                Some("other_world") => "按所选世界及服务器固定条件试算。",
                                _ => "仅使用所选世界及服务器固定条件。",
                            })
                            .child(a.rule.as_ref().map_or_else(
                                || "插件未提供命中的规则。".into(),
                                |r| {
                                    format!(
                                        "命中 {r}{}",
                                        a.holder.as_ref().map_or_else(String::new, |h| format!(
                                            " · {} {h}",
                                            if a.holder_type.as_deref() == Some("group") {
                                                "继承自组"
                                            } else {
                                                "玩家规则"
                                            }
                                        ))
                                    )
                                },
                            ))
                            .child(
                                self.details
                                    .button("permission-evidence", "查看依据", w, cx)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.details.toggle(cx.reduce_motion());
                                        cx.notify()
                                    })),
                            );
                        if self.details.open() {
                            for (k, v) in [
                                ("玩家 UUID", a.uuid.clone()),
                                ("身份依据", a.identity_source.clone()),
                                ("插件", a.plugin_version.clone()),
                                ("查询适配器", a.adapter.clone()),
                                ("环境采集", a.context_at.map(manager_time)),
                                ("运行编号", a.generation.clone()),
                                ("世界编号", a.world_id.clone()),
                                ("查询条件", a.context.as_ref().map(ToString::to_string)),
                                ("规则条件", a.rule_context.as_ref().map(ToString::to_string)),
                            ] {
                                if let Some(v) = v {
                                    policy = policy.child(format!("{k}　{v}"))
                                }
                            }
                        }
                    }
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(list)
            .child(policy)
            .children(self.note.clone())
    }
}
