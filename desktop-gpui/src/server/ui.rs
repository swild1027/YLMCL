mod overview;
mod settings;
mod terminal;
use super::{
    workspace::{Pick, Tab, ToPlayer, Workspace},
    *,
};
use crate::picker::Field as Select;
use gpui_kit::assets::IconName as Glyph;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, TitleBar,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::Input,
    },
    prelude::FluentBuilder as _,
    *,
};
fn small(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(13.))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}
fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(30.))
        .font_weight(FontWeight::BOLD)
        .child(text.into())
}
fn section(text: &'static str, cx: &App) -> Div {
    div()
        .w_full()
        .pt_4()
        .border_t_1()
        .border_color(cx.theme().border)
        .text_size(px(19.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}
fn pair(label: &'static str, value: String, cx: &App) -> Div {
    div()
        .w_full()
        .flex()
        .gap_3()
        .items_start()
        .py_3()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(small(label, cx).w(px(92.)).flex_shrink_0())
        .child(div().flex_1().min_w_0().child(value))
}
fn nav_button(
    id: &'static str,
    label: &'static str,
    icon: Glyph,
    selected: bool,
    cx: &App,
) -> Button {
    crate::art::rail_item(id, label, icon, selected, true, cx)
}
impl Workspace {
    pub(super) fn goto(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab == Tab::Players
            && self.players.is_none()
            && let Some(id) = self.selected.clone()
        {
            let owner = cx.weak_entity();
            let data = self.data.clone();
            let rt = self.runtime.clone();
            self.with_window(cx, move |s, w, cx| {
                if s.tab == Tab::Players && s.selected.as_ref() == Some(&id) {
                    s.players =
                        Some(cx.new(|cx| super::players::Players::new(data, id, rt, owner, w, cx)));
                    cx.notify()
                }
            });
        }
        self.tab = tab;
        if tab == Tab::Duty
            && let Some(id) = self.selected.clone()
        {
            self.with_window(cx, move |s, w, cx| {
                if s.tab == Tab::Duty && s.selected.as_ref() == Some(&id) {
                    s.duty.update(cx, |d, cx| d.open(id, w, cx));
                }
            });
        }
        self.evidence = None;
        if tab == Tab::Terminal && self.follow {
            self.scroll_to_tail(cx)
        }
        cx.notify()
    }
    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.theme();
        let mut side = div()
            .w(px(216.))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_2()
            .px(px(13.))
            .py(px(19.))
            .bg(t.sidebar)
            .border_r_1()
            .border_color(t.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .pb_5()
                    .border_b_1()
                    .border_color(t.border)
                    .child(img(self.emblem.clone()).size(px(36.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(21.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("YLMCL"),
                            )
                            .child(div().text_xs().text_color(t.primary).child("服主控制台")),
                    ),
            )
            .child(small("当前服务器", cx).pt_2().pl_2())
            .child(
                div().w_full().h(px(38.)).flex_shrink_0().child(
                    Select::new(&self.selector)
                        .accessibility_label("当前服务器")
                        .placeholder(if self.rows.is_empty() {
                            "尚未接入"
                        } else {
                            "选择服务器"
                        })
                        .search_placeholder("查找服务器")
                        .menu_width(px(320.))
                        .disabled(self.writing || self.rows.is_empty()),
                ),
            );
        side = side
            .child(
                nav_button(
                    "operations",
                    "运行",
                    Glyph::LayoutDashboard,
                    !matches!(self.tab, Tab::Setup | Tab::Players),
                    cx,
                )
                .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Overview, cx))),
            )
            .child(
                nav_button(
                    "players",
                    "玩家",
                    Glyph::Users,
                    self.tab == Tab::Players,
                    cx,
                )
                .disabled(self.selected_row().is_none_or(|s| s.provider.is_some()))
                .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Players, cx))),
            )
            .child(
                nav_button(
                    "startup",
                    "启动配置",
                    Glyph::Settings2,
                    self.tab == Tab::Setup,
                    cx,
                )
                .disabled(self.selected_row().is_none() || self.details.is_none())
                .on_click(cx.listener(|s, _, _, cx| s.goto(Tab::Setup, cx))),
            )
            .child(div().flex_1())
            .child(
                nav_button(
                    "connect-server",
                    "接入本机服务器",
                    Glyph::FolderOpen,
                    false,
                    cx,
                )
                .disabled(self.writing || !self.installed)
                .on_click(cx.listener(|s, _, _, cx| s.choose(Pick::Folder, cx))),
            );
        side
    }
    fn header(&self, cx: &Context<Self>) -> Div {
        let row = self.selected_row();
        let info = self.details.as_ref();
        let name = row.map_or_else(
            || "我的服务器".to_owned(),
            |r| {
                format!(
                    "{}{}",
                    r.name,
                    if info.is_some_and(|i| i.lineage.is_some()) {
                        "（测试副本）"
                    } else {
                        ""
                    }
                )
            },
        );
        div()
            .flex()
            .w_full()
            .justify_between()
            .items_center()
            .gap_3()
            .pb_4()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(small(
                        match self.tab {
                            Tab::Players => "玩家",
                            Tab::Setup => "配置与扩展",
                            _ => "运行",
                        },
                        cx,
                    ))
                    .child(title(match self.tab {
                        Tab::Overview => name,
                        Tab::Players => "玩家管理".into(),
                        Tab::Terminal => "终端".into(),
                        Tab::Duty => "维护与交班".into(),
                        Tab::Setup => "启动参数".into(),
                        Tab::Preferences => "工作台设置".into(),
                    })),
            )
            .children(info.map(|i| {
                small(
                    format!(
                        "{} · {} {} · 端口 {}　● {}",
                        self.selected_row().map_or("本机", |r| r.name.as_str()),
                        if i.details.kind == "Unknown" {
                            "核心待确认"
                        } else {
                            &i.details.kind
                        },
                        i.details.version.as_deref().unwrap_or(""),
                        i.details.port,
                        self.status.as_ref().map_or("读取中", Status::label)
                    ),
                    cx,
                )
            }))
    }
    fn tabs(&self, cx: &Context<Self>) -> Div {
        let mut tabs = div()
            .flex()
            .items_center()
            .gap_2()
            .pb_1()
            .border_b_1()
            .border_color(cx.theme().border);
        for (tab, id, label) in [
            (Tab::Overview, "overview", "运行概况"),
            (Tab::Terminal, "terminal", "终端"),
            (Tab::Duty, "duty", "维护与交班"),
            (Tab::Preferences, "workspace-preferences", "工作台设置"),
        ] {
            let selected = self.tab == tab;
            tabs = tabs.child(
                div()
                    .when(selected, |d| {
                        d.border_b_2().border_color(cx.theme().primary)
                    })
                    .child(
                        Button::new(id)
                            .ghost()
                            .label(label)
                            .h(px(38.))
                            .on_click(cx.listener(move |s, _, _, cx| s.goto(tab, cx))),
                    ),
            )
        }
        tabs
    }
}
impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_4()
            .px(px(32.))
            .py(px(24.))
            .child(self.header(cx));
        if let Some(error) = &self.read_error {
            content = content.child(
                div()
                    .id("read-error")
                    .role(Role::Alert)
                    .aria_label(error.clone())
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            )
        }
        if let Some(note) = &self.notice {
            let (text, color) = match note {
                Ok(msg) => (msg, cx.theme().muted_foreground),
                Err(msg) => (msg, cx.theme().danger),
            };
            content = content.child(
                div()
                    .id("action-feedback")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .text_sm()
                    .text_color(color)
                    .child(text.clone()),
            )
        }
        if self.selected_row().is_some_and(|r| r.provider.is_some()) {
            content = content.child(small(
                "这是已登记的远程面板。此原生样板尚未接入面板操作，请使用旧版管理。",
                cx,
            ))
        } else if self.selected.is_some() {
            if self.tab != Tab::Players {
                content = content.child(self.tabs(cx));
            }
            content = match self.tab {
                Tab::Terminal => content.child(self.terminal(cx)),
                tab => content.child(
                    div()
                        .id("operator-content")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(if tab == Tab::Players {
                            div().children(self.players.clone())
                        } else if tab == Tab::Setup {
                            self.setup(cx)
                        } else if tab == Tab::Duty {
                            div().child(self.duty.clone())
                        } else if tab == Tab::Preferences {
                            self.preferences(cx)
                        } else {
                            self.overview(cx)
                        }),
                ),
            };
        } else {
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(section(
                        if self.loading {
                            "正在读取服务器"
                        } else if self.rows.is_empty() {
                            "尚未接入服务器"
                        } else {
                            "选择要管理的服务器"
                        },
                        cx,
                    ))
                    .child(small(
                        if !self.installed {
                            "载入已签名的套件后，可接入现有服务器。"
                        } else {
                            "从左侧选择服务器，或接入本机服务器目录。"
                        },
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("install-suite")
                                    .outline()
                                    .label("载入服主套件")
                                    .disabled(self.writing)
                                    .on_click(
                                        cx.listener(|s, _, _, cx| s.choose(Pick::Package, cx)),
                                    ),
                            )
                            .child(
                                Button::new("fleet-refresh")
                                    .outline()
                                    .label("刷新清单")
                                    .disabled(self.writing)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.reload_fleet(s.selected.clone(), cx)
                                    })),
                            ),
                    ),
            );
        }
        div()
            .size_full()
            .flex()
            .text_color(cx.theme().foreground)
            .bg(cx.theme().background)
            .font(crate::view::product_font())
            .child(self.sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        TitleBar::new().h(px(50.)).child(
                            div()
                                .w_full()
                                .flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    Button::new("switch-player")
                                        .ghost()
                                        .icon(Icon::from(Glyph::Gamepad2))
                                        .label("客户端模式")
                                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ToPlayer))),
                                )
                                .child(
                                    Button::new("operator-mode")
                                        .outline()
                                        .icon(Icon::from(Glyph::Server))
                                        .label("服主端模式"),
                                )
                                .child(div().flex_1())
                                .child(
                                    Button::new("suite-package")
                                        .ghost()
                                        .icon(Icon::from(Glyph::Puzzle))
                                        .label("扩展与模块")
                                        .disabled(self.writing)
                                        .on_click(
                                            cx.listener(|s, _, _, cx| s.choose(Pick::Package, cx)),
                                        ),
                                ),
                        ),
                    )
                    .child(content),
            )
    }
}
