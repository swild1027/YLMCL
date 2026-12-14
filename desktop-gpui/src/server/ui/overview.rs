use super::*;
use crate::ui;
mod world_check;

impl Workspace {
    pub(super) fn overview(&self, wide: bool, cx: &Context<Self>) -> Div {
        let mut body = ui::column().gap(px(if wide { 18. } else { 12. })).pb_3();
        let (Some(i), Some(st)) = (&self.details, &self.status) else {
            return body.child(
                ui::toolbar()
                    .child(ui::note(
                        if self.read_error.is_some() {
                            "暂时读不到这台服务器的运行资料"
                        } else {
                            "正在读取运行资料…"
                        },
                        cx,
                    ))
                    .child(self.refresh_button(cx)),
            );
        };
        body = body.child(self.power_panel(i, st, cx));
        if let Some(lineage) = &i.lineage {
            let backup = lineage["backupId"].as_str().unwrap_or("未能读取来源备份");
            let source = lineage["source"].as_str().and_then(|id| {
                self.rows
                    .iter()
                    .find(|row| row.id == id && row.provider.is_none())
            });
            body = body.child(
                ui::panel(cx)
                    .p_4()
                    .gap_2()
                    .child(ui::section("测试副本"))
                    .child(pair(
                        "原正式服",
                        source.map_or("不在当前清单中", |r| &r.name).to_owned(),
                        cx,
                    ))
                    .child(pair("来源备份", backup.to_owned(), cx))
                    .child(
                        Checkbox::new("external-review")
                            .label("已核对插件数据库、外部连接和路径与正式服隔离")
                            .checked(self.reviewed)
                            .on_click(cx.listener(|s, value, _, cx| {
                                s.reviewed = *value;
                                cx.notify()
                            })),
                    )
                    .child(self.trial_run_block(st, cx)),
            );
        }
        if !i.sections.is_empty() {
            body = body.child(self.world_links(i, cx));
        }
        let links = self.linked_clients_overview(i, st, cx);
        let recent = self.recent_output(cx);
        if wide {
            body = body.child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .gap_5()
                    .child(links.w(relative(0.57)))
                    .child(recent.flex_1()),
            );
        } else {
            body = body.child(links).child(recent);
        }
        body
    }

    fn refresh_button(&self, cx: &Context<Self>) -> Button {
        Button::new("refresh-status")
            .ghost()
            .p_0()
            .size(px(37.))
            .icon(ui::icon(Glyph::RefreshCw))
            .accessibility_label("刷新状态")
            .tooltip("重新读取服务器状态和本机清单")
            .disabled(self.writing)
            .on_click(cx.listener(|s, _, _, cx| s.reload_fleet(s.selected.clone(), cx)))
    }

    fn power_panel(&self, i: &ContextInfo, st: &Status, cx: &Context<Self>) -> Div {
        let offline = st.stopped();
        let expected = self.selected.clone();
        let generation = st.generation.clone();
        let needs_core = i.jar.is_none();
        let needs_java = i.java.is_none() && i.details.version.is_none();
        let label = if offline {
            if needs_core {
                "选择开服程序"
            } else if needs_java {
                "选择 Java"
            } else {
                "启动服务器"
            }
        } else if st.state == "stopping" {
            "正在停服…"
        } else {
            "保存并停服"
        };
        let disabled = self.writing
            || (!offline && !matches!(st.state.as_str(), "running" | "starting"))
            || (offline && i.lineage.is_some() && !self.reviewed);
        let action = Button::new("power")
            .when(offline, |b| {
                b.primary().bg(rgb(0xffbf7c)).text_color(rgb(0x301d0d))
            })
            .when(!offline, |b| b.outline())
            .icon(ui::icon(if offline { Glyph::Play } else { Glyph::Square }))
            .label(label)
            .h(px(42.))
            .rounded(px(10.))
            .disabled(disabled)
            .tooltip(if offline {
                if needs_core || needs_java {
                    "打开启动配置，选择可信的本机文件。"
                } else {
                    "只启动当前选中的服务器。服务端报告就绪后才能从这里连接。"
                }
            } else {
                "请求当前进程保存并正常停服。请等到状态变为离线再进行维护。"
            })
            .on_click(cx.listener(move |s, _, _, cx| {
                s.power(expected.as_deref(), offline, generation.as_deref(), cx)
            }));
        if offline {
            let (title, detail) = if i.lineage.is_some() && !self.reviewed {
                ("试跑前先核对隔离设置", "确认副本不会写入正式服的外部数据。")
            } else if needs_core {
                ("选择开服程序", "指定这台服务器要运行的核心 JAR。")
            } else if needs_java {
                ("选择运行环境", "未识别出游戏版本，需要你指定 Java。")
            } else if st.state == "failed" {
                (
                    "上次运行异常退出",
                    "可在终端查看上次输出，再决定是否重新启动。",
                )
            } else if i.clients.is_empty() {
                ("准备开服", "服务器启动后，切回玩家端也能保持运行。")
            } else {
                ("准备开服", "服务端就绪后，可以从下方选择本机游戏加入。")
            };
            return div()
                .relative()
                .w_full()
                .overflow_hidden()
                .rounded(px(15.))
                .flex_shrink_0()
                .bg(rgb(0x081629))
                .child(
                    img(super::shell::scene())
                        .absolute()
                        .top_0()
                        .right_0()
                        .h_full()
                        .w(relative(0.762))
                        .rounded(px(15.))
                        .object_fit(ObjectFit::Cover),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(15.))
                        .bg(linear_gradient(
                            90.,
                            linear_color_stop(rgb(0x081629), 0.26),
                            linear_color_stop(rgb(0x081629).opacity(0.08), 0.9),
                        )),
                )
                .child(
                    ui::column()
                        .relative()
                        .px(px(23.))
                        .py(px(18.))
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(22.))
                                .line_height(px(29.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(white())
                                .child(title),
                        )
                        .child(ui::note(detail, cx).text_color(rgb(0xd3e0ee)))
                        .child(
                            ui::row()
                                .mt_2()
                                .child(action)
                                .child(
                                    Button::new("overview-setup")
                                        .ghost()
                                        .icon(ui::icon(Glyph::SlidersHorizontal))
                                        .label("启动配置")
                                        .text_color(white())
                                        .bg(rgb(0x203045).opacity(0.89))
                                        .h(px(40.))
                                        .on_click(
                                            cx.listener(|s, _, _, cx| s.goto(Tab::Setup, cx)),
                                        ),
                                )
                                .child(
                                    self.refresh_button(cx)
                                        .bg(rgb(0x203045).opacity(0.89))
                                        .text_color(white()),
                                ),
                        ),
                );
        }
        let t = st.telemetry.as_ref();
        let readings = [
            (
                "在线玩家",
                t.and_then(|v| v.online_players).map(|v| v.to_string()),
            ),
            (
                "实时 TPS",
                t.and_then(|v| v.tps)
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .map(|v| format!("{v:.1}")),
            ),
            (
                "堆内存",
                t.and_then(|v| v.heap_percent)
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .map(|v| format!("{v:.1}%")),
            ),
        ];
        let mut gauges = ui::row().gap_2().flex_1();
        if readings.iter().all(|(_, v)| v.is_none()) {
            let (title, note) = match st.state.as_str() {
                "starting" => ("正在启动", "等待服务端就绪。可在终端查看启动进度。"),
                "stopping" => ("正在停服", "请等到服务器离线再移动或替换文件。"),
                "running" => ("服务器已就绪", "服务端尚未上报玩家数、TPS 和堆内存。"),
                _ => ("等待服务端确认", "当前没有可用的运行指标。"),
            };
            gauges = gauges.child(
                ui::column()
                    .flex_1()
                    .gap_1()
                    .child(ui::section(title))
                    .child(ui::note(note, cx)),
            );
        } else {
            for (label, value) in readings {
                gauges = gauges.child(
                    ui::column()
                        .flex_1()
                        .gap_1()
                        .child(ui::note(label, cx))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(if value.is_some() { 23. } else { 15. }))
                                .child(value.unwrap_or_else(|| "待上报".into())),
                        ),
                );
            }
        }
        ui::row()
            .p(px(18.))
            .gap_3()
            .rounded(px(14.))
            .bg(cx.theme().secondary)
            .child(gauges)
            .child(ui::explain(
                "metrics-help",
                "运行指标",
                "TPS 是服务端每秒处理的游戏刻数。堆内存只显示 Java 堆的使用比例。",
                "数据来自服务端上报。缺少某项指标时无法据此判断在线人数或运行质量。",
                cx,
            ))
            .child(action)
            .child(self.refresh_button(cx))
    }

    fn world_links(&self, i: &ContextInfo, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let mut row = ui::row().w_full().gap_3();
        for key in &i.sections {
            let (k, v, label, tab, icon) = match key.as_str() {
                "showWorlds" => (
                    "世界",
                    if i.details.worlds.is_empty() {
                        "尚未生成".to_owned()
                    } else {
                        i.details.worlds.join("、")
                    },
                    "世界回退点",
                    Tab::Points,
                    Glyph::ArchiveRestore,
                ),
                "showBackups" => (
                    "最近备份",
                    match &i.backup {
                        Ok(Some(sec)) => chrono::DateTime::from_timestamp(*sec, 0).map_or_else(
                            || "时间无效".into(),
                            |v| {
                                v.with_timezone(&chrono::Local)
                                    .format("%Y-%m-%d %H:%M")
                                    .to_string()
                            },
                        ),
                        Ok(None) => "尚未备份".into(),
                        Err(e) => e.clone(),
                    },
                    "查看备份时间轴",
                    Tab::Backups,
                    Glyph::Archive,
                ),
                "showMaintenance" => (
                    "下次维护",
                    i.pending
                        .as_ref()
                        .map(|v| format!("{v} 项改动"))
                        .unwrap_or_else(|e| e.clone()),
                    "查看维护清单",
                    Tab::Changes,
                    Glyph::NotebookPen,
                ),
                _ => continue,
            };
            row = row.child(
                Button::new(label)
                    .ghost()
                    .p_0()
                    .flex_1()
                    .min_w_0()
                    .h(px(78.))
                    .rounded(px(12.))
                    .accessibility_label(label)
                    .tooltip(format!("{label}\n{k} · {v}"))
                    .child(
                        ui::column()
                            .gap_1()
                            .size_full()
                            .justify_center()
                            .px(px(15.))
                            .rounded(px(12.))
                            .bg(t.secondary)
                            .hover(|d| d.bg(t.button_hover))
                            .child(
                                ui::row()
                                    .child(ui::icon(icon).text_color(t.primary))
                                    .child(ui::note(k, cx).flex_1())
                                    .child(
                                        Icon::from(Glyph::ArrowUpRight)
                                            .size(px(14.))
                                            .text_color(t.muted_foreground),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(v),
                            ),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.goto(tab, cx))),
            );
        }
        row
    }

    fn recent_output(&self, cx: &Context<Self>) -> Div {
        let mut recent = ui::column().gap_1().child(
            ui::row()
                .justify_between()
                .child(ui::section("最近输出"))
                .child(
                    Button::new("overview-terminal")
                        .ghost()
                        .label("打开终端")
                        .icon(ui::icon(Glyph::Terminal))
                        .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Terminal, cx))),
                ),
        );
        if self.journal.lines.is_empty() {
            recent = recent.child(ui::note("本次管理会话还没有服务端输出。", cx).py_3());
        }
        let mut indices: Vec<_> = (0..self.journal.lines.len()).rev().take(3).collect();
        if let Some(warning) = self
            .journal
            .lines
            .iter()
            .rposition(|l| &*l.channel == "warning")
            && !indices.contains(&warning)
        {
            indices.push(warning);
        }
        for ix in indices {
            let line = &self.journal.lines[ix];
            let begin = ix.saturating_sub(2);
            let sample: Vec<_> = self
                .journal
                .lines
                .iter()
                .skip(begin)
                .take((ix + 3).min(self.journal.lines.len()) - begin)
                .cloned()
                .collect();
            recent = recent.child(
                Button::new(("recent-log", ix))
                    .ghost()
                    .p_0()
                    .w_full()
                    .accessibility_label(line.text.as_ref().to_owned())
                    .child(div().w_full().truncate().text_sm().child(line.styled()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.goto(Tab::Terminal, cx);
                        s.evidence = Some((sample.clone(), ix - begin));
                    })),
            );
        }
        recent
    }
}
