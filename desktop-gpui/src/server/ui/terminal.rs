use super::*;
use crate::ui;
impl Workspace {
    pub(super) fn terminal(&self, cx: &Context<Self>) -> Div {
        let len = self.journal.visible_len();
        let fg = cx.theme().foreground;
        let warn = cx.theme().primary;
        let evidence = self.evidence.as_ref().map(|(lines, at)| {
            ui::column()
                .gap_1()
                .p_2()
                .rounded(px(7.))
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    ui::row()
                        .justify_between()
                        .child(ui::note("来自概况的输出片段", cx))
                        .child(
                            Button::new("clear-evidence")
                                .ghost()
                                .label("收起片段")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.evidence = None;
                                    cx.notify()
                                })),
                        ),
                )
                .child(
                    div()
                        .id("terminal-evidence")
                        .max_h(px(90.))
                        .overflow_y_scroll()
                        .children(lines.iter().enumerate().map(|(ix, l)| {
                            div()
                                .font_family("Consolas")
                                .text_sm()
                                .when(ix == *at, |d| d.bg(cx.theme().accent))
                                .child(l.styled())
                        })),
                )
        });
        let list = uniform_list(
            "server-lines",
            len,
            cx.processor(move |s, range: std::ops::Range<usize>, _, _| {
                let generation = s.journal.cursor.as_ref().map_or("", |c| &c.generation);
                let prefix = format!("{}:{generation}", s.selected.as_deref().unwrap_or(""));
                let first = s
                    .journal
                    .cursor
                    .as_ref()
                    .map_or(0, |c| c.offset.saturating_sub(s.journal.lines.len() as u64));
                range
                    .filter_map(|i| {
                        let (ix, line) = s.journal.visible_line(i)?;
                        let message = line.clone();
                        let key = format!("{}:{}", prefix, first + ix as u64);
                        Some(
                            Button::new(SharedString::from(key))
                                .ghost()
                                .tab_stop(false)
                                .p_0()
                                .rounded(px(0.))
                                .h(px(23.))
                                .w_full()
                                .accessibility_label(line.text.as_ref().to_owned())
                                .child(
                                    div()
                                        .w_full()
                                        .px_2()
                                        .font_family("Consolas")
                                        .text_size(px(13.))
                                        .text_color(if &*line.channel == "warning" {
                                            warn
                                        } else {
                                            fg
                                        })
                                        .truncate()
                                        .child(line.styled()),
                                )
                                .on_click(move |_, w, cx| {
                                    show_line(message.clone(), w, cx);
                                }),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        let can_send = self.can_use_command_input();
        let filters = self.journal.filtered();
        let count = if filters {
            format!("{} / {} 行", len, self.journal.lines.len())
        } else {
            format!("{len} 行")
        };
        let mut channels = ui::row().gap_1();
        for (key, label, icon) in [
            (None, "全部日志", Glyph::Terminal),
            (Some("chat"), "玩家聊天", Glyph::Users),
            (Some("warning"), "警告与报错", Glyph::TriangleAlert),
        ] {
            channels = channels.child(
                ui::tab(label, label, icon, self.journal.channel == key, cx).on_click(cx.listener(
                    move |s, _, _, cx| {
                        s.journal
                            .set_filter(s.filter.read(cx).value().as_ref(), key);
                        if s.follow {
                            s.scroll_to_tail()
                        }
                        cx.notify();
                    },
                )),
            );
        }
        ui::column()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(ui::toolbar().child(channels).child({
                let paths = self.journal.paths.clone();
                Button::new("raw-paths")
                    .ghost()
                    .icon(ui::icon(Glyph::FolderOpen))
                    .label("原始日志文件")
                    .tooltip("查看本次管理会话提供的日志路径。筛选只影响终端中的显示。")
                    .disabled(paths.is_empty())
                    .on_click(move |_, w, cx| {
                        use gpui_kit::component::WindowExt;
                        let paths = paths.clone();
                        w.open_dialog(cx, move |d, _, cx| {
                            let mut body = div().flex().flex_col().gap_2();
                            for (i, path) in paths.iter().enumerate() {
                                let file = PathBuf::from(path);
                                body = body.child(small(path.clone(), cx)).child(
                                    Button::new(("reveal-output", i))
                                        .outline()
                                        .label("在文件夹中显示")
                                        .disabled(!file.is_absolute())
                                        .on_click(move |_, _, cx| cx.reveal_path(&file)),
                                );
                            }
                            d.centered().w(px(600.)).title("原始日志文件").child(body)
                        })
                    })
            }))
            .children(evidence)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.filter).aria_label("筛选日志内容")),
                    )
                    .child(
                        Checkbox::new("follow-log")
                            .label("跟随输出")
                            .checked(self.follow)
                            .on_click(cx.listener(|s, v, _, cx| {
                                s.follow = *v;
                                if *v {
                                    s.scroll_to_tail()
                                }
                                cx.notify()
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .rounded(px(11.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().sidebar)
                    .py_2()
                    .when(len > 0, |d| d.child(list))
                    .when(len == 0, |d| {
                        d.child(
                            ui::column()
                                .size_full()
                                .gap_2()
                                .justify_center()
                                .items_center()
                                .child(
                                    Icon::from(Glyph::Terminal)
                                        .size(px(25.))
                                        .text_color(cx.theme().muted_foreground),
                                )
                                .child(ui::note(
                                    if filters {
                                        "没有符合筛选条件的输出"
                                    } else if self
                                        .status
                                        .as_ref()
                                        .is_some_and(|s| s.state == "disconnected")
                                    {
                                        "还未收到 MCDR 输出。请在概览检查本机连接。"
                                    } else if self.status.as_ref().is_some_and(Status::stopped) {
                                        "这里还没有控制台输出。外部启动的服需在原管理器查看。"
                                    } else {
                                        "正在等待服务端输出…"
                                    },
                                    cx,
                                ))
                                .when(filters, |p| {
                                    p.child(
                                        Button::new("reset-log-filter")
                                            .outline()
                                            .label("查看全部日志")
                                            .on_click(cx.listener(|s, _, w, cx| {
                                                s.filter.update(cx, |i, cx| i.set_value("", w, cx));
                                                s.journal.set_filter("", None);
                                                if s.follow {
                                                    s.scroll_to_tail()
                                                }
                                                cx.notify()
                                            })),
                                    )
                                }),
                        )
                    }),
            )
            .children(
                self.journal
                    .warning
                    .as_ref()
                    .map(|v| ui::message(v.clone(), true, cx)),
            )
            .child(self.terminal_shortcuts(can_send, cx))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .capture_key_down(
                                cx.listener(|s, event, w, cx| s.recall_command(event, w, cx)),
                            )
                            .child(
                                Input::new(&self.command)
                                    .aria_label("输入服务器指令，例如 list")
                                    .disabled(!can_send),
                            ),
                    )
                    .child(
                        Button::new("send-command")
                            .primary()
                            .label("发送指令")
                            .tooltip("向当前正在运行的服务器发送输入框中的一条指令。")
                            .disabled(!can_send || self.command.read(cx).value().trim().is_empty())
                            .on_click(cx.listener(|s, _, _, cx| s.send_command(cx))),
                    ),
            )
            .child(small(
                format!(
                    "{count}　·　{}",
                    if can_send {
                        "回车发送到当前服务器 · ↑ ↓ 调出已发送命令"
                    } else {
                        "只有运行中的服务器可以接收指令"
                    }
                ),
                cx,
            ))
    }

    fn terminal_shortcuts(&self, can_send: bool, cx: &Context<Self>) -> Div {
        let mut row = ui::row().flex_wrap().gap_2();
        if let Some(info) = &self.details {
            for (i, cmd) in info.commands.iter().enumerate() {
                let line = cmd.clone();
                row = row.child(
                    Button::new(("terminal-command-shortcut", i))
                        .outline()
                        .accessibility_label(format!("填入命令：{cmd}"))
                        .tooltip(format!("只填入终端，核对后再发送。\n{cmd}"))
                        .disabled(!can_send)
                        .child(div().max_w(rems(16.)).truncate().child(cmd.clone()))
                        .on_click(cx.listener(move |s, _, w, cx| s.insert_shortcut(&line, w, cx))),
                );
            }
        }
        ui::row()
            .items_start()
            .flex_shrink_0()
            .child(
                div()
                    .id("terminal-quick-list")
                    .flex_1()
                    .min_w_0()
                    .max_h(px(76.))
                    .overflow_y_scroll()
                    .child(row),
            )
            .child(
                Button::new("edit-terminal-shortcuts")
                    .ghost()
                    .icon(ui::icon(Glyph::SlidersHorizontal))
                    .label("设置快捷命令")
                    .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Preferences, cx))),
            )
    }
}

