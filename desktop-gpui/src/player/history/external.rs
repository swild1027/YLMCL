use super::*;
use gpui_kit::component::checkbox::Checkbox;
use history::external::{self as sources, Discovery, Provenance, Reference, Verified};

pub(super) struct Browser {
    pub server: Option<PathBuf>,
    pub visible: bool,
    show_repositories: bool,
    picker: Picker,
    _sub: Subscription,
    password: Entity<InputState>,
    found: Discovery,
    index: usize,
    verified: Option<Arc<Verified>>,
    confirmed: bool,
    associate: bool,
    page: usize,
}
impl Browser {
    pub fn new(server: Option<PathBuf>, w: &mut Window, cx: &mut Context<Panel>) -> Self {
        let picker = picker::new(w, cx);
        let sub = cx.subscribe(&picker, |s, _, e: &Confirm, cx| {
            if !s.busy
                && let Ok(idx) = e.0.parse::<usize>()
                && idx < s.external.found.items.len()
            {
                s.external.index = idx;
                s.external.reset();
                s.message = None;
                s.output = None;
                cx.notify();
            }
        });
        Self {
            visible: server.is_some(),
            show_repositories: false,
            server,
            picker,
            _sub: sub,
            password: Self::secret(w, cx),
            found: Discovery::default(),
            index: 0,
            verified: None,
            confirmed: false,
            associate: false,
            page: 0,
        }
    }
    fn secret(w: &mut Window, cx: &mut App) -> Entity<InputState> {
        cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("外部 Restic 口令")
                .masked(true)
        })
    }
    pub(super) fn clear_secret(&mut self, w: &mut Window, cx: &mut App) {
        self.password = Self::secret(w, cx);
    }
    fn reset(&mut self) {
        self.verified = None;
        self.confirmed = false;
        self.associate = false;
        self.page = 0;
    }
    fn replace(&mut self, found: Discovery) {
        self.reset();
        self.index = 0;
        self.found = found;
    }
    fn item(&self) -> Option<&Reference> {
        self.found.items.get(self.index)
    }
}
#[derive(Clone, Copy)]
enum Op {
    Scan,
    Choose,
    File,
    Folder,
    Git,
    Restic,
    Inspect,
    Extract,
    Receive,
}
enum Reply {
    Found(Discovery),
    Verified(Arc<Verified>),
    Saved(Catalog, String),
    Output(PathBuf),
    Cancel,
}
pub(super) fn outside_server(
    server: &Option<PathBuf>,
    path: &std::path::Path,
) -> Result<(), String> {
    if let Some(root) = server {
        let src = root.canonicalize().map_err(|e| e.to_string())?;
        let dest = path
            .parent()
            .ok_or("目标目录无效")?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if dest.starts_with(src) {
            return Err("请在服务端目录外选择位置".into());
        }
    }
    Ok(())
}
pub(super) fn details(p: &Provenance) -> String {
    let stamp = p
        .reported_ms
        .and_then(|t| i64::try_from(t).ok())
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|v| {
            v.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "未知".into());
    format!(
        "{} · 来源时间 {} · {} · {} 个世界，世界外 {} 个文件\n{}。实际保护范围以归档成员为准，原运行环境未知。",
        p.producer,
        stamp,
        p.producer_world.as_deref().unwrap_or("无来源世界标识"),
        p.roots.len(),
        p.outside,
        p.completion
    )
}
impl Panel {
    fn show_external(&mut self, external: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.external.visible == external {
            return;
        }
        // Native keyboard activation leaves focus on the tab itself. A
        // pointer switch must instead release any hidden password input.
        if !w.last_input_was_keyboard() {
            self.focus.focus(w, cx);
        }
        self.external.visible = external;
        self.reset_feedback();
        self.external.confirmed = false;
        self.external.associate = false;
        cx.notify()
    }
    pub(super) fn source_tabs(&self, cx: &Context<Self>) -> Div {
        let mut tabs = row();
        for (external, label) in [(false, "自主历史库"), (true, "外部来源")] {
            tabs = tabs.child(
                crate::ui::tab(
                    label,
                    if external {
                        "其他工具的备份"
                    } else {
                        "YLMCL 备份"
                    },
                    if external {
                        assets::IconName::FolderOpen
                    } else {
                        assets::IconName::ArchiveRestore
                    },
                    self.external.visible == external,
                    cx,
                )
                .tooltip(if external {
                    "从压缩包、文件夹、Git 或 Restic 取回世界"
                } else {
                    "打开自己的加密备份库，查看和提取备份"
                })
                .disabled(self.busy)
                .on_click(cx.listener(move |s, _, w, cx| s.show_external(external, w, cx))),
            );
        }
        tabs
    }
    pub(super) fn review_dropped(
        &mut self,
        path: PathBuf,
        kind: ylmcl_app::intake::Kind,
        cx: &mut Context<Self>,
    ) {
        self.external.visible = true;
        self.external.show_repositories = kind == ylmcl_app::intake::Kind::Git;
        let op = match kind {
            ylmcl_app::intake::Kind::Folder => Op::Folder,
            ylmcl_app::intake::Kind::Git => Op::Git,
            _ => Op::File,
        };
        self.external_source(op, Some(path), cx)
    }
    fn external_op(&mut self, op: Op, cx: &mut Context<Self>) {
        let supplied = if matches!(op, Op::Restic) {
            self.incoming_repository.clone()
        } else {
            None
        };
        self.external_source(op, supplied, cx)
    }
    fn external_source(&mut self, op: Op, supplied: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let prompt = match op {
            Op::File => Some("选择备份归档"),
            Op::Folder => Some("选择一份已完成的备份目录"),
            Op::Choose => Some("选择游戏或备份集合目录"),
            Op::Git => Some("选择世界或本地 Git 仓库"),
            Op::Restic => Some("选择本地 Restic 仓库"),
            Op::Extract => Some("选择父目录，将新建 Recovered-Archive"),
            _ => None,
        };
        let choose = prompt.map(|text| {
            crate::intake::select(
                cx,
                supplied,
                PathPromptOptions {
                    files: matches!(op, Op::File),
                    directories: !matches!(op, Op::File),
                    multiple: false,
                    prompt: Some(text.into()),
                },
            )
        });
        let server = self.external.server.clone();
        let id = self.world.as_ref().map(|t| t.game.id.clone());
        let service = self.svc.clone();
        let files = self.files.clone();
        let item = self.external.item().cloned();
        let verified = self.external.verified.clone();
        let repo = self.store.clone();
        let parent = if self.external.associate {
            self.visible_point().cloned()
        } else {
            None
        };
        let pw = self.external.password.read(cx).value().to_string();
        let approved = self.external.confirmed;
        self.busy = true;
        self.progress = Some(match op {
            Op::Scan | Op::Choose => "正在查找已经保存的备份…",
            Op::File | Op::Folder | Op::Git | Op::Restic => "正在读取备份来源…",
            Op::Inspect => "正在核对文件和世界信息…",
            Op::Extract => "正在提取并检查备份…",
            Op::Receive => "正在保存到备份库并核对内容…",
        });
        self.message = None;
        self.output = None;
        if matches!(op, Op::Inspect) {
            self.external.reset()
        }
        cx.spawn(async move |view, cx| {
            let result = async move {
                let mut path = PathBuf::new();
                if let Some(rx) = choose {
                    let Some(p) = rx.await?.and_then(|v| v.into_iter().next()) else {
                        return Ok(Reply::Cancel);
                    };
                    path = p;
                }
                files
                    .run(move || -> Result<Reply, String> {
                        let items = match op {
                            Op::Scan | Op::Choose => {
                                if matches!(op, Op::Scan) {
                                    path = if let Some(p) = server {
                                        p
                                    } else {
                                        service
                                            .instance_directories(&id.ok_or("请选择实例")?)
                                            .map_err(|e| e.message)?
                                            .writable_dir
                                    };
                                    return sources::discover_environment(&path).map(Reply::Found);
                                }
                                return sources::discover(&path).map(Reply::Found);
                            }
                            Op::File | Op::Folder => vec![Reference::archive(&path)?],
                            Op::Git => sources::git(&path)?,
                            Op::Restic => sources::restic(&path, &pw)?,
                            Op::Inspect => {
                                return Ok(Reply::Verified(Arc::new(
                                    item.ok_or("未选择来源")?.inspect(&pw)?,
                                )));
                            }
                            Op::Extract => {
                                let out = path.join("Recovered-Archive");
                                outside_server(&server, &out)?;
                                verified.ok_or("请先验证")?.export(&out, &pw)?;
                                return Ok(Reply::Output(out));
                            }
                            Op::Receive => {
                                if !approved {
                                    return Err("请先确认归档范围".into());
                                }
                                let store = repo.ok_or("请先打开 YLMCL 备份库")?;
                                outside_server(&server, store.path())?;
                                return store
                                    .ingest_with_event(
                                        verified.as_deref().ok_or("请先检查备份")?,
                                        parent.as_ref(),
                                    )
                                    .map(|(catalog, event)| Reply::Saved(catalog, event));
                            }
                        };
                        Ok(Reply::Found(Discovery {
                            items,
                            signals: vec![],
                        }))
                    })
                    .await?
            }
            .await;
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                s.progress = None;
                if !matches!(result, Ok(Reply::Cancel)) {
                    s.top()
                }
                match result {
                    Err(e) => {
                        if matches!(
                            op,
                            Op::Scan | Op::Choose | Op::File | Op::Folder | Op::Git | Op::Restic
                        ) {
                            // A failed replacement must not leave a previously verified
                            // archive looking like the one the player just chose.
                            s.external.replace(Discovery::default());
                        }
                        s.message = Some(Err(e))
                    }
                    Ok(Reply::Found(d)) => {
                        if d.items.is_empty() {
                            s.message = Some(Ok(
                                "这里没有找到可读取的备份。可以直接选择压缩包或备份文件夹。".into(),
                            ));
                        }
                        s.external.replace(d);
                    }
                    Ok(Reply::Verified(v)) => s.external.verified = Some(v),
                    Ok(Reply::Saved(c, event)) => {
                        s.select_saved(c, event, cx);
                        s.external.visible = false;
                        s.external.confirmed = false;
                        s.external.associate = false;
                        s.message =
                            Some(Ok("备份已存入 YLMCL 并核对。原来的文件仍留在原处。".into()));
                    }
                    Ok(Reply::Output(p)) => {
                        s.output = Some(p);
                        s.message = Some(Ok(
                            "已在新文件夹中提取并核对备份，原来的文件没有改动。".into()
                        ));
                    }
                    Ok(Reply::Cancel) => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn ext_button(&self, id: &'static str, op: Op, cx: &Context<Self>) -> Button {
        let (label, icon) = match op {
            Op::Scan if self.external.server.is_some() => ("在这个服务器中查找", Glyph::Search),
            Op::Scan => ("在这份游戏中查找", Glyph::Search),
            Op::Choose => ("搜索其他文件夹…", Glyph::FolderOpen),
            Op::File => ("打开压缩包…", Glyph::Archive),
            Op::Folder => ("打开单份备份文件夹…", Glyph::FolderInput),
            Op::Git => ("Git / FastBack…", Glyph::FolderOpen),
            Op::Restic => ("打开 Restic 库…", Glyph::FolderOpen),
            Op::Inspect => ("检查这份备份", Glyph::ShieldCheck),
            Op::Extract => ("提取到新文件夹…", Glyph::FolderInput),
            Op::Receive => ("存入 YLMCL 备份库", Glyph::Archive),
        };
        Button::new(id)
            .label(label)
            .icon(ui::icon(icon))
            .when(
                matches!(op, Op::Inspect) && self.external.verified.is_none()
                    || matches!(op, Op::Extract),
                |b| b.primary(),
            )
            .when(
                !matches!(op, Op::Inspect | Op::Extract)
                    || matches!(op, Op::Inspect) && self.external.verified.is_some(),
                |b| b.outline(),
            )
            .disabled(self.busy)
            .on_click(cx.listener(move |s, _, _, cx| s.external_op(op, cx)))
    }
    fn source_actions(&self, cx: &Context<Self>) -> Div {
        let server = self.external.server.is_some();
        let mut search = row();
        if self.world.is_some() || server {
            search = search.child(self.ext_button("查找当前环境", Op::Scan, cx));
        }
        search = search.child(self.ext_button("浏览备份集合…", Op::Choose, cx));
        let found = self.external.item().is_some();
        let chosen = self.incoming_repository.is_some();
        let expanded = self.external.show_repositories || chosen;
        let mut d = ui::column().gap_2();
        if !found && !chosen {
            d = d.child(
                ui::row()
                    .items_start()
                    .gap_3()
                    .child(
                        ui::panel(cx)
                            .p_3()
                            .flex_1()
                            .gap_2()
                            .child(ui::section("帮我找备份"))
                            .child(ui::note("查找其他工具生成的备份，不改动文件。", cx))
                            .child(search),
                    )
                    .child(
                        ui::panel(cx)
                            .p_3()
                            .flex_1()
                            .gap_2()
                            .child(ui::section("我有备份文件"))
                            .child(ui::note("选择一份已经保存完毕的备份。", cx))
                            .child(
                                row()
                                    .child(self.ext_button("选择归档…", Op::File, cx))
                                    .child(self.ext_button("选择备份目录…", Op::Folder, cx)),
                            ),
                    ),
            );
        } else if !chosen {
            d = d.child(
                search
                    .child(self.ext_button("选择归档…", Op::File, cx))
                    .child(self.ext_button("选择备份目录…", Op::Folder, cx)),
            );
        }
        if !chosen {
            d = d.child(
                row().child(
                    Button::new("more-backup-tools")
                        .outline()
                        .label("Git、FastBack 和 Restic")
                        .icon(ui::icon(if expanded {
                            Glyph::ChevronDown
                        } else {
                            Glyph::ChevronRight
                        }))
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.external.show_repositories = !s.external.show_repositories;
                            cx.notify()
                        })),
                ),
            );
        }
        if expanded {
            let mut controls = ui::row().gap_2();
            if !chosen {
                controls = controls.child(self.ext_button("Git / FastBack…", Op::Git, cx));
            } else if let Some(path) = &self.incoming_repository {
                d = d.child(ui::note(crate::java::path_text(path), cx))
            }
            d = d
                .child(
                    controls
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&self.external.password)
                                    .id("external-password")
                                    .aria_label("外部 Restic 口令")
                                    .disabled(self.busy),
                            ),
                        )
                        .child(self.ext_button("Restic 仓库…", Op::Restic, cx)),
                )
                .child(ui::note(
                    "只读取本机的仓库。检查和提取时，请保持来源不变。",
                    cx,
                ));
        }
        d
    }
    pub(super) fn source_view(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let b = &self.external;
        let mut d = self.source_actions(cx);
        for hint in b.found.signals.iter().take(8) {
            d = d.child(muted(hint.clone(), cx))
        }
        if b.found.signals.len() > 8 {
            d = d.child(muted(
                format!(
                    "另有 {} 条提示。选择更具体的文件夹可以缩小范围。",
                    b.found.signals.len() - 8
                ),
                cx,
            ))
        }
        let Some(item) = b.item() else { return d };
        picker::sync(
            &b.picker,
            b.found
                .items
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    Choice::new(
                        i.to_string(),
                        &r.label,
                        r.blocked.as_ref().unwrap_or(&r.hint),
                    )
                })
                .collect(),
            Some(&b.index.to_string()),
            w,
            cx,
        );
        d = d
            .child(
                Field::new(&b.picker)
                    .accessibility_label("可用的备份")
                    .disabled(self.busy),
            )
            .child(muted(
                format!("{} · {}", item.hint, crate::java::path_text(item.path())),
                cx,
            ));
        if let Some(why) = &item.blocked {
            return d.child(muted(why.clone(), cx));
        }
        let mut tools = row().child(
            self.ext_button("验证所选记录", Op::Inspect, cx)
                .tooltip("检查文件、大小和包含的世界。不会启动游戏，也不会覆盖现有存档。"),
        );
        if let Some(v) = &b.verified {
            tools = tools.child(self.ext_button("独立提取…", Op::Extract, cx));
            d = d
                .child(tools)
                .child(muted(details(v.proof()), cx))
                .child(format!(
                    "{} 个文件 · {} · {}。进入游戏前，请检查版本、模组和存档完整性。",
                    v.files(),
                    bytes(v.bytes()),
                    v.titles()
                        .iter()
                        .take(3)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" / ")
                ));
            for root in v.proof().roots.iter().take(4) {
                let name = if root.is_empty() { "根目录" } else { root };
                d = d.child(muted(format!("世界目录 · {name}"), cx));
            }
            if v.can_ingest() {
                if let Some(store) = &self.store {
                    d = d.child(muted(
                        format!(
                            "备份库位于 {}。会复制这份备份中的文件，跳过游戏会话锁。原件仍然占用空间。",
                            crate::java::path_text(store.path())
                        ),
                        cx,
                    ));
                    if let Some(p) = self.visible_point()
                        && v.proof().roots.len() == 1
                        && !matches!(&p.record.evidence,history::Evidence::ArchiveV1(meta) if meta.roots.len()!=1)
                    {
                        d = d.child(
                            Checkbox::new("associate-history")
                                .label(format!(
                                    "关联到「{}」在 {} 的进度，保留两份备份",
                                    p.record.origin.title,
                                    date(p)
                                ))
                                .disabled(self.busy)
                                .checked(b.associate)
                                .on_click(cx.listener(|s, on, _, cx| {
                                    s.external.associate = *on;
                                    s.external.confirmed = false;
                                    cx.notify()
                                })),
                        );
                    }
                    d = d
                        .child(
                            Checkbox::new("confirm-source")
                                .label(
                                    "我已核对来源，确认这是一份完整备份。它可能含有个人资料或仅有部分区块。",
                                )
                                .disabled(self.busy)
                                .checked(b.confirmed)
                                .on_click(cx.listener(|s, on, _, cx| {
                                    s.external.confirmed = *on;
                                    cx.notify()
                                })),
                        )
                        .child(
                            self.ext_button("独立收录", Op::Receive, cx)
                                .disabled(self.busy || !b.confirmed),
                        );
                } else {
                    d = d.child(
                        row()
                            .child(
                                Button::new("external-open-library")
                                    .outline()
                                    .label("打开 YLMCL 备份库")
                                    .icon(ui::icon(Glyph::Archive))
                                    .disabled(self.busy)
                                    .on_click(
                                        cx.listener(|s, _, w, cx| s.show_external(false, w, cx)),
                                    ),
                            )
                            .child(ui::note("打开后回到这里，就能把这份备份存进去。", cx)),
                    )
                }
            }
            let pages = v.examples().len().div_ceil(5);
            for name in v.examples().iter().skip(b.page * 5).take(5) {
                d = d.child(muted(name.clone(), cx))
            }
            if pages > 1 {
                d = d.child(
                    row()
                        .child(
                            Button::new("ext-prev")
                                .ghost()
                                .label("上一页")
                                .disabled(b.page == 0)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.external.page = s.external.page.saturating_sub(1);
                                    cx.notify()
                                })),
                        )
                        .child(muted(format!("{}/{pages}", b.page + 1), cx))
                        .child(
                            Button::new("ext-next")
                                .ghost()
                                .label("下一页")
                                .disabled(b.page + 1 >= pages)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.external.page += 1;
                                    cx.notify()
                                })),
                        ),
                )
            }
            d
        } else {
            d.child(tools.child(ui::note("先查看包含的世界和文件，再决定是否提取。", cx)))
        }
    }
}
