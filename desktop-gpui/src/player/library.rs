pub(crate) mod discovery;
mod removal;
pub(crate) use removal::Removal;
mod row_view;
mod rows;

use rows::Item;
pub(crate) use rows::{Anchor, Rows};

use crate::{Desktop, Page, ui};
use gpui_kit::prelude::FluentBuilder as _;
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
    fn compact_rows(&self) -> bool {
        self.compact_library
            .unwrap_or_else(|| self.shelf.as_ref().is_some_and(|s| s.rows.len() >= 24))
    }
    pub(crate) fn read_pools(&mut self, cx: &mut Context<Self>) {
        self.discovery.update(cx, |d, cx| {
            d.bootstrap(cx);
            d.refresh(cx);
        });
    }
    pub(crate) fn library_view(&mut self, cx: &mut Context<Self>) -> Div {
        // Finding games has its own scroll area. Existing library groups keep
        // their anchor and cannot be mistaken for more search results.
        if self.discovery.read(cx).searching() {
            return div().size_full().min_h_0().child(
                div()
                    .id("find-workspace")
                    .size_full()
                    .overflow_y_scroll()
                    .pr_1()
                    .pb_3()
                    .child(self.discovery.clone()),
            );
        }
        self.sync_library(cx);
        let render_item = cx.processor(|s, ix, w, cx| s.library_item(ix, w, cx));
        let status = if !self.player_note.is_empty() {
            Some(self.player_note.as_str())
        } else if !self.game_launch.message().is_empty() {
            Some(self.game_launch.message())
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

    fn library_item(&self, ix: usize, w: &Window, cx: &Context<Self>) -> AnyElement {
        match self.library_rows.items.get(ix) {
            Some(Item::Header) => self.library_header(cx).into_any_element(),
            Some(Item::Group(label, count)) => ui::row()
                .w_full()
                .pt(px(23.))
                .pb_3()
                .child(ui::section(*label))
                .child(ui::note(count.to_string(), cx))
                .child(
                    div()
                        .flex_1()
                        .ml_2()
                        .h(px(1.))
                        .bg(cx.theme().border.opacity(0.55)),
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
                    self.library_rows.locate_strength(&row.instance.id, w, cx),
                    record,
                    shelf.selected.as_ref() == Some(&row.instance.id),
                    cx,
                )
                .into_any_element()
            }
            Some(Item::Unregistered(entry)) => row_view::unregistered(entry, cx).into_any_element(),
            Some(Item::Empty) if self.discovery.read(cx).searching() => div().into_any_element(),
            Some(Item::Empty) => {
                let filtering = self.only_favorites
                    || !self.library_search.read(cx).value().is_empty()
                    || self.discovery.read(cx).source_id() != "all";
                let loaded = self.shelf.is_some();
                ui::column()
                    .w_full()
                    .items_center()
                    .py(px(45.))
                    .gap_3()
                    .child(
                        Icon::from(if filtering {
                            IconName::Search
                        } else {
                            IconName::Box
                        })
                        .size(px(34.))
                        .text_color(cx.theme().muted_foreground),
                    )
                    .child(ui::section(if !loaded {
                        "正在读取游戏…"
                    } else if filtering {
                        "没找到符合条件的游戏"
                    } else {
                        "你的游戏库还是空的"
                    }))
                    .when(loaded && filtering, |d| {
                        d.child(
                            Button::new("library-clear-filters")
                                .outline()
                                .label("显示全部游戏")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.only_favorites = false;
                                    s.library_search.update(cx, |i, cx| i.set_value("", w, cx));
                                    s.discovery
                                        .update(cx, |v, cx| v.select_source("all".into(), w, cx));
                                    s.library_rows.invalidate();
                                    cx.notify();
                                })),
                        )
                    })
                    .when(loaded && !filtering, |d| {
                        d.child(ui::note("下载一个版本，或添加电脑上已有的游戏目录。", cx))
                            .child(
                                Button::new("library-get-started")
                                    .primary()
                                    .label("选择游戏版本")
                                    .on_click(cx.listener(|s, _, w, cx| s.open_catalog(w, cx))),
                            )
                    })
                    .into_any_element()
            }
            None => div().into_any_element(),
        }
    }

    fn library_header(&self, cx: &Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let total = self.shelf.as_ref().map(|s| s.rows.len()).filter(|n| *n > 0);
        let quick = ui::row()
            .flex_wrap()
            .when(cfg!(windows)&&total.is_some_and(|n|n>1),|d|d.child(
                Button::new("library-dedup").outline().label("文件去重").icon(ui::icon(IconName::Layers))
                    .on_click({let owner=cx.weak_entity();move|_,w,cx|super::manage::maintenance::open_selection(&owner,None,w,cx)})))
            .child(
                Button::new("library-history")
                    .outline()
                    .icon(ui::icon(IconName::ArchiveRestore))
                    .label("世界备份")
                    .tooltip("给单人世界做备份，也能在原游戏已移除后找回存档。")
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
                    .icon(ui::icon(IconName::PackagePlus))
                    .label("导入整合包")
                    .tooltip("可直接拖入整合包或游戏文件夹，确认后再导入。")
                    .h(px(36.))
                    .on_click(cx.listener(|s, _, w, cx| s.import_pack(w, cx))),
            )
            .child(
                Button::new("library-download")
                    .primary()
                    .icon(ui::icon(IconName::Plus))
                    .label("下载游戏")
                    .h(px(36.))
                    .on_click(cx.listener(|s, _, w, cx| s.open_catalog(w, cx))),
            );
        ui::column().id("library-header").test_support().track_focus(&self.library_rows.header_focus)
            .w_full().gap(px(18.))
            .child(ui::toolbar()
                .child(ui::row().child(ui::heading("游戏库"))
                    .children(total.map(|n|ui::tag(format!("{n} 个游戏"),t.muted_foreground)))
                    .child(ui::explain("library-guide","游戏实例",
                        "同一个版本也可以有几份独立配置。点击游戏名称就能管理它。",
                        "首页会记住上次成功打开的游戏。切换卡片只影响这次选择。不同游戏是否共用存档取决于隔离设置。",cx)))
                .child(quick))
            .child(ui::panel(cx).flex_row().items_center().px_3().py_2().gap_3()
                .child(self.wardrobe_shortcut(cx.weak_entity(),Page::Library,88.,cx))
                .child(div().w(px(1.)).h(px(65.)).bg(t.border))
                .child(ui::column().flex_1().min_w_0().gap_2().child(ui::row().gap_4()
                .child(div().min_w_0().flex_1().child(Input::new(&self.library_search)
                    .id("library-search").aria_label("搜索实例库").prefix(ui::icon(IconName::Search)).h(px(38.))))
                .child(Checkbox::new("library-compact").label("紧凑列表").checked(self.compact_rows())
                    .tooltip("缩小封面和行距，方便浏览较多版本。只影响本次窗口。")
                    .on_click(cx.listener(|s,on,_,cx|{s.compact_library=Some(*on);s.library_rows.invalidate();cx.notify()})))
                .child(Checkbox::new("favorites").label("仅收藏").checked(self.only_favorites)
                    .on_click(cx.listener(|s,v,_,cx|{s.only_favorites = *v;s.library_rows.invalidate();cx.notify()})))
                .child(Button::new("library-refresh").ghost().icon(ui::icon(IconName::RefreshCw)).accessibility_label("刷新")
                    .tooltip("重新读取游戏和已登记目录").on_click(cx.listener(|s,_,_,cx|{
                        s.refresh_player();s.read_pools(cx);cx.notify()
                    }))))
                .child(self.discovery.clone())))
    }
}

#[cfg(any(
    all(test, feature = "headless-ui"),
    all(windows, feature = "ui-replay")
))]
pub(crate) const HISTORY_LEVEL: &[u8] = &[
    31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 227, 98, 96, 224, 98, 96, 113, 73, 44, 73, 228, 96, 224,
    244, 73, 45, 75, 205, 241, 75, 204, 77, 5, 138, 164, 230, 230, 51, 51, 112, 131, 36, 194, 82,
    139, 138, 51, 243, 243, 24, 24, 120, 59, 25, 24, 0, 27, 218, 114, 145, 48, 0, 0, 0,
];

#[cfg(all(test, feature = "headless-ui"))]
mod tests;