fn show_line(line: crate::server::terminal::Line, w: &mut Window, cx: &mut App) {
    use gpui_kit::component::WindowExt;
    w.open_dialog(cx, move |d, _, _| {
        let text = line.text.clone();
        d.centered()
            .w(px(650.))
            .title("完整输出")
            .child(
                div()
                    .id("full-log-scroll")
                    .max_h(px(340.))
                    .overflow_y_scroll()
                    .font_family("Consolas")
                    .child(line.styled()),
            )
            .child(
                Button::new("copy-line")
                    .outline()
                    .label("复制这一行")
                    .on_click(move |_, w, cx| crate::log_copy::copy_operator(&text, w, cx)),
            )
    });
}

#[cfg(all(test, feature = "headless-ui"))]
mod log_copy_interaction {
    use super::{Button, show_line};
    use crate::{log_copy::copy_operator, server::terminal::Line};
    use gpui_kit::{
        AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _,
        TestAppContext, Window,
        component::Root,
        div, px, size,
        test::{TestAppContextExt, TestWindowExt},
    };
    use std::time::Duration;
    struct Sample;
    impl Render for Sample {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(Button::new("log-sample").label("测试输出"))
        }
    }

    #[gpui_kit::test]
    async fn only_an_explicit_action_copies_the_unmasked_snapshot(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
        });
        let w = cx.open_window(size(px(900.), px(620.)), |w, cx| {
            let view = cx.new(|_| Sample);
            Root::new(view, w, cx)
        });
        let wait = Duration::from_secs(3);
        cx.wait_for(w.into(), wait, |w, _| w.try_find("log-sample").is_some())
            .await;
        // Remote panel, then the actual nested local output dialog.
        for original in [false, true] {
            let mut line = String::from("ok\nAuthorization: Bearer sample-only");
            cx.update_window(w.into(), |_, w, cx| copy_operator(&line, w, cx))
                .unwrap();
            line.push_str(" later output");
            cx.wait_for(w.into(), wait, |w, _| {
                w.try_find("log-copy-original").is_some()
            })
            .await;
            let masked = "ok\n[已隐藏敏感参数]";
            assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), masked);
            if original {
                cx.update_window(w.into(), |_, w, cx| w.click("log-copy-original", cx))
                    .unwrap();
            } else {
                cx.simulate_keystrokes(w.into(), "escape");
            }
            cx.wait_for(w.into(), wait, |w, _| {
                w.try_find("log-copy-original").is_none()
            })
            .await;
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().unwrap(),
                if original {
                    "ok\nAuthorization: Bearer sample-only"
                } else {
                    masked
                }
            );
        }
        cx.update_window(w.into(), |_, w, cx| {
            let line = Line::parse("apiKey = test-only", "info".into(), &mut Default::default());
            show_line(line, w, cx);
        })
        .unwrap();
        for original in [false, true] {
            cx.wait_for(w.into(), wait, |w, _| w.try_find("copy-line").is_some())
                .await;
            cx.update_window(w.into(), |_, w, cx| w.click("copy-line", cx))
                .unwrap();
            cx.wait_for(w.into(), wait, |w, _| w.try_find("log-copy-done").is_some())
                .await;
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().unwrap(),
                "[已隐藏敏感参数]"
            );
            if original {
                cx.update_window(w.into(), |_, w, cx| w.click("log-copy-original", cx))
                    .unwrap();
            } else {
                cx.simulate_keystrokes(w.into(), "escape");
            }
            cx.wait_for(w.into(), wait, |w, _| {
                w.try_find("log-copy-done").is_none() && w.try_find("copy-line").is_some()
            })
            .await;
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().unwrap(),
                if original {
                    "apiKey = test-only"
                } else {
                    "[已隐藏敏感参数]"
                }
            );
        }
    }
}
