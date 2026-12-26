use super::*;
use crate::ui;
use gpui_kit::{assets::IconName as Glyph, prelude::FluentBuilder as _};
use ylmcl_app::storage_center::Availability;

#[derive(Copy, Clone, PartialEq, Eq, Default)]
pub(super) enum Group {
    #[default]
    Current,
    Prior,
    Supporting,
    Attention,
}
impl Group {
    fn includes(self, item: &StorageLocation) -> bool {
        match self {
            Self::Current => item.area.is_some() && !item.previous,
            Self::Prior => item.previous,
            Self::Supporting => item.area.is_none(),
            Self::Attention => matches!(
                item.availability,
                Availability::Changed | Availability::Unavailable
            ),
        }
    }
}
pub(super) struct Impact {
    completed: u64,
    temporary: u64,
    entries: usize,
    restarts: bool,
}

fn location_text(path: &std::path::Path) -> String {
    if path.as_os_str().is_empty() {
        "使用时选择目录".to_owned()
    } else {
        crate::java::path_text(path)
    }
}
fn location_state(state: Availability) -> &'static str {
    match state {
        Availability::Choose => "按次选择",
        Availability::Uncreated => "目录尚未建立",
        Availability::Unavailable => "原位置不可用",
        Availability::Changed => "位置已变化",
        Availability::Online => "可用",
    }
}
fn location_icon(area: Option<Area>) -> Glyph {
    match area {
        Some(Area::Cache) => Glyph::CloudDownload,
        Some(Area::Instances) => Glyph::Gamepad2,
        Some(Area::Trials) => Glyph::Activity,
        Some(Area::Java) => Glyph::Coffee,
        Some(Area::Transport) => Glyph::Package,
        Some(Area::Target) => Glyph::FolderInput,
        Some(Area::History) => Glyph::ArchiveRestore,
        None => Glyph::Folder,
    }
}

