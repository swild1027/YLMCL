use super::*;
use gpui_kit::component::button::{Button, ButtonVariants};
use std::rc::Rc;
type Run = dyn Fn(&mut Desktop, &mut Window, &mut Context<Desktop>);
pub(super) struct Choice {
    key: String,
    title: String,
    note: String,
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
            action: Rc::new(action),
        }
    }
}
impl Desktop {
    pub(super) fn choose_drop(
        &self,
        title: &'static str,
        source: String,
        detail: &'static str,
        choices: Vec<Choice>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = cx.weak_entity();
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
                list = list.child(
                    Button::new(SharedString::from(choice.key.clone()))
                        .accessibility_label(choice.title.clone())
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
            d.centered().w(px(494.)).title(title).child(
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
                    .child(ui::note(detail, cx))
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
