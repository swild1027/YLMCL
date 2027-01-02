//! A drop outside a game never targets the remembered play selection.
//! A drop in Manage is scoped to exactly the game the player is viewing.
use super::{choices::Choice, *};
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    notification::Notification,
};
use std::{collections::HashSet, sync::Arc};
use ylmcl_app::{
    DataPackWorld,
    intake::{Advice, Compatibility, DropDestination, GameResource},
};
use ylmcl_contract::InstanceSummary;

pub(super) struct DropNotice;

#[derive(Clone)]
pub(super) struct Group {
    kind: Kind,
    items: Arc<[GameResource]>,
}

impl Group {
    pub(super) fn new(kind: Kind, items: Vec<GameResource>) -> std::result::Result<Self, String> {
        let mut names = HashSet::new();
        for item in &items {
            if !names.insert(item.file_name().to_lowercase()) {
                return Err("有多份资源使用同一文件名。请先重命名，或分开导入。".into());
            }
        }
        Ok(Self {
            kind,
            items: items.into(),
        })
    }

    fn source(&self) -> String {
        let name = self.items[0].file_name();
        if self.items.len() == 1 {
            name.to_string()
        } else {
            format!("{name} 等 {} 项", self.items.len())
        }
    }
    fn description(&self) -> String {
        if self.items.len() == 1 {
            self.items[0].description(self.kind)
        } else {
            format!(
                "{} 个{}，按所有文件的要求核对。",
                self.items.len(),
                self.kind.resource_name()
            )
        }
    }
    fn assess(&self, game: &InstanceSummary) -> Advice {
        self.items
            .iter()
            .map(|i| i.advice(self.kind, game))
            .max_by_key(|a| a.compatibility)
            .expect("a drop has at least one item")
    }
}

#[derive(Clone)]
struct Recipient {
    game: Arc<InstanceSummary>,
    title: String,
    world: Option<DataPackWorld>,
}

impl Recipient {
    fn label(&self) -> String {
        if let Some(w) = &self.world {
            format!("{} · 存档「{}」", self.title, w.folder())
        } else {
            self.title.clone()
        }
    }
}

impl Desktop {
    /// While a read is in flight a page switch, a newer gesture or an open
    /// modal invalidates the handoff. No writer is held during any prompt.
    pub(super) fn read_drop<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> std::result::Result<T, String> + Send + 'static,
        ready: impl FnOnce(&mut Desktop, T, &mut Window, &mut Context<Self>) + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.intake.checking = true;
        let seq = self.intake.sequence;
        let window = w.window_handle();
        let viewer = self
            .manager
            .as_ref()
            .filter(|_| self.page == Page::Manage)
            .map(|m| m.entity_id());
        let task = self.files.run(work);
        cx.spawn(async move |owner, cx| {
            let data = task.await.and_then(|v| v);
            let _ = window.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if s.intake.sequence != seq {
                        return;
                    }
                    s.intake.checking = false;
                    cx.notify();
                    if w.has_active_dialog(cx)
                        || w.has_active_sheet(cx)
                        || viewer
                            != s.manager
                                .as_ref()
                                .filter(|_| s.page == Page::Manage)
                                .map(|m| m.entity_id())
                    {
                        w.push_notification("当前页面已变化，请重新拖入。", cx);
                        return;
                    }
                    match data {
                        Ok(item) => ready(s, item, w, cx),
                        Err(e) => {
                            w.push_notification(Notification::warning(e).title("未能导入"), cx)
                        }
                    }
                });
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn game_resources(&mut self, group: Group, w: &mut Window, cx: &mut Context<Self>) {
        self.enter_player(w, cx);
        if group.kind == Kind::CombinedPack {
            let actions = [
                (
                    Kind::ResourcePack,
                    "drop-use-assets",
                    "用作资源包",
                    "改变这份游戏的材质和声音",
                ),
                (
                    Kind::DataPack,
                    "drop-use-data",
                    "用作数据包",
                    "添加到你选择的世界存档",
                ),
            ]
            .into_iter()
            .map(|(kind, key, title, note)| {
                let mut as_kind = group.clone();
                as_kind.kind = kind;
                Choice::new(key, title, note, move |s, w, cx| {
                    s.game_resources(as_kind.clone(), w, cx)
                })
            })
            .collect();
            self.choose_drop(
                "要用作哪种资源？",
                group.source(),
                "包里同时有资源和数据。一次只添加到你选择的位置。",
                actions,
                w,
                cx,
            );
            return;
        }
        if self.shelf.is_none() {
            self.intake.awaiting_games = Some(Pending::Resources(group));
            self.intake.checking = true;
            if !self.home_selection.is_reading() {
                self.refresh_player();
            }
            cx.notify();
            return;
        }
        if self.page == Page::Manage {
            let current = self.manager.as_ref().map(|m| m.read(cx));
            let Some(panel) = current else {
                w.push_notification("请重新打开目标游戏后再拖入。", cx);
                return;
            };
            if group.kind == Kind::Mod && !panel.can_receive_resource(cx) {
                w.push_notification("请先完成当前的模组操作，再拖入文件。", cx);
                return;
            }
            let id = panel.instance_id();
            let Some(row) = self
                .shelf
                .as_ref()
                .and_then(|s| s.rows.iter().find(|r| r.instance.id == id))
            else {
                w.push_notification("这份游戏已不在游戏库中，请重新选择。", cx);
                return;
            };
            self.target_resource(
                group,
                Recipient {
                    game: Arc::new(row.instance.clone()),
                    title: row.display_name(),
                    world: None,
                },
                w,
                cx,
            );
            return;
        }
        self.pick_resource_game(group, w, cx);
    }

