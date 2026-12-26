use super::*;
use crate::server::workspace::workbench::{DEFAULT_OVERVIEW, parse_shortcuts};
use crate::ui;
use gpui_kit::component::input::Textarea;
impl Workspace {
    pub(super) fn settings_tabs(&self, cx: &Context<Self>) -> Div {
        let mut tabs = ui::row().flex_shrink_0();
        for (id, label, icon, is_links) in [
            (
                "operator-display",
                "概况与命令",
                Glyph::SlidersHorizontal,
                false,
            ),
            ("operator-clients", "本机客户端", Glyph::Gamepad2, true),
        ] {
            tabs = tabs.child(
                ui::tab(id, label, icon, self.client_settings == is_links, cx).on_click(
                    cx.listener(move |s, _, _, cx| {
                        s.client_settings = is_links;
                        cx.notify()
                    }),
                ),
            );
        }
        tabs
    }

    pub(super) fn preferences(&self, cx: &Context<Self>) -> Div {
        let Some(info) = &self.details else {
            return div()
                .flex()
                .flex_col()
                .gap_4()
                .child(small(
                    if self.read_error.is_some() {
                        "无法读取当前目录的工作台设置。"
                    } else {
                        "正在读取工作台设置…"
                    },
                    cx,
                ))
                .children(self.local_detach_section(cx));
        };
        if self.client_settings {
            return self.client_links_settings(info, cx);
        }
        let mut result = ui::panel(cx)
            .p_4()
            .gap_2()
            .flex_1()
            .min_w(px(296.))
            .child(ui::section("运行概况"))
            .child(ui::note("选择要显示的项目，调整它们的顺序。", cx));
        for (ix, key) in info.order.iter().enumerate() {
            let (key, label) = match key.as_str() {
                "showWorlds" => ("showWorlds", "世界"),
                "showBackups" => ("showBackups", "最近备份"),
                "showMaintenance" => ("showMaintenance", "下次维护"),
                _ => continue,
            };
            let mut row =
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div().flex_1().child(
                            Checkbox::new(key)
                                .label(label)
                                .checked(info.sections.iter().any(|v| v == key))
                                .disabled(self.writing)
                                .on_click(cx.listener(move |s, v, _, cx| {
                                    s.set_preference(key, json!(*v), cx)
                                })),
                        ),
                    );
            for (delta, caption) in [(-1isize, "上移"), (1, "下移")] {
                let next = ix
                    .checked_add_signed(delta)
                    .filter(|&i| i < info.order.len());
                let order = info.order.clone();
                row = row.child(
                    Button::new(SharedString::from(format!("{key}-{caption}")))
                        .ghost()
                        .label(caption)
                        .accessibility_label(format!("{label}{caption}"))
                        .disabled(self.writing || next.is_none())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(next) = next {
                                let mut order = order.clone();
                                order.swap(ix, next);
                                s.set_preference("order", json!(order), cx)
                            }
                        })),
                );
            }
            result = result.child(row)
        }
        let default = info.order.iter().map(String::as_str).eq(DEFAULT_OVERVIEW)
            && info.sections.len() == DEFAULT_OVERVIEW.len();
        let display = result.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    Button::new("restore-default-overview")
                        .outline()
                        .label(if default {
                            "已是默认显示"
                        } else {
                            "恢复默认显示"
                        })
                        .disabled(self.writing || default)
                        .on_click(cx.listener(|s, _, _, cx| s.reset_overview_display(cx))),
                )
                .child(small("只恢复概况的显示项和顺序。", cx)),
        );
        ui::column()
            .gap_4()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .gap_4()
                    .flex_wrap()
                    .child(display)
                    .child(self.shortcut_settings(info, cx)),
            )
            .children(self.local_detach_section(cx))
    }

    fn local_detach_section(&self, cx: &Context<Self>) -> Option<Div> {
        let row = self.selected_row().filter(|row| row.provider.is_none())?;
        let id = row.id.clone();
        let running = self.status.as_ref().is_some_and(|status| !status.stopped());
        Some(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .pt_2()
                .child(section("解除管理", cx))
                .child(ui::note(
                    row.root.trim_start_matches(r"\\?\").to_owned(),
                    cx,
                ))
                .child(small(
                    "仅从服务器列表移除。保留原目录、世界、备份和管理记录，之后可以重新接入。",
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("remove-local-registration")
                                .outline()
                                .label("从列表移出…")
                                .disabled(self.writing || running)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.confirm_local_detach(&id, w, cx)
                                })),
                        )
                        .when(running, |r| {
                            r.child(small("这台服尚未离线，请先正常停服。", cx))
                        }),
                ),
        )
    }

    fn shortcut_settings(&self, info: &ContextInfo, cx: &Context<Self>) -> Div {
        let card = ui::panel(cx)
            .p_4()
            .flex_1()
            .min_w(px(302.))
            .child(ui::section("终端快捷命令"));
        let Some(editor) = self
            .command_shortcuts
            .as_ref()
            .filter(|e| self.selected.as_ref() == Some(&e.server))
        else {
            return card.child(small("正在读取快捷命令…", cx));
        };
        let text = editor.input.read(cx).value();
        let parsed = parse_shortcuts(&text);
        let dirty = text.as_str() != editor.baseline.join("\n");
        let conflict = editor.baseline != info.commands;
        let valid = parsed.as_ref().is_ok_and(|cmds| *cmds != info.commands);
        card.child(
            div().w_full().max_w(rems(37.)).child(
                Textarea::new(&editor.input)
                    .aria_label("终端快捷命令（每行一条）")
                    .disabled(self.writing),
            ),
        )
        .child(small(
            "每行一条，最多 16 条。点快捷命令只填入终端，核对后再发送。",
            cx,
        ))
        .children(
            parsed
                .err()
                .map(|message| div().text_sm().text_color(cx.theme().danger).child(message)),
        )
        .when(conflict, |card| {
            card.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child("已保存的快捷命令已变化，请先放弃当前草稿，再从最新内容编辑。"),
            )
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("save-terminal-shortcuts")
                        .primary()
                        .label("保存快捷命令")
                        .disabled(self.writing || conflict || !valid)
                        .on_click(cx.listener(|s, _, _, cx| s.save_shortcuts(cx))),
                )
                .when(dirty || conflict, |row| {
                    row.child(
                        Button::new("discard-terminal-shortcuts")
                            .outline()
                            .label("放弃命令草稿")
                            .disabled(self.writing)
                            .on_click(cx.listener(|s, _, w, cx| s.discard_shortcuts(w, cx))),
                    )
                }),
        )
    }
    pub(super) fn setup(&self, cx: &Context<Self>) -> Div {
        let Some(info) = &self.details else {
            return small("正在读取启动配置…", cx);
        };
        let id=self.selected.clone().unwrap_or_default();
        let paired=self.status.as_ref().is_some_and(|s|s.mcdr.is_some());
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when(paired || (info.details.mcdr_parent && info.lineage.is_none()),|body|{
                body.child(ui::panel(cx).p_4().gap_2()
                    .child(ui::row().justify_between()
                        .child(ui::section("MCDR"))
                        .child(Button::new("setup-mcdr").outline().disabled(self.writing)
                            .label(if paired {"管理连接"}else{"连接 MCDR"})
                            .on_click(cx.listener(move |s,_,w,cx|s.open_mcdr(&id,w,cx)))))
                    .child(small(if paired {"当前使用 MCDR 的启动命令。下方的 Java 和核心设置只在解除配对后用于直接启动。"}
                        else {"使用原管理器的插件和权限。配对前请核对实际游戏目录。"},cx)))
            })
            .child(ui::section("Java 与开服程序"))
            .child(small(
                "只选择可信的 Java 和核心 JAR。开服后它们能以你的权限访问本机文件。",
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap_4()
                    .child(
                        ui::panel(cx)
                            .p_4()
                            .flex_1()
                            .min_w(px(287.))
                            .max_w_full()
                            .gap_2()
                            .child(small("Java", cx))
                            .child(div().child(info.java.as_ref().map_or_else(
                                || {
                                    if info.details.version.is_some() {
                                        "按游戏版本自动准备".into()
                                    } else {
                                        "未识别游戏版本，可选择本机 Java。".into()
                                    }
                                },
                                |p| p.display().to_string(),
                            )))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(
                                        Button::new("choose-java")
                                            .outline()
                                            .label("选择 Java 可执行文件")
                                            .disabled(self.writing)
                                            .on_click(
                                                cx.listener(|s, _, _, cx| s.choose(Pick::Java, cx)),
                                            ),
                                    )
                                    .child(
                                        Button::new("auto-java")
                                            .ghost()
                                            .label("使用自动 Java")
                                            .disabled(self.writing || info.java.is_none())
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                s.set_preference("java", Value::Null, cx)
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        ui::panel(cx)
                            .p_4()
                            .flex_1()
                            .min_w(px(287.))
                            .max_w_full()
                            .gap_2()
                            .child(small("开服程序", cx))
                            .child(
                                div().h_9().max_w(rems(25.)).child(
                                    Select::new(&self.jar_picker)
                                        .accessibility_label("开服程序")
                                        .placeholder("选择目录中的 JAR")
                                        .disabled(
                                            info.jar.as_deref() == Some("managed-server")
                                                || info.details.jars.is_empty()
                                                || self.writing,
                                        ),
                                ),
                            )
                            .child(small(
                                info.jar.as_ref().map_or_else(
                                    || {
                                        if info.details.jars.is_empty() {
                                            "目录里没有可选的 JAR。仍可保存 JVM 参数。".into()
                                        } else {
                                            "请选择启动服务端使用的 JAR。".into()
                                        }
                                    },
                                    |jar| {
                                        if jar == "managed-server" {
                                            "受管整合包使用安装记录中的启动程序，不能单独更换 JAR。"
                                                .into()
                                        } else {
                                            format!("当前启动目标：{jar}")
                                        }
                                    },
                                ),
                                cx,
                            )),
                    ),
            )
            .children(self.workshop.as_ref().and_then(|w| w.view(Tab::Setup)))
    }
}
