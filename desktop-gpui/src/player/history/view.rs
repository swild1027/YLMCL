use super::*;
use gpui_kit::component::checkbox::Checkbox;
mod confirm;
mod timeline;

impl Panel {
    pub(super) fn heading(&self) -> &'static str {
        if self.external.visible {
            return "其他工具的备份";
        }
        if self.managing {
            return if self.review.is_some() {
                "确认整理范围"
            } else {
                "自动收录与空间管理"
            };
        }
        match self.confirm {
            Some(Action::Create) => "创建备份库",
            Some(Action::Save | Action::Continue) => "备份当前进度",
            Some(Action::Export) => "复制整个备份库",
            Some(Action::Play | Action::Restore) => "恢复存档",
            _ if self.opening_existing => "解锁备份库",
            _ if self.store.is_some() => "世界备份",
            _ => match self.world.as_ref().map(|v| v.intent) {
                Some(Intent::Backup) => "备份世界",
                Some(Intent::Recover) => "从备份恢复",
                None => "世界备份",
            },
        }
    }
    fn action(&self, a: Action, label: &'static str, icon: Glyph, cx: &Context<Self>) -> Button {
        Button::new(a.id())
            .label(label)
            .icon(ui::icon(icon))
            .disabled(self.busy)
            .on_click(cx.listener(move |s, _, w, cx| s.act(a, w, cx)))
    }
    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.focus.focus(w, cx);
        self.confirm = None;
        self.history_base = None;
        self.known = None;
        self.opening_existing = false;
        self.incoming_repository = None;
        self.dropped = false;
        self.skip_auto = false;
        self.target.epoch += 1;
        self.target.review = None;
        self.target.games.clear();
        self.target.selected = None;
        self.password = secret(w, cx);
        self.repeat = secret(w, cx);
        self.external.clear_secret(w, cx);
        self.reset_feedback();
        cx.notify()
    }
    fn location_line(&self, path: &std::path::Path, cx: &Context<Self>) -> Div {
        let text = crate::java::path_text(path);
        let compact = ui::short_path(&text);
        let expanded = self.show_location;
        let long = compact != text || text.chars().count() > 40;
        let line = if expanded { text.clone() } else { compact };
        ui::row()
            .items_start()
            .w_full()
            .min_w_0()
            .child(
                ui::icon(Glyph::Folder)
                    .mt(px(2.))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                ui::note(line, cx)
                    .min_w_0()
                    .flex_1()
                    .when(!expanded, |d| d.truncate()),
            )
            .when(long, |d| {
                d.child(
                    Button::new("show-vault-location")
                        .outline()
                        .label(if expanded {
                            "收起路径"
                        } else {
                            "完整路径"
                        })
                        .icon(ui::icon(if expanded {
                            Glyph::ChevronDown
                        } else {
                            Glyph::ChevronRight
                        }))
                        .tooltip(text)
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.show_location = !s.show_location;
                            cx.notify()
                        })),
                )
            })
    }
    fn source_title(&self, cx: &App) -> Div {
        let Some(ctx) = &self.world else { return div() };
        let name = ctx.title().unwrap_or("未选存档");
        let sub = if let Some(world) = &ctx.source {
            format!("{}  ·  文件夹 {}", ctx.game.name, world.folder)
        } else {
            format!(
                "{}  ·  {}",
                ctx.game.name,
                crate::player::subtitle(&ctx.game)
            )
        };
        ui::row()
            .min_w_0()
            .gap_3()
            .child(
                match ctx.icon.as_ref() {
                    Some(icon) => img(icon.clone()).rounded(px(8.)),
                    None => img(crate::art::island(ctx.landmark)),
                }
                .size(px(52.))
                .object_fit(ObjectFit::Contain)
                .flex_shrink_0(),
            )
            .child(
                ui::column()
                    .gap_0()
                    .min_w_0()
                    .flex_1()
                    .child(ui::section(name.to_owned()).truncate())
                    .child(ui::note(sub, cx).truncate()),
            )
    }
    fn unlock(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let path = self
            .known
            .as_ref()
            .map(HistoryPlace::path)
            .or(self.incoming_repository.as_deref());
        d = d.child(
            ui::row()
                .child(
                    Button::new(if self.dropped {
                        "clear-dropped-history"
                    } else {
                        "history-return"
                    })
                    .outline()
                    .icon(ui::icon(Glyph::ArrowLeft))
                    .label(if self.dropped {
                        "取消选择"
                    } else {
                        "返回"
                    })
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                )
                .child(ui::section("已选择备份库")),
        );
        if let Some(path) = path {
            d = d.child(self.location_line(path, cx));
        }
        if self.dropped {
            d = d.child(ui::note(
                "如果拖入的是其他工具的 Restic 仓库，请选择「其他工具的备份」。",
                cx,
            ));
        }
        let tip = ui::explain(
            "history-ownership",
            "口令由你保管",
            "用创建备份库时设置的口令解锁。游戏账号无法找回口令。",
            "关闭窗口后需要重新解锁。为避免磁盘损坏导致数据丢失，请把备份库也复制到另一块磁盘。",
            cx,
        );
        let key = ui::column()
            .gap_1()
            .child(ui::row().child("备份口令").child(tip))
            .child(
                Input::new(&self.password)
                    .id("history-secret")
                    .aria_label("备份口令")
                    .disabled(self.busy),
            );
        let skip = Checkbox::new("skip-archive")
            .checked(self.skip_auto)
            .label("本次跳过自动收录")
            .disabled(self.busy)
            .tooltip(
                "如果设置了从其他工具的备份文件夹自动收录，解锁时会检查新 ZIP。只影响本次解锁。",
            )
            .on_click(cx.listener(|s, on, _, cx| {
                s.skip_auto = *on;
                cx.notify()
            }));
        d.child(key)
            .child(skip)
            .child(ui::note(
                if self.skip_auto {
                    "这次只打开已有内容，保留自动收录设置。"
                } else {
                    "已设置自动收录的备份库会在解锁时接收新备份。"
                },
                cx,
            ))
            .child(
                row().child(
                    self.action(Action::Open, "解锁备份库", Glyph::FolderOpen, cx)
                        .primary()
                        .disabled(self.busy || path.is_none()),
                ),
            )
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let select = crate::intake::select(
            cx,
            None,
            PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("选择备份库文件夹，通常叫 YLMCL-History 或 YLMCL-Portable".into()),
            },
        );
        self.busy = true;
        self.progress = Some("请选择备份库文件夹…");
        self.reset_feedback();
        let window = self.window;
        cx.spawn(async move |view, cx| {
            let result = select.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| {
                    s.busy = false;
                    s.progress = None;
                    match result {
                        Ok(Some(paths)) => {
                            if let Some(path) = paths.into_iter().next() {
                                s.incoming_repository = Some(path);
                                s.choose_place(None, w, cx);
                            }
                        }
                        Ok(None) => {}
                        Err(e) => s.message = Some(Err(e)),
                    }
                    cx.notify()
                });
            });
        })
        .detach();
        cx.notify()
    }

    fn choose_place(
        &mut self,
        known: Option<HistoryPlace>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.reset_feedback();
        if known.is_some() {
            self.incoming_repository = None;
        }
        self.known = known;
        self.dropped = false;
        self.opening_existing = true;
        self.password = secret(w, cx);
        self.password.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify()
    }
    fn open_game_saves(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy
            || self.store.is_some()
            || self.opening_existing
            || self.confirm.is_some()
            || self.external.visible
        {
            return;
        }
        let Some(id) = self
            .game_link
            .as_ref()
            .and_then(|m| m.read(cx).selected())
            .map(|v| v.value.clone())
        else {
            return;
        };
        let Some(owner) = self.owner.clone() else {
            return;
        };
        let present = owner.upgrade().is_some_and(|d| {
            let desk = d.read(cx);
            desk.page == crate::Page::Library
                && desk
                    .shelf
                    .as_ref()
                    .is_some_and(|s| s.rows.iter().any(|r| r.instance.id == id))
        });
        if !present {
            self.message = Some(Err("找不到这份游戏，请重新选择。".into()));
            cx.notify();
            return;
        }
        w.close_dialog(cx);
        w.defer(cx, move |w, cx| {
            let _ = owner.update(cx, |d, cx| {
                if d.page == crate::Page::Library {
                    d.manage_saves(&id, w, cx)
                }
            });
        })
    }
    fn backup_link(&self, w: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let picker = self.game_link.as_ref()?;
        let desk = self.owner.as_ref()?.upgrade()?;
        let desk = desk.read(cx);
        if desk.page != crate::Page::Library {
            return None;
        }
        let choices: Vec<_> = desk
            .shelf
            .as_ref()?
            .rows
            .iter()
            .filter(|r| !r.instance.id.starts_with("trial-"))
            .map(|r| {
                Choice::new(
                    &r.instance.id,
                    r.display_name(),
                    format!(
                        "{} · {}",
                        crate::player::subtitle(&r.instance),
                        crate::java::path_text(&r.instance.game_dir)
                    ),
                )
            })
            .collect();
        if choices.is_empty() {
            return Some(ui::note(
                "游戏库里还没有游戏。打开备份库后可先把世界提取到文件夹。",
                cx,
            ));
        }
        let selected = picker.read(cx).selected().map(|v| v.value.clone());
        picker::sync(picker, choices, selected.as_ref(), w, cx);
        let enabled = picker.read(cx).selected().is_some() && !self.busy;
        Some(
            ui::panel(cx)
                .p_3()
                .gap_2()
                .child(ui::section("备份游戏里的世界"))
                .child(
                    ui::row()
                        .gap_2()
                        .child(
                            div().flex_1().min_w_0().h(px(33.)).child(
                                Field::new(picker)
                                    .placeholder("先选一份游戏")
                                    .search_placeholder("查找游戏")
                                    .accessibility_label("要备份哪份游戏里的世界")
                                    .disabled(self.busy),
                            ),
                        )
                        .child(
                            Button::new("go-to-game-saves")
                                .outline()
                                .icon(ui::icon(Glyph::Map))
                                .label("选择存档")
                                .disabled(!enabled)
                                .on_click(cx.listener(|s, _, w, cx| s.open_game_saves(w, cx))),
                        ),
                ),
        )
    }
    fn landing(
        &self,
        mut d: Stateful<Div>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = cx.theme();
        let backup = self
            .world
            .as_ref()
            .is_some_and(|v| v.intent == Intent::Backup);
        let has_places = !self.places.known.is_empty();
        if backup {
            d = d.child(self.source_title(cx));
        }
        if has_places {
            const PER_PAGE: usize = 3;
            let pages = self.places.known.len().div_ceil(PER_PAGE);
            let mut head = row()
                .child(ui::section(if backup {
                    "保存到哪个备份库？"
                } else {
                    "选择备份库"
                }))
                .child(
                    Button::new("history-refresh-locations")
                        .ghost()
                        .icon(ui::icon(Glyph::RefreshCw))
                        .tooltip("重新检查已知位置")
                        .accessibility_label("刷新备份位置")
                        .disabled(self.busy || self.fetching_places)
                        .on_click(cx.listener(|s, _, _, cx| s.read_places(cx))),
                );
            if pages > 1 {
                head = head
                    .child(div().flex_1())
                    .child(
                        Button::new("places-prev")
                            .outline()
                            .icon(ui::icon(Glyph::ChevronLeft))
                            .accessibility_label("上一页备份库")
                            .disabled(self.busy || self.place_page == 0)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.place_page = s.place_page.saturating_sub(1);
                                cx.notify()
                            })),
                    )
                    .child(ui::note(format!("{}/{}", self.place_page + 1, pages), cx))
                    .child(
                        Button::new("places-next")
                            .outline()
                            .icon(ui::icon(Glyph::ChevronRight))
                            .accessibility_label("下一页备份库")
                            .disabled(self.busy || self.place_page + 1 >= pages)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.place_page = (s.place_page + 1).min(pages - 1);
                                cx.notify()
                            })),
                    );
            }
            d = d.child(head);
            let mut locations = ui::column().gap_1();
            for (index, entry) in self
                .places
                .known
                .iter()
                .enumerate()
                .skip(self.place_page * PER_PAGE)
                .take(PER_PAGE)
            {
                let item = entry.clone();
                let path = crate::java::path_text(entry.path());
                let name = entry
                    .path()
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                let online = entry.available();
                let label = if online { "解锁" } else { "位置不可用" };
                locations = locations.child(
                    Button::new(SharedString::from(format!("known-history-{index}")))
                        .outline()
                        .h(px(62.))
                        .rounded(px(10.))
                        .w_full()
                        .px_3()
                        .justify_start()
                        .accessibility_label(format!("{label} · {path}"))
                        .tooltip(path.clone())
                        .disabled(self.busy || !online || self.fetching_places)
                        .child(
                            ui::row()
                                .w_full()
                                .gap_3()
                                .child(ui::icon(Glyph::ArchiveRestore).text_color(if online {
                                    t.primary
                                } else {
                                    t.muted_foreground
                                }))
                                .child(
                                    ui::column()
                                        .gap_0()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .w_full()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(name),
                                        )
                                        .child(
                                            ui::note(ui::short_path(&path), cx).w_full().truncate(),
                                        ),
                                )
                                .child(ui::note(label, cx))
                                .when(online, |d| d.child(ui::icon(Glyph::ChevronRight))),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.choose_place(Some(item.clone()), w, cx)
                        })),
                )
            }
            d = d.child(locations);
            if self.places.known.iter().any(|v| !v.available()) {
                d = d.child(ui::note(
                    "有备份位置不可用。接回原磁盘后刷新，或手动选择移动后的文件夹。",
                    cx,
                ))
            }
        } else if self.fetching_places {
            d = d.child(ui::note("正在读取已知备份位置…", cx))
        } else if backup {
            d=d.child(ui::note("把世界存到单独的加密文件夹。第一次备份时，设置口令并选择位置，以后就能按日期找回进度。",cx));
        } else {
            d = d.child(
                ui::row()
                    .gap_4()
                    .py_2()
                    .child(
                        img(crate::art::island(2))
                            .size(px(84.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        ui::column()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(ui::section("找回以前的进度"))
                            .child(ui::note(
                                if self.external.server.is_some() {
                                    "打开 YLMCL 备份库，把需要的文件提取到服务器目录外。要回档，请使用服主端的备份与恢复。"
                                }else{
                                    "选一个备份时间，恢复成新存档。即使原游戏已移除，也能取回文件。"
                                },
                                cx,
                            )),
                    ),
            );
        }
        if let Some(e) = &self.places_error {
            d = d.child(ui::message(
                format!("已知位置暂时无法读取，仍可手动打开。{e}"),
                true,
                cx,
            ))
        }
        let open = Button::new("history-existing")
            .icon(ui::icon(Glyph::FolderOpen))
            .disabled(self.busy)
            .label(if has_places {
                "选择其他文件夹…"
            } else {
                "打开已有备份库…"
            })
            .tooltip("选择备份库本身，通常叫 YLMCL-History 或 YLMCL-Portable。选好后再输入口令。")
            .on_click(cx.listener(|s, _, _, cx| s.pick_folder(cx)));
        let create = self
            .action(Action::Create, "创建备份库", Glyph::Plus, cx)
            .disabled(self.busy || self.fetching_places);
        d = d.child(if backup && !has_places {
            row().child(create.primary()).child(open.outline())
        } else {
            row()
                .child(
                    open.when(!has_places, |b| b.primary())
                        .when(has_places, |b| b.outline()),
                )
                .child(create.outline())
        });
        if let Some(link) = self.backup_link(w, cx) {
            d = d.child(link)
        } else if !backup && self.external.server.is_none() {
            d = d.child(ui::note(
                if self.world.is_some() {
                    "单个世界的 ZIP 或文件夹可直接在「世界存档」里导入。"
                } else {
                    "要备份正在玩的世界，请打开游戏库里的那份游戏，进入「世界存档」并选择世界。"
                },
                cx,
            ))
        }
        d
    }
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut d = div()
            .id("history-body")
            .track_focus(&self.focus)
            .max_h(w.viewport_size().height * 0.71)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .gap_3()
            .px(px(2.))
            .py(px(2.));
        if self.confirm.is_none() && !self.managing && (!self.opening_existing || self.dropped) {
            d = d.child(self.source_tabs(cx));
        }
        if self.busy {
            d = d.child(
                ui::note(self.progress.unwrap_or("正在处理备份，请稍候…"), cx)
                    .id("history-busy")
                    .role(Role::Status),
            );
        }
        if let Some(msg) = &self.message {
            d = d.child(match msg {
                Ok(v) => ui::message(v.clone(), false, cx)
                    .id("history-done")
                    .role(Role::Status),
                Err(e) => ui::message(e.clone(), true, cx)
                    .id("history-error")
                    .role(Role::Alert),
            });
        }
        if let Some(path) = self.output.clone() {
            d = d.child(
                row()
                    .child(
                        Button::new("history-locate")
                            .outline()
                            .label("查看保存位置")
                            .icon(ui::icon(Glyph::FolderOpen))
                            .tooltip(crate::java::path_text(&path))
                            .on_click(move |_, _, cx| cx.reveal_path(&path)),
                    )
                    .child(
                        ui::note(crate::java::path_text(self.output.as_ref().unwrap()), cx)
                            .flex_1()
                            .truncate(),
                    ),
            )
        }
        if self.external.visible {
            return d.child(self.source_view(w, cx));
        }
        if let Some(a) = self.confirm {
            return self.confirmation(a, d, w, cx);
        }
        if self.opening_existing {
            return self.unlock(d, cx);
        }
        let (Some(c), Some(repo)) = (&self.catalog, &self.store) else {
            return self.landing(d, w, cx);
        };
        if self.managing
            && let Some(cycle) = &self.cycle
        {
            if !cycle.report.is_empty() {
                d = d.child(ui::note(cycle.report.clone(), cx))
            }
            return d.child(self.lifecycle(cycle, c, cx));
        }
        self.records(d, repo, c, w, cx)
    }
}