    fn pick_resource_game(&mut self, group: Group, w: &mut Window, cx: &mut Context<Self>) {
        let mut rows: Vec<_> = self
            .shelf
            .iter()
            .flat_map(|s| s.rows.iter())
            .filter(|row| !self.removing(&row.instance.id))
            .map(|row| (group.assess(&row.instance), row))
            .collect();
        if rows.is_empty() {
            if self.deleting.is_some() {
                w.push_notification("这份游戏正在删除。请等清理结束后再选择其他游戏。", cx);
                return;
            }
            // Reuse the ordinary find/download-game empty state.
            self.choose_game(Kind::Addons, group.items[0].path().to_owned(), w, cx);
            return;
        }
        rows.sort_by_key(|(a, row)| (a.compatibility, !row.instance.installed));
        let mut choices = Vec::with_capacity(rows.len());
        for (index, (advice, row)) in rows.into_iter().enumerate() {
            let game = &row.instance;
            let note = format!(
                "{} · {}",
                crate::player::subtitle(game),
                crate::player::state_label(game)
            );
            let recipient = Recipient {
                game: Arc::new(game.clone()),
                title: row.display_name(),
                world: None,
            };
            let picked = group.clone();
            let choice = Choice::new(
                format!("drop-game-{index}"),
                row.display_name(),
                note,
                move |s, w, cx| s.target_resource(picked.clone(), recipient.clone(), w, cx),
            );
            choices.push(if group.kind == Kind::Shaders {
                choice
            } else {
                choice.badge(advice.compatibility)
            });
        }
        let title = match group.kind {
            Kind::Mod => "添加模组到哪份游戏？",
            Kind::Shaders => "添加光影包到哪份游戏？",
            Kind::DataPack => "选择存档所在的游戏",
            _ => "添加资源包到哪份游戏？",
        };
        let note = match group.kind {
            Kind::Mod => "选择匹配的游戏即可添加。请只添加来源可信的模组。",
            Kind::DataPack => "下一步选择世界存档。不会修改其他世界。",
            _ => "选择游戏后添加。首页选中的游戏不会改变。",
        };
        self.choose_drop(
            title,
            group.source(),
            format!("{}\n{note}", group.description()),
            choices,
            w,
            cx,
        );
    }

    fn target_resource(
        &mut self,
        group: Group,
        to: Recipient,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.removing(&to.game.id) {
            w.push_notification("这份游戏正在删除，未添加文件。", cx);
            return;
        }
        let service = self.service.clone();
        let game = to.game.clone();
        if group.kind == Kind::DataPack && to.world.is_none() {
            self.read_drop(
                move || {
                    service
                        .review_resource_worlds(&game.id)
                        .map_err(|e| e.message)
                },
                move |s, worlds, w, cx| {
                    if worlds.is_empty() {
                        w.push_notification(
                            Notification::warning(
                                "请先在游戏里创建一个世界，退出游戏后再拖入数据包。",
                            )
                            .title(format!("「{}」没有可用存档", to.title)),
                            cx,
                        );
                        return;
                    }
                    let choices = worlds
                        .into_iter()
                        .enumerate()
                        .map(|(index, world)| {
                            let name = world.folder().to_string();
                            let receiver = Recipient {
                                world: Some(world),
                                ..to.clone()
                            };
                            let pack = group.clone();
                            Choice::new(
                                format!("drop-world-{index}"),
                                name,
                                to.title.clone(),
                                move |s, w, cx| {
                                    s.target_resource(pack.clone(), receiver.clone(), w, cx)
                                },
                            )
                        })
                        .collect();
                    s.choose_drop(
                        "把数据包添加到哪个世界？",
                        group.source(),
                        format!(
                            "{}\n只会添加到所选存档的 datapacks 文件夹。",
                            group.description()
                        ),
                        choices,
                        w,
                        cx,
                    );
                },
                w,
                cx,
            );
            return;
        }
        let kind = group.kind;
        let world = to.world.clone();
        self.read_drop(
            move || {
                service
                    .review_game_drop(&game, kind, world)
                    .map_err(|e| e.message)
            },
            move |s, target, w, cx| {
                if group
                    .items
                    .iter()
                    .any(|r| r.needs_confirmation(kind, &to.game))
                {
                    s.warn_resource(group, to, Arc::new(target), w, cx);
                } else {
                    s.apply_resources(group, to, Arc::new(target), false, w, cx);
                }
            },
            w,
            cx,
        );
    }

