use super::*;

impl Panel {
    pub(in crate::player::history) fn confirmation(
        &self,
        a: Action,
        mut d: Stateful<Div>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let busy = self.busy;
        let mut allowed = !busy;
        let label = match a {
            Action::Create | Action::Export => {
                let creating = a == Action::Create;
                if creating {
                    if let Some(base) = &self.history_base {
                        d = d
                            .child(
                                ui::row()
                                    .child(ui::section("存储中心指定的位置"))
                                    .child(div().flex_1())
                                    .child(
                                        Button::new("history-other-base")
                                            .outline()
                                            .label("改用其他位置")
                                            .disabled(busy)
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                s.history_base = None;
                                                cx.notify()
                                            })),
                                    ),
                            )
                            .child(self.location_line(&base.join("YLMCL-History"), cx));
                    } else {
                        d=d.child(ui::note("下一步选择一个存放位置，将在其中新建 YLMCL-History 文件夹。请选择游戏和启动器资料目录之外的位置。",cx));
                    }
                } else {
                    d=d.child(ui::note("在另一处创建 YLMCL-Portable，包含这个库的全部备份。原库保留，新库单独设置口令。请预留足够空间。",cx));
                }
                d=d.child(ui::column().gap_1().child("设置备份口令")
                    .child(Input::new(&self.password).id("history-secret").aria_label("设置备份口令").disabled(busy)))
                    .child(ui::column().gap_1().child("再输入一次")
                    .child(Input::new(&self.repeat).id("history-repeat").aria_label("再次输入备份口令").disabled(busy)))
                    .child(ui::message("至少 16 个字符，开头和结尾不能有空格。请单独保存口令，丢失后无法找回备份。",false,cx));
                if !creating {
                    "选择位置并复制…"
                } else if self.history_base.is_none() {
                    "选择位置并创建…"
                } else {
                    "创建备份库"
                }
            }
            Action::Save | Action::Continue => {
                allowed &= self.source().is_some();
                d = d.child(self.source_title(cx));
                if let Some(store) = &self.store {
                    d = d.child(self.location_line(store.path(), cx));
                }
                d = d.child(ui::note(
                    "请先退出游戏。只备份这个世界的存档，不含模组、游戏设置和外部数据库。",
                    cx,
                ));
                if a == Action::Continue {
                    if let Some(p) = self.visible_point().filter(|p| single(p)) {
                        let o = &p.record.origin;
                        d = d.child(
                            ui::panel(cx)
                                .p_3()
                                .gap_1()
                                .child(ui::section("接续这份备份"))
                                .child(div().font_weight(FontWeight::MEDIUM).child(format!(
                                    "{} · {}",
                                    o.title,
                                    date(p)
                                )))
                                .child(ui::note(
                                    format!("{} · 文件夹 {}", o.instance_name, o.folder),
                                    cx,
                                ))
                                .child(ui::note(
                                    if self.same_folder(p) {
                                        "来自同一游戏和文件夹。如果手动替换过存档，请改为单独保存。"
                                    } else {
                                        "来源不同。确认是同一个世界后，将保留两份独立的进度。"
                                    },
                                    cx,
                                )),
                        );
                    } else {
                        allowed = false
                    }
                    d = d.child(
                        Button::new("history-unlink")
                            .outline()
                            .label("改为单独保存")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.confirm = Some(Action::Save);
                                s.reset_feedback();
                                cx.notify()
                            })),
                    );
                } else if let Some(p) = self
                    .visible_point()
                    .filter(|p| self.same_folder(p) && single(p))
                {
                    d = d.child(
                        ui::panel(cx)
                            .p_3()
                            .gap_1()
                            .child(ui::note(
                                "同一游戏和文件夹有过备份。默认单独保存，不会合并或覆盖。",
                                cx,
                            ))
                            .child(
                                row()
                                    .child(ui::note(
                                        format!("{} · {}", p.record.origin.title, date(p)),
                                        cx,
                                    ))
                                    .child(
                                        Button::new("history-connect")
                                            .outline()
                                            .label("接着这份备份保存")
                                            .disabled(busy)
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                s.confirm = Some(Action::Continue);
                                                s.reset_feedback();
                                                cx.notify()
                                            })),
                                    ),
                            ),
                    );
                } else if self.catalog.as_ref().is_some_and(|c| c.points.is_empty()) {
                    d = d.child(ui::note(
                        "备份库已准备好。点击「确认备份」后才会保存世界。",
                        cx,
                    ));
                } else {
                    d = d.child(ui::note(
                        "这次会单独保存。若要接续旧进度，可返回列表后选中一份备份。",
                        cx,
                    ));
                }
                d = d.child(
                    ui::column().gap_1().child("备注（可选）").child(
                        Input::new(&self.note)
                            .id("history-note")
                            .aria_label("备份备注")
                            .disabled(busy),
                    ),
                );
                if a == Action::Continue {
                    "确认接续并备份"
                } else {
                    "确认备份"
                }
            }
            Action::Restore | Action::Play => {
                let playable = a == Action::Play;
                let Some(p) = self.visible_point().filter(|p| single(p)) else {
                    return d.child(ui::message(
                        "所选备份已不可用。请重新打开备份库。",
                        true,
                        cx,
                    ));
                };
                let o = &p.record.origin;
                let modes = ui::row()
                    .flex_wrap()
                    .child(
                        ui::tab(
                            "history-restore-world",
                            "恢复到已有游戏",
                            Glyph::FolderInput,
                            !playable,
                            cx,
                        )
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.confirm = Some(Action::Restore);
                            s.prepare_target(cx)
                        })),
                    )
                    .child(
                        ui::tab(
                            "history-restore-copy",
                            "新建游戏副本",
                            Glyph::Layers,
                            playable,
                            cx,
                        )
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.confirm = Some(Action::Play);
                            s.prepare_target(cx)
                        })),
                    );
                d = d
                    .child(
                        ui::row()
                            .gap_3()
                            .child(ui::icon(Glyph::Clock).text_color(cx.theme().primary))
                            .child(
                                ui::column()
                                    .gap_0()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        ui::section(format!("{} · {}", o.title, date(p)))
                                            .truncate(),
                                    )
                                    .child(ui::note(
                                        format!(
                                            "来自 {} · 文件夹 {} · {}",
                                            o.instance_name,
                                            o.folder,
                                            super::timeline::environment(p)
                                        ),
                                        cx,
                                    )),
                            ),
                    )
                    .when(!p.record.note.is_empty(), |d| {
                        d.child(ui::note(format!("备注 · {}", p.record.note), cx))
                    })
                    .child(modes);
                let target_label = if playable {
                    "复制哪份游戏的环境"
                } else {
                    "存档放到哪份游戏"
                };
                let name_label = if playable {
                    "新游戏名称"
                } else {
                    "新存档文件夹名"
                };
                let targets = &self.target.games;
                let numbers = crate::player::namesakes(
                    targets.iter().map(|g| (g.name.as_str(), g.id.as_str())),
                );
                picker::sync(
                    &self.target.picker,
                    targets
                        .iter()
                        .zip(numbers)
                        .map(|(game, n)| {
                            Choice::new(
                                &game.id,
                                crate::player::display_name(&game.name, n),
                                format!(
                                    "{} · {}",
                                    crate::player::subtitle(game),
                                    crate::java::path_text(&game.game_dir)
                                ),
                            )
                        })
                        .collect(),
                    self.target.selected.as_ref(),
                    w,
                    cx,
                );
                d = d.child(
                    ui::row()
                        .gap_3()
                        .items_start()
                        .child(
                            ui::column()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(target_label)
                                .child(
                                    div().h(px(33.)).w_full().child(
                                        Field::new(&self.target.picker)
                                            .placeholder("选择游戏")
                                            .accessibility_label(target_label)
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
                                    Input::new(&self.target.name)
                                        .id("history-name")
                                        .aria_label(name_label)
                                        .disabled(busy),
                                ),
                        ),
                );
                let name = self.restore_name(cx);
                match &self.target.review {
                    Some(Ok(review)) if review.creates_game() == playable => {
                        let game = review.game();
                        let dest = review.preview_path(&name);
                        let text = if playable {
                            format!(
                                "新建游戏「{name}」，使用「{}」的运行环境和离线身份。",
                                game.name
                            )
                        } else {
                            format!(
                                "在「{}」里新增存档「{name}」。现有世界全部保留。",
                                game.name
                            )
                        };
                        d = match dest {
                            Err(message) => {
                                allowed = false;
                                d.child(
                                    ui::message(message, true, cx)
                                        .id("restore-name-error")
                                        .role(Role::Alert),
                                )
                            }
                            Ok(dest) => d.child(
                                ui::panel(cx)
                                    .gap_1()
                                    .p_3()
                                    .child(
                                        div()
                                            .id("restore-preview")
                                            .test_support()
                                            .role(Role::Status)
                                            .aria_label(text.clone())
                                            .child(text),
                                    )
                                    .child(ui::note(crate::player::subtitle(game), cx))
                                    .child(self.location_line(&dest, cx)),
                            ),
                        };
                        if matches!(&p.record.evidence,history::Evidence::ArchiveV1(v) if !v.roots[0].is_empty())
                        {
                            d = d.child(ui::note(
                                format!(
                                    "将核对整个归档（{}），只恢复其中的世界。其他文件可另行提取。",
                                    bytes(p.record.logical)
                                ),
                                cx,
                            ))
                        }
                    }
                    Some(Err(e)) => {
                        d = d.child(ui::message(e.clone(), true, cx));
                        allowed = false
                    }
                    _ => {
                        allowed = false;
                        d = d.child(ui::note(
                            if self.target.selected.is_some() {
                                "正在核对游戏和存档目录…"
                            } else {
                                "请选择目标游戏，不会自动选择同名游戏。"
                            },
                            cx,
                        ))
                    }
                }
                if allowed {
                    d=d.child(ui::message("请先退出目标游戏。进入恢复的世界前，请核对版本和模组，避免丢失方块、物品或模组数据。",true,cx));
                }
                if playable {
                    "确认新建游戏副本"
                } else {
                    "确认恢复为新存档"
                }
            }
            _ => unreachable!(),
        };
        d.child(
            row()
                .child(
                    Button::new("history-confirm")
                        .primary()
                        .label(label)
                        .disabled(!allowed)
                        .on_click(cx.listener(move |s, _, w, cx| s.act(a, w, cx))),
                )
                .child(
                    Button::new("history-back")
                        .outline()
                        .label("返回")
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                ),
        )
    }
}
