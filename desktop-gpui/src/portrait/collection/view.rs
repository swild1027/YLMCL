use super::*;
use gpui_kit::assets::IconName as Glyph;

fn caption(name: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(name.into())
}
fn model(slim: bool) -> &'static str {
    if slim { "纤细" } else { "经典" }
}

impl Portrait {
    pub(in crate::portrait) fn collection_view(
        &self,
        current: Div,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let Some(b) = &self.collection else {
            return current;
        };
        let t = cx.theme();
        let busy = b.writing || self.saving || self.picker_open || b.reading;
        let draft = b.draft.is_some();
        let bar = ui::row()
            .gap_1()
            .flex_shrink_0()
            .child(
                ui::tab("my-skins", "我的皮肤", Glyph::Shirt, !b.current, cx)
                    .disabled(busy || draft)
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.focus.focus(w, cx);
                        if let Some(b) = &mut s.collection {
                            b.current = false;
                            b.result = None
                        }
                        s.switch_camera(cx)
                    })),
            )
            .child(
                ui::tab("skin-current", "当前外观", Glyph::UserRound, b.current, cx)
                    .disabled(busy || draft)
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.focus.focus(w, cx);
                        s.show_current(cx)
                    })),
            )
            .child(div().flex_1())
            .when(!b.current && !draft, |d| {
                d.child(
                    Button::new("refresh-saved-skins")
                        .ghost()
                        .icon(ui::icon(Glyph::RefreshCw))
                        .accessibility_label("刷新衣柜和账号")
                        .tooltip("刷新皮肤文件和可用账号")
                        .disabled(busy || b.loading)
                        .on_click(cx.listener(|s, _, _, cx| s.load_collection(0, None, cx))),
                )
                .child(
                    Button::new("open-skins-folder")
                        .ghost()
                        .icon(ui::icon(Glyph::FolderOpen))
                        .accessibility_label("打开皮肤文件夹")
                        .tooltip("直接管理收藏的 PNG 文件，修改后刷新衣柜。")
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| s.locate_collection(false, cx))),
                )
            });
        let mut body = if b.current {
            current
        } else if let Some(skin) = &b.draft {
            self.draft_view(b, skin, busy, cx)
        } else {
            self.cards_view(b, busy, cx)
        };
        if !b.current
            && let Some(message) = &b.result
        {
            let (text, warning) = match message {
                Ok(line) => (line, false),
                Err(error) => (error, true),
            };
            body = body.child(
                div()
                    .id("collection-result")
                    .test_support()
                    .role(if warning { Role::Alert } else { Role::Status })
                    .aria_label(text.clone())
                    .child(ui::message(text.clone(), warning, cx)),
            );
        }
        let epoch = self.collection_epoch;
        ui::column()
            .w((w.viewport_size().width * 0.505).clamp(px(320.), px(457.)))
            .flex_shrink_0()
            .min_h_0()
            .gap_3()
            .pt_2()
            .px_4()
            .pb_3()
            .child(crate::intake::form_target(cx, move |s, paths, w, cx| {
                if s.changing_skin()
                    || s.picker_open
                    || s.collection
                        .as_ref()
                        .is_none_or(|b| b.draft.is_some() || b.reading)
                {
                    w.push_notification("请先保存或取消正在试穿的皮肤。", cx);
                    return;
                }
                let work = FileWork::Tokio(s.runtime.clone());
                crate::intake::modal_file(paths, &work, w, cx, move |s, kind, path, w, cx| {
                    if s.collection_epoch != epoch {
                        return;
                    }
                    if matches!(
                        kind,
                        ylmcl_app::intake::Kind::Skin | ylmcl_app::intake::Kind::Image
                    ) {
                        s.import_to_collection(path, cx);
                    } else {
                        w.push_notification("衣柜只接受 PNG 皮肤。", cx)
                    }
                })
            }))
            .child(bar)
            .child(
                div()
                    .border_t_1()
                    .border_color(t.border)
                    .pt_3()
                    .id("collection-scroll")
                    .pl_1()
                    .pr_1()
                    .max_h(
                        (w.viewport_size().height - px(238.))
                            .max(px(212.))
                            .min(px(505.)),
                    )
                    .overflow_y_scroll()
                    .child(body),
            )
    }

    fn cards_view(&self, b: &Book, busy: bool, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let mut body = ui::column().gap_3().child(
            ui::row()
                .gap_2()
                .child(
                    Button::new("store-current-skin")
                        .outline()
                        .label("收藏当前造型")
                        .icon(ui::icon(Glyph::Heart))
                        .disabled(self.skin.is_none() || busy)
                        .tooltip(
                            "把当前角色显示的皮肤作为一份独立 PNG 保存，也可以给别的账号使用。",
                        )
                        .on_click(cx.listener(|s, _, w, cx| s.draft_current(w, cx))),
                )
                .child(
                    Button::new("add-wardrobe-png")
                        .outline()
                        .label("添加 PNG…")
                        .icon(ui::icon(Glyph::Plus))
                        .disabled(busy)
                        .tooltip("可直接把 PNG 拖进衣柜，先试穿再收藏。")
                        .on_click(cx.listener(|s, _, _, cx| s.choose_collection_png(cx))),
                ),
        );
        if b.reading || b.loading {
            return body.child(ui::note(
                if b.reading {
                    "正在读取皮肤…"
                } else {
                    "正在打开衣柜…"
                },
                cx,
            ));
        }
        if b.total == 0 {
            body = body.child(
                ui::column()
                    .bg(t.background)
                    .rounded(px(13.))
                    .p_4()
                    .gap_2()
                    .child(
                        ui::row()
                            .gap_2()
                            .child(ui::icon(Glyph::Shirt).size(px(21.)).text_color(t.primary))
                            .child(caption("把喜欢的皮肤放在这里")),
                    )
                    .child(ui::note(
                        "拖入 PNG 试穿，或收藏当前造型。保存后，选一张皮肤就能给不同角色换装。",
                        cx,
                    ))
                    .child(ui::note("收藏保存在本机，换账号也能找到。", cx)),
            );
        } else {
            let mut grid = ui::column().gap_2();
            for (r, chunk) in b.cards.chunks(4).enumerate() {
                let mut line = ui::row().gap_2();
                for (i, card) in chunk.iter().enumerate() {
                    let ix = r * 4 + i;
                    let active = b.chosen == Some(ix);
                    let title = format!("{} · {}", card.asset.name, model(card.look.slim));
                    line = line.child(
                        Button::new(("saved-skin", ix))
                            .ghost()
                            .toggled(active)
                            .disabled(busy)
                            .accessibility_label(title.clone())
                            .tooltip(format!(
                                "{title} · {} × {}\n单击试穿，确认后才会应用。",
                                card.asset.width, card.asset.height
                            ))
                            .flex_1()
                            .min_w_0()
                            .h(px(88.))
                            .p_0()
                            .child(
                                ui::column()
                                    .items_center()
                                    .justify_center()
                                    .gap_1()
                                    .size_full()
                                    .bg(if active {
                                        t.primary.opacity(0.11)
                                    } else {
                                        t.background
                                    })
                                    .border_1()
                                    .border_color(if active { t.primary } else { t.border })
                                    .rounded(px(11.))
                                    .px_1()
                                    .child(
                                        img(card.look.face.clone()).size(px(43.)).rounded(px(5.)),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .truncate()
                                            .max_w_full()
                                            .child(card.asset.name.clone()),
                                    ),
                            )
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(b) = &mut s.collection {
                                    if b.loading || b.writing || ix >= b.cards.len() {
                                        return;
                                    }
                                    b.chosen = Some(ix);
                                    b.fit_recipient();
                                    b.result = None;
                                }
                                s.switch_camera(cx);
                            })),
                    );
                }
                for _ in chunk.len()..4 {
                    line = line.child(div().flex_1())
                }
                grid = grid.child(line)
            }
            body = body.child(grid);
            if b.total > PAGE {
                let offset = b.offset;
                body = body.child(
                    ui::row()
                        .justify_between()
                        .child(
                            Button::new("prev-skins")
                                .ghost()
                                .label("上一页")
                                .disabled(offset == 0 || busy)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.load_collection(offset.saturating_sub(PAGE), None, cx)
                                })),
                        )
                        .child(ui::note(
                            format!("{} / {}", offset / PAGE + 1, b.total.div_ceil(PAGE)),
                            cx,
                        ))
                        .child(
                            Button::new("next-skins")
                                .ghost()
                                .label("下一页")
                                .disabled(offset + PAGE >= b.total || busy)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.load_collection(offset + PAGE, None, cx)
                                })),
                        ),
                );
            }
            if let Some(card) = b.selected() {
                let title = format!("{} · {}模型", card.asset.name, model(card.look.slim));
                body = body.child(
                    ui::row()
                        .gap_2()
                        .child(div().min_w_0().flex_1().child(caption(title).truncate()))
                        .child(
                            Button::new("locate-saved-png")
                                .ghost()
                                .label("定位 PNG")
                                .icon(ui::icon(Glyph::FolderOpen))
                                .disabled(busy)
                                .tooltip("在文件管理器中选中这张皮肤。")
                                .on_click(cx.listener(|s, _, _, cx| s.locate_collection(true, cx))),
                        ),
                );
                body = body.child(
                    ui::row().gap_2().child("穿给").child(
                        div().min_w_0().flex_1().h(px(36.)).child(
                            Field::new(&b.picker)
                                .accessibility_label("换装目标")
                                .placeholder("选择角色或账号")
                                .disabled(busy || b.people.is_empty()),
                        ),
                    ),
                );
                if let Some(person) = b.recipient() {
                    let provider = person.provider();
                    let (label, note) = match provider {
                        Provider::Local => (
                            "应用到这个离线身份",
                            "同一离线身份共用本机皮肤。不会切换账号，服务器内显示取决于游戏环境。",
                        ),
                        Provider::Minecraft => (
                            "复制路径并打开 Minecraft 官网",
                            "在官网核对登录角色，选择对应模型。上传时在文件名框粘贴路径，由你确认。",
                        ),
                        Provider::LittleSkin => (
                            "复制路径并打开 LittleSkin",
                            "在文件名框粘贴路径。上传可能消耗积分，完成后到网站衣柜为角色穿戴。",
                        ),
                    };
                    body = body
                        .child(
                            Button::new("wear-saved-skin")
                                .primary()
                                .w_full()
                                .h(px(38.))
                                .label(if b.writing { "正在核对…" } else { label })
                                .disabled(busy)
                                .accessibility_label(format!("{label} · {}", person.name))
                                .on_click(cx.listener(|s, _, _, cx| s.use_saved_skin(cx))),
                        )
                        .child(ui::note(note, cx));
                    if provider == Provider::LittleSkin {
                        body = body.child(
                            crate::ui::row().child(
                                Button::new("little-closet")
                                    .ghost()
                                    .label("已上传，去 LittleSkin 衣柜")
                                    .disabled(busy)
                                    .on_click(|_, _, cx| {
                                        cx.open_url("https://littleskin.cn/user/closet")
                                    }),
                            ),
                        );
                    }
                } else {
                    body = body.child(ui::note("请选择换装目标。也可以在账号管理中添加身份。", cx))
                }
            } else if !b.cards.is_empty() {
                body = body.child(ui::note("选择一张皮肤试穿，再决定给哪个角色使用。", cx));
            }
        }
        if b.skipped > 0 {
            body = body.child(ui::note(
                format!("{} 个文件未能读取，原件已保留。", b.skipped),
                cx,
            ))
        }
        body
    }
    fn draft_view(&self, b: &Book, draft: &Skin, busy: bool, cx: &Context<Self>) -> Div {
        let legacy = draft.encoded.get(16..24).is_some_and(|p| p[..4] != p[4..]);
        let mut bar = ui::row().gap_2();
        for slim in [false, true] {
            bar = bar.child(
                Button::new(if slim { "draft-slim" } else { "draft-classic" })
                    .outline()
                    .flex_1()
                    .label(if slim {
                        "纤细 · 3 像素"
                    } else {
                        "经典 · 4 像素"
                    })
                    .toggled(draft.slim == slim)
                    .when(draft.slim == slim, |btn| btn.icon(ui::icon(Glyph::Check)))
                    .disabled(busy || slim && legacy)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(b) = &mut s.collection
                            && let Some(p) = &mut b.draft
                        {
                            Arc::make_mut(p).slim = slim;
                            b.result = None;
                        }
                        s.switch_camera(cx);
                    })),
            );
        }
        ui::column()
            .gap_3()
            .child(caption("收藏皮肤"))
            .child(Input::new(&b.input).aria_label("收藏名称").disabled(busy))
            .child(ui::note("手臂宽度", cx))
            .child(bar)
            .child(ui::note(
                if legacy {
                    "旧版长方形皮肤使用经典模型。"
                } else {
                    "观察肩膀和手臂的接缝。切换模型只影响穿戴方式。"
                },
                cx,
            ))
            .child(ui::note("只保存一份 PNG，当前角色的穿戴保持不变。", cx))
            .child(
                ui::row()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-skin-draft")
                            .ghost()
                            .label("取消")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(b) = &mut s.collection {
                                    b.discard_draft(cx);
                                    b.result = None
                                }
                                s.switch_camera(cx)
                            })),
                    )
                    .child(
                        Button::new("save-skin-draft")
                            .primary()
                            .label(if b.writing {
                                "正在保存…"
                            } else {
                                "保存到衣柜"
                            })
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.save_draft_skin(cx))),
                    ),
            )
    }
}
