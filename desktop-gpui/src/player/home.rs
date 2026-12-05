//! The landscape identifies a world. Keep its title and launch controls on a
//! reading surface, maintenance in the footer, and discovery below the shelf.
use crate::{
    Desktop, Page,
    player::{self, Row},
};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon,
        button::{Button, ButtonVariants},
        input::Input,
    },
    prelude::FluentBuilder as _,
    *,
};
fn quiet(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(13.))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}
fn glyph(name: IconName) -> Icon {
    Icon::from(name).size(px(16.))
}
fn action(id: &'static str, label: &'static str, icon: IconName) -> Button {
    Button::new(id)
        .outline()
        .icon(glyph(icon))
        .label(label)
        .h(px(36.))
        .px_3()
        .rounded(px(6.))
}
fn title(s: &str) -> Div {
    div()
        .text_size(px(30.))
        .line_height(px(38.))
        .font_weight(FontWeight::BOLD)
        .child(s.to_string())
}
impl Desktop {
    pub(crate) fn open_library(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.before_page(Page::Library, cx);
        self.leave_java(cx);
        self.leave_catalog(cx);
        self.leave_transfers(cx);
        self.page = Page::Library;
        self.library_search
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.refresh_player(None);
        self.read_pools(cx);
        cx.notify()
    }
    pub(crate) fn home_row(
        &self,
        row: &Row,
        selected: bool,
        library: bool,
        cx: &Context<Self>,
    ) -> Div {
        let item = &row.instance;
        let key = item.id.clone();
        let manage = key.clone();
        let select_home = key.clone();
        let theme = cx.theme();
        div()
            .flex()
            .items_center()
            .min_w_0()
            .pr(px(6.))
            .h(px(66.))
            .rounded(px(7.))
            .when(selected, |d| d.border_1())
            .border_color(if selected {
                theme.border
            } else {
                transparent_black()
            })
            .when(!selected, |d| {
                d.border_t_1().border_color(theme.border.opacity(0.57))
            })
            .when(selected, |d| d.bg(theme.accent))
            .hover(|d| d.bg(theme.button_hover))
            .child(
                Button::new(SharedString::from(format!("choose-{key}")))
                    .ghost()
                    .accessibility_label(item.name.clone())
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .p_0()
                    .disabled(self.player_busy || self.launching)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_3()
                            .pl(px(8.))
                            .child(
                                div()
                                    .size(px(44.))
                                    .flex_shrink_0()
                                    .rounded(px(5.))
                                    .bg(theme.button_hover)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        img(row.art.clone())
                                            .size(px(32.))
                                            .object_fit(ObjectFit::Contain),
                                    ),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .items_start()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(item.name.clone()),
                                    )
                                    .child(
                                        quiet(
                                            format!(
                                                "{} · {}",
                                                player::subtitle(item),
                                                player::state_label(item)
                                            ),
                                            cx,
                                        )
                                        .w_full()
                                        .truncate(),
                                    ),
                            )
                            .when(selected, |d| {
                                d.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .text_size(px(12.))
                                        .text_color(theme.primary)
                                        .flex_shrink_0()
                                        .child(glyph(IconName::Check))
                                        .child("当前"),
                                )
                            }),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if library {
                            s.manage(&key, false, w, cx);
                        } else if !selected {
                            s.refresh_player(Some(key.clone()));
                            cx.notify();
                        }
                    })),
            )
            .when(library && !selected, |d| {
                d.child(
                    Button::new(SharedString::from(format!("library-home-{select_home}")))
                        .ghost()
                        .label("设为首页并前往")
                        .accessibility_label(format!("将 {} 设为首页并前往", item.name))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.before_page(Page::Player, cx);
                            s.page = Page::Player;
                            s.refresh_player(Some(select_home.clone()));
                            cx.notify()
                        })),
                )
            })
            .child(
                Button::new(SharedString::from(format!("manage-{manage}")))
                    .ghost()
                    .accessibility_label(format!("管理 {}", item.name))
                    .icon(glyph(IconName::Settings2))
                    .size(px(30.))
                    .on_click(cx.listener(move |s, _, w, cx| s.manage(&manage, false, w, cx))),
            )
    }
    fn scene(&self, active: Option<&Row>, width: f32, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let rule = theme.border.opacity(0.8);
        let mut scene = div()
            .flex()
            .flex_col()
            .min_w_0()
            .rounded(px(12.))
            .border_1()
            .border_color(rule)
            .overflow_hidden()
            .bg(theme.secondary)
            .child(
                div()
                    .w_full()
                    .relative()
                    .overflow_hidden()
                    .flex_shrink_0()
                    .h(px((width * 0.17).clamp(140., 254.)))
                    .child(
                        img(self.landscape.clone())
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .rounded_t(px(11.)),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded_t(px(11.))
                            .bg(black().opacity(0.24)),
                    ),
            );
        if let Some(row) = active {
            let item = &row.instance;
            let id = item.id.clone();
            let installed = item.installed;
            let mut footer = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .min_h(px(46.))
                .px(px((width * 0.016).clamp(12., 23.)))
                .py(px(6.))
                .border_t_1()
                .border_color(rule)
                .bg(theme.sidebar);
            if let Some(note) = &item.play_note {
                let id = id.clone();
                let previous = note.clone();
                footer = footer.child(
                    Button::new("inline-note")
                        .ghost()
                        .accessibility_label("编辑游戏便签")
                        .min_w_0()
                        .max_w(relative(0.5))
                        .child(quiet(note.clone(), cx).truncate())
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.open_note(id.clone(), Some(previous.clone()), w, cx)
                        })),
                );
            }
            for (mods, button, label, icon) in [
                (false, "card-manage", "管理实例", IconName::Settings2),
                (true, "card-mods", "管理 Mod", IconName::Puzzle),
            ] {
                let id = id.clone();
                footer = footer.child(
                    Button::new(button)
                        .ghost()
                        .h(px(32.))
                        .icon(glyph(icon))
                        .label(label)
                        .on_click(cx.listener(move |s, _, w, cx| s.manage(&id, mods, w, cx))),
                );
            }
            let identity = self
                .shelf
                .as_ref()
                .map(|s| s.launch_identity_label())
                .unwrap_or_else(|| "正在确认启动身份…".into());
            let launch = div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(6.))
                .child(
                    Button::new("play")
                        .primary()
                        .accessibility_label(if installed {
                            "启动游戏"
                        } else {
                            "安装 / 校验实例"
                        })
                        .icon(glyph(if installed {
                            IconName::Play
                        } else {
                            IconName::Download
                        }))
                        .label(if installed {
                            "启动游戏"
                        } else {
                            "安装 / 校验实例"
                        })
                        .min_w(px(142.))
                        .h(px(40.))
                        .rounded(px(6.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(15.))
                        .disabled(self.launching || self.player_busy || self.starting_install)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if !installed {
                                s.install_existing(id.clone(), cx)
                            } else {
                                s.launch(
                                    id.clone(),
                                    cx.global::<crate::preferences::Preferences>().launch_window,
                                    w,
                                );
                                cx.notify()
                            }
                        })),
                )
                .child(quiet(identity, cx));
            scene = scene
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(22.))
                        .gap_y(px(14.))
                        .p(px((width * 0.02).clamp(18., 28.)))
                        .child(
                            div()
                                .min_w(px(185.))
                                .flex_1()
                                .flex()
                                .items_center()
                                .gap(px(14.))
                                .child(
                                    img(row.art.clone())
                                        .size(px(54.))
                                        .object_fit(ObjectFit::Contain)
                                        .flex_shrink_0(),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            quiet("当前实例", cx)
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::SEMIBOLD),
                                        )
                                        .child(
                                            div()
                                                .text_size(px((width * 0.0255).clamp(24., 36.)))
                                                .line_height(px((width * 0.03).clamp(29., 43.)))
                                                .font_weight(FontWeight::BOLD)
                                                .child(item.name.clone()),
                                        )
                                        .child(
                                            quiet(
                                                format!(
                                                    "{} · {}",
                                                    player::subtitle(item),
                                                    player::state_label(item)
                                                ),
                                                cx,
                                            )
                                            .mt(px(3.)),
                                        ),
                                ),
                        )
                        .child(launch),
                )
                .child(footer);
        } else if self.player_busy || !self.player_note.is_empty() {
            scene = scene.child(div().p_5().child(if self.player_busy {
                "正在读取实例…"
            } else {
                "未能读取实例"
            }));
        } else {
            let caption = div()
                .flex()
                .items_center()
                .gap(px(14.))
                .min_w(px(200.))
                .flex_1()
                .child(
                    img(self.grass.clone())
                        .size(px(54.))
                        .object_fit(ObjectFit::Contain)
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(title("从第一个世界开始"))
                        .child(quiet("选择 Minecraft 版本，或导入已有整合包。", cx)),
                );
            let actions = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    Button::new("first-download")
                        .primary()
                        .icon(glyph(IconName::Play))
                        .label("下载游戏")
                        .h(px(40.))
                        .min_w(px(142.))
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .on_click(cx.listener(|s, _, w, cx| s.open_catalog(w, cx))),
                )
                .child(
                    Button::new("first-import")
                        .outline()
                        .label("导入本地整合包")
                        .h(px(40.))
                        .on_click(cx.listener(|s, _, w, cx| s.import_pack(w, cx))),
                );
            scene = scene
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(22.))
                        .gap_y(px(14.))
                        .p(px((width * 0.02).clamp(18., 28.)))
                        .child(caption)
                        .child(actions),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .border_t_1()
                        .border_color(rule)
                        .px(px(12.))
                        .py(px(7.))
                        .child(
                            Button::new("first-library")
                                .ghost()
                                .accessibility_label("查看本机版本")
                                .label("查看本机版本")
                                .child(glyph(IconName::ChevronRight))
                                .on_click(cx.listener(|s, _, w, cx| s.open_library(w, cx))),
                        ),
                );
        }
        scene
    }
    pub(crate) fn player_panel(&self, width: f32, cx: &Context<Self>) -> Div {
        let shelf = self.shelf.as_ref();
        let active = shelf.and_then(|s| s.current());
        let t = cx.theme();
        let gap = (width * 0.024).clamp(18., 38.);
        let wide = width >= 1060.;
        let actions = div()
            .flex()
            .gap_2()
            .child(
                action("home-import", "导入整合包", IconName::PackagePlus)
                    .on_click(cx.listener(|s, _, w, cx| s.import_pack(w, cx))),
            )
            .child(
                action("home-download", "下载游戏", IconName::Plus)
                    .on_click(cx.listener(|s, _, w, cx| s.open_catalog(w, cx))),
            );
        let mut bands = div()
            .flex()
            .items_start()
            .gap(px(gap))
            .when(!wide, |d| d.flex_col())
            .child(
                self.scene(active, width, cx)
                    .when(wide, |d| d.flex_1())
                    .when(!wide, |d| d.w_full()),
            );
        if let (Some(s), Some(active)) = (shelf, active) {
            let filter = self.search.read(cx).value();
            let rows = s.visible(&filter, false);
            let mut list = div()
                .id("shortlist-scroll")
                .max_h(px(352.))
                .overflow_y_scroll()
                .flex()
                .flex_col();
            for row in rows.iter() {
                list =
                    list.child(self.home_row(row, row.instance.id == active.instance.id, false, cx))
            }
            if rows.is_empty() {
                list = list.child(
                    div().py_3().child(quiet("没有匹配的实例。", cx)).child(
                        Button::new("clear-shelf")
                            .ghost()
                            .label("清除搜索")
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.search.update(cx, |i, cx| i.set_value("", w, cx))
                            })),
                    ),
                );
            }
            bands = bands.child(
                div()
                    .when(wide, |d| {
                        d.w(px(((width
                            - if width >= 1100. { 192. } else { 176. }
                            - 79.
                            - gap)
                            / 2.65)
                            .max(276.)))
                    })
                    .when(!wide, |d| d.w_full())
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .h(px(40.))
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("我的实例"),
                            )
                            .child(quiet(s.rows.len().to_string(), cx))
                            .child(div().flex_1())
                            .child(
                                Button::new("home-library")
                                    .ghost()
                                    .label("打开实例库")
                                    .child(glyph(IconName::ChevronRight))
                                    .on_click(cx.listener(|s, _, w, cx| s.open_library(w, cx))),
                            ),
                    )
                    .child(
                        Input::new(&self.search)
                            .aria_label("查找实例")
                            .prefix(glyph(IconName::Search))
                            .h(px(36.)),
                    )
                    .child(list),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(gap))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_2()
                    .pb(px(16.))
                    .border_b_1()
                    .border_color(t.border.opacity(0.75))
                    .child(title("开始游戏"))
                    .when(active.is_some() || !self.player_note.is_empty(), |d| {
                        d.child(actions)
                    }),
            )
            .child(bands)
            .when(
                active.is_some_and(|r| self.last_launch.as_ref() == Some(&r.instance.id))
                    && !self.launch_message.is_empty(),
                |d| {
                    let id = self.last_launch.clone();
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(quiet(self.launch_message.clone(), cx))
                            .when(self.missing_java.is_some(), |d| {
                                d.child(
                                    Button::new("prepare-launch-java")
                                        .outline()
                                        .label("处理本次 Java 环境")
                                        .on_click(
                                            cx.listener(|s, _, w, cx| s.show_java_problem(w, cx)),
                                        ),
                                )
                            })
                            .child(
                                Button::new("home-to-session")
                                    .ghost()
                                    .label("查看运行与诊断")
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.open_diagnostics(id.clone(), w, cx)
                                    })),
                            ),
                    )
                },
            )
            .when(!self.player_note.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(quiet(self.player_note.clone(), cx))
                        .child(
                            Button::new("retry-shelf")
                                .ghost()
                                .label("重新读取实例")
                                .disabled(self.player_busy)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.refresh_player(None);
                                    cx.notify()
                                })),
                        ),
                )
            })
            .when(!self.player_busy || shelf.is_some(), |d| {
                d.child(self.resource_links(width, cx))
            })
    }
}
