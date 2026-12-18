//! A missing runtime is a continuation of a particular click, not a new
//! launch of whatever happens to be selected when the download finishes.
#[cfg(all(test, windows, feature = "headless-ui"))]
mod tests;
use crate::{
    Desktop, Page,
    picker::{self, Choice, Confirm, Field},
    preferences::LaunchWindow,
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
    },
    *,
};
use std::path::PathBuf;
use ylmcl_contract::{InstanceJavaStatus, JavaRuntime};
#[derive(Clone, Default, Debug, PartialEq)]
pub(crate) struct Once {
    pub java: Option<PathBuf>,
    pub memory: Option<i32>,
}
#[derive(Clone)]
pub(super) struct Intent {
    pub once: Once,
    pub instance: String,
    pub account: Option<String>,
    pub attempt: String,
    pub policy: LaunchWindow,
    pub size: (u32, u32),
    pub join: Option<crate::server::JoinTarget>,
    pub resume_missing_java: bool,
}
#[derive(Clone)]
pub(super) enum Mode {
    Check,
    Download,
    Force(PathBuf),
}
#[derive(Clone)]
pub(super) struct Missing {
    pub intent: Intent,
    pub may_resume_attempt: bool,
    pub message: String,
    pub status: Option<InstanceJavaStatus>,
    pub runtimes: Vec<JavaRuntime>,
}
pub(super) enum Finish {
    Ended(String),
    Problem(Box<crate::launch_feedback::Problem>),
    Quit,
    Missing(Box<Missing>),
}
impl Desktop {
    pub(super) fn show_java_problem(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if w.has_active_dialog(cx) {
            return;
        }
        let Some(m) = self.missing_java.clone() else {
            return;
        };
        if self.page == Page::Operator && m.intent.join.is_none() {
            return;
        }
        let owner = cx.weak_entity();
        let panel = cx.new(|cx| {
            let picker = picker::new(w, cx);
            picker::sync(
                &picker,
                m.runtimes
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        Choice::new(
                            i.to_string(),
                            format!("Java {}", r.version.as_deref().unwrap_or("未知版本")),
                            crate::java::path_text(&r.path),
                        )
                    })
                    .collect(),
                None,
                w,
                cx,
            );
            let sub = cx.subscribe(&picker, |s: &mut Prompt, _, Confirm(key): &Confirm, cx| {
                s.chosen = key.parse().ok();
                cx.notify()
            });
            Prompt {
                m,
                owner,
                picker,
                chosen: None,
                _sub: sub,
            }
        });
        w.open_dialog(cx, move |d, _, _| {
            d.centered()
                .w(px(580.))
                .title("需要准备 Java")
                .child(panel.clone())
        });
    }
    pub(super) fn accept_missing(&mut self, m: Missing, cx: &mut Context<Self>) {
        self.launching = false;
        self.refresh_launch_controls(cx);
        self.launch_message = m.message.clone();
        let id = m.intent.instance.clone();
        self.missing_java = Some(m);
        if let Some(diagnostics) = &self.diagnostics {
            diagnostics.update(cx, |d, cx| {
                if d.has_target(&id) {
                    d.refresh(cx);
                }
            });
        }
        let v = cx.weak_entity();
        let w = self.window;
        cx.defer(move |cx| {
            let _ = w.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    let current = matches!(s.page, Page::Library | Page::Manage) || s.page == Page::Player
                        && s.shelf
                            .as_ref()
                            .and_then(|p| p.current())
                            .is_some_and(|r| r.instance.id == id)
                        || s.page == Page::Diagnostics
                            && s.diagnostics
                                .as_ref()
                                .is_some_and(|d| d.read(cx).has_target(&id));
                    if current {
                        s.show_java_problem(w, cx)
                    }
                    cx.notify()
                })
            });
        });
        cx.notify()
    }
    pub(super) fn start_intent(&mut self, intent: Intent, mode: Mode) {
        self.launch_feedback.stage = None;
        self.launch_feedback.waiting_secs = 0;
        self.missing_java = None;
        self.last_attempt = Some(intent.attempt.clone());
        self.last_launch = Some(intent.instance.clone());
        self.home_selection.launch_started();
        self.launching = true;
        self.launch_message = "正在准备启动…".into();
        let svc = self.service.clone();
        let data = self.data.clone();
        let send = self.send.clone();
        self.runtime.spawn(async move {
            let instance = intent.instance.clone();
            let e = match crate::run_game(svc, data, intent, mode, &send).await {
                Ok(Finish::Ended(text)) => crate::Event::GameDone(Ok(text)),
                Ok(Finish::Quit) => crate::Event::ExitAfterLaunch,
                Ok(Finish::Missing(m)) => crate::Event::MissingJava(m),
                Ok(Finish::Problem(problem)) => crate::Event::GameDone(Err(problem)),
                Err(e) => crate::Event::GameDone(Err(Box::new(crate::launch_feedback::Problem::startup(instance, e)))),
            };
            let _ = send.send(e);
        });
    }
}
struct Prompt {
    m: Missing,
    owner: WeakEntity<Desktop>,
    picker: picker::Picker,
    chosen: Option<usize>,
    _sub: Subscription,
}
impl Prompt {
    fn resume(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        let prior = self.m.intent.attempt.clone();
        let mut intent = self.m.intent.clone();
        intent.once.java = None;
        intent.resume_missing_java = self.m.may_resume_attempt;
        if !intent.resume_missing_java {
            // The previous continuation has its own failed receipt. Keep it
            // and let this explicit retry create a fresh record for the same
            // instance, account and (if present) server generation.
            intent.attempt = uuid::Uuid::new_v4().to_string();
        }
        let owner = self.owner.clone();
        w.close_dialog(cx);
        cx.defer(move |cx| {
            let _ = owner.update(cx, |d, cx| {
                if !d.launching
                    && d.missing_java
                        .as_ref()
                        .is_some_and(|p| p.intent.attempt == prior)
                {
                    d.launch_message = "正在准备 Java 并启动游戏…".into();
                    if intent.attempt != prior
                        && let Some(panel) = &d.diagnostics
                    {
                        panel.update(cx, |s, cx| {
                            s.continue_attempt(&intent.instance, &prior, intent.attempt.clone(), cx)
                        });
                    }
                    d.start_intent(intent, mode);
                    cx.notify()
                }
            });
        })
    }
}
impl Render for Prompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.m;
        let status = m.status.as_ref();
        let major = status.and_then(|s| s.recommended_major);
        let muted = cx.theme().muted_foreground;
        let target = self.owner.upgrade().and_then(|d| {
            d.read(cx)
                .shelf
                .as_ref()?
                .rows
                .iter()
                .find(|r| r.instance.id == m.intent.instance)
                .cloned()
        });
        let mut body = crate::ui::column()
            .children(target.map(|row| {
                crate::ui::row()
                    .gap_3()
                    .child(
                        img(row.art.clone())
                            .size(px(50.))
                            .object_fit(ObjectFit::Contain)
                            .flex_shrink_0(),
                    )
                    .child(
                        crate::ui::column()
                            .gap_1()
                            .child(crate::ui::section(row.display_name()).truncate())
                            .child(crate::ui::note(crate::player::subtitle(&row.instance), cx)),
                    )
            }))
            .child(m.message.clone());
        if let Some(s) = status {
            let version = major
                .map(|m| format!("Java {m}"))
                .unwrap_or_else(|| "未能确定".into());
            body = body
                .child(format!("游戏需要　{version}"))
                .children(s.configured_path.as_ref().map(|p| {
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(format!("实例指定　{}", crate::java::path_text(p)))
                }))
                .children(s.policy_issue.clone());
        }
        if m.runtimes.is_empty() {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child("本机没有可供尝试的 Java。"),
            )
        } else {
            body = body
                .child("本次使用其他本机 Java")
                .child(
                    div().h(px(36.)).child(
                        Field::new(&self.picker)
                            .accessibility_label("本次使用其他本机 Java")
                            .placeholder("选择 Java"),
                    ),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child("仍然启动只对本次生效，不修改此实例的 Java 规则。"),
                )
        }
        body.child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("copy-java-failure")
                        .outline()
                        .label("复制启动信息")
                        .on_click(cx.listener(|s, _, w, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(crate::launch_feedback::filtered(&s.m.message)));
                            w.push_notification("已复制本次 Java 启动信息", cx);
                        })),
                )
                .child(
                    Button::new("cancel-java-launch")
                        .ghost()
                        .label("取消")
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("force-java")
                        .outline()
                        .label("仍然启动")
                        .tooltip("仅这次尝试使用所选 Java。版本不匹配时，游戏仍可能无法启动。")
                        .disabled(self.chosen.is_none())
                        .on_click(cx.listener(|s, _, w, cx| {
                            if let Some(r) = s.chosen.and_then(|i| s.m.runtimes.get(i)) {
                                s.resume(Mode::Force(r.path.clone()), w, cx)
                            }
                        })),
                )
                .child(
                    Button::new("download-launch-java")
                        .primary()
                        .label("下载并启动")
                        .tooltip("准备推荐的 Java，再继续这次启动。不会改为启动首页的其他游戏。")
                        .disabled(major.is_none())
                        .on_click(cx.listener(|s, _, w, cx| s.resume(Mode::Download, w, cx))),
                ),
        )
    }
}
