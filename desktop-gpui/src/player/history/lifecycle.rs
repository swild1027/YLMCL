use super::*;
use gpui_kit::component::checkbox::Checkbox;

#[derive(Clone, Copy)]
enum Operation {
    Subscribe(bool),
    Toggle(usize),
    Forget(usize),
    Pin,
    Run,
    Preview(usize),
    Apply,
    Back,
}
impl Panel {
    fn manage(&mut self, op: Operation, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (Some(store), Some(mut cycle), Some(catalog)) = (
            self.store.clone(),
            self.cycle.clone(),
            self.catalog.as_ref(),
        ) else {
            return;
        };
        self.message = None;
        self.top();
        match op {
            Operation::Back => {
                if self.review.take().is_none() {
                    self.managing = false;
                    self.lineage.clear();
                    self.lineage_page = 0;
                }
                cx.notify();
                return;
            }
            Operation::Preview(keep) => {
                if self.lineage.is_empty() || keep == usize::MAX {
                    self.review = Some(cycle.preview(catalog, keep));
                } else {
                    match cycle.preview_lineage(catalog, keep, &self.lineage) {
                        Ok(review) => self.review = Some(review),
                        Err(e) => self.message = Some(Err(e)),
                    }
                }
                cx.notify();
                return;
            }
            _ => {}
        }
        let prompt = if matches!(op, Operation::Subscribe(_)) {
            Some(cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("选择只存放完整备份 ZIP 的文件夹".into()),
            }))
        } else {
            None
        };
        let review = self.review.take();
        let selected = self.visible_point().cloned();
        let files = self.files.clone();
        self.busy = true;
        self.progress = Some(match op {
            Operation::Run | Operation::Subscribe(_) => "正在检查备份来源…",
            Operation::Apply => "正在整理并重新检查备份库，请不要移动文件…",
            _ => "正在保存备份库设置…",
        });
        cx.spawn(async move |view, cx| {
            let job = async move {
                let mut path = None;
                if let Some(rx) = prompt {
                    path = rx
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?
                        .and_then(|v| v.into_iter().next());
                    if path.is_none() {
                        return Ok(None);
                    }
                }
                files
                    .run(move || {
                        cycle.report.clear();
                        let mut updated = None;
                        let result = match op {
                            Operation::Subscribe(generic) => cycle
                                .subscribe(&store, &path.unwrap(), generic)
                                .and_then(|_| {
                                    cycle.turn_catalog(&store).map(|c| updated = Some(c))
                                }),
                            Operation::Toggle(i) => cycle.toggle(&store, i),
                            Operation::Forget(i) => cycle.forget_source(&store, i),
                            Operation::Pin => selected
                                .as_ref()
                                .ok_or("未选择记录".to_string())
                                .and_then(|p| cycle.pin(&store, p)),
                            Operation::Run => cycle.turn_catalog(&store).map(|c| updated = Some(c)),
                            Operation::Apply => review
                                .as_ref()
                                .ok_or("请重新预览".to_string())
                                .and_then(|r| cycle.apply(&store, r)),
                            _ => unreachable!(),
                        };
                        Ok::<_, String>(Some((
                            cycle,
                            match updated {
                                Some(c) => c,
                                None => store.catalog()?,
                            },
                            result,
                        )))
                    })
                    .await?
            }
            .await;
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                s.progress = None;
                match job {
                    Ok(Some((cycle, catalog, result))) => {
                        s.cycle = Some(cycle);
                        s.lineage.clear();
                        s.lineage_page = 0;
                        if !catalog
                            .points
                            .iter()
                            .any(|p| Some(&p.record.event) == s.selected.as_ref())
                        {
                            s.selected = None;
                            s.scope = Scope::All;
                        }
                        s.catalog = Some(catalog);
                        s.filter(cx);
                        s.message = match result {
                            Err(e) => Some(Err(e)),
                            Ok(()) => match op {
                                Operation::Forget(_) => {
                                    Some(Ok("已移除来源，存入库里的备份全部保留。".into()))
                                }
                                Operation::Toggle(_) => {
                                    Some(Ok("已更新这个文件夹的收录设置。".into()))
                                }
                                Operation::Pin => Some(Ok("已更新这份备份的保留设置。".into())),
                                _ => None,
                            },
                        };
                    }
                    Ok(None) => {}
                    Err(e) => s.message = Some(Err(e)),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn cycle_button(
        &self,
        id: &'static str,
        label: &'static str,
        op: Operation,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .label(label)
            .disabled(self.busy)
            .on_click(cx.listener(move |s, _, _, cx| s.manage(op, cx)))
    }
    fn cleanup_preview(
        &self,
        mut d: Div,
        cycle: &Cycle,
        review: &Review,
        cx: &Context<Self>,
    ) -> Div {
        if review.space_only() {
            return d.child(ui::section("只清理闲置数据"))
                .child(ui::note("保留所有备份，只清理库中已经没有备份会用到的数据。整理时请暂停其他工具对这个备份库的读写。",cx))
                .child(row().child(self.cycle_button("cycle-apply","确认清理闲置数据",Operation::Apply,cx).primary()));
        }
        if let Some(n) = review.confirmed_count() {
            d = d.child(ui::note(
                format!("把勾选的 {n} 份备份当作同一存档的进度。其余备份不参与整理。"),
                cx,
            ));
        }
        if review.points.is_empty() {
            return d.child(ui::section("没有需要移除的备份")).child(ui::note(
                "没有超过保留数量的备份，或无法确认它们来自同一份存档。什么都没有改动。",
                cx,
            ));
        }
        let count = review.points.len();
        d = d.child(ui::section(format!(
            "将永久移除以下 {count} 份自动收录的备份"
        )));
        for p in &review.points {
            let source = cycle
                .retention_feed(p)
                .map(|f| crate::java::path_text(&f.folder))
                .unwrap_or_default();
            let id = p.record.event.clone();
            d = d.child(
                ui::panel(cx)
                    .gap_1()
                    .p_3()
                    .child(
                        row()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(p.record.origin.title.clone()),
                            )
                            .child(ui::note(retention_date(p), cx)),
                    )
                    .child(ui::note(
                        format!("{} · {}", p.record.note, bytes(p.record.logical)),
                        cx,
                    ))
                    .child(
                        ui::note(source, cx)
                            .id(SharedString::from(format!("remove-{id}")))
                            .tooltip(move |w, cx| {
                                component::tooltip::Tooltip::new(format!("备份编号 {id}"))
                                    .build(w, cx)
                            }),
                    ),
            );
        }
        d.child(ui::message("移除后无法撤销，即使后续空间整理中断也无法恢复。请先另存重要进度，暂停其他工具对这个备份库的读写。外部 ZIP 不受影响。",true,cx))
            .child(row().child(self.cycle_button("cycle-apply","永久移除以上备份并整理",Operation::Apply,cx).danger()))
    }
    fn feeds(&self, cycle: &Cycle, cx: &Context<Self>) -> Div {
        use Operation::*;
        let mut block = ui::panel(cx)
            .gap_2()
            .p_4()
            .child(
                row()
                    .child(ui::section("自动收录"))
                    .child(div().flex_1())
                    .child(
                        Button::new("toggle-history-sources")
                            .outline()
                            .label(if self.show_sources {
                                "收起来源选项"
                            } else {
                                "添加备份来源"
                            })
                            .icon(ui::icon(if self.show_sources {
                                Glyph::ChevronDown
                            } else {
                                Glyph::ChevronRight
                            }))
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.show_sources = !s.show_sources;
                                cx.notify()
                            })),
                    ),
            )
            .child(ui::note(
                "解锁备份库时，把其他工具保存好的完整 ZIP 收进来。不会替你在游戏里保存进度。",
                cx,
            ));
        if self.show_sources {
            block=block.child(ui::note("只选择可信的完整备份文件夹，里面的个人资料也会复制。不要选择增量、差异或混合备份。",cx))
                .child(row().child(self.cycle_button("cycle-index","选择 FTB 备份文件夹…",Subscribe(false),cx).outline())
                    .child(ui::note("只收录 FTB Backups 2 或 3 标记为成功的备份。",cx)))
                .child(row().child(self.cycle_button("cycle-generic","选择普通 ZIP 文件夹…",Subscribe(true),cx).outline())
                    .child(ui::note("没有索引时，需间隔至少两分钟检查两次。文件不变仍不能保证完整。",cx)))
                .child(ui::note("添加来源或解锁时一次只检查一个来源，最多 4 份。原工具已删掉的文件无法补收。",cx));
        }
        for (i, f) in cycle.feeds().iter().enumerate() {
            let kind = if f.generic { "完整 ZIP" } else { "FTB" };
            let state = if f.enabled { "已启用" } else { "已暂停" };
            let path = crate::java::path_text(&f.folder);
            block = block.child(
                ui::row()
                    .gap_2()
                    .child(
                        ui::column()
                            .min_w_0()
                            .flex_1()
                            .gap_0()
                            .child(format!("{kind} · {state}"))
                            .child(
                                ui::note(ui::short_path(&path), cx)
                                    .id(SharedString::from(format!("feed-folder-{i}")))
                                    .truncate()
                                    .tooltip(move |w, cx| {
                                        component::tooltip::Tooltip::new(path.clone()).build(w, cx)
                                    }),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("feed-{i}")))
                            .outline()
                            .label(if f.enabled { "暂停" } else { "恢复收录" })
                            .disabled(self.busy)
                            .on_click(cx.listener(move |s, _, _, cx| s.manage(Toggle(i), cx))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("forget-feed-{i}")))
                            .outline()
                            .label("移除来源")
                            .tooltip("请先暂停收录。移除来源不会删除备份。")
                            .disabled(self.busy || f.enabled)
                            .on_click(cx.listener(move |s, _, _, cx| s.manage(Forget(i), cx))),
                    ),
            );
        }
        if !cycle.feeds().is_empty() {
            block = block.child(
                row().child(
                    self.cycle_button("cycle-run", "检查下一批备份", Run, cx)
                        .outline()
                        .disabled(self.busy || !cycle.feeds().iter().any(|f| f.enabled)),
                ),
            );
        }
        block
    }
    pub(super) fn lifecycle(&self, cycle: &Cycle, c: &Catalog, cx: &Context<Self>) -> Div {
        use Operation::*;
        let button = |id, label, op| self.cycle_button(id, label, op, cx).outline();
        let mut d = ui::column().gap_3().child(
            row().child(
                button(
                    "cycle-back",
                    if self.review.is_some() {
                        "取消整理"
                    } else {
                        "返回备份列表"
                    },
                    Back,
                )
                .icon(ui::icon(Glyph::ArrowLeft)),
            ),
        );
        if let Some(review) = &self.review {
            return self.cleanup_preview(d, cycle, review, cx);
        }
        d = d.child(self.feeds(cycle, cx));
        let mut total = 0u64;
        let mut count = 0;
        for p in &c.points {
            if let history::Evidence::ArchiveV1(a) = &p.record.evidence
                && let Some(r) = &a.automatic
            {
                total = total.saturating_add(r.bytes);
                count += 1
            }
        }
        let mut retention = ui::panel(cx)
            .gap_2()
            .p_4()
            .child(row().child(ui::section("整理备份库")).child(ui::tag(
                format!("共占用 {}", bytes(c.bytes)),
                cx.theme().muted_foreground,
            )))
            .child(ui::note(
                if count == 0 {
                    "还没有自动收录的备份。手动保存的进度不会被移除。".to_owned()
                } else {
                    format!(
                        "自动收录了 {count} 份备份，原 ZIP 合计 {}。原件仍然占用空间。",
                        bytes(total)
                    )
                },
                cx,
            ));
        if let Some(p) = self.visible_point()
            && matches!(&p.record.evidence,history::Evidence::ArchiveV1(a) if a.automatic.is_some())
        {
            retention = retention.child(
                row()
                    .child(button(
                        "cycle-pin",
                        if cycle.pinned(p) {
                            "取消固定"
                        } else {
                            "固定这份备份"
                        },
                        Pin,
                    ))
                    .child(ui::note(
                        format!(
                            "{} · {} · {}",
                            p.record.origin.title,
                            p.record.note,
                            date(p)
                        ),
                        cx,
                    )),
            );
        }
        let eligible: Vec<_> = c
            .points
            .iter()
            .filter_map(|pt| cycle.retention_feed(pt).map(|feed| (pt, feed)))
            .collect();
        if !eligible.is_empty() {
            retention=retention.child(div().font_weight(FontWeight::MEDIUM).child(format!("一起计算保留数量 · 已选 {} 份",self.lineage.len())))
                .child(ui::note("只勾选你确认来自同一份存档、同一来源的备份。勾选后本次只整理这些备份。留空会按已确认的存档分别计算。",cx));
            const PER_PAGE: usize = 5;
            let pages = eligible.len().div_ceil(PER_PAGE);
            for (pt, feed) in eligible
                .into_iter()
                .skip(self.lineage_page * PER_PAGE)
                .take(PER_PAGE)
            {
                let event = pt.record.event.clone();
                let pinned = if cycle.pinned(pt) {
                    " · 已固定"
                } else {
                    ""
                };
                let label = format!(
                    "{} · {} · {}{pinned}",
                    pt.record.origin.title,
                    pt.record.note,
                    retention_date(pt)
                );
                retention = retention
                    .child(
                        Checkbox::new(SharedString::from(format!("retention-{event}")))
                            .label(label)
                            .checked(self.lineage.contains(&event))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |s, on, _, cx| {
                                if *on {
                                    s.lineage.insert(event.clone());
                                } else {
                                    s.lineage.remove(&event);
                                }
                                s.message = None;
                                cx.notify()
                            })),
                    )
                    .child(muted(
                        format!(
                            "{} · {}",
                            crate::java::path_text(&feed.folder),
                            bytes(pt.record.logical)
                        ),
                        cx,
                    ));
            }
            if pages > 1 {
                retention = retention.child(
                    row()
                        .child(
                            Button::new("lineage-prev")
                                .outline()
                                .label("上一页")
                                .disabled(self.busy || self.lineage_page == 0)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.lineage_page = s.lineage_page.saturating_sub(1);
                                    cx.notify()
                                })),
                        )
                        .child(format!("{} / {pages}", self.lineage_page + 1))
                        .child(
                            Button::new("lineage-next")
                                .outline()
                                .label("下一页")
                                .disabled(self.busy || self.lineage_page + 1 >= pages)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.lineage_page += 1;
                                    cx.notify()
                                })),
                        ),
                );
            }
        }
        if count > 0 {
            retention=retention.child(ui::note("按来源时间保留，缺失时按收录时间。固定的备份、被后续进度引用的备份、手动备份、多世界包和未登记来源都会保留。每次最多列出 12 份，确认后才会移除。",cx));
        }
        retention = retention
            .child(
                row()
                    .child(button("cycle-three", "预览保留最近 3 份", Preview(3)))
                    .child(button("cycle-ten", "预览保留最近 10 份", Preview(10)))
                    .child(button(
                        "cycle-only",
                        "预览清理闲置数据",
                        Preview(usize::MAX),
                    )),
            )
            .child(ui::note(
                "收录来源和固定设置仅对本机这个备份库路径生效。",
                cx,
            ));
        d.child(retention)
    }
}

fn retention_date(p: &Point) -> String {
    if let history::Evidence::ArchiveV1(a) = &p.record.evidence
        && let Some(ms) = a.reported_ms
    {
        return format!("按产生时间 {} · 收录于 {}", history_time(ms), date(p));
    }
    format!("按收录时间 {}", date(p))
}
