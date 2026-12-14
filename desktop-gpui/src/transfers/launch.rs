//! A task receipt identifies an instance, not the current homepage selection.
use crate::{Desktop, preferences::Preferences, server::JoinTarget};
use gpui_kit::{
    component::{
        ActiveTheme, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogEntrance,
    },
    prelude::FluentBuilder as _,
    *,
};
use ylmcl_contract::InstanceSummary;

enum Start {
    Checking,
    Watching,
    Refused(String),
}
struct LaunchPanel {
    desktop: WeakEntity<Desktop>,
    id: String,
    target: Option<JoinTarget>,
    instance: Option<InstanceSummary>,
    state: Start,
    closed: bool,
    _status: Subscription,
}
impl Desktop {
    pub(crate) fn launch_from_task(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        self.open_launch_panel(id, None, w, cx);
    }

    pub(crate) fn launch_from_server(
        &mut self,
        id: String,
        target: JoinTarget,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_launch_panel(id, Some(target), w, cx);
    }

    fn open_launch_panel(
        &mut self,
        id: String,
        target: Option<JoinTarget>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        let desktop = cx.entity();
        let join = target.is_some();
        let view = cx.new(|cx| LaunchPanel {
            desktop: desktop.downgrade(),
            id: id.clone(),
            target: target.clone(),
            instance: None,
            state: Start::Checking,
            closed: false,
            _status: cx.observe(&desktop, |_, _, cx| cx.notify()),
        });
        let service = self.service.clone();
        let job = self.runtime.spawn_blocking(move || {
            let instance = service.instance(&id)?;
            let account = if join {
                service.accounts()?.selected_account_id
            } else {
                None
            };
            Ok::<_, ylmcl_contract::CommandError>((instance, account))
        });
        let handle = w.window_handle();
        view.update(cx, |_, cx| {
            cx.spawn(async move |panel, cx| {
                let result = job
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r.map_err(|e| e.message));
                let _ = handle.update(cx, |_, w, cx| {
                    panel.update(cx, |s, cx| {
                        if s.closed {
                            return;
                        }
                        match result {
                            Err(e) => {
                                let what = if s.target.is_some() {
                                    "关联的客户端或启动身份"
                                } else {
                                    "任务关联的实例"
                                };
                                s.state = Start::Refused(format!("无法读取{what}：{e}"))
                            }
                            Ok((instance, account)) => {
                                s.state = if !instance.installed {
                                    Start::Refused(
                                        "这个实例的安装已不可用。可在管理实例中查看或校验。".into(),
                                    )
                                } else if let Ok(status) = s.desktop.update(cx, |d, cx| {
                                    if s.target.is_none()
                                        && d.last_launch.as_deref() == Some(s.id.as_str())
                                        && d.launching
                                    {
                                        return Start::Watching;
                                    }
                                    if d.launching || d.player_busy {
                                        return Start::Refused(
                                            "启动器正在处理另一项操作。请稍后再试。".into(),
                                        );
                                    }
                                    let policy = cx.global::<Preferences>().launch_window;
                                    if let Some(target) = s.target.clone() {
                                        d.dispatch_prepared_launch(
                                            s.id.clone(),
                                            policy,
                                            account.clone(),
                                            Some(target),
                                            w,
                                        );
                                    } else {
                                        d.launch(s.id.clone(), policy, w);
                                    }
                                    cx.notify();
                                    if d.launching {
                                        Start::Watching
                                    } else {
                                        Start::Refused(d.player_note.clone())
                                    }
                                }) {
                                    status
                                } else {
                                    Start::Refused("启动窗口已关闭。".into())
                                };
                                s.instance = Some(instance);
                            }
                        }
                        cx.notify()
                    })
                });
            })
            .detach()
        });
        w.open_dialog(cx, move |d, _, _| {
            let close = view.clone();
            d.centered()
                .entrance(DialogEntrance::FadeSlide)
                .w(px(540.))
                .title(if join {
                    "启动本机客户端"
                } else {
                    "从下载任务启动游戏"
                })
                .child(view.clone())
                .on_close(move |_, _, cx| close.update(cx, |s, _| s.closed = true))
        });
    }
}
impl Render for LaunchPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desktop = self.desktop.upgrade().map(|d| d.read(cx));
        let launch = desktop.filter(|d| d.last_launch.as_deref() == Some(self.id.as_str()));
        let status = match &self.state {
            Start::Checking if self.target.is_some() => "正在核对关联的实例与启动身份。",
            Start::Checking => "正在核对任务关联的实例。",
            Start::Watching => launch.map_or("此启动记录已不在当前窗口。", |d| {
                d.launch_message.as_str()
            }),
            Start::Refused(e) => e,
        };
        let missing = matches!(self.state, Start::Watching)
            && launch
                .and_then(|d| d.missing_java.as_ref())
                .is_some_and(|m| m.intent.instance == self.id);
        let t = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(self.instance.as_ref().map(|r| {
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_lg()
                    .child(r.name.clone())
            }))
            .children(self.target.as_ref().map(|target| {
                div()
                    .text_sm()
                    .text_color(t.muted_foreground)
                    .child(format!(
                        "连接「{}」 · 127.0.0.1:{} · 仅本次",
                        target.caption, target.port
                    ))
            }))
            .child(
                div()
                    .id("task-launch-state")
                    .role(Role::Status)
                    .aria_label(status.to_owned())
                    .text_color(if matches!(self.state, Start::Refused(_)) {
                        t.danger
                    } else {
                        t.foreground
                    })
                    .child(status.to_owned()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("close-task-launch")
                            .ghost()
                            .label("关闭状态")
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.closed = true;
                                w.close_dialog(cx)
                            })),
                    )
                    .child(
                        Button::new("task-launch-diagnostics")
                            .outline()
                            .label("查看运行诊断")
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.closed = true;
                                let id = s.id.clone();
                                w.close_dialog(cx);
                                let _ = s
                                    .desktop
                                    .update(cx, |d, cx| d.open_launch_diagnostics(Some(id), w, cx));
                            })),
                    )
                    .when(missing, |d| {
                        d.child(
                            Button::new("task-launch-java")
                                .primary()
                                .label("准备 Java")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.closed = true;
                                    let id = s.id.clone();
                                    let owner = s.desktop.clone();
                                    w.close_dialog(cx);
                                    w.defer(cx, move |w, cx| {
                                        let _ = owner.update(cx, |d, cx| {
                                            if d.missing_java
                                                .as_ref()
                                                .is_some_and(|m| m.intent.instance == id)
                                            {
                                                d.show_java_problem(w, cx);
                                            }
                                        });
                                    });
                                })),
                        )
                    }),
            )
    }
}
