use super::{Desktop, Page};
use crate::player_chrome::Nav;
use gpui_kit::component::Disableable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    component::{
        ActiveTheme, WindowExt,
        button::{Button, ButtonVariants},
    },
    *,
};

pub(super) fn install_theme(page: Page, cx: &mut App) {
    crate::theme::install(page, cx);
}

pub(crate) fn product_font() -> Font {
    let mut f = font("Segoe UI Variable Text");
    f.fallbacks = Some(FontFallbacks::from_fonts(vec![
        "Segoe UI".into(),
        "Microsoft YaHei UI".into(),
    ]));
    f
}
/// GPUI's Windows title bar marks its backdrop as caption/drag. Interactive
/// islands must remove the caption from the hit stack entirely; keeping it
/// as a scroll target still lets the Windows non-client hit test see it.
pub(crate) fn caption_commands() -> Div {
    div().flex().items_center().occlude()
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
pub(crate) fn subdued(s: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(13.))
        .text_color(cx.theme().muted_foreground)
        .child(s.into())
}

impl Desktop {
    fn end_wardrobe(&mut self, keep_poster: bool, cx: &mut Context<Self>) {
        if !self.portrait.read(cx).wardrobe {
            return;
        }
        self.portrait.update(cx, |p, cx| p.close_wardrobe(cx));
        if !keep_poster && let Some(im) = self.sidebar_poster.take() {
            crate::portrait::retire_image(im, cx)
        }
        cx.notify()
    }
    pub(crate) fn open_wardrobe(
        &mut self,
        from_identity: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                    let navigate = owner.clone();
                    move |body, _, _| {
                        let navigate = navigate.clone();
                        body.p_0().mt(px(11.)).child(portrait.clone()).child(
                            div().w_full().px_3().py_2().flex().justify_end().child(
                                Button::new("wardrobe-to-accounts")
                                    .ghost()
                                    .icon(component::Icon::from(assets::IconName::Users))
                                    .label("账号管理")
                                    .on_click(move |_, w, cx| {
                                        w.close_dialog(cx);
                                        let _ = navigate.update(cx, |s, cx| {
                                            s.end_wardrobe(true, cx);
                                            s.open_accounts(w, cx)
                                        });
                                    }),
                            ),
                        )
                    }
                })
                .on_close(move |_, window, cx| {
                    let _ = owner.update(cx, |s, cx| s.end_wardrobe(false, cx));
                    let trigger = trigger.clone();
                    window.defer(cx, move |w, cx| trigger.focus(w, cx));
                })
        });
        cx.notify()
    }
}
impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width: f32 = window.viewport_size().width.into();
        if self.page == Page::Operator {
            return div()
                .size_full()
                .child(self.operator.as_ref().expect("operator opened").clone());
        }
        let home = self.page == Page::Player;
        let chrome = self.chrome.read(cx);
        let visible = |item| self.reveal_nav || !chrome.hidden(item);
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
            .gap(px(3.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pt(px(12.))
                    .pb(px(if window.viewport_size().height < px(680.) {
                        16.
                    } else {
                        28.
                    }))
                    .child(
                        div()
                            .size(px(36.))
                            .flex_shrink_0()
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
                            .child(
                                div()
                                    .text_size(px(21.))
                                    .line_height(px(25.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("YLMCL"),
                            )
                            .child(
                                subdued("Minecraft Java Edition", cx)
                                    .text_size(px(if width < 1050. { 11. } else { 12. })),
                            ),
                    ),
            )
            .child(crate::art::rail_heading("游玩", cx))
            .child(
                crate::art::rail_item(
                    "player",
                    "开始游戏",
                    assets::IconName::Gamepad2,
                    home,
                    false,
                    None,
                    cx,
                )
                .on_click(cx.listener(|s, _, _, cx| s.home(cx))),
            )
            .children(visible(Nav::Instances).then(|| {
                crate::art::rail_item(
                    "instance-library",
                    "游戏实例",
                    assets::IconName::Box,
                    self.page == Page::Library || self.page == Page::Manage,
                    false,
                    None,
                    cx,
                )
                .on_click(cx.listener(|s, _, w, cx| s.open_library(w, cx)))
            }))
            .children(visible(Nav::Download).then(|| {
                crate::art::rail_item(
                    "game-catalog",
                    "下载中心",
                    assets::IconName::Download,
                    matches!(self.page, Page::Catalog | Page::Resources | Page::Transfers),
                    false,
                    None,
                    cx,
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    s.center_scope = None;
                    s.open_catalog(w, cx)
                }))
            }))
            .children(
                (visible(Nav::Java) || visible(Nav::Diagnostics))
                    .then(|| crate::art::rail_heading("管理", cx).mt(px(16.))),
            )
            .children(visible(Nav::Java).then(|| {
                crate::art::rail_item(
                    "java",
                    "Java 环境",
                    assets::IconName::Coffee,
                    self.page == Page::Java,
                    false,
                    None,
                    cx,
                )
                .on_click(cx.listener(|s, _, w, cx| s.open_java(w, cx)))
            }))
            .children(visible(Nav::Diagnostics).then(|| {
                crate::art::rail_item(
                    "diagnostics",
                    "运行与诊断",
                    assets::IconName::Terminal,
                    self.page == Page::Diagnostics,
                    false,
                    None,
                    cx,
                )
                .on_click(cx.listener(|d, _, w, cx| d.open_diagnostics(None, w, cx)))
            }))
            .child(div().flex_1())
            .children(visible(Nav::Settings).then(|| {
                crate::art::rail_item(
                    "window-preferences",
                    "设置",
                    assets::IconName::Settings2,
                    self.page == Page::Settings,
                    true,
                    Some("Ctrl ,"),
                    cx,
                )
                .accessibility_label("启动器设置")
                .on_click(cx.listener(|s, _, w, cx| s.show_preferences(w, cx)))
            }))
            .child(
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
                                    .when(
                                        !self.portrait.read(cx).wardrobe && !self.account_overlay,
                                        |p| p.child(self.portrait.clone()),
                                    )
                                    .when(
                                        self.portrait.read(cx).wardrobe || self.account_overlay,
                                        |p| {
                                            p.children(
                                                self.sidebar_poster
                                                    .clone()
                                                    .map(|im| img(im).size_full()),
                                            )
                                        },
                                    ),
                            )
                            .on_click(cx.listener(|s, _, w, cx| s.open_wardrobe(false, w, cx))),
                    ),
            )
            .child(
                div().border_t_1().border_color(border).p_3().child(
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
                                            div()
                                                .text_size(px(15.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(
                                                    identity
                                                        .as_ref()
                                                        .map_or("读取身份…", |i| i.0)
                                                        .to_owned(),
                                                ),
                                        )
                                        .child(subdued(
                                            identity.as_ref().map_or("", |i| i.1).to_owned(),
                                            cx,
                                        )),
                                )
                                .child(div().flex_1())
                                .child(
                                    component::Icon::from(assets::IconName::Shirt)
                                        .size(px(17.))
                                        .text_color(cx.theme().muted_foreground),
                                ),
                        )
                        .on_click(cx.listener(|s, _, w, cx| s.open_wardrobe(true, w, cx))),
                ),
            )
            .child(
                Button::new("account-link")
                    .track_focus(&self.account_trigger)
                    .ghost()
                    .w_full()
                    .h(px(31.))
                    .justify_start()
                    .accessibility_label("账号与启动身份")
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(subdued("账号与启动身份", cx))
                            .child(
                                component::Icon::from(assets::IconName::ChevronRight).size(px(14.)),
                            ),
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.open_accounts(w, cx))),
            );
        let workspace = div()
            .size_full()
            .flex()
            .track_focus(&self.player_focus)
            .key_context("PlayerWorkspace")
            .on_action(
                cx.listener(|s, _: &crate::navigation::RevealNavigation, w, cx| {
                    if !w.has_active_dialog(cx)
                        && !w.has_active_sheet(cx)
                        && s.chrome.read(cx).hidden_count() != 0
                    {
                        s.reveal_nav = !s.reveal_nav;
                        w.push_notification(
                            if s.reveal_nav {
                                "已临时显示全部导航，再按 F12 恢复。"
                            } else {
                                "已恢复你的导航偏好。"
                            },
                            cx,
                        );
                        cx.notify();
                    }
                }),
            )
            .on_action(
                cx.listener(|s, _: &crate::navigation::GoBack, w, cx| s.history_step(true, w, cx)),
            )
            .on_action(cx.listener(|s, _: &crate::navigation::GoForward, w, cx| {
                s.history_step(false, w, cx)
            }))
            .on_action(cx.listener(|s, _: &crate::navigation::QuickGo, w, cx| s.quick_go(w, cx)))
            .on_action(
                cx.listener(|s, _: &crate::navigation::DownloadGame, w, cx| {
                    if !w.has_active_dialog(cx) && !w.has_active_sheet(cx) {
                        s.open_catalog(w, cx)
                    }
                }),
            )
            .on_action(
                cx.listener(|s, _: &crate::navigation::LauncherPreferences, w, cx| {
                    if !w.has_active_dialog(cx) && !w.has_active_sheet(cx) {
                        s.show_preferences(w, cx)
                    }
                }),
            )
            .font(product_font())
            .text_size(px(15.))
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
                    .child(
                        component::TitleBar::new().h(px(50.)).child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap_2()
                                .when(self.modules.read(cx).installed(), |d| {
                                    d.child(
                                        caption_commands()
                                            .id("workspace-modes")
                                            .role(Role::Navigation)
                                            .aria_label("工作区模式")
                                            .gap(px(2.))
                                            .child(crate::modules::mode(
                                                "client-mode",
                                                false,
                                                true,
                                                cx,
                                            ))
                                            .child(
                                                crate::modules::mode(
                                                    "server-mode",
                                                    true,
                                                    false,
                                                    cx,
                                                )
                                                .on_click(cx.listener(|s, _, w, cx| {
                                                    s.open_operator(w, cx)
                                                })),
                                            ),
                                    )
                                })
                                .when(self.page != Page::Manage, |d| {
                                    // Keep command hitboxes out of the enclosing Windows caption.
                                    d.child(
                                        caption_commands()
                                            .child(
                                                Button::new("nav-back")
                                                    .ghost()
                                                    .accessibility_label("后退")
                                                    .tooltip("后退 · Alt+←")
                                                    .icon(component::Icon::from(
                                                        assets::IconName::ArrowLeft,
                                                    ))
                                                    .disabled(!self.trail.back())
                                                    .on_click(cx.listener(|s, _, w, cx| {
                                                        s.history_step(true, w, cx)
                                                    })),
                                            )
                                            .child(
                                                Button::new("nav-forward")
                                                    .ghost()
                                                    .accessibility_label("前进")
                                                    .tooltip("前进 · Alt+→")
                                                    .icon(component::Icon::from(
                                                        assets::IconName::ArrowRight,
                                                    ))
                                                    .disabled(!self.trail.forward())
                                                    .on_click(cx.listener(|s, _, w, cx| {
                                                        s.history_step(false, w, cx)
                                                    })),
                                            ),
                                    )
                                })
                                .child(self.title_slot(width, cx))
                                .child(
                                    caption_commands()
                                        .gap_2()
                                        .child(
                                            Button::new("extensions")
                                                .ghost()
                                                .accessibility_label("扩展与模块")
                                                .tooltip("扩展与模块")
                                                .icon(component::Icon::from(
                                                    assets::IconName::Puzzle,
                                                ))
                                                .when(width >= 1100., |b| b.label("扩展与模块"))
                                                .on_click(cx.listener(|s, _, w, cx| {
                                                    crate::modules::Modules::show(&s.modules, w, cx)
                                                })),
                                        )
                                        .child(
                                            Button::new("quick-go")
                                                .ghost()
                                                .accessibility_label("快速前往")
                                                .icon(component::Icon::from(
                                                    assets::IconName::Search,
                                                ))
                                                .when(width >= 1100., |b| b.label("快速前往"))
                                                .when(width >= 1180., |b| {
                                                    b.child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(cx.theme().muted_foreground)
                                                            .child("Ctrl K"),
                                                    )
                                                })
                                                .on_click(
                                                    cx.listener(|s, _, w, cx| s.quick_go(w, cx)),
                                                ),
                                        )
                                        .child(
                                            Button::new("download-tasks")
                                                .ghost()
                                                .icon(component::Icon::from(
                                                    assets::IconName::Download,
                                                ))
                                                .tooltip(
                                                    self.badge.description(self.starting_install),
                                                )
                                                .accessibility_label("下载任务")
                                                .when(width >= 1000., |b| b.label("下载任务"))
                                                .when(self.badge.count > 0, |b| {
                                                    b.child(
                                                        div()
                                                            .px(px(5.))
                                                            .rounded(px(7.))
                                                            .bg(cx.theme().accent)
                                                            .text_color(cx.theme().primary)
                                                            .text_sm()
                                                            .child(self.badge.count.to_string()),
                                                    )
                                                })
                                                .when(
                                                    self.badge.count == 0
                                                        && (self.badge.attention.is_some()
                                                            || self.starting_install),
                                                    |b| {
                                                        b.child(
                                                            div().size(px(6.)).rounded_full().bg(
                                                                if self.badge.attention.is_some() {
                                                                    cx.theme().danger
                                                                } else {
                                                                    cx.theme().primary
                                                                },
                                                            ),
                                                        )
                                                    },
                                                )
                                                .on_click(cx.listener(|s, _, w, cx| {
                                                    if s.page != Page::Transfers {
                                                        s.browse_focus = w.focused(cx)
                                                    }
                                                    s.open_transfers(None, cx)
                                                })),
                                        ),
                                ),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .id("workspace-scroll")
                            .track_scroll(&self.scroll)
                            .when(
                                matches!(
                                    self.page,
                                    Page::Settings
                                        | Page::Catalog
                                        | Page::Resources
                                        | Page::Library
                                ),
                                |d| d.overflow_hidden(),
                            )
                            .when(
                                !matches!(
                                    self.page,
                                    Page::Settings
                                        | Page::Catalog
                                        | Page::Resources
                                        | Page::Library
                                ),
                                |d| d.overflow_y_scroll(),
                            )
                            .pl(px(32.))
                            .pr(px(if width >= 1060. { 47. } else { 32. }))
                            .py(px(25.))
                            .when(home, |body| body.child(self.player_panel(width, cx)))
                            .when(self.page == Page::Settings, |b| {
                                b.child(
                                    self.settings_page
                                        .as_ref()
                                        .expect("settings opened")
                                        .clone(),
                                )
                            })
                            .when(self.page == Page::Manage, |b| {
                                b.child(self.manager.as_ref().expect("manager opened").clone())
                            })
                            .when(self.page == Page::Diagnostics, |b| {
                                b.child(
                                    self.diagnostics
                                        .as_ref()
                                        .expect("diagnostics opened")
                                        .clone(),
                                )
                            })
                            .when(self.page == Page::Java, |b| {
                                b.child(self.java.as_ref().expect("Java opened").clone())
                            })
                            .when(self.page == Page::Library, |b| {
                                b.child(self.library_view(cx))
                            })
                            .when(matches!(self.page, Page::Resources | Page::Catalog), |b| {
                                b.child(self.download_center(width, cx))
                            })
                            .when(self.page == Page::Transfers, |b| {
                                b.child(
                                    div().mb_3().child(
                                        Button::new("back-to-browse")
                                            .ghost()
                                            .label("返回浏览")
                                            .on_click(cx.listener(|s, _, w, cx| {
                                                s.return_from_tasks(w, cx)
                                            })),
                                    ),
                                )
                                .child(self.transfers.as_ref().expect("tasks opened").clone())
                            }),
                    ),
            );
        self.pack_drop_target(workspace, window, cx)
    }
}

