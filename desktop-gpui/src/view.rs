use super::{Desktop, Page};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Theme, ThemeMode,
        button::{Button, ButtonVariants},
        input::Input,
    },
    *,
};

pub(super) fn install_theme(page: Page, cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |t| {
        // Values from the default YLMCL launcher theme, not the Kit theme.
        t.background = rgb(0x191c1a).into();
        t.secondary = rgb(0x222723).into();
        t.sidebar = rgb(0x212622).into();
        t.foreground = rgb(0xf0f1ed).into();
        t.muted_foreground = rgb(0xaeb5ab).into();
        t.border = rgb(0x3a423b).into();
        t.primary = rgb(0xc2df9e).into();
        t.primary_foreground = rgb(0x26341b).into();
        t.accent = rgb(0x374033).into();
        t.accent_foreground = t.foreground;
        t.ring = t.primary;
        if page == Page::Operator {
            t.background = rgb(0x141c25).into();
            t.secondary = rgb(0x1b2632).into();
            t.sidebar = rgb(0x101820).into();
            t.foreground = rgb(0xedf1f5).into();
            t.muted_foreground = rgb(0xafbdc9).into();
            t.border = rgb(0x354350).into();
            t.primary = rgb(0xf1bc74).into();
            t.primary_foreground = rgb(0x322411).into();
            t.accent = rgb(0x283644).into();
            t.accent_foreground = t.foreground;
            t.ring = t.primary;
        }
        t.button_primary = t.primary;
        t.button_primary_foreground = t.primary_foreground;
        t.button_primary_hover = rgb(0xcbe5ac).into();
        t.button_primary_active = rgb(0xb2ce91).into();
        t.button = t.secondary;
        t.button_hover = rgb(0x2d342e).into();
        t.button_active = t.accent;
        t.button_foreground = t.foreground;
        t.input = t.border;
        t.font_family = "Segoe UI".into();
        t.font_size = px(14.);
        t.radius = px(7.);
        t.title_bar = t.background;
        t.overlay = black().opacity(0.68);
    });
}

fn brand_glyph(ink: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let xy = |x: f32, y: f32| {
                point(
                    bounds.origin.x + bounds.size.width * x / 30.,
                    bounds.origin.y + bounds.size.height * y / 32.,
                )
            };
            let mut mark = PathBuilder::fill();
            mark.move_to(xy(2., 4.));
            for (x, y) in [
                (9., 4.),
                (9., 12.),
                (14., 12.),
                (14., 18.),
                (17., 18.),
                (17., 12.),
                (22., 12.),
                (22., 4.),
                (29., 4.),
                (29., 16.),
                (23., 16.),
                (23., 22.),
                (18., 22.),
                (18., 31.),
                (10., 31.),
                (10., 22.),
                (5., 22.),
                (5., 16.),
                (2., 16.),
            ] {
                mark.line_to(xy(x, y));
            }
            mark.close();
            window.paint_path(mark.build().expect("fixed YLMCL mark"), ink)
        },
    )
    .size(px(21.))
}
fn heading(label: &str) -> Div {
    div()
        .font_weight(FontWeight::BOLD)
        .text_size(px(30.))
        .child(label.to_owned())
}
fn subdued(s: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(13.))
        .text_color(cx.theme().muted_foreground)
        .child(s.into())
}

