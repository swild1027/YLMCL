use super::*;
mod world_check;
impl Workspace {
    pub(super) fn overview(&self, cx: &Context<Self>) -> Div {
        let mut body = div().flex().flex_col().pt_3().gap_4();
        let (Some(i), Some(st)) = (&self.details, &self.status) else {
            return body.child(small(
                if self.read_error.is_some() {
                    "运行资料不可用"
                } else {
                    "正在读取运行资料…"
                },
                cx,
            ));
        };
        let offline = st.stopped();
        let expected = self.selected.clone();
        let generation = st.generation.clone();
        let needs_core = i.jar.is_none();
        let needs_java = i.java.is_none() && i.details.version.is_none();
        let mut gauges = div().flex_1().min_w_0().flex().items_center().gap_5();
        if offline {
            gauges = gauges.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_lg()
                            .child(if needs_core {
                                "还没选开服程序"
                            } else if needs_java {
                                "还没选 Java"
                            } else {
                                "等待开服"
                            }),
                    )
                    .child(small(
                        if needs_core {
                            "指定这台服使用的核心 JAR 后才能启动。"
                        } else if needs_java {
                            "未识别出游戏版本，需先指定 Java 运行环境。"
                        } else {
                            "开服后显示在线玩家数、TPS 和内存占用。"
                        },
                        cx,
                    )),
            )
        } else {
            let t = st.telemetry.as_ref();
            for (label, value) in [
                (
                    "在线玩家数",
                    t.and_then(|v| v.online_players).map(|v| v.to_string()),
                ),
                (
                    "实时 TPS",
                    t.and_then(|v| v.tps)
                        .filter(|v| *v >= 0.)
                        .map(|v| format!("{v:.1}")),
                ),
                (
                    "内存占用率",
                    t.and_then(|v| v.heap_percent)
                        .filter(|v| *v >= 0.)
                        .map(|v| format!("{v:.1}%")),
                ),
            ] {
                gauges = gauges.child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(small(label, cx))
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(value.unwrap_or_else(|| "—".into())),
                        ),
                )
            }
        }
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
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_5()
                .py_4()
                .rounded(px(8.))
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().secondary)
                .child(gauges)
                .child(
                    Button::new("power")
                        .when(offline, |b| b.primary())
                        .when(!offline, |b| b.danger())
                        .icon(Icon::from(if offline {
                            Glyph::Play
                        } else {
                            Glyph::Square
                        }))
                        .label(label)
                        .h(px(36.))
                        .disabled(
                            self.writing
                                || (!offline
                                    && !matches!(st.state.as_str(), "running" | "starting"))
                                || (offline && i.lineage.is_some() && !self.reviewed),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.power(expected.as_deref(), offline, generation.as_deref(), cx)
                        })),
                )
                .child(
                    Button::new("refresh-status")
                        .outline()
                        .label("刷新状态")
                        .h(px(36.))
                        .disabled(self.writing)
                        .on_click(
                            cx.listener(|s, _, _, cx| s.reload_fleet(s.selected.clone(), cx)),
                        ),
                ),
        );
        if i.lineage.is_some() {
            body = body.child(
                Checkbox::new("external-review")
                    .label("已核对插件数据库、外部连接和路径与正式服隔离")
                    .checked(self.reviewed)
                    .on_click(cx.listener(|s, value, _, cx| {
                        s.reviewed = *value;
                        cx.notify()
                    })),
            )
        }
        let mut facts = div()
            .w(relative(0.44))
            .min_w_0()
            .flex()
            .flex_col()
            .child(section("世界与维护", cx).pb_3());
        for key in &i.sections {
            let (k, v) = match key.as_str() {
                "showWorlds" => (
                    "世界",
                    if i.details.worlds.is_empty() {
                        "尚未生成".into()
                    } else {
                        i.details.worlds.join("、")
                    },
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
                ),
                "showMaintenance" => (
                    "下次维护",
                    i.pending
                        .as_ref()
                        .map(|v| format!("{v} 项改动"))
                        .unwrap_or_else(|e| e.clone()),
                ),
                _ => continue,
            };
            let target = match key.as_str() {
                "showWorlds" => Some((Tab::Points, "世界回退点")),
                "showBackups" => Some((Tab::Backups, "查看备份时间轴")),
                "showMaintenance" => Some((Tab::Changes, "查看维护清单")),
                _ => None,
            };
            if let Some((tab, label)) = target {
                facts = facts.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(pair(k, v, cx).flex_1())
                        .child(
                            Button::new(label)
                                .ghost()
                                .label(label)
                                .on_click(cx.listener(move |s, _, _, cx| s.goto(tab, cx))),
                        ),
                )
            } else {
                facts = facts.child(pair(k, v, cx));
            }
        }
        if let Some(r) = self.selected_row() {
            facts = facts.child(pair("目录", r.root.trim_start_matches(r"\\?\").into(), cx))
        }
        if let Some(lineage) = &i.lineage {
            let backup = lineage["backupId"].as_str().unwrap_or("未能读取来源备份");
            let source = lineage["source"].as_str().and_then(|id| {
                self.rows
                    .iter()
                    .find(|row| row.id == id && row.provider.is_none())
            });
            facts = facts.child(
                div()
                    .flex()
                    .flex_col()
                    .pt_4()
                    .child(section("这份副本从哪里来", cx).pb_2())
                    .child(pair(
                        "原正式服",
                        source.map_or("不在当前清单中", |row| &row.name).to_owned(),
                        cx,
                    ))
                    .child(pair("来源备份", backup.to_owned(), cx))
                    .child(self.trial_run_block(st, cx)),
            );
        }
        let mut recent = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(section("最近的服务端输出", cx).pb_3());
        if self.journal.lines.is_empty() {
            recent = recent.child(small("本次管理会话还没有服务端输出。", cx))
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
        body.child(
            div()
                .flex()
                .items_start()
                .gap_5()
                .child(facts)
                .child(recent),
        ).child(self.linked_clients_overview(i, st, cx))
    }
}
