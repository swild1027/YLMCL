//! Live evidence stays scoped to one registered local server. A chat message
//! and a timeout must never turn into a player count or a permission grant.
use super::{
    Cursor, Ink, Line, Tail, decode, rpc,
    workspace::{Tab, Workspace},
};
use crate::{disclosure::Disclosure, ui};
use gpui_kit::base::TestSupportExt as _;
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
use serde_json::{Value, json};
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
    setup: Option<Result<Value, String>>,
    checking: bool,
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
            setup: None,
            checking: false,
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
            request(&data, json!({"op":"command","id":id,"line":"list","generation":generation}))?;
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
    fn current(&self, cx: &App) -> bool {
        self.owner.upgrade().is_some_and(|owner| {
            let view = owner.read(cx);
            view.selected.as_ref() == Some(&self.id) && view.tab == Tab::Players && view.is_open()
        })
    }
    fn inspect_bridge(&mut self, cx: &mut Context<Self>) {
        if self.checking || self.staging || !self.current(cx) {
            return;
        }
        self.checking = true;
        self.setup = None;
        self.note = None;
        let id = self.id.clone();
        let data = self.data.clone();
        let task = self
            .rt
            .spawn_blocking(move || request(&data, json!({"op":"permissionSetup","id":id})));
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.checking = false;
                s.setup = Some(result);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn stage(&mut self, cx: &mut Context<Self>) {
        if self.staging || self.checking || !self.current(cx) {
            return;
        }
        let Some(Ok(review)) = &self.setup else {
            return;
        };
        if review["canStage"] != true || review["serverId"] != self.id {
            return;
        }
        let review = review.clone();
        self.staging = true;
        self.note = None;
        let id = self.id.clone();
        let data = self.data.clone();
        let task = self.rt.spawn_blocking(move || {
            request(
                &data,
                json!({"op":"stagePermissionBridge","id":id,"review":review}),
            )
        });
        cx.spawn(async move |v, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.staging = false;
                s.setup = None;
                s.note = Some(match r {
                    Ok(_) => "已加入这台服的维护草稿。尚未安装或重启。".into(),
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
        let generation = self.generation(cx);
        let ready = generation.is_some();
        let active = self.roster_generation == generation && ready;
        let mut list=ui::panel(cx).p_4().gap_2().child(ui::toolbar()
            .child(ui::row()
                .child(ui::section("在线玩家"))
                .child(ui::explain("roster-guide","在线名单","向当前进程发送 list，显示这次收到的名单。","这里只接受可识别的服务端回应。聊天消息、没有回应或重新启动都不能证明在线人数。",cx)))
            .child(Button::new("online-players").outline()
                .label(if self.roster_busy{"正在查询…"}else if active && self.roster.is_some(){"刷新名单"}else{"查询在线玩家"})
                .disabled(!ready || self.roster_busy)
                .tooltip("向当前运行的服务器请求一次名单")
                .on_click(cx.listener(|s,_,_,cx|s.roster(cx)))));
        if active && self.roster_busy {
            list = list.child("等待这台服回应…")
        } else if active && self.roster.is_some() {
            list = match self.roster.as_ref().unwrap() {
                Ok(r) => list
                    .child(
                        ui::row()
                            .child(ui::tag(
                                format!("{} / {} 人在线", r.online, r.max),
                                t.primary,
                            ))
                            .child(ui::note("上次查询结果", cx)),
                    )
                    .when(!r.names.is_empty(), |d| d.child(r.names.clone())),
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
        let enabled = !self.waiting
            && [&self.name, &self.world, &self.node]
                .iter()
                .all(|i| !i.read(cx).value().trim().is_empty());
        let core = self.owner.upgrade().and_then(|o| {
            let view = o.read(cx);
            if view.selected.as_ref() != Some(&self.id) {
                return None;
            }
            view.details.as_ref().map(|i| i.details.kind.clone())
        });
        if let Some(core) = core.filter(|kind| {
            matches!(
                kind.as_str(),
                "Vanilla" | "Fabric" | "Forge" | "NeoForge" | "Quilt"
            )
        }) {
            let name = if core == "Vanilla" {
                "原版".to_owned()
            } else {
                core
            };
            let hint = format!(
                "这台{name}服务器不支持随套件提供的权限查询插件。此功能需要兼容 Paper 的插件环境和 LuckPerms。"
            );
            return ui::column().gap_4().child(list).child(
                ui::panel(cx)
                    .p_4()
                    .gap_2()
                    .child(ui::section("玩家权限"))
                    .child(
                        div()
                            .id("permission-unavailable")
                            .test_support()
                            .role(Role::Status)
                            .aria_label(hint.clone())
                            .child(ui::note(hint, cx)),
                    ),
            );
        }
        let fields = ui::row().items_start().gap_3().flex_wrap().children(
            [
                (&self.name, "玩家名或 UUID"),
                (&self.world, "世界名"),
                (&self.node, "权限项"),
            ]
            .map(|(source, label)| {
                ui::column()
                    .flex_1()
                    .min_w(px(172.))
                    .gap_1()
                    .child(ui::note(label, cx))
                    .child(Input::new(source).aria_label(label))
            }),
        );
        let mut policy=ui::column().gap_3()
            .child(ui::row().child(ui::section("核对权限"))
                .child(ui::explain("permission-guide","权限依据","只读查询 LuckPerms 对玩家、世界和这一项权限的回答。","失去连接或插件没有回答时，权限为未知。未定义不代表允许。玩家不在目标世界时，部分条件可能与实际游玩不同。",cx)))
            .child(ui::note("读取当前权限及命中规则。查询不会修改权限或执行玩家指令。",cx))
            .child(fields)
            .child(ui::toolbar()
                .child(Button::new("query-permission").primary()
                    .label(if self.waiting{"等待回答…"}else{"查询这项权限"})
                    .disabled(!enabled||!ready)
                    .on_click(cx.listener(|s,_,_,cx|s.permission(cx))))
                .child(self.bridge.button("permission-bridge","准备只读查询插件",w,cx)
                    .on_click(cx.listener(|s,_,_,cx|{
                        s.bridge.toggle(cx.reduce_motion());
                        if s.bridge.open(){s.inspect_bridge(cx)}
                        cx.notify()
                    }))))
            .when(!ready,|d|d.child(ui::note("可以先填写条件，服务器就绪后再查询。",cx)))
            .when(self.bridge.open(),|d|{
                let mut setup=ui::panel(cx).gap_2().p_4()
                   .child(ui::row().justify_between().child(ui::section("Paper 与 LuckPerms"))
                       .child(Button::new("refresh-permission-setup").ghost()
                            .label(if self.checking{"正在核对…"}else{"重新核对"})
                            .disabled(self.staging||self.checking).on_click(cx.listener(|s,_,_,cx|s.inspect_bridge(cx)))));
                match &self.setup{
                    Some(Ok(info))=>{
                        let message=info["reason"].as_str().unwrap_or("未读到安装要求").to_owned();
                        setup=setup.child(div().id("permission-setup-result").role(Role::Status).test_support().aria_label(message.clone()).child(ui::note(message,cx)));
                        if info["canStage"]==true {
                            let dependency=info["dependency"].as_str().unwrap_or("需要 LuckPerms").to_owned();
                            setup=setup.child(div().id("permission-requirements").role(Role::Status).test_support()
                              .aria_label(dependency.clone()).child(ui::message(dependency,matches!(info["dependencyState"].as_str(),Some("missing"|"disabling")),cx)))
                             .child(ui::row().gap_3()
                               .child(Button::new("permission-bridge-stage").outline()
                                 .label(if self.staging{"正在加入…"}else{"加入插件草稿"})
                                 .disabled(self.staging).on_click(cx.listener(|s,_,_,cx|s.stage(cx))))
                               .child(ui::note("维护时另行确认安装与重启。",cx)));
                        }
                    }
                    Some(Err(e))=>setup=setup.child(ui::message(e.clone(),true,cx)),
                    _=>{}
                }
                d.child(setup)
            });
        if self.waiting {
            policy = policy.child("等待这台服务器上的权限插件回答…")
        }
        if let Some(r) = &self.answer {
            match r {
                Err(e) => policy = policy.child(div().text_color(t.danger).child(e.clone())),
                Ok(a) => {
                    if a.generation.is_some() && a.generation != generation {
                        policy = policy.child(ui::message(
                            "以下是之前运行时的回答。服务器就绪后请重新查询。",
                            false,
                            cx,
                        ));
                    }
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
                            policy = policy.child(ui::note(
                                "先在上方「准备只读查询插件」里核对版本和依赖。",
                                cx,
                            ))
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
            .pb_4()
            .child(list)
            .child(policy)
            .children(self.note.clone().map(|text| {
                div()
                    .id("permission-stage-receipt")
                    .role(Role::Status)
                    .test_support()
                    .aria_label(text.clone())
                    .child(ui::note(text, cx))
            }))
    }
}
