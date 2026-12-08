use super::document::{self, Format, Kind, Scalar};
use super::*;
use crate::picker::{self, Choice, Confirm, Field, Picker};
use gpui_kit::component::checkbox::Checkbox;
use std::collections::{HashMap, HashSet};
#[derive(Deserialize)]
struct File {
    text: String,
    baseline: String,
}
enum Widget {
    Text {
        input: Entity<InputState>,
        _sub: Subscription,
    },
    Select {
        input: Picker,
        _sub: Subscription,
    },
    Flag,
}
struct Doc {
    target: String,
    base: String,
    original: String,
    text: String,
    format: Format,
}
pub(in crate::server) struct Editor {
    b: Binding,
    owner: WeakEntity<Workspace>,
    path: Entity<InputState>,
    raw: Entity<TextareaState>,
    doc: Option<Doc>,
    drafts: HashMap<(String, String), String>,
    show_stale: bool,
    rows: Vec<Scalar>,
    widgets: HashMap<String, Widget>,
    invalid: HashMap<String, String>,
    parse_error: Option<String>,
    skipped: bool,
    secret: bool,
    revealed: bool,
    mounted: bool,
    touched_fields: bool,
    read_seq: u64,
    loading: bool,
    writing: bool,
    notice: Option<Result<String, String>>,
    _subs: Vec<Subscription>,
}
impl Editor {
    fn subscriptions(
        path: &Entity<InputState>,
        raw: &Entity<TextareaState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.subscribe_in(path, w, |s, _, e: &InputEvent, w, cx| match e {
                InputEvent::PressEnter { .. } => s.load(w, cx),
                InputEvent::Change => {
                    s.remember();
                    s.read_seq += 1;
                    s.loading = false;
                    s.doc = None;
                    s.rows.clear();
                    s.widgets.clear();
                    s.notice = Some(Ok("按 Enter 读取这个文件。".into()));
                    cx.notify()
                }
                _ => {}
            }),
            cx.subscribe_in(raw, w, |s, i, e: &InputEvent, w, cx| {
                if matches!(e, InputEvent::Change)
                    && !s.writing
                    && let Some(doc) = &mut s.doc
                {
                    let text = document::edited(&doc.text, &i.read(cx).value());
                    s.touched_fields |= text != doc.text;
                    doc.text = text;
                    s.invalid.clear();
                    s.notice = None;
                    s.parse(w, cx);
                }
            }),
        ]
    }
    pub(super) fn rebind(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self._subs = Self::subscriptions(&self.path, &self.raw, w, cx);
        self.widgets.clear();
        self.read_seq += 1;
        self.loading = false;
        self.revealed = false;
        self.parse(w, cx);
    }

    pub(super) fn conceal(&mut self) {
        self.revealed = false;
        self.show_stale = false;
        self.mounted = false;
        if !self.touched_fields {
            // The document and parsed values remain ready for the next visit;
            // a never-edited field doesn't need to retain an input or menu.
            self.widgets = HashMap::new();
        }
    }
    pub(super) fn new(
        b: Binding,
        owner: WeakEntity<Workspace>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = cx.new(|cx| InputState::new(w, cx).default_value("server.properties"));
        let raw = cx.new(|cx| TextareaState::new(w, cx).rows(16));
        let subs = Self::subscriptions(&path, &raw, w, cx);
        Self {
            b,
            owner,
            path,
            raw,
            doc: None,
            drafts: HashMap::new(),
            show_stale: false,
            rows: vec![],
            widgets: HashMap::new(),
            invalid: HashMap::new(),
            parse_error: None,
            skipped: false,
            secret: false,
            revealed: false,
            mounted: false,
            touched_fields: false,
            read_seq: 0,
            loading: false,
            writing: false,
            notice: None,
            _subs: subs,
        }
    }
    pub(in crate::server) fn enter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.mounted = true;
        if self.doc.is_none() && !self.loading {
            self.load(w, cx);
        } else if self.doc.is_some() && self.widgets.is_empty() && !self.rows.is_empty() {
            self.sync_widgets(w, cx);
            cx.notify();
        }
    }
    fn remember(&mut self) {
        if let Some(d) = &self.doc {
            let key = (d.target.clone(), d.base.clone());
            if d.text != d.original {
                self.drafts.insert(key, d.text.clone());
            } else {
                self.drafts.remove(&key);
            }
        }
    }
    fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        let target = self.path.read(cx).value().trim().to_owned();
        if target.is_empty() {
            return;
        }
        self.remember();
        self.read_seq += 1;
        let seq = self.read_seq;
        self.loading = true;
        self.notice = None;
        self.doc = None;
        self.revealed = false;
        self.invalid.clear();
        let b = self.b.clone();
        let handle = w.window_handle();
        cx.spawn(async move |v, cx| {
            let result = b.get::<File>("config", json!({"target":target})).await;
            let _ = handle.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    if s.read_seq != seq {
                        return;
                    }
                    s.loading = false;
                    match result {
                        Ok(f) => {
                            let text = s
                                .drafts
                                .get(&(target.clone(), f.baseline.clone()))
                                .cloned()
                                .unwrap_or_else(|| f.text.clone());
                            if s.drafts
                                .keys()
                                .any(|(p, base)| p == &target && base != &f.baseline)
                            {
                                s.notice = Some(Ok(
                                    "磁盘基线已变化。旧草稿仍在，未自动覆盖当前文件。".into(),
                                ));
                            }
                            s.secret = document::sensitive(&text);
                            s.revealed = false;
                            s.show_stale = false;
                            s.raw.update(cx, |i, cx| {
                                i.set_value(document::normalized(&text), w, cx)
                            });
                            s.doc = Some(Doc {
                                format: Format::for_path(&target),
                                target,
                                base: f.baseline,
                                original: f.text,
                                text,
                            });
                            s.parse(w, cx)
                        }
                        Err(e) => s.notice = Some(Err(format!("未能读取：{e}"))),
                    }
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }
    fn parse(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.doc else { return };
        let secret = document::sensitive(&d.text);
        if secret && !self.secret {
            self.revealed = true;
        }
        self.secret = secret;
        match document::fields(&d.text, d.format) {
            Err(e) => {
                self.parse_error = Some(e);
                self.rows.clear();
                self.widgets.clear()
            }
            Ok(f) => {
                self.parse_error = None;
                self.skipped = f.skipped;
                self.rows = f.rows;
                if self.mounted || self.touched_fields {
                    self.sync_widgets(w, cx);
                }
            }
        }
        cx.notify()
    }
    fn sync_widgets(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(format) = self.doc.as_ref().map(|doc| doc.format) else {
            return;
        };
        let mut present = HashSet::new();
        for field in &self.rows {
            let key = field.key.clone();
            present.insert(key.clone());
            let choices: &[&str] = if format == Format::Properties {
                match field.label.as_str() {
                    "difficulty" => &["peaceful", "easy", "normal", "hard"],
                    "gamemode" => &["survival", "creative", "adventure", "spectator"],
                    _ => &[],
                }
            } else {
                &[]
            };
            let select = choices.contains(&field.value.as_str());
            let flag = field.kind == Kind::Bool;
            let ok = matches!(
                (self.widgets.get(&key), select, flag),
                (Some(Widget::Select { .. }), true, _)
                    | (Some(Widget::Flag), false, true)
                    | (Some(Widget::Text { .. }), false, false)
            );
            if !ok {
                let widget = if select {
                    let input = picker::new(w, cx);
                    let k = key.clone();
                    let sub =
                        cx.subscribe_in(&input, w, move |s, _, Confirm(value): &Confirm, w, cx| {
                            s.edit(&k, value, w, cx)
                        });
                    Widget::Select { input, _sub: sub }
                } else if flag {
                    Widget::Flag
                } else {
                    let secret = document::sensitive(&field.label);
                    let input = cx.new(|cx| {
                        InputState::new(w, cx)
                            .masked(secret)
                            .default_value(field.value.clone())
                    });
                    let k = key.clone();
                    let sub = cx.subscribe_in(&input, w, move |s, i, e: &InputEvent, w, cx| {
                        if matches!(e, InputEvent::Change) {
                            let value = i.read(cx).value().to_string();
                            s.edit(&k, &value, w, cx)
                        }
                    });
                    Widget::Text { input, _sub: sub }
                };
                self.widgets.insert(key.clone(), widget);
            }
            match self.widgets.get(&key) {
                Some(Widget::Select { input: p, .. }) => picker::sync(
                    p,
                    choices.iter().map(|v| Choice::new(*v, *v, "")).collect(),
                    Some(&field.value),
                    w,
                    cx,
                ),
                Some(Widget::Text { input: i, .. })
                    if !self.invalid.contains_key(&key)
                        && i.read(cx).value().as_ref() != field.value =>
                {
                    i.update(cx, |i, cx| i.set_value(field.value.clone(), w, cx))
                }
                _ => {}
            }
        }
        self.widgets.retain(|k, _| present.contains(k));
        self.invalid.retain(|k, _| present.contains(k));
    }
    fn edit(&mut self, key: &str, value: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        let Some(f) = self.rows.iter().find(|r| r.key == key) else {
            return;
        };
        let Some(d) = self.doc.as_mut() else { return };
        self.touched_fields = true;
        match document::replace(&d.text, d.format, f, value) {
            Ok(text) => {
                self.invalid.remove(key);
                if d.text != text {
                    d.text = text;
                    self.raw.update(cx, |i, cx| {
                        i.set_value(document::normalized(&d.text), w, cx)
                    });
                    self.notice = None;
                    self.parse(w, cx)
                }
            }
            Err(e) => {
                self.invalid.insert(key.into(), e);
            }
        }
        cx.notify()
    }
    fn stage(&mut self, cx: &mut Context<Self>) {
        if self.writing || self.parse_error.is_some() || !self.invalid.is_empty() {
            return;
        }
        let Some(d) = &self.doc else { return };
        if d.text == d.original {
            return;
        }
        self.writing = true;
        self.notice = None;
        let args = json!({"target":d.target,"baseline":d.base,"text":d.text});
        let b = self.b.clone();
        cx.spawn(async move |v, cx| {
            let r = b.get::<Value>("stageConfig", args).await;
            let _ = v.update(cx, |s, cx| {
                s.writing = false;
                s.notice = Some(r.map(|_| "配置已存入这台服的维护草稿，尚未写入服务端。".into()));
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = group(cx)
            .child(title("配置文档"))
            .child(quiet(
                "这里编辑的是维护草稿。只有确认执行维护时才写入服务端。",
                cx,
            ))
            .child(
                row()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.path)
                                .aria_label("配置相对路径")
                                .disabled(self.writing),
                        ),
                    )
                    .child(
                        Button::new("read-config")
                            .outline()
                            .label("读取配置")
                            .disabled(self.loading || self.writing)
                            .on_click(cx.listener(|s, _, w, cx| s.load(w, cx))),
                    ),
            )
            .child(message(&self.notice, cx));
        if self.loading {
            return body.child(quiet("正在读取配置…", cx));
        }
        let Some(d) = &self.doc else { return body };
        let mut form = div()
            .id("visual-fields")
            .max_h(px(372.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2();
        for f in &self.rows {
            let key = f.key.clone();
            let mut item = div().min_w_0().child(quiet(f.label.clone(), cx));
            item = match self.widgets.get(&key) {
                Some(Widget::Flag) => div().child(
                    Checkbox::new(SharedString::from(format!("flag-{key}")))
                        .label(f.label.clone())
                        .checked(f.value == "true")
                        .disabled(self.writing)
                        .on_click(cx.listener(move |s, checked, w, cx| {
                            s.edit(&key, if *checked { "true" } else { "false" }, w, cx)
                        })),
                ),
                Some(Widget::Text { input: i, .. }) => item.child(
                    Input::new(i)
                        .aria_label(f.label.clone())
                        .disabled(self.writing),
                ),
                Some(Widget::Select { input: p, .. }) => item.child(
                    div().h(px(34.)).child(
                        Field::new(p)
                            .accessibility_label(f.label.clone())
                            .disabled(self.writing),
                    ),
                ),
                None => item,
            };
            form = form.child(item)
        }
        if self.rows.is_empty() {
            form = form.child(quiet("当前没有可显示的字段。", cx))
        }
        if self.skipped {
            form = form.child(quiet("复杂结构保留在原文中。", cx))
        }
        let left = div()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap_2()
            .child(title("可视化表单"))
            .child(form);
        let target = d.target.clone();
        let mut right = div()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap_2()
            .child(title(format!("源码 · {target}")));
        if self.secret {
            right = right.child(
                row().child(
                    Button::new("reveal-config")
                        .outline()
                        .label(if self.revealed {
                            "收起原文"
                        } else {
                            "显示含私密字段的原文"
                        })
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.revealed = !s.revealed;
                            cx.notify()
                        })),
                ),
            )
        }
        if !self.secret || self.revealed {
            right = right.child(
                Textarea::new(&self.raw)
                    .aria_label(target)
                    .disabled(self.writing)
                    .h(px(330.)),
            );
        }
        body = body
            .child(
                row()
                    .child(
                        Button::new("stage-config")
                            .primary()
                            .label("保存到维护草稿")
                            .disabled(
                                self.writing
                                    || d.text == d.original
                                    || self.parse_error.is_some()
                                    || !self.invalid.is_empty(),
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.stage(cx))),
                    )
                    .child(
                        Button::new("open-changes")
                            .ghost()
                            .label("查看待执行改动")
                            .on_click(cx.listener(|s, _, _, cx| route(&s.owner, Tab::Changes, cx))),
                    ),
            )
            .children(
                self.parse_error
                    .clone()
                    .or_else(|| self.invalid.values().next().cloned())
                    .map(|e| div().text_color(cx.theme().danger).child(e)),
            )
            .child(
                div()
                    .flex()
                    .when(w.viewport_size().width < px(1060.), |d| d.flex_col())
                    .gap_5()
                    .child(left)
                    .child(right),
            );
        let old: Vec<_> = self
            .drafts
            .iter()
            .filter(|((p, base), _)| p == &d.target && base != &d.base)
            .collect();
        if !old.is_empty() {
            body = body.child(
                row().child(
                    Button::new("old-drafts")
                        .outline()
                        .label(if self.show_stale {
                            "收起旧草稿"
                        } else {
                            "仅在本机查看旧草稿原文…"
                        })
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.show_stale = !s.show_stale;
                            cx.notify()
                        })),
                ),
            );
            if self.show_stale {
                for ((_, hash), text) in old {
                    body = body
                        .child(quiet(format!("未应用的基线 {hash}"), cx))
                        .child(div().text_sm().font_family("Consolas").child(text.clone()));
                }
            }
        }
        body
    }
}
