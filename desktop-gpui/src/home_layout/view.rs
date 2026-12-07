use super::{Config, Panel, Shelf, Source, store};
use crate::settings::{muted, section, title};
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

const ORDERS: [Shelf; 2] = [Shelf::Library, Shelf::Resources];

fn label(text: &'static str) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let source = self.config.as_ref().map(|c| &c.source);
        let subscribed = matches!(source, Some(Source::Subscription { .. }));
        let status = match source {
            None => "未读取",
            Some(Source::BuiltIn) => "预设布局",
            Some(Source::Local) => "本机布局",
            Some(Source::Subscription { .. }) => "订阅布局",
        };
        let form = self
            .inputs
            .as_ref()
            .filter(|_| self.expanded && source.is_some())
            .map(|inputs| {
                let draft = self.form_layout(cx);
                let changed = draft != *self.layout();
                let working = self.working.is_some();
                let manual_fetch = self.fetch.as_ref().is_some_and(|f| !f.automatic);
                let busy = working || manual_fetch;
                let note_len = draft.note.as_ref().map_or(0, |v| v.encode_utf16().count());
                let mut presets = div().flex().flex_wrap().gap_2();
                for (id, name, show, order) in [
                    ("home-layout-daily", "日常", true, Shelf::Library),
                    ("home-layout-launch-only", "只看启动", false, Shelf::Library),
                    ("home-layout-discover", "发现资源", true, Shelf::Resources),
                ] {
                    presets = presets.child(
                        Button::new(id)
                            .outline()
                            .label(name)
                            .toggled(
                                draft.library == show
                                    && draft.resources == show
                                    && (!show || draft.order == order),
                            )
                            .disabled(busy)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.draft.library = show;
                                s.draft.resources = show;
                                s.draft.order = order;
                                cx.notify();
                            })),
                    );
                }
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(muted(
                        "决定启动卡旁和下方出现什么。启动、状态和故障提示始终保留。",
                        cx,
                    ))
                    .child(presets)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_4()
                            .child(
                                Checkbox::new("home-layout-library")
                                    .label("我的实例")
                                    .checked(draft.library)
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, value, _, cx| {
                                        s.draft.library = *value;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Checkbox::new("home-layout-resources")
                                    .label("探索资源")
                                    .checked(draft.resources)
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, value, _, cx| {
                                        s.draft.resources = *value;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .children((draft.library && draft.resources).then(|| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(label("优先显示"))
                            .child(
                                RadioGroup::horizontal("home-layout-order")
                                    .children(["我的实例", "探索资源"])
                                    .selected_index(
                                        ORDERS.iter().position(|order| *order == draft.order),
                                    )
                                    .disabled(busy)
                                    .on_change(cx.listener(|s, i: &usize, _, cx| {
                                        if let Some(order) = ORDERS.get(*i) {
                                            s.draft.order = *order;
                                            cx.notify();
                                        }
                                    })),
                            )
                    }))
                    .child(
                        div()
                            .w_full()
                            .max_w(px(570.))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .child(label("首页留言"))
                                    .child(muted(format!("{note_len} / 240"), cx)),
                            )
                            .child(
                                Input::new(&inputs.note)
                                    .id("home-layout-note")
                                    .aria_label("首页留言")
                                    .disabled(busy),
                            )
                            .children((note_len > 240).then(|| {
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().danger)
                                    .child("留言过长；部分符号会占两个字符。")
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("home-layout-apply")
                                    .primary()
                                    .label(if subscribed {
                                        "应用本机布局并停止订阅"
                                    } else {
                                        "应用本机布局"
                                    })
                                    .disabled(busy || (!changed && !subscribed) || note_len > 240)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.apply(
                                            Config {
                                                layout: s.form_layout(cx),
                                                source: Source::Local,
                                            },
                                            "已应用本机布局。",
                                            false,
                                            cx,
                                        );
                                    })),
                            )
                            .children(changed.then(|| {
                                Button::new("home-layout-revert-draft")
                                    .ghost()
                                    .label("还原未应用的修改")
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.sync_draft(false, cx);
                                        cx.notify();
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .border_t_1()
                            .border_color(cx.theme().border)
                            .pt_3()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(label("布局文件与订阅"))
                            .child(muted(
                                "支持旧版的 ylmcl-home/1 布局文件；订阅读取失败时保留当前首页。",
                                cx,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(
                                        Button::new("home-layout-open")
                                            .outline()
                                            .label("载入本地布局…")
                                            .disabled(busy)
                                            .on_click(
                                                cx.listener(|s, _, _, cx| s.choose_local(cx)),
                                            ),
                                    )
                                    .child(
                                        Button::new("home-layout-copy")
                                            .ghost()
                                            .label("复制当前布局 JSON")
                                            .disabled(working)
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                match store::encode(s.layout()) {
                                                    Ok(text) => {
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(text),
                                                        );
                                                        s.notice =
                                                            Some("已复制已应用的布局 JSON。");
                                                    }
                                                    Err(e) => s.error = Some(e),
                                                }
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(label("布局订阅地址"))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div().w_full().max_w(px(460.)).child(
                                            Input::new(&inputs.address)
                                                .id("home-layout-address")
                                                .aria_label("布局订阅地址")
                                                .disabled(busy),
                                        ),
                                    )
                                    .child(
                                        Button::new("home-layout-subscribe")
                                            .outline()
                                            .label("读取并应用订阅")
                                            .disabled(
                                                busy || inputs
                                                    .address
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .is_empty(),
                                            )
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                let Some(inputs) = &s.inputs else { return };
                                                match store::address(
                                                    inputs.address.read(cx).value().as_str(),
                                                ) {
                                                    Ok(address) => {
                                                        s.address_error = None;
                                                        s.subscribe(address, false, cx);
                                                    }
                                                    Err(e) => {
                                                        s.address_error = Some(e);
                                                        cx.notify();
                                                    }
                                                }
                                            })),
                                    ),
                            )
                            .children(self.address_error.as_ref().map(|e| {
                                div()
                                    .id("home-layout-address-error")
                                    .role(Role::Alert)
                                    .text_sm()
                                    .text_color(cx.theme().danger)
                                    .child(e.clone())
                            })),
                    )
            });
        section(cx)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(title("主页内容"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(muted(status, cx))
                            .child(
                                Button::new("home-layout-disclosure")
                                    .ghost()
                                    .label(if self.expanded { "收起" } else { "展开" })
                                    .accessibility_label(if self.expanded {
                                        "收起主页内容"
                                    } else {
                                        "展开主页内容"
                                    })
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.expanded = !s.expanded;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .children(form)
            .children(
                self.working
                    .or(self.fetch.as_ref().map(|_| "正在读取订阅布局…"))
                    .map(|message| muted(message, cx).id("home-layout-busy").role(Role::Status)),
            )
            .children(
                self.notice
                    .map(|notice| muted(notice, cx).id("home-layout-msg").role(Role::Status)),
            )
            .children(self.error.as_ref().map(|e| {
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("home-layout-error")
                            .role(Role::Alert)
                            .text_sm()
                            .text_color(cx.theme().danger)
                            .child(e.clone()),
                    )
                    .child(
                        Button::new("home-layout-reload")
                            .ghost()
                            .label("重新读取")
                            .disabled(self.working.is_some())
                            .on_click(cx.listener(|s, _, _, cx| s.load(cx))),
                    )
            }))
    }
}
