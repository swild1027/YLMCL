use super::{Panel, feed, store::AnnouncementMode};
use crate::settings::{muted, section, title};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::Input,
        radio::RadioGroup,
    },
    prelude::FluentBuilder as _,
    *,
};

const MODES: [AnnouncementMode; 3] = [
    AnnouncementMode::Off,
    AnnouncementMode::Important,
    AnnouncementMode::All,
];

fn label(text: &'static str) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let summary = self.prefs.as_ref().map_or("—", |prefs| {
            if prefs.scheduled() {
                "已选择订阅"
            } else if prefs.publisher_enabled() {
                "等待配置通知源"
            } else {
                "未订阅"
            }
        });
        section(cx)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(title("更新与公告"))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(muted(summary, cx))
                            .child(
                                Button::new("notices-disclosure")
                                    .ghost()
                                    .label(if self.expanded { "收起" } else { "展开" })
                                    .accessibility_label(if self.expanded {
                                        "收起更新与公告"
                                    } else {
                                        "展开更新与公告"
                                    })
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.expanded = !s.expanded;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .children(self.expanded.then(|| self.contents(w, cx)))
    }
}

impl Panel {
    fn contents(&self, w: &Window, cx: &Context<Self>) -> Div {
        let mut content = div()
            .flex()
            .flex_col()
            .gap_3()
            .children(self.official.clone());
        if self.reading {
            return content.child(
                muted("正在读取订阅偏好…", cx)
                    .id("notices-loading")
                    .role(Role::Status),
            );
        }
        if let (Some(prefs), Some(field)) = (&self.prefs, &self.field) {
            let draft = field.input.read(cx).value();
            let changing = self.saving;
            let dirty = draft.trim() != prefs.feed;
            let checking = self.request.as_ref().is_some_and(|r| !r.automatic);
            let source_needed = prefs.publisher_enabled() && prefs.feed.is_empty();
            let show_source = prefs.publisher_enabled()
                || !draft.is_empty()
                || !prefs.feed.is_empty()
                || self.publisher_help;
            let announcement_style = if w.viewport_size().width >= px(900.) {
                RadioGroup::horizontal("notices-announcements")
            } else {
                RadioGroup::vertical("notices-announcements")
            };
            content = content
                .child(label("版本提醒"))
                .when(!prefs.scheduled()&&!source_needed,|d|d.child(muted("选择想收到的提醒。没有勾选时，不会定期检查这些订阅。",cx)))
                .child(div().flex().flex_wrap().gap_4()
                    .child(Checkbox::new("notices-releases").label("Minecraft 正式版")
                        .checked(prefs.releases).disabled(changing).on_click(cx.listener(|s, checked, _, cx| {
                            s.change(false, |p| p.releases = *checked, cx);
                        })))
                    .child(Checkbox::new("notices-snapshots").label("Minecraft 快照")
                        .checked(prefs.snapshots).disabled(changing).on_click(cx.listener(|s, checked, _, cx| {
                            s.change(false, |p| p.snapshots = *checked, cx);
                        })))
                    .child(Checkbox::new("notices-updates").label("订阅源的版本消息")
                        .checked(prefs.updates).disabled(changing).on_click(cx.listener(|s, checked, _, cx| {
                            s.change(false, |p| p.updates = *checked, cx);
                        }))))
                .child(label("启动器公告"))
                .child(announcement_style
                    .children(["不提醒", "仅重要公告", "全部公告"])
                    .selected_index(MODES.iter().position(|m| *m == prefs.announcements))
                    .disabled(changing)
                    .on_change(cx.listener(|s, index: &usize, _, cx| {
                        if let Some(mode) = MODES.get(*index) {
                            s.change(false, |p| p.announcements = *mode, cx);
                        }
                    })))
                .child(div().flex().flex_col().gap_2()
                    .child(crate::ui::row().child(
                        Button::new("notices-guide").ghost()
                            .label(if self.publisher_help {"收起订阅源说明"}else{"自定义公告与版本消息…"})
                            .aria_expanded(self.publisher_help)
                            .on_click(cx.listener(|s,_,_,cx|{s.publisher_help = !s.publisher_help;cx.notify()}))))
                    .when(show_source,|d|d
                    .child(label("发行者通知源"))
                    .child(div().flex().flex_wrap().items_center().gap_2()
                        .child(div().w_full().max_w(px(470.)).child(
                            Input::new(&field.input).id("notices-feed").aria_label("发行者通知源").disabled(changing)))
                        .child(Button::new("notices-save").outline().label("保存通知源")
                            .disabled(changing || !dirty).on_click(cx.listener(|s, _, _, cx| s.save_feed(cx)))))
                    .child(muted(if source_needed{"请先填写并保存 HTTPS 地址，才能检查你选择的发行者消息。"}else{"通知源只提供消息，不能安装更新。"}, cx))
                    .children(self.address_error.as_ref().map(|e| {
                        div().id("notices-address-error").role(Role::Alert).text_sm()
                            .text_color(cx.theme().danger).child(e.clone())
                    }))
                    .children((dirty && self.address_error.is_none()).then(|| muted("检查使用已保存的通知源。", cx)))))
                .when(self.publisher_help,|d|d.child(crate::ui::column().gap_1()
                    .child(muted("订阅公告或发行者的版本消息时，使用发行者提供的 HTTPS 地址。它与启动器官方更新分开。",cx))
                    .child(crate::ui::row().child(Button::new("notices-format").ghost().label("复制发布者用的 JSON 示例")
                        .on_click(cx.listener(|s, _, _, cx| {
                            let example = serde_json::json!({
                                "format": "ylmcl-notices/1", "version": feed::CURRENT,
                                "announcements": [{"id": "welcome", "title": "示例公告", "text": "发行者说明", "important": false}]
                            });
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                serde_json::to_string_pretty(&example).expect("built-in notice sample")));
                            s.info = Some("已复制通知源 JSON 示例。".into());
                            cx.notify();
                        }))))))
                .when(prefs.scheduled(),|d|d.child(crate::ui::row()
                    .child(Button::new("notices-check").primary().label(if checking { "正在检查…" } else { "检查已选订阅" })
                        .disabled(changing || checking).on_click(cx.listener(|s, _, _, cx| s.check(false, cx))))));
        }
        content = content
            .children(
                self.info
                    .as_ref()
                    .map(|s| muted(s.clone(), cx).id("notices-info").role(Role::Status)),
            )
            .children(self.error.as_ref().map(|e| {
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("notices-error")
                            .role(Role::Alert)
                            .text_sm()
                            .text_color(cx.theme().danger)
                            .child(e.clone()),
                    )
                    .child(
                        Button::new("notices-reload")
                            .ghost()
                            .label("重新读取")
                            .disabled(self.saving)
                            .on_click(cx.listener(|s, _, _, cx| s.load(cx))),
                    )
            }));
        content.children(self.report.as_ref().map(|(report, checked_at)| {
            let rows = report.items.iter().map(|item| {
                div()
                    .id(SharedString::from(format!("{:?}:{}", item.kind, item.id)))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_w_0()
                    .py_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(item.title.clone()),
                            )
                            .children(item.important.then(|| {
                                div().text_xs().text_color(cx.theme().primary).child("重要")
                            })),
                    )
                    .children((!item.detail.is_empty()).then(|| muted(item.detail.clone(), cx)))
            });
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    muted(
                        format!(
                            "{} · {checked_at}",
                            if report.errors.is_empty() {
                                "上次检查"
                            } else {
                                "上次检查有未完成项"
                            }
                        ),
                        cx,
                    )
                    .id("notices-last-check")
                    .role(Role::Status),
                )
                .children(report.errors.iter().enumerate().map(|(i, error)| {
                    muted(error.clone(), cx)
                        .id(("notices-source-error", i))
                        .role(Role::Alert)
                }))
                .children(
                    (report.items.is_empty() && report.errors.is_empty())
                        .then(|| muted("没有符合当前订阅的消息。", cx)),
                )
                .children(rows)
        }))
    }
}
