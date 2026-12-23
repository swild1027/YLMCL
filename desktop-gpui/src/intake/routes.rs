use super::{choices::Choice, *};
use crate::settings::SceneLead;

fn caption(paths: &[PathBuf]) -> String {
    if paths.len() == 1 {
        filename(&paths[0])
    } else {
        format!("{} 等 {} 项", filename(&paths[0]), paths.len())
    }
}

impl Desktop {
    pub(super) fn route_files(
        &mut self,
        kind: Kind,
        paths: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = paths[0].clone();
        let name = caption(&paths);
        if matches!(
            kind,
            Kind::Material | Kind::Archive | Kind::History | Kind::Addons
        ) && self.page == Page::Operator
            && let Some(op) = &self.operator
            && op.update(cx, |s, cx| s.receive_material(&path, w, cx))
        {
            return;
        }
        match kind {
            Kind::Preferences | Kind::Media => {
                self.enter_player(w, cx);
                self.show_preferences(w, cx);
                if let Some(settings) = &self.settings_page {
                    settings.update(cx, |s, cx| {
                        s.dropped_backup(path, kind == Kind::Media, w, cx)
                    })
                }
            }
            Kind::Layout => self.choose_drop(
                "应用本地主页布局",
                name,
                "确认后会替换当前布局。游戏、账号与存档不受影响。",
                vec![Choice::new(
                    "drop-layout",
                    "应用此布局",
                    "读取本地文件，沿用本机外观设置",
                    move |s, w, cx| {
                        s.scene_settings(SceneLead::Layout, w, cx);
                        s.home_layout
                            .update(cx, |p, cx| p.choose_file(Some(path.clone()), cx));
                    },
                )],
                w,
                cx,
            ),
            Kind::Image | Kind::Skin => self.image_choices(kind, paths, w, cx),
            Kind::Music => self.choose_drop(
                "添加背景音乐",
                name,
                "导入本机音乐库，保留原文件。",
                vec![Choice::new(
                    "drop-music",
                    "添加到音乐库",
                    "使用当前播放偏好",
                    move |s, w, cx| {
                        s.scene_settings(SceneLead::Music, w, cx);
                        if !s.music.update(cx, |m, cx| m.receive(paths.clone(), cx)) {
                            w.push_notification("音乐库正在读取或保存，请稍后再拖入。", cx)
                        }
                    },
                )],
                w,
                cx,
            ),
            Kind::GameData => self.review_migration(path, w, cx),
            Kind::History | Kind::Repository => self.external_file(path, kind, w, cx),
            Kind::Material => w.push_notification(
                "请在服主端选中备份，展开「管理外部材料」后拖入这份文件。",
                cx,
            ),
            Kind::Archive | Kind::Folder | Kind::Git => self.unspecified(kind, path, w, cx),
            Kind::Plugin => self.plugin(path, w, cx),
            Kind::Mod if self.page == Page::Operator => {
                let mut choices = vec![];
                if let Some((id, title)) = self
                    .operator
                    .as_ref()
                    .and_then(|s| s.read(cx).local_destination())
                {
                    let jar = path.clone();
                    choices.push(Choice::new(
                        "drop-current-server",
                        title,
                        "加入本机服务器的维护草稿，先核对文件",
                        move |s, _, cx| {
                            if let Some(op) = &s.operator {
                                op.update(cx, |op, cx| {
                                    op.receive_extension(id.clone(), jar.clone(), cx)
                                })
                            }
                        },
                    ));
                } else {
                    let jar = path.clone();
                    choices.push(Choice::new(
                        "drop-pick-server",
                        "选择本机服务器",
                        "只加入草稿，不会立即加载",
                        move |s, w, cx| s.plugin(jar.clone(), w, cx),
                    ));
                }
                choices.push(Choice::new(
                    "drop-choose-player",
                    "添加到玩家游戏",
                    "选择接收模组的游戏",
                    move |s, w, cx| s.choose_game(Kind::Mod, path.clone(), w, cx),
                ));
                self.choose_drop(
                    "这个 JAR 用在哪里？",
                    name,
                    "请核对目标和文件来源，再决定是否添加。",
                    choices,
                    w,
                    cx,
                );
            }
            Kind::Mod
            | Kind::World
            | Kind::Shaders
            | Kind::ResourcePack
            | Kind::Addons
            | Kind::Selection
            | Kind::Checklist => self.choose_game(kind, path, w, cx),
            Kind::Server | Kind::Game | Kind::Instance | Kind::Suite | Kind::Pack(_) => {
                unreachable!("directly routed by the shell")
            }
        }
    }
    fn scene_settings(&mut self, lead: SceneLead, w: &mut Window, cx: &mut Context<Self>) {
        self.enter_player(w, cx);
        self.show_preferences(w, cx);
        if let Some(settings) = &self.settings_page {
            settings.update(cx, |s, cx| s.focus_scene(lead, w, cx))
        }
    }
    fn image_choices(
        &self,
        kind: Kind,
        paths: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut choices = vec![];
        let source = caption(&paths);
        let picture = paths[0].clone();
        if kind == Kind::Skin && paths.len() == 1 {
            let file = picture.clone();
            choices.push(Choice::new(
                "drop-save-skin",
                "收藏到衣柜",
                "先试穿，再选择模型和名称。不会直接换装。",
                move |s, w, cx| {
                    s.enter_player(w, cx);
                    s.open_wardrobe(true, w, cx);
                    s.portrait
                        .update(cx, |p, cx| p.import_to_collection(file.clone(), cx))
                },
            ));
        }
        if kind == Kind::Skin
            && let Some((identity, offline)) = self.portrait.read(cx).drop_identity()
        {
            for preview in [false, true] {
                if !offline && !preview {
                    continue;
                }
                let id = identity.clone();
                let photo = picture.clone();
                let (key, label, note) = if preview {
                    (
                        "drop-preview-skin",
                        "只替换启动器人物预览",
                        "保留游戏内皮肤，不上传图片",
                    )
                } else {
                    (
                        "drop-skin",
                        "设为当前离线身份的皮肤",
                        "仅在本机保存，原图不动",
                    )
                };
                choices.push(Choice::new(key, label, note, move |s, w, cx| {
                    s.enter_player(w, cx);
                    s.open_wardrobe(true, w, cx);
                    s.portrait
                        .update(cx, |p, cx| p.receive_skin(&id, photo.clone(), preview, cx));
                }));
            }
        }
        if paths.len() == 1 {
            let photo = picture.clone();
            choices.push(Choice::new(
                "drop-picture",
                "预览首页背景",
                "先调整取景，确认后再应用",
                move |s, w, cx| {
                    s.scene_settings(SceneLead::Artwork, w, cx);
                    s.home_scene.update(cx, |p, cx| {
                        p.receive(vec![photo.clone()], false, true, w, cx)
                    });
                },
            ));
            choices.push(Choice::new(
                "drop-cover",
                "用作游戏封面",
                "下一步选择要更换封面的游戏",
                move |s, w, cx| {
                    s.choose_game(Kind::Image, picture.clone(), w, cx);
                },
            ));
        }
        choices.push(Choice::new(
            "drop-collection",
            "存入图片库",
            "保留当前首页背景",
            move |s, w, cx| {
                s.scene_settings(SceneLead::Artwork, w, cx);
                s.home_scene
                    .update(cx, |p, cx| p.receive(paths.clone(), false, false, w, cx));
            },
        ));
        self.choose_drop(
            if kind == Kind::Skin {
                "识别到皮肤尺寸的 PNG"
            } else {
                "导入图片"
            },
            source,
            "选择这次的用途，原图继续保留。",
            choices,
            w,
            cx,
        );
    }
    fn external_file(&mut self, path: PathBuf, kind: Kind, w: &mut Window, cx: &mut Context<Self>) {
        self.enter_player(w, cx);
        crate::player::history::dropped(
            self.service.clone(),
            self.files.clone(),
            cx.weak_entity(),
            path,
            kind,
            w,
            cx,
        )
    }
    fn unspecified(&self, kind: Kind, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        let folder = matches!(kind, Kind::Folder | Kind::Git);
        let source = filename(&path);
        let mut choices = vec![];
        if folder {
            let p = path.clone();
            choices.push(Choice::new(
                "drop-search",
                "查找这里的游戏",
                "检查此目录和子目录，不自动接入",
                move |s, w, cx| s.find_dropped_game(p.clone(), false, w, cx),
            ));
            let p = path.clone();
            choices.push(Choice::new(
                "drop-server-folder",
                "检查本机服务端",
                "核对世界、启动文件和接入方式",
                move |s, w, cx| s.server_folder(p.clone(), w, cx),
            ));
            let p = path.clone();
            choices.push(Choice::new(
                "drop-gallery",
                "将图片加入图库",
                "只读取支持的图片，保留原文件",
                move |s, w, cx| {
                    s.scene_settings(SceneLead::Artwork, w, cx);
                    s.home_scene
                        .update(cx, |h, cx| h.receive(vec![p.clone()], true, false, w, cx));
                },
            ));
        }
        if kind == Kind::Git {
            let p = path.clone();
            choices.push(Choice::new(
                "drop-git",
                "检查 Git / FastBack 历史",
                "只查看本机已提交的记录",
                move |s, w, cx| s.external_file(p.clone(), Kind::Git, w, cx),
            ));
        }
        let p = path.clone();
        choices.push(Choice::new(
            "drop-archive",
            "作为外部备份查看",
            "只核对来源，收录与恢复需单独确认",
            move |s, w, cx| {
                s.external_file(
                    p.clone(),
                    if folder { Kind::Folder } else { Kind::Archive },
                    w,
                    cx,
                )
            },
        ));
        choices.push(Choice::new(
            "drop-addons",
            "添加到游戏",
            "按附加内容预览，先核对目标和文件冲突",
            move |s, w, cx| {
                s.choose_game(
                    if folder { Kind::Folder } else { kind },
                    path.clone(),
                    w,
                    cx,
                )
            },
        ));
        self.choose_drop(
            if folder {
                "如何使用这个文件夹？"
            } else {
                "如何使用这个 ZIP？"
            },
            source,
            if folder {
                "这里可能包含多种资料。"
            } else {
                "未识别出整合包、套件或单个世界。请核对来源和用途。"
            },
            choices,
            w,
            cx,
        );
    }