impl Desktop {
    fn open_wardrobe(&mut self, from_identity: bool, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt;
        let trigger = if from_identity {
            self.identity_trigger.clone()
        } else {
            self.portrait_trigger.clone()
        };
        trigger.focus(window, cx);
        self.sidebar_poster = self.portrait.read(cx).current_frame();
        self.portrait.update(cx, |p, cx| p.open_wardrobe(cx));
        let owner = cx.weak_entity();
        let portrait = self.portrait.clone();
        window.open_dialog(cx, move |dialog, window, cx| {
            let owner = owner.clone();
            let trigger = trigger.clone();
            dialog
                .centered()
                .title("玩家外观")
                .w(px(f32::from(window.viewport_size().width).min(830.) - 30.))
                .p_0()
                .pt(px(19.))
                .pl(px(25.))
                .bg(cx.theme().secondary)
                .content({
                    let portrait = portrait.clone();
                    move |body, _, _| body.p_0().mt(px(11.)).child(portrait.clone())
                })
                .on_close(move |_, window, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        if let Some(image) = s.sidebar_poster.take() {
                            super::portrait::retire_image(image, cx)
                        }
                        s.portrait.update(cx, |p, cx| p.close_wardrobe(cx));
                        cx.notify()
                    });
                    let trigger = trigger.clone();
                    window.defer(cx, move |w, cx| trigger.focus(w, cx));
                })
        });
        cx.notify()
    }

    fn player_panel(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let t = cx.theme();
        let panel = t.secondary;
        let border = t.border;
        let shelf = self.shelf.as_ref();
        let active = shelf.and_then(|s| {
            s.selected
                .as_ref()
                .and_then(|id| s.rows.iter().find(|r| r.instance.id == *id))
                .or_else(|| s.rows.first())
        });
        let mut scene = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .rounded(px(11.))
            .border_1()
            .border_color(border)
            .bg(panel)
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px((width * 0.17).clamp(116., 218.)))
                    .child(
                        img(self.landscape.clone())
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                    .child(div().absolute().inset_0().bg(black().opacity(0.24))),
            );
        if let Some(row) = active {
            let item = &row.instance;
            let id = item.id.clone();
            let meta = item
                .components
                .iter()
                .map(|part| {
                    format!(
                        "{} {}",
                        match part.id.as_str() {
                            "game" => "Minecraft",
                            "fabric" => "Fabric",
                            "forge" => "Forge",
                            "neoforge" => "NeoForge",
                            name => name,
                        },
                        part.version
                    )
                })
                .collect::<Vec<_>>()
                .join(" · ");
            scene = scene.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .justify_between()
                    .p(px(20.))
                    .child(img(row.art.clone()).size(px(48.)).flex_shrink_0())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(subdued("当前实例", cx))
                            .child(
                                div()
                                    .text_size(px(25.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(item.name.clone()),
                            )
                            .child(subdued(meta, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("play")
                                    .primary()
                                    .label("启动游戏")
                                    .h(px(40.))
                                    .min_w(px(116.))
                                    .disabled(self.launching || self.player_busy || !item.installed)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.launch(
                                            id.clone(),
                                            cx.global::<super::preferences::Preferences>()
                                                .launch_window,
                                        );
                                        cx.notify()
                                    })),
                            )
                            .child(subdued(
                                self.portrait.read(cx).identity().map_or_else(
                                    || "正在核对身份".to_owned(),
                                    |(name, kind, _)| format!("本次使用：{name} · {kind}"),
                                ),
                                cx,
                            )),
                    ),
            );
        } else {
            scene = scene.child(div().p_5().child(if self.player_busy {
                "正在读取实例…"
            } else {
                "此资料目录没有实例"
            }));
        }
        let query = self.search.read(cx).value().to_lowercase();
        let mut list = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child(format!("我的实例　{}", shelf.map_or(0, |s| s.rows.len()))),
            )
            .child(Input::new(&self.search));
        if let Some(s) = shelf {
            for row in s
                .rows
                .iter()
                .filter(|r| {
                    query.is_empty()
                        || r.instance.name.to_lowercase().contains(&query)
                        || r.instance
                            .game_version()
                            .is_some_and(|v| v.contains(&query))
                })
                .take(if query.is_empty() { 3 } else { 20 })
            {
                let selected = active.is_some_and(|a| a.instance.id == row.instance.id);
                let id = row.instance.id.clone();
                list = list.child(
                    Button::new(SharedString::from(format!("instance-{id}")))
                        .accessibility_label(row.instance.name.clone())
                        .ghost()
                        .w_full()
                        .h(px(57.))
                        .justify_start()
                        .rounded(px(7.))
                        .when(selected, |b| b.bg(cx.theme().accent))
                        .disabled(self.player_busy || self.launching)
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(img(row.art.clone()).size(px(34.)))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_start()
                                        .child(
                                            div()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(row.instance.name.clone()),
                                        )
                                        .child(subdued(
                                            format!(
                                                "Minecraft {} · {}",
                                                row.instance.game_version().unwrap_or("—"),
                                                if row.instance.installed {
                                                    "已安装"
                                                } else {
                                                    "待安装"
                                                }
                                            ),
                                            cx,
                                        )),
                                ),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.refresh_player(Some(id.clone()));
                            cx.notify()
                        })),
                );
            }
        }
        let wide = width >= 1080.;
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(heading("开始游戏"))
            .child(
                div()
                    .border_t_1()
                    .border_color(border)
                    .pt_6()
                    .flex()
                    .when(!wide, |d| d.flex_col())
                    .items_start()
                    .gap_5()
                    .child(scene.when(!wide, |s| s.flex_none().w_full()))
                    .child(
                        list.when(wide, |d| d.w(relative(0.36)))
                            .when(!wide, |d| d.w_full()),
                    ),
            )
            .when(!self.player_note.is_empty(), |d| {
                d.child(subdued(self.player_note.clone(), cx))
            })
    }
    fn operator_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut page = div().flex().flex_col().gap_4().child(heading("服主控制台"));
        let selected = self.desk.as_ref().and_then(|s| s.selected.clone());
        let refresh = selected.clone();
        page = page.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    Button::new("load-suite")
                        .outline()
                        .label("载入服主套件")
                        .disabled(self.server_busy)
                        .on_click(cx.listener(|this, _, _, cx| this.open_suite_package(cx))),
                )
                .child(
                    Button::new("reload-servers")
                        .outline()
                        .label("刷新服务器")
                        .disabled(self.server_busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.refresh_server(refresh.clone(), None);
                            cx.notify()
                        })),
                ),
        );
        if let Some(d) = &self.desk {
            if d.rows.is_empty() {
                page = page.child(subdued("尚未接入服务器", cx))
            };
            for row in &d.rows {
                let id = row.id.clone();
                page = page.child(
                    Button::new(SharedString::from(format!("server-{id}")))
                        .ghost()
                        .label(row.name.clone())
                        .disabled(self.server_busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.refresh_server(Some(id.clone()), None);
                            cx.notify()
                        })),
                );
            }
            if let Some(id) = selected {
                let state = match d.state.as_str() {
                    "running" => "运行中",
                    "stopped" => "已停止",
                    "starting" => "启动中",
                    "stopping" => "停止中",
                    "failed" => "异常退出",
                    other => other,
                };
                let start = matches!(d.state.as_str(), "stopped" | "failed");
                page = page.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        .child(format!("服务器状态　{state}"))
                        .child(
                            Button::new("server-power")
                                .primary()
                                .label(if start {
                                    "启动服务器"
                                } else {
                                    "正常停服"
                                })
                                .disabled(self.server_busy || d.state == "stopping")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.refresh_server(Some(id.clone()), Some(start));
                                    cx.notify()
                                })),
                        ),
                );
                page = page.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_4()
                        .rounded(px(8.))
                        .bg(cx.theme().secondary)
                        .child("控制台日志")
                        .children(d.lines.iter().skip(d.lines.len().saturating_sub(80)).map(
                            |line| div().font_family("Consolas").text_sm().child(line.clone()),
                        )),
                );
            }
        }
        if !self.server_note.is_empty() {
            page = page.child(subdued(self.server_note.clone(), cx))
        }
        page
    }
}
impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width: f32 = window.viewport_size().width.into();
        let player = self.page == Page::Player;
        let border = cx.theme().border;
        let surface = cx.theme().sidebar;
        let identity = self.portrait.read(cx).identity();
        let nav = div()
            .flex()
            .flex_col()
            .w(px(if width >= 1100. { 192. } else { 176. }))
            .h_full()
            .flex_shrink_0()
            .bg(surface)
            .border_r_1()
            .border_color(border)
            .p(px(12.))
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pt_3()
                    .pb_6()
                    .child(
                        div()
                            .size(px(36.))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(cx.theme().primary)
                            .text_color(cx.theme().primary_foreground)
                            .font_weight(FontWeight::BOLD)
                            .child(brand_glyph(cx.theme().primary_foreground)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_xl().font_weight(FontWeight::BOLD).child("YLMCL"))
                            .child(subdued("Minecraft Java Edition", cx)),
                    ),
            )
            .child(subdued("游玩", cx))
            .child(
                Button::new("player")
                    .ghost()
                    .justify_start()
                    .label("开始游戏")
                    .when(player, |b| b.bg(cx.theme().accent))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.page = Page::Player;
                        s.portrait.update(cx, |v, cx| v.set_visible(true, cx));
                        s.server_refresh = None;
                        install_theme(s.page, cx);
                        cx.notify()
                    })),
            )
            .child(subdued("管理", cx))
            .child(
                Button::new("operator")
                    .ghost()
                    .justify_start()
                    .label("服主控制台")
                    .when(!player, |b| b.bg(cx.theme().accent))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.page = Page::Operator;
                        s.portrait.update(cx, |v, cx| v.set_visible(false, cx));
                        install_theme(s.page, cx);
                        let id = s.desk.as_ref().and_then(|d| d.selected.clone());
                        s.refresh_server(id, None);
                        cx.notify()
                    })),
            )
            .child(div().flex_1())
            .child(
                Button::new("window-preferences")
                    .ghost()
                    .label("窗口与动效")
                    .on_click(cx.listener(|s, _, w, cx| {
                        use gpui_kit::component::WindowExt;
                        let panel = s.settings.clone();
                        w.open_dialog(cx, move |d, _, _| {
                            d.centered()
                                .w(px(460.))
                                .title("窗口与动效")
                                .child(panel.clone())
                        });
                    })),
            )
            .when(player, |nav| {
                nav.child(
                    div()
                        .border_t_1()
                        .border_color(border)
                        .pt_2()
                        .h(px(if window.viewport_size().height < px(700.) {
                            133.
                        } else {
                            159.
                        }))
                        .w_full()
                        .child(
                            Button::new("open-wardrobe")
                                .track_focus(&self.portrait_trigger)
                                .ghost()
                                .accessibility_label("打开玩家衣柜")
                                .size_full()
                                .p_0()
                                .child(
                                    div()
                                        .size_full()
                                        .when(!self.portrait.read(cx).wardrobe, |p| {
                                            p.child(self.portrait.clone())
                                        })
                                        .when(self.portrait.read(cx).wardrobe, |p| {
                                            p.children(
                                                self.sidebar_poster
                                                    .clone()
                                                    .map(|im| img(im).size_full()),
                                            )
                                        }),
                                )
                                .on_click(cx.listener(|s, _, w, cx| s.open_wardrobe(false, w, cx))),
                        ),
                )
            })
            .child(
                div()
                    .border_t_1()
                    .border_color(border)
                    .p_3()
                    .when(player, |row| {
                        row.child(
                            Button::new("identity-wardrobe")
                                .track_focus(&self.identity_trigger)
                                .ghost()
                                .accessibility_label("当前身份与外观")
                                .w_full()
                                .h(px(48.))
                                .p_0()
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .children(
                                            identity
                                                .as_ref()
                                                .map(|(_, _, im)| img(im.clone()).size(px(32.))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .items_start()
                                                .child(
                                                    div().font_weight(FontWeight::SEMIBOLD).child(
                                                        identity
                                                            .as_ref()
                                                            .map_or("读取身份…", |i| i.0)
                                                            .to_owned(),
                                                    ),
                                                )
                                                .child(subdued(
                                                    identity
                                                        .as_ref()
                                                        .map_or("", |i| i.1)
                                                        .to_owned(),
                                                    cx,
                                                )),
                                        ),
                                )
                                .on_click(cx.listener(|s, _, w, cx| s.open_wardrobe(true, w, cx))),
                        )
                    }),
            );
        div()
            .size_full()
            .flex()
            .font_family("Segoe UI")
            .text_color(cx.theme().foreground)
            .bg(cx.theme().background)
            .child(nav)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(component::TitleBar::new().h(px(50.)).child(subdued(
                        if player {
                            "开始游戏"
                        } else {
                            "服主控制台"
                        },
                        cx,
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .id("workspace-scroll")
                            .overflow_y_scroll()
                            .px(px(32.))
                            .py(px(25.))
                            .child(if player {
                                self.player_panel(width, cx)
                            } else {
                                self.operator_panel(cx)
                            }),
                    ),
            )
    }
}
