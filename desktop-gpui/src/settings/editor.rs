pub(super) use super::fields::Kind;
use super::{fields::*, muted, section, title};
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
pub(super) struct Editor {
    kind: Kind,
    svc: Arc<AppService>,
    rt: Handle,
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
}
impl Editor {
    pub(super) fn new(
        kind: Kind,
        svc: Arc<AppService>,
        rt: Handle,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut s = Self {
            kind,
            svc,
            rt,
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
        };
        s.load(cx);
        s
    }
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.notice = None;
        self.error = None;
        let svc = self.svc.clone();
        let kind = self.kind;
        let t = self.rt.spawn_blocking(move || {
            let r = kind.read(&svc);
            let cap =
                (kind == Kind::Game).then(|| svc.host_memory_capacity().map_err(|e| e.message));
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
                        s.capacity = cap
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
    pub(super) fn rebind(&mut self) {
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
                                .child(Input::new(e).aria_label(key).disabled(self.busy)),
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
            if label == "内存分配" {
                pane = pane.child(muted(
                    match &self.capacity {
                        Some(Ok(c)) => format!(
                            "本机物理内存 {} MiB · 当前可用 {} MiB · 固定额度上限 {} MiB",
                            c.total_mb, c.available_mb, c.max_fixed_mb
                        ),
                        Some(Err(e)) => format!("无法读取本机容量：{e}"),
                        None => String::new(),
                    },
                    cx,
                ))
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
        let t = self.rt.spawn_blocking(move || {
            next.save(&old, &svc)?;
            Ok::<_, String>(next)
        });
        cx.spawn(async move |view, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(n) => {
                        s.values = n.fields();
                        s.saved = Some(n);
                        s.hydrate = true;
                        s.notice = Some("已保存。")
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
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
            Kind::Downloads => (
                "游戏下载",
                "版本列表与安装文件可分别选源；带宽与并发使用共享下载引擎。",
                "保存下载偏好",
            ),
        };
        d = d.child(title(name)).child(muted(desc, cx));
        let loaded = self.saved.is_some();
        if loaded {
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
        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("settings-form-scroll")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(d),
            )
            .child(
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
