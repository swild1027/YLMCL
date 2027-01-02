//! Home is a launcher. Selection changes the game on stage, only the primary
//! action starts work. Details remain reachable without covering the view.
use crate::{
    Desktop, Page,
    player::{self, Row},
    preferences::Preferences,
    ui,
};
use gpui_kit::{
    assets::IconName,
    base::TestSupportExt as _,
    component::{
        ActiveTheme, Disableable, Icon, WindowExt,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        input::Input,
    },
    prelude::FluentBuilder as _,
    *,
};

fn quiet(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(13.))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}
fn glyph(name: IconName) -> Icon {
    Icon::from(name).size(px(17.))
}

/// The scrim is local to the title and controls. No filter over a user's
/// image as a whole, and no duplicate decoded scene for the two modes.
fn on_art(b: Button, artwork: bool, cx: &App) -> Button {
    if !artwork {
        return b.ghost();
    }
    b.custom(
        ButtonCustomVariant::new(cx)
            .foreground(white())
            .color(black())
            .hover(white().opacity(0.18))
            .active(white().opacity(0.26)),
    )
}

// A terraced silhouette in the foreground colour of the primary action.
fn play_mark(ink: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), w, _| {
            let at = |x: f32, y: f32| {
                point(
                    bounds.origin.x + bounds.size.width * x / 22.,
                    bounds.origin.y + bounds.size.height * y / 22.,
                )
            };
            let mut p = PathBuilder::fill();
            p.move_to(at(3., 1.));
            for (x, y) in [
                (6., 1.),
                (6., 3.),
                (10., 3.),
                (10., 5.),
                (13., 5.),
                (13., 7.),
                (17., 7.),
                (17., 9.),
                (20., 9.),
                (20., 13.),
                (17., 13.),
                (17., 15.),
                (13., 15.),
                (13., 17.),
                (10., 17.),
                (10., 19.),
                (6., 19.),
                (6., 21.),
                (3., 21.),
            ] {
                p.line_to(at(x, y));
            }
            p.close();
            w.paint_path(p.build().expect("fixed launch glyph"), ink)
        },
    )
    .size(px(21.))
}

impl Desktop {
    pub(crate) fn open_library(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.before_page(Page::Library, cx);
        self.set_page(Page::Library, cx);
        self.library_rows.start();
        self.library_search
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.refresh_player();
        self.read_pools(cx);
        cx.notify()
    }

