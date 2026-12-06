use super::*;

impl Intake {
    pub(in crate::server::intake) fn extension_view(&self, cx: &mut Context<Self>) -> Div {
        let e = &self.extensions;
        let t = cx.theme().clone();
        let scope = if e.target.remote {
            "面板服 · 仅下载到本机".to_owned()
        } else if let Some(v) = &e.target.version {
            format!("{} · Minecraft {v}", loader_label(&e.target.kind))
        } else {
            "可手动筛选 · 不直接写服".into()
        };
        let bar = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .pb_3()
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap_2()
                    .child(
                        Icon::from(Glyph::Server)
                            .size(px(17.))
                            .text_color(t.primary),
                    )
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(
                        if e.target.name.is_empty() {
                            "未选择服务器".into()
                        } else {
                            e.target.name.clone()
                        },
                    ))
                    .child(hint(scope, cx)),
            )
            .child(
                div().flex().gap_2().children(
                    [(false, "发现资源"), (true, "已下载")]
                        .into_iter()
                        .map(|(saved, label)| {
                            Button::new(label)
                                .ghost()
                                .label(label)
                                .when(saved == e.saved, |b| b.bg(t.accent))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if s.extensions.saved == saved {
                                        return;
                                    }
                                    s.stop_read();
                                    s.extensions.feed.suspend();
                                    s.extensions.saved = saved;
                                    s.extensions.note = None;
                                    s.enter_extensions(cx);
                                    cx.notify();
                                }))
                        }),
                ),
            );
        let content = if e.saved {
            self.saved_view(cx).into_any_element()
        } else if let Some(detail) = &e.project {
            div()
                .id("operator-extension-detail")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(self.extension_detail(detail, cx))
                .into_any_element()
        } else {
            self.extension_browse(cx).into_any_element()
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(bar)
            .children(e.note.as_ref().map(|result| {
                match result {
                    Ok(msg) => div()
                        .id("server-resource-notice")
                        .role(Role::Status)
                        .aria_label(msg.clone())
                        .bg(t.secondary)
                        .rounded(px(7.))
                        .p_3()
                        .child(msg.clone()),
                    Err(e) => error("server-resource-operation", e, cx)
                        .bg(t.secondary)
                        .rounded(px(7.))
                        .p_3(),
                }
            }))
            .when(!e.active.is_empty(), |d| d.child(self.progress_view(cx)))
            .child(content)
    }

    fn extension_browse(&self, cx: &mut Context<Self>) -> Div {
        let e = &self.extensions;
        let t = cx.theme().clone();
        let groups = div().flex().flex_wrap().items_center().gap_2().children(
            [
                (Group::Plugin, Glyph::Puzzle),
                (Group::Mod, Glyph::Package),
                (Group::Data, Glyph::Layers),
            ]
            .into_iter()
            .map(|(group, icon)| {
                Button::new(group.label())
                    .outline()
                    .label(group.label())
                    .icon(Icon::from(icon))
                    .when(e.group == group, |b| b.bg(t.accent).border_color(t.primary))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if s.extensions.group == group {
                            return;
                        }
                        s.extensions.group = group;
                        s.reset_extension_loader(w, cx);
                        s.query_extensions(cx)
                    }))
            }),
        );
        let controls = div()
            .flex()
            .flex_wrap()
            .items_end()
            .gap_3()
            .child(
                div()
                    .min_w(px(150.))
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(hint("搜索服主资源", cx))
                    .child(
                        div().h(px(38.)).child(
                            Input::new(&e.input)
                                .h(px(38.))
                                .prefix(Icon::from(Glyph::Search))
                                .aria_label("搜索服主资源"),
                        ),
                    ),
            )
            .child(version_field(&e.source_picker, "资源来源", "全部来源", "", cx).max_w(px(139.)))
            .when(e.group != Group::Data, |d| {
                d.child(
                    version_field(&e.loader_picker, "加载器", "选择加载器", "", cx).max_w(px(133.)),
                )
            })
            .child(
                version_field(
                    &e.version_picker,
                    "Minecraft 版本筛选",
                    "全部 MC 版本",
                    "搜索筛选版本",
                    cx,
                )
                .max_w(px(174.)),
            )
            .when(e.manual, |d| {
                d.child(
                    div()
                        .max_w(px(167.))
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(hint("手动输入 Minecraft 版本", cx))
                        .child(
                            div().h(px(38.)).child(
                                Input::new(&e.manual_input)
                                    .h(px(38.))
                                    .aria_label("手动输入 Minecraft 版本"),
                            ),
                        ),
                )
            })
            .child(
                Button::new("submit-server-resources")
                    .primary()
                    .label("搜索")
                    .h(px(38.))
                    .on_click(cx.listener(|s, _, _, cx| s.query_extensions(cx))),
            );
        let header = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(groups)
            .child(hint(e.group.about(), cx))
            .child(controls)
            .children(e.manifest_error.as_ref().map(|e| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(error(
                        "server-extension-version-list",
                        &format!("版本列表未载入：{e}。仍可手动输入。"),
                        cx,
                    ))
                    .child(
                        Button::new("retry-server-resource-versions")
                            .outline()
                            .label("重试版本列表")
                            .on_click(cx.listener(|s, _, _, cx| s.load_extension_games(cx))),
                    )
            }));
        let rows = cx.processor(|s, i: usize, _, cx| {
            let lanes = &s.extensions.feed.lanes;
            let left = lanes[0].rows.len();
            let (lane, index) = if i < left { (0, i) } else { (1, i - left) };
            let Some(row) = lanes[lane].rows.get(index) else {
                return div().into_any_element();
            };
            s.extension_project_row(SOURCES[lane], row, cx)
                .into_any_element()
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(header)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(subtitle(if e.term.is_empty() {
                        format!("热门{}", e.group.label())
                    } else {
                        "搜索结果".into()
                    }))
                    .child(hint(
                        format!(
                            "{} · {} · {}",
                            e.source.map_or("全部来源", source_name),
                            loader_label(&e.loader),
                            e.version.as_deref().unwrap_or("全部版本")
                        ),
                        cx,
                    )),
            )
            .when(e.listed > 0, |d| {
                d.child(list(e.list.clone(), rows).flex_1().min_h_0().w_full())
            })
            .children(
                SOURCES
                    .into_iter()
                    .enumerate()
                    .filter(|(_, source)| e.source.is_none_or(|wanted| wanted == *source))
                    .map(|(i, source)| self.source_footer(i, source, cx)),
            )
    }

    fn source_footer(&self, i: usize, source: ResourceSource, cx: &mut Context<Self>) -> Div {
        let lane = &self.extensions.feed.lanes[i];
        let mut footer = div().flex().items_center().gap_2();
        if let Some((offset, e)) = &lane.issue {
            let offset = *offset;
            footer = footer
                .child(error(
                    if i == 0 {
                        "modrinth-extension-error"
                    } else {
                        "curseforge-extension-error"
                    },
                    &format!("{} · {e}", source_name(source)),
                    cx,
                ))
                .child(
                    Button::new(("retry-server-source", i))
                        .outline()
                        .label("重试")
                        .on_click(
                            cx.listener(move |s, _, _, cx| s.load_extension_lane(i, offset, cx)),
                        ),
                );
        } else if lane.pending() {
            footer = footer.child(hint(format!("正在读取 {}…", source_name(source)), cx));
        } else if let Some(page) = &lane.page {
            if lane.rows.is_empty() {
                footer = footer.child(hint(
                    format!("{} 没有匹配的项目。", source_name(source)),
                    cx,
                ));
            }
            if page.has_more {
                let offset = page.offset + page.limit;
                footer = footer.child(
                    Button::new(("more-server-resources", i))
                        .outline()
                        .label(format!("加载更多 {}", source_name(source)))
                        .on_click(
                            cx.listener(move |s, _, _, cx| s.load_extension_lane(i, offset, cx)),
                        ),
                );
            }
        }
        footer
    }

    fn extension_project_row(
        &self,
        source: ResourceSource,
        p: &ResourceProject,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.theme().clone();
        let project = p.clone();
        let heading = title(p);
        let original = (heading != p.title).then_some(p.title.as_str());
        let access =
            original.map_or_else(|| heading.to_owned(), |name| format!("{heading}（{name}）"));
        let tags = crate::catalog::facts::tags(&p.categories)
            .into_iter()
            .take(2)
            .collect::<Vec<_>>()
            .join(" · ");
        div().w_full().pb(px(7.)).child(
            Button::new(SharedString::from(format!(
                "host-project:{}:{}",
                source.id(),
                p.project_id
            )))
            .ghost()
            .w_full()
            .h_auto()
            .accessibility_label(format!("查看项目：{access}"))
            .p_0()
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(8.))
                    .bg(t.secondary)
                    .hover(|d| d.bg(t.button_hover))
                    .child(self.project_badge(p.icon_url.as_deref(), heading, px(46.), cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(heading.to_owned()),
                            )
                            .children(original.map(|name| hint(name.to_owned(), cx)))
                            .children(
                                p.summary
                                    .as_ref()
                                    .map(|s| hint(s.clone(), cx).line_clamp(2)),
                            )
                            .when(!tags.is_empty(), |d| d.child(hint(tags, cx))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap_1()
                            .flex_shrink_0()
                            .child(hint(source_name(source), cx))
                            .children(p.downloads.map(|n| {
                                hint(
                                    format!("{} 次下载", crate::catalog::facts::count(Some(n))),
                                    cx,
                                )
                            })),
                    )
                    .child(
                        Icon::from(Glyph::ChevronRight)
                            .size(px(15.))
                            .text_color(t.muted_foreground),
                    ),
            )
            .on_click(
                cx.listener(move |s, _, w, cx| s.open_extension(source, project.clone(), w, cx)),
            ),
        )
    }

    pub(super) fn project_badge(
        &self,
        url: Option<&str>,
        name: &str,
        size: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.theme().clone();
        let gallery = &self.extensions.art;
        let art = gallery.read(cx).loaded(url);
        if let Some(url) = url
            && !gallery.read(cx).knows(url)
        {
            let gallery = gallery.clone();
            let url = url.to_owned();
            cx.defer(move |cx| gallery.update(cx, |g, cx| g.want(Some(&url), cx)));
        }
        let badge = div()
            .size(size)
            .flex_shrink_0()
            .rounded(px(7.))
            .bg(t.muted)
            .flex()
            .items_center()
            .justify_center();
        if let Some(art) = art {
            badge.child(
                img(art)
                    .size_full()
                    .rounded(px(7.))
                    .object_fit(ObjectFit::Contain),
            )
        } else {
            badge.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.primary)
                    .child(name.chars().next().unwrap_or('·').to_string()),
            )
        }
    }

    fn extension_detail(&self, d: &ProjectDetail, cx: &mut Context<Self>) -> Div {
        let is_dep = !d.trail.is_empty();
        let e = &self.extensions;
        let shown = title(&d.project);
        let name = if let Some(item) = d.trail.last() {
            d.title.as_deref().unwrap_or(&item.label)
        } else {
            shown
        };
        let original = (!is_dep && shown != d.project.title).then_some(d.project.title.as_str());
        let header = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div().flex().child(
                    back(
                        "host-project-back",
                        if is_dep {
                            "返回上一级项目"
                        } else {
                            "返回资源列表"
                        },
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        if let Some(d) = &mut s.extensions.project
                            && d.trail.pop().is_some()
                        {
                            s.read_extension_files(0, cx);
                        } else {
                            s.stop_read();
                            s.extensions.project = None;
                            s.enter_extensions(cx);
                        }
                        cx.notify();
                    })),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(self.project_badge(
                        if is_dep {
                            None
                        } else {
                            d.project.icon_url.as_deref()
                        },
                        name,
                        px(56.),
                        cx,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(subtitle(name.to_owned()))
                            .children(original.map(|text| hint(text.to_owned(), cx)))
                            .when(!is_dep, |d0| {
                                d0.children(d.project.summary.as_ref().map(|s| hint(s.clone(), cx)))
                            }),
                    ),
            )
            .child(hint(
                format!(
                    "{} · {} · {}",
                    source_name(d.source),
                    loader_label(&e.loader),
                    if e.group == Group::Data {
                        "只保存 ZIP，不修改任何世界。"
                    } else if d
                        .game
                        .as_ref()
                        .is_some_and(|game| e.target.stage_for(&e.loader, game).is_some())
                    {
                        "可只下载，也可加入待执行改动；只有确认维护后才生效。"
                    } else {
                        "仅下载到本机。"
                    }
                ),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .justify_between()
                    .gap_3()
                    .pb_3()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(subtitle("可用发行文件 · 正式版优先"))
                    .when(!is_dep, |p| {
                        p.child(
                            version_field(
                                &e.file_picker,
                                "发行文件的游戏版本",
                                "选择游戏版本",
                                "搜索发行版的游戏版本",
                                cx,
                            )
                            .max_w(px(260.)),
                        )
                    }),
            );
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .pb_4()
            .child(header)
            .children(d.files.iter().map(|row| self.extension_file(d, row, cx)));
        if let Some((offset, err)) = &d.error {
            let offset = *offset;
            body = body.child(error("server-file-error", err, cx)).child(
                div().flex().child(
                    Button::new("retry-host-files")
                        .outline()
                        .label("重试")
                        .on_click(
                            cx.listener(move |s, _, _, cx| s.read_extension_files(offset, cx)),
                        ),
                ),
            );
        } else if self.waiting {
            body = body.child(hint("正在读取发行文件…", cx));
        } else if let Some(page) = &d.page {
            if d.files.is_empty() {
                body = body.child(hint("没有适配的发行文件。试试重新选择游戏版本。", cx));
            }
            if page.has_more {
                let offset = page.offset + page.limit;
                body = body.child(
                    div().flex().child(
                        Button::new("more-host-files")
                            .outline()
                            .label("加载更多发行文件")
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.read_extension_files(offset, cx)),
                            ),
                    ),
                );
            }
        } else if d.game.is_none() {
            body = body.child(hint("先选择游戏版本，再查看可用发行文件。", cx));
        }
        body
    }

    fn extension_file(
        &self,
        d: &ProjectDetail,
        file: &ResourceFile,
        cx: &mut Context<Self>,
    ) -> Div {
        let e = &self.extensions;
        let game = d.game.as_deref().unwrap_or("");
        let mut controls = div().flex().flex_wrap().gap_2();
        if let Some(choice) = can_acquire(file, d.source, e.group, &e.loader, game) {
            let staged =
                e.target.stage_for(&choice.loader, game).is_some() && e.group != Group::Data;
            let choice = Arc::new(choice);
            for (action, label) in [(false, "只下载"), (true, "下载并准备安装")] {
                if action && !staged {
                    continue;
                }
                let choice = choice.clone();
                let button = Button::new(SharedString::from(format!(
                    "ext-file:{action}:{}",
                    file.file_id
                )))
                .label(label)
                .accessibility_label(format!("{label}：{}", file_name(file)))
                .disabled(e.writing)
                .on_click(cx.listener(move |s, _, _, cx| s.use_extension(&choice, action, cx)));
                controls = controls.child(if action {
                    button.primary()
                } else {
                    button.outline()
                });
            }
        } else {
            controls = controls.child(hint("没有可校验的安装文件，或来源不提供下载。", cx));
        }
        let source_facts = release_detail(file);
        let size = file
            .size_bytes
            .map(|n| format!(" · {:.1} MiB", n as f64 / 1048576.))
            .unwrap_or_default();
        panel(cx)
            .child(subtitle(file_name(file).to_owned()))
            .child(hint(format!("{source_facts}{size}"), cx))
            .when(
                file.availability == AcquisitionAvailability::CompatibilityUnknown,
                |d| {
                    d.child(hint(
                        "来源的兼容信息有限；下载后仍会核对文件，准备安装时还会验证目标。",
                        cx,
                    ))
                },
            )
            .children(
                file.dependencies
                    .iter()
                    .filter(|dep| {
                        matches!(
                            dep.kind,
                            DependencyKind::Required | DependencyKind::Optional
                        )
                    })
                    .map(|dep| {
                        let required = dep.kind == DependencyKind::Required;
                        let label = e
                            .dependency_names
                            .get(&dep.project_id)
                            .cloned()
                            .unwrap_or_else(|| dep.project_id.clone());
                        let target = FileTarget {
                            project_id: dep.project_id.clone(),
                            pin: dep.file_id.clone(),
                            label: label.clone(),
                        };
                        Button::new(SharedString::from(format!(
                            "ext-dependency:{}:{}",
                            file.file_id, dep.project_id
                        )))
                        .ghost()
                        .label(format!(
                            "{}前置 · {label}",
                            if required { "必需" } else { "可选" }
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(d) = &mut s.extensions.project
                                && d.trail.len() < 16
                                && d.project.project_id != target.project_id
                                && !d.trail.iter().any(|n| {
                                    n.project_id == target.project_id && n.pin == target.pin
                                })
                            {
                                d.trail.push(target.clone());
                                s.read_extension_files(0, cx);
                            }
                        }))
                    }),
            )
            .child(controls)
    }
}