impl Desktop {
    fn title_slot(&self, width: f32, cx: &Context<Self>) -> Div {
        let chrome = self.chrome.read(cx);
        let label = match self.page {
            Page::Player => "开始游戏",
            Page::Library => "游戏实例",
            Page::Java => "Java 环境",
            Page::Settings => "设置",
            Page::Diagnostics => "运行与诊断",
            Page::Manage => "管理实例",
            Page::Catalog | Page::Resources => "下载中心",
            Page::Transfers => "下载任务",
            _ => "下载游戏",
        };
        let has_title = !chrome.title().is_empty();
        div()
            .min_w_0()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .when(chrome.centered(), |d| d.justify_center())
            .children(
                (width >= 1000. || has_title || chrome.image().is_some()).then(|| {
                    div()
                        .min_w_0()
                        .max_w_full()
                        .flex()
                        .items_center()
                        .gap_2()
                        .children(chrome.image().map(|im| {
                            img(im.clone())
                                .size(px(20.))
                                .object_fit(ObjectFit::Contain)
                                .flex_shrink_0()
                        }))
                        .child(
                            subdued(
                                if has_title {
                                    format!("{} · {label}", chrome.title())
                                } else {
                                    label.into()
                                },
                                cx,
                            )
                            .min_w_0()
                            .truncate(),
                        )
                }),
            )
    }
}
