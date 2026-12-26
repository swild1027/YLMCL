use super::*;
use crate::ui;
mod world_check;

impl Workspace {
    pub(super) fn overview(&self, width: f32, height: f32, cx: &Context<Self>) -> Div {
        let wide = width >= 1130.;
        let mut body = ui::column()
            .gap(px(if height >= 760. { 24. } else { 16. }))
            .pb_3();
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
        body = body.child(self.power_panel(i, st, width, height, cx));
        if let Some(lineage) = &i.lineage {
            let backup = lineage["backupId"].as_str().unwrap_or("没有来源编号");
            let stamp = backup_time(backup).unwrap_or_else(|| "查看备份编号".to_owned());
            let source = lineage["source"].as_str().and_then(|id| {
                self.rows
                    .iter()
                    .find(|r| r.id == id && r.provider.is_none())
            });
            let label = source.map_or_else(|| "原服务器不在清单中".into(), ServerRow::caption);
            let when = lineage["preparedAt"]
                .as_u64()
                .map(|t| {
                    format!(
                        "\n副本创建于 {}",
                        crate::diagnostics::time(t.saturating_mul(1000))
                    )
                })
                .unwrap_or_default();
            let hint = format!(
                "原服务器  {}\n备份编号  {}{when}",
                source.map_or("无法读取位置", |s| display_path(&s.root)),
                backup
            );
            body = body.child(
                ui::panel(cx)
                    .px_4()
                    .py_3()
                    .gap_3()
                    .child(
                        ui::row()
                            .w_full()
                            .gap_3()
                            .child(ui::icon(Glyph::Box).text_color(cx.theme().primary))
                            .child(ui::section("副本来源"))
                            .child(
                                Button::new("trial-source")
                                    .ghost()
                                    .h(px(30.))
                                    .flex_1()
                                    .min_w_0()
                                    .justify_start()
                                    .accessibility_label(format!(
                                        "原服务器 {label} · 来源备份 {stamp}"
                                    ))
                                    .tooltip(hint)
                                    .child(
                                        ui::row()
                                            .w_full()
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(label),
                                            )
                                            .child(div().flex_1())
                                            .child(ui::icon(Glyph::Archive))
                                            .child(small(stamp, cx)),
                                    ),
                            ),
                    )
                    .child(div().w_full().h(px(1.)).bg(cx.theme().border))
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
        let links = self.linked_clients_overview(i, st, cx);
        if i.sections.is_empty() {
            body = body.child(links)
        } else {
            body = body.child(
                div()
                    .flex()
                    .w_full()
                    .items_start()
                    .gap(px(if wide { 32. } else { 21. }))
                    .child(links.w(relative(if wide { 0.56 } else { 0.568 })))
                    .child(self.world_links(i, cx).flex_1()),
            );
        }
        body.child(self.recent_output(cx))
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

    fn power_panel(
        &self,
        i: &ContextInfo,
        st: &Status,
        width: f32,
        height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let offline = st.stopped();
        let expected = self.selected.clone();
        let mcdr_target=self.selected.clone().unwrap_or_default();
        let mcdr=st.mcdr.as_ref();
        let disconnected=mcdr.is_some_and(|m|!m.connected);
        let can_pair=i.details.mcdr_parent && i.lineage.is_none() && mcdr.is_none();
        let generation = st.generation.clone();
        let needs_core = i.jar.is_none();
        let needs_java = i.java.is_none() && i.details.version.is_none();
        let label = if disconnected {
            "连接 MCDR"
        } else if offline && mcdr.is_some() {
            "通过 MCDR 开服"
        } else if offline && can_pair && needs_core {
            "连接 MCDR"
        } else if offline {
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
            || (!offline && !disconnected && !matches!(st.state.as_str(), "running" | "starting"))
            || (offline && i.lineage.is_some() && !self.reviewed);
        let action = Button::new("power")
            .when((offline || disconnected) && !disabled, |b| {
                b.primary().bg(rgb(0xffbf7c)).text_color(rgb(0x301d0d))
            })
            .when(!offline && !disconnected && !disabled, |b| {
                b.ghost().bg(rgb(0x263341)).text_color(white())
            })
            .when(disabled, |b| {
                b.ghost().bg(rgb(0x26313f)).text_color(rgb(0x9aabbd))
            })
            .icon(ui::icon(if disconnected || (offline && can_pair && needs_core) { Glyph::Terminal } else if offline { Glyph::Play } else { Glyph::Square }))
            .label(label)
            .h(px(44.))
            .px_5()
            .rounded(px(10.))
            .disabled(disabled)
            .tooltip(if disconnected || (offline && can_pair && needs_core) {
                "查看 MCDR 目录、连接插件和启动方式。"
            } else if offline && mcdr.is_some() {
                "先核对工作目录，再请已连接的 MCDR 启动游戏。"
            } else if offline && i.lineage.is_some() && !self.reviewed {
                "测试副本可能仍连接正式服的数据。先核对下方的隔离选项。"
            } else if offline {
                if needs_core || needs_java {
                    "打开启动配置，选择可信的本机文件。"
                } else {
                    "只启动当前选中的服务器。服务端报告就绪后才能从这里连接。"
                }
            } else {
                "请求当前进程保存并正常停服。等停服完成后再进行维护。"
            })
            .on_click(cx.listener(move |s, _, w, cx| {
                if can_pair && needs_core && offline {
                    s.open_mcdr(expected.as_deref().unwrap_or_default(),w,cx);
                } else {
                    s.power(expected.as_deref(), offline, generation.as_deref(), cx)
                }
            }));
        let Some(row) = self.selected_row() else {
            return div();
        };
        let small = width < 1080. || height < 700.;
        let status = match st.state.as_str() {
            "running" => 0x7ee6bc,
            "failed" => 0xff8b89,
            "stopped" => 0xb8c6d5,
            _ => 0xffbd73,
        };
        let outline = rgb(0xa6b7cb);
        let active = st.state == "running";
        let trial = i.lineage.is_some();
        let title = row.caption();
        let mut words = ui::column()
            .relative()
            .gap(px(if small { 6. } else { 10. }))
            .child(
                ui::row()
                    .gap_3()
                    .child(
                        ui::row()
                            .text_size(px(14.))
                            .text_color(rgb(status))
                            .child(div().rounded_full().size(px(7.)).bg(rgb(status)))
                            .child(st.label().to_owned()),
                    )
                    .child(div().w(px(1.)).h(px(13.)).bg(outline.opacity(0.5)))
                    .child(
                        div()
                            .text_sm()
                            .text_color(if trial { rgb(0xffbe7b) } else { outline })
                            .child(if mcdr.is_some() {
                                "MCDR"
                            } else if trial {
                                "本机测试副本"
                            } else {
                                "本机正式服"
                            }),
                    ),
            )
            .child(
                Button::new("overview")
                    .ghost()
                    .p_0()
                    .justify_start()
                    .w_full()
                    .h(px(if small { 43. } else { 58. }))
                    .accessibility_label(format!("{} · 运行概况", title))
                    .tooltip(format!("{}\n{}", row.name, display_path(&row.root)))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(if small { 32. } else { 41. }))
                            .line_height(px(if small { 42. } else { 54. }))
                            .font_weight(FontWeight::BOLD)
                            .text_color(white())
                            .child(title),
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Overview, cx))),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(if small { 14. } else { 15. }))
                    .text_color(rgb(0xc4d3e0))
                    .child(self.run_label(i)),
            );
        let instruction = if let Some(bridge)=mcdr {
            if disconnected {
                Some(bridge.message.as_deref().unwrap_or(if bridge.owned {"正在等待本机 MCDR。若一直未连接，请查看其控制台。"} else {"可连接已有的 MCDR，也可选择 Python 打开。"}))
            } else if offline {
                Some("已连接，开服时将使用 MCDR 的启动配置。")
            } else if st.state=="starting" {
                Some("MCDR 正在等待游戏就绪。")
            } else {None}
        } else if can_pair && offline {
            Some("发现外层 MCDR。连接后可保留原有插件与权限。")
        } else if offline && trial && !self.reviewed {
            Some("启动前，请确认下方副本与正式服的外部数据已隔离。")
        } else if offline && needs_core {
            Some("指定要启动的核心 JAR 后即可开服。")
        } else if offline && needs_java {
            Some("未识别出游戏版本，请指定 Java。")
        } else if st.state == "failed" {
            Some("上次运行异常退出。到终端查看输出后再决定是否重试。")
        } else if st.state == "starting" {
            Some("正在等待服务端就绪，终端可查看进度。")
        } else if st.state == "stopping" {
            Some("请等待服务器离线后再移动或替换文件。")
        } else {
            None
        };
        words = words.children(instruction.map(|msg| ui::note(msg.to_owned(), cx).text_color(rgb(0xffce93))));
        let actions = ui::row()
            .gap_3()
            .mt(px(if small { 8. } else { 16. }))
            .flex_wrap()
            .child(action)
            .when((mcdr.is_some() && !disconnected) || (can_pair && !needs_core && offline), |row| {
                row.child(Button::new("mcdr-manage").outline()
                    .label(if mcdr.is_some() {"MCDR 连接"}else{"连接 MCDR"})
                    .disabled(self.writing).h(px(42.))
                    .on_click(cx.listener(move |s,_,w,cx|s.open_mcdr(&mcdr_target,w,cx))))
            })
            .child(
                Button::new("overview-setup")
                    .ghost()
                    .icon(ui::icon(Glyph::SlidersHorizontal))
                    .label("启动配置")
                    .tooltip("查看开服程序、Java 与下次启动的内存选项")
                    .disabled(self.writing)
                    .text_color(white())
                    .bg(rgb(0x223141))
                    .h(px(42.))
                    .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Setup, cx))),
            )
            .child(
                self.refresh_button(cx)
                    .text_color(rgb(0xc1cfe1))
                    .bg(rgb(0x223141).opacity(0.49)),
            );
        let deck = super::console_stage(&self.core, width, height, words.child(actions));
        if !active {
            return deck;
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
        let mut gauges = ui::row().gap_4().flex_1();
        if readings.iter().all(|(_, v)| v.is_none()) {
            gauges = gauges.child(ui::note(if mcdr.is_some(){
                "MCDR 连接提供实时状态和控制台。玩家列表可在「玩家」中查询。"
            }else{"服务端尚未上报玩家数、TPS 和堆内存。"}, cx));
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
        ui::column()
            .gap_2()
            .child(deck)
            .child(ui::row().px_3().py_1().child(gauges).child(ui::explain(
                "metrics-help",
                "运行指标",
                "TPS 是服务端每秒处理的游戏刻数。堆内存只显示 Java 堆的使用比例。",
                "数据来自服务端上报。缺少某项指标时无法据此判断在线人数或运行质量。",
                cx,
            )))
    }

    fn world_links(&self, i: &ContextInfo, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let mut row = ui::column()
            .gap_0()
            .child(ui::row().h(px(36.)).child(ui::section("世界与维护")));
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
                    .w_full()
                    .p_0()
                    .h(px(52.))
                    .accessibility_label(label)
                    .tooltip(format!("{label}\n{k} · {v}"))
                    .child(
                        ui::row()
                            .w_full()
                            .h_full()
                            .gap_2()
                            .border_b_1()
                            .border_color(t.border.opacity(0.66))
                            .child(ui::icon(icon).text_color(t.primary))
                            .child(ui::note(k, cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_right()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(v),
                            )
                            .child(
                                Icon::from(Glyph::ChevronRight)
                                    .size(px(15.))
                                    .text_color(t.muted_foreground),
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
            recent = recent.child(ui::note("本次会话还没有服务端输出。", cx));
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
