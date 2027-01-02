//! Shared language for the two native workspaces. The caller still owns every
//! operation, its target, disabled state, and any confirmation it requires.
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, FocusableExt, Icon,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        popover::Popover,
    },
    prelude::FluentBuilder as _,
    *,
};

pub(crate) fn icon(glyph: IconName) -> Icon {
    Icon::from(glyph).size(px(17.))
}

pub(crate) fn status(id: &'static str, text: String, alert: bool, cx: &App) -> impl IntoElement {
    div()
        .id(id)
        .role(if alert { Role::Alert } else { Role::Status })
        .aria_label(text.clone())
        .test_support()
        .text_sm()
        .text_color(if alert { cx.theme().danger } else { cx.theme().muted_foreground })
        .child(text)
}

pub(crate) fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(30.))
        .line_height(px(40.))
        .font_weight(FontWeight::BOLD)
        .child(text.into())
}
pub(crate) fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .min_w_0()
        .text_size(px(13.5))
        .line_height(px(20.))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}
pub(crate) fn row() -> Div {
    div().flex().min_w_0().items_center().gap_2()
}

/// The outside row owns the continuous hover surface. Keep a real button
/// for keyboard activation, accessibility, tooltip and disabled behaviour.
/// Only the currently keyboard-focused action gets its own ring.
#[derive(IntoElement)]
pub(crate) struct RowBody {
    button: Button,
    inset: Option<FocusHandle>,
}

pub(crate) fn row_body(button: Button) -> RowBody {
    RowBody {
        button,
        inset: None,
    }
}

/// Edge-to-edge rows leave no room outside the scroll mask. Reuse the
/// button's original focus handle and draw within its padding.
pub(crate) fn inset_row_body(focus: &FocusHandle, button: Button) -> RowBody {
    RowBody {
        button,
        inset: Some(focus.clone()),
    }
}

impl RenderOnce for RowBody {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let button = self.button.custom(ButtonCustomVariant::new(cx));
        let keyboard = window.last_input_was_keyboard();
        let Some(focus) = self.inset else {
            return button.focus_ring(keyboard);
        };
        let theme = cx.theme();
        button.track_focus(&focus).focus_ring(false).when(
            keyboard && focus.is_focused(window),
            |button| {
                let ink = theme.ring.alpha(0.8);
                button.child(
                    div()
                        .absolute()
                        .left(px(4.))
                        .right(px(2.))
                        .top(px(1.))
                        .bottom(px(1.))
                        .rounded(px(7.))
                        .border(px(2.))
                        .border_color(ink),
                )
            },
        )
    }
}

pub(crate) fn row_hover(base: Hsla, cx: &App) -> Hsla {
    let t = cx.theme();
    base.blend(
        t.primary
            .opacity(if t.background.l > 0.5 { 0.085 } else { 0.065 }),
    )
}
pub(crate) fn column() -> Div {
    div().flex().flex_col().min_w_0().gap_3()
}
pub(crate) fn panel(cx: &App) -> Div {
    let t = cx.theme();
    column()
        .rounded(px(14.))
        .bg(t.secondary)
        .border_1()
        .border_color(t.border.opacity(0.52))
        .p(px(20.))
}
pub(crate) fn section(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(18.))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(26.))
        .child(text.into())
}
pub(crate) fn toolbar() -> Div {
    row().w_full().flex_wrap().justify_between().gap_3()
}
pub(crate) fn tab(
    id: &'static str,
    label: &'static str,
    glyph: IconName,
    active: bool,
    cx: &App,
) -> Button {
    let t = cx.theme();
    Button::new(id)
        .ghost()
        .toggled(active)
        .accessibility_label(label)
        .h(px(39.))
        .rounded(px(9.))
        .focus_ring(false)
        .border_1()
        .border_color(transparent_black())
        .focus_visible(|style| style.border_color(t.ring))
        .px(px(14.))
        .when(active, |b| b.bg(t.accent))
        .child(
            row()
                .text_color(if active {
                    t.foreground
                } else {
                    t.muted_foreground
                })
                .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(icon(glyph).when(active, |d| d.text_color(t.primary)))
                .child(label),
        )
}

pub(crate) fn tag(label: impl Into<SharedString>, ink: Hsla) -> Div {
    div()
        .flex_shrink_0()
        .text_size(px(12.))
        .line_height(px(17.))
        .px(px(8.))
        .py(px(3.))
        .font_weight(FontWeight::MEDIUM)
        .rounded(px(6.))
        .text_color(ink)
        .bg(ink.opacity(0.10))
        .child(label.into())
}