    fn warn_resource(
        &mut self,
        group: Group,
        to: Recipient,
        target: Arc<DropDestination>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mismatch = group.assess(&to.game).compatibility == Compatibility::Mismatch;
        let title = match (mismatch, group.kind) {
            (false, _) => "暂时无法确认兼容性",
            (_, Kind::Mod) => "模组版本或加载器不匹配",
            (_, Kind::DataPack) => "数据包版本不匹配",
            _ => "资源包版本不匹配",
        };
        let mut actions = Vec::new();
        let group2 = group.clone();
        let to2 = to.clone();
        let seq = self.intake.sequence;
        let message = group
            .items
            .iter()
            .filter(|r| r.needs_confirmation(group.kind, &to.game))
            .map(|r| {
                let advice = r.advice(group.kind, &to.game);
                if group.kind == Kind::Mod {
                    format!(
                        "{} · {}\n{}",
                        r.file_name(),
                        r.description(group.kind),
                        advice.reason
                    )
                } else {
                    format!("{} · {}", r.file_name(), advice.reason)
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let owner = cx.weak_entity();
        let name = to.label();
        let subtitle = crate::player::subtitle(&to.game);
        let risk = match group.kind {
            Kind::Mod => "模组可以运行代码，版本不符可能导致游戏无法启动。请只添加你信任的文件。",
            Kind::DataPack => {
                "数据包可能改变世界玩法。建议先备份存档，版本不符可能导致世界无法加载。"
            }
            _ => "版本不符时，材质可能显示异常，资源包也可能无法加载。",
        };
        if self.shelf.as_ref().is_some_and(|s| s.rows.len() > 1) {
            actions.push(("drop-other-game", "换一份游戏"));
        }
        if group.items.len() == 1
            && group.kind == Kind::ResourcePack
            && target.can_customize(&group.items[0])
        {
            actions.push(("drop-advanced", "更多选项"));
        }
        w.open_dialog(cx, move |d, w, cx| {
            let owner = owner.clone();
            let group = group2.clone();
            let to = to2.clone();
            let target = target.clone();
            let go = move |choice: &'static str, w: &mut Window, cx: &mut App| {
                let owner = owner.clone();
                let group = group.clone();
                let to = to.clone();
                let target = target.clone();
                w.close_dialog(cx);
                w.defer(cx, move |w, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        if seq != s.intake.sequence
                            || w.has_active_dialog(cx)
                            || w.has_active_sheet(cx)
                        {
                            return;
                        }
                        match choice {
                            "drop-other-game" => s.pick_resource_game(group, w, cx),
                            "drop-advanced" => {
                                let service = s.service.clone();
                                let path = group.items[0].path().to_owned();
                                s.read_drop(
                                    move || {
                                        service
                                            .check_custom_drop(&group.items[0], &target)
                                            .map_err(|e| e.message)
                                    },
                                    move |s, (), w, cx| {
                                        s.deliver_to_game(
                                            &to.game.id,
                                            Kind::ResourcePack,
                                            path,
                                            w,
                                            cx,
                                        )
                                    },
                                    w,
                                    cx,
                                )
                            }
                            _ => s.apply_resources(group, to, target, true, w, cx),
                        }
                    });
                });
            };
            let mut controls = ui::row().flex_wrap();
            for &(key, label) in &actions {
                let go = go.clone();
                controls = controls.child(
                    Button::new(key)
                        .label(label)
                        .ghost()
                        .on_click(move |_, w, cx| go(key, w, cx)),
                );
            }
            controls = controls
                .child(div().flex_1())
                .child(
                    Button::new("drop-install-anyway")
                        .outline()
                        .label("仍然导入")
                        .on_click(move |_, w, cx| go("override", w, cx)),
                )
                .child(
                    Button::new("drop-cancel-resource")
                        .primary()
                        .label("取消")
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                );
            d.centered().w(px(554.)).title(title).child(
                ui::column()
                    .gap_3()
                    .child(
                        ui::row()
                            .child(ui::icon(IconName::TriangleAlert).text_color(cx.theme().danger))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name.clone()),
                            ),
                    )
                    .child(ui::note(subtitle.clone(), cx))
                    .child(
                        div()
                            .id("drop-risk-scroll")
                            .max_h((w.viewport_size().height - px(310.)).clamp(px(90.), px(245.)))
                            .overflow_y_scroll()
                            .child(ui::status(
                                "drop-resource-warning",
                                message.clone(),
                                mismatch,
                                cx,
                            )),
                    )
                    .child(ui::note(risk, cx))
                    .child(controls),
            )
        });
    }

    fn apply_resources(
        &mut self,
        group: Group,
        to: Recipient,
        target: Arc<DropDestination>,
        allow: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.intake.writing {
            return;
        }
        self.intake.writing = true;
        let name = to.label();
        let kind = group.kind;
        let source = group.source();
        let service = self.service.clone();
        let task = self.files.run(move || {
            let mut added = Vec::new();
            let mut failures = Vec::new();
            for resource in group.items.iter() {
                let file = resource.file_name();
                match service.install_game_drop(resource, &target, allow) {
                    Ok(_) => added.push(file.to_owned()),
                    Err(e) if e.message.contains(file) => failures.push(e.message),
                    Err(e) => failures.push(format!("{file} · {}", e.message)),
                }
            }
            (added, failures)
        });
        let window = w.window_handle();
        cx.spawn(async move |owner, cx| {
            let result = task.await;
            let _ = owner.update(cx, |s, cx| {
                s.intake.writing = false;
                #[cfg(windows)]
                s.game_write_finished(
                    result
                        .as_ref()
                        .is_ok_and(|(_, failures)| failures.is_empty()),
                );
                if kind == Kind::Mod
                    && let Some(manager) = &s.manager
                    && manager.read(cx).instance_id() == to.game.id
                {
                    manager.update(cx, |m, cx| m.reload_dropped_mods(cx));
                }
                cx.notify();
            });
            let _ = window.update(cx, |_, w, cx| match result {
                Ok((_, failures)) if failures.is_empty() => {
                    let hint = match kind {
                        Kind::Mod if allow => "文件已放进模组文件夹，能否加载取决于版本和加载器。",
                        Kind::Mod => "可在模组页管理。再次启动游戏时会尝试加载。",
                        Kind::ResourcePack => "在游戏的「选项 → 资源包」中启用。",
                        Kind::Shaders => {
                            "在游戏的视频设置里选择光影。需要 Iris 或 OptiFine 等组件。"
                        }
                        _ => "进入这个世界后检查数据包是否已启用。",
                    };
                    w.push_notification(
                        Notification::success(format!("{source}\n{hint}"))
                            .id::<DropNotice>()
                            .placement(Anchor::BottomRight)
                            .title(format!("已添加到「{name}」")),
                        cx,
                    );
                }
                Ok((added, failures)) => {
                    let done = added.len();
                    let title = if done == 0 {
                        format!("「{name}」有 {} 项导入未完成", failures.len())
                    } else {
                        format!("「{name}」已添加 {done} 项，{} 项未完成", failures.len())
                    };
                    let text = failures.join("\n");
                    let completed =
                        (!added.is_empty()).then(|| format!("已添加　{}", added.join("、")));
                    if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
                        // The user may be editing another form by now. Keep
                        // every filename available without taking focus.
                        w.push_notification(
                            Notification::warning("点此查看每个文件的导入结果。")
                                .title(title.clone())
                                .autohide(false)
                                .on_click(move |_, w, cx| {
                                    import_report(
                                        title.clone(),
                                        text.clone(),
                                        completed.clone(),
                                        w,
                                        cx,
                                    );
                                }),
                            cx,
                        );
                    } else {
                        import_report(title, text, completed, w, cx);
                    }
                }
                Err(e) => w.push_notification(
                    Notification::warning(e).title("未能确认导入结果，请检查游戏文件夹"),
                    cx,
                ),
            });
        })
        .detach();
        cx.notify();
    }
}

fn import_report(
    title: String,
    text: String,
    completed: Option<String>,
    w: &mut Window,
    cx: &mut App,
) {
    w.open_dialog(cx, move |d, w, cx| {
        d.centered().w(px(520.)).title(title.clone()).child(
            ui::column()
                .gap_3()
                .child(
                    div()
                        .id("drop-failure-list")
                        .max_h((w.viewport_size().height - px(250.)).clamp(px(110.), px(340.)))
                        .overflow_y_scroll()
                        .child(ui::status("drop-resource-error", text.clone(), true, cx))
                        .children(
                            completed
                                .iter()
                                .map(|s| ui::status("drop-resource-saved", s.clone(), false, cx)),
                        ),
                )
                .child(
                    ui::row().justify_end().child(
                        Button::new("drop-failure-close")
                            .primary()
                            .label("知道了")
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    ),
                ),
        )
    });
}
