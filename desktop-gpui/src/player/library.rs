pub(crate) mod discovery;
mod removal;
mod row_view;
mod rows;

use rows::Item;
pub(crate) use rows::{Anchor, Rows};

use crate::Desktop;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Icon,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::Input,
        scroll::ScrollableElement,
    },
    *,
};
impl Desktop {
    pub(crate) fn read_pools(&mut self, cx: &mut Context<Self>) {
        self.discovery.update(cx, |d, cx| {
            d.bootstrap(cx);
            d.refresh(cx);
        });
    }
    pub(crate) fn library_view(&mut self, cx: &mut Context<Self>) -> Div {
        self.sync_library(cx);
        let render_item = cx.processor(|s, ix, _, cx| s.library_item(ix, cx));
        let status = if !self.player_note.is_empty() {
            Some(self.player_note.as_str())
        } else if !self.launch_message.is_empty() {
            Some(self.launch_message.as_str())
        } else {
            None
        };
        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("library-scroll")
                    .test_support()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        list(self.library_rows.state.clone(), render_item)
                            .size_full()
                            .pr(px(10.)),
                    )
                    .vertical_scrollbar(&self.library_rows.state),
            )
            .children(status.map(|message| {
                div()
                    .id("library-status")
                    .role(Role::Status)
                    .aria_label(message.to_owned())
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_2()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(message.to_owned())
            }))
    }

    pub(crate) fn sync_library(&mut self, cx: &mut Context<Self>) {
        let query = self.library_search.read(cx).value();
        self.library_rows.sync(
            self.shelf.as_ref(),
            self.discovery.read(cx),
            query.as_ref(),
            self.only_favorites,
            cx,
        );
    }

    pub(crate) fn restore_library_focus(&self, id: String, w: &mut Window, cx: &Context<Self>) {
        let owner = cx.weak_entity();
        w.on_next_frame(move |w, cx| {
            let _ = owner.update(cx, |d, cx| {
                if d.page == crate::Page::Library
                    && let Some(f) = d.library_rows.instance_focus(&id).cloned()
                {
                    f.focus(w, cx);
                }
            });
        });
    }

    fn library_item(&self, ix: usize, cx: &Context<Self>) -> AnyElement {
        match self.library_rows.items.get(ix) {
            Some(Item::Header) => self.library_header(cx).into_any_element(),
            Some(Item::Group(label, count)) => div()
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .pt_4()
                .pb_2()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(*label),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(count.to_string()),
                )
                .into_any_element(),
            Some(Item::Instance(_, record)) => {
                let shelf = self
                    .shelf
                    .as_ref()
                    .expect("records come from the current shelf");
                let row = &shelf.rows[record.index];
                self.library_row(
                    row,
                    record,
                    shelf.selected.as_ref() == Some(&row.instance.id),
                    cx,
                )
                .into_any_element()
            }
            Some(Item::Unregistered(entry)) => row_view::unregistered(entry, cx).into_any_element(),
            Some(Item::Empty) => div()
                .w_full()
                .py_4()
                .text_color(cx.theme().muted_foreground)
                .child(if self.shelf.is_some() {
                    "没有匹配的实例。"
                } else {
                    "正在读取实例…"
                })
                .into_any_element(),
            None => div().into_any_element(),
        }
    }

    fn library_header(&self, cx: &Context<Self>) -> impl IntoElement {
        let rule = cx.theme().border;
        div()
            .id("library-header")
            .test_support()
            .track_focus(&self.library_rows.header_focus)
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .pb_4()
                    .border_b_1()
                    .border_color(rule)
                    .child(
                        div()
                            .text_size(px(30.))
                            .font_weight(FontWeight::BOLD)
                            .child("游戏实例"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("library-history")
                                    .outline()
                                    .label("世界历史")
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        super::history::open(
                                            s.service.clone(),
                                            s.files.clone(),
                                            cx.weak_entity(),
                                            None,
                                            w,
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                Button::new("library-import")
                                    .outline()
                                    .label("导入整合包")
                                    .on_click(cx.listener(|s, _, w, cx| s.import_pack(w, cx))),
                            )
                            .child(
                                Button::new("library-download")
                                    .outline()
                                    .label("下载游戏")
                                    .on_click(cx.listener(|s, _, w, cx| s.open_catalog(w, cx))),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.library_search)
                                .id("library-search")
                                .aria_label("搜索实例库")
                                .prefix(Icon::from(IconName::Search)),
                        ),
                    )
                    .child(
                        Checkbox::new("favorites")
                            .label("仅收藏")
                            .checked(self.only_favorites)
                            .on_click(cx.listener(|s, v, _, cx| {
                                s.only_favorites = *v;
                                s.library_rows.invalidate();
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("library-refresh")
                            .ghost()
                            .label("刷新")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.refresh_player(None);
                                s.read_pools(cx);
                                cx.notify()
                            })),
                    ),
            )
            .child(self.discovery.clone())
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests;
