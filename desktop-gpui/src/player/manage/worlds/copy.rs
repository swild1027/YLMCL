use super::*;
use gpui_kit::assets::IconName as Glyph;

pub(super) fn extra_label(name: &str) -> &str {
    match name {
        "options.txt" => "按键、画面与声音设置",
        "optionsof.txt" => "OptiFine 设置",
        "optionsshaders.txt" => "光影设置",
        "hotbar.nbt" => "已保存的快捷栏",
        "servers.dat" => "多人服务器列表",
        "journeymap" => "JourneyMap 地图和路标",
        "XaeroWorldMap" => "Xaero 世界地图",
        "XaeroMinimap" => "Xaero 小地图和路标",
        "xaero" => "Xaero 地图数据",
        "voxelmap" => "VoxelMap 地图和路标",
        "ftbchunks" => "FTB 区块数据",
        "patchouli_data.json" => "帕秋莉手册进度",
        _ => name,
    }
}
impl Panel {
    pub(super) fn copy_form(
        &self,
        mut d: Div,
        list: &List,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let env = self.screen == Screen::Environment;
        let busy = self.busy.is_some();
        if !env {
            d = d.child(self.back("复制存档", cx))
        }
        if list.shared {
            return d.child(ui::message(
                "多个版本共用游戏目录，无法按单个版本复制。请先确认版本隔离设置。",
                false,
                cx,
            ));
        }
        if !env && self.current().is_none_or(|world| world.level.is_err()) {
            return if busy {
                d
            } else {
                d.child(ui::message(
                    "当前世界已找不到或无法读取，请返回存档重新选择。",
                    true,
                    cx,
                ))
            };
        }
        let playable = env || self.playable;
        let target = list.targets.iter().find(|g| g.id == self.target);
        let available = target.is_some_and(|g| !playable || g.installed);
        if !env {
            let world = self.current().unwrap();
            d = d.child(
                ui::row()
                    .min_w_0()
                    .w_full()
                    .child(
                        ui::tab(
                            "copy-into-game",
                            "只复制存档",
                            Glyph::FolderInput,
                            !playable,
                            cx,
                        )
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| s.change_copy_mode(false, cx))),
                    )
                    .child(
                        ui::tab(
                            "copy-as-game",
                            "连同游戏一起复制",
                            Glyph::PackagePlus,
                            playable,
                            cx,
                        )
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| s.change_copy_mode(true, cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        ui::note(format!("{} · {}", world_title(world), world.folder), cx)
                            .min_w_0()
                            .truncate(),
                    ),
            );
        }
        let help = if env {
            format!(
                "创建一份新的游戏，原游戏保留。只复制环境和勾选的个人资料，不带任何世界。资料来自「{}」。",
                self.game.name
            )
        } else if playable {
            "在游戏库里新建一份游戏，里面只有选中的世界。适合试用另一套模组或游戏版本。".to_owned()
        } else {
            "在所选游戏的「单人游戏」里新增一份存档。原世界保留，游戏里的世界名称不变。".to_owned()
        };
        picker::sync(
            &self.targets,
            list.targets
                .iter()
                .map(|i| {
                    Choice::new(
                        &i.id,
                        format!(
                            "{}{}",
                            list.label(i),
                            if i.id == self.id { "（当前）" } else { "" }
                        ),
                        format!("{} · {}", describe(i), crate::java::path_text(&i.game_dir)),
                    )
                })
                .collect(),
            Some(&self.target),
            w,
            cx,
        );
        let target_label = if playable {
            "复制哪份游戏的环境"
        } else {
            "复制到哪份游戏"
        };
        let (field, field_id, name_label) = if playable {
            (&self.game_name, "game-copy-name", "新游戏名称")
        } else {
            (&self.folder_name, "world-copy-name", "新存档文件夹名")
        };
        let mut panel = ui::panel(cx).gap_3().p_4().child(ui::note(help, cx)).child(
            ui::row()
                .gap_4()
                .child(
                    ui::column()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(target_label)
                        .child(
                            div().h(px(33.)).w_full().child(
                                Field::new(&self.targets)
                                    .accessibility_label(target_label)
                                    .search_placeholder("搜索游戏名称或版本")
                                    .disabled(busy),
                            ),
                        ),
                )
                .child(
                    ui::column()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(name_label)
                        .child(
                            Input::new(field)
                                .id(field_id)
                                .aria_label(name_label)
                                .disabled(busy),
                        ),
                ),
        );
        if !list.extras.is_empty() && (playable || self.target != self.id) && target.is_some() {
            let mark = if self.show_extras {
                Glyph::ChevronDown
            } else {
                Glyph::ChevronRight
            };
            let n = self.extras.len();
            panel = panel.child(
                ui::row()
                    .child(
                        Button::new("world-extras")
                            .outline()
                            .icon(ui::icon(mark))
                            .label(if n == 0 {
                                "同时复制个人资料".into()
                            } else {
                                format!("同时复制个人资料 · 已选 {n} 项")
                            })
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.show_extras = !s.show_extras;
                                cx.notify()
                            })),
                    )
                    .child(ui::note("可选", cx)),
            );
            if self.show_extras {
                let mut extras = row().gap_3();
                for (idx, name) in list.extras.iter().enumerate() {
                    let n = name.clone();
                    extras = extras.child(
                        Checkbox::new(("world-extra", idx))
                            .label(extra_label(name).to_owned())
                            .tooltip(format!("复制整个文件或目录 · {name}"))
                            .disabled(busy)
                            .checked(self.extras.contains(name))
                            .on_click(cx.listener(move |s, on, _, cx| {
                                if s.busy.is_some() || s.review.is_some() {
                                    return;
                                }
                                if *on {
                                    s.extras.insert(n.clone());
                                } else {
                                    s.extras.remove(&n);
                                }
                                s.clear(cx)
                            })),
                    );
                }
                panel=panel.child(ui::note(format!("这些资料来自「{}」，可能包含其他世界的数据。目标位置有重名资料时会停止。",self.game.name),cx)).child(extras);
            }
        }
        let hint = match target {
            None => "原先选择的游戏已找不到，请重新选择。".into(),
            Some(_) if !available => "请先安装这份游戏，或选择另一份已安装的游戏。".into(),
            Some(t) => describe(t),
        };
        let (id, mode) = if playable {
            ("preview-playable", Preview::Playable)
        } else {
            ("preview-world-only", Preview::Copy)
        };
        d.child(
            panel.child(
                ui::row()
                    .gap_3()
                    .child(ui::note(hint, cx).flex_1().truncate())
                    .child(
                        Button::new(id)
                            .primary()
                            .label("预览复制内容")
                            .icon(ui::icon(Glyph::ArrowRight))
                            .disabled(busy || !available)
                            .on_click(cx.listener(move |s, _, _, cx| s.preview(mode, cx))),
                    ),
            ),
        )
    }
}
