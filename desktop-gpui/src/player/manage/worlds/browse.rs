//! The save list is a destination. Forms only appear after a player asks
//! for an import or a copy. Reading the thumbnail is limited to the selection.
use super::*;
use crate::player::history::{self, Intent, WorldContext};
use gpui_kit::assets::IconName as Glyph;
use std::ops::Range;

fn tile(
    id: &'static str,
    glyph: Glyph,
    heading: &'static str,
    detail: &'static str,
    height: f32,
    cx: &App,
) -> Button {
    let t = cx.theme();
    Button::new(id)
        .outline()
        .h(px(height))
        .rounded(px(12.))
        .px_3()
        .min_w_0()
        .flex_1()
        .bg(t.secondary)
        .border_color(t.border.opacity(0.65))
        .justify_start()
        .accessibility_label(format!("{heading}，{detail}"))
        .child(
            ui::row()
                .w_full()
                .gap_3()
                .child(
                    div()
                        .size(px(35.))
                        .rounded(px(10.))
                        .bg(t.primary.opacity(0.10))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(Icon::from(glyph).size(px(19.)).text_color(t.primary)),
                )
                .child(
                    ui::column()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .w_full()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(heading),
                        )
                        .child(ui::note(detail, cx).w_full().truncate()),
                )
                .child(ui::icon(Glyph::ChevronRight).text_color(t.muted_foreground)),
        )
}

