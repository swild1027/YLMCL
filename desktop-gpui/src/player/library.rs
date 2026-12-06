pub(crate) mod discovery;

use crate::Desktop;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Icon,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::Input,
    },
    prelude::FluentBuilder as _,
    *,
};
use ylmcl_contract::VersionCategory;
impl Desktop {
    pub(crate) fn read_pools(&mut self, cx: &mut Context<Self>) {
        self.discovery.update(cx, |d, cx| {
            d.bootstrap(cx);
            d.refresh(cx);
        });
    }
    pub(crate) fn library_view(&self, cx: &Context<Self>) -> Div {
        let rule = cx.theme().border;
        let mute = cx.theme().muted_foreground;
        let mut page = div()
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
                        div().flex_1().child(
                            Input::new(&self.library_search)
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
            );
        page = page.child(self.discovery.clone());
        let discovery = self.discovery.read(cx);
        let active_pool = discovery.active_pool();
        if let Some(s) = &self.shelf {
            let rows = s.visible(&self.library_search.read(cx).value(), true);
            let active = s.current();
            let mut count = 0;
            for (cat, label) in [
                (VersionCategory::ModCapable, "可安装 Mod"),
                (VersionCategory::Vanilla, "原版"),
                (VersionCategory::Broken, "异常版本"),
            ] {
                let group: Vec<_> = rows
                    .iter()
                    .copied()
                    .filter(|r| {
                        discovery.accepts(r)
                            && r.category() == cat
                            && (!self.only_favorites || r.favorite)
                    })
                    .collect();
                if group.is_empty() {
                    continue;
                }
                count += group.len();
                page = page
                    .child(
                        div()
                            .mt_3()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{label}　{}", group.len())),
                    )
                    .child(div().flex().flex_col().children(group.into_iter().map(|r| {
                        self.home_row(
                            r,
                            active.is_some_and(|a| a.instance.id == r.instance.id),
                            true,
                            cx,
                        )
                    })));
            }
            if let Some(folder) = active_pool {
                let query = self.library_search.read(cx).value().trim().to_lowercase();
                let without_record = folder
                    .versions
                    .iter()
                    .filter(|entry| entry.instance_id.is_none())
                    .filter(|entry| !self.only_favorites || entry.favorite)
                    .filter(|entry| {
                        query.is_empty()
                            || entry.display_name.to_lowercase().contains(&query)
                            || entry.version_id.to_lowercase().contains(&query)
                    })
                    .collect::<Vec<_>>();
                if !without_record.is_empty() {
                    count += without_record.len();
                    page = page
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("尚未登记的版本"),
                        )
                        .children(without_record.into_iter().map(|entry| {
                            div()
                                .border_b_1()
                                .border_color(rule)
                                .py_2()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(entry.display_name.clone()),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(mute)
                                        .child(entry.version_dir.display().to_string()),
                                )
                                .children(entry.issues.iter().map(|issue| {
                                    div()
                                        .text_sm()
                                        .text_color(mute)
                                        .child(issue.message.clone())
                                }))
                        }));
                }
            }
            if count == 0 {
                page = page.child(div().text_color(mute).child("没有匹配的实例。"));
            }
        } else {
            page = page.child("正在读取实例…")
        }
        page.when(!self.player_note.is_empty(), |p| {
            p.child(self.player_note.clone())
        })
    }
}
