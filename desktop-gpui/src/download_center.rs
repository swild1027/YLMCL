//! The rail selects an acquisition workspace; a version is a drill-down, not
//! the destination of the rail. Keep navigation outside the scrolling pane.
use crate::{Desktop, Page};
use gpui_kit::{
    component::{
        ActiveTheme, Icon,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder as _,
    *,
};
use ylmcl_contract::AcquisitionCategory as Cat;
pub(crate) fn label(cat: Cat) -> &'static str {
    match cat {
        Cat::Game => "原版游戏",
        Cat::Mod => "模组",
        Cat::Modpack => "整合包",
        Cat::ShaderPack => "光影包",
        Cat::ResourcePack => "材质包",
        Cat::DataPack => "数据包",
    }
}
impl Desktop {
    pub(crate) fn download_center(&self, width: f32, cx: &Context<Self>) -> Div {
        let active = if self.page == Page::Catalog {
            Cat::Game
        } else {
            self.resources
                .as_ref()
                .expect("resource route")
                .read(cx)
                .category
        };
        let t = cx.theme();
        let mut nav = div()
            .id("download-categories")
            .role(Role::Navigation)
            .aria_label("下载分类")
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(3.))
            .py(px(7.))
            .border_b_1()
            .border_color(t.border);
        for (cat, icon) in [
            (Cat::Game, self.grass.clone()),
            (Cat::Mod, self.resource_art[1].clone()),
            (Cat::Modpack, self.resource_art[0].clone()),
            (Cat::ShaderPack, self.resource_art[3].clone()),
            (Cat::ResourcePack, self.resource_art[2].clone()),
            (Cat::DataPack, self.resource_art[4].clone()),
        ] {
            let name = label(cat);
            nav = nav.child(
                Button::new(name)
                    .ghost()
                    .accessibility_label(name)
                    .flex_1()
                    .min_w_0()
                    .h(px(38.))
                    .px(px(4.))
                    .when(active == cat, |b| b.bg(t.accent))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(if width > 1000. { 8. } else { 4. }))
                            .child(img(icon).size(px(22.)).object_fit(ObjectFit::Contain))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .text_color(if cat == active {
                                        t.foreground
                                    } else {
                                        t.muted_foreground
                                    })
                                    .when(active == cat, |d| d.font_weight(FontWeight::SEMIBOLD))
                                    .child(name),
                            ),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if cat == Cat::Game {
                            s.open_catalog(w, cx)
                        } else {
                            s.browse_category(cat, w, cx)
                        }
                    })),
            );
        }
        nav = nav.child(
            Button::new("center-jobs")
                .ghost()
                .accessibility_label("分类：下载任务")
                .icon(Icon::from(assets::IconName::Download))
                .label("下载任务")
                .on_click(cx.listener(|s, _, w, cx| {
                    s.browse_focus = w.focused(cx);
                    s.open_transfers(None, cx)
                })),
        );
        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .border_b_1()
                    .border_color(t.border)
                    .pb(px(16.))
                    .child(
                        div()
                            .text_size(px(30.))
                            .font_weight(FontWeight::BOLD)
                            .child("下载中心"),
                    )
                    .child(
                        div()
                            .text_color(t.muted_foreground)
                            .text_size(px(14.))
                            .child("获取游戏版本，或为已有的游戏添加模组与资源。"),
                    ),
            )
            .child(nav)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .pt(px(8.))
                    .when(self.page == Page::Catalog, |d| {
                        d.child(self.catalog.as_ref().unwrap().clone())
                    })
                    .when(self.page == Page::Resources, |d| {
                        d.child(
                            div()
                                .id("resource-pane")
                                .size_full()
                                .child(self.resources.as_ref().unwrap().clone()),
                        )
                    }),
            )
    }
}
