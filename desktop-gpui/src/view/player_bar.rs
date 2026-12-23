//! The title bar is the player's only permanent navigation surface. Leave the
//! open space between the destinations and account available for window drag.
use super::*;
use gpui_kit::{
    assets::IconName as Glyph,
    component::{Icon, popover::Popover},
};

fn icon(name: Glyph) -> Icon {
    Icon::from(name).size(px(17.))
}

fn tool(id: &'static str, label: &'static str, name: Glyph, cx: &App) -> Button {
    Button::new(id)
        .ghost()
        .accessibility_label(label)
        .size(px(34.))
        .p_0()
        .icon(icon(name))
        .text_color(cx.theme().muted_foreground)
}

fn destination(id: &'static str, text: &'static str, active: bool, wide: bool, cx: &App) -> Button {
    let t = cx.theme();
    Button::new(id)
        .ghost()
        .accessibility_label(text)
        .toggled(active)
        .h(px(42.))
        .min_w(px(if wide { 80. } else { 64. }))
        .p_0()
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(if wide { 16. } else { 15. }))
                .text_color(if active {
                    t.foreground
                } else {
                    t.muted_foreground
                })
                .when(active, |d| d.font_weight(FontWeight::BOLD))
                .child(text)
                .when(active, |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .rounded_full()
                            .w(px(21.))
                            .h(px(3.))
                            .bg(t.primary),
                    )
                }),
        )
}