/// Keep short explanations by the concept. A hover gives the purpose. Click
/// (or keyboard activation) holds the explanation open and reveals the scope.
/// Do not put a blocking reason or destructive confirmation only in a tip.
pub(crate) fn explain(
    id: &'static str,
    term: &'static str,
    why: &'static str,
    scope: &'static str,
    cx: &App,
) -> Popover {
    Popover::new(SharedString::from(format!("guide-{id}")))
        .anchor(Anchor::TopLeft)
        .offset(px(6.))
        .trigger(
            Button::new(id)
                .ghost()
                .tab_stop(true)
                .accessibility_label(format!("了解{term}"))
                .tooltip(format!("{why}\n点击查看影响范围"))
                .tooltip_placement(gpui_kit::base::Placement::Bottom)
                .tooltip_show_delay(std::time::Duration::from_millis(490))
                .icon(icon(IconName::CircleQuestionMark).text_color(cx.theme().muted_foreground))
                .size(px(25.))
                .p_0(),
        )
        .content(move |_, window, cx| {
            let t = cx.theme();
            let width = (f32::from(window.viewport_size().width) - 44.).clamp(180., 306.);
            column()
                .id(SharedString::from(format!("guide-card-{id}")))
                .role(Role::Group)
                .aria_label(term)
                .test_support()
                .w(px(width))
                .gap_2()
                .p_2()
                .child(
                    row()
                        .child(icon(IconName::BookOpen).text_color(t.primary))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(term)),
                )
                .child(div().text_size(px(14.)).line_height(px(22.)).child(why))
                .child(note(scope, cx).pt_2().border_t_1().border_color(t.border))
        })
}

/// A short outcome or recovery step with visible text even in low effects mode.
pub(crate) fn message(text: impl Into<SharedString>, warning: bool, cx: &App) -> Div {
    let t = cx.theme();
    let ink = if warning { t.danger } else { t.primary };
    let glyph = if warning {
        IconName::TriangleAlert
    } else {
        IconName::Info
    };
    row()
        .items_start()
        .gap_3()
        .p_3()
        .rounded(px(10.))
        .bg(ink.opacity(0.075))
        .child(icon(glyph).mt(px(2.)).text_color(ink))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .line_height(px(21.))
                .child(text.into()),
        )
}

/// The whole header is one keyboard stop and one hit target. Keep the
/// direction and action visible even before hover and in reduced motion.
pub(crate) fn settings_row(
    id: &'static str,
    title: &'static str,
    summary: impl Into<SharedString>,
    icon: IconName,
    open: bool,
    cx: &App,
) -> Button {
    let t = cx.theme();
    let verb = if open { "收起" } else { "展开" };
    let summary = summary.into();
    let ink = if open { t.primary } else { t.foreground };
    Button::new(id)
        .outline()
        .tab_stop(true)
        .aria_expanded(open)
        .accessibility_label(format!("{verb}{title} · {summary}"))
        .w_full()
        .h(px(64.))
        .rounded(px(12.))
        .bg(t.secondary)
        .border_color(if open {
            t.primary.opacity(0.48)
        } else {
            t.border
        })
        .p_0()
        .child(
            row()
                .size_full()
                .px_4()
                .gap_3()
                .child(crate::ui::icon(icon).text_color(t.primary))
                .child(section(title).flex_shrink_0().text_color(t.foreground))
                .child(note(summary, cx).flex_1().text_right().truncate())
                .child(
                    row()
                        .flex_shrink_0()
                        .gap_1()
                        .px_3()
                        .h(px(32.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(ink.opacity(0.23))
                        .bg(ink.opacity(0.07))
                        .text_color(ink)
                        .text_sm()
                        .child(verb)
                        .child(crate::ui::icon(if open {
                            assets::IconName::ChevronDown
                        } else {
                            assets::IconName::ChevronRight
                        })),
                ),
        )
}

pub(crate) fn short_path(path: &str) -> String {
    // Keep the drive and the nearest useful folder names. The original
    // unabridged path and identity remain available in the detail view.
    let chars = path.chars().count();
    if let Some((drive, rest)) = path.split_once(":\\")
        && drive.len() == 1
        && drive.as_bytes()[0].is_ascii_alphabetic()
    {
        let mut folders = rest.rsplit('\\').take(4).collect::<Vec<_>>();
        folders.reverse();
        let tail = folders.join("\\");
        if tail.len() < rest.len() && tail.chars().count() <= 54 {
            return format!("{drive}:\\…\\{tail}");
        }
    }
    if chars <= 62 {
        return path.to_owned();
    }
    format!(
        "{}…{}",
        path.chars().take(7).collect::<String>(),
        path.chars().skip(chars - 51).collect::<String>()
    )
}
