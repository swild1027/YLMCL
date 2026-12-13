use super::{Read, path_text, policy_text};
use crate::picker::{self, Choice, Confirm, Field, Picker};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{path::PathBuf, sync::Arc};
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::{GetVersionSettingsRequest, JavaSelection};
pub(crate) struct Saved(pub JavaSelection);
impl EventEmitter<Saved> for Policy {}
pub(crate) struct Policy {
    service: Arc<AppService>,
    rt: Handle,
    id: String,
    w: AnyWindowHandle,
    baseline: Read<JavaSelection>,
    inherited: Option<JavaSelection>,
    mode: Picker,
    kind: String,
    min: Entity<InputState>,
    max: Entity<InputState>,
    path: Entity<InputState>,
    busy: bool,
    notice: Option<String>,
    error: Option<String>,
    _subs: Vec<Subscription>,
}
fn kind(j: &JavaSelection) -> &'static str {
    match j {
        JavaSelection::Auto => "auto",
        JavaSelection::GameDefault => "game",
        JavaSelection::Bundled => "bundled",
        JavaSelection::Range { .. } => "range",
        JavaSelection::Path { .. } => "path",
    }
}
impl Policy {
    pub(crate) fn rebind(&mut self, w: &Window) {
        self.w = w.window_handle()
    }
    pub fn new(
        service: Arc<AppService>,
        rt: Handle,
        id: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mode = picker::new(w, cx);
        let min = cx.new(|cx| InputState::new(w, cx).default_value("17"));
        let max = cx.new(|cx| InputState::new(w, cx).default_value("21"));
        let path =
            cx.new(|cx| InputState::new(w, cx).placeholder("选择或输入 Java 可执行文件的完整路径"));
        let mut subs = vec![cx.subscribe(&mode, |s, _, Confirm(k): &Confirm, cx| {
            s.kind = k.clone();
            s.error = None;
            s.notice = None;
            cx.notify()
        })];
        for i in [&min, &max, &path] {
            subs.push(cx.subscribe(i, |s, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    s.notice = None;
                    cx.notify()
                }
            }))
        }
        let mut s = Self {
            service,
            rt,
            id,
            w: w.window_handle(),
            baseline: Read::Loading,
            inherited: None,
            mode,
            kind: "auto".into(),
            min,
            max,
            path,
            busy: false,
            notice: None,
            error: None,
            _subs: subs,
        };
        s.load(cx);
        s
    }
    fn apply(&mut self, j: &JavaSelection, w: &mut Window, cx: &mut Context<Self>) {
        self.kind = kind(j).into();
        let (min, max) = match j {
            JavaSelection::Range { min, max } => (*min, *max),
            _ => (17, 21),
        };
        self.min
            .update(cx, |i, cx| i.set_value(min.to_string(), w, cx));
        self.max
            .update(cx, |i, cx| i.set_value(max.to_string(), w, cx));
        self.path.update(cx, |i, cx| {
            i.set_value(j.path().map(path_text).unwrap_or_default(), w, cx)
        });
        self.sync(w, cx)
    }
    fn sync(&mut self, w: &mut Window, cx: &mut App) {
        let inherited = self
            .inherited
            .as_ref()
            .map(policy_text)
            .unwrap_or_else(|| "默认值未读取".into());
        picker::sync(
            &self.mode,
            vec![
                Choice::new("auto", "跟随启动器", inherited),
                Choice::new("game", "仅此实例自动匹配", "按此实例的游戏版本选择"),
                Choice::new("range", "限定 Java 主版本范围", ""),
                Choice::new("bundled", "使用版本文件夹里的 Java", ""),
                Choice::new("path", "使用指定的可执行文件", ""),
            ],
            Some(&self.kind),
            w,
            cx,
        )
    }
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let id = self.id.clone();
        let svc = self.service.clone();
        let w = self.w;
        let t = self.rt.spawn_blocking(move || {
            let current = svc
                .version_settings(&GetVersionSettingsRequest { instance_id: id })?
                .settings
                .java;
            let defaults = svc.launch_defaults().map(|x| x.java);
            Ok::<_, ylmcl_contract::CommandError>((current, defaults))
        });
        cx.spawn(async move |v, cx| {
            let r = t
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = w.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    s.busy = false;
                    match r {
                        Ok((j, defaults)) => {
                            match defaults {
                                Ok(j) => s.inherited = Some(j),
                                Err(e) => {
                                    s.inherited = None;
                                    s.error = Some(e.message)
                                }
                            }
                            s.apply(&j, w, cx);
                            s.baseline = Read::Ready(j)
                        }
                        Err(e) => s.baseline = Read::Failed(e),
                    }
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }
    fn draft(&self, cx: &App) -> Result<JavaSelection, String> {
        Ok(match self.kind.as_str() {
            "auto" => JavaSelection::Auto,
            "game" => JavaSelection::GameDefault,
            "bundled" => JavaSelection::Bundled,
            "range" => {
                let parse = |i: &Entity<InputState>| {
                    i.read(cx)
                        .value()
                        .trim()
                        .parse::<i32>()
                        .ok()
                        .filter(|n| (1..=255).contains(n))
                        .ok_or_else(|| "请输入 1–255 的 Java 主版本。".to_owned())
                };
                let min = parse(&self.min)?;
                let max = parse(&self.max)?;
                if max < min {
                    return Err("最高主版本不能小于最低主版本。".into());
                }
                JavaSelection::Range { min, max }
            }
            "path" => {
                let path = PathBuf::from(self.path.read(cx).value().trim());
                if !path.is_absolute() {
                    return Err("请输入 Java 可执行文件的完整路径。".into());
                }
                JavaSelection::Path { path }
            }
            _ => return Err("未知 Java 规则。".into()),
        })
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Read::Ready(base) = &self.baseline else {
            return;
        };
        let expected = base.clone();
        let draft = match self.draft(cx) {
            Ok(d) => d,
            Err(e) => {
                self.error = Some(e);
                cx.notify();
                return;
            }
        };
        let id = self.id.clone();
        let svc = self.service.clone();
        self.busy = true;
        self.error = None;
        let t = self
            .rt
            .spawn_blocking(move || svc.save_instance_java_policy(&id, expected, draft));
        cx.spawn(async move |v, cx| {
            let r = t
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(saved) => {
                        cx.emit(Saved(saved.clone()));
                        s.baseline = Read::Ready(saved);
                        s.notice = Some("已保存此实例的 Java 规则。".into())
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn choose(&mut self, cx: &mut Context<Self>) {
        let w = self.w;
        self.busy = true;
        let p = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 Java 可执行文件".into()),
        });
        cx.spawn(async move |v, cx| {
            let r = p
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = w.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    s.busy = false;
                    match r {
                        Ok(Some(ps)) => {
                            if let Some(p) = ps.first() {
                                s.path.update(cx, |i, cx| i.set_value(path_text(p), w, cx))
                            }
                        }
                        Ok(None) => {}
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Policy {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = matches!(&self.baseline, Read::Ready(_));
        let heading = div()
            .flex()
            .gap_3()
            .items_center()
            .child(
                Icon::from(IconName::Cpu)
                    .size(px(17.))
                    .text_color(cx.theme().primary),
            )
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("游戏 Java"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(if self.kind == "auto" {
                        "跟随启动器"
                    } else {
                        "仅此实例"
                    }),
            );
        let mut d = crate::settings::section(cx).p_4().child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_3()
                .child(heading)
                .when(ready, |d| {
                    d.child(
                        div().w(rems(16.)).max_w_full().h(px(36.)).child(
                            Field::new(&self.mode)
                                .accessibility_label("Java 选择方式")
                                .disabled(self.busy),
                        ),
                    )
                }),
        );
        match &self.baseline {
            Read::Loading => return d.child("正在读取版本设置…"),
            Read::Failed(e) => {
                return d.child(e.clone()).child(
                    Button::new("policy-reread")
                        .outline()
                        .label("重新读取")
                        .on_click(cx.listener(|s, _, _, cx| s.load(cx))),
                );
            }
            Read::Ready(_) => {}
        }
        match self.kind.as_str() {
            "range" => {
                d = d.child(div().max_w(rems(26.)).flex().gap_3().children(
                    [(&self.min, "最低主版本"), (&self.max, "最高主版本")].map(|(i, l)| {
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_sm().child(l))
                            .child(Input::new(i).aria_label(l).disabled(self.busy))
                    }),
                ))
            }
            "path" => {
                d = d.child(
                    div()
                        .max_w(rems(46.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div().min_w_0().flex_1().child(
                                Input::new(&self.path)
                                    .aria_label("Java 可执行文件")
                                    .disabled(self.busy),
                            ),
                        )
                        .child(
                            Button::new("choose-policy-java")
                                .outline()
                                .flex_shrink_0()
                                .label("选择文件")
                                .disabled(self.busy)
                                .on_click(cx.listener(|s, _, _, cx| s.choose(cx))),
                        ),
                )
            }
            _ => {}
        }
        let dirty =
            matches!(&self.baseline,Read::Ready(base) if self.draft(cx).as_ref().ok()!=Some(base));
        d.children(self.error.clone().map(|e| {
            div().text_color(cx.theme().danger).child(e).child(
                Button::new("reload-policy")
                    .ghost()
                    .label("重新读取")
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, _, cx| s.load(cx))),
            )
        }))
        .children(self.notice.clone())
        .when(dirty || self.kind != "auto", |d| {
            d.child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .when(self.kind != "auto", |bar| {
                        bar.child(
                            Button::new("inherit-java")
                                .ghost()
                                .disabled(self.busy)
                                .label("恢复跟随启动器")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.kind = "auto".into();
                                    s.sync(w, cx);
                                    picker::focus(&s.mode, w, cx);
                                    cx.notify()
                                })),
                        )
                        .child(div().flex_1())
                    })
                    .when(dirty, |bar| {
                        bar.child(
                            Button::new("discard-java")
                                .ghost()
                                .label("放弃更改")
                                .disabled(self.busy || !dirty)
                                .on_click(cx.listener(|s, _, w, cx| {
                                    if let Read::Ready(j) = &s.baseline {
                                        s.apply(&j.clone(), w, cx);
                                        s.error = None;
                                        picker::focus(&s.mode, w, cx);
                                        cx.notify()
                                    }
                                })),
                        )
                        .child(
                            Button::new("save-java")
                                .primary()
                                .label("保存启动选项")
                                .disabled(self.busy || !dirty)
                                .on_click(cx.listener(|s, _, w, cx| {
                                    picker::focus(&s.mode, w, cx);
                                    s.save(cx);
                                })),
                        )
                    }),
            )
        })
    }
}
