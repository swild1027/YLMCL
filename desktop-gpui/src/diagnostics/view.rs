use super::*;
use crate::{picker::Field, ui};
use gpui_kit::{
    assets::IconName as I,
    component::{
        ActiveTheme, Disableable, Icon,
        button::{Button, ButtonVariants},
        input::Textarea,
    },
    prelude::FluentBuilder as _,
};
fn small(s: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(s.into())
}
fn heading(s: &'static str) -> Div {
    div().text_lg().font_weight(FontWeight::SEMIBOLD).child(s)
}
fn action(id: &'static str, label: &'static str) -> Button {
    Button::new(id).outline().h(px(34.)).label(label)
}
impl Diagnostics {
    fn refresh_control(&self, cx: &Context<Self>) -> Button {
        action("runtime-refresh", "刷新运行状态")
            .icon(Icon::from(I::RefreshCw))
            .disabled(self.busy)
            .on_click(cx.listener(|s, _, _, cx| s.refresh(cx)))
    }
    fn instance_button(&self, cx: &Context<Self>) -> Button {
        action("diagnostic-library", "打开游戏库").on_click(cx.listener(|s, _, _, cx| {
            crate::navigation::after_event(
                s.owner.clone(),
                s.w,
                Page::Diagnostics,
                cx,
                |d, w, cx| d.open_library(w, cx),
            );
        }))
    }
    fn launch_button(&self, row: &Row, cx: &Context<Self>) -> Button {
        let id = row.instance.id.clone();
        let installed = row.instance.installed;
        let owner = self.owner.upgrade();
        let desktop = owner.as_ref().map(|v| v.read(cx));
        let working = desktop.is_none_or(|d| d.game_launch.active() || d.home_selection.is_reading() || d.starting_install);
        let task = desktop.and_then(|d| d.badge.installation(&id));
        let starting = desktop.is_some_and(|d| d.game_launch.active() && d.game_launch.game() == Some(&id));
        let running = self.model.as_ref().is_some_and(|m| {
            m.sessions
                .sessions
                .iter()
                .any(|s| session_activity(s) == Activity::Running)
        });
        let unconfirmed = self.session_error.is_some()
            || self.model.as_ref().is_none_or(|m| {
                !m.sessions.issues.is_empty()
                    || m.sessions
                        .sessions
                        .iter()
                        .any(|s| session_activity(s) == Activity::Unknown)
            });
        let failed = self.selected().is_some_and(|r| {
            r.error.is_some()
                || self.model.as_ref().is_some_and(|m| {
                    m.sessions.sessions.iter().any(|s| {
                        Some(&s.session_id) == r.session_id.as_ref()
                            && s.exit_code.is_some_and(|c| c != 0)
                    })
                })
        });
        let repaired = self.selected().is_some_and(|r| self.repair_is_saved(r));
        Button::new("diagnostics-launch")
            .outline()
            .when(repaired, |b| b.primary())
            .icon(Icon::from(if installed && task.is_none() {
                I::Play
            } else {
                I::Download
            }))
            .label(if running {
                "游戏正在运行"
            } else if starting {
                "正在准备启动…"
            } else if unconfirmed {
                "进程状态未确认"
            } else if let Some((_, label)) = &task {
                *label
            } else if !installed {
                "安装游戏"
            } else if failed {
                "重试此实例"
            } else {
                "启动游戏"
            })
            .disabled(working || running || unconfirmed || self.busy)
            .on_click(cx.listener(move |s, _, _, cx| {
                let id = id.clone();
                crate::navigation::after_event(
                    s.owner.clone(),
                    s.w,
                    Page::Diagnostics,
                    cx,
                    move |d, w, cx| {
                        let Some(view) = d.diagnostics.clone() else {
                            return;
                        };
                        if !view.read(cx).has_target(&id) {
                            return;
                        }
                        if let Some((job, _)) = d.badge.installation(&id) {
                            d.open_transfers(Some(job), cx)
                        } else if installed {
                            let policy =
                                cx.global::<crate::preferences::Preferences>().launch_window;
                            if let Some(attempt) = d.dispatch_launch(id.clone(), policy, w) {
                                view.update(cx, |s, cx| s.follow_attempt(&id, attempt, cx));
                            }
                            cx.notify();
                        } else {
                            d.install_existing(id, cx);
                        }
                    },
                );
            }))
    }
    fn record_view(&self, r: &LaunchAttempt, m: &Snapshot, w: &Window, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let result = result_text(r, &m.sessions.sessions);
        let mut d = ui::panel(cx)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading(if r.error.is_some() {
                        "这次启动受阻"
                    } else {
                        "本次启动记录"
                    }))
                    .child(small(time(r.started_unix_ms), cx)),
            )
            .child(
                div()
                    .id("attempt-outcome")
                    .role(Role::Status)
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(r.error.is_some(), |d| d.text_color(t.danger))
                    .child(result),
            );
        if !r.observations.is_empty() {
            d = d.child(
                self.stages
                    .button("attempt-stages", "本次启动经过哪些阶段", w, cx)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.stages.toggle(cx.reduce_motion());
                        cx.notify()
                    })),
            );
            if self.stages.open() {
                d = d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(r.observations.iter().map(|o| {
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(small(time(o.at_unix_ms), cx))
                                .child(crate::launch_flow::stage_label(o.stage))
                        })),
                );
                if r.error.is_some()
                    && r.session_id.is_none()
                    && r.observations.last().is_some_and(|o| {
                        o.stage == ylmcl_contract::LaunchStage::RunningPreLaunchCommand
                    })
                {
                    d = d.child("启动前命令阶段失败，尚未启动游戏 JVM。")
                }
                if let Some(previous) = m.attempts.iter().find(|a| {
                    a.started_unix_ms < r.started_unix_ms
                        && m.sessions.sessions.iter().any(|s| {
                            Some(&s.session_id) == a.session_id.as_ref() && s.exit_code == Some(0)
                        })
                }) {
                    let diff = r
                        .environment
                        .iter()
                        .filter(|(k, v)| previous.environment.get(*k).is_some_and(|p| p != *v))
                        .map(|(k, _)| k.as_str())
                        .collect::<Vec<_>>();
                    if !previous.environment.is_empty() && !r.environment.is_empty() {
                        d = d.child(small(
                            if diff.is_empty() {
                                "与上次正常退出的记录比较：已记录项目没有变化。".into()
                            } else {
                                format!("与上次正常退出的记录比较，有变化：{}", diff.join("、"))
                            },
                            cx,
                        ))
                    }
                }
            }
        }
        if r.error.is_some() && r.session_id.is_none() {
            d = d.child(small(
                "本次没有游戏日志。处理上面的原因后，可以重新启动。",
                cx,
            ))
        }
        if r.memory_only {
            d = d.child(small("记录未能写入磁盘，本次打开启动器期间仍可查看。", cx))
        }
        if let Some(plan) = repair::Plan::from(r) {
            let saved = self.repair_is_saved(r);
            d = d
                .when(saved, |d| {
                    d.child(
                        div()
                            .id("diagnostic-repair-saved")
                            .test_support()
                            .role(Role::Status)
                            .child("设置已保存。重试会生成新记录，这次失败记录仍然保留。"),
                    )
                })
                .child(
                    div().child(
                        action("diagnostic-command-repair", plan.label())
                            .when(!saved, |b| b.primary())
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.open_command_repair(plan.clone(), w, cx)
                            })),
                    ),
                );
        }
        let mut links = div().flex().flex_wrap().gap_2().child(
            action("help-draft", "准备求助摘要").on_click(cx.listener(|s, _, w, cx| s.help(w, cx))),
        );
        if let Some(id) = &r.java_task_id {
            let id = id.clone();
            links = links.child(
                Button::new("attempt-job")
                    .ghost()
                    .label("查看这次启动的 Java 下载")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let id = id.clone();
                        crate::navigation::after_event(
                            s.owner.clone(),
                            s.w,
                            Page::Diagnostics,
                            cx,
                            move |d, _, cx| d.open_transfers(Some(id), cx),
                        );
                    })),
            )
        }
        d = d.child(links);
        d = d.child(
            self.technical
                .button("attempt-tech", "技术细节", w, cx)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.technical.toggle(cx.reduce_motion());
                    cx.notify()
                })),
        );
        if self.technical.open() {
            d = d
                .child("查看启动记录")
                .child(
                    div()
                        .h(px(36.))
                        .child(Field::new(&self.history).accessibility_label("查看启动记录")),
                )
                .child(small(format!("启动编号　{}", r.id), cx))
                .children(
                    r.player_name
                        .as_ref()
                        .map(|n| small(format!("本次使用的玩家身份：{n}"), cx)),
                )
                .children(
                    r.session_id
                        .as_ref()
                        .map(|id| small(format!("进程会话　{id}"), cx)),
                );
            if m.attempts.len() > 1 {
                d = d
                    .child("和这份游戏的另一次启动比较")
                    .child(
                        div().h(px(36.)).child(
                            Field::new(&self.reference)
                                .accessibility_label("选择参照记录")
                                .placeholder("选择参照记录"),
                        ),
                    )
                    .children(
                        self.compare
                            .as_ref()
                            .and_then(|id| m.attempts.iter().find(|a| &a.id == id && a.id != r.id))
                            .map(|a| {
                                small(
                                    format!("参照记录 · {}", result_text(a, &m.sessions.sessions)),
                                    cx,
                                )
                            }),
                    );
            }
        }
        d
    }
}
impl Render for Diagnostics {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rule = cx.theme().border;
        let mut d=ui::column().gap_4().child(ui::row()
            .child(ui::heading("运行与诊断"))
            .child(ui::explain("diagnostics-guide","启动记录",
                "每次启动都有独立记录。按游戏和时间选择一次，查看停在哪一步。",
                "进程启动只表示程序已运行。读取日志前先核对这次尝试，分享前检查路径、账号和服务器地址。",cx)));
        if !self.issues.is_empty() {
            d = d.child(
                self.broken
                    .button("diagnostic-issues", "实例记录需要检查", w, cx)
                    .label(format!("{} 条实例记录需要检查", self.issues.len()))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.broken.toggle(cx.reduce_motion());
                        cx.notify()
                    })),
            );
            if self.broken.open() {
                d = d
                    .children(self.issues.iter().map(|e| small(e.clone(), cx)))
                    .child(div().child(self.instance_button(cx)))
            }
        }
        if self.rows.is_empty() {
            return d.child(
                div()
                    .py_5()
                    .child(small("启动一个游戏实例后，这里会显示运行记录和日志。", cx))
                    .child(self.instance_button(cx)),
            );
        }
        let target_row = self
            .rows
            .iter()
            .find(|r| Some(&r.instance.id) == self.target.as_ref());
        d =
            d.child(
                ui::row()
                    .gap_4()
                    .p_4()
                    .rounded(px(14.))
                    .bg(cx.theme().secondary)
                    .children(target_row.map(|row| {
                        img(row.artwork()).load_on_paint()
                            .size(px(57.))
                            .object_fit(ObjectFit::Contain)
                    }))
                    .child(
                        ui::column().gap_1().child(ui::note("正在查看", cx)).child(
                            div().w(px(285.)).min_w_0().h(px(36.)).child(
                                Field::new(&self.scope)
                                    .accessibility_label("选择诊断实例")
                                    .placeholder("请选择游戏实例"),
                            ),
                        ),
                    )
                    .child(div().min_w_0().flex_1().children(target_row.map(|row| {
                        ui::note(crate::player::subtitle(&row.instance), cx).truncate()
                    })))
                    .child(
                        action("diagnostic-settings", "版本设置")
                            .icon(Icon::from(I::Settings2))
                            .disabled(
                                !self
                                    .rows
                                    .iter()
                                    .any(|r| Some(&r.instance.id) == self.target.as_ref()),
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(id) = s.target.clone() {
                                    crate::navigation::after_event(
                                        s.owner.clone(),
                                        s.w,
                                        Page::Diagnostics,
                                        cx,
                                        move |d, w, cx| d.open_instance_settings(&id, w, cx),
                                    );
                                }
                            })),
                    ),
            );
        let Some(row) = self
            .rows
            .iter()
            .find(|r| Some(&r.instance.id) == self.target.as_ref())
        else {
            return d
                .child(small("原实例已不可用，请重新选择。", cx))
                .child(self.instance_button(cx));
        };
        if let Some(e) = &self.load_error {
            return d
                .child(div().text_color(cx.theme().danger).child(e.clone()))
                .child(self.refresh_control(cx));
        }
        let Some(m) = &self.model else {
            return d.child(small("正在读取运行记录…", cx));
        };
        if let Some(r) = self.selected() {
            d = d.child(self.record_view(r, m, w, cx))
        } else if self.record.is_some() {
            let starting = self.owner.upgrade().is_some_and(|owner| {
                let desk = owner.read(cx);
                desk.game_launch.active() && desk.game_launch.game() == self.target.as_ref()
            });
            d = d.child(if starting {
                "正在记录新的启动尝试…"
            } else {
                "暂未找到指定的启动记录。"
            });
        } else {
            if m.sessions.sessions.is_empty() && self.session_error.is_none() {
                d = d.child(
                    ui::panel(cx)
                        .child(
                            ui::row()
                                .child(ui::icon(I::Activity).text_color(cx.theme().primary))
                                .child(ui::section("还没有运行记录")),
                        )
                        .child(ui::note(
                            if row.instance.installed {
                                "下次启动后，在这里查看进程状态、启动经过和本次日志。"
                            } else {
                                "先安装这份游戏。完成安装后可以启动，查看运行状态。"
                            },
                            cx,
                        )),
                )
            } else {
                d = d.child(heading("最近运行"));
                for s in m.sessions.sessions.iter().take(4) {
                    d = d.child(
                        div()
                            .py_2()
                            .border_b_1()
                            .border_color(rule)
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(session_label(s)),
                            )
                            .child(small(
                                format!("{} · PID {}", time(s.started_unix_ms), s.pid),
                                cx,
                            )),
                    )
                }
            }
        }
        d = d
            .children(self.session_error.as_ref().map(|e| {
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(format!("暂时无法核对进程状态：{e}"))
            }))
            .children(m.sessions.issues.iter().map(|i| {
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(i.message.clone())
            }))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .child(self.launch_button(row, cx))
                    .child(self.refresh_control(cx))
                    .child(
                        action(
                            "read-log",
                            if self.log_busy {
                                "正在读取…"
                            } else if self.log_text.is_some() {
                                "刷新日志"
                            } else if self.selected().is_some() {
                                "读取本次日志"
                            } else {
                                "读取最近日志"
                            },
                        )
                        .disabled(self.log_busy)
                        .on_click(cx.listener(|s, _, _, cx| s.read_log(cx))),
                    ),
            );
        if let Some(owner) = self.owner.upgrade() {
            let desk = owner.read(cx);
            if desk.game_launch.game() == self.target.as_ref()
                && desk.game_launch.attempt()
                    == self
                        .record
                        .as_ref()
                        .or_else(|| self.selected().map(|r| &r.id))
                && !desk.game_launch.message().is_empty()
            {
                d = d.child(small(desk.game_launch.message().to_owned(), cx));
                if desk.game_launch.missing().is_some() {
                    d = d.child(
                        action("diagnostic-prepare-java", "处理本次 Java 环境").on_click(
                            cx.listener(|s, _, w, cx| {
                                let _ = s.owner.update(cx, |d, cx| d.show_java_problem(w, cx));
                            }),
                        ),
                    );
                }
            }
        }
        if let Some(e) = &self.log_error {
            d = d.child(div().text_color(cx.theme().danger).child(e.clone()))
        }
        if let Some(text) = &self.log_text {
            d = d.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading("游戏日志"))
                    .child(
                        Button::new("copy-log")
                            .ghost()
                            .label("复制日志")
                            .disabled(text.is_empty())
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(t) = &s.log_text {
                                    cx.write_to_clipboard(ClipboardItem::new_string(crate::log_copy::filtered(t)));
                                    s.notice = Some("已复制日志，已过滤常见凭据。分享前请检查隐私。".into());
                                    cx.notify()
                                }
                            })),
                    ),
            );
            if text.is_empty() {
                d = d.child(small("这次运行没有可读取的日志。", cx))
            } else {
                d = d.child(
                    Textarea::new(self.log.get_or_insert_with(|| {
                        let log = cx.new(|cx| TextareaState::new(w, cx).rows(9));
                        log.update(cx, |i, cx| i.set_value(text.clone(), w, cx));
                        log
                    }))
                    .readonly(true)
                    .aria_label("本次游戏日志")
                    .h(px(220.)),
                )
            }
        }
        d.children(self.notice.clone().map(|n| small(n, cx)))
            .when(row.instance.installed, |d| {
                d.child(
                    self.trial_section
                        .button("diagnostics-mod-trials", "在独立副本里排查 Mod", w, cx)
                        .aria_expanded(self.trial_section.open())
                        .on_click(cx.listener(|s, _, _, cx| s.toggle_mod_trials(cx))),
                )
                .when(self.trial_section.open(), |d| {
                    d.children(self.mod_trials.clone())
                })
            })
    }
}
impl Render for Summary {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child("可以删改后再复制")
            .child(
                Textarea::new(&self.draft)
                    .aria_label("求助摘要")
                    .h(px(170.)),
            )
            .when(self.notice, |d| d.child("已复制求助摘要。"))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(action("close-summary", "关闭").on_click(|_, w, cx| w.close_dialog(cx)))
                    .child(
                        Button::new("copy-summary")
                            .primary()
                            .label("复制摘要")
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    s.draft.read(cx).value().to_string(),
                                ));
                                s.notice = true;
                                cx.notify()
                            })),
                    ),
            )
    }
}
