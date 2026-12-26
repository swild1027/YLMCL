//! Only immutable, reviewed plans can reach the commit button.
use super::*;
impl Panel {
    pub(super) fn receipt(&self, mut d: Div, cx: &Context<Self>) -> Div {
        let busy = self.busy.is_some();
        if let Some(result) = &self.result {
            let path = result.path.clone();
            let id = result.instance_id.clone();
            let label = if result.created {
                "游戏副本已加入游戏库"
            } else if id.is_empty() {
                "已保存存档 ZIP"
            } else {
                "新存档已写入，原件保留"
            };
            let mut done = row().child(title(label)).child(
                Button::new("locate-world-result")
                    .outline()
                    .label("在文件夹中查看")
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            );
            let mut identity = None;
            if result.created
                && let Some(copy) = self
                    .list
                    .as_ref()
                    .and_then(|l| l.targets.iter().find(|i| i.id == id))
            {
                let offline = &copy.identity.name;
                let accounts = self
                    .owner
                    .upgrade()
                    .and_then(|d| d.read(cx).shelf.as_ref()?.accounts.as_ref().ok());
                let selected = accounts.and_then(|a| {
                    a.accounts
                        .iter()
                        .find(|ac| Some(&ac.account_id) == a.selected_account_id.as_ref())
                });
                identity = Some(match (accounts, selected) {
                    (_, Some(ac)) => format!(
                        "副本离线身份：{offline} · 当前账号：{}（{}）",
                        ac.player_name,
                        crate::accounts::kind(&ac.account_id)
                    ),
                    (Some(a), None) if a.selected_account_id.is_none() => {
                        format!("本次使用副本离线身份：{offline}")
                    }
                    _ => "无法确认当前账号，请刷新账号状态。".into(),
                });
                if selected.is_some() {
                    let copy_id = id.clone();
                    done = done.child(
                        Button::new("launch-copy-offline")
                            .outline()
                            .label("仅本次用副本离线身份")
                            .disabled(busy)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                let started = s
                                    .owner
                                    .update(cx, |d, cx| {
                                        let ok = d
                                            .dispatch_prepared_launch(
                                                copy_id.clone(),
                                                cx.global::<crate::preferences::Preferences>()
                                                    .launch_window,
                                                None,
                                                None,
                                                w,
                                            )
                                            .is_some();
                                        cx.notify();
                                        ok
                                    })
                                    .unwrap_or(false);
                                if !started {
                                    s.error = Some("启动未受理，请检查已有任务。".into());
                                    cx.notify()
                                }
                            })),
                    );
                }
            }
            if !id.is_empty() && (result.created || id != self.id) {
                done = done.child(
                    Button::new("launch-new-copy")
                        .primary()
                        .label(if result.created {
                            "按当前设置启动副本"
                        } else {
                            "启动目标游戏"
                        })
                        .disabled(busy || result.created && identity.is_none())
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let started = s
                                .owner
                                .update(cx, |desktop, cx| {
                                    let ok = desktop
                                        .dispatch_launch(
                                            id.clone(),
                                            cx.global::<crate::preferences::Preferences>()
                                                .launch_window,
                                            w,
                                        )
                                        .is_some();
                                    cx.notify();
                                    ok
                                })
                                .unwrap_or(false);
                            if !started {
                                s.error = Some("启动未受理，请检查账号和已有任务。".into())
                            }
                            cx.notify()
                        })),
                );
            }
            d = d.child(
                section(cx)
                    .children(identity.map(|text| muted(text, cx)))
                    .child(done)
                    .child(muted(crate::java::path_text(&result.path), cx)),
            );
        }

        d
    }
    pub(super) fn review_card(
        &self,
        d: Div,
        list: &List,
        plan: &Arc<Pending>,
        cx: &Context<Self>,
    ) -> Div {
        let busy = self.busy.is_some();
        let label = match &**plan {
            Pending::Import(_) => "确认导入存档",
            Pending::Export(_) => "导出存档 ZIP",
            Pending::Copy(r) => match r.destination() {
                Destination::World { .. } => "确认复制存档",
                Destination::Playable { .. } => "确认复制游戏",
            },
        };
        let locations = match &**plan {
            Pending::Copy(r) => {
                let mut paths = vec![format!(
                    "原游戏　{}",
                    crate::java::path_text(r.source_directory())
                )];
                match r.destination() {
                    Destination::World { folder, .. } => paths.push(format!(
                        "新增存档　{}",
                        crate::java::path_text(&r.target_directory().join("saves").join(folder))
                    )),
                    Destination::Playable { .. } => {
                        if r.cross_instance() {
                            paths.push(format!(
                                "环境来源　{}",
                                crate::java::path_text(r.target_directory())
                            ));
                        }
                        if let Some(root) = r.new_game_root() {
                            paths.push(format!("新游戏位置　{}", crate::java::path_text(root)));
                        }
                    }
                }
                paths
            }
            Pending::Import(r) => vec![format!(
                "存档位置　{}",
                crate::java::path_text(&r.saves_directory())
            )],
            Pending::Export(_) => list
                .targets
                .iter()
                .find(|item| item.id == self.id)
                .map(|i| vec![format!("原游戏　{}", crate::java::path_text(&i.game_dir))])
                .unwrap_or_default(),
        };
        let mut head = ui::row().justify_between().child(ui::section(label));
        if !locations.is_empty() {
            head = head.child(
                Button::new("review-locations")
                    .outline()
                    .icon(ui::icon(assets::IconName::FolderOpen))
                    .label(if self.show_locations {
                        "收起位置"
                    } else {
                        "核对位置"
                    })
                    .tooltip(locations.join("\n"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.show_locations = !s.show_locations;
                        cx.notify()
                    })),
            );
        }
        let mut p = ui::panel(cx).child(head);
        if self.show_locations {
            p = p.child(
                ui::column()
                    .gap_1()
                    .id("review-paths")
                    .test_support()
                    .role(Role::Group)
                    .aria_label(locations.join("\n"))
                    .children(locations.into_iter().map(|path| ui::note(path, cx))),
            );
        }
        let mut require = false;
        let action = match &**plan {
            Pending::Import(r) => {
                require = true;
                let version = r
                    .level()
                    .version
                    .as_ref()
                    .and_then(|v| v.name.as_deref())
                    .filter(|v| !v.is_empty())
                    .map(|v| format!("Minecraft {v}"))
                    .unwrap_or_else(|| "未记录游戏版本".into());
                let recipient = r.target();
                let location = crate::java::path_text(&r.saves_directory());
                let target = (list.label(recipient), crate::player::subtitle(recipient));
                let from = if r.level().name.trim().is_empty() {
                    "未命名世界"
                } else {
                    r.level().name.as_str()
                };
                p = p
                    .child(
                        ui::row()
                            .gap_3()
                            .bg(cx.theme().secondary)
                            .rounded(px(10.))
                            .p_3()
                            .child(
                                ui::column()
                                    .gap_1()
                                    .min_w_0()
                                    .flex_1()
                                    .child(ui::section(from.to_owned()).truncate())
                                    .child(ui::note(
                                        format!(
                                            "{version} · {} 个文件 · {}",
                                            r.files(),
                                            bytes(r.bytes())
                                        ),
                                        cx,
                                    )),
                            )
                            .child(
                                ui::icon(assets::IconName::ArrowRight)
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                ui::column()
                                    .min_w_0()
                                    .flex_1()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id("world-import-target")
                                            .test_support()
                                            .role(Role::Status)
                                            .aria_label(target.0.clone())
                                            .child(ui::section(target.0).truncate())
                                            .tooltip(move |w, cx| {
                                                component::tooltip::Tooltip::new(location.clone())
                                                    .build(w, cx)
                                            }),
                                    )
                                    .child(ui::note(target.1, cx)),
                            ),
                    )
                    .child(ui::note(
                        "只新增存档，原件和已有存档都保留。请确认地图和附带的数据包来自可信来源。",
                        cx,
                    ))
                    .child(
                        ui::row()
                            .gap_3()
                            .child("存档文件夹名")
                            .child(ui::note("留空使用「导入的世界」", cx)),
                    )
                    .child(
                        Input::new(&self.incoming_name)
                            .id("incoming-world-name")
                            .aria_label("存档文件夹名")
                            .disabled(busy),
                    );
                "导入存档"
            }
            Pending::Export(r) => {
                if let Some(item) = list.targets.iter().find(|item| item.id == self.id) {
                    p = p.child(ui::note(
                        format!("{} · {}", list.label(item), describe(item)),
                        cx,
                    ));
                }
                if let Some(world) = self.current() {
                    p = p.child(ui::section(world_title(world)));
                }
                p = p.child(muted(
                    format!(
                        "存档文件夹「{}」 · {} 项 · 约 {}。ZIP 含玩家数据，请勿公开分享。",
                        self.folder.as_deref().unwrap_or_default(),
                        r.entries(),
                        bytes(r.bytes())
                    ),
                    cx,
                ));
                "保存世界 ZIP…"
            }
            Pending::Copy(r) => {
                require = r.cross_instance();
                let recipient = r.target();
                let from = r
                    .level()
                    .map(|level| level.name.clone())
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| self.folder.clone())
                    .unwrap_or_else(|| "仅游戏环境".to_owned());
                let where_to = match r.destination() {
                    Destination::World { .. } => "存入游戏",
                    Destination::Playable { .. } => "游戏环境来自",
                };
                let mut source = ui::column()
                    .flex_1()
                    .gap_1()
                    .child(ui::section(from).truncate())
                    .child(ui::note(list.label(r.source()), cx).truncate());
                if let Some(folder) = self.folder.as_ref() {
                    source = source.child(ui::note(format!("存档　{folder}"), cx).truncate());
                }
                p = p.child(
                    ui::row()
                        .gap_3()
                        .rounded(px(10.))
                        .p_3()
                        .bg(cx.theme().background)
                        .when_some(self.selected_icon(), |d, icon| {
                            d.child(img(icon.clone()).size(px(52.)).rounded(px(9.)))
                        })
                        .child(source)
                        .child(
                            ui::icon(assets::IconName::ArrowRight).text_color(cx.theme().primary),
                        )
                        .child(
                            ui::column()
                                .gap_1()
                                .flex_1()
                                .child(ui::note(where_to, cx))
                                .child(ui::section(list.label(recipient)).truncate())
                                .child(ui::note(describe(recipient), cx)),
                        ),
                );
                let contents = if self.folder.is_some() {
                    "存档和附带资料"
                } else {
                    "附带资料"
                };
                p = p.child(ui::note(
                    format!("{contents}　{} 个文件 · {}", r.files(), bytes(r.bytes())),
                    cx,
                ));
                match r.destination() {
                    Destination::World { folder, extras } => {
                        p = p.child(format!("将新增存档文件夹「{folder}」，不会覆盖已有世界。"));
                        if !extras.is_empty() {
                            p = p.child(format!(
                                "同时新增资料：{}",
                                extras
                                    .iter()
                                    .map(|n| copy::extra_label(n))
                                    .collect::<Vec<_>>()
                                    .join("、")
                            ));
                        }
                        "确认复制"
                    }
                    Destination::Playable { name, extras } => {
                        p=p.child(format!("新游戏名称　{name}"))
                                .child(muted("另复制版本、依赖、模组、配置、脚本、资源包和光影，大小另计。缺失的依赖仍需补齐。",cx))
                                .child(muted("沿用提供游戏环境的那份游戏的离线身份。不会复制其他世界、账号、启动命令和自定义参数。",cx));
                        if !extras.is_empty() {
                            p = p.child(muted(
                                format!(
                                    "从原游戏附带　{}",
                                    extras
                                        .iter()
                                        .map(|n| copy::extra_label(n))
                                        .collect::<Vec<_>>()
                                        .join("、")
                                ),
                                cx,
                            ));
                        }
                        "创建游戏副本"
                    }
                }
            }
        };
        if require {
            p = p.child(
                Checkbox::new("accept-world-version")
                    .label(
                        "我已核对目标游戏。即使版本和加载器相同，也可能丢失方块、物品或模组数据。",
                    )
                    .checked(self.accepted)
                    .disabled(busy)
                    .on_click(cx.listener(|s, on, _, cx| {
                        s.accepted = *on;
                        cx.notify()
                    })),
            )
        }
        d.child(
            p.child(
                row()
                    .child(
                        Button::new("commit-world")
                            .primary()
                            .label(action)
                            .disabled(busy || require && !self.accepted)
                            .on_click(cx.listener(|s, _, _, cx| s.apply(cx))),
                    )
                    .child(
                        Button::new("cancel-world")
                            .outline()
                            .label(if matches!(&**plan, Pending::Copy(_)) {
                                "返回修改"
                            } else {
                                "取消"
                            })
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.clear(cx);
                                s.reset_scroll()
                            })),
                    ),
            ),
        )
    }
}
