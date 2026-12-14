use super::{Align, Nav, Panel};
use crate::{
    picker::Field,
    settings::{muted, section, title},
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::Input,
        radio::RadioGroup,
    },
    *,
};

const ALIGN: [Align; 2] = [Align::Start, Align::Center];

fn label(text: &'static str) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.form.as_ref().filter(|_| self.expanded && self.config.is_some()).map(|form| {
            let draft = self.current_draft(cx);
            let dirty = self.config.as_ref() != Some(&draft);
            let invalid = draft.validate().err();
            let mut nav = div().flex().flex_wrap().gap_4();
            for (item, name) in Nav::ALL {
                nav = nav.child(Checkbox::new(item.id()).label(name)
                    .checked(!draft.hidden.contains(&item)).disabled(self.busy)
                    .on_click(cx.listener(move |s, shown, _, cx| {
                        if *shown { s.draft.hidden.remove(&item); }
                        else { s.draft.hidden.insert(item); }
                        cx.notify();
                    })));
            }
            div().flex().flex_col().gap_3()
                .child(label("标题栏文字"))
                .child(div().w_full().max_w(px(460.)).child(
                    Input::new(&form.title).id("chrome-title").aria_label("标题栏文字").disabled(self.busy)))
                .child(label("标题位置"))
                .child(RadioGroup::horizontal("chrome-title-position").children(["靠左", "居中"])
                    .selected_index(ALIGN.iter().position(|a| *a == draft.align))
                    .disabled(self.busy).on_change(cx.listener(|s, ix: &usize, _, cx| {
                        if let Some(align) = ALIGN.get(*ix) { s.draft.align = *align; cx.notify(); }
                    })))
                .child(label("标题栏图片"))
                .child(div().w_full().max_w(px(460.)).h_9().child(
                    Field::new(&form.choices).accessibility_label("选择标题栏图片")
                        .placeholder("不显示").search_placeholder("搜索图库").disabled(self.busy)))
                .children(self.art_error.then(|| muted("当前标题图片已不可用；可从图库重选或不显示。", cx)))
                .child(div().border_t_1().border_color(cx.theme().border).pt_3().flex().flex_col().gap_2()
                    .child(label("顶部导航和游戏工具"))
                    .child(nav)
                    .child(muted("隐藏入口不禁用功能。F12 临时显示全部；Ctrl+, 和「快速前往」仍可打开设置。", cx)))
                .children(invalid.as_ref().map(|error| div().id("chrome-draft-error").role(Role::Alert)
                    .text_color(cx.theme().danger).text_sm().child(error.clone())))
                .child(div().flex().flex_wrap().gap_2()
                    .child(Button::new("chrome-apply").primary().label("应用标题栏与导航")
                        .disabled(self.busy || !dirty || invalid.is_some())
                        .on_click(cx.listener(|s, _, _, cx| s.save(cx))))
                    .children(dirty.then(|| Button::new("chrome-discard").ghost().label("放弃未应用修改")
                        .disabled(self.busy).on_click(cx.listener(|s, _, _, cx| {
                            s.sync_draft(cx);
                            s.error = None;
                            cx.notify();
                        })))))
        });
        section(cx)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(title("标题栏与导航"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(muted(
                                if self.hidden_count() == 0 {
                                    "所有入口可见".into()
                                } else {
                                    format!("隐藏 {} 项", self.hidden_count())
                                },
                                cx,
                            ))
                            .child(
                                Button::new("chrome-disclosure")
                                    .ghost()
                                    .label(if self.expanded { "收起" } else { "展开" })
                                    .accessibility_label(if self.expanded {
                                        "收起标题栏与导航"
                                    } else {
                                        "展开标题栏与导航"
                                    })
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.expanded = !s.expanded;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .children(body)
            .children(self.error.as_ref().map(|error| {
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .id("chrome-error")
                            .role(Role::Alert)
                            .text_sm()
                            .text_color(cx.theme().danger)
                            .child(error.clone()),
                    )
                    .child(
                        Button::new("chrome-reload")
                            .ghost()
                            .label("重新读取")
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| s.load(cx))),
                    )
            }))
            .children(self.saved.then(|| {
                muted("标题栏与导航已应用。", cx)
                    .id("chrome-saved")
                    .role(Role::Status)
            }))
    }
}