impl Desktop {
    pub(super) fn player_bar(&self, width: f32, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let chrome = self.chrome.read(cx);
        let visible = |nav| self.reveal_nav || !chrome.hidden(nav);
        let library = matches!(self.page, Page::Library | Page::Manage);
        let download = matches!(self.page, Page::Catalog | Page::Resources);
        let wide = width >= 1100.;
        let installed = self.modules.read(cx).installed();
        let nav = caption_commands()
            .id("game-navigation")
            .role(Role::Navigation)
            .aria_label("游戏导航")
            .gap_1()
            .child(
                destination("player", "游玩", self.page == Page::Player, wide, cx)
                    .on_click(cx.listener(|s, _, _, cx| s.home(cx))),
            )
            .when(visible(Nav::Instances), |n| {
                n.child(
                    destination("instance-library", "游戏库", library, wide, cx)
                        .tooltip("切换游戏、管理实例或找回世界历史")
                        .on_click(cx.listener(|s, _, w, cx| s.open_library(w, cx))),
                )
            })
            .when(visible(Nav::Download), |n| {
                n.child(
                    destination("game-catalog", "发现", download, wide, cx)
                        .tooltip("下载游戏、整合包、模组和材质")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.center_scope = None;
                            s.open_catalog(w, cx)
                        })),
                )
            })
            .when(installed, |n| {
                n.child(
                    destination("server-mode", "开服", false, wide, cx)
                        .tooltip("切换到服主端，游玩进度与下载任务会保留")
                        .on_click(cx.listener(|s, _, w, cx| s.open_operator(w, cx))),
                )
            });
        let history = caption_commands()
            .child(
                tool("nav-back", "后退", Glyph::ArrowLeft, cx)
                    .tooltip("后退 · Alt+←")
                    .disabled(!self.trail.back())
                    .on_click(cx.listener(|s, _, w, cx| s.history_step(true, w, cx))),
            )
            .child(
                tool("nav-forward", "前进", Glyph::ArrowRight, cx)
                    .tooltip("前进 · Alt+→")
                    .disabled(!self.trail.forward())
                    .on_click(cx.listener(|s, _, w, cx| s.history_step(false, w, cx))),
            );
        let jobs = Button::new("download-tasks")
            .ghost()
            .icon(icon(Glyph::Download))
            .tooltip(self.badge.description(self.starting_install))
            .accessibility_label("下载任务")
            .h(px(34.))
            .min_w(px(34.))
            .px_2()
            .text_color(if self.page == Page::Transfers {
                t.primary
            } else {
                t.muted_foreground
            })
            .when(self.badge.count > 0, |b| {
                b.child(
                    div()
                        .text_xs()
                        .text_color(t.primary)
                        .child(self.badge.count.to_string()),
                )
            })
            .when(
                self.badge.waiting == 0
                    && self.badge.count == 0
                    && (self.badge.attention.is_some() || self.starting_install),
                |b| {
                    b.child(div().size(px(6.)).rounded_full().bg(
                        if self.badge.attention.is_some() {
                            t.danger
                        } else {
                            t.primary
                        },
                    ))
                },
            )
            .on_click(cx.listener(|s, _, w, cx| {
                if s.page != Page::Transfers {
                    s.browse_focus = w.focused(cx)
                }
                s.open_transfers(None, cx)
            }));
        let identity = self.portrait.read(cx).identity();
        let name = identity.as_ref().map_or("读取身份…", |i| i.0).to_owned();
        let account = Button::new("account-link")
            .track_focus(&self.account_trigger)
            .ghost()
            .h(px(38.))
            .px_2()
            .accessibility_label("账号与启动身份")
            .tooltip(format!(
                "{} · {}\n管理账号和默认启动身份",
                name,
                identity.as_ref().map_or("", |i| i.1)
            ))
            .children(
                identity
                    .as_ref()
                    .map(|(_, _, im)| img(im.clone()).size(px(26.)).rounded(px(6.))),
            )
            .when(identity.is_none(), |b| b.child(icon(Glyph::UserRound)))
            .when(wide, |b| {
                b.child(
                    div()
                        .max_w(px(116.))
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
            })
            .on_click(cx.listener(|s, _, w, cx| s.open_accounts(w, cx)));

        let java = visible(Nav::Java);
        let diagnostics = visible(Nav::Diagnostics);
        let utilities = caption_commands()
            .gap(px(if wide { 4. } else { 1. }))
            .child(
                tool("quick-go", "快速前往", Glyph::Search, cx)
                    .tooltip("查找页面与操作 · Ctrl+K")
                    .on_click(cx.listener(|s, _, w, cx| s.quick_go(w, cx))),
            )
            .when(self.badge.waiting != 0, |bar| {
                let ink = crate::transfers::waiting_ink(cx);
                let n = self.badge.waiting;
                bar.child(
                    Button::new("waiting-tasks")
                        .ghost()
                        .h(px(30.))
                        .px_2()
                        .rounded(px(8.))
                        .bg(ink.opacity(0.11))
                        .text_color(ink)
                        .accessibility_label(format!("{n} 项安装待补齐文件"))
                        .tooltip(if n == 1 {
                            "打开这项安装，补齐文件后会自动继续"
                        } else {
                            "查看需要补齐文件的安装任务"
                        })
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{n} 项待补齐")),
                        )
                        .on_click(cx.listener(|s, _, w, cx| {
                            if s.badge.waiting == 0 {
                                return;
                            }
                            if s.page != Page::Transfers {
                                s.browse_focus = w.focused(cx);
                            }
                            s.open_transfers(s.badge.single_waiting.clone(), cx);
                        })),
                )
            })
            .child(jobs)
            .when(java || diagnostics || self.page != Page::Player, |bar| {
                bar.child(self.tools_menu(java, diagnostics, cx))
            })
            .child(
                tool("extensions", "服主套件", Glyph::Server, cx)
                    .tooltip(if installed && !ylmcl_desktop_host::distribution::configured() {
                        "管理服主套件或载入本地包"
                    } else if installed {
                        "管理服主套件、检查更新或载入本地包"
                    } else {
                        "想和朋友一起玩？添加服主套件，即可在这里开服。"
                    })
                    .on_click(
                        cx.listener(|s, _, w, cx| crate::modules::Modules::show(&s.modules, w, cx)),
                    ),
            )
            .when(visible(Nav::Settings), |b| {
                b.child(
                    tool("window-preferences", "启动器设置", Glyph::Settings2, cx)
                        .tooltip("设置 · Ctrl+,")
                        .when(self.page == Page::Settings, |b| {
                            b.bg(t.accent).text_color(t.primary)
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.show_preferences(w, cx))),
                )
            })
            .child(div().w(px(1.)).h(px(20.)).bg(t.border).mx_1())
            .child(account);
        div()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .gap(px(if wide { 14. } else { 6. }))
            .pl_2()
            .pr_2()
            .child(super::brand(cx))
            .child(history)
            .child(nav)
            .child(self.title_slot(width, cx))
            .child(utilities)
    }

    fn tools_menu(&self, java: bool, diagnostics: bool, cx: &Context<Self>) -> Popover {
        let owner = cx.weak_entity();
        let page = self.page;
        Popover::new("tools-popover")
            .anchor(Anchor::TopRight)
            .offset(px(9.))
            .trigger(
                tool("game-tools", "游戏工具", Glyph::Wrench, cx)
                    .tooltip("游戏工具")
                    .when(matches!(page, Page::Java | Page::Diagnostics), |b| {
                        b.bg(cx.theme().accent).text_color(cx.theme().primary)
                    }),
            )
            .content(move |_, _, cx| {
                let mut panel = div().w(px(232.)).flex().flex_col().gap_1();
                for (available, id, title, detail, symbol) in [
                    (
                        java,
                        "java",
                        "Java 环境",
                        "为不同版本选择运行环境",
                        Glyph::Coffee,
                    ),
                    (
                        diagnostics,
                        "diagnostics",
                        "运行与诊断",
                        "查看启动记录，排查崩溃",
                        Glyph::Terminal,
                    ),
                    (
                        page != Page::Player,
                        "identity-wardrobe",
                        "玩家衣柜",
                        "更换皮肤与外观",
                        Glyph::Shirt,
                    ),
                ] {
                    if !available {
                        continue;
                    }
                    let owner = owner.clone();
                    panel = panel.child(
                        Button::new(id)
                            .ghost()
                            .accessibility_label(title)
                            .w_full()
                            .h(px(58.))
                            .p_0()
                            .child(
                                div()
                                    .size_full()
                                    .flex()
                                    .items_center()
                                    .px_3()
                                    .gap_3()
                                    .child(icon(symbol).text_color(cx.theme().primary))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .items_start()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(title),
                                            )
                                            .child(subdued(detail, cx)),
                                    ),
                            )
                            .on_click(cx.listener(move |popup, _, w, cx| {
                                popup.dismiss(w, cx);
                                let _ = owner.update(cx, |s, cx| match id {
                                    "java" => s.open_java(w, cx),
                                    "diagnostics" => s.open_diagnostics(None, w, cx),
                                    _ => s.open_wardrobe(true, w, cx),
                                });
                            })),
                    );
                }
                panel
            })
    }
}
