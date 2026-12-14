use super::*;
use gpui_kit::{assets::IconName, component::Icon};
pub(super) fn blocks() -> [Arc<Image>; 6] {
    macro_rules! png {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../frontend/src/assets/covers/",
                $name,
                ".png"
            ))
            .as_slice()
        };
    }
    [
        png!("Grass"),
        png!("sand"),
        png!("end_stone"),
        png!("dirt"),
        png!("mycelium"),
        png!("crafting_table"),
    ]
    .map(|b| Arc::new(Image::from_bytes(ImageFormat::Png, b.to_vec())))
}
pub(super) const NAMES: [&str; 5] = ["正式版", "测试版与快照", "特殊版本", "历史版本", "其他版本"];
pub(super) fn group(g: &GameVersionEntry) -> usize {
    // The old catalog's April Fools shelf only classifies actual manifest entries.
    if super::facts::special(&g.id) {
        return 2;
    }
    match g.channel.as_str() {
        "release" => 0,
        "snapshot" => 1,
        "historical" => 3,
        _ => 4,
    }
}
fn released(g: &GameVersionEntry) -> String {
    chrono::DateTime::parse_from_rfc3339(&g.released)
        .ok()
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%Y/%m/%d %H:%M")
                .to_string()
        })
        .map_or_else(|| "发布日期未提供".into(), |date| format!("发布于 {date}"))
}
pub(super) fn facts(g: &GameVersionEntry, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .text_size(px(12.5))
        .text_color(cx.theme().muted_foreground)
        .child(
            div()
                .px(px(6.))
                .py(px(3.))
                .border_1()
                .rounded(px(4.))
                .border_color(cx.theme().border)
                .when(group(g) == 0, |d| d.text_color(cx.theme().primary))
                .child(if group(g) == 1 {
                    "测试版 · 快照"
                } else {
                    NAMES[group(g)]
                }),
        )
        .child(released(g))
}
impl Catalog {
    fn game_row(
        &self,
        g: &GameVersionEntry,
        featured: bool,
        key: String,
        cx: &Context<Self>,
    ) -> Button {
        let id = g.id.clone();
        let source = key.clone();
        let mark = self.return_focus.as_ref().filter(|(k, _, _)| k == &key);
        let t = cx.theme();
        let release = group(g) == 0;
        let snapshot = group(g) == 1;
        let feature_title = if release {
            "最新正式版"
        } else if snapshot {
            "最新快照"
        } else {
            NAMES[group(g)]
        };
        let icon = if group(g) == 4 {
            Icon::from(IconName::Box).size(px(30.)).into_any_element()
        } else {
            img(self.blocks[group(g)].clone())
                .size(px(32.))
                .object_fit(ObjectFit::Contain)
                .into_any_element()
        };
        let button = Button::new(SharedString::from(key))
            .ghost()
            .accessibility_label(format!("选择 Minecraft {id}"))
            .flex_1()
            .min_w_0()
            .h(px(if featured { 140. } else { 58. }))
            .px(px(12.))
            .when_some(mark, |b, (_, h, _)| b.track_focus(h))
            .disabled(self.submitting)
            .when(featured, |b| {
                let ink = if release {
                    t.primary
                } else if t.background.l < 0.5 {
                    rgb(0xd9b6ff).into()
                } else {
                    rgb(0x75519f).into()
                };
                b.rounded(px(15.))
                    .bg(t.secondary)
                    .border_1()
                    .border_color(ink.opacity(0.28))
                    .p_0()
                    .tooltip(if release {
                        "选择正式版，下一步可以直接安装或添加模组加载器。"
                    } else {
                        "测试版本可能改变存档格式。建议使用独立的游戏目录和世界副本。"
                    })
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .rounded(px(15.))
                            .overflow_hidden()
                            .bg(linear_gradient(
                                110.,
                                linear_color_stop(ink.opacity(0.025), 0.),
                                linear_color_stop(ink.opacity(0.17), 1.),
                            ))
                            .px(px(21.))
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                crate::ui::column()
                                    .flex_1()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .text_color(ink)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(feature_title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(30.))
                                            .line_height(px(37.))
                                            .font_weight(FontWeight::BOLD)
                                            .truncate()
                                            .child(id.clone()),
                                    )
                                    .child(crate::ui::note(released(g), cx)),
                            )
                            .child(
                                img(crate::art::island(if release { 0 } else { 5 }))
                                    .size(px(114.))
                                    .object_fit(ObjectFit::Contain)
                                    .flex_shrink_0(),
                            )
                            .child(
                                Icon::from(IconName::ChevronRight)
                                    .size(px(18.))
                                    .text_color(ink),
                            ),
                    )
            })
            .when(!featured, |b| {
                b.w_full().child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(icon)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .items_start()
                                .gap(px(2.))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(id.clone()))
                                .child(facts(g, cx)),
                        )
                        .child(
                            Icon::from(IconName::ChevronRight)
                                .size(px(15.))
                                .text_color(cx.theme().muted_foreground),
                        ),
                )
            });
        button.on_click(cx.listener(move |s, _, w, cx| {
            s.return_focus = Some((source.clone(), cx.focus_handle(), s.browse_scroll.offset()));
            s.choose_game(id.clone(), cx);
            let suggested = s.suggested();
            s.name.update(cx, |i, cx| i.set_value(suggested, w, cx));
            let f = s.back_focus.clone();
            w.on_next_frame(move |w, cx| f.focus(w, cx));
        }))
    }
    pub(super) fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.submitting {
            return;
        }
        if let Some(id) = self.game.take() {
            self.remembered.insert(id, self.loader.take());
        }
        self.epoch += 1;
        for l in &mut self.lanes {
            if let Some(r) = l.request.take() {
                r.abort()
            }
        }
        if let Some((_, f, pos)) = self.return_focus.clone() {
            let scroll = self.browse_scroll.clone();
            w.on_next_frame(move |w, cx| {
                scroll.set_offset(pos);
                f.focus(w, cx)
            })
        }
        cx.notify()
    }
    pub(super) fn browser(&self, w: &Window, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let mut d = crate::ui::column().gap_4().child(
            crate::ui::toolbar()
                .child(crate::ui::row().child(crate::ui::heading("选择游戏版本"))
                    .child(crate::ui::explain("versions-guide","游戏版本","日常游玩可选正式版。想尝鲜时，也可以单独安装测试版。","准备加入服务器或使用整合包时，请先核对版本。测试版可能改变存档格式，建议另建世界副本。",cx)))
                .child(div().w(px(320.)).child(
                Input::new(&self.query)
                    .h(px(41.))
                    .aria_label("搜索游戏版本")
                    .prefix(Icon::from(IconName::Search))
                    .disabled(self.catalog_busy),
            )),
        );
        if self.catalog_busy {
            d = d.child("正在读取游戏版本…")
        }
        if let Some(e) = &self.catalog_error {
            d = d.child(div().text_color(t.danger).child(e.clone())).child(
                div().child(
                    Button::new("retry-game-index")
                        .outline()
                        .label("重新读取版本目录")
                        .on_click(cx.listener(|s, _, _, cx| s.fetch_games(cx))),
                ),
            )
        }
        if self.pending.visible() {
            d = d.child(self.pending_panel(cx));
        }
        let text = self.query.read(cx).value().trim().to_lowercase();
        if !text.is_empty() {
            let found: Vec<_> = self
                .games
                .iter()
                .filter(|g| g.id.to_lowercase().contains(&text))
                .collect();
            d = d.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if found.is_empty() {
                        "没有匹配的游戏版本".into()
                    } else {
                        format!("找到 {} 个版本", found.len())
                    }),
            );
            for g in found.iter().take(self.search_limit) {
                d = d.child(self.game_row(g, false, format!("search:{}", g.id), cx))
            }
            if found.is_empty() {
                d = d.child(
                    div().child(
                        Button::new("clear-game-query")
                            .ghost()
                            .label("清除搜索")
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.query.update(cx, |i, cx| i.set_value("", w, cx))
                            })),
                    ),
                )
            }
            if found.len() > self.search_limit {
                d = d.child(
                    div().child(
                        Button::new("more-search")
                            .outline()
                            .label("显示更多版本")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.search_limit += 80;
                                cx.notify()
                            })),
                    ),
                )
            }
        } else {
            let latest: Vec<_> = self
                .featured
                .iter()
                .filter_map(|id| self.games.iter().find(|g| &g.id == id))
                .collect();
            if !latest.is_empty() {
                let mut row = div().w_full().flex().gap(px(16.));
                for g in latest {
                    row = row.child(self.game_row(g, true, format!("latest:{}", g.id), cx));
                }
                d = d.child(row);
            }
            let mut groups = crate::ui::column().gap(px(0.)).child(
                crate::ui::row()
                    .pt_2()
                    .pb_2()
                    .child(crate::ui::section("全部版本"))
                    .child(div().flex_1())
                    .child(
                        Button::new("manual-instance")
                            .ghost()
                            .icon(Icon::from(IconName::SlidersHorizontal))
                            .label("手动创建实例")
                            .tooltip("指定版本和组件，先创建一条游戏记录，稍后再安装。")
                            .on_click(cx.listener(|s, _, w, cx| s.manual(w, cx))),
                    ),
            );
            for (ix, name) in NAMES.iter().copied().enumerate() {
                let mut members = self.games.iter().filter(|g| group(g) == ix);
                let count = members.clone().count();
                if count == 0 {
                    continue;
                }
                let fold = &self.groups[ix];
                let open = fold.open();
                groups = groups.child(
                    Button::new(name)
                        .ghost()
                        .accessibility_label(name)
                        .aria_expanded(open)
                        .w_full()
                        .h(px(58.))
                        .rounded(px(0.))
                        .border_t_1()
                        .border_color(t.border)
                        .px(px(14.))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(
                                    img(self.blocks[ix].clone())
                                        .size(px(30.))
                                        .object_fit(ObjectFit::Contain),
                                )
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(t.muted_foreground)
                                        .child(format!("{count} 个版本")),
                                )
                                .child(fold.arrow(w, cx)),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.groups[ix].toggle(cx.reduce_motion());
                            cx.notify()
                        })),
                );
                if open {
                    for g in members.by_ref().take(self.limits[ix]) {
                        groups =
                            groups.child(self.game_row(g, false, format!("group:{}", g.id), cx))
                    }
                    if count > self.limits[ix] {
                        groups = groups.child(
                            div().p_2().child(
                                Button::new(("more-versions", ix))
                                    .outline()
                                    .label("显示更多版本")
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.limits[ix] += 80;
                                        cx.notify()
                                    })),
                            ),
                        )
                    }
                }
            }
            d = d.child(groups);
        }
        d.when(!text.is_empty(), |d| {
            d.child(
                div().flex().justify_center().py_2().child(
                    Button::new("manual-instance")
                        .ghost()
                        .label("手动创建实例")
                        .on_click(cx.listener(|s, _, w, cx| s.manual(w, cx))),
                ),
            )
        })
    }
}
