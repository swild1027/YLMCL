//! A task receipt identifies an instance, not the current homepage selection.
use crate::{Desktop, preferences::Preferences, server::JoinTarget};
use gpui_kit::base::TestSupportExt as _;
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
    Reviewed,
    Refused(String),
}
struct LaunchPanel {
    desktop: WeakEntity<Desktop>,
    id: String,
    target: Option<JoinTarget>,
    instance: Option<InstanceSummary>,
    review: Option<crate::server::ClientReview>,
    account: Option<String>,
    copied: bool,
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
        let check_only = target.as_ref().is_some_and(|t| t.check_only);
        let view = cx.new(|cx| LaunchPanel {
            desktop: desktop.downgrade(),
            id: id.clone(),
            target: target.clone(),
            instance: None,
            review: None,
            account: None,
            copied: false,
            state: Start::Checking,
            closed: false,
            _status: cx.observe(&desktop, |_, _, cx| cx.notify()),
        });
        let service = self.service.clone();
        let job = self.runtime.spawn_blocking(move || {
            let instance = if join {
                service.visible_instance(&id)?
            } else {
                service.instance(&id)?
            };
            let account = if join && !check_only {
                service.accounts()?.selected_account_id
            } else {
                None
            };
            let review = target
                .as_ref()
                .map(|t| t.review(&service, &instance))
                .transpose()
                .map_err(ylmcl_contract::CommandError::invalid_argument)?;
            Ok::<_, ylmcl_contract::CommandError>((instance, account, review))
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
                                    "这份游戏"
                                };
                                s.state = Start::Refused(format!("无法读取{what}：{e}"))
                            }
                            Ok((instance, account, review)) => {
                                let wait =
                                    check_only || review.as_ref().is_some_and(|r| r.attention);
                                if let (Some(target), Some(review)) = (&mut s.target, &review) {
                                    target.reviewed = Some(review.token.clone());
                                }
                                s.review = review;
                                s.account = account;
                                s.instance = Some(instance);
                                if wait {
                                    s.state = Start::Reviewed;
                                } else {
                                    s.start(w, cx);
                                }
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
                .title(if check_only {
                    "核对入服要求"
                } else if join {
                    "启动本机客户端"
                } else {
                    "启动游戏"
                })
                .child(view.clone())
                .on_close(move |_, _, cx| close.update(cx, |s, _| s.closed = true))
        });
    }
}
impl LaunchPanel {
    fn start(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.closed || self.target.as_ref().is_some_and(|t| t.check_only) {
            return;
        }
        self.state = if !self.instance.as_ref().is_some_and(|i| i.installed) {
            Start::Refused("这个实例的安装已不可用。可在管理实例中查看或校验。".into())
        } else if let Ok(status) = self.desktop.update(cx, |d, cx| {
            if self.target.is_none()
                && d.game_launch.game().map(String::as_str) == Some(self.id.as_str())
                && d.game_launch.active()
            {
                return Start::Watching;
            }
            if d.game_launch.active() || d.home_selection.is_reading() {
                return Start::Refused("启动器正在处理另一项操作。请稍后再试。".into());
            }
            let policy = cx.global::<Preferences>().launch_window;
            if let Some(target) = self.target.clone() {
                d.dispatch_prepared_launch(
                    self.id.clone(),
                    policy,
                    self.account.clone(),
                    Some(target),
                    w,
                );
            } else {
                d.launch(self.id.clone(), policy, w);
            }
            cx.notify();
            if d.game_launch.active() {
                Start::Watching
            } else {
                Start::Refused(d.player_note.clone())
            }
        }) {
            status
        } else {
            Start::Refused("启动窗口已关闭。".into())
        };
        cx.notify();
    }
}

impl Render for LaunchPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desktop = self.desktop.upgrade().map(|d| d.read(cx));
        let launch = desktop.filter(|d| d.game_launch.game().map(String::as_str) == Some(self.id.as_str()));
        let status = match &self.state {
            Start::Checking if self.target.is_some() => "正在核对关联的实例与启动身份。",
            Start::Reviewed if self.target.as_ref().is_some_and(|t| t.check_only) => {
                "仅核对当前实例，不会启动游戏或修改 Mod。"
            }
            Start::Reviewed => "请先查看差异。可以关闭处理，也可以仅本次继续尝试。",
            Start::Checking => "正在核对版本和启动设置。",
            Start::Watching => launch.map_or("此启动记录已不在当前窗口。", |d| {
                d.game_launch.message()
            }),
            Start::Refused(e) => e,
        };
        let missing = matches!(self.state, Start::Watching)
            && launch
                .and_then(|d| d.game_launch.missing())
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
                div().text_sm().text_color(t.muted_foreground).child({
                    let scope = if target.trial {
                        "测试副本"
                    } else {
                        "本机服"
                    };
                    if target.check_only {
                        format!("{scope} · {}", target.caption)
                    } else {
                        format!(
                            "{scope} · {} · 127.0.0.1:{} · 仅本次",
                            target.caption, target.port
                        )
                    }
                })
            }))
            .children(self.review.as_ref().map(|r| {
                let notes = r.notes.clone();
                let count = notes.len();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .id("local-review-summary")
                            .test_support()
                            .role(Role::Status)
                            .aria_label(r.summary.clone())
                            .child(r.summary.clone()),
                    )
                    .child(
                        uniform_list("local-review-lines", count, move |range, _, _| {
                            range
                                .map(|i| {
                                    div()
                                        .h(px(25.))
                                        .text_sm()
                                        .truncate()
                                        .child(notes[i].clone())
                                })
                                .collect::<Vec<_>>()
                        })
                        .w_full()
                        .h(px((count as f32 * 25.).min(150.))),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(t.muted_foreground)
                            .child("按已保存声明核对，不保证兼容或已进入世界。"),
                    )
            }))
            .child(
                div()
                    .id("task-launch-state")
                    .test_support()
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
                            .label(if matches!(self.state, Start::Reviewed) {
                                "关闭"
                            } else {
                                "关闭状态"
                            })
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.closed = true;
                                w.close_dialog(cx)
                            })),
                    )
                    .when_some(
                        self.review.as_ref().and_then(|r| r.share.as_ref()),
                        |buttons, text| {
                            let text = text.clone();
                            buttons.child(
                                Button::new("share-join-rules")
                                    .outline()
                                    .label(if self.copied {
                                        "已复制声明"
                                    } else {
                                        "复制声明给好友"
                                    })
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            text.to_string(),
                                        ));
                                        s.copied = true;
                                        cx.notify()
                                    })),
                            )
                        },
                    )
                    .when(
                        matches!(self.state, Start::Reviewed)
                            && self.target.as_ref().is_some_and(|t| !t.check_only),
                        |buttons| {
                            buttons.child(
                                Button::new("join-despite-difference")
                                    .primary()
                                    .label("仍尝试连接")
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        if matches!(s.state, Start::Reviewed) {
                                            s.start(w, cx)
                                        }
                                    })),
                            )
                        },
                    )
                    .when(!matches!(self.state, Start::Reviewed), |buttons| {
                        buttons.child(
                            Button::new("task-launch-diagnostics")
                                .outline()
                                .label("查看运行诊断")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.closed = true;
                                    let id = s.id.clone();
                                    w.close_dialog(cx);
                                    let _ = s.desktop.update(cx, |d, cx| {
                                        d.open_launch_diagnostics(Some(id), w, cx)
                                    });
                                })),
                        )
                    })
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
                                            if d.game_launch.missing()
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
