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
    });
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
                                        this.launch(id.clone());
                                        cx.notify()
                                    })),
                            )
                            .child(subdued(format!("本次使用：{}", item.identity.name), cx)),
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
        let active_id = self
            .shelf
            .as_ref()
            .and_then(|s| {
                s.selected
                    .as_ref()
                    .and_then(|id| s.rows.iter().find(|r| r.instance.id == *id))
                    .or_else(|| s.rows.first())
            })
            .map(|r| r.instance.identity.name.clone());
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
                            .child("Y"),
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
                        install_theme(s.page, cx);
                        let id = s.desk.as_ref().and_then(|d| d.selected.clone());
                        s.refresh_server(id, None);
                        cx.notify()
                    })),
            )
            .child(div().flex_1())
            .child(
                div()
                    .border_t_1()
                    .border_color(border)
                    .p_3()
                    .child(active_id.unwrap_or_else(|| "启动身份".into())),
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
