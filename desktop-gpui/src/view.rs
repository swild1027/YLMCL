mod player_bar;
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
/// Keep the original left-hand Y mark at its designed proportions.
pub(crate) fn brand(cx: &App) -> Div {
    let t = cx.theme();
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(9.))
        .child(
            div()
                .size(px(36.))
                .flex_shrink_0()
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .bg(t.primary)
                .child(brand_glyph(t.primary_foreground)),
        )
        .child(
            div()
                .text_size(px(20.))
                .line_height(px(25.))
                .font_weight(FontWeight::BOLD)
                .child("YLMCL"),
        )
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
        self.portrait.update(cx, |p, cx| {
            p.close_wardrobe(cx);
            p.set_visible(self.page == Page::Player, cx)
        });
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
        let trigger = if self.page != Page::Player {
            self.account_trigger.clone()
        } else if from_identity {
            self.identity_trigger.clone()
        } else {
            self.portrait_trigger.clone()
        };
        trigger.focus(window, cx);
        self.sidebar_poster = self.portrait.read(cx).current_frame();
        self.portrait.update(cx, |p, cx| {
            p.set_visible(true, cx);
            p.open_wardrobe(cx)
        });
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
        let height: f32 = window.viewport_size().height.into();
        let margin = (width * 0.035).clamp(24., 68.);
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
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        component::TitleBar::new()
                            .h(px(58.))
                            .child(self.player_bar(width, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .id("workspace-scroll")
                            .when(self.page != Page::Manage, |d| d.track_scroll(&self.scroll))
                            .when(
                                matches!(
                                    self.page,
                                    Page::Settings
                                        | Page::Catalog
                                        | Page::Resources
                                        | Page::Library
                                        | Page::Manage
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
                                        | Page::Manage
                                ),
                                |d| d.overflow_y_scroll(),
                            )
                            .when(!home, |d| d.px(px(margin)).pt(px(20.)).pb(px(24.)))
                            .when(home, |body| {
                                body.child(self.player_panel(width, height, margin, window, cx))
                            })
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
    fn title_slot(&self, _width: f32, cx: &Context<Self>) -> Div {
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
            .children((has_title || chrome.image().is_some()).then(|| {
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
            }))
    }
}
