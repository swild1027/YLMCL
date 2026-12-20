use super::*;
use ylmcl_contract::AcquisitionAvailability as Availability;
impl Resources {
    pub(super) fn detail_view(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.project.as_ref().unwrap();
        let t = cx.theme().clone();
        let title = p.localized_title.as_ref().unwrap_or(&p.title).clone();
        let mut d = div().flex().flex_col().gap(px(12.)).child(
            div().flex().child(
                Button::new("resource-back")
                    .ghost()
                    .track_focus(&self.back)
                    .icon(Icon::from(IconName::ArrowLeft))
                    .label("返回资源目录")
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.project = None;
                        s.stop_fetching_files();
                        s.files_error = None;
                        crate::catalog_feed::restore_focus(
                            s.return_row.as_ref().map(|r| r.1.clone()),
                            w,
                            cx,
                        );
                        cx.notify()
                    })),
            ),
        );
        d = d.children(self.editions_view(p, cx));
        let mut links = div().flex().flex_wrap().gap_2();
        let official = artwork::site(
            p.project_url.as_deref(),
            &["modrinth.com", "www.curseforge.com", "curseforge.com"],
        );
        let mcmod = artwork::site(
            p.mcmod_url.as_deref(),
            &["www.mcmod.cn", "mcmod.cn", "search.mcmod.cn"],
        )
        .or_else(|| {
            let mut u = reqwest::Url::parse("https://search.mcmod.cn/s").ok()?;
            u.query_pairs_mut().append_pair("key", &p.title);
            Some(u.to_string())
        });
        for (key, label, url) in [
            (
                "source-page",
                format!(
                    "查看 {}",
                    if p.source_id == ResourceSource::Modrinth.id() {
                        "Modrinth"
                    } else {
                        "CurseForge"
                    }
                ),
                official,
            ),
            (
                "mcmod-page",
                if p.mcmod_url.is_some() {
                    "MC 百科"
                } else {
                    "在 MC 百科搜索"
                }
                .into(),
                mcmod,
            ),
        ] {
            if let Some(url) = url {
                links = links.child(
                    Button::new(key)
                        .ghost()
                        .label(label)
                        .child(ui::icon(IconName::ArrowUpRight))
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
            }
        }
        d =
            d.child(
                ui::row()
                    .gap_4()
                    .p_5()
                    .rounded(px(14.))
                    .bg(t.secondary)
                    .child(
                        img(self
                            .art
                            .read(cx)
                            .image(p.icon_url.as_deref(), &self.fallback))
                        .size(px(82.))
                        .flex_shrink_0()
                        .rounded(px(12.))
                        .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(24.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(title),
                            )
                            .children(p.summary.clone().map(|text| {
                                div().text_sm().text_color(t.muted_foreground).child(text)
                            }))
                            .child(links),
                    ),
            );
        if let Some(result) = self
            .delivery
            .as_ref()
            .filter(|d| d.project == p.project_id && d.source == p.source_id)
        {
            let job = result.job.clone();
            let mut actions = div().flex().flex_wrap().gap_2().when(!result.retired, |d| {
                d.child(
                    Button::new("go-resource-task")
                        .outline()
                        .label("查看下载任务")
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let job = job.clone();
                            s.navigate(w, cx, move |d, _, cx| d.open_transfers(Some(job), cx));
                        })),
                )
            });
            if let Some(r) = &result.receipt {
                let id = result.instance.clone();
                let mods = self.category == Cat::Mod;
                let receipt = ylmcl_contract::ResourceHandleRequest {
                    instance_id: id.clone(),
                    receipt_id: r.receipt_id.clone(),
                };
                let key = result.job.clone();
                let expected_receipt = r.receipt_id.clone();
                actions = actions
                    .child(
                        Button::new("receipt-target")
                            .ghost()
                            .label("管理这份游戏")
                            .on_click(cx.listener(move |s, _, w, cx| {
                                let id = id.clone();
                                s.navigate(w, cx, move |d, w, cx| d.manage(&id, mods, w, cx));
                            })),
                    )
                    .child(
                        Button::new("receipt-check")
                            .outline()
                            .label("核对文件收据")
                            .on_click(cx.listener(move |s, _, _, cx| {
                                let key = key.clone();
                                let expected_receipt = expected_receipt.clone();
                                let req = receipt.clone();
                                let svc = s.service.clone();
                                let j = s.rt.spawn_blocking(move || svc.check_resource_file(req));
                                cx.spawn(async move |v, cx| {
                                    let r = j
                                        .await
                                        .map_err(|e| e.to_string())
                                        .and_then(|r| r.map_err(|e| e.message));
                                    let _ = v.update(cx, |s, cx| {
                                        if let Some(d) =
                                            s.delivery.as_mut().filter(|d| {
                                                d.job == key && d.receipt.as_ref().is_some_and(|r| r.receipt_id == expected_receipt)
                                            })
                                        {
                                            d.status = r.map_or_else(
                                                |e| e,
                                                |v| super::tools::check_label(v).into(),
                                            );
                                            cx.notify()
                                        }
                                    });
                                })
                                .detach();
                            })),
                    )
            }
            d = d.child(
                div()
                    .p_3()
                    .bg(t.secondary)
                    .rounded(px(7.))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(
                        self.game_label(&result.instance, cx)
                            .map(|name| ui::note(format!("目标游戏　{name}"), cx)),
                    )
                    .child(result.status.clone())
                    .child(actions),
            );
        }
        let uses_loader = matches!(self.category, Cat::Mod | Cat::Modpack);
        let mut options = vec![Choice::new("", "全部加载器", "")];
        if let Some(files) = &self.files {
            for id in &files.available_loaders {
                if id != "datapack" {
                    options.push(Choice::new(id, id, ""))
                }
            }
        }
        if !self.loader_id.is_empty() && !options.iter().any(|c| c.value == self.loader_id) {
            options.push(Choice::new(&self.loader_id, &self.loader_id, ""))
        }
        let show_loader = uses_loader && options.len() > 1;
        picker::sync(
            &self.project_fields().loader,
            options,
            Some(&self.loader_id),
            w,
            cx,
        );
        d = d.child(
            div()
                .border_t_1()
                .border_color(t.border)
                .pt_3()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_lg()
                        .child("选择发行版"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child("游戏版本")
                        .child(
                            div().w(px(164.)).h(px(36.)).child(
                                Field::new(&self.project_fields().game)
                                    .accessibility_label("资源游戏版本")
                                    .placeholder("来源未提供版本")
                                    .disabled(self.game_id.is_none()),
                            ),
                        )
                        .when(show_loader, |d| {
                            d.child(
                                div().w(px(148.)).h(px(36.)).child(
                                    Field::new(&self.project_fields().loader)
                                        .accessibility_label("加载器"),
                                ),
                            )
                        }),
                ),
        );
        if self.file_busy {
            d = d.child("正在读取发行版…")
        }
        if let Some(e) = &self.files_error {
            d = d.child(div().text_color(t.danger).child(e.clone())).child(
                div().child(
                    Button::new("retry-files")
                        .outline()
                        .label("重试读取发行版")
                        .on_click(cx.listener(|s, _, _, cx| {
                            let offset = s
                                .files
                                .as_ref()
                                .filter(|f| f.page.has_more)
                                .map_or(0, |f| f.page.offset.saturating_add(f.page.limit));
                            s.read_files(offset, cx)
                        })),
                ),
            )
        }
        if let Some(files) = &self.files {
            if files.files.is_empty() {
                d = d.child(
                    files
                        .empty_reason
                        .clone()
                        .unwrap_or_else(|| "当前筛选没有匹配的发行版。".into()),
                )
            }
            for f in &files.files {
                let next = f.clone();
                let name = f
                    .version_name
                    .as_ref()
                    .or(f.version_number.as_ref())
                    .unwrap_or(&f.file_name);
                let facts = format!(
                    "{} · {}{}",
                    f.published_at
                        .as_deref()
                        .and_then(|s| s.get(..10))
                        .unwrap_or("日期未提供"),
                    f.size_bytes
                        .map_or_else(|| "大小未提供".into(), crate::transfers::bytes),
                    if f.availability == Availability::SourceRestricted {
                        " · 来源受限"
                    } else {
                        ""
                    }
                );
                d = d.child(
                    Button::new(SharedString::from(format!("file:{}", f.file_id)))
                        .ghost()
                        .w_full()
                        .h(px(63.))
                        .border_t_1()
                        .rounded(px(0.))
                        .border_color(t.border)
                        .accessibility_label(format!("查看文件 {name}"))
                        .tooltip(format!("{}\n查看目标和依赖项，确认后再安装", f.file_name))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .gap_3()
                                .items_center()
                                .child(
                                    div().text_sm().text_color(t.primary).child(
                                        match f.release_channel.as_deref() {
                                            Some("release") => "正式版",
                                            Some("beta") => "Beta",
                                            Some("alpha") => "Alpha",
                                            Some(s) => s,
                                            None => "未注明",
                                        }
                                        .to_owned(),
                                    ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .items_start()
                                        .child(
                                            div()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(name.clone()),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_sm()
                                                .text_color(t.muted_foreground)
                                                .child(f.file_name.clone()),
                                        ),
                                )
                                .child(div().text_sm().text_color(t.muted_foreground).child(facts))
                                .child(Icon::from(IconName::ChevronRight)),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| s.inspect(next.clone(), w, cx))),
                )
            }
            if files.page.has_more {
                let n = files.page.offset.saturating_add(files.page.limit);
                d = d.child(
                    div().child(
                        Button::new("more-files")
                            .outline()
                            .label("更多发行版")
                            .disabled(self.file_busy)
                            .on_click(cx.listener(move |s, _, _, cx| s.read_files(n, cx))),
                    ),
                )
            }
        } else if self.game_id.is_none() {
            d = d.child("来源尚未公布可选的游戏版本。")
        }
        d
    }
}
