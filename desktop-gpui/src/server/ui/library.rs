use super::*;

impl Workspace {
    pub(super) fn library(&self, width: f32, height: f32, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        let mut body = crate::ui::column().gap_4();
        if self.rows.is_empty() && self.detached.is_none() && !self.import.open {
            body = body.child(super::shell::panorama(
                self,
                (width * 0.23).clamp(222., 310.).min((height - 56.) * 0.40),
                "服主套件已就绪",
                "接入你的第一台服务器",
                "创建一个新的世界，或继续管理已经拥有的服务器。",
            ));
        }
        if let Some(detached) = &self.detached {
            body = body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .min_w_0()
                            .child(format!("已从列表移出「{}」", detached.name))
                            .child(small("原目录与管理记录保留。", cx)),
                    )
                    .child(
                        Button::new("review-detached-path")
                            .outline()
                            .label("重新识别原目录…")
                            .disabled(self.writing || self.import.reading)
                            .on_click(cx.listener(|s, _, _, cx| s.inspect_detached_path(cx))),
                    ),
            );
        }
        if !self.rows.is_empty() {
            body = body
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .child(format!("已接入的服务器 · {}", self.rows.len())),
                )
                .child(
                    div()
                        .border_t_1()
                        .border_color(t.border)
                        .children(self.rows.iter().map(|row| {
                            let id = row.id.clone();
                            let selected = self.selected.as_ref() == Some(&id);
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap_4()
                                .py_3()
                                .border_b_1()
                                .border_color(t.border)
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_size(px(16.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate()
                                                .child(row.caption()),
                                        )
                                        .child(small(
                                            format!(
                                                "{} · {}",
                                                row.provider.as_deref().unwrap_or_else(|| {
                                                    if row.kind == "Unknown" {
                                                        "核心待确认"
                                                    } else {
                                                        &row.kind
                                                    }
                                                }),
                                                display_path(&row.root),
                                            ),
                                            cx,
                                        )),
                                )
                                .when(selected, |d| {
                                    d.child(
                                        div().text_sm().text_color(t.primary).child("当前服务器"),
                                    )
                                })
                                .child(
                                    Button::new(SharedString::from(format!("manage-fleet:{id}")))
                                        .outline()
                                        .label("管理")
                                        .accessibility_label(format!("管理 {}", row.caption()))
                                        .disabled(self.writing || self.loading)
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.open_server(id.clone(), cx);
                                        })),
                                )
                        })),
                );
        }
        let cards = div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap_3()
            .child(
                library_card(
                    "new-server",
                    "新建服务端",
                    "原版、Paper 或社区整合包",
                    Glyph::Plus,
                    false,
                    cx,
                )
                .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Create, cx))),
            )
            .child(
                library_card(
                    "bring-server",
                    "导入已有服务端",
                    "先识别本机目录和开服程序",
                    Glyph::FolderOpen,
                    self.import.open,
                    cx,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.import.open = !s.import.open;
                    cx.notify();
                })),
            )
            .child(
                library_card(
                    "connect-remote",
                    "连接远程面板",
                    "管理已有的面板实例",
                    Glyph::Server,
                    false,
                    cx,
                )
                .on_click(cx.listener(|s, _, _, cx| s.connect_panel(None, cx))),
            );
        body.child(cards)
            .when(self.import.open, |d| d.child(self.import_form(cx)))
            .child(
                div().flex().child(
                    Button::new("library-tasks")
                        .ghost()
                        .icon(crate::ui::icon(Glyph::Clock))
                        .label("查看建服任务")
                        .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Tasks, cx))),
                ),
            )
    }

    fn import_form(&self, cx: &mut Context<Self>) -> Div {
        let import = &self.import;
        let locked = import.reading || self.writing;
        let t = cx.theme().clone();
        crate::ui::panel(cx)
            .child(crate::ui::row()
                .child(crate::ui::section("服务器所在目录"))
                .child(crate::ui::explain("inspect-directory-guide","识别目录","选择包含开服程序的目录，读取世界、服务端类型和可用启动文件。","识别后还需要你确认接入。接入只登记这个目录，不会移动文件或启动服务端。",cx)))
            .child(crate::ui::note("先识别目录，确认内容无误后再接入。原目录和文件位置不变。",cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py_2()
                            .px_3()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(t.border)
                            .bg(t.background)
                            .id("import-path")
                            .role(Role::Status)
                            .aria_label(import.path.as_ref().map_or_else(
                                || "未选择服务端目录".into(),
                                |p| display_path(&p.to_string_lossy()).to_owned(),
                            ))
                            .text_color(if import.path.is_some() {
                                t.foreground
                            } else {
                                t.muted_foreground
                            })
                            .child(import.path.as_ref().map_or_else(
                                || "尚未选择目录".into(),
                                |path| display_path(&path.to_string_lossy()).to_owned(),
                            )),
                    )
                    .child(
                        Button::new("browse-server")
                            .outline()
.label(if import.path.is_some(){"重新选择"}else{"选择目录"})
                            .disabled(locked)
                            .on_click(cx.listener(|s, _, _, cx| s.browse_import(cx))),
                    )
                    .child(
                        Button::new("inspect-server")
                            .primary()
                            .label(if import.reading {
                                "正在读取…"
                            } else {
                                "识别目录"
                            })
                            .disabled(locked || import.path.is_none())
                            .on_click(cx.listener(|s, _, _, cx| s.inspect_import(cx))),
                    ),
            )
            .children(import.issue.clone().map(|e| {
                div()
                    .id("import-issue")
                    .role(Role::Alert)
                    .aria_label(e.clone())
                    .text_color(t.danger)
                    .child(e)
            }))
            .children(import.preview.as_ref().map(|(_, v)| {
                let list = |entries: &[String]| {
                    if entries.is_empty() {
                        "未识别到".into()
                    } else {
                        entries.join("、")
                    }
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(div().min_w_0().font_weight(FontWeight::SEMIBOLD).child(
                                format!(
                                    "{} · {} {}",
                                    v.name,
                                    if v.kind == "Unknown" {
                                        "核心待确认"
                                    } else {
                                        &v.kind
                                    },
                                    v.version.as_deref().unwrap_or("")
                                ),
                            ))
                            .child(
                                Button::new("register-server")
                                    .primary()
                                    .label("接入这个目录")
                                    .accessibility_label(format!("接入这个目录：{}", v.name))
                                    .disabled(locked)
                                    .on_click(cx.listener(|s, _, _, cx| s.register_import(cx))),
                            ),
                    )
                    .child(pair("世界",list(&v.worlds),cx))
                    .child(pair("启动脚本",list(&v.scripts),cx))
                    .child(pair("核心 JAR",list(&v.jars),cx))
                    .when(!v.managed && v.launch_jar.is_none(), |d| {
                        d.child(small("可先接入查看资料，再指定启动入口。", cx))
                    })
                    .child(crate::ui::message("接入只登记目录。开服时核心、插件和模组会得到你的文件访问权限，请先核对来源。",false,cx))
            }))
    }
}

