use super::*;
use crate::disclosure::Disclosure;
use chrono::{Local, NaiveDateTime, TimeZone};
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::checkbox::Checkbox;
use std::time::Duration;
mod promotion;
#[cfg(all(test, windows, feature = "headless-ui"))]
mod schedule_tests;
#[derive(Clone, Deserialize)]
struct Change {
    kind: String,
    name: String,
    target: String,
    before: Option<String>,
    after: Option<String>,
}
#[derive(Deserialize)]
struct Pending {
    revision: String,
    changes: Vec<Change>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Preview {
    server_id: String,
    revision: String,
    settings_token: String,
    observed_run: Option<Value>,
    jar: String,
    heap: Option<String>,
    changes: Vec<PreviewFile>,
}
#[derive(Deserialize)]
struct PreviewFile {
    target: String,
}
#[derive(Deserialize)]
struct Record {
    id: String,
    state: String,
    #[serde(default)]
    steps: Vec<Step>,
    error: Option<String>,
}
#[derive(Deserialize)]
struct Step {
    step: String,
    time: u64,
    detail: Option<String>,
}
#[derive(Deserialize, PartialEq)]
struct Schedule {
    at: u64,
    state: String,
    error: Option<String>,
    request: Value,
}
struct Snapshot {
    plan: Pending,
    linked: usize,
    java: String,
    jar: String,
    templates: Result<Vec<String>, String>,
    schedule: Result<Option<Schedule>, String>,
    record: Result<Option<Record>, String>,
}
#[derive(Clone, PartialEq)]
struct Conditions {
    java: String,
    jar: String,
    revision: String,
    reviewed: bool,
    at: Option<i64>,
}
impl Conditions {
    fn args(&self) -> Value {
        json!({"java":self.java,"jar":self.jar,"revision":self.revision,"reviewedExternal":self.reviewed})
    }
}
struct Approval {
    input: Conditions,
    p: Preview,
    request_id: String,
}
pub(in crate::server) struct Plan {
    b: Binding,
    owner: WeakEntity<Workspace>,
    snap: Option<Snapshot>,
    load_error: Option<String>,
    expected_draft: Option<String>,
    read: u64,
    busy: bool,
    writing: bool,
    generation: u64,
    notice: Option<Result<String, String>>,
    schedule_observer: Option<Task<()>>,
    schedule_error: Option<String>,
    java: Entity<InputState>,
    jar: Entity<InputState>,
    at: Entity<InputState>,
    template: Entity<InputState>,
    reviewed: bool,
    startup_baseline: Option<(String, String)>,
    approval: Option<Approval>,
    launch: Disclosure,
    timing: Disclosure,
    templates: Disclosure,
    expanded: Option<String>,
    raw: bool,
    promotion: promotion::Promotion,
    _subs: Vec<Subscription>,
}
pub(super) fn change_kind(s: &str) -> &str {
    match s {
        "config" => "修改配置",
        "install" => "安装或更新插件",
        "modInstall" => "安装或更新模组",
        "enable" => "重新启用插件",
        "modEnable" => "重新启用模组",
        "disable" => "停用插件 · 保留文件与数据",
        "modDisable" => "停用模组 · 保留文件",
        s => s,
    }
}
fn safe_diff(s: &str) -> String {
    let safe: Vec<_> = s
        .lines()
        .filter_map(|l| l.trim().split_once('='))
        .filter(|(k, v)| {
            matches!(
                k.trim(),
                "max-players"
                    | "view-distance"
                    | "simulation-distance"
                    | "spawn-protection"
                    | "online-mode"
                    | "white-list"
                    | "difficulty"
                    | "gamemode"
            ) && v.trim().len() <= 24
                && v.trim()
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .map(|(k, v)| format!("{}={}", k.trim(), v.trim()))
        .collect();
    if safe.is_empty() {
        "其他字段保留在本机原文中。".into()
    } else {
        safe.join("\n")
    }
}
fn preview_note(
    before: Option<&str>,
    after: Option<&str>,
    a: Option<&str>,
    b: Option<&str>,
) -> &'static str {
    if before.is_none() || after.is_none() {
        "缺少一侧的文件内容，无法完整对照。摘要仅显示部分常用字段。"
    } else if before != after && a == b {
        "文件有变化，当前摘要中的字段相同。请在本机展开完整原文核对差异。"
    } else {
        "摘要只显示部分常用字段。其他字段和原始格式请在本机展开核对。"
    }
}
fn step_label(s: &str) -> &str {
    match s {
        "stop" | "stopped" => "正常停服",
        "backup" => "已建立整服备份",
        "onDisk" => "已写入磁盘",
        "start" | "started" => "启动服务端",
        "ready" => "服务端已就绪",
        s => s,
    }
}
impl Plan {
    pub(super) fn suspend(&mut self) {
        self.approval = None;
        self.generation += 1;
        self.raw = false;
        self.schedule_observer = None;
    }
    pub(super) fn new(
        b: Binding,
        owner: WeakEntity<Workspace>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut field = |label: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(w, cx).placeholder(label))
        };
        let java = field("Java 可执行文件", cx);
        let jar = field("服务端 JAR 或受管核心", cx);
        let at = field("YYYY-MM-DD HH:MM", cx);
        let template = field("模板名称", cx);
        let promotion = promotion::Promotion::new(field("例如 plugins/Essentials/config.yml", cx));
        let mut subs = vec![];
        for i in [&java, &jar, &at] {
            subs.push(cx.subscribe(i, |s, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    s.generation += 1;
                    s.approval = None;
                    cx.notify()
                }
            }))
        }
        Self {
            b,
            owner,
            snap: None,
            load_error: None,
            expected_draft: None,
            read: 0,
            busy: false,
            writing: false,
            generation: 0,
            notice: None,
            schedule_observer: None,
            schedule_error: None,
            java,
            jar,
            at,
            template,
            reviewed: false,
            startup_baseline: None,
            approval: None,
            launch: Default::default(),
            timing: Default::default(),
            templates: Default::default(),
            expanded: None,
            raw: false,
            promotion,
            _subs: subs,
        }
    }
    pub(in crate::server) fn expect_draft(&mut self, revision: Option<String>) {
        self.expected_draft = revision
    }
    pub(in crate::server) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.load_record(None, w, cx)
    }
    pub(in crate::server) fn load_record(
        &mut self,
        record: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.writing {
            return;
        }
        self.read += 1;
        self.generation += 1;
        self.approval = None;
        self.expanded = None;
        self.raw = false;
        self.busy = true;
        self.load_error = None;
        self.schedule_observer = None;
        self.schedule_error = None;
        let read = self.read;
        let b = self.b.clone();
        let rt = b.rt.clone();
        let win = w.window_handle();
        let t = rt.spawn_blocking(move || {
            let plan = b.call("pending", json!({}))?;
            let prefs: super::super::Prefs = b.call("preferences", json!({}))?;
            let details: super::super::Details = b.call("details", json!({}))?;
            Ok::<_, String>(Snapshot {
                plan,
                linked: prefs.clients.len(),
                java: prefs
                    .java
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                jar: if prefs.jar.is_empty() {
                    details.launch_jar.unwrap_or_default()
                } else {
                    prefs.jar
                },
                templates: b.call("templates", json!({})),
                schedule: b.call("scheduleInfo", json!({})),
                record: b.call("maintenanceRecord", json!({"recordId":record})),
            })
        });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = win.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    if read != s.read {
                        return;
                    }
                    s.busy = false;
                    match r {
                        Ok(snap) => {
                            if s.expected_draft
                                .take()
                                .is_some_and(|rev| rev != snap.plan.revision)
                            {
                                s.snap = None;
                                s.load_error = Some(
                                    "交班时关联的草稿版本已变化。刷新清单可读取当前版本。".into(),
                                );
                                cx.notify();
                                return;
                            }

                            // Keep deliberate per-maintenance overrides. If a field still
                            // reflected its prior default, follow the newly saved startup settings.
                            if s.startup_baseline
                                .as_ref()
                                .is_none_or(|(j, _)| s.java.read(cx).value().as_ref() == j)
                            {
                                s.java
                                    .update(cx, |i, cx| i.set_value(snap.java.clone(), w, cx));
                            }
                            if s.startup_baseline
                                .as_ref()
                                .is_none_or(|(_, j)| s.jar.read(cx).value().as_ref() == j)
                            {
                                s.jar
                                    .update(cx, |i, cx| i.set_value(snap.jar.clone(), w, cx));
                            }
                            s.startup_baseline = Some((snap.java.clone(), snap.jar.clone()));
                            if !snap.plan.changes.is_empty()
                                && (s.java.read(cx).value().is_empty()
                                    || s.jar.read(cx).value().is_empty())
                                && !s.launch.open()
                            {
                                s.launch.toggle(true)
                            }
                            s.snap = Some(snap)
                        }
                        Err(e) => {
                            s.load_error = Some(e);
                            s.snap = None
                        }
                    }
                    s.observe_schedule(w, cx);
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }

    fn observe_schedule(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.schedule_observer = None;
        if self.busy || self.writing || !self.is_current(cx) {
            return;
        }
        let Some(waiting) = self
            .snap
            .as_ref()
            .and_then(|snap| snap.schedule.as_ref().ok()?.as_ref())
            .filter(|sc| sc.state == "waiting")
        else {
            return;
        };
        // Before the deadline, cheaply check whether another window changed
        // the appointment. At and after the deadline, wait for the manager's
        // receipt without refreshing the whole form or invalidating its draft.
        let now = Local::now().timestamp().max(0) as u64;
        let deadline = waiting.at;
        let delay = if deadline > now {
            (deadline - now).min(45)
        } else {
            2
        };
        let read = self.read;
        let b = self.b.clone();
        let win = w.window_handle();
        self.schedule_observer = Some(cx.spawn(async move |v, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(delay))
                .await;
            let active = v
                .update(cx, |s, cx| {
                    s.read == read && !s.busy && !s.writing && s.is_current(cx)
                })
                .unwrap_or(false);
            if !active {
                return;
            }
            let result = b.get::<Option<Schedule>>("scheduleInfo", json!({})).await;
            let _ = win.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    if s.read != read || s.busy || s.writing || !s.is_current(cx) {
                        return;
                    }
                    match result {
                        Ok(latest) => {
                            let changed = s
                                .snap
                                .as_ref()
                                .is_some_and(|snap| snap.schedule.as_ref().ok() != Some(&latest));
                            if changed {
                                // Once the appointment changes, refresh its linked
                                // receipt and the now-current draft as one screen.
                                s.load(w, cx);
                                return;
                            }
                            if s.schedule_error.take().is_some() {
                                cx.notify();
                            }
                        }
                        Err(e) => {
                            if s.schedule_error.as_ref() != Some(&e) {
                                s.schedule_error = Some(e);
                                cx.notify();
                            }
                        }
                    }
                    if now < deadline && deadline <= Local::now().timestamp().max(0) as u64 {
                        // The time boundary changes which action is valid even
                        // if the manager hasn't published a new receipt yet.
                        cx.notify();
                    }
                    s.observe_schedule(w, cx);
                })
            });
        }));
    }
    fn conditions(&self, schedule: bool, cx: &App) -> Result<Conditions, String> {
        let plan = &self.snap.as_ref().ok_or("维护清单尚未读取")?.plan;
        if plan.changes.is_empty() {
            return Err("没有待执行的改动。".into());
        }
        let at = if schedule {
            let text = self.at.read(cx).value();
            let local = NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M")
                .map_err(|_| "请输入本机时间，例如 2027-01-09 18:30。")?;
            let sec = Local
                .from_local_datetime(&local)
                .single()
                .ok_or("本机时区中的时间不存在或有歧义。")?
                .timestamp();
            if sec <= Local::now().timestamp() {
                return Err("请选择未来的执行时间。".into());
            }
            Some(sec)
        } else {
            None
        };
        Ok(Conditions {
            java: self.java.read(cx).value().trim().into(),
            jar: self.jar.read(cx).value().trim().into(),
            revision: plan.revision.clone(),
            reviewed: self.reviewed,
            at,
        })
    }
    fn preview(&mut self, schedule: bool, w: &Window, cx: &mut Context<Self>) {
        if self.busy || self.writing {
            return;
        }
        let input = match self.conditions(schedule, cx) {
            Ok(v) => v,
            Err(e) => {
                self.notice = Some(Err(e));
                cx.notify();
                return;
            }
        };
        self.generation += 1;
        let g = self.generation;
        let win = w.window_handle();
        self.approval = None;
        self.notice = Some(Ok("正在核对文件、依赖与启动条件…".into()));
        let b = self.b.clone();
        cx.spawn(async move |v, cx| {
            let r = b.get::<Preview>("previewMaintenance", input.args()).await;
            let _ = v.update(cx, |s, cx| {
                if g != s.generation {
                    return;
                }
                match r {
                    Ok(p)
                        if p.server_id == s.b.id
                            && p.revision == input.revision
                            && s.conditions(schedule, cx).ok().as_ref() == Some(&input) =>
                    {
                        s.approval = Some(Approval {
                            input,
                            p,
                            request_id: intent(),
                        });
                        s.notice = None;
                        let view = cx.weak_entity();
                        cx.defer(move |cx| {
                            let _ = win.update(cx, |_, w, cx| {
                                view.update(cx, |s, cx| {
                                    if s.generation == g && s.is_current(cx) {
                                        s.review(w, cx)
                                    }
                                })
                            });
                        });
                    }
                    Ok(_) => s.notice = Some(Err("维护条件已变化，请重新预览。".into())),
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn is_current(&self, cx: &App) -> bool {
        self.owner.upgrade().is_some_and(|o| {
            let w = o.read(cx);
            w.tab == Tab::Changes && w.selected.as_ref() == Some(&self.b.id) && w.is_open()
        })
    }
    fn review(&self, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt;
        let Some(a) = &self.approval else { return };
        let rid = a.request_id.clone();
        let role = self
            .owner
            .upgrade()
            .and_then(|s| {
                s.read(cx).details.as_ref().map(|i| {
                    if i.lineage.is_some() {
                        "测试副本"
                    } else {
                        "正式服"
                    }
                })
            })
            .unwrap_or("本机服务器");
        let server = self.b.caption.clone();
        let options = format!(
            "核心 {} · JVM 内存上限 {}",
            a.p.jar,
            a.p.heap.as_deref().unwrap_or("由 Java 决定")
        );
        let changes: Vec<_> = a.p.changes.iter().map(|f| f.target.clone()).collect();
        let linked = self.snap.as_ref().map_or(0, |s| s.linked);
        let due = a.input.at;
        let stopped =
            a.p.observed_run
                .as_ref()
                .and_then(|status| status["stopped"].as_bool());
        let (submit, summary) = match (due, stopped) {
            (Some(_), _) => (
                "确认预约维护".into(),
                "到时若在运行，先正常停服。随后做整服备份、应用改动并启动。",
            ),
            (None, Some(true)) => (
                format!("应用并启动{role}"),
                "若用其他工具开服，请先在那里正常停服。确认后将备份整服、写入改动并启动。",
            ),
            (None, Some(false)) => (
                format!("停服维护并重启{role}"),
                "将通知玩家并正常停服。随后做整服备份，写入改动并重新启动。",
            ),
            (None, None) => (
                "应用改动并启动".into(),
                "如在运行会先正常停服。随后做整服备份、应用改动并启动，当前离线也会启动。",
            ),
        };
        let owner = cx.weak_entity();
        w.open_dialog(cx,move|d,w,cx|{
            let bind=owner.clone();
            let expected=rid.clone();
            let when=due.map(|at|format!("预约时间  {}",moment(at as u64))).unwrap_or_else(||"确认后立即开始".to_owned());
            d.centered().w((w.viewport_size().width-px(36.)).min(px(580.)))
                .title(if due.is_some(){"核对预约维护"}else{"核对本次维护"})
                .child(crate::ui::column().gap_3()
                    .child(crate::ui::row().child(crate::ui::tag(role,cx.theme().primary))
                        .child(crate::ui::section(server.clone()).truncate()))
                    .child(quiet(options.clone(),cx))
                    .child(crate::ui::panel(cx).p_3().gap_2()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("即将写入 · {} 项",changes.len())))
                        .child(div().id("plan-files").max_h(px(118.)).overflow_y_scroll()
                            .children(changes.iter().map(|c|div().font_family("Consolas").text_sm().child(c.clone())))))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(cx.theme().primary).child(when))
                    .child(div().text_sm().line_height(px(22.)).child(summary))
                    .children((linked>0).then(||quiet(format!("关联的 {linked} 个客户端需要在服务端就绪后重新连接。改动不会写到玩家电脑上。"),cx)))
                    .child(row().justify_end()
                        .child(Button::new("cancel-plan-preview").outline().label("取消预览").on_click(|_,w,cx|w.close_dialog(cx)))
                        .child(Button::new("confirm-plan").primary().label(submit.clone())
                            .on_click(move|_,w,cx|{
                                let _=bind.update(cx,|s,cx|if s.is_current(cx)&&s.approval.as_ref().is_some_and(|a|a.request_id==expected){s.apply(w,cx)});
                                w.close_dialog(cx);
                            }))))
        })
    }
    fn apply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.writing {
            return;
        }
        let Some(a) = self.approval.take() else {
            return;
        };
        if self.conditions(a.input.at.is_some(), cx).ok().as_ref() != Some(&a.input) {
            self.notice = Some(Err("条件已改变，请重新预览。".into()));
            cx.notify();
            return;
        }
        let mut args = a.input.args();
        args["settingsToken"] = a.p.settings_token.into();
        args["requestId"] = a.request_id.clone().into();
        if let Some(at) = a.input.at {
            args["at"] = at.into();
            self.mutate("schedule", args, "已预约维护。", None, w, cx)
        } else {
            if let Some(run) = a.p.observed_run {
                args["observedRun"] = run
            }
            self.mutate(
                "maintain",
                args,
                "维护已返回，请核对下面的实际步骤。",
                Some(a.request_id),
                w,
                cx,
            )
        }
    }
    fn mutate(
        &mut self,
        op: &'static str,
        args: Value,
        success: &'static str,
        record: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.writing || self.busy {
            return;
        }
        let installs = if op == "maintain" {
            self.snap
                .as_ref()
                .filter(|snap| args["revision"].as_str() == Some(snap.plan.revision.as_str()))
                .map(|snap| {
                    snap.plan
                        .changes
                        .iter()
                        .filter(|change| matches!(change.kind.as_str(), "install" | "modInstall"))
                        .count()
                })
                .unwrap_or(0)
        } else {
            0
        };
        self.writing = true;
        self.schedule_observer = None;
        self.generation += 1;
        self.approval = None;
        self.notice = Some(Ok("正在等待这台服务器的管理器回执…".into()));
        let b = self.b.clone();
        let win = w.window_handle();
        cx.spawn(async move |v, cx| {
            let r = b.get::<Value>(op, args).await;
            let notify_install = r.is_ok() && installs > 0;
            let _ = v.update(cx, |s, cx| {
                s.writing = false;
                s.notice = Some(r.map(|_| success.to_owned()));
                cx.notify()
            });
            let _ = win.update(cx, |_, w, cx| {
                if notify_install {
                    use gpui_kit::component::{WindowExt, notification::Notification};
                    w.push_notification(
                        Notification::success(format!("服务端已应用 {installs} 项扩展改动。"))
                            .title("服务器扩展安装完成"),
                        cx,
                    );
                }
                v.update(cx, |s, cx| s.load_record(record, w, cx))
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Plan {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let locked = self.busy || self.writing;
        let mut out = group(cx)
            .child(
                row().justify_between().child(row().child(title("本次维护"))
                    .child(crate::ui::explain("plan-guide","维护清单","在这里核对准备写入服务器的改动，草稿可以逐项撤回。","下载文件、保存配置草稿和执行维护是三个独立动作。请在正式执行前核对状态和影响范围。",cx))).child(
                    Button::new("reload-plan")
                        .ghost()
                        .label("刷新清单")
                        .disabled(locked)
                        .on_click(cx.listener(|s, _, w, cx| s.load(w, cx))),
                ),
            )
            .child(message(&self.notice, cx));
        let Some(snap) = &self.snap else {
            return out.child(
                self.load_error
                    .clone()
                    .unwrap_or_else(|| "正在读取维护清单…".into()),
            );
        };
        let plan = &snap.plan;
        let revision = plan.revision.clone();
        let promotion = self.promotion_view(cx);
        let empty_title = if promotion.is_some() {
            "当前测试副本没有待执行的改动"
        } else {
            "没有待执行的改动"
        };
        out = out.children(promotion);
        out = out.child(if plan.changes.is_empty() {
            plan_card(cx)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(empty_title))
                .child(quiet("保存配置草稿、规划已安装扩展的启停，或从下载中心加入扩展。只下载到本机的文件不会出现在这里。", cx))
                .child(row()
                    .child(Button::new("empty-plan-config").outline().label("编辑配置")
                        .on_click(cx.listener(|s,_,_,cx| route(&s.owner, Tab::Config, cx))))
                    .child(Button::new("empty-plan-extensions").outline().label("管理已安装扩展")
                        .on_click(cx.listener(|s, _, _, cx| route(&s.owner, Tab::Extensions, cx))))
                    .child(Button::new("empty-plan-downloads").outline().label("去下载中心")
                        .on_click(cx.listener(|s, _, _, cx| route(&s.owner, Tab::Downloads, cx)))))
        } else {
            quiet(
                format!(
                    "待核对 {} 项，尚未写入服务器。",
                    plan.changes.len()
                ),
                cx,
            )
        });
        if snap.linked > 0 && !plan.changes.is_empty() {
            let mut note = format!(
                "关联 {} 个客户端。维护不会替玩家修改文件或更新入服声明。",
                snap.linked
            );
            if plan.changes.iter().any(|c| c.target == "server.properties") {
                note.push_str("本次包含服务器配置，重启后请确认监听端口。");
            }
            out = out.child(quiet(note, cx)).child(
                row().child(
                    Button::new("plan-client-check")
                        .outline()
                        .label("去概况核对关联客户端")
                        .on_click(cx.listener(|s, _, _, cx| route(&s.owner, Tab::Overview, cx))),
                ),
            );
        }
        for (ix, c) in plan.changes.iter().enumerate() {
            let target = c.target.clone();
            let rev = revision.clone();
            let mut actions = row().child(
                Button::new(("discard", ix))
                    .ghost()
                    .label("撤回这项改动")
                    .disabled(locked)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.mutate(
                            "discard",
                            json!({"target":target,"revision":rev}),
                            "已撤回草稿中的这项改动。",
                            None,
                            w,
                            cx,
                        )
                    })),
            );
            let target = c.target.clone();
            if c.kind == "config" {
                actions = actions.child(
                    Button::new(("diff", ix))
                        .ghost()
                        .label("对照文件内容…")
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.raw = false;
                            s.expanded = if s.expanded.as_ref() == Some(&target) {
                                None
                            } else {
                                Some(target.clone())
                            };
                            cx.notify()
                        })),
                )
            }
            let name = if c.name == c.target {
                None
            } else {
                Some(c.name.clone())
            };
            out = out.child(
                crate::ui::panel(cx)
                    .p_3()
                    .gap_2()
                    .child(
                        crate::ui::row()
                            .flex_wrap()
                            .child(crate::ui::tag(change_kind(&c.kind), cx.theme().primary))
                            .children(
                                name.map(|n| div().font_weight(FontWeight::SEMIBOLD).child(n)),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .font_family("Consolas")
                                    .text_sm()
                                    .child(c.target.clone()),
                            ),
                    )
                    .child(actions),
            );
            if self.expanded.as_ref() == Some(&c.target) {
                let before = c.before.as_deref();
                let after = c.after.as_deref();
                let (a, b) = if self.raw {
                    out = out.child(crate::ui::message(
                        "正在显示完整原文，可能含私密字段。请避免将内容共享给他人。",
                        false,
                        cx,
                    ));
                    (c.before.clone(), c.after.clone())
                } else {
                    let a = before.map(safe_diff);
                    let b = after.map(safe_diff);
                    let note = preview_note(before, after, a.as_deref(), b.as_deref());
                    out = out.child(crate::ui::message(note, false, cx));
                    (a, b)
                };
                out = out.child(
                    row().child(
                        Button::new(("full-diff", ix))
                            .outline()
                            .label(if self.raw {
                                "收起完整原文"
                            } else {
                                "只在本机显示完整原文…"
                            })
                            .tooltip("展开后会显示完整配置，可能包含私密内容。")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.raw = !s.raw;
                                cx.notify()
                            })),
                    ),
                );
                for (k, src) in [("现在的文件", a), ("计划写入", b)] {
                    if let Some(src) = src {
                        out = out
                            .child(quiet(k, cx))
                            .child(div().font_family("Consolas").text_sm().child(src));
                    }
                }
            }
        }
        if !plan.changes.is_empty() {
            let rev = revision.clone();
            out = out.child(
                row().child(
                    Button::new("draft-handoff")
                        .ghost()
                        .label("交班时跟进这份草稿")
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.b.handoff(json!({"kind":"draft","id":rev,"version":rev}), w, cx)
                        })),
                ),
            );
        }
        if !plan.changes.is_empty() {
            out = out.child(
                self.launch
                    .button("maintenance-launch", "查看或调整本次启动设置…", w, cx)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.launch.toggle(cx.reduce_motion());
                        cx.notify()
                    })),
            );
            if self.launch.open() {
                out = out
                    .child(quiet(
                        "本次重启会以你的权限运行所选 Java 和服务端程序，请核对来源。",
                        cx,
                    ))
                    .child(
                        row()
                            .child(
                                div().flex_1().child("重启使用的 Java").child(
                                    Input::new(&self.java)
                                        .aria_label("重启使用的 Java")
                                        .disabled(locked),
                                ),
                            )
                            .child(
                                div().flex_1().child("服务端入口").child(
                                    Input::new(&self.jar)
                                        .aria_label("维护服务端入口")
                                        .disabled(locked),
                                ),
                            ),
                    )
                    .child(
                        row().child(
                            Button::new("setup-from-plan")
                                .ghost()
                                .label("去启动参数设置")
                                .on_click(
                                    cx.listener(|s, _, _, cx| route(&s.owner, Tab::Setup, cx)),
                                ),
                        ),
                    );
            }
            let is_trial = self.owner.upgrade().is_some_and(|o| {
                o.read(cx)
                    .details
                    .as_ref()
                    .is_some_and(|i| i.lineage.is_some())
            });
            if is_trial {
                out = out.child(
                    Checkbox::new("plan-reviewed")
                        .label("已核对测试副本的数据库与外部连接")
                        .checked(self.reviewed)
                        .disabled(locked)
                        .on_click(cx.listener(|s, v, _, cx| {
                            s.reviewed = *v;
                            s.approval = None;
                            s.generation += 1;
                            cx.notify()
                        })),
                )
            }
            out = out
                .child(quiet(
                    "预览不会改动文件。确认后会停服、备份、写入改动并启动。离线的服务器也会启动。",
                    cx,
                ))
                .child(
                    row().child(
                        Button::new("preview-maintenance")
                            .primary()
                            .label("预览本次维护")
                            .disabled(locked)
                            .on_click(cx.listener(|s, _, w, cx| s.preview(false, w, cx))),
                    ),
                );
            out = out.child(
                self.timing
                    .button("show-schedule", "预约稍后执行…", w, cx)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.timing.toggle(cx.reduce_motion());
                        cx.notify()
                    })),
            );
            if self.timing.open() {
                out = out
                    .child(quiet(
                        "按本机时间执行。电脑须开机；关闭窗口不会取消预约，错过五分钟不会补做。",
                        cx,
                    ))
                    .child(
                        row()
                            .child(
                                div().w(px(240.)).child(
                                    Input::new(&self.at)
                                        .aria_label("执行时间（本机时间）")
                                        .disabled(locked),
                                ),
                            )
                            .child(
                                Button::new("review-schedule")
                                    .outline()
                                    .label("预览预约…")
                                    .disabled(locked)
                                    .on_click(cx.listener(|s, _, w, cx| s.preview(true, w, cx))),
                            ),
                    );
            }
        }
        match &snap.schedule {
            Ok(Some(sc)) => {
                let can_cancel =
                    sc.state == "waiting" && sc.at > Local::now().timestamp().max(0) as u64;
                let state = match sc.state.as_str() {
                    "waiting" => "等待管理器执行回执",
                    "done" => "已完成",
                    "failed" => "失败",
                    _ => "未识别的预约状态",
                };
                out = out
                    .child(title("维护预约"))
                    .child(
                        div()
                            .id("maintenance-schedule-state")
                            .role(Role::Status)
                            .aria_label(state)
                            .test_support()
                            .child(format!("{} · {state}", moment(sc.at))),
                    )
                    .children(sc.error.as_ref().map(|e| quiet(e.clone(), cx)));
                if can_cancel && let Some(id) = sc.request["requestId"].as_str() {
                    let token = id.to_owned();
                    out = out.child(
                        row().child(
                            Button::new("cancel-schedule")
                                .outline()
                                .label("取消计划")
                                .disabled(locked)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.mutate(
                                        "cancelSchedule",
                                        json!({"scheduledRequest":token}),
                                        "预约已取消。",
                                        None,
                                        w,
                                        cx,
                                    )
                                })),
                        ),
                    );
                }
            }
            Err(e) => out = out.child(quiet(format!("预约未能读取：{e}"), cx)),
            _ => {}
        }
        out = out.children(
            self.schedule_error
                .as_ref()
                .map(|e| quiet(format!("暂未取得最新预约状态：{e}"), cx)),
        );
        if !plan.changes.is_empty() || snap.templates.as_ref().is_ok_and(|v| !v.is_empty()) {
            out = out.child(
                self.templates
                    .button("plan-templates", "复用维护方案…", w, cx)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.templates.toggle(cx.reduce_motion());
                        cx.notify()
                    })),
            );
            if self.templates.open() {
                out = out.child(quiet("载入只准备维护清单，不开服、不替换正式文件。", cx));
                if !plan.changes.is_empty() {
                    out = out.child(
                        row()
                            .child(
                                div().w(px(240.)).child(
                                    Input::new(&self.template)
                                        .aria_label("模板名称")
                                        .disabled(locked),
                                ),
                            )
                            .child(
                                Button::new("save-template")
                                    .outline()
                                    .label("保存当前草稿为模板")
                                    .disabled(locked)
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        let n = s.template.read(cx).value().trim().to_owned();
                                        s.mutate(
                                            "saveTemplate",
                                            json!({"name":n}),
                                            "已保存方案。",
                                            None,
                                            w,
                                            cx,
                                        )
                                    })),
                            ),
                    )
                }
                if let Ok(names) = &snap.templates {
                    for (ix, n) in names.iter().enumerate() {
                        let n = n.clone();
                        out = out.child(
                            row().child(
                                Button::new(("use-template", ix))
                                    .ghost()
                                    .label(format!("载入 {n}"))
                                    .disabled(locked)
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.mutate(
                                            "loadTemplate",
                                            json!({"name":n}),
                                            "方案已载入草稿。",
                                            None,
                                            w,
                                            cx,
                                        )
                                    })),
                            ),
                        );
                    }
                }
            }
        }
        if let Err(e) = &snap.templates {
            out = out.child(quiet(format!("模板未能读取：{e}"), cx))
        }
        match &snap.record {
            Ok(Some(r)) => {
                let key = r.id.clone();
                out = out.child(
                    row().child(
                        Button::new("maintenance-handoff")
                            .ghost()
                            .label("交班时跟进这次维护")
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.b.handoff(json!({"kind":"maintenance","id":key}), w, cx)
                            })),
                    ),
                );
                out = out
                    .child(title("维护实际记录"))
                    .child(match r.state.as_str() {
                        "complete" => "这次启动已收到就绪回执。玩法效果可进服核对。".into(),
                        "failed" => format!(
                            "维护未完成：{}",
                            r.error.as_deref().unwrap_or("查看管理器记录")
                        ),
                        _ => "尚无最终回执，先核对已经完成的步骤。".into(),
                    });
                for step in &r.steps {
                    out = out.child(quiet(
                        format!(
                            "{}　{}　{}",
                            moment(step.time),
                            step_label(&step.step),
                            step.detail.as_deref().unwrap_or("")
                        ),
                        cx,
                    ))
                }
            }
            Err(e) => out = out.child(quiet(format!("记录未能读取：{e}"), cx)),
            _ => {}
        }
        out
    }
}

fn plan_card(cx: &App) -> Div {
    crate::ui::panel(cx).p_4()
}

#[cfg(test)]
mod comparison_tests {
    use super::{preview_note, safe_diff};
    #[test]
    fn private_changes_are_not_misrepresented_as_identical_files() {
        let before = "level-name=Old\nmax-players=8\n";
        let after = "level-name=New\nmax-players=8\n";
        let (a, b) = (safe_diff(before), safe_diff(after));
        assert_eq!(a, b);
        assert_eq!(a, "max-players=8");
        let note = preview_note(Some(before), Some(after), Some(&a), Some(&b));
        assert!(note.contains("文件有变化"));
        assert!(!note.contains("Old") && !note.contains("New"));
        assert!(preview_note(None, Some(after), None, Some(&b)).contains("缺少"));
        assert!(!preview_note(Some(before), Some(before), Some(&a), Some(&a)).contains("有变化"));
    }
}
