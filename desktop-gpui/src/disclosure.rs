//! A fixed-position two-segment disclosure mark. Its middle vertex crosses
//! the baseline rather than rotating the surrounding control or opening a menu.
use gpui_kit::{
    component::{
        ActiveTheme,
        button::{Button, ButtonVariants},
    },
    *,
};
use std::time::{Duration, Instant};
#[derive(Default)]
pub struct Disclosure {
    open: bool,
    transition: Option<(Instant, f32)>,
}
impl Disclosure {
    pub fn open(&self) -> bool {
        self.open
    }
    fn progress(&self, now: Instant, reduced: bool) -> (f32, bool) {
        let target = if self.open { 1. } else { 0. };
        if let Some((start, from)) = self.transition
            && !reduced
        {
            let t = (now.saturating_duration_since(start).as_secs_f32()
                / Duration::from_millis(140).as_secs_f32())
            .min(1.);
            return (target + (from - target) * (1. - t).powi(3), t < 1.);
        }
        (target, false)
    }
    pub fn toggle(&mut self, reduced: bool) {
        let now = Instant::now();
        let (from, _) = self.progress(now, reduced);
        self.open = !self.open;
        self.transition = (!reduced).then_some((now, from));
    }
    pub fn arrow(&self, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let (position, moving) = self.progress(Instant::now(), cx.reduce_motion());
        if moving {
            window.request_animation_frame()
        }
        let ink = cx.theme().muted_foreground;
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let xy = |x: f32, y: f32| {
                    point(
                        b.origin.x + b.size.width * x,
                        b.origin.y + b.size.height * y,
                    )
                };
                let edge = 0.33 + 0.34 * position;
                let center = 1. - edge;
                let mut path = PathBuilder::stroke(px(1.5));
                path.move_to(xy(0.16, edge));
                path.line_to(xy(0.5, center));
                path.line_to(xy(0.84, edge));
                w.paint_path(path.build().expect("two-segment mark"), ink);
            },
        )
        .size(px(14.))
    }
    pub fn button(
        &self,
        id: &'static str,
        label: &'static str,
        window: &Window,
        cx: &App,
    ) -> Button {
        let arrow = self.arrow(window, cx);
        Button::new(id)
            .ghost()
            .accessibility_label(label)
            .w_full()
            .h(px(42.))
            .rounded(px(0.))
            .p_0()
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                    .child(arrow),
            )
    }
}