fn library_card(
    id: &'static str,
    title: &'static str,
    detail: &'static str,
    icon: Glyph,
    active: bool,
    cx: &App,
) -> Button {
    let t = cx.theme();
    Button::new(id)
        .ghost()
        .accessibility_label(title)
        .h(px(138.))
        .tooltip(match id {
            "new-server" => "选择服务端类型和版本，下载到新目录。创建完成后由你开服。",
            "bring-server" => "选择本机目录，先查看识别结果再决定是否接入。",
            _ => "通过 MCSManager 或翼龙连接已有的面板实例。启停和备份需要另外授权。",
        })
        .flex_1()
        .min_w(px(193.))
        .p_0()
        .rounded(px(14.))
        .child(
            div()
                .w_full()
                .h_full()
                .flex()
                .flex_col()
                .items_start()
                .justify_between()
                .p_4()
                .rounded(px(14.))
                .border_1()
                .border_color(if active { t.primary } else { t.border })
                .bg(if active { t.accent } else { t.secondary })
                .hover(|d| d.bg(t.button_hover))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .justify_between()
                        .items_start()
                        .child(Icon::from(icon).size(px(23.)).text_color(
                            if id == "new-server" || active {
                                t.primary
                            } else {
                                t.foreground
                            },
                        ))
                        .child(
                            div().flex().gap_3().items_start().child(
                                Icon::from(Glyph::ArrowUpRight)
                                    .size(px(15.))
                                    .text_color(t.muted_foreground),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_start()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .child(title),
                        )
                        .child(small(detail, cx).max_w_full().truncate()),
                ),
        )
}
