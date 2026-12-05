use super::*;
impl Render for Catalog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let muted = t.muted_foreground;
        let border = t.border;
        let busy = self.submitting;
        let section = |label: &'static str| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_lg()
                .child(label)
        };
        let mut page = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(px(30.))
                    .font_weight(FontWeight::BOLD)
                    .child("下载游戏"),
            )
            .child(
                div()
                    .pt_4()
                    .border_t_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(section("Minecraft 版本"))
                    .child(
                        div().w(px(340.)).h(px(38.)).child(
                            Select::new(&self.versions)
                                .accessibility_label("Minecraft 版本")
                                .placeholder(if self.catalog_busy {
                                    "正在读取游戏版本…"
                                } else {
                                    "选择游戏版本"
                                })
                                .search_placeholder("搜索版本，如 1.21.1")
                                .menu_width(px(380.))
                                .disabled(busy || self.games.is_empty()),
                        ),
                    ),
            );
        if let Some(error) = &self.catalog_error {
            page = page
                .child(div().text_color(t.danger).child(error.clone()))
                .child(
                    Button::new("retry-games")
                        .outline()
                        .label("重试游戏目录")
                        .on_click(cx.listener(|s, _, _, cx| s.fetch_games(cx))),
                )
        }
        if self.game.is_some() {
            page = page
                .child(section("加载器"))
                .child(
                    div()
                        .text_color(muted)
                        .text_sm()
                        .child(if self.loader.is_some() {
                            "只安装已选版本的加载器。"
                        } else {
                            "当前为原版，也可以选择一个加载器。"
                        }),
                );
            for (ix, lane) in self.lanes.iter().enumerate() {
                let installable = lane
                    .entry
                    .as_ref()
                    .is_some_and(|e| e.can_try_install() && !e.versions.is_empty());
                let selected = self
                    .loader
                    .as_ref()
                    .filter(|(i, _)| *i == ix)
                    .map(|(_, v)| v.as_str());
                let caption = if lane.loading {
                    "正在查询…"
                } else if lane.error.is_some() && !installable {
                    "暂不可用"
                } else if let Some(v) = selected {
                    v
                } else if !installable {
                    "暂无可安装版本"
                } else {
                    "不添加"
                };
                let header = div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(img(lane.art.clone()).size(px(32.)))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(LANES[ix].1)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .text_color(if selected.is_some() { t.primary } else { muted })
                            .child(caption.to_owned())
                            .child(lane.fold.arrow(window, cx)),
                    );
                let mut group = div()
                    .flex()
                    .flex_col()
                    .border_b_1()
                    .border_color(border)
                    .pb_2()
                    .child(
                        Button::new(("loader-lane", ix))
                            .ghost()
                            .accessibility_label(format!("{} 加载器", LANES[ix].1))
                            .h(px(48.))
                            .w_full()
                            .p_0()
                            .child(header)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.lanes[ix].fold.toggle(cx.reduce_motion());
                                cx.notify()
                            })),
                    );
                if lane.fold.open() {
                    let info = if let Some(e) = &lane.error {
                        e.clone()
                    } else if let Some(e) = &lane.entry {
                        if installable {
                            format!(
                                "{} 个发行版{}",
                                e.versions.len(),
                                if e.availability
                                    == ylmcl_contract::AcquisitionAvailability::CompatibilityUnknown
                                {
                                    " · 可尝试安装，未逐版验证"
                                } else {
                                    ""
                                }
                            )
                        } else {
                            e.note
                                .clone()
                                .unwrap_or_else(|| "没有适用于此游戏版本的发行版".into())
                        }
                    } else {
                        caption.into()
                    };
                    group = group.child(
                        div()
                            .px_2()
                            .pb_1()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .text_color(muted)
                                    .child(info),
                            )
                            .children(lane.error.as_ref().map(|_| {
                                Button::new(("retry-lane", ix))
                                    .ghost()
                                    .label("重试")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |s, _, _, cx| s.fetch_lane(ix, cx)))
                            }))
                            .child(
                                div().w(px(240.)).h(px(36.)).child(
                                    Select::new(&lane.picker)
                                        .accessibility_label(format!("{} 版本", LANES[ix].1))
                                        .placeholder("选择加载器版本")
                                        .search_placeholder("查找版本")
                                        .menu_width(px(340.))
                                        .disabled(busy || !installable),
                                ),
                            ),
                    );
                }
                page = page.child(group);
            }
            if self.loader.is_some() {
                page = page.child(
                    Button::new("clear-loader")
                        .ghost()
                        .label("清除加载器，使用原版")
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.loader = None;
                            s.sync_choices(false, cx);
                            cx.notify()
                        })),
                )
            }
            page = page
                .child(section("创建实例"))
                .child(
                    div()
                        .max_w(px(460.))
                        .child(Input::new(&self.name).disabled(busy)),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("create-install")
                                .primary()
                                .label("创建并安装")
                                .disabled(busy || self.request(cx).is_none())
                                .on_click(cx.listener(|s, _, _, cx| s.submit(true, cx))),
                        )
                        .child(
                            Button::new("only-create")
                                .outline()
                                .label("仅创建实例")
                                .disabled(busy || self.request(cx).is_none())
                                .on_click(cx.listener(|s, _, _, cx| s.submit(false, cx))),
                        ),
                );
        }
        if let Some(msg) = &self.note {
            page = page.child(div().text_sm().child(msg.clone()))
        }
        if let Some((_, Some(task))) = &self.receipt {
            let task = task.clone();
            page =
                page.child(
                    Button::new("reopen-job")
                        .outline()
                        .label("查看安装任务")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(CatalogEvent::OpenJob(task.clone()))
                        })),
                )
        }
        if let Some((id, _)) = &self.receipt {
            let id = id.clone();
            page = page.child(
                Button::new("open-new")
                    .outline()
                    .label("在首页查看实例")
                    .on_click(
                        cx.listener(move |_, _, _, cx| cx.emit(CatalogEvent::Open(id.clone()))),
                    ),
            )
        }
        page
    }
}
