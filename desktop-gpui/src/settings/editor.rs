pub(super) use super::fields::Kind;
use super::{fields::*, muted, section, title};
use crate::file_work::FileWork;
use crate::picker::{self, Choice, Field};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{collections::BTreeMap, sync::Arc};
use tokio::runtime::Handle;
use ylmcl_app::AppService;
enum Control {
    Choice(picker::Picker),
    Text(Entity<InputState>),
    Lines(Entity<TextareaState>),
}
pub(crate) struct Editor {
    kind: Kind,
    command_only: bool,
    svc: Arc<AppService>,
    files: FileWork,
    saved: Option<Record>,
    values: Values,
    controls: BTreeMap<&'static str, Control>,
    subs: Vec<Subscription>,
    hydrate: bool,
    busy: bool,
    error: Option<String>,
    notice: Option<&'static str>,
    open: BTreeMap<&'static str, crate::disclosure::Disclosure>,
    capacity: Option<Result<ylmcl_contract::HostMemoryCapacity, String>>,
    instance_preview: Option<Result<ylmcl_contract::VersionMemoryPreview, String>>,
    preview_request: u64,
}
pub(crate) struct LaunchOptionsSaved;
impl EventEmitter<LaunchOptionsSaved> for Editor {}

impl Editor {
    pub(super) fn new(
        kind: Kind,
        svc: Arc<AppService>,
        rt: Handle,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_files(kind, svc, FileWork::Tokio(rt), cx)
    }

    fn with_files(
        kind: Kind,
        svc: Arc<AppService>,
        files: FileWork,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_mode(kind, svc, files, false, cx)
    }

    pub(crate) fn for_command_repair(
        instance: Option<String>,
        svc: Arc<AppService>,
        files: FileWork,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_mode(
            instance.map_or(Kind::Game, Kind::Instance),
            svc,
            files,
            true,
            cx,
        )
    }

    pub(crate) fn busy(&self) -> bool {
        self.busy
    }