fn row() -> Div {
    div().flex().flex_wrap().items_center().gap_2()
}
impl Tools {
    fn choose(&mut self, area: Area, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(format!("选择{}的父目录", area.label()).into()),
        });
        self.reading = true;
        self.status = None;
        self.cleanup = None;
        self.pending = None;
        let seq = self.seq;
        cx.spawn(async move |v, cx| {
            let result = dialog
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = v.update(cx, |s, cx| {
                if s.seq != seq {
                    return;
                }
                s.reading = false;
                match result {
                    Ok(Some(paths)) => {
                        s.pending = paths.into_iter().next().map(|dir| (area, Some(dir)))
                    }
                    Err(e) => s.error = Some(e),
                    _ => {}
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn change(&mut self, cx: &mut Context<Self>) {
        let Some((area, dir)) = self.pending.take() else {
            return;
        };
        self.reading = true;
        self.cleanup = None;
        let seq = self.seq;
        let svc = self.svc.clone();
        let Some(shown) = self
            .entries
            .iter()
            .find(|e| !e.previous && e.area == Some(area))
            .cloned()
        else {
            self.reading = false;
            self.error = Some("这个位置已变化，请刷新后重新选择。".into());
            cx.notify();
            return;
        };
        let job = self
            .rt
            .spawn_blocking(move || svc.set_reviewed_storage(&shown, dir.as_deref()));
        cx.spawn(async move |v, cx| {
            let r = job
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if s.seq != seq {
                    return;
                }
                s.reading = false;
                match r {
                    Ok(path) => {
                        s.status = Some(format!(
                            "{}已更新。新位置为{}。原文件没有移动，原任务仍按原记录恢复。",
                            area.label(),
                            location_text(&path)
                        ))
                    }
                    Err(e) => {
                        s.error = Some(e);
                        cx.notify();
                        return;
                    }
                }
                s.read(cx)
            });
        })
        .detach();
        cx.notify()
    }
    fn measure(&mut self, index: usize, cx: &mut Context<Self>) {
        let entry = self.entries[index].clone();
        self.reading = true;
        let seq = self.seq;
        let job = self.rt.spawn_blocking(move || entry.measure());
        cx.spawn(async move |v, cx| {
            let r = job
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if seq != s.seq {
                    return;
                }
                s.reading = false;
                s.usage.insert(index, r);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn review(&mut self, mode: CacheCleanup, cx: &mut Context<Self>) {
        self.reading = true;
        self.error = None;
        self.impact = None;
        self.cleanup = None;
        self.pending = None;
        self.status = None;
        let seq = self.seq;
        let svc = self.svc.clone();
        let job = self
            .rt
            .spawn(async move { svc.review_shared_cache(mode).await });
        cx.spawn(async move |v,cx|{
            let result=job.await.map_err(|e|e.to_string()).and_then(|r|r.map_err(|e|e.message));
            let _=v.update(cx,|s,cx|{
                if seq!=s.seq{return}
                s.reading=false;
                s.status=Some(match result{
                    Ok(Some(report))=>match report.review{
                        CacheReview::Ready{occupancy,cleanup,confirmation,max_idle_seconds,max_logical_bytes}=>{
                            let same=s.entries.iter().any(|e|!e.previous && e.area==Some(Area::Cache) && e.path==report.path);
                            if !same {
                                s.error=Some("当前缓存位置已变化，请刷新位置后再预览。".into());
                                cx.notify();
                                return;
                            }
                            if let Some(token)=confirmation{s.cleanup=Some((mode,token,report.path.clone()))}
                            s.impact=Some(Impact{
                                completed:cleanup.completed.logical_bytes,
                                temporary:cleanup.staging.logical_bytes,
                                entries:cleanup.completed.files.saturating_add(cleanup.staging.files),
                                restarts:cleanup.staging.files>0,
                            });
                            format!("当前已完成 {}，暂存 {}。预算 {}，闲置期 {} 天。另有 {} 项不在清理范围内。",
                                bytes(occupancy.completed.logical_bytes),bytes(occupancy.staging.logical_bytes),bytes(max_logical_bytes),max_idle_seconds/86400,occupancy.other_entries)
                        }
                        CacheReview::Busy=>"缓存正在使用，请稍后重新预览。".into(),
                        CacheReview::Uninitialized=>"尚未建立下载缓存。".into(),
                    },
                    Ok(None)=>"未配置共享缓存。".into(),
                    Err(e)=>{s.error=Some(e);cx.notify();return}
                });
                cx.notify()
            });
        }).detach();
        cx.notify()
    }
    fn clean(&mut self, cx: &mut Context<Self>) {
        let Some((mode, token, path)) = self.cleanup.take() else {
            return;
        };
        self.reading = true;
        self.impact = None;
        self.status = None;
        let seq = self.seq;
        let svc = self.svc.clone();
        let job = self.rt.spawn(async move {
            let free = || {
                ylmcl_storage::deployment::available_space(&path)
                    .ok()
                    .flatten()
            };
            let before = free();
            let result = svc
                .clean_shared_cache(mode, token)
                .await
                .map_err(|e| e.message)?;
            Ok::<_, String>((result, before.zip(free())))
        });
        cx.spawn(async move|v,cx|{
            let r=job.await.map_err(|e|e.to_string()).and_then(|r|r);
            let _=v.update(cx,|s,cx|{
                if seq!=s.seq{return}
                s.reading=false;s.usage.clear();
                s.status=Some(match r{
                    Ok((Some(CacheCleanupResult::Applied{removed,not_removed,locked,metadata_cleanup_error}),space))=>{
                        let delta=space.map(|(a,b)|format!("{}{}",if b>=a{"+"}else{"−"},bytes(b.abs_diff(a)))).unwrap_or_else(||"未知".into());
                        format!("已移除文件逻辑量 {}。未移除 {not_removed} 项，锁定 {locked} 项。\n卷可用空间变化 {delta}，包含同期其他程序的影响。{}",bytes(removed.completed.logical_bytes.saturating_add(removed.staging.logical_bytes)),metadata_cleanup_error.unwrap_or_default())
                    }
                    Ok(_)=>"缓存已变化或正在使用，请重新预览。".into(),Err(e)=>e,
                });
                cx.notify()
            });
        }).detach();
        cx.notify()
    }
    pub(super) fn regroup(&mut self) {
        if let Some(area) = self.attention.take() {
            if let Some(index) = self
                .entries
                .iter()
                .position(|item| item.area == Some(area) && Group::Attention.includes(item))
            {
                self.expanded = Some(index);
            } else {
                self.status = Some(format!(
                    "{}位置已不在异常列表。可以返回游玩页重新读取。",
                    area.label()
                ));
                self.locations_view = Group::Current;
                self.expanded = self
                    .entries
                    .iter()
                    .position(|item| item.area == Some(area) && !item.previous);
            }
        }
        if !self
            .entries
            .iter()
            .any(|entry| self.locations_view.includes(entry))
        {
            self.locations_view = Group::Current;
        }
        if self
            .expanded
            .and_then(|i| self.entries.get(i))
            .is_none_or(|e| !self.locations_view.includes(e))
        {
            self.expanded = self
                .entries
                .iter()
                .position(|e| self.locations_view.includes(e));
        }
    }
    fn clear_preview(&mut self) {
        self.impact = None;
        self.status = None;
        self.error = None;
        self.cleanup = None;
        self.pending = None;
    }

    fn buttons(&self, i: usize, entry: &StorageLocation, cx: &Context<Self>) -> Div {
        let busy = self.reading;
        let path = entry.path.clone();
        let name = if entry.previous || entry.area.is_none() {
            format!("{} · {}", entry.label, location_text(&path))
        } else {
            entry.label.clone()
        };
        let mut toolbar = row()
            .child(
                Button::new(("locate-store", i))
                    .outline()
                    .label("打开位置")
                    .icon(ui::icon(Glyph::FolderOpen))
                    .accessibility_label(format!("打开{name}"))
                    .tooltip(location_text(&path))
                    .disabled(!entry.online)
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            )
            .child(
                Button::new(("measure-store", i))
                    .ghost()
                    .label("统计占用")
                    .accessibility_label(format!("统计{name}占用"))
                    .tooltip("只统计这个目录，跳过链接目录。大目录可能需要一些时间。")
                    .disabled(busy || !entry.online)
                    .on_click(cx.listener(move |s, _, _, cx| s.measure(i, cx))),
            );
        if let Some(kind) = entry.area
            && !entry.previous
        {
            toolbar = toolbar
                .child(
                    Button::new(("move-store", i))
                        .ghost()
                        .label("更改位置…")
                        .accessibility_label(format!("更改{name}未来位置"))
                        .tooltip("选择父目录后还需确认。只影响新任务，不会搬动或删除原文件。")
                        .disabled(busy)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.clear_preview();
                            s.choose(kind, cx)
                        })),
                )
                .when(entry.path != entry.reset_path, |d| {
                    d.child(
                        Button::new(("reset-store", i))
                            .ghost()
                            .label("恢复默认…")
                            .accessibility_label(format!("恢复{name}的默认位置"))
                            .disabled(busy)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.clear_preview();
                                s.pending = Some((kind, None));
                                cx.notify()
                            })),
                    )
                });
        }
        toolbar
    }

    fn cache_controls(&self, cx: &Context<Self>) -> Div {
        let mut d=ui::column().gap_2()
            .child(row().child(
                Button::new("cache-policy").outline().label("按预算预览清理").disabled(self.reading)
                    .tooltip("按当前空间预算和闲置期列出可清理内容。只预览，不立即删除。")
                    .on_click(cx.listener(|s,_,_,cx|s.review(CacheCleanup::Policy,cx))))
                .child(Button::new("cache-completed").ghost().label("预览清空已完成缓存")
                    .tooltip("只查看可移除的已完成下载，不清理游戏或备份库。")
                    .disabled(self.reading).on_click(cx.listener(|s,_,_,cx|s.review(CacheCleanup::Completed,cx))))
                .child(ui::explain("cache-guide","共享下载缓存","安装游戏时会复用校验过的下载文件。清理后可能需要重新下载。",
                    "只整理当前缓存。旧位置、游戏存档和选择保留的修复材料都不在这里删除。预览按文件长度计算，实际释放量取决于磁盘分配和共享。",cx)));
        if let Some(plan) = &self.impact {
            let sum = plan.completed.saturating_add(plan.temporary);
            let summary = if plan.entries == 0 {
                "暂无可清理的文件".to_owned()
            } else {
                format!(
                    "将移除 {} 个文件，合计 {}（逻辑量）",
                    plan.entries,
                    bytes(sum)
                )
            };
            d = d.child(
                ui::column()
                    .id("cache-preview")
                    .role(Role::Status)
                    .aria_label(summary.clone())
                    .test_support()
                    .gap_2()
                    .p_3()
                    .rounded(px(10.))
                    .bg(cx.theme().background)
                    .child(ui::section(summary))
                    .child(ui::note(
                        format!(
                            "已完成 {}  ·  暂存 {}。磁盘可用空间变化在清理后单独显示。",
                            bytes(plan.completed),
                            bytes(plan.temporary)
                        ),
                        cx,
                    ))
                    .when(plan.restarts, |d| {
                        d.child(ui::message(
                            "包含未完成的暂存文件，部分任务可能需要从头下载。",
                            true,
                            cx,
                        ))
                    })
                    .children(self.status.as_ref().map(|text| ui::note(text.clone(), cx))),
            );
        }
        if self.cleanup.is_some() {
            d = d.child(
                row()
                    .child(
                        Button::new("cancel-cache")
                            .outline()
                            .label("取消清理")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.clear_preview();
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("apply-cache")
                            .danger()
                            .label("确认清理上述缓存")
                            .disabled(self.reading)
                            .on_click(cx.listener(|s, _, _, cx| s.clean(cx))),
                    ),
            );
        }
        d
    }

    fn area_panel(&self, i: usize, entry: &StorageLocation, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let open = self.expanded == Some(i);
        let warning = Group::Attention.includes(entry);
        let active = !entry.previous;
        let label = location_state(entry.availability);
        let path = location_text(&entry.path);
        let cache = entry.area == Some(Area::Cache);
        let accent = if warning {
            t.danger
        } else if open {
            t.primary
        } else {
            t.muted_foreground
        };
        let mut card = ui::panel(cx)
            .p_0()
            .gap_1()
            .when(open, |d| d.border_color(accent.opacity(0.38)))
            .child(
                Button::new(("storage-area", i))
                    .ghost()
                    .w_full()
                    .p_0()
                    .h(px(73.))
                    .rounded(px(13.))
                    .aria_expanded(open)
                    .accessibility_label(format!("{} · {label} · {path}", entry.label))
                    .tooltip(if open {
                        entry.detail.to_owned()
                    } else {
                        format!("{}\n{path}", entry.detail)
                    })
                    .child(
                        ui::row()
                            .size_full()
                            .px_4()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(37.))
                                    .flex_shrink_0()
                                    .rounded(px(10.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(accent.opacity(0.10))
                                    .child(ui::icon(location_icon(entry.area)).text_color(accent)),
                            )
                            .child(
                                ui::column()
                                    .flex_1()
                                    .gap(px(3.))
                                    .child(
                                        ui::row()
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_size(px(15.))
                                                    .truncate()
                                                    .child(entry.label.clone()),
                                            )
                                            .when(!entry.online, |d| {
                                                d.child(ui::tag(label, accent))
                                            }),
                                    )
                                    .child(ui::note(path.clone(), cx).truncate()),
                            )
                            .when(!open, |d| {
                                d.children(self.usage.get(&i).and_then(|n| n.as_ref().ok()).map(
                                    |u| {
                                        ui::tag(
                                            format!("逻辑 {}", bytes(u.logical)),
                                            t.muted_foreground,
                                        )
                                    },
                                ))
                            })
                            .child(
                                ui::icon(if open {
                                    Glyph::ChevronDown
                                } else {
                                    Glyph::ChevronRight
                                })
                                .text_color(t.muted_foreground),
                            ),
                    )
                    .disabled(self.reading)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.clear_preview();
                        s.expanded = (!open).then_some(i);
                        cx.notify()
                    })),
            );
        if !open {
            return card;
        }
        let mut detail = ui::column()
            .px_4()
            .pb_4()
            .gap_3()
            .child(ui::note(
                if !active && cache {
                    "旧缓存保留在原位置。这里可以定位和统计。清理只针对当前缓存。"
                } else if !active {
                    "仍在原位置。更改新任务的位置不会移动或清理这里的文件。"
                } else {
                    entry.detail
                },
                cx,
            ))
            .when(warning, |d| {
                d.child(ui::message(if entry.availability==Availability::Changed{
                "路径对应的目录已变化。请核对原位置，恢复连接后刷新，或为后续任务选择其他位置。"
            }else{"无法访问原目录。请检查磁盘与路径后刷新，原文件不会被移除。"},true,cx))
            })
            .when(entry.online || active && entry.area.is_some(), |d| {
                d.child(self.buttons(i, entry, cx))
            });
        if let Some(usage) = self.usage.get(&i) {
            detail = detail.child(match usage {
                Err(e) => ui::message(e.clone(), true, cx),
                Ok(n) => ui::row()
                    .flex_wrap()
                    .child(ui::tag(format!("{} 个文件", n.files), t.muted_foreground))
                    .child(ui::tag(format!("逻辑 {}", bytes(n.logical)), t.primary))
                    .child(ui::tag(
                        format!(
                            "已分配 {}",
                            n.allocated.map(bytes).unwrap_or_else(|| "未知".into())
                        ),
                        t.muted_foreground,
                    ))
                    .child(ui::note(
                        format!("多链接 {} · 跳过 {} 项", n.shared, n.skipped),
                        cx,
                    )),
            })
        }
        if active
            && let Some((kind, parent)) = &self.pending
            && Some(*kind) == entry.area
        {
            let target = parent
                .as_ref()
                .map(|p| format!("{} 下的新专用子目录", location_text(p)))
                .unwrap_or_else(|| location_text(&entry.reset_path));
            detail = detail.child(
                ui::column()
                    .p_4()
                    .rounded(px(10.))
                    .bg(t.background)
                    .gap_2()
                    .child(ui::section(format!("调整{}位置", entry.label)))
                    .child(ui::note(format!("原位置　{path}"), cx))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("新位置　{target}")),
                    )
                    .child(ui::note(
                        "仅改变后续任务。已开始的任务保留原位置，旧文件不会移动或删除。",
                        cx,
                    ))
                    .child(
                        row()
                            .child(Button::new("cancel-store").ghost().label("取消").on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.pending = None;
                                    cx.notify()
                                }),
                            ))
                            .child(
                                Button::new("confirm-store")
                                    .primary()
                                    .label("确认更改")
                                    .disabled(self.reading)
                                    .on_click(cx.listener(|s, _, _, cx| s.change(cx))),
                            ),
                    ),
            );
        } else if active && cache && !warning {
            detail = detail.child(self.cache_controls(cx));
        }
        card = card.child(detail);
        card
    }

    // A and B are games. Each little square represents a block of file data.
    fn file_diagram(kind: u8, cx: &App) -> Div {
        let t = cx.theme();
        let line = t.muted_foreground;
        let a = t.primary;
        let b: Hsla = gpui_kit::rgb(0x659dda).into();
        let wire = |x, y, width, height| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(width))
                .h(px(height))
                .bg(line)
        };
        let blocks = |x, y, n, color| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .h(px(20.))
                .flex()
                .items_center()
                .gap(px(3.))
                .px(px(4.))
                .rounded(px(5.))
                .border_1()
                .border_color(color)
                .children((0..n).map(|_| div().size(px(9.)).rounded(px(2.)).bg(color)))
        };
        let mut graph = div()
            .relative()
            .w(px(132.))
            .h(px(56.))
            .flex_shrink_0()
            .children([("A", 3.), ("B", 33.)].into_iter().map(|(label, y)| {
                div()
                    .absolute()
                    .top(px(y))
                    .left_0()
                    .w(px(22.))
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(t.background)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(5.))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label)
            }));
        graph = match kind {
            0 => graph
                .child(wire(22., 12., 31., 2.))
                .child(wire(22., 42., 31., 2.))
                .child(blocks(53., 3., 5, a))
                .child(blocks(53., 33., 5, b)),
            1 => graph
                .child(wire(22., 12., 16., 2.))
                .child(wire(22., 42., 16., 2.))
                .child(wire(37., 12., 2., 32.))
                .child(wire(39., 27., 14., 2.))
                .child(blocks(53., 18., 5, a)),
            _ => graph
                .child(wire(22., 12., 16., 2.))
                .child(wire(22., 42., 16., 2.))
                .child(wire(37., 12., 2., 32.))
                .child(wire(39., 27., 10., 2.))
                .child(blocks(49., 18., 3, a))
                .child(wire(92., 27., 8., 2.))
                .child(wire(99., 12., 2., 32.))
                .child(wire(99., 12., 8., 2.))
                .child(wire(99., 42., 8., 2.))
                .child(blocks(107., 3., 1, a))
                .child(blocks(107., 33., 1, b)),
        };
        graph
    }

    fn toggle_sharing(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.setting_sharing {
            return;
        }
        self.setting_sharing = true;
        self.sharing_note = None;
        self.confirm_auto = false;
        let service = self.svc.clone();
        let work = self.rt.spawn_blocking(move || {
            let write = service.set_automatic_sharing(on).map_err(|e| e.message);
            let actual = service.automatic_sharing().map_err(|e| e.message);
            (write, actual)
        });
        cx.spawn(async move |v, cx| {
            let result = work.await;
            let _ = v.update(cx, |s, cx| {
                s.setting_sharing = false;
                s.automatic = None;
                s.sharing_note = match result {
                    Ok((written, actual)) => {
                        s.automatic = actual.as_ref().ok().copied();
                        if let Err(e) = written {
                            Some(e)
                        } else if let Err(e) = actual {
                            Some(e)
                        } else if s.automatic != Some(on) {
                            Some("设置已改变，请刷新后核对。".into())
                        } else if !on {
                            Some(
                                "已停止自动去重。已有链接保持不变，可在选择游戏后退出共享。".into(),
                            )
                        } else {
                            None
                        }
                    }
                    Err(e) => Some(e.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn choose_directory(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.adding_root {
            return;
        }
        self.sharing_note = None;
        let handle = w.window_handle();
        #[cfg(all(windows, feature = "ui-replay"))]
        if let Some(folder) = cx.try_global::<crate::player::library::discovery::SearchFixture>() {
            self.attach_for_sharing(folder.0.join("白桦林/.minecraft"), handle, cx);
            return;
        }
        self.adding_root = true;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("接入这个 Minecraft 游戏目录".into()),
        });
        cx.spawn(async move |v, cx| {
            let path = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = v.update(cx, |s, cx| {
                s.adding_root = false;
                match path {
                    Ok(Some(paths)) => {
                        if let Some(dir) = paths.into_iter().next() {
                            s.attach_for_sharing(dir, handle, cx)
                        }
                    }
                    Ok(None) => {}
                    Err(e) => s.sharing_note = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify()
    }

    fn attach_for_sharing(
        &mut self,
        path: PathBuf,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        self.adding_root = true;
        let svc = self.svc.clone();
        let request = self.rt.spawn_blocking(move || {
            svc.add_version_root(ylmcl_contract::AddVersionRootRequest { path })
                .map_err(|e| e.message)
        });
        let seq = self.seq;
        cx.spawn(async move |v, cx| {
            let result = request.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                s.adding_root = false;
                match result {
                    Err(e) => {
                        s.sharing_note = Some(format!(
                            "无法接入游戏目录。请选择包含 versions 的文件夹。{e}"
                        ))
                    }
                    Ok(snapshot) => {
                        let ids = snapshot
                            .versions
                            .iter()
                            .filter_map(|row| row.instance_id.clone())
                            .collect::<Vec<_>>();
                        s.sharing_note = Some(format!(
                            "目录中有 {} 个版本，已接入 {} 个。原文件保持不变。",
                            snapshot.versions.len(),
                            ids.len()
                        ));
                        if let Some(d) = s.owner.upgrade() {
                            if !ids.is_empty() && s.seq == seq && s.screen == Some(false) {
                                s.waiting_for_games = Some(cx.observe(&d, move |s, d, cx| {
                                    let desktop = d.read(cx);
                                    if desktop.home_selection.is_reading() {
                                        return;
                                    }
                                    s.waiting_for_games = None;
                                    if s.seq == seq
                                        && desktop.page == crate::Page::Settings
                                        && let Some(row) = desktop.shelf.as_ref().and_then(|s| {
                                            s.rows.iter().find(|r| ids.contains(&r.instance.id))
                                        })
                                    {
                                        let id = row.instance.id.clone();
                                        let owner = s.owner.clone();
                                        cx.defer(move |cx| {
                                            let _ = window.update(cx, |_, w, cx| {
                                                crate::player::manage::maintenance::open_selection(
                                                    &owner,
                                                    Some(id),
                                                    w,
                                                    cx,
                                                )
                                            });
                                        });
                                    }
                                    cx.notify()
                                }));
                            }
                            d.update(cx, |desktop, cx| {
                                desktop
                                    .discovery
                                    .update(cx, |search, cx| search.refresh(cx));
                                desktop.refresh_player();
                            });
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }

    fn file_modes(&self, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let count = self
            .owner
            .upgrade()
            .and_then(|d| d.read(cx).shelf.as_ref().map(|s| s.rows.len()));
        let volume = match self.volume {
            Some("ReFS") => {
                "新游戏位置支持 ReFS 块克隆，符合条件的同卷文件自动使用，修改时各自保存。"
            }
            Some("NTFS") => {
                "新游戏位置为 NTFS。换用支持块克隆的 ReFS 卷后，符合条件的同卷文件自动使用。"
            }
            _ => {
                "同一 ReFS 卷支持块克隆时自动使用，改动各自保存。没能确认当前新游戏位置支持此功能。"
            }
        };
        let mode = |diagram, label: &'static str, kind: &'static str, detail: SharedString| {
            ui::row()
                .gap_3()
                .child(Self::file_diagram(diagram, cx))
                .child(
                    ui::column()
                        .flex_1()
                        .gap_1()
                        .child(
                            ui::row()
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                                .child(ui::tag(kind, t.muted_foreground)),
                        )
                        .child(ui::note(detail, cx)),
                )
        };
        let owner = self.owner.clone();
        ui::panel(cx).p_4().gap_3()
            .child(ui::row()
                .child(ui::section("游戏文件的存放方式"))
                .child(ui::explain("storage-modes-guide","版本隔离与文件共享",
                    "版本隔离决定游戏到哪个目录读写。受管硬链接只共享能校验、能恢复的相同文件，不改变版本隔离。",
                    "在应用内替换共享文件时会单独写入。退出硬链接可恢复独立文件。停止新增只影响以后的共享。ReFS 写时复制会保留独立文件，是否命中取决于每次复制。",cx)))
            .child(mode(0,"独立复制","默认","A 和 B 各存一份，修改一份不影响另一份。".into()))
            .child(mode(1,"受管硬链接","可选", "A 和 B 共用一份可恢复的文件，存档和配置各自独立。".into()))
            .child(ui::column().gap_3().rounded_lg().bg(t.background).p_3()
                .child(ui::toolbar().child(ui::column().flex_1().gap_1()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("新游戏自动去重"))
                    .child(ui::note(if self.automatic==Some(true){"已开启。只在本次开启后新安装或导入的受管游戏之间共享。"}else{"可以先开启，等你安装或导入新游戏时自动处理。已有游戏和原目录不受影响。"},cx)))
                    .child(gpui_kit::component::switch::Switch::new("automatic-sharing")
                        .label(if self.setting_sharing{"保存中…"}else if self.automatic==Some(true){"已开启"}else if self.automatic==Some(false){"已关闭"}else{"待核对"})
                        .accessibility_label("新游戏自动去重")
                        .checked(self.automatic==Some(true)).disabled(self.setting_sharing||self.reading||self.automatic.is_none())
                        .on_change(cx.listener(|s,on,_,cx|{if *on{s.confirm_auto=true;cx.notify()}else{s.toggle_sharing(false,cx)}}))))
                .when(self.confirm_auto,|d|d.child(crate::ui::message("只处理本机 NTFS 资料区内能核验并独立恢复的相同文件。请用启动器管理共享文件，手动改写前先退出共享。关闭自动去重不会拆开已有链接。",true,cx))
                    .child(ui::row().gap_2().child(Button::new("automatic-confirm").primary().label("开启自动去重").on_click(cx.listener(|s,_,_,cx|s.toggle_sharing(true,cx))))
                    .child(Button::new("automatic-cancel").outline().label("取消").on_click(cx.listener(|s,_,_,cx|{s.confirm_auto=false;cx.notify()})))))
                .child(ui::toolbar().pt_2().border_t_1().border_color(t.border)
                    .child(ui::column().gap_1().flex_1()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("已有游戏手动去重"))
                        .child(ui::note(match count{
                            Some(0)=>"当前游戏库为空。选择包含 versions 的 .minecraft 目录，接入后直接选择游戏。无需重新下载。".to_owned(),
                            Some(n)=>format!("游戏库中有 {n} 份游戏。可多选游戏，统一检查重复文件，原目录游戏需逐项确认。"),
                            None=>"正在读取游戏库…".to_owned()},cx)))
                    .child(ui::row().gap_2().flex_wrap()
                        .when(count.is_some_and(|n|n>0),|d|d.child(Button::new("dedup-games").primary().label("选择游戏去重…")
                        .disabled(self.adding_root)
                        .on_click({let owner=owner.clone();move|_,w,cx|crate::player::manage::maintenance::open_selection(&owner,None,w,cx)}))
                        .child(Button::new("manage-hardlinks").outline().label("管理已有链接")
                        .disabled(self.adding_root)
                        .on_click(move|_,w,cx|crate::player::manage::maintenance::open_sharing(&owner,None,w,cx))))
                        .child(Button::new("storage-add-root").icon(ui::icon(Glyph::FolderOpen))
                        .label(if self.adding_root{"接入中…"}else if count==Some(0){"选择已有游戏目录…"}else{"接入目录…"})
                        .when(count==Some(0),|b|b.primary()).when(count!=Some(0),|b|b.outline())
                        .disabled(self.adding_root).on_click(cx.listener(|s,_,w,cx|s.choose_directory(w,cx))))))
                .children(self.sharing_note.clone().map(|n|ui::note(n,cx)))
                .when(count==Some(0),|d|d.child(ui::row().gap_2().flex_wrap()
                    .child(Button::new("storage-find").outline().label("找回游戏…").on_click({let owner=self.owner.clone();move|_,w,cx|{let _=owner.update(cx,|d,cx|{d.open_library(w,cx);d.discovery.update(cx,|search,cx|search.show_search(cx));});}}))
                    .child(Button::new("storage-install").outline().label("下载游戏").on_click({let owner=self.owner.clone();move|_,w,cx|{let _=owner.update(cx,|d,cx|d.open_catalog(w,cx));}}))
                    .child(Button::new("storage-import").outline().label("导入整合包…").on_click({let owner=self.owner.clone();move|_,w,cx|{let _=owner.update(cx,|d,cx|d.import_pack(w,cx));}})))))
            .child(mode(2,"ReFS 快速克隆","自动 · 写时复制",format!("相同部分共用，只为改动的部分另占空间。{volume}").into()))
    }

    pub(super) fn storage(&self, d: Div, cx: &mut Context<Self>) -> Div {
        let busy = self.reading;
        let root = self.root.clone();
        let mut toolbar=row()
            .child(ui::explain("storage-guide","文件大小与空间","统计只在你选择后进行。逻辑大小是文件长度之和，已分配是磁盘为它们保留的空间。",
                "跳过链接目录，同一位置的多链接文件按身份去重。不同目录和共享块可能重叠，不能相加推断可释放量。",cx))
            .child(Button::new("profile-location").ghost().icon(ui::icon(Glyph::FolderOpen))
                .label("资料区").accessibility_label("定位资料区").tooltip(location_text(&root))
                .on_click(move|_,_,cx|cx.reveal_path(&root)))
            .child(Button::new("read-locations").ghost().icon(ui::icon(Glyph::RefreshCw))
                .label(if busy{"处理中…"}else{"刷新"}).accessibility_label("刷新位置").disabled(busy)
                .on_click(cx.listener(|s,_,_,cx|{s.clear_preview();s.read(cx)})));
        let mut groups = row();
        for (g, key, label) in [
            (Group::Current, "current-stores", "当前使用"),
            (Group::Prior, "prior-stores", "旧位置"),
            (Group::Supporting, "related-stores", "其他资料"),
            (Group::Attention, "problem-stores", "需核对"),
        ] {
            let n = self.entries.iter().filter(|e| g.includes(e)).count();
            if g == Group::Attention && n == 0 {
                continue;
            }
            let on = self.locations_view == g;
            groups = groups.child(
                Button::new(key)
                    .ghost()
                    .label(format!("{label} {n}"))
                    .accessibility_label(label)
                    .toggled(on)
                    .when(on, |b| {
                        b.bg(cx.theme().accent).text_color(cx.theme().primary)
                    })
                    .when(g == Group::Attention, |b| b.text_color(cx.theme().danger))
                    .disabled(busy)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.clear_preview();
                        s.locations_view = g;
                        s.expanded = s.entries.iter().position(|e| g.includes(e));
                        cx.notify()
                    })),
            );
        }
        toolbar = toolbar.flex_shrink_0();
        let selected = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| self.locations_view.includes(e));
        let mut content = d
            .gap_3()
            .when(
                cfg!(windows) && self.locations_view == Group::Current,
                |d| d.child(self.file_modes(cx)),
            )
            .child(ui::toolbar().child(groups).child(toolbar))
            .children(
                self.error
                    .as_ref()
                    .map(|e| ui::message(e.clone(), true, cx)),
            )
            .children(
                self.status
                    .as_ref()
                    .filter(|_| self.impact.is_none())
                    .map(|msg| {
                        ui::message(msg.clone(), false, cx)
                            .id("storage-status")
                            .role(Role::Status)
                            .aria_label(msg.clone())
                            .test_support()
                    }),
            )
            .children(selected.map(|(i, item)| self.area_panel(i, item, cx)));
        if !busy && self.locations_view == Group::Prior && !self.entries.iter().any(|e| e.previous)
        {
            content = content.child(ui::note(
                "还没有旧位置。更改位置后，可在这里查找原来的文件。",
                cx,
            ))
        }
        content
    }
}
