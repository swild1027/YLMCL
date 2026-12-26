use super::*;
fn category(s: &str) -> &str {
    CATEGORIES.iter().find(|x| x.0 == s).map_or(s, |x| x.1)
}
impl Archive {
    fn files_view(&self, cx: &Context<Self>) -> Div {
        let mut d = group(cx).child(title("备份里的文件")).child(
            row()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(Input::new(&self.q).aria_label("查找备份文件")),
                )
                .child(
                    div().w(px(170.)).h(px(34.)).child(
                        Field::new(&self.category)
                            .accessibility_label("文件类别")
                            .placeholder("全部文件"),
                    ),
                ),
        );
        if self.inventory_busy {
            d = d.child(quiet("正在筛选备份文件…", cx))
        }
        if let Some(e) = &self.inventory_error {
            d = d
                .child(div().text_color(cx.theme().danger).child(e.clone()))
                .child(
                    row().child(
                        Button::new("inventory-retry")
                            .ghost()
                            .label("重试读取文件")
                            .on_click(cx.listener(|s, _, w, cx| s.files(0, w, cx))),
                    ),
                )
        }
        if let Some(inv) = &self.inventory {
            d = d.child(quiet(format!("{} 个匹配文件", inv.total), cx));
            let count = inv.rows.len();
            if count > 0 {
                let members = uniform_list(
                    "backup-member-list",
                    count,
                    cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                        let Some(page) = &s.inventory else {
                            return Vec::new();
                        };
                        range
                            .filter_map(|ix| {
                                let f = page.rows.get(ix)?;
                                let path = f.path.clone();
                                Some(
                                    Button::new(SharedString::from(format!(
                                        "backup-file-{}",
                                        f.path
                                    )))
                                    .ghost()
                                    .w_full()
                                    .h(px(32.))
                                    .justify_start()
                                    .accessibility_label(format!("选择备份文件 {}", f.path))
                                    .when(s.member.as_ref() == Some(&f.path), |b| {
                                        b.bg(cx.theme().accent)
                                    })
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .child(f.path.clone()),
                                            )
                                            .child(quiet(category(&f.category).to_owned(), cx)),
                                    )
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.member = Some(path.clone());
                                        s.text = None;
                                        cx.notify()
                                    })),
                                )
                            })
                            .collect()
                    }),
                )
                .w_full()
                .h(px((count as f32 * 32.).min(228.)))
                .track_scroll(&self.member_scroll);
                d = d.child(members)
            } else {
                d = d.child(quiet(
                    if self.q.read(cx).value().trim().is_empty() {
                        "这个类别没有文件。"
                    } else {
                        "没有匹配的备份文件。"
                    },
                    cx,
                ))
            }
            if let Some(next) = inv.next {
                d = d.child(
                    row().child(
                        Button::new("more-members")
                            .ghost()
                            .label("再看 64 项")
                            .disabled(self.inventory_busy)
                            .on_click(cx.listener(move |s, _, w, cx| s.files(next, w, cx))),
                    ),
                )
            }
            if let Some(path) = &self.member {
                let is_text = std::path::Path::new(path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| {
                        matches!(
                            e.to_ascii_lowercase().as_str(),
                            "properties"
                                | "yml"
                                | "yaml"
                                | "json"
                                | "txt"
                                | "toml"
                                | "conf"
                                | "cfg"
                                | "log"
                                | "md"
                        )
                    });
                d = d
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(path.clone()))
                    .children(
                        inv.rows
                            .iter()
                            .find(|f| &f.path == path)
                            .map(|f| quiet(format!("SHA-256　{}", f.sha256), cx)),
                    )
                    .child(quiet("另存保持原文件名，不覆盖同名文件，不改原服。", cx))
                    .child(
                        row()
                            .when(is_text, |d| {
                                d.child(
                                    Button::new("member-text")
                                        .ghost()
                                        .label(if self.text.is_some() {
                                            "收起文本"
                                        } else {
                                            "预览文本"
                                        })
                                        .on_click(cx.listener(|s, _, _, cx| s.preview_file(cx))),
                                )
                            })
                            .child(
                                Button::new("save-member")
                                    .outline()
                                    .label("另存一份…")
                                    .disabled(self.writing)
                                    .on_click(cx.listener(|s, _, w, cx| s.save_file(w, cx))),
                            ),
                    )
                    .children(self.text.clone().map(|s| {
                        div()
                            .id("backup-preview-text")
                            .max_h(px(175.))
                            .overflow_y_scroll()
                            .text_sm()
                            .font_family("Consolas")
                            .child(s)
                    }));
            }
        }
        d
    }
    fn detail(&self, b: &Backup, w: &Window, cx: &Context<Self>) -> Div {
        let locked = self.writing || self.loading;
        let id = b.id.clone();
        let full = b.full();
        let restore = b.clone();
        let linked = b.id.clone();
        let narrow = w.viewport_size().width < px(1080.)
            || self.items.as_ref().is_some_and(|list| list.len() == 1);
        let mut d = crate::ui::column()
            .gap_3()
            .when(narrow, |d| d.w_full())
            .when(!narrow, |d| d.flex_1())
            .child(
                crate::ui::row()
                    .w_full()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        crate::ui::column()
                            .flex_1()
                            .gap_1()
                            .child(title(moment(b.created_at)))
                            .child(quiet(
                                format!(
                                    "{} · {} · {} 个文件",
                                    b.scope(),
                                    trigger(b.trigger.as_deref()),
                                    b.count
                                ),
                                cx,
                            )),
                    )
                    .child(
                        Button::new("backup-handoff")
                            .ghost()
                            .icon(crate::ui::icon(gpui_kit::assets::IconName::NotebookPen))
                            .label("交班跟进")
                            .tooltip("在交班记录里跟进这份备份。")
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.b.handoff(json!({"kind":"backup","id":linked}), w, cx)
                            })),
                    )
                    .child(
                        Button::new("restore-scoped")
                            .outline()
                            .label("选择恢复内容…")
                            .accessibility_label(format!("恢复到「{}」…", self.b.caption))
                            .tooltip(format!(
                                "先核对恢复范围，再决定是否恢复到「{}」。需保存并停服。",
                                self.b.caption
                            ))
                            .disabled(locked || !self.stopped(cx))
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.restore(restore.clone(), w, cx)),
                            ),
                    ),
            );
        if full {
            d = d.child(
                self.trials
                    .button("show-trials", "测试副本", w, cx)
                    .tooltip("从当前整服备份建立离线副本，或查看之前创建的副本。")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.trials.toggle(cx.reduce_motion());
                        if s.trials.open() {
                            s.read_copies(cx)
                        }
                        cx.notify()
                    })),
            );
        } else {
            d = d.child(quiet(
                "仅含恢复前被替换的配置与 Mod，不含世界和整服环境。",
                cx,
            ));
        }
        if full && self.trials.open() {
            let t = cx.theme();
            d=d.child(crate::ui::panel(cx).p_4().gap_3()
                .child(crate::ui::row()
                    .child(crate::ui::icon(gpui_kit::assets::IconName::Box).text_color(t.primary))
                    .child(title("创建独立测试服"))
                    .child(crate::ui::explain("trial-from-backup","测试副本",
                        "用这份备份建立离线副本，不会覆盖原服务器。",
                        "副本继承当前的客户端关联和可读取的服主声明，随后独立维护。插件可能仍会连接外部数据库，启动前须核对隔离。",cx)))
                .child(quiet(format!("来自「{}」· {} 的备份。创建后由你决定何时启动。",self.b.caption,moment(b.created_at)),cx))
                .child(crate::ui::row().items_end().gap_3()
                    .child(crate::ui::column().flex_1().gap_1()
                        .child(quiet("副本位置",cx))
                        .child(Input::new(&self.copy_root).id("trial-directory").aria_label("副本的新目录").disabled(locked)))
                    .child(crate::ui::column().w(px(124.)).gap_1()
                        .child(quiet("本机端口",cx))
                        .child(Input::new(&self.copy_port).id("trial-port").aria_label("测试服端口").disabled(locked)))
                    .child(Button::new("create-trial").primary().label("创建测试副本").disabled(locked)
                        .on_click(cx.listener(|s,_,w,cx|s.make_copy(w,cx)))))
                .children(self.copy_notice.as_ref().map(|notice|crate::ui::message(match notice{
                    Ok(msg)|Err(msg)=>msg.clone()},notice.is_err(),cx))));
            if let Some(r) = &self.copies {
                match r {
                    Ok(rows) => {
                        for c in rows {
                            let key = c.id.clone();
                            let state =
                                if c.run.as_ref().is_some_and(|r| r.checked_in_game.is_some()) {
                                    "服主已在游戏中核对"
                                } else if c.run.as_ref().is_some_and(|r| r.ready_at.is_some()) {
                                    "服务端曾报告就绪"
                                } else if c.run.is_some() {
                                    "曾发起启动"
                                } else {
                                    "已准备，尚未启动"
                                };
                            let name = crate::server::display_server_name(&c.name, &c.root);
                            let source = crate::server::display_path(&c.root).to_owned();
                            d =
                                d.child(
                                    crate::ui::row()
                                        .w_full()
                                        .gap_3()
                                        .child(
                                            crate::ui::icon(gpui_kit::assets::IconName::Layers)
                                                .text_color(t.muted_foreground),
                                        )
                                        .child(
                                            crate::ui::column()
                                                .flex_1()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .truncate()
                                                        .child(name.clone()),
                                                )
                                                .child(quiet(state, cx)),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "open-trial-{}",
                                                c.id
                                            )))
                                            .outline()
                                            .label("打开副本")
                                            .accessibility_label(format!("打开 {name}"))
                                            .tooltip(format!("{}\n{source}", c.name))
                                            .disabled(locked)
                                            .on_click(cx.listener(move |s, _, _, cx| {
                                                let o = s.owner.clone();
                                                let key = key.clone();
                                                cx.defer(move |cx| {
                                                    let _ = o.update(cx, |w, cx| {
                                                        w.reload_fleet(Some(key), cx)
                                                    });
                                                });
                                            })),
                                        ),
                                );
                        }
                    }
                    Err(e) => d = d.child(crate::ui::message(e.clone(), true, cx)),
                }
            }
        }
        d = d.child(
            self.extract
                .button(
                    "extract-full",
                    if full {
                        "完整提取到新目录…"
                    } else {
                        "提取留底文件…"
                    },
                    w,
                    cx,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.extract.toggle(cx.reduce_motion());
                    cx.notify()
                })),
        );
        if self.extract.open() {
            d = d
                .child(quiet("另存本份备份中的文件，不会覆盖或启动服务器。", cx))
                .child(Input::new(&self.destination).aria_label("提取的新目录"))
                .child(
                    row().child(
                        Button::new("extract-backup")
                            .outline()
                            .label("恢复到新目录")
                            .disabled(locked)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                let dest = s.destination.read(cx).value().trim().to_owned();
                                if dest.is_empty() {
                                    s.notice = Some(Err("请输入未占用的新目录。".into()));
                                    cx.notify();
                                    return;
                                }
                                s.mutate(
                                    "restore",
                                    json!({"backupId":id,"destination":dest,"requestId":intent()}),
                                    "已提取所选备份中的文件。原服未改动。",
                                    w,
                                    cx,
                                )
                            })),
                    ),
                )
        }
        d.child(self.files_view(cx))
            .child(self.materials_view(w, cx))
    }
}
impl Render for Archive {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = group(cx)
            .child(
                row().justify_between().child(row().child(title("整服快照"))
                    .child(crate::ui::explain("archive-scope","整服备份","保留服务端目录中的程序、配置和世界。需要先正常停服。","只想保存世界进度时，可选择世界回退点。外部数据库不在目录内，需要另外备份。",cx))).child(
                    row()
                        .child(
                            Button::new("server-external-history")
                                .outline()
                                .label("世界备份…")
                                .tooltip("查看其他工具或 YLMCL 保存的世界，提取到新文件夹。不会替换服务器里的文件。")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    if let Some(owner) = s.owner.upgrade() {
                                        let workspace = owner.read(cx);
                                        if let Some(server) = workspace
                                            .selected_row()
                                            .filter(|r| r.id == s.b.id && r.provider.is_none())
                                        {
                                            crate::player::history::open_server(
                                                workspace.service.clone(),
                                                crate::file_work::FileWork::Tokio(s.b.rt.clone()),
                                                PathBuf::from(&server.root),
                                                w,
                                                cx,
                                            );
                                        }
                                    }
                                })),
                        )
                        .child(
                            Button::new("refresh-backups")
                                .ghost()
                                .label("刷新备份")
                                .disabled(self.writing || self.loading)
                                .on_click(cx.listener(|s, _, w, cx| s.load(w, cx))),
                        )
                        .child(
                            Button::new("create-backup")
                                .primary()
                                .label("创建备份")
                                .disabled(
                                    !self.stopped(cx)
                                        || self.writing
                                        || self.loading
                                        || self.items.is_none(),
                                )
                                .on_click(cx.listener(|s, _, w, cx| {
                                    if s.stopped(cx) {
                                        s.mutate(
                                            "backup",
                                            json!({"requestId":intent()}),
                                            "整服备份已完成。",
                                            w,
                                            cx,
                                        )
                                    }
                                })),
                        ),
                ),
            )
            .child(quiet(
                if self.stopped(cx) {
                    "若用其他工具开服，请先在那里正常停服。仅保存服务端目录，外层管理器和外部数据库需单独备份。"
                } else {
                    "请先保存并停服，再创建整服备份。已有快照仍可查看。"
                },
                cx,
            ))
            .child(message(&self.notice, cx));
        let Some(items) = &self.items else {
            return body.child(
                self.load_error
                    .clone()
                    .unwrap_or_else(|| "正在读取备份…".into()),
            );
        };
        if items.is_empty() {
            return body
                .child(
                    crate::ui::panel(cx)
                        .p_4()
                        .child(title("还没有整服备份"))
                        .child(quiet(
                            "第一次备份完成后，可以在这里检查文件范围，再决定要不要恢复。",
                            cx,
                        )),
                )
                .child(self.bookmark_view(w, cx));
        }
        if let [only] = items.as_slice()
            && self.selected.as_ref() == Some(&only.id)
        {
            return body
                .child(self.detail(only, w, cx))
                .child(self.bookmark_view(w, cx));
        }
        body = body.child(quiet(format!("备份记录 · {} 份", items.len()), cx));
        let mut timeline = div()
            .id("backup-timeline")
            .max_h(px(340.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1();
        for (ix, b) in items.iter().enumerate() {
            let key = b.id.clone();
            timeline = timeline.child(
                Button::new(("backup", ix))
                    .ghost()
                    .flex_shrink_0()
                    .w_full()
                    .h(px(54.))
                    .justify_start()
                    .accessibility_label(format!("选择备份 {} · {}", moment(b.created_at), b.id))
                    .tooltip(format!(
                        "{}\n{} · {} 个文件\n备份编号  {}",
                        moment(b.created_at),
                        b.scope(),
                        b.count,
                        b.id
                    ))
                    .when(self.selected.as_ref() == Some(&b.id), |b| {
                        b.bg(cx.theme().accent)
                    })
                    .child(
                        crate::ui::column()
                            .w_full()
                            .items_start()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(moment(b.created_at)),
                            )
                            .child(
                                quiet(
                                    format!(
                                        "{} · {} 个文件",
                                        trigger(b.trigger.as_deref()),
                                        b.count
                                    ),
                                    cx,
                                )
                                .truncate(),
                            ),
                    )
                    .disabled(self.writing)
                    .on_click(cx.listener(move |s, _, w, cx| s.select(key.clone(), w, cx))),
            )
        }
        let narrow = w.viewport_size().width < px(1080.);
        body = body.child(
            div()
                .w_full()
                .flex()
                .items_start()
                .gap_4()
                .when(narrow, |d| d.flex_col())
                .child(
                    timeline
                        .when(narrow, |d| d.w_full().max_h(px(160.)))
                        .when(!narrow, |d| d.w(px(207.)).flex_shrink_0()),
                )
                .child(
                    if let Some(b) = items.iter().find(|b| Some(&b.id) == self.selected.as_ref()) {
                        self.detail(b, w, cx)
                    } else {
                        quiet("原先选择的备份已不在时间轴中，请重新选择。", cx)
                    },
                ),
        );
        body.child(self.bookmark_view(w, cx))
    }
}
