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
use ylmcl_contract::{LocalVersionEntry, VersionCategory};
impl Desktop {
    pub(super) fn read_pools(&mut self, cx: &mut Context<Self>) {
        self.pool_epoch += 1;
        let epoch = self.pool_epoch;
        let service = self.service.clone();
        let task = self
            .runtime
            .spawn_blocking(move || service.list_version_pools());
        cx.spawn(async move |v, cx| {
            let r = task
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                if epoch == s.pool_epoch {
                    s.pools = Some(r);
                    cx.notify()
                }
            });
        })
        .detach()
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
        let mut entries = std::collections::HashMap::<&String, &LocalVersionEntry>::new();
        if let Some(Ok(pools)) = &self.pools {
            for pool in &pools.pools {
                for v in &pool.versions {
                    if let Some(id) = &v.instance_id {
                        entries.insert(id, v);
                    }
                }
            }
            for issue in &pools.issues {
                page = page.child(
                    div()
                        .text_sm()
                        .text_color(mute)
                        .child(issue.message.clone()),
                );
            }
        } else if let Some(Err(e)) = &self.pools {
            page = page.child(div().text_color(cx.theme().danger).child(e.clone()))
        }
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
                        let entry = entries.get(&r.instance.id);
                        entry.map_or_else(
                            || {
                                if r.instance.components.iter().any(|p| p.id != "game") {
                                    VersionCategory::ModCapable
                                } else {
                                    VersionCategory::Vanilla
                                }
                            },
                            |e| e.category,
                        ) == cat
                            && (!self.only_favorites || entry.is_some_and(|e| e.favorite))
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
