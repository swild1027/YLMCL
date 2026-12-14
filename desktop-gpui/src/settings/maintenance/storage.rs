use super::*;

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
        let job = self
            .rt
            .spawn_blocking(move || svc.set_future_storage(area, dir.as_deref()));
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
                s.status = Some(match r {
                    Ok(_) => format!(
                        "已更新{}。原文件未移动，原任务仍按原记录恢复。",
                        area.label()
                    ),
                    Err(e) => e,
                });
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
                let msg = match r {
                    Ok(n) => format!(
                        "{} 个文件 · 逻辑 {} · 已分配 {} · 多链接 {} · 跳过 {} 项",
                        n.files,
                        bytes(n.logical),
                        n.allocated.map(bytes).unwrap_or_else(|| "未知".into()),
                        n.shared,
                        n.skipped
                    ),
                    Err(e) => e,
                };
                s.usage.insert(index, msg);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn review(&mut self, mode: CacheCleanup, cx: &mut Context<Self>) {
        self.reading = true;
        self.error = None;
        self.cleanup = None;
        self.pending = None;
        self.status = None;
        let seq = self.seq;
        let svc = self.svc.clone();
        let job = self
            .rt
            .spawn(async move { svc.review_shared_cache(mode).await });
        cx.spawn(async move|v,cx|{
            let r=job.await.map_err(|e|e.to_string()).and_then(|r|r.map_err(|e|e.message));
            let _=v.update(cx,|s,cx|{
                if seq!=s.seq{return}
                s.reading=false;
                s.status=Some(match r{
                    Ok(Some(report))=>match report.review{
                        CacheReview::Ready{occupancy,cleanup,confirmation,max_idle_seconds,max_logical_bytes}=>{
                            if let Some(token)=confirmation{s.cleanup=Some((mode,token,report.path.clone()))}
                            format!("{} · 完成文件 {} · 传输暂存 {} · 其他 {} 项不处理。预算 {}，闲置 {} 天。此次将移除完成文件 {}、暂存 {}（逻辑量）。{}",report.path.display(),bytes(occupancy.completed.logical_bytes),bytes(occupancy.staging.logical_bytes),occupancy.other_entries,bytes(max_logical_bytes),max_idle_seconds/86400,bytes(cleanup.completed.logical_bytes),bytes(cleanup.staging.logical_bytes),if cleanup.staging.files>0{"部分任务可能需要从头下载。"}else{"保留续传暂存。"})
                        }
                        CacheReview::Busy=>"缓存正在使用，请稍后重新预览。".into(),
                        CacheReview::Uninitialized=>"尚未建立下载缓存。".into(),
                    },Ok(None)=>"未配置共享缓存。".into(),Err(e)=>e,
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
                        format!("移除逻辑量 {} · 未移除 {not_removed} · 锁定 {locked} · 卷可用空间变化 {delta}（含其他程序活动）。{}",bytes(removed.completed.logical_bytes.saturating_add(removed.staging.logical_bytes)),metadata_cleanup_error.unwrap_or_default())
                    }
                    Ok(_)=>"缓存已变化或正在使用，请重新预览。".into(),Err(e)=>e,
                });
                cx.notify()
            });
        }).detach();
        cx.notify()
    }
    pub(super) fn storage(&self, mut d: Div, cx: &mut Context<Self>) -> Div {
        let busy = self.reading;
        let root = self.root.clone();
        d=d.child(row().child(title("存储中心"))
            .child(Button::new("read-locations").ghost().label(if busy{"处理中…"}else{"刷新位置"}).disabled(busy).on_click(cx.listener(|s,_,_,cx|{s.status=None;s.read(cx)})))
            .child(Button::new("profile-location").ghost().label("定位资料区").on_click(move|_,_,cx|cx.reveal_path(&root))))
            .child(muted(self.root.display().to_string(),cx))
            .child(muted("按需统计，跳过链接目录。已分配按目录内文件身份去重，跨目录共享或 ReFS 共享块不能相加，也不等于可释放空间。",cx));
        for (i, entry) in self.entries.iter().enumerate() {
            let path = entry.path.clone();
            let active = !entry.previous;
            let mut line = row()
                .child(title_owned(format!(
                    "{}{}",
                    entry.label,
                    if active {
                        ""
                    } else if entry.area == Some(Area::History) {
                        " · 已登记位置"
                    } else {
                        " · 旧位置"
                    }
                )))
                .child(
                    Button::new(("locate-store", i))
                        .ghost()
                        .label(if entry.online {
                            "定位"
                        } else {
                            "未创建或离线"
                        })
                        .disabled(!entry.online)
                        .on_click(move |_, _, cx| cx.reveal_path(&path)),
                )
                .child(
                    Button::new(("measure-store", i))
                        .ghost()
                        .label("统计占用")
                        .disabled(busy || !entry.online)
                        .on_click(cx.listener(move |s, _, _, cx| s.measure(i, cx))),
                );
            if let Some(kind) = entry.area
                && active
            {
                line = line
                    .child(
                        Button::new(("move-store", i))
                            .outline()
                            .label("更改未来位置…")
                            .disabled(busy)
                            .on_click(cx.listener(move |s, _, _, cx| s.choose(kind, cx))),
                    )
                    .child(
                        Button::new(("reset-store", i))
                            .ghost()
                            .label("恢复默认")
                            .disabled(busy)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.pending = Some((kind, None));
                                s.status = None;
                                s.cleanup = None;
                                cx.notify()
                            })),
                    );
            }
            d = d
                .child(
                    div()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt_3()
                        .child(line),
                )
                .child(if entry.path.as_os_str().is_empty() {
                    "每次使用时选择".into()
                } else {
                    entry.path.display().to_string()
                });
            if active {
                d = d.child(muted(entry.detail, cx))
            }
            if !active && entry.area == Some(Area::Cache) {
                d = d.child(muted("旧缓存仍在原位置。此页的清理只作用于当前缓存。", cx));
            }
            if let Some(text) = self.usage.get(&i) {
                d = d.child(text.clone())
            }
            if active
                && let Some((kind, parent)) = &self.pending
                && Some(*kind) == entry.area
            {
                d = d
                    .child(format!(
                        "{}。仅改变后续任务，旧文件不搬迁、不删除。",
                        parent
                            .as_ref()
                            .map(|p| format!("将在 {} 下新建专用子目录", p.display()))
                            .unwrap_or_else(|| "将恢复默认位置".into())
                    ))
                    .child(
                        row()
                            .child(
                                Button::new("confirm-store")
                                    .primary()
                                    .label("确认更改")
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| s.change(cx))),
                            )
                            .child(Button::new("cancel-store").ghost().label("取消").on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.pending = None;
                                    cx.notify()
                                }),
                            )),
                    );
            }
            if active && entry.area == Some(Area::Cache) {
                d =
                    d.child(
                        row()
                            .child(
                                Button::new("cache-policy")
                                    .outline()
                                    .label("预览按预算清理")
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.review(CacheCleanup::Policy, cx)
                                    })),
                            )
                            .child(
                                Button::new("cache-completed")
                                    .ghost()
                                    .label("预览清空已完成缓存")
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.review(CacheCleanup::Completed, cx)
                                    })),
                            ),
                    );
                if let Some(msg) = &self.status {
                    d = d.child(msg.clone())
                }
                if self.cleanup.is_some() {
                    d = d.child(
                        row()
                            .child(
                                Button::new("apply-cache")
                                    .danger()
                                    .label("确认清理上述缓存")
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| s.clean(cx))),
                            )
                            .child(Button::new("cancel-cache").ghost().label("取消").on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.status = None;
                                    s.cleanup = None;
                                    cx.notify()
                                }),
                            )),
                    )
                }
            }
        }
        d
    }
}
fn title_owned(text: String) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text)
}
