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
                prompt: Some("确认订阅此完整 ZIP 专用目录".into()),
            }))
        } else {
            None
        };
        let review = self.review.take();
        let selected = self.current().cloned();
        let files = self.files.clone();
        self.busy = true;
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
                match job {
                    Ok(Some((cycle, catalog, result))) => {
                        s.cycle = Some(cycle);
                        s.lineage.clear();
                        s.lineage_page = 0;
                        if catalog
                            .points
                            .iter()
                            .any(|p| Some(&p.record.event) == s.selected.as_ref())
                        {
                            s.catalog = Some(catalog)
                        } else {
                            s.select(catalog)
                        }
                        if let Err(e) = result {
                            s.message = Some(Err(e))
                        }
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
    pub(super) fn lifecycle(&self, cycle: &Cycle, c: &Catalog, cx: &Context<Self>) -> Div {
        use Operation::*;
        let button = |id: &'static str, label: &'static str, op: Operation| {
            Button::new(id)
                .outline()
                .label(label)
                .disabled(self.busy)
                .on_click(cx.listener(move |s, _, _, cx| s.manage(op, cx)))
        };
        let mut d = div().flex().flex_col().gap_2().child(button(
            "cycle-back",
            if self.review.is_some() {
                "取消整理"
            } else {
                "返回历史"
            },
            Back,
        ));
        if let Some(r) = &self.review {
            if let Some(n) = r.confirmed_count() {
                d = d.child(format!(
                    "本次按同一世界副本整理已勾选的 {n} 个点。未选点不参与计数或移除。"
                ));
            }
            if r.points.is_empty() && !r.space_only() {
                return d.child("没有符合条件的移除项。未确认关系的独立副本各自保留。");
            }
            d = d.child(format!(
                "永久移除以下 {} 个自主库自动点，然后回收无引用数据。",
                r.points.len()
            ));
            for p in &r.points {
                d = d.child(muted(
                    format!(
                        "{} · {} · {} · {}",
                        retention_date(p),
                        p.record.origin.title,
                        p.record.note,
                        p.record.event
                    ),
                    cx,
                ))
            }
            return d.child(muted("不会删除外部 ZIP。请先另存重要资料，并停止所有外部仓库读写。移除后无法撤销，即使空间回收中断也不会恢复已移除点。空列表只做空间整理。",cx))
                .child(button("cycle-apply","确认移除所列记录并整理",Apply));
        }
        d=d.child("自动接收已有完整 ZIP")
            .child(muted("只选可信的完整备份专用目录，包含其中的私人资料。登记及每次解锁时轮询一个来源，最多检查 4 份。不会触发游戏保存。两次解锁之间已被轮换的文件无法补收。",cx))
            .child(muted("索引模式要求 FTB 2/3 成功记录。普通模式无索引时需间隔两分钟两次观察不变，不能证明保存完成。禁止登记增量、差异或混合目录。",cx))
            .child(row().child(button("cycle-index","订阅索引目录…",Subscribe(false))).child(button("cycle-generic","订阅普通完整包…",Subscribe(true))).child(button("cycle-run","接收下一批",Run)));
        for (i, f) in cycle.feeds().iter().enumerate() {
            d = d.child(
                row()
                    .child(
                        Button::new(SharedString::from(format!("forget-feed-{i}")))
                            .outline()
                            .label("取消订阅并保留历史")
                            .disabled(self.busy || f.enabled)
                            .on_click(cx.listener(move |s, _, _, cx| s.manage(Forget(i), cx))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("feed-{i}")))
                            .outline()
                            .label(if f.enabled { "暂停" } else { "恢复接收" })
                            .disabled(self.busy)
                            .on_click(cx.listener(move |s, _, _, cx| s.manage(Toggle(i), cx))),
                    )
                    .child(muted(
                        format!(
                            "{} · {}",
                            if f.generic { "普通" } else { "索引" },
                            f.folder.display()
                        ),
                        cx,
                    )),
            )
        }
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
        d=d.child("保留与整理")
            .child(muted(format!("{count} 个自动点对应原 ZIP 合计 {}，全库 {}。原件仍在时会额外占用仓库空间。来源与固定设置仅在本机当前库路径生效。",bytes(total),bytes(c.bytes)),cx));
        if let Some(p) = self.current()
            && matches!(&p.record.evidence,history::Evidence::ArchiveV1(a) if a.automatic.is_some())
        {
            d = d.child(
                row()
                    .child(button(
                        "cycle-pin",
                        if cycle.pinned(p) {
                            "取消固定"
                        } else {
                            "固定所选点"
                        },
                        Pin,
                    ))
                    .child(muted(format!("{} · {}", p.record.note, date(p)), cx)),
            );
        }
        let eligible: Vec<_> = c
            .points
            .iter()
            .filter_map(|pt| cycle.retention_feed(pt).map(|feed| (pt, feed)))
            .collect();
        if !eligible.is_empty() {
            d=d.child(format!("本次共同整理 · 已选 {} 个点",self.lineage.len()))
                .child(muted("默认仅同一订阅内世界和副本编号均相同的点共同计数。若能确认下列记录来自同一世界的同一副本，请逐项勾选。选择只用于本次整理，不关联后续备份。",cx));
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
                d = d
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
                            "{} · {} · 事件 {}",
                            feed.folder.display(),
                            bytes(pt.record.logical),
                            pt.record.event
                        ),
                        cx,
                    ));
            }
            if pages > 1 {
                d = d.child(
                    row()
                        .child(
                            Button::new("lineage-prev")
                                .ghost()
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
                                .ghost()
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
        d.child(muted("勾选后只整理所选点。按来源时间保留，缺失时用收录时间。固定点、分支父点、手动点、多世界包和未登记来源不会移除。每次最多列出 12 个候选。",cx))
         .child(row().child(button("cycle-three","预览保留最近 3 份",Preview(3))).child(button("cycle-ten","预览保留最近 10 份",Preview(10))).child(button("cycle-only","仅回收无引用空间",Preview(usize::MAX))))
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
