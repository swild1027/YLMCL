use super::*;

pub(super) fn environment(p: &Point) -> String {
    let items = &p.record.origin.components;
    if items.is_empty() {
        return "未记录游戏版本".into();
    }
    items
        .iter()
        .map(|(key, value)| format!("{} {value}", if key == "game" { "Minecraft" } else { key }))
        .collect::<Vec<_>>()
        .join(" · ")
}

impl Panel {
    fn entry(&self, p: &Point, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let event = p.record.event.clone();
        let active = self.selected.as_ref() == Some(&event);
        let o = &p.record.origin;
        let name = if o.title.trim().is_empty() {
            o.folder.clone()
        } else {
            o.title.clone()
        };
        let desc = if p.record.note.is_empty() {
            format!("{} · {}", o.instance_name, o.folder)
        } else {
            p.record.note.clone()
        };
        let timestamp = date(p);
        let hint = format!(
            "{name}\n{} · {}\n{timestamp}\n{desc}",
            o.instance_name, o.folder
        );
        div().h(px(80.)).w_full().py(px(2.)).px_1().child(
            Button::new(SharedString::from(format!("world-point-{event}")))
                .ghost()
                .toggled(active)
                .tooltip(hint.clone())
                .accessibility_label(hint)
                .disabled(self.busy)
                .w_full()
                .h_full()
                .min_w_0()
                .rounded(px(9.))
                .px_2()
                .when(active, |b| b.bg(t.accent))
                .justify_start()
                .child(
                    ui::row()
                        .w_full()
                        .gap_2()
                        .child(
                            ui::icon(if active { Glyph::Check } else { Glyph::Clock }).text_color(
                                if active {
                                    t.primary
                                } else {
                                    t.muted_foreground
                                },
                            ),
                        )
                        .child(
                            ui::column()
                                .gap_0()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .w_full()
                                        .truncate()
                                        .child(name),
                                )
                                .child(ui::note(timestamp, cx).w_full().truncate())
                                .child(ui::note(desc, cx).w_full().truncate()),
                        ),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    if s.busy || s.confirm.is_some() {
                        return;
                    }
                    s.selected = Some(event.clone());
                    s.reset_feedback();
                    cx.notify()
                })),
        )
    }

    fn selected_record(&self, c: &Catalog, p: &Point, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let o = &p.record.origin;
        let title = if o.title.trim().is_empty() {
            o.folder.as_str()
        } else {
            &o.title
        };
        let mut panel = ui::panel(cx)
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_2()
            .child(
                ui::row()
                    .w_full()
                    .child(ui::section(title.to_owned()).flex_1().truncate())
                    .child(ui::tag(
                        match &p.record.evidence {
                            history::Evidence::OfflineWorldV1 => "手动备份",
                            history::Evidence::ArchiveV1(v) if v.automatic.is_some() => "自动收录",
                            history::Evidence::ArchiveV1(_) => "外部备份",
                        },
                        t.primary,
                    )),
            )
            .child(ui::note(
                format!("{}  ·  {}", date(p), bytes(p.record.logical)),
                cx,
            ))
            .child(div().child(format!("{} · 文件夹 {}", o.instance_name, o.folder)))
            .child(ui::note(environment(p), cx));
        if !p.record.note.is_empty() {
            panel = panel.child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(p.record.note.clone()),
            )
        }
        let restore = single(p) && self.can_restore(cx);
        let extract = self
            .action(Action::Extract, "提取到文件夹…", Glyph::FolderOpen, cx)
            .tooltip("选择位置后新建 Recovered-World 文件夹，取回这份备份的完整文件");
        if restore {
            panel = panel.child(
                row()
                    .child(
                        self.action(Action::Restore, "恢复这份进度", Glyph::ArchiveRestore, cx)
                            .primary()
                            .tooltip("选择一份游戏并新增存档，也可以连同游戏环境一起复制。"),
                    )
                    .child(extract.outline()),
            );
        } else {
            panel = panel
                .child(ui::note(
                    if !single(p) {
                        "这份备份包含多个世界。请先提取完整文件，再从「世界存档」导入所需的世界。"
                    } else if self.external.server.is_some() {
                        "这里只提取文件。要回退本机服务器，请到服主端的备份页操作。"
                    } else {
                        "游戏库里没有可选游戏。仍可先提取世界文件，以后再导入游戏。"
                    },
                    cx,
                ))
                .child(row().child(extract.primary()));
        }
        let footer = row().child(
            Button::new("history-details")
                .outline()
                .icon(ui::icon(if self.details {
                    Glyph::ChevronDown
                } else {
                    Glyph::ChevronRight
                }))
                .label("备份详情")
                .on_click(cx.listener(|s, _, _, cx| {
                    s.details = !s.details;
                    cx.notify()
                })),
        );
        panel = panel.child(footer);
        if self.details {
            if self.source().is_some() && single(p) {
                panel = panel.child(
                    row().child(
                        self.action(
                            Action::Continue,
                            "把当前进度接到这份记录后面",
                            Glyph::Plus,
                            cx,
                        )
                        .outline()
                        .tooltip("只添加新备份，原来的进度保留。请先核对两个世界是否相关。"),
                    ),
                );
            }
            let copies = c
                .points
                .iter()
                .filter(|v| Scope::Copy.includes(&p.record, &v.record))
                .count();
            panel=panel.child(ui::note(format!("此副本有 {copies} 份备份。本次 {} 个文件，新增数据 {}。文件已核对，不保证所有游戏版本都能打开。",p.record.files,bytes(p.packed)),cx));
            if let Some(old) = o
                .parent
                .as_ref()
                .and_then(|id| c.points.iter().find(|v| &v.record.event == id))
            {
                panel = panel.child(ui::note(
                    format!("接续自「{}」 · {}", old.record.origin.title, date(old)),
                    cx,
                ));
            }
            if let Some(play) = o
                .last_played
                .and_then(chrono::DateTime::from_timestamp_millis)
            {
                panel = panel.child(ui::note(
                    format!(
                        "上次游玩  {}",
                        play.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")
                    ),
                    cx,
                ));
            }
            panel = panel.child(ui::note(format!("副本编号  {}", o.copy_id), cx));
            match &p.record.evidence {
                history::Evidence::OfflineWorldV1 => {
                    panel = panel.child(ui::note("时间为备份创建时间。仅包含当时的世界目录。", cx))
                }
                history::Evidence::ArchiveV1(v) => {
                    panel = panel
                        .child(ui::note(external::details(v), cx))
                        .child(ui::note(
                            "列表按收录时间排序。提取会保留完整归档，恢复到游戏只取其中的世界。",
                            cx,
                        ));
                    if let Some(src) = &v.automatic {
                        panel = panel.child(ui::note(
                            format!(
                                "原 ZIP {} · {}",
                                bytes(src.bytes),
                                if self.cycle.as_ref().is_some_and(|c| c.pinned(p)) {
                                    "已固定"
                                } else {
                                    "未固定"
                                }
                            ),
                            cx,
                        ))
                    }
                }
            }
        }
        panel
    }
    pub(super) fn records(
        &self,
        mut d: Stateful<Div>,
        repo: &Store,
        c: &Catalog,
        w: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let mut header = row()
            .child(ui::section(format!("{} 份备份", c.points.len())))
            .when(c.points.len() > 1, |r| {
                r.child(
                    Button::new("history-filter")
                        .outline()
                        .label(if self.show_scope {
                            "收起筛选"
                        } else {
                            match self.scope {
                                Scope::All => "筛选",
                                Scope::World => "同一世界",
                                Scope::Copy => "同一副本",
                            }
                        })
                        .icon(ui::icon(if self.show_scope {
                            Glyph::ChevronDown
                        } else {
                            Glyph::SlidersHorizontal
                        }))
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.show_scope = !s.show_scope;
                            cx.notify()
                        })),
                )
            })
            .child(div().flex_1());
        if let Some(world) = self.world.as_ref().filter(|_| self.source().is_some()) {
            header = header.child(
                self.action(Action::Save, "备份当前世界", Glyph::Archive, cx)
                    .when(c.points.is_empty(), |b| b.primary())
                    .when(!c.points.is_empty(), |b| b.outline())
                    .tooltip(format!(
                        "保存「{}」现在的进度，不会覆盖已有记录。",
                        world.title().unwrap_or_default()
                    )),
            );
        }
        header = header
            .child(
                Button::new("history-tools")
                    .outline()
                    .icon(ui::icon(Glyph::Settings2))
                    .label(if self.tools {
                        "收起管理"
                    } else {
                        "管理备份库"
                    })
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.tools = !s.tools;
                        cx.notify()
                    })),
            )
            .child(
                Button::new("history-switch")
                    .outline()
                    .label("切换备份库")
                    .disabled(self.busy)
                    .tooltip("关闭当前备份库。下次打开需要重新输入口令。")
                    .on_click(cx.listener(|s, _, w, cx| s.switch_store(w, cx))),
            );
        d = d.child(header);
        if self.tools {
            let mut buttons = row()
                .child(
                    self.action(Action::Check, "校验全部备份", Glyph::ShieldCheck, cx)
                        .tooltip("逐一读取并核对文件，大型备份库可能需要较长时间。"),
                )
                .child(self.action(Action::Export, "复制整个库…", Glyph::FolderInput, cx));
            if self.cycle.is_some() {
                buttons = buttons.child(
                    Button::new("history-management")
                        .outline()
                        .label("自动收录与空间管理")
                        .icon(ui::icon(Glyph::Settings2))
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.managing = true;
                            s.reset_feedback();
                            cx.notify()
                        })),
                );
            }
            d = d.child(
                ui::panel(cx)
                    .p_3()
                    .gap_2()
                    .child(ui::note(format!("备份库共占用 {}", bytes(c.bytes)), cx))
                    .child(self.location_line(repo.path(), cx))
                    .child(buttons),
            );
        }
        if let Some(cycle) = self.cycle.as_ref().filter(|v| !v.report.is_empty()) {
            d = d.child(ui::note(cycle.report.clone(), cx))
        }
        if self.external.server.is_some() {
            d = d.child(ui::note(
                "这是独立的世界备份库。服务器回档和整服备份仍在服主端管理。",
                cx,
            ));
        }
        if c.points.is_empty() {
            return d.child(ui::panel(cx).gap_1().child(ui::section("备份库已打开，还没有备份")).child(ui::note(
              if self.source().is_some(){"点击「备份当前世界」保存第一份进度。"}
              else if self.external.server.is_some(){"可以从「其他工具的备份」中添加一份完整备份。"}
              else{"请到游戏的「世界存档」选择要备份的世界，或从「其他工具的备份」添加已有备份。"},cx)));
        }
        if self.show_scope && c.points.len() > 1 {
            let mut scopes = row();
            for (scope, label, tip) in [
                (Scope::All, "全部", "查看这个库中的所有备份"),
                (
                    Scope::World,
                    "同一世界",
                    "只看明确关联的同一世界，包括不同副本",
                ),
                (
                    Scope::Copy,
                    "同一副本",
                    "只看所选存档副本的进度，不包含其他分支",
                ),
            ] {
                scopes = scopes.child(
                    Button::new(label)
                        .outline()
                        .label(label)
                        .tooltip(tip)
                        .toggled(self.scope == scope)
                        .when(self.scope == scope, |b| b.bg(cx.theme().accent))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.scope = scope;
                            s.filter(cx);
                            s.reset_feedback();
                            cx.notify()
                        })),
                );
            }
            if !c.points.is_empty() {
                scopes = scopes.child(
                    div().flex_1().min_w(px(180.)).child(
                        Input::new(&self.query)
                            .id("history-search")
                            .aria_label("查找备份")
                            .prefix(ui::icon(Glyph::Search))
                            .disabled(self.busy),
                    ),
                );
            }
            d = d.child(scopes);
        } else if !self.query.read(cx).value().trim().is_empty() {
            d = d.child(
                row()
                    .child(
                        ui::note(format!("搜索「{}」", self.query.read(cx).value()), cx)
                            .flex_1()
                            .truncate(),
                    )
                    .child(
                        Button::new("history-clear-search")
                            .outline()
                            .label("清空搜索")
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.query.update(cx, |q, cx| q.set_value("", w, cx))
                            })),
                    ),
            );
        }
        let n = self.matches.len();
        if n == 0 {
            return d.child(
                row().child("没有符合条件的备份").child(
                    Button::new("history-all")
                        .outline()
                        .label("查看全部")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.scope = Scope::All;
                            s.query.update(cx, |q, cx| q.set_value("", w, cx));
                            s.filter(cx);
                            cx.notify()
                        })),
                ),
            );
        }
        let list = uniform_list(
            "backup-timeline",
            n,
            cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| {
                        s.matches
                            .get(i)
                            .and_then(|r| s.catalog.as_ref()?.points.get(*r))
                    })
                    .map(|p| s.entry(p, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.timeline)
        .w(relative(0.40))
        .h(px(80.
            * n.min(if w.viewport_size().height < px(730.) {
                3
            } else {
                4
            }) as f32));
        let present = self.visible_point();
        let info = if let Some(point) = present {
            self.selected_record(c, point, cx)
        } else {
            ui::panel(cx)
                .flex_1()
                .child(ui::note("选择左侧的一份备份，查看内容和恢复方式。", cx))
        };
        d.child(
            div()
                .flex()
                .gap_3()
                .items_start()
                .w_full()
                .child(list)
                .child(info),
        )
    }
}
