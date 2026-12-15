use super::*;
use crate::ui;

fn client_title(name: &str, version: Option<&str>) -> String {
    if version == Some(name) {
        name.to_owned()
    } else {
        format!("{name} · {}", version.unwrap_or("版本待确认"))
    }
}

fn client_label(name: &str, version: Option<&str>, source: &str, info: &ContextInfo) -> String {
    let label = client_title(name, version);
    if info.details.client_source.as_deref() == Some(source) {
        format!("配套发行包 · {label}")
    } else {
        label
    }
}

impl Workspace {
    pub(super) fn client_links_settings(&self, info: &ContextInfo, cx: &Context<Self>) -> Div {
        let mut out = ui::panel(cx)
            .gap_3()
            .child(ui::section("选择要关联的游戏"))
            .child(small(
                "勾选已安装的游戏并保存。它们会出现在这台服务器的运行概况页，游戏设置保持不变。",
                cx,
            ));
        let Some(server) = self.selected.clone() else {
            return out;
        };
        let selected = self.client_links.effective(&server, &info.clients);
        let dirty = selected != info.clients;
        let conflict = self.client_links.has_conflict(&server, &info.clients);
        let locked = self.writing || conflict;
        match &self.client_links.installed {
            None => out = out.child(small("正在读取已安装的客户端…", cx)),
            Some(Err(e)) => out = out.child(small(format!("无法读取已安装的客户端：{e}"), cx)),
            Some(Ok(rows)) => {
                if rows.is_empty() {
                    out = out.child(small("实例库里还没有已安装的客户端。", cx));
                }
                if let Some(source) = info.details.client_source.as_ref() {
                    let matches = rows.iter().filter(|r| &r.source == source).count();
                    if matches > 0 {
                        out=out.child(small(format!("找到 {matches} 个配套发行包实例。安装后可能有改动，请自行勾选并核对。"),cx));
                    }
                }
                let searchable = rows.len() > 15;
                if searchable {
                    out =
                        out.child(div().max_w(rems(27.)).child(
                            Input::new(&self.client_links.search).aria_label("查找本机客户端"),
                        ));
                }
                let query = if searchable {
                    self.client_links
                        .search
                        .read(cx)
                        .value()
                        .trim()
                        .to_lowercase()
                } else {
                    String::new()
                };
                let visible: Vec<_> = rows
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| {
                        (query.is_empty()
                            || c.name.to_lowercase().contains(&query)
                            || c.version
                                .as_ref()
                                .is_some_and(|v| v.to_lowercase().contains(&query)))
                        .then_some(i)
                    })
                    .collect();
                if searchable && !visible.is_empty() {
                    let count = visible.len();
                    let owner_id = server.clone();
                    out = out.child(
                        uniform_list(
                            "client-link-list",
                            count,
                            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                                let (Some(info), Some(Ok(rows))) =
                                    (&s.details, &s.client_links.installed)
                                else {
                                    return vec![];
                                };
                                range
                                    .filter_map(|ix| visible.get(ix).and_then(|i| rows.get(*i)))
                                    .map(|row| {
                                        s.client_checkbox(
                                            &owner_id,
                                            &row.id,
                                            client_label(
                                                &row.name,
                                                row.version.as_deref(),
                                                &row.source,
                                                info,
                                            ),
                                            info,
                                            cx,
                                        )
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .h(px(38. * count.min(6) as f32))
                        .w_full(),
                    );
                } else if visible.is_empty() && !query.is_empty() {
                    out = out.child(small("没有符合条件的已安装客户端。", cx));
                } else {
                    out = out.children(visible.into_iter().map(|i| {
                        let row = &rows[i];
                        self.client_checkbox(
                            &server,
                            &row.id,
                            client_label(&row.name, row.version.as_deref(), &row.source, info),
                            info,
                            cx,
                        )
                    }));
                }
                for missing in selected
                    .iter()
                    .filter(|id| !rows.iter().any(|row| &row.id == *id))
                {
                    out = out.child(self.client_checkbox(
                        &server,
                        missing,
                        format!("未找到已安装实例 · {missing}"),
                        info,
                        cx,
                    ));
                }
            }
        }
        if conflict {
            out = out.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child("已保存的关联在别处发生变化。请放弃当前草稿，再从新清单编辑。"),
            );
        }
        let save = server.clone();
        out.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("refresh-client-links")
                        .ghost()
                        .label("刷新实例清单")
                        .disabled(self.writing || self.client_links.loading)
                        .on_click(cx.listener(|s, _, _, cx| s.load_clients(cx))),
                )
                .when(dirty || conflict, |actions| {
                    actions
                        .child(
                            Button::new("discard-client-links")
                                .outline()
                                .label("放弃未保存的关联")
                                .disabled(self.writing)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.discard_client_links(&server, cx)
                                })),
                        )
                        .child(
                            Button::new("save-client-links")
                                .primary()
                                .label("保存客户端关联")
                                .disabled(locked)
                                .on_click(
                                    cx.listener(move |s, _, _, cx| s.save_client_links(&save, cx)),
                                ),
                        )
                }),
        )
    }

    fn client_checkbox(
        &self,
        server: &str,
        client: &str,
        label: String,
        info: &ContextInfo,
        cx: &Context<Self>,
    ) -> Div {
        let checked = self
            .client_links
            .effective(server, &info.clients)
            .iter()
            .any(|id| id == client);
        let id = client.to_owned();
        let server_id = server.to_owned();
        div()
            .w_full()
            .min_w_0()
            .h(px(38.))
            .flex()
            .items_center()
            .child(
                Checkbox::new(SharedString::from(format!("link-client-{client}")))
                    .label(label)
                    .checked(checked)
                    .disabled(self.writing || self.client_links.has_conflict(server, &info.clients))
                    .on_click(cx.listener(move |s, value, _, cx| {
                        s.change_client_link(&server_id, &id, *value, cx)
                    })),
            )
    }

    pub(super) fn linked_clients_overview(
        &self,
        info: &ContextInfo,
        status: &Status,
        cx: &Context<Self>,
    ) -> Div {
        let manage = Button::new("manage-client-links")
            .ghost()
            .icon(ui::icon(Glyph::SlidersHorizontal))
            .label("管理关联")
            .accessibility_label("管理客户端关联")
            .on_click(cx.listener(|s, _, _, cx| {
                s.goto(Tab::Preferences, cx);
                s.client_settings = true;
                cx.notify()
            }));
        let mut out=ui::column().gap_1()
            .child(ui::toolbar().child(ui::row()
                .child(ui::section("本机入服"))
                .child(ui::explain("client-link-help","本机入服","用电脑上已经安装的游戏核对入服条件，在服务器就绪后直接加入。","核对依照服主声明和本机文件。通过后仍需要游戏真正连接，只有本次启动使用这里的地址。",cx)))
            .child(manage));
        if info.clients.is_empty() {
            return out.child(
                ui::note("关联已安装的游戏，就能在这里核对入服条件和连接服务器。", cx).pt_2(),
            );
        }
        let port = status.join_port(&info.details).unwrap_or_default();
        let ready = status.state == "running" && status.generation.is_some() && port > 0;
        out = out.child(small(
            if ready {
                format!("本次连接 127.0.0.1:{port}，保留原有的自动连接设置。")
            } else {
                if status.state == "running" {
                    "本次运行信息不完整，请刷新状态或核对端口。".into()
                } else {
                    "现在可以核对条件，服务器就绪后可直接加入。".into()
                }
            },
            cx,
        ));
        let Some(server) = self.selected.as_ref() else {
            return out;
        };
        if let Some(Ok(rows)) = &self.client_links.installed {
            let mut missing = 0;
            for id in &info.clients {
                let Some(client) = rows.iter().find(|c| &c.id == id) else {
                    missing += 1;
                    continue;
                };
                let compatible = status
                    .join_version(&info.details)
                    .is_none_or(|v| Some(v) == client.version.as_deref());
                let review_server = server.clone();
                let review_id = client.id.clone();
                let expected = server.clone();
                let client_id = client.id.clone();
                let title = client_title(&client.name, client.version.as_deref());
                out = out.child(
                    ui::row()
                        .w_full()
                        .gap_2()
                        .py_2()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(
                            img(crate::art::island(client.island))
                                .size(px(37.))
                                .flex_shrink_0(),
                        )
                        .child(
                            ui::column()
                                .gap_0()
                                .flex_1()
                                .child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(title.clone()),
                                )
                                .children((!compatible).then(|| {
                                    small(
                                        format!(
                                            "需要 {}",
                                            status.join_version(&info.details).unwrap_or_default()
                                        ),
                                        cx,
                                    )
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_1()
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "check-client-{}",
                                        client.id
                                    )))
                                    .ghost()
                                    .label("核对入服")
                                    .tooltip(format!("核对「{title}」与服务器声明，不启动游戏。"))
                                    .disabled(self.writing)
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.connect_client(&review_server, &review_id, true, cx)
                                    })),
                                )
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "join-client-{}",
                                        client.id
                                    )))
                                    .when(ready && compatible, |b| b.primary())
                                    .when(!ready || !compatible, |b| b.outline())
                                    .label("启动并连接")
                                    .tooltip(format!("用「{title}」启动游戏，本次连接这台服务器。"))
                                    .accessibility_label(format!("启动并连接 · {}", client.name))
                                    .disabled(!ready || !compatible || self.writing)
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.connect_client(&expected, &client_id, false, cx)
                                    })),
                                ),
                        ),
                );
            }
            if missing > 0 {
                out = out.child(small(
                    format!("有 {missing} 个关联实例未安装或已移除。"),
                    cx,
                ));
            }
        } else if let Some(Err(e)) = &self.client_links.installed {
            out = out.child(small(format!("无法读取关联客户端：{e}"), cx));
        } else {
            out = out.child(small("正在读取关联客户端…", cx));
        }
        out
    }
}
