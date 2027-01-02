use super::*;
use gpui_kit::component::button::{Button, ButtonVariants};
use std::rc::Rc;
type Run = dyn Fn(&mut Desktop, &mut Window, &mut Context<Desktop>);
pub(super) struct Choice {
    key: String,
    title: String,
    note: String,
    badge: Option<intake::Compatibility>,
    action: Rc<Run>,
}
impl Choice {
    pub fn new(
        key: impl Into<String>,
        title: impl Into<String>,
        note: impl Into<String>,
        action: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            note: note.into(),
            badge: None,
            action: Rc::new(action),
        }
    }

    pub(super) fn badge(mut self, level: intake::Compatibility) -> Self {
        self.badge = Some(level);
        self
    }
}
impl Desktop {
    pub(super) fn choose_drop(
        &self,
        title: &'static str,
        source: String,
        detail: impl Into<String>,
        choices: Vec<Choice>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = cx.weak_entity();
        let detail = detail.into();
        let epoch = self.intake.sequence;
        w.open_dialog(cx, move |d, w, cx| {
            let t = cx.theme();
            let mut list = ui::column()
                .gap_2()
                .id("local-drop-actions")
                .p(px(3.))
                .max_h((w.viewport_size().height - px(275.)).clamp(px(120.), px(375.)))
                .overflow_y_scroll();
            for choice in &choices {
                let target = target.clone();
                let action = choice.action.clone();
                let badge = choice.badge.map(|mark| match mark {
                    intake::Compatibility::Match => ("版本匹配", t.primary),
                    intake::Compatibility::Unknown => ("待核对", t.muted_foreground),
                    intake::Compatibility::Mismatch => ("不匹配", t.danger),
                });
                let detail = format!("{} · {}", choice.title, choice.note);
                list = list.child(
                    Button::new(SharedString::from(choice.key.clone()))
                        .accessibility_label(if let Some((text, _)) = badge {
                            format!("{detail} · {text}")
                        } else {
                            choice.title.clone()
                        })
                        .tooltip(detail)
                        .outline()
                        .w_full()
                        .h(px(62.))
                        .p_0()
                        .rounded(px(11.))
                        .child(
                            ui::row()
                                .w_full()
                                .px_3()
                                .gap_2()
                                .child(
                                    ui::column()
                                        .gap_1()
                                        .flex_1()
                                        .min_w_0()
                                        .items_start()
                                        .child(
                                            div()
                                                .max_w_full()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(choice.title.clone()),
                                        )
                                        .child(
                                            ui::note(choice.note.clone(), cx)
                                                .max_w_full()
                                                .truncate(),
                                        ),
                                )
                                .children(badge.map(|(text, color)| ui::tag(text, color)))
                                .child(
                                    ui::icon(IconName::ChevronRight).text_color(t.muted_foreground),
                                ),
                        )
                        .on_click(move |_, w, cx| {
                            w.close_dialog(cx);
                            let target = target.clone();
                            let run = action.clone();
                            w.defer(cx, move |w, cx| {
                                let _ = target.update(cx, |s, cx| {
                                    if s.intake.sequence == epoch
                                        && !w.has_active_dialog(cx)
                                        && !w.has_active_sheet(cx)
                                    {
                                        run(s, w, cx)
                                    }
                                });
                            })
                        }),
                );
            }
            d.centered().w(px(554.)).title(title).child(
                ui::column()
                    .gap_3()
                    .child(
                        ui::row()
                            .gap_2()
                            .child(ui::icon(IconName::Package).text_color(t.primary))
                            .child(
                                div()
                                    .id("local-drop-name")
                                    .role(Role::Status)
                                    .aria_label(source.clone())
                                    .test_support()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(source.clone()),
                            ),
                    )
                    .child(
                        div()
                            .id("local-drop-description")
                            .max_h(px(84.))
                            .overflow_y_scroll()
                            .child(ui::note(detail.clone(), cx)),
                    )
                    .child(list)
                    .child(
                        ui::row().justify_end().child(
                            Button::new("local-drop-dismiss")
                                .ghost()
                                .label("取消")
                                .on_click(|_, w, cx| w.close_dialog(cx)),
                        ),
                    ),
            )
        });
    }
}