    fn home_tile(&self, row: &Row, selected: bool, cx: &Context<Self>) -> Div {
        let item = &row.instance;
        let key = item.id.clone();
        let manage = key.clone();
        let t = cx.theme();
        let detail = player::subtitle(item);
        let label = row.display_name();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .h(px(88.))
            .pr(px(10.))
            .rounded(px(13.))
            .border_1()
            .bg(linear_gradient(
                105.,
                linear_color_stop(
                    if selected {
                        t.primary.opacity(0.174)
                    } else {
                        t.secondary
                    },
                    0.,
                ),
                linear_color_stop(
                    if selected {
                        t.primary.opacity(0.065)
                    } else {
                        t.secondary.opacity(0.71)
                    },
                    1.,
                ),
            ))
            .border_color(if selected {
                t.primary.opacity(0.70)
            } else {
                t.border.opacity(0.38)
            })
            .hover(|d| {
                d.bg(ui::row_hover(
                    if selected { t.accent } else { t.secondary },
                    cx,
                ))
                .border_color(t.primary.opacity(if selected { 0.9 } else { 0.55 }))
            })
            .child(ui::row_body(
                Button::new(SharedString::from(format!("choose-{key}")))
                    .accessibility_label(label.clone())
                    .toggled(selected)
                    .tooltip(format!(
                        "{}\n{}\n{}\n单击可切换本次选择。游戏窗口打开后，下次会从这里继续。",
                        label,
                        detail,
                        crate::java::path_text(&item.game_dir)
                    ))
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .p_0()
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .gap(px(11.))
                            .pl(px(14.))
                            .child(
                                img(row.artwork()).load_on_paint()
                                    .size(px(56.))
                                    .object_fit(ObjectFit::Contain)
                                    .flex_shrink_0(),
                            )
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
                                            .w_full()
                                            .truncate()
                                            .text_size(px(16.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(label),
                                    )
                                    .child(
                                        quiet(
                                            if item.installed {
                                                detail.clone()
                                            } else {
                                                format!("{detail}  ·  待安装")
                                            },
                                            cx,
                                        )
                                        .w_full()
                                        .truncate(),
                                    ),
                            ),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if !selected || s.home_selection.is_reading() {
                            s.preview_game(key.clone());
                            cx.notify();
                        }
                    })),
            ))
            .when(selected, |d| {
                d.child(glyph(IconName::Check).text_color(t.primary))
            })
            .child(
                Button::new(SharedString::from(format!("manage-{manage}")))
                    .ghost()
                    .accessibility_label(format!("管理 {}", row.display_name()))
                    .tooltip(format!(
                        "查看「{}」的世界、模组和启动设置",
                        row.display_name()
                    ))
                    .size(px(30.))
                    .p_0()
                    .icon(glyph(IconName::SlidersHorizontal).text_color(t.muted_foreground))
                    .on_click(cx.listener(move |s, _, w, cx| s.manage(&manage, false, w, cx))),
            )
    }

    /// A shortcut to the same wardrobe across the player workspace. It
    /// represents the launcher character, never a promise of a game's login.
    pub(super) fn wardrobe_shortcut(
        &self,
        owner: WeakEntity<Desktop>,
        page: Page,
        height: f32,
        cx: &App,
    ) -> Button {
        let library = page == Page::Library;
        let visible = !self.portrait.read(cx).wardrobe && !self.account_overlay;
        let t = cx.theme();
        let width = height * 0.71;
        let trigger = self.portrait_trigger.clone();
        Button::new(if library {
            "library-wardrobe"
        } else {
            "game-wardrobe"
        })
        .track_focus(&self.portrait_trigger)
        .ghost()
        .p_0()
        .rounded(px(11.))
        .h(px(height))
        .w(px(width))
        .flex_shrink_0()
        .accessibility_label("我的衣柜")
        .tooltip("打开我的衣柜。这里展示启动器角色，每份游戏的启动身份可单独设置。")
        .child(
            div()
                .size_full()
                .relative()
                .child(
                    div()
                        .absolute()
                        .left(relative(0.19))
                        .right(relative(0.19))
                        .bottom(relative(0.033))
                        .h(px(4.))
                        .rounded_full()
                        .bg(t.foreground.opacity(0.12)),
                )
                .when(visible, |d| d.child(self.portrait.clone()))
                .when(!visible, |d| {
                    d.children(
                        self.sidebar_poster
                            .clone()
                            .map(|im| img(im).object_fit(ObjectFit::Contain).size_full()),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .right_0()
                        .bottom_0()
                        .rounded_full()
                        .bg(t.background.opacity(0.92))
                        .p(px(3.))
                        .child(
                            ui::icon(IconName::Shirt)
                                .size(px(12.))
                                .text_color(t.primary),
                        ),
                ),
        )
        .on_click(move |_, w, cx| {
            let owner = owner.clone();
            let trigger = trigger.clone();
            w.defer(cx, move |w, cx| {
                if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
                    return;
                }
                let _ = owner.update(cx, |s, cx| {
                    if s.page == page && !s.account_overlay && !s.portrait.read(cx).wardrobe {
                        trigger.focus(w, cx);
                        s.open_wardrobe(false, w, cx);
                    }
                });
            });
        })
    }

    fn dressing_room(&self, height: f32, artwork: bool, cx: &Context<Self>) -> Div {
        let poster = self.portrait.read(cx).wardrobe || self.account_overlay;
        div()
            .flex()
            .flex_col()
            .items_center()
            .flex_shrink_0()
            .child(
                on_art(Button::new("open-wardrobe"), artwork, cx)
                    .track_focus(&self.portrait_trigger)
                    .accessibility_label("打开玩家衣柜")
                    .tooltip("打开衣柜，查看角色与皮肤")
                    .bg(transparent_black())
                    .w(px(height * 0.71))
                    .h(px(height))
                    .p_0()
                    .child(
                        div()
                            .size_full()
                            .relative()
                            .when(artwork, |b| {
                                b.child(
                                    div()
                                        .absolute()
                                        .left(relative(0.18))
                                        .right(relative(0.18))
                                        .bottom(relative(0.038))
                                        .h(relative(0.04))
                                        .rounded_full()
                                        .bg(black().opacity(0.40)),
                                )
                            })
                            .when(!poster, |p| p.child(self.portrait.clone()))
                            .when(poster, |p| {
                                p.children(
                                    self.sidebar_poster.clone().map(|im| {
                                        img(im).object_fit(ObjectFit::Contain).size_full()
                                    }),
                                )
                            }),
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.open_wardrobe(false, w, cx))),
            )
            .child(
                on_art(Button::new("identity-wardrobe"), artwork, cx)
                    .track_focus(&self.identity_trigger)
                    .accessibility_label("当前身份与外观")
                    .icon(glyph(IconName::Shirt))
                    .label("衣柜")
                    .rounded(px(12.))
                    .px_3()
                    .on_click(cx.listener(|s, _, w, cx| s.open_wardrobe(true, w, cx))),
            )
    }

    fn play_button(&self, row: &Row, cx: &Context<Self>) -> Button {
        let item = &row.instance;
        let id = item.id.clone();
        let installed = item.installed;
        let task = self.badge.installation(&id);
        let locked = self.game_launch.active() && task.is_none();
        let removing=self.removing(&id);
        let label = if removing {
            "正在删除…"
        } else if locked {
            match (
                self.game_launch.game() == Some(&id),
                self.home_selection.window_seen,
            ) {
                (true, true) => "游戏已打开",
                (true, false) => "正在启动…",
                (false, true) => "其他游戏已打开",
                (false, false) => "其他游戏正在启动…",
            }
        } else if let Some((_, description)) = &task {
            *description
        } else if installed {
            "启动游戏"
        } else {
            "安装游戏"
        };
        Button::new("play")
            .primary()
            .accessibility_label(label)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(if installed && task.is_none() {
                        play_mark(cx.theme().primary_foreground).into_any_element()
                    } else {
                        Icon::from(IconName::Download)
                            .size(px(22.))
                            .into_any_element()
                    })
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(19.))
                            .line_height(px(26.))
                            .child(label),
                    ),
            )
            .min_w(px(226.))
            .h(px(57.))
            .rounded(px(13.))
            .when(task.is_some(), |b| {
                b.tooltip("打开正在处理这份游戏的任务，查看进度或继续。")
            })
            .when(locked, |b| {
                b.tooltip("可以先选择下一份游戏。当前游戏结束后再继续。")
            })
            .when(!locked && !installed && task.is_none(), |b| {
                b.tooltip("先准备游戏文件。如有上次中断的安装，会先打开它供你确认。")
            })
            .disabled(removing || locked || self.home_selection.is_reading() || self.starting_install)
            .on_click(cx.listener(move |s, _, w, cx| {
                if let Some((task, _)) = &task {
                    s.browse_focus = w.focused(cx);
                    s.open_transfers(Some(task.clone()), cx)
                } else if installed {
                    s.launch(id.clone(), cx.global::<Preferences>().launch_window, w);
                    cx.notify()
                } else {
                    s.install_existing(id.clone(), cx)
                }
            }))
    }

    fn game_caption(&self, row: &Row, size: f32, artwork: bool, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let item = &row.instance;
        let primary = if artwork { white() } else { t.foreground };
        let secondary = if artwork {
            rgb(0xe5eeec).into()
        } else {
            t.muted_foreground
        };
        let identity = self
            .shelf
            .as_ref()
            .map(|s| s.launch_identity_label())
            .unwrap_or_else(|| "正在确认启动身份…".into());
        let mut actions = div().flex().items_center().gap(px(8.)).mt(px(22.)).child(
            match self.launch_status(&item.id, true, cx) {
                Some(status) => status.into_any_element(),
                None => self.play_button(row, cx).into_any_element(),
            },
        );
        for (mods, button, label, icon) in [
            (
                false,
                "card-manage",
                "管理实例",
                IconName::SlidersHorizontal,
            ),
            (true, "card-mods", "管理 Mod", IconName::Puzzle),
        ] {
            let id = item.id.clone();
            actions = actions.child(
                on_art(Button::new(button), artwork, cx)
                    .size(px(45.))
                    .p_0()
                    .rounded(px(12.))
                    .accessibility_label(label)
                    .icon(Icon::from(icon).size(px(20.)))
                    .tooltip(if mods {
                        format!("查看「{}」的模组和可用更新", item.name)
                    } else {
                        format!("管理「{}」的世界、启动设置和文件", item.name)
                    })
                    .on_click(cx.listener(move |s, _, w, cx| s.manage(&id, mods, w, cx))),
            );
        }
        let components = player::subtitle(item);
        div()
            .flex()
            .flex_col()
            .items_start()
            .min_w_0()
            .flex_1()
            .text_color(primary)
            .gap(px(5.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .w_full()
                    .min_w_0()
                    .child(
                        img(row.artwork()).load_on_paint()
                            .size(px(34.))
                            .flex_shrink_0()
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        div()
                            .id("game-version")
                            .text_color(secondary)
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .min_w_0()
                            .truncate()
                            .child(components.clone())
                            .tooltip(move |w, cx| {
                                component::tooltip::Tooltip::new(components.clone()).build(w, cx)
                            }),
                    ),
            )
            .child(
                div()
                    .id("game-name")
                    .w_full()
                    .max_w(relative(if artwork { 0.73 } else { 0.97 }))
                    .relative()
                    .top(px(5. * self.selection_offset(cx)))
                    .opacity(1. - self.selection_offset(cx) * 0.3)
                    .text_size(px(size))
                    .line_height(px(size * 1.26))
                    .font_weight(FontWeight::BOLD)
                    .truncate()
                    .child(row.display_name())
                    .tooltip({
                        let text = format!("{}\n{}", item.name, item.game_dir.display());
                        move |w, cx| component::tooltip::Tooltip::new(text.clone()).build(w, cx)
                    }),
            )
            .child(
                div()
                    .text_color(secondary)
                    .text_size(px(14.))
                    .child(identity),
            )
            .children(item.play_note.clone().map(|note| {
                let id = item.id.clone();
                on_art(Button::new("inline-note"), artwork, cx)
                    .accessibility_label("编辑游戏便签")
                    .max_w_full()
                    .tooltip(note.clone())
                    .child(div().truncate().child(note.clone()))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.open_note(id.clone(), Some(note.clone()), w, cx)
                    }))
            }))
            .child(actions)
    }

    fn welcome(&self, artwork: bool, cx: &Context<Self>) -> Div {
        let ready = !self.home_selection.is_reading() && self.player_note.is_empty();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .gap_3()
            .text_color(if artwork {
                white()
            } else {
                cx.theme().foreground
            })
            .child(
                img(crate::art::island(0))
                    .size(px(58.))
                    .object_fit(ObjectFit::Contain),
            )
            .child(
                div()
                    .text_size(px(38.))
                    .line_height(px(50.))
                    .font_weight(FontWeight::BOLD)
                    .child(if ready {
                        "从第一个世界开始"
                    } else if self.home_selection.is_reading() {
                        "正在读取游戏…"
                    } else {
                        "暂时找不到你的游戏"
                    }),
            )
            .when(ready, |d| {
                d.child(div().child("选择 Minecraft 版本，或带上你喜欢的整合包。"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .mt(px(14.))
                            .child(
                                Button::new("first-download")
                                    .primary()
                                    .accessibility_label("下载游戏")
                                    .child(Icon::from(IconName::Download).size(px(20.)))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
                                            .text_size(px(18.))
                                            .child("下载游戏"),
                                    )
                                    .h(px(54.))
                                    .min_w(px(180.))
                                    .rounded(px(12.))
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .on_click(cx.listener(|s, _, w, cx| s.open_catalog(w, cx))),
                            )
                            .child(
                                on_art(Button::new("first-import"), artwork, cx)
                                    .label("导入本地整合包")
                                    .tooltip(
                                        "也可以把整合包、世界、模组或其他本地资料直接拖进窗口。",
                                    )
                                    .h(px(44.))
                                    .on_click(cx.listener(|s, _, w, cx| s.import_pack(w, cx))),
                            )
                            .child(
                                on_art(Button::new("first-library"), artwork, cx)
                                    .label("找回已有游戏")
                                    .h(px(44.))
                                    .child(glyph(IconName::ChevronRight))
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        s.discovery.update(cx, |d, cx| d.show_search(cx));
                                        s.open_library(w, cx)
                                    })),
                            ),
                    )
            })
    }
    fn scene(
        &self,
        active: Option<&Row>,
        width: f32,
        height: f32,
        margin: f32,
        solo: bool,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let art = self.home_scene.read(cx);
        let artwork = art.has_backdrop();
        let prefs = *cx.global::<Preferences>();
        let rich = prefs.effects.rich(prefs.resources);
        let h = if !artwork {
            294.
        } else if solo {
            (height - 60.).max(330.)
        } else if active.is_none()
            && !self.home_selection.is_reading()
            && self.player_note.is_empty()
        {
            (height - 229.).clamp(364., (width * 0.54).clamp(398., 810.))
        } else {
            // Keep the whole resource strip on a typical desktop. At
            // minimum height the entire game switcher takes priority.
            let height_limit = if height >= 714. {
                (height - 377.).max(343.)
            } else {
                (height - 58.) * 0.616
            };
            ((height - 58.) * 0.62)
                .min(height_limit)
                .clamp(324., (width * 0.413).clamp(350., 730.))
        };
        let inset = (h * 0.125).clamp(30., 72.);
        let long = active.is_some_and(|row| row.instance.name.chars().take(19).count() > 18);
        let title_size = if long {
            (width * 0.028).clamp(28., 42.)
        } else {
            (width * 0.0415).clamp(36., 60.)
        };
        let shade = Hsla::from(rgb(0x071012));
        div()
            .w_full()
            .relative()
            .h(px(h))
            .flex_shrink_0()
            .overflow_hidden()
            .when(!artwork, |d| d.bg(theme.secondary))
            .children(art.backdrop(px(h)).map(|picture| {
                div()
                    .id("home-hero-art")
                    .test_support()
                    .absolute()
                    .inset_0()
                    .child(picture)
                    .child(div().absolute().inset_0().bg(linear_gradient(
                        90.,
                        linear_color_stop(shade.opacity(0.88), 0.),
                        linear_color_stop(shade.opacity(0.), 0.70),
                    )))
                    .child(div().absolute().inset_0().bg(linear_gradient(
                        180.,
                        linear_color_stop(shade.opacity(0.), 0.34),
                        linear_color_stop(shade.opacity(0.76), 1.),
                    )))
                    .when(rich && theme.background.l < 0.5, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .right_0()
                                .h(px(inset))
                                .bg(linear_gradient(
                                    180.,
                                    linear_color_stop(theme.background.opacity(0.), 0.),
                                    linear_color_stop(theme.background, 1.),
                                )),
                        )
                    })
            }))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .px(px(margin))
                    .pb(px(inset))
                    .flex()
                    .items_end()
                    .gap_6()
                    .child(if let Some(row) = active {
                        self.game_caption(row, title_size, artwork, cx)
                    } else {
                        self.welcome(artwork, cx)
                    })
                    .child(self.dressing_room((h * 0.465).clamp(132., 236.), artwork, cx)),
            )
    }

    fn home_actions(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                Button::new("home-import")
                    .ghost()
                    .icon(glyph(IconName::PackagePlus))
                    .label("导入整合包")
                    .tooltip("也可以把整合包、世界、模组或其他本地资料直接拖进窗口。")
                    .on_click(cx.listener(|s, _, w, cx| s.import_pack(w, cx))),
            )
            .child(
                Button::new("home-download")
                    .ghost()
                    .icon(glyph(IconName::Plus))
                    .label("下载游戏")
                    .on_click(cx.listener(|s, _, w, cx| s.open_catalog(w, cx))),
            )
    }

    // The title alone settles on a selection change. Keep the hit targets
    // still and do not request another frame once the change has settled.
    fn selection_offset(&self, cx: &App) -> f32 {
        if cx.reduce_motion() {
            return 0.;
        }
        self.selected_at.map_or(0., |at| {
            (1. - at.elapsed().as_secs_f32() / 0.18)
                .clamp(0., 1.)
                .powi(3)
        })
    }

    pub(crate) fn player_panel(
        &self,
        width: f32,
        height: f32,
        margin: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        if self.selection_offset(cx) > 0. {
            window.request_animation_frame();
        }
        let shelf = self.shelf.as_ref();
        let active = shelf.and_then(|s| s.current());
        let t = cx.theme();
        let layout = self.home_layout.read(cx).layout();
        let shelves = layout
            .shelves(
                active.is_some(),
                !self.home_selection.is_reading() || shelf.is_some(),
            )
            .collect::<Vec<_>>();
        let missing = self.home_scene.read(cx).missing_active_picture();
        let same = active.is_some_and(|r| self.game_launch.game() == Some(&r.instance.id));
        let status = (self.game_launch.active() != same) && !self.game_launch.message().is_empty();
        let message = if self.game_launch.active() && !same {
            let launching = shelf
                .and_then(|s| {
                    s.rows
                        .iter()
                        .find(|r| Some(&r.instance.id) == self.game_launch.game())
                })
                .map(Row::display_name)
                .unwrap_or_else(|| "上一次启动".into());
            format!("{launching} · {}", self.game_launch.message())
        } else {
            self.game_launch.message().to_owned()
        };
        let storage_attention = shelf.and_then(|s| s.storage_attention);
        let solo = shelves.is_empty()
            && layout.note().is_none()
            && !missing
            && !status
            && self.player_note.is_empty();
        let mut content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(22.))
            .px(px(margin))
            .pb(px(32.))
            .pt(px(16.))
            .when(status, |d| {
                let id = self.game_launch.game().cloned();
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .bg(t.secondary)
                        .child(
                            div()
                                .id("home-launch-status")
                                .test_support()
                                .role(Role::Status)
                                .aria_label(message.clone())
                                .min_w_0()
                                .flex_1()
                                .text_sm()
                                .child(message),
                        )
                        .when(self.game_launch.missing().is_some(), |d| {
                            d.child(
                                Button::new("prepare-launch-java")
                                    .outline()
                                    .label("处理本次 Java 环境")
                                    .on_click(
                                        cx.listener(|s, _, w, cx| s.show_java_problem(w, cx)),
                                    ),
                            )
                        })
                        .child(
                            Button::new("home-to-session")
                                .ghost()
                                .label("查看运行与诊断")
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.open_launch_diagnostics(id.clone(), w, cx)
                                })),
                        ),
                )
            })
            .when(!self.player_note.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_wrap()
                        .when(storage_attention.is_some(), |d| {
                            d.bg(t.secondary)
                                .rounded(px(12.))
                                .p_3()
                                .child(glyph(IconName::HardDrive).text_color(t.primary))
                        })
                        .child(quiet(self.player_note.clone(), cx).flex_1().min_w(px(244.)))
                        .when_some(storage_attention, |d, area| {
                            d.child(
                                Button::new("review-game-storage")
                                    .outline()
                                    .label("核对存储位置")
                                    .tooltip("直接查看需核对的目录。不会移动游戏或写入新位置。")
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.show_preferences(w, cx);
                                        if s.page == Page::Settings
                                            && let Some(panel) = &s.settings_page
                                        {
                                            panel.update(cx, |p, cx| {
                                                p.review_locations(area, w, cx)
                                            });
                                        }
                                    })),
                            )
                        })
                        .child(
                            Button::new("retry-shelf")
                                .ghost()
                                .label(if storage_attention.is_some() {
                                    "重新读取"
                                } else {
                                    "重新读取游戏"
                                })
                                .disabled(self.home_selection.is_reading())
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.refresh_player();
                                    cx.notify()
                                })),
                        ),
                )
            })
            .when(missing, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(quiet("找不到选中的图片，暂时显示内置山谷。", cx))
                        .child(
                            Button::new("home-scene-missing")
                                .ghost()
                                .label("重新选择图片…")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.show_preferences(w, cx);
                                    if let Some(settings) = &s.settings_page {
                                        settings.update(cx, |settings, cx| {
                                            settings.show_appearance(cx)
                                        });
                                    }
                                })),
                        ),
                )
            })
            .children(layout.note().map(|note| {
                quiet(note.to_owned(), cx)
                    .id("home-layout-player-note")
                    .border_l_2()
                    .border_color(t.primary.opacity(0.65))
                    .pl_3()
                    .py_1()
            }));
        if !shelves.contains(&crate::home_layout::Shelf::Library)
            && (active.is_some() || !self.player_note.is_empty())
        {
            content = content.child(self.home_actions(cx));
        }
        for section in shelves {
            match section {
                crate::home_layout::Shelf::Library => {
                    if let Some((s, row)) = shelf.zip(active) {
                        content = content.child(self.home_shortlist(s, row, width, cx))
                    }
                }
                crate::home_layout::Shelf::Resources => {
                    content = content.child(self.resource_links(width - margin * 2., cx))
                }
            }
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(self.scene(active, width, height, margin, solo, cx))
            .child(content)
    }

    fn home_shortlist(
        &self,
        s: &player::Shelf,
        active: &Row,
        width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let filter = self.search.read(cx).value();
        let rows = s.visible(&filter, false);
        let columns = 3;
        let collapsible = s.rows.len() <= columns;
        let searching = !collapsible || self.shelf_search_open || !filter.is_empty();
        let mut list = div()
            .id("shortlist-scroll")
            .max_h(px(288.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3();
        for chunk in rows.chunks(columns) {
            let mut line = div().w_full().flex().flex_shrink_0().gap(px(14.));
            for row in chunk {
                line = line.child(self.home_tile(row, row.instance.id == active.instance.id, cx));
            }
            if rows.len() > columns {
                for _ in chunk.len()..columns {
                    line = line.child(div().flex_1())
                }
            }
            list = list.child(line)
        }
        if rows.is_empty() {
            list = list.child(
                div()
                    .py_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(quiet("没有匹配的游戏。", cx))
                    .child(
                        Button::new("clear-shelf")
                            .ghost()
                            .label("清除搜索")
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.search.update(cx, |i, cx| i.set_value("", w, cx))
                            })),
                    ),
            );
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_3()
                    .child(
                        Button::new("home-library")
                            .ghost()
                            .accessibility_label("打开实例库")
                            .px_1()
                            .h(px(38.))
                            .child(
                                div()
                                    .text_size(px(21.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("我的游戏"),
                            )
                            .child(quiet(s.rows.len().to_string(), cx))
                            .child(glyph(IconName::ChevronRight))
                            .on_click(cx.listener(|s, _, w, cx| s.open_library(w, cx))),
                    )
                    .child(div().flex_1())
                    .when(searching, |d| {
                        d.child(
                            div()
                                .w(px(if width >= 1100. { 235. } else { 181. }))
                                .capture_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                                    if event.keystroke.key == "escape" {
                                        s.shelf_search_open = false;
                                        s.search.update(cx, |input, cx| input.set_value("", w, cx));
                                        s.player_focus.focus(w, cx);
                                        cx.stop_propagation();
                                        cx.notify();
                                    }
                                }))
                                .child(
                                    Input::new(&self.search)
                                        .aria_label("查找实例")
                                        .prefix(glyph(IconName::Search))
                                        .h(px(34.)),
                                ),
                        )
                    })
                    .when(collapsible, |d| {
                        d.child(
                            Button::new("toggle-shelf-filter")
                                .ghost()
                                .accessibility_label(if searching {
                                    "关闭查找"
                                } else {
                                    "查找游戏"
                                })
                                .icon(glyph(if searching {
                                    IconName::X
                                } else {
                                    IconName::Search
                                }))
                                .p_0()
                                .size(px(34.))
                                .tooltip(if searching {
                                    "关闭查找并清除筛选 · Esc"
                                } else {
                                    "按名称或版本查找游戏"
                                })
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.shelf_search_open = !searching;
                                    if searching {
                                        s.search.update(cx, |i, cx| i.set_value("", w, cx));
                                        s.player_focus.focus(w, cx);
                                    } else {
                                        let focus = s.search.read(cx).focus_handle(cx);
                                        w.defer(cx, move |w, cx| focus.focus(w, cx));
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .child(self.home_actions(cx)),
            )
            .child(list)
    }
}
