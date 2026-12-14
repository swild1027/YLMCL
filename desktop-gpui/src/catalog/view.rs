use super::*;
use gpui_kit::{assets::IconName, component::Icon};
impl Catalog {
    fn set_loader(
        &mut self,
        next: Option<(usize, String)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let suggested = self.suggested();
        let auto = self.name.read(cx).value().is_empty()
            || self.name.read(cx).value().as_ref() == suggested;
        self.loader = next;
        self.note = None;
        self.receipt = None;
        if auto {
            let n = self.suggested();
            self.name.update(cx, |s, cx| s.set_value(n, w, cx))
        }
        cx.notify()
    }
    fn components(&self, w: &Window, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let mut d = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(crate::ui::row().child(crate::ui::section("模组加载器"))
                        .child(crate::ui::tag("可选",t.muted_foreground))
                        .child(crate::ui::explain("loader-guide","模组加载器","加载器让游戏能使用对应的模组。玩原版可以直接安装。","按模组标注的游戏版本和加载器选择。Forge、NeoForge 与 Fabric 的模组不一定通用。可展开各项查看版本和可用性。",cx)))
                    .when(self.loader.is_some(), |d| {
                        d.child(
                            Button::new("clear-loader")
                                .outline()
                                .label("清除组件")
                                .disabled(self.submitting)
                                .on_click(cx.listener(|s, _, w, cx| s.set_loader(None, w, cx))),
                        )
                    }),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(t.muted_foreground)
                    .mb(px(10.))
                    .child("玩原版可以直接安装。需要模组时，请选它支持的加载器。"),
            );
        for (ix, l) in self.lanes.iter().enumerate() {
            let name = if ix == 0 {
                "Fabric Loader"
            } else {
                LANES[ix].1
            };
            let selected = self.loader.as_ref().filter(|(i, _)| *i == ix);
            let ok = l.entry.as_ref().is_some_and(|e| e.can_try_install()) && !l.choices.is_empty();
            let caption = if l.loading {
                "查询中…"
            } else if let Some((_, v)) = selected {
                v
            } else if ok {
                "不添加"
            } else if l.error.is_some() {
                "暂不可用"
            } else {
                "无兼容版本"
            };
            d = d.child(
                Button::new(("loader-group", ix))
                    .ghost()
                    .w_full()
                    .h(px(58.))
                    .rounded(px(0.))
                    .px(px(12.))
                    .border_t_1()
                    .border_color(t.border)
                    .accessibility_label(name)
                    .aria_expanded(l.fold.open())
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(img(l.art.clone()).size(px(32.)))
                            .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(name))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(if selected.is_some() {
                                        t.primary
                                    } else {
                                        t.muted_foreground
                                    })
                                    .child(caption.to_owned()),
                            )
                            .child(l.fold.arrow(w, cx)),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.lanes[ix].fold.toggle(cx.reduce_motion());
                        cx.notify()
                    })),
            );
            if l.fold.open() {
                if l.loading {
                    d = d.child(format!("正在查询 {name} 的发行版本…"))
                } else if !ok {
                    d = d.child(
                        l.entry
                            .as_ref()
                            .and_then(|e| e.note.clone())
                            .unwrap_or_else(|| "没有可选发行版。".into()),
                    )
                }
                if ok {
                    d = d.child(
                        Button::new(("no-loader", ix))
                            .ghost()
                            .justify_start()
                            .label(format!("不添加 {name}"))
                            .disabled(self.submitting)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if s.loader.as_ref().is_some_and(|(i, _)| *i == ix) {
                                    s.set_loader(None, w, cx)
                                }
                            })),
                    );
                    for c in l.choices.iter().take(l.limit) {
                        let v = c.value.clone();
                        let checked = selected.is_some_and(|(_, value)| value == &v);
                        d = d.child(
                            Button::new(SharedString::from(format!("{ix}:{v}")))
                                .ghost()
                                .w_full()
                                .h(px(46.))
                                .accessibility_label(format!("{name} {v}"))
                                .toggled(checked)
                                .disabled(self.submitting)
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .items_start()
                                                .child(v.clone())
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .text_color(t.muted_foreground)
                                                        .child(c.detail.clone()),
                                                ),
                                        )
                                        .when(checked, |b| {
                                            b.child(
                                                Icon::from(IconName::Check).text_color(t.primary),
                                            )
                                        }),
                                )
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.set_loader(Some((ix, v.clone())), w, cx)
                                })),
                        )
                    }
                    if l.choices.len() > l.limit {
                        d = d.child(
                            div().child(
                                Button::new(("more-loaders", ix))
                                    .outline()
                                    .label("显示更多版本")
                                    .accessibility_label(format!("显示更多 {name} 版本"))
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.lanes[ix].limit += 24;
                                        cx.notify()
                                    })),
                            ),
                        )
                    }
                }
            }
            if let Some(err) = &l.error
                && (l.fold.open() || selected.is_some())
            {
                d = d
                    .child(crate::ui::message(
                        format!("未能读取 {name} 的版本列表。{err}"),
                        true,
                        cx,
                    ))
                    .child(
                        div().flex().child(
                            Button::new(("retry-loader", ix))
                                .outline()
                                .label(format!("重试 {name}"))
                                .disabled(l.loading)
                                .on_click(cx.listener(move |s, _, _, cx| s.fetch_lane(ix, cx))),
                        ),
                    )
            }
        }
        if let Some((ix, v)) = &self.loader
            && !self.lanes[*ix].loading
            && !self.lanes[*ix].choices.iter().any(|x| x.value == *v)
        {
            d = d.child(
                div()
                    .text_color(t.danger)
                    .child("此前选择的组件不可用。请重新选择，或清除组件后安装原版。"),
            )
        }
        d
    }
}
impl Render for Catalog {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(game) = self.game.as_ref() else {
            return div()
                .id("game-browser-scroll")
                .size_full()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.browse_scroll)
                .child(self.browser(w, cx))
                .into_any_element();
        };
        let title = format!("Minecraft {game}");
        let g = self.games.iter().find(|g| &g.id == game);
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .py(px(15.))
            .child(img(self.blocks[g.map_or(0, browse::group)].clone()).size(px(52.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .children(g.map(|g| browse::facts(g, cx))),
            )
            .child(
                Button::new("return-game-list")
                    .outline()
                    .track_focus(&self.back_focus)
                    .accessibility_label("返回游戏版本列表")
                    .icon(Icon::from(IconName::ArrowLeft))
                    .label("返回")
                    .disabled(self.submitting)
                    .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
            );

        let plan = self.plan(w, cx);
        let lanes = self.components(w, cx);
        div()
            .id("game-config-scroll")
            .size_full()
            .min_h_0()
            .track_scroll(&self.config_scroll)
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(header)
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(if w.viewport_size().width < px(1080.) {
                                18.
                            } else {
                                28.
                            }))
                            .child(lanes)
                            .child(
                                plan.w(relative(0.34))
                                    .min_w(px(302.))
                                    .max_w(px(396.))
                                    .flex_shrink_0(),
                            ),
                    ),
            )
            .into_any_element()
    }
}