    pub(crate) fn continue_file_drop(&mut self, cx: &mut Context<Self>) {
        let Some((kind, path)) = self.intake.awaiting_games.take() else {
            return;
        };
        self.intake.checking = false;
        let seq = self.intake.sequence;
        let window = self.window;
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if s.intake.sequence != seq || w.has_active_dialog(cx) || w.has_active_sheet(cx)
                    {
                        return;
                    }
                    if s.shelf.is_none() {
                        w.push_notification("暂时无法读取游戏库，请刷新后再试。", cx);
                        return;
                    }
                    s.choose_game(kind, path, w, cx);
                });
            });
        });
    }
    fn choose_game(&mut self, kind: Kind, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        self.enter_player(w, cx);
        if self.shelf.is_none() {
            self.intake.awaiting_games = Some((kind, path));
            self.intake.checking = true;
            if !self.home_selection.is_reading() {
                self.refresh_player()
            }
            cx.notify();
            return;
        }
        let title = match kind {
            Kind::Mod => "添加模组到哪份游戏？",
            Kind::ResourcePack => "添加资源包到哪份游戏？",
            Kind::Shaders => "添加光影到哪份游戏？",
            Kind::World => "把世界导入哪份游戏？",
            Kind::Checklist => "与哪份游戏对单？",
            Kind::Selection => "在哪份游戏中打开导出方案？",
            Kind::Image => "要更换哪份游戏的封面？",
            _ => "选择接收附加内容的游戏",
        };
        let source = filename(&path);
        let mut list = vec![];
        if let Some(shelf) = &self.shelf {
            let active = self
                .manager
                .as_ref()
                .filter(|_| self.page == Page::Manage)
                .map(|m| m.read(cx).instance_id())
                .or(shelf.selected.as_deref());
            let mut sorted = shelf
                .rows
                .iter()
                .filter(|row| kind != Kind::Checklist || row.instance.installed)
                .collect::<Vec<_>>();
            sorted.sort_by_key(|row| Some(&*row.instance.id) != active);
            for (index, row) in sorted.into_iter().enumerate() {
                let id = row.instance.id.clone();
                let subtitle = format!(
                    "{}  ·  {}",
                    crate::player::subtitle(&row.instance),
                    crate::player::state_label(&row.instance)
                );
                let note = if Some(id.as_str()) == active {
                    format!("当前游戏  ·  {subtitle}")
                } else {
                    subtitle
                };
                let file = path.clone();
                list.push(Choice::new(
                    format!("drop-game-{index}"),
                    row.display_name(),
                    note,
                    move |s, w, cx| s.deliver_to_game(&id, kind, file.clone(), w, cx),
                ));
            }
        }
        if list.is_empty() {
            list.push(Choice::new(
                "drop-need-game",
                "找回已有游戏",
                "从常用位置、文件夹或磁盘查找",
                |s, w, cx| {
                    s.discovery.update(cx, |d, cx| d.show_search(cx));
                    s.open_library(w, cx);
                },
            ));
            list.push(Choice::new(
                "drop-download-game",
                "下载游戏",
                "先准备一个版本，再拖入这份文件",
                |s, w, cx| s.open_catalog(w, cx),
            ));
            self.choose_drop(
                "需要先准备一份游戏",
                source,
                if kind == Kind::Checklist {
                    "核对朋友的清单需要一份已安装的游戏。"
                } else {
                    "没有可选的本地游戏，原文件没有改动。"
                },
                list,
                w,
                cx,
            );
        } else {
            self.choose_drop(
                title,
                source,
                if kind == Kind::Image {
                    "选择后会替换该游戏的自定义封面，原始图片保持不变。"
                } else {
                    "下一步可以核对内容。这次选择不会改变上次游玩的记录。"
                },
                list,
                w,
                cx,
            );
        }
    }
    fn deliver_to_game(
        &mut self,
        id: &str,
        kind: Kind,
        path: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .shelf
            .as_ref()
            .is_some_and(|s| s.rows.iter().any(|r| r.instance.id == id))
        {
            w.push_notification("游戏列表已变化，请重新选择。", cx);
            return;
        }
        let current = self.manager.as_ref().filter(|_| self.page == Page::Manage);
        if current.is_none_or(|m| m.read(cx).instance_id() != id) {
            if current.is_some_and(|m| !m.read(cx).can_bookmark(cx)) {
                w.push_notification("请先完成当前游戏中的编辑，再拖入这份文件。", cx);
                return;
            }
            if self.page == Page::Manage {
                self.open_library(w, cx);
            }
            self.manage(id, false, w, cx);
        }
        let Some(manager) = self.manager.clone() else {
            return;
        };
        let owner = cx.weak_entity();
        w.defer(cx, move |w, cx| {
            let active = owner
                .read_with(cx, |s, _| {
                    s.page == Page::Manage && s.manager.as_ref() == Some(&manager)
                })
                .unwrap_or(false);
            if active && !w.has_active_dialog(cx) && !w.has_active_sheet(cx) {
                manager.update(cx, |m, cx| m.receive_local(kind, path, w, cx));
            }
        });
    }
    fn plugin(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        if !self.modules.read(cx).installed() {
            crate::modules::Modules::show(&self.modules, w, cx);
            w.push_notification("服务器插件需要先载入服主套件。", cx);
            return;
        }
        let data = self.data.clone();
        let job = self.files.run(move || crate::server::fleet(&data));
        let window = w.window_handle();
        let seq = self.intake.sequence;
        self.intake.checking = true;
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = job.await.and_then(|v| v);
            let _ = window.update(cx, |_, w, cx| {
                owner.update(cx, |s, cx| {
                    if s.intake.sequence != seq {
                        return;
                    }
                    s.intake.checking = false;
                    cx.notify();
                    if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
                        return;
                    }
                    let rows = match result {
                        Ok(v) => v,
                        Err(e) => {
                            w.push_notification(e, cx);
                            return;
                        }
                    };
                    let mut list = vec![];
                    for (i, r) in rows
                        .into_iter()
                        .filter(|r| r.provider.is_none())
                        .enumerate()
                    {
                        let p = path.clone();
                        let id = r.id;
                        list.push(Choice::new(
                            format!("drop-local-server-{i}"),
                            r.name,
                            r.root,
                            move |s, w, cx| {
                                if s.page != Page::Operator {
                                    s.open_operator(w, cx)
                                }
                                if let Some(op) = &s.operator {
                                    op.update(cx, |op, cx| {
                                        op.choose_extension_target(id.clone(), p.clone(), cx)
                                    })
                                }
                            },
                        ));
                    }
                    if list.is_empty() {
                        w.push_notification("还没有本机服务端。请先接入服务器，再添加扩展。", cx);
                        return;
                    }
                    s.choose_drop(
                        "选择本机服务器",
                        filename(&path),
                        "核对目标后可将扩展加入维护草稿，不会立即加载。",
                        list,
                        w,
                        cx,
                    );
                })
            });
        })
        .detach();
    }
}