    fn command_key(&self) -> &'static str {
        if matches!(self.kind, Kind::Instance(_)) {
            INSTANCE_PRE
        } else {
            PRE
        }
    }

    fn with_mode(
        kind: Kind,
        svc: Arc<AppService>,
        files: FileWork,
        command_only: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut s = Self {
            kind,
            command_only,
            svc,
            files,
            saved: None,
            values: Values::new(),
            controls: BTreeMap::new(),
            subs: vec![],
            hydrate: false,
            busy: false,
            error: None,
            notice: None,
            open: {
                let mut mark = crate::disclosure::Disclosure::default();
                mark.toggle(true);
                BTreeMap::from([("内存分配", mark)])
            },
            capacity: None,
            instance_preview: None,
            preview_request: 0,
        };
        s.load(cx);
        s
    }
    pub(crate) fn for_instance(
        id: String,
        svc: Arc<AppService>,
        rt: Handle,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(Kind::Instance(id), svc, rt, cx)
    }

    fn refresh_instance_preview(&mut self, cx: &mut Context<Self>) {
        if self.command_only {
            return;
        }
        let Kind::Instance(id) = &self.kind else {
            return;
        };
        let mode = self.values.get(INSTANCE_MEMORY).map(String::as_str);
        let memory = match mode {
            Some("inherit") => Some(ylmcl_contract::MemorySetting::FollowGlobal),
            Some("auto") => Some(ylmcl_contract::MemorySetting::Auto),
            _ => None,
        };
        let id = id.clone();
        let svc = self.svc.clone();
        self.preview_request = self.preview_request.wrapping_add(1);
        let ticket = self.preview_request;
        let task = self.files.run(move || {
            svc.version_memory_preview(&id, memory)
                .map_err(|e| e.message)
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.preview_request == ticket {
                    s.instance_preview = Some(r);
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.notice = None;
        self.error = None;
        let svc = self.svc.clone();
        let kind = self.kind.clone();
        let command_only = self.command_only;
        let t = self.files.run(move || {
            let r = kind.read(&svc);
            let cap = (!command_only && kind == Kind::Game)
                .then(|| svc.host_memory_capacity().map_err(|e| e.message));
            (r, cap)
        });
        cx.spawn(async move |v, cx| {
            let r = t.await;
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok((Ok(item), cap)) => {
                        s.values = item.fields();
                        s.saved = Some(item);
                        s.hydrate = true;
                        s.capacity = cap;
                        s.refresh_instance_preview(cx);
                    }
                    Ok((Err(e), _)) => s.error = Some(e),
                    Err(e) => s.error = Some(e.to_string()),
                };
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn set(&mut self, key: &'static str, val: String, cx: &mut Context<Self>) {
        if self.busy || self.values.get(key) == Some(&val) {
            return;
        }
        self.values.insert(key, val);
        if key == INSTANCE_MEMORY {
            self.refresh_instance_preview(cx);
        }
        self.error = None;
        self.notice = None;
        cx.notify()
    }
    fn bind(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.hydrate {
            return;
        }
        self.hydrate = false;
        self.subs.clear();
        self.controls.clear();
        for (&key, value) in &self.values {
            if self.command_only && key != self.command_key() && key != WAIT {
                continue;
            }
            let options = options_for(key);
            let c = if !options.is_empty() {
                let p = picker::new(w, cx);
                picker::sync(
                    &p,
                    options
                        .iter()
                        .map(|(k, l)| Choice::new(*k, *l, ""))
                        .collect(),
                    Some(value),
                    w,
                    cx,
                );
                self.subs
                    .push(cx.subscribe(&p, move |s, _, ev: &picker::Confirm, cx| {
                        s.set(key, ev.0.clone(), cx)
                    }));
                Control::Choice(p)
            } else if matches!(key, JVM | ARGS) {
                let e = cx.new(|cx| {
                    TextareaState::new(w, cx)
                        .rows(3)
                        .placeholder("每行一个参数；留空使用默认值")
                        .default_value(value.clone())
                });
                self.subs
                    .push(cx.subscribe(&e, move |s, e, ev: &InputEvent, cx| {
                        if matches!(ev, InputEvent::Change) {
                            s.set(key, e.read(cx).value().to_string(), cx)
                        }
                    }));
                Control::Lines(e)
            } else {
                let hint = match key {
                    TARGET => "使用实例目录",
                    CACHE => "使用启动器缓存",
                    EXE => "选择本机 Java 可执行文件",
                    TITLE => "使用游戏原标题",
                    PRE => "不执行额外命令",
                    INSTANCE_PRE => "只在启动此实例时执行，留空则不执行实例命令",
                    AUTO_JOIN => "服务器地址，可带端口",
                    _ => "",
                };
                let e = cx.new(|cx| {
                    InputState::new(w, cx)
                        .placeholder(hint)
                        .default_value(value.clone())
                });
                self.subs
                    .push(cx.subscribe(&e, move |s, e, ev: &InputEvent, cx| {
                        if matches!(ev, InputEvent::Change) {
                            s.set(key, e.read(cx).value().to_string(), cx)
                        }
                    }));
                Control::Text(e)
            };
            self.controls.insert(key, c);
        }
    }
    pub(crate) fn rebind(&mut self) {
        self.hydrate = self.saved.is_some();
    }
    fn choose(&mut self, key: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let file = key == EXE;
        let handle = w.window_handle();
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: file,
            directories: !file,
            multiple: false,
            prompt: Some(format!("选择{key}").into()),
        });
        cx.spawn(async move |view, cx| {
            let r = dialog
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(Some(paths)) => {
                        if let Some(p) = paths.into_iter().next() {
                            let val = p.to_string_lossy().into_owned();
                            s.set(key, val.clone(), cx);
                            if let Some(Control::Text(e)) = s.controls.get(key) {
                                let e = e.clone();
                                cx.defer(move |cx| {
                                    let _ = handle.update(cx, |_, w, cx| {
                                        e.update(cx, |i, cx| i.set_value(val, w, cx))
                                    });
                                });
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn row(&self, key: &'static str, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut r = div()
            .min_w_0()
            .max_w(px(650.))
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(key));
        match &self.controls[key] {
            Control::Choice(p) => {
                picker::sync(
                    p,
                    options_for(key)
                        .iter()
                        .map(|(k, l)| Choice::new(*k, *l, ""))
                        .collect(),
                    self.values.get(key),
                    w,
                    cx,
                );
                r = r.child(
                    div()
                        .max_w(px(410.))
                        .h(px(36.))
                        .child(Field::new(p).accessibility_label(key).disabled(self.busy)),
                )
            }
            Control::Text(e) => {
                let pick = matches!(key, TARGET | CACHE | EXE);
                r = r.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .max_w(px(
                                    if matches!(key, MB | MIN | MAX | LEVEL | RATE | W | H) {
                                        210.
                                    } else {
                                        520.
                                    },
                                ))
                                .min_w_0()
                                .flex_1()
                                .child(Input::new(e).id(key).aria_label(key).disabled(self.busy)),
                        )
                        .when(pick, |d| {
                            d.child(
                                Button::new(("browse", e.entity_id()))
                                    .outline()
                                    .label("浏览…")
                                    .accessibility_label(format!("选择{key}"))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |s, _, w, cx| s.choose(key, w, cx))),
                            )
                        }),
                )
            }
            Control::Lines(e) => r = r.child(Textarea::new(e).aria_label(key).disabled(self.busy)),
        }
        r
    }
    fn group(
        &mut self,
        label: &'static str,
        summary: String,
        keys: &[&'static str],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mark = self.open.entry(label).or_default();
        let open = mark.open();
        let arrow = mark.arrow(w, cx);
        let mut pane = section(cx).p(px(14.));
        pane = pane.child(
            Button::new(label)
                .ghost()
                .aria_expanded(open)
                .accessibility_label(label)
                .w_full()
                .h(px(42.))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.open.entry(label).or_default().toggle(cx.reduce_motion());
                    cx.notify()
                }))
                .child(
                    div()
                        .flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .child(arrow)
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                        .child(div().flex_1())
                        .child(muted(summary, cx)),
                ),
        );
        if open {
            for &k in keys {
                pane = pane.child(self.row(k, w, cx))
            }
            if label == "高级启动选项"
                && self.saved.as_ref().is_some_and(|r| match r {
                    Record::Instance(i) => i
                        .defaults
                        .as_ref()
                        .is_ok_and(|d| d.pre_launch_command.is_some()),
                    _ => false,
                })
            {
                pane = pane.child(muted(
                    "若设置了全局启动前命令，会先执行全局命令，再执行本实例的命令。",
                    cx,
                ));
            }
            if label == "内存分配" {
                let note = if matches!(self.kind, Kind::Instance(_)) {
                    match &self.instance_preview {
                        Some(Ok(p)) => {
                            let chosen = if self.values[INSTANCE_MEMORY] == "fixed" {
                                self.values[MB].trim().parse::<i32>().ok()
                            } else {
                                Some(p.allocated_mb)
                            };
                            format!(
                                "物理内存 {} MiB · 当前可用 {} MiB · 分配{} · 固定上限 {} MiB",
                                p.capacity.total_mb,
                                p.capacity.available_mb,
                                chosen.map_or_else(|| "待输入".into(), |n| format!(" {n} MiB")),
                                p.capacity.max_fixed_mb
                            )
                        }
                        Some(Err(e)) => format!("无法读取实例内存预估：{e}"),
                        None => "正在读取实例内存预估…".into(),
                    }
                } else {
                    match &self.capacity {
                        Some(Ok(c)) => format!(
                            "本机物理内存 {} MiB · 当前可用 {} MiB · 固定额度上限 {} MiB",
                            c.total_mb, c.available_mb, c.max_fixed_mb
                        ),
                        Some(Err(e)) => format!("无法读取本机容量：{e}"),
                        None => String::new(),
                    }
                };
                pane = pane.child(muted(note, cx));
            }
        }
        pane
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(old) = self.saved.clone() else {
            return;
        };
        let next = match old.draft(&self.values) {
            Ok(n) if n != old => n,
            Ok(_) => return,
            Err(e) => {
                self.error = Some(e);
                cx.notify();
                return;
            }
        };
        self.busy = true;
        self.notice = None;
        self.error = None;
        let svc = self.svc.clone();
        let t = self.files.run(move || next.save(&old, &svc));
        cx.spawn(async move |view, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(n) => {
                        s.values = n.fields();
                        s.saved = Some(n);
                        s.hydrate = true;
                        s.notice = Some("已保存。");
                        s.refresh_instance_preview(cx);
                        if s.command_only || matches!(s.kind, Kind::Instance(_)) {
                            cx.emit(LaunchOptionsSaved);
                        }
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn inherited_summary(&self, key: &'static str) -> String {
        let Some(Record::Instance(doc)) = &self.saved else {
            return self.summary(key);
        };
        let field = match key {
            INSTANCE_MEMORY => MEMORY,
            INSTANCE_WINDOW => WINDOW,
            _ => return self.summary(key),
        };
        if self.values[key] != "inherit" {
            return self.summary(key);
        }
        let Ok(defaults) = &doc.defaults else {
            return "跟随启动器 · 默认值未读取".into();
        };
        let values = Record::Game(defaults.clone()).fields();
        let current = &values[field];
        let desc = if field == MEMORY && current == "fixed" {
            format!("{} MiB", values[MB])
        } else {
            options_for(field)
                .iter()
                .find(|(k, _)| *k == current)
                .map(|(_, label)| (*label).to_owned())
                .unwrap_or_else(|| current.clone())
        };
        format!("跟随启动器 · {desc}")
    }

    fn summary(&self, key: &'static str) -> String {
        options_for(key)
            .iter()
            .find(|(k, _)| self.values[key] == *k)
            .map(|(_, n)| n.to_string())
            .unwrap_or_default()
    }
}
impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.bind(w, cx);
        let mut d = div().flex().flex_col().gap_3();
        let instance = matches!(self.kind, Kind::Instance(_));
        let (name, desc, save) = match self.kind {
            Kind::Game => (
                "游戏默认值",
                "这些是下一次启动的默认条件。为某个实例单独设过的项目，仍用它自己的值。",
                "保存游戏默认值",
            ),
            Kind::Isolation => (
                "默认版本隔离",
                "为未单独设置的实例选择默认目录布局，不会迁移现有存档。",
                "保存默认策略",
            ),
            Kind::Instance(_) => (
                "这份游戏的启动配置",
                "这些选项只影响当前实例。Java 和登录方式各自保存；更改隔离策略不会移动现有存档。",
                "保存实例设置",
            ),
            Kind::Downloads => (
                "游戏下载",
                "版本列表与安装文件可分别选源；带宽与并发使用共享下载引擎。",
                "保存下载偏好",
            ),
        };
        let save = if self.command_only {
            "保存并返回诊断"
        } else {
            save
        };
        let loaded = self.saved.is_some();
        if self.command_only {
            d = d.child(muted(
                if instance {
                    "只修改此实例的启动前命令。留空不会禁用已有的全局命令。"
                } else {
                    "此处是全局启动前命令，更改也会影响使用该命令的其他实例。"
                },
                cx,
            ));
            if loaded {
                let key = self.command_key();
                d = d.child(self.row(key, w, cx));
                if !self.values[key].trim().is_empty() {
                    d = d.child(self.row(WAIT, w, cx));
                }
            }
        } else {
            d = d.child(title(name)).child(muted(desc, cx));
        }
        if loaded && !self.command_only {
            match self.kind {
                Kind::Isolation => d = d.child(section(cx).child(self.row(ISO, w, cx))),
                Kind::Downloads => {
                    for (title_, keys) in [
                        ("下载来源", vec![FILE, LIST]),
                        ("带宽与并发", {
                            let mut ks = vec![CON];
                            if self.values[CON] == "fixed" {
                                ks.push(LEVEL)
                            }
                            ks.push(SPEED);
                            if self.values[SPEED] == "limited" {
                                ks.push(RATE)
                            }
                            ks
                        }),
                        ("文件位置", vec![TARGET, CACHE]),
                    ] {
                        let mut g = section(cx).child(title(title_));
                        for k in keys {
                            g = g.child(self.row(k, w, cx))
                        }
                        d = d.child(g)
                    }
                }
                Kind::Instance(_) => {
                    let mut memory = vec![INSTANCE_MEMORY];
                    if self.values[INSTANCE_MEMORY] == "fixed" {
                        memory.push(MB);
                    }
                    let mut window = vec![INSTANCE_WINDOW];
                    if self.values[INSTANCE_WINDOW] == "sized" {
                        window.extend([W, H]);
                    }
                    window.push(TITLE);
                    let mut advanced = vec![JVM, ARGS, GC, INSTANCE_PRE];
                    if !self.values[INSTANCE_PRE].trim().is_empty() {
                        advanced.push(WAIT);
                    }
                    advanced.extend([MOD_UPDATES, FILE_CHECK]);
                    let default_error = self.saved.as_ref().and_then(|r| match r {
                        Record::Instance(doc) => doc.defaults.as_ref().err().cloned(),
                        _ => None,
                    });
                    d = d
                        .children(
                            default_error.map(|e| muted(format!("启动器默认值读取失败：{e}"), cx)),
                        )
                        .child(self.group(
                            "内存分配",
                            self.inherited_summary(INSTANCE_MEMORY),
                            &memory,
                            w,
                            cx,
                        ))
                        .child(self.group(
                            "游戏窗口",
                            self.inherited_summary(INSTANCE_WINDOW),
                            &window,
                            w,
                            cx,
                        ))
                        .child(self.group(
                            "游戏目录",
                            self.summary(INSTANCE_ISOLATION),
                            &[INSTANCE_ISOLATION],
                            w,
                            cx,
                        ))
                        .child(self.group("自动加入服务器", String::new(), &[AUTO_JOIN], w, cx))
                        .child(self.group("高级启动选项", self.summary(GC), &advanced, w, cx));
                }
                Kind::Game => {
                    let mut ks = vec![JAVA];
                    match self.values[JAVA].as_str() {
                        "range" => ks.extend([MIN, MAX]),
                        "path" => ks.push(EXE),
                        _ => {}
                    }
                    d = d.child(self.group("游戏 Java 策略", self.summary(JAVA), &ks, w, cx));
                    let mut ks = vec![MEMORY];
                    if self.values[MEMORY] == "fixed" {
                        ks.push(MB)
                    }
                    d = d.child(self.group("内存分配", self.summary(MEMORY), &ks, w, cx));
                    let mut ks = vec![WINDOW];
                    if self.values[WINDOW] == "sized" {
                        ks.extend([W, H])
                    }
                    ks.push(TITLE);
                    d = d.child(self.group("游戏窗口", self.summary(WINDOW), &ks, w, cx));
                    let mut ks = vec![JVM, ARGS, GC, PRE];
                    if !self.values[PRE].is_empty() {
                        ks.push(WAIT)
                    }
                    d = d.child(self.group("高级启动选项", self.summary(GC), &ks, w, cx));
                }
            }
        }
        let draft = self.saved.as_ref().map(|s| s.draft(&self.values));
        let dirty = match (&self.saved, &draft) {
            (Some(base), Some(Ok(n))) => base != n,
            (_, Some(Err(_))) => true,
            _ => false,
        };
        let err = self.error.clone().or_else(|| draft.and_then(Result::err));
        d = d.children(err.map(|e| div().text_sm().text_color(cx.theme().danger).child(e)));
        let reload = if dirty {
            "舍弃草稿并重新读取"
        } else {
            "重新读取设置"
        };
        let body = if instance || self.command_only {
            // Instance details already own the page scroll; do not nest a second one.
            div().w_full().flex().flex_col().gap_2().child(d)
        } else {
            div().size_full().min_h_0().flex().flex_col().gap_2().child(
                div()
                    .id("settings-form-scroll")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(d),
            )
        };
        body.child(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_2()
                .border_t_1()
                .border_color(cx.theme().border)
                .pt_3()
                .child(muted(
                    if self.busy {
                        "正在处理…"
                    } else if dirty {
                        "尚未保存"
                    } else {
                        self.notice.unwrap_or(if loaded {
                            "当前配置"
                        } else {
                            "未读取设置"
                        })
                    },
                    cx,
                ))
                .child(div().flex_1())
                .child(
                    Button::new("read-settings")
                        .ghost()
                        .label(reload)
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, _, cx| s.load(cx))),
                )
                .when(loaded, |d| {
                    d.child(
                        Button::new(save)
                            .primary()
                            .label(save)
                            .disabled(self.busy || !dirty)
                            .on_click(cx.listener(|s, _, _, cx| s.save(cx))),
                    )
                }),
        )
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests {
    use super::{Editor, FileWork, Kind, TITLE};
    use gpui_kit::{
        AppContext as _, TestAppContext,
        component::Root,
        px, size,
        test::{TestAppContextExt, TestWindowExt},
    };
    use std::{sync::Arc, time::Duration};
    use ylmcl_app::{AppConfig, AppService};
    use ylmcl_contract::{CreateInstanceRequest, GetVersionSettingsRequest};

    #[gpui_kit::test]
    async fn instance_launch_form_saves_the_intended_instance(cx: &mut TestAppContext) {
        let fixture = tempfile::tempdir().unwrap();
        let service = Arc::new(
            AppService::new(AppConfig {
                data_dir: Some(fixture.path().to_owned()),
                ..AppConfig::default()
            })
            .unwrap(),
        );
        let create = |name: &str| {
            service
                .create_instance(CreateInstanceRequest {
                    name: name.into(),
                    version: "1.20.1".into(),
                    components: vec![],
                    source: None,
                    java: None,
                    player_name: None,
                    memory_mb: None,
                })
                .unwrap()
                .id
        };
        let id = create("待编辑实例");
        let other = create("保持原样");
        let tested_id = id.clone();
        let svc = service.clone();
        let files = cx.update(|cx| FileWork::Headless(cx.background_executor().clone()));
        cx.update(gpui_kit::init);
        let window = cx.open_window(size(px(960.), px(940.)), |w, cx| {
            let panel = cx.new(|cx| Editor::with_files(Kind::Instance(tested_id), svc, files, cx));
            Root::new(panel, w, cx)
        });
        cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
            w.try_find("游戏窗口").is_some_and(|r| r.visible())
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| {
            w.click("游戏窗口", cx);
            w.click(TITLE, cx);
            w.input("Local title", cx);
            assert_eq!(w.find(TITLE).value(), Some("Local title"));
        })
        .unwrap();
        // Input change notifications are delivered after the enclosing
        // window update releases its borrow, before a separate mouse event.
        cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
            w.try_find("保存实例设置")
                .is_some_and(|b| b.disabled() != Some(true))
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click("保存实例设置", cx))
            .unwrap();
        let read = |id: &str| {
            service
                .version_settings(&GetVersionSettingsRequest {
                    instance_id: id.into(),
                })
                .unwrap()
                .settings
        };
        cx.wait_for(window.into(), Duration::from_secs(4), |_, _| {
            read(&id).window_title.as_deref() == Some("Local title")
        })
        .await;
        assert!(read(&id).window.is_none());
        assert!(read(&other).window_title.is_none());
    }
}