impl Panel {
    fn history(&self, intent: Intent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = &self.list else { return };
        if self.busy.is_some() || self.review.is_some() {
            return;
        }
        let world = self
            .visible_world()
            .filter(|v| !list.shared && v.level.is_ok());
        if intent == Intent::Backup && world.is_none() {
            return;
        }
        let context = WorldContext {
            game: self.game.clone(),
            shared: list.shared,
            source: world.cloned(),
            icon: world.and_then(|v| self.icon_for(&v.folder).cloned()),
            landmark: self.landmark(),
            intent,
        };
        history::open(
            self.service.clone(),
            self.files.clone(),
            self.owner.clone(),
            Some(context),
            w,
            cx,
        );
    }
    fn refresh(&self, cx: &Context<Self>) -> Button {
        Button::new("refresh-worlds")
            .ghost()
            .icon(ui::icon(Glyph::RefreshCw))
            .accessibility_label("刷新存档列表")
            .tooltip("刷新存档列表")
            .disabled(self.busy.is_some())
            .on_click(cx.listener(|s, _, _, cx| {
                s.clear(cx);
                s.load(cx)
            }))
    }
    fn header(&self, list: &List, cx: &Context<Self>) -> Div {
        let busy = self.busy.is_some();
        let t = cx.theme();
        let empty = list.worlds.is_empty();
        ui::row()
            .flex_wrap()
            .gap_2()
            .child(ui::section(if list.shared {
                "共用存档"
            } else {
                "单人存档"
            }))
            .when(!empty, |d| {
                d.child(ui::tag(list.worlds.len().to_string(), t.muted_foreground))
            })
            .child(ui::explain(
                "world-history-guide",
                "单人存档",
                "这里列出这份游戏里的本地世界。退出游戏后可以备份、复制或导出。",
                "服务器里的世界由服主保存。如果你在其他版本玩过，请从游戏库打开那份游戏的存档。",
                cx,
            ))
            .child(div().flex_1())
            .when(!empty || list.shared, |d| {
                d.when(!list.shared, |d| {
                    d.child(
                        Button::new("world-import")
                            .outline()
                            .icon(ui::icon(Glyph::FolderInput))
                            .label("导入存档")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.show(Screen::Import, cx))),
                    )
                })
                .child(
                    Button::new("open-world-history")
                        .outline()
                        .icon(ui::icon(Glyph::ArchiveRestore))
                        .disabled(busy)
                        .label(if list.shared {
                            "查看备份"
                        } else {
                            "从备份恢复"
                        })
                        .tooltip("选择之前保存的进度，恢复到新位置，不覆盖原存档")
                        .on_click(cx.listener(|s, _, w, cx| s.history(Intent::Recover, w, cx))),
                )
            })
            .child(self.refresh(cx))
    }
    fn empty(&self, compact: bool, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let enabled = self.busy.is_none();
        let can_launch = enabled
            && self
                .owner
                .upgrade()
                .is_some_and(|owner| owner.read(cx).can_launch_managed(&self.id));
        let caption = if self.game.installed {
            "在「单人游戏」里创建世界，保存并退出游戏后，就能在这里备份进度。"
        } else {
            "安装并启动这份游戏后，在「单人游戏」里创建世界。已有存档也可以直接导入。"
        };
        let mut intro = ui::column()
            .flex_1()
            .min_w_0()
            .gap_2()
            .pr(relative(0.23))
            .child(
                div()
                    .text_size(px(if compact { 21. } else { 25. }))
                    .font_weight(FontWeight::BOLD)
                    .child("还没有单人存档"),
            )
            .child(ui::note(caption, cx));
        if self.game.installed {
            let start = Button::new("world-start-game")
                .primary()
                .label("启动游戏")
                .icon(ui::icon(Glyph::Play))
                .h(px(36.))
                .disabled(!can_launch)
                .tooltip(format!("启动「{}」，进入游戏后再创建世界", self.game.name))
                .on_click(cx.listener(|s, _, w, cx| {
                    launch_viewed_game(s.owner.clone(), s.id.clone(), w, cx)
                }));
            intro = intro.child(ui::row().pt_1().child(start));
        }
        let panel = div()
            .relative()
            .overflow_hidden()
            .w_full()
            .flex()
            .items_center()
            .gap(px(if compact { 23. } else { 34. }))
            .p(px(if compact { 21. } else { 32. }))
            .rounded(px(16.))
            .border_1()
            .border_color(t.border.opacity(0.65))
            .bg(linear_gradient(
                105.,
                linear_color_stop(t.secondary.blend(t.primary.opacity(0.095)), 0.),
                linear_color_stop(t.secondary, 0.62),
            ))
            .child(super::scenery::ridge(cx))
            .child(
                img(crate::art::island(0))
                    .size(px(if compact { 98. } else { 136. }))
                    .object_fit(ObjectFit::Contain)
                    .flex_shrink_0(),
            )
            .child(intro);
        let height = if compact { 69. } else { 86. };
        let import = tile(
            "world-import",
            Glyph::FolderInput,
            "导入已有存档",
            "从文件夹或 ZIP 带来一张地图",
            height,
            cx,
        )
        .disabled(!enabled)
        .on_click(cx.listener(|s, _, _, cx| s.show(Screen::Import, cx)));
        let recover = tile(
            "open-world-history",
            Glyph::ArchiveRestore,
            "从备份恢复",
            "从备份库或其他工具找回进度",
            height,
            cx,
        )
        .disabled(!enabled)
        .on_click(cx.listener(|s, _, w, cx| s.history(Intent::Recover, w, cx)));
        ui::column()
            .gap_3()
            .child(panel)
            .child(ui::row().gap_3().child(import).child(recover))
    }
    fn import_choices(&self, cx: &Context<Self>) -> Div {
        let busy = self.busy.is_some();
        ui::column()
            .child(self.back("导入存档", cx))
            .child(ui::note(
                format!(
                    "导入到「{}」，只会添加新存档。也可以直接把存档拖到这里。",
                    self.game.name
                ),
                cx,
            ))
            .child(
                ui::row()
                    .gap_3()
                    .child(
                        tile(
                            "import-world-folder",
                            Glyph::FolderOpen,
                            "选择世界文件夹",
                            "打开后能看到 level.dat 的那一层",
                            84.,
                            cx,
                        )
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| s.import(true, cx))),
                    )
                    .child(
                        tile(
                            "import-world-zip",
                            Glyph::Archive,
                            "选择 ZIP 压缩包",
                            "只装有一个世界，无需提前解压",
                            84.,
                            cx,
                        )
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| s.import(false, cx))),
                    ),
            )
            .child(
                ui::row()
                    .flex_wrap()
                    .child(ui::note("想找回早些时候的进度？", cx))
                    .child(
                        Button::new("restore-from-import")
                            .outline()
                            .label("查看备份")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, w, cx| s.history(Intent::Recover, w, cx))),
                    ),
            )
    }
    pub(super) fn back(&self, title: &'static str, cx: &Context<Self>) -> Div {
        ui::row()
            .child(
                Button::new("back-to-worlds")
                    .outline()
                    .label("返回存档")
                    .icon(ui::icon(Glyph::ArrowLeft))
                    .disabled(self.busy.is_some())
                    .on_click(cx.listener(|s, _, _, cx| s.show(Screen::Browse, cx))),
            )
            .child(ui::section(title))
    }
    fn world_row(&self, world: &World, landmark: usize, compact: bool, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let selected = self.folder.as_ref() == Some(&world.folder);
        let folder = world.folder.clone();
        let title = world_title(world);
        let id = format!("world-row:{folder}");
        let sub = if world.level.is_err() {
            "无法读取存档信息".to_owned()
        } else if title != folder {
            format!("文件夹 · {folder}")
        } else {
            info(world)
        };
        let picture = if world.level.is_err() {
            ui::icon(Glyph::TriangleAlert)
                .text_color(t.danger)
                .into_any_element()
        } else if let Some(art) = self.icon_for(&folder) {
            img(art.clone())
                .size(px(if compact { 32. } else { 38. }))
                .rounded(px(6.))
                .object_fit(ObjectFit::Contain)
                .into_any_element()
        } else {
            img(crate::art::island(landmark))
                .size(px(if compact { 34. } else { 42. }))
                .object_fit(ObjectFit::Contain)
                .opacity(if selected { 1. } else { 0.86 })
                .into_any_element()
        };
        let ink = if selected {
            t.primary
        } else {
            t.muted_foreground
        };
        div()
            .w_full()
            .h(px(if compact { 60. } else { 71. }))
            .py(px(3.))
            .px_1()
            .child(
                Button::new(SharedString::from(id))
                    .ghost()
                    .toggled(selected)
                    .accessibility_label(format!("{title} · {folder}"))
                    .disabled(self.busy.is_some())
                    .p_0()
                    .rounded(px(9.))
                    .w_full()
                    .h_full()
                    .justify_start()
                    .when(selected, |b| b.bg(t.accent))
                    .tooltip(format!("{title}\n{}", world_details(world)))
                    .child(
                        ui::row()
                            .gap_3()
                            .px_3()
                            .w_full()
                            .child(
                                div()
                                    .w(px(if compact { 34. } else { 42. }))
                                    .flex_shrink_0()
                                    .flex()
                                    .justify_center()
                                    .child(picture),
                            )
                            .child(
                                ui::column()
                                    .min_w_0()
                                    .flex_1()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title),
                                    )
                                    .child(ui::note(sub, cx).w_full().truncate()),
                            )
                            .child(
                                ui::icon(if selected {
                                    Glyph::Check
                                } else {
                                    Glyph::ChevronRight
                                })
                                .text_color(ink),
                            ),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.select(folder.clone(), w, cx))),
            )
    }
    fn index(&self, list: &List, compact: bool, w: &Window, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let search = list.worlds.len() > 5 || !self.query.read(cx).value().is_empty();
        let stride = if compact { 60. } else { 71. };
        let max_rows = ((f32::from(w.viewport_size().height) - if compact { 335. } else { 395. })
            / stride)
            .floor()
            .clamp(3., 8.) as usize;
        let n = self.matching.len();
        let mut side = ui::column()
            .min_w_0()
            .w(relative(0.35))
            .flex_shrink_0()
            .gap_2()
            .rounded(px(13.))
            .p_2()
            .bg(t.secondary.opacity(0.58))
            .border_1()
            .border_color(t.border.opacity(0.55));
        if search {
            side = side.child(
                Input::new(&self.query)
                    .id("filter-worlds")
                    .aria_label("查找世界或文件夹")
                    .prefix(ui::icon(Glyph::Search))
                    .disabled(self.busy.is_some()),
            );
        }
        if n == 0 {
            return side.child(ui::note("没有匹配的世界", cx).p_2()).child(
                Button::new("clear-world-filter")
                    .outline()
                    .label("清空搜索")
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.query.update(cx, |q, cx| q.set_value("", w, cx));
                        cx.notify()
                    })),
            );
        }
        let list = uniform_list(
            "save-index",
            n,
            cx.processor(move |s, range: Range<usize>, _, cx| {
                range
                    .filter_map(|i| {
                        let index = *s.matching.get(i)?;
                        let list = s.list.as_ref()?;
                        Some(s.world_row(
                            list.worlds.get(index)?,
                            *list.landmarks.get(index)?,
                            compact,
                            cx,
                        ))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .w_full()
        .h(px(stride * n.min(max_rows) as f32));
        side.child(list).when(n > max_rows, |d| {
            d.child(ui::note(format!("共 {n} 个存档 · 滚动查看更多"), cx).px_2())
        })
    }
    fn details(&self, list: &List, compact: bool, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let card = ui::panel(cx)
            .bg(linear_gradient(
                155.,
                linear_color_stop(t.secondary.blend(t.primary.opacity(0.055)), 0.),
                linear_color_stop(t.secondary, 0.59),
            ))
            .flex_1()
            .min_w_0()
            .gap_3()
            .p(px(if compact { 14. } else { 21. }));
        let Some(world) = self.current() else {
            return card
                .child(ui::section(if self.folder.is_some() {
                    "原先选择的存档已找不到"
                } else {
                    "选择一个存档"
                }))
                .child(ui::note(
                    "请从左侧选择世界，也可以从备份恢复一份新存档。",
                    cx,
                ));
        };
        if !self.query.read(cx).value().is_empty() && self.visible_world().is_none() {
            return card.child(ui::note("从左侧选择要查看的存档。", cx));
        }
        let busy = self.busy.is_some();
        let edge = if compact { 58. } else { 76. };
        let icon = if let Some(icon) = self.selected_icon() {
            div()
                .id("selected-world-icon")
                .test_support()
                .role(Role::Group)
                .aria_label("当前存档图标")
                .child(
                    img(icon.clone())
                        .size(px(edge))
                        .rounded(px(10.))
                        .object_fit(ObjectFit::Contain),
                )
        } else {
            div().id("selected-world-art").test_support().child(
                img(crate::art::island(self.landmark()))
                    .size(px(edge))
                    .object_fit(ObjectFit::Contain),
            )
        };
        let path = world.path.join("level.dat");
        let name = world_title(world);
        let details = world_details(world);
        let location = format!("文件夹 · {}", world.folder);
        let summary = ui::row()
            .gap_3()
            .w_full()
            .child(icon.flex_shrink_0())
            .child(
                ui::column()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .id("world-selected")
                            .test_support()
                            .role(Role::Status)
                            .aria_label(format!("{name} · {}", world.folder))
                            .text_size(px(if compact { 20. } else { 23. }))
                            .font_weight(FontWeight::BOLD)
                            .w_full()
                            .truncate()
                            .child(name),
                    )
                    .child(ui::note(info(world), cx))
                    .child(ui::note(location, cx).truncate().w_full()),
            )
            .child(
                Button::new("world-folder")
                    .outline()
                    .icon(ui::icon(Glyph::FolderOpen))
                    .accessibility_label("打开世界目录")
                    .tooltip(format!("在文件夹中查看\n{details}"))
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            );
        let mut card = card.child(summary);
        if list.shared {
            return card;
        }
        let ok = world.level.is_ok();
        if ok {
            card = card.child(
                ui::row()
                    .flex_wrap()
                    .gap_3()
                    .child(
                        Button::new("backup-world")
                            .primary()
                            .h(px(37.))
                            .icon(ui::icon(Glyph::Archive))
                            .label("备份当前进度")
                            .disabled(busy)
                            .tooltip("退出游戏后，把这个世界保存到加密备份库。之后可以按日期恢复。")
                            .on_click(cx.listener(|s, _, w, cx| s.history(Intent::Backup, w, cx))),
                    )
                    .child(ui::note("升级版本或换模组前，先留一份。", cx)),
            );
        }
        let more = |id: &'static str, icon: Glyph, title: &'static str, details: &'static str| {
            Button::new(id)
                .ghost()
                .w_full()
                .h(px(if compact { 48. } else { 57. }))
                .justify_start()
                .px_2()
                .accessibility_label(title)
                .tooltip(details)
                .disabled(busy)
                .child(
                    ui::row()
                        .w_full()
                        .gap_3()
                        .child(ui::icon(icon).text_color(t.muted_foreground))
                        .child(
                            ui::column()
                                .flex_1()
                                .min_w_0()
                                .gap_0()
                                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                                .child(ui::note(details, cx).w_full().truncate()),
                        )
                        .child(ui::icon(Glyph::ChevronRight).text_color(t.muted_foreground)),
                )
        };
        card.child(div().w_full().h(px(1.)).bg(t.border.opacity(0.65)))
            .child(
                ui::column()
                    .gap_1()
                    .when(ok, |d| {
                        d.child(
                            more(
                                "copy-world",
                                Glyph::Layers,
                                "复制存档",
                                "多留一份试玩，或带到另一份游戏里",
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.show(Screen::Copy, cx))),
                        )
                    })
                    .child(
                        more(
                            "export-world",
                            Glyph::Package,
                            "导出为 ZIP",
                            "带到另一台电脑，包含这个世界的玩家数据",
                        )
                        .on_click(cx.listener(|s, _, _, cx| s.preview(Preview::Export, cx))),
                    ),
            )
    }
    fn browse(&self, d: Div, list: &List, w: &Window, cx: &Context<Self>) -> Div {
        let compact = w.viewport_size().height < px(730.);
        let mut d = d.child(self.header(list, cx));
        if list.shared {
            d=d.child(ui::message("多个版本共用这个存档目录。这里可以查看和定位世界。要备份，请先退出所有使用它的游戏，再把整个世界文件夹复制到其他位置。",false,cx));
        }
        if list.worlds.is_empty() {
            return if list.shared {
                d.child(ui::note("共用目录里还没有单人存档。", cx))
            } else {
                d.child(self.empty(compact, cx))
            };
        }
        d.child(
            div()
                .flex()
                .items_start()
                .w_full()
                .gap_4()
                .child(self.index(list, compact, w, cx))
                .child(self.details(list, compact, cx)),
        )
    }
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut d = ui::column().w_full().gap_3().max_w(px(1280.));
        if let Some(msg) = self.busy {
            d = d.child(ui::note(msg, cx).id("world-busy").role(Role::Status));
        }
        if let Some(e) = &self.error {
            d = d.child(
                ui::message(e.clone(), true, cx)
                    .id("world-error")
                    .role(Role::Alert),
            );
        }
        d = self.receipt(d, cx);
        let Some(list) = &self.list else {
            if self.busy.is_none() {
                d = d.child(
                    ui::row()
                        .child(self.refresh(cx))
                        .child(ui::note("重新读取存档", cx)),
                )
            }
            return d;
        };
        if let Some(plan) = &self.review {
            return self.review_card(d, list, plan, cx);
        }
        match self.screen {
            Screen::Browse => self.browse(d, list, w, cx),
            Screen::Import => d.child(self.import_choices(cx)),
            Screen::Environment if self.result.is_some() => d,
            Screen::Copy | Screen::Environment => self.copy_form(d, list, w, cx),
        }
    }
}
