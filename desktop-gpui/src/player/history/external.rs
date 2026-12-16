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
    Saved(Catalog),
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
    pub(super) fn source_tabs(&self, cx: &Context<Self>) -> Div {
        let mut tabs = row();
        for (external, label) in [(false, "自主历史库"), (true, "外部来源")] {
            tabs = tabs.child(
                crate::ui::tab(
                    label,
                    if external {
                        "外部来源"
                    } else {
                        "我的历史库"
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
                    "浏览第三方备份或只读来源，按需取回或收录"
                } else {
                    "打开自己的离线历史库，保存或恢复世界"
                })
                .disabled(self.busy)
                .on_click(cx.listener(move |s, _, w, cx| {
                    if s.external.visible != external {
                        s.focus.focus(w, cx);
                    }
                    s.external.visible = external;
                    s.output = None;
                    s.message = None;
                    s.external.confirmed = false;
                    s.external.associate = false;
                    cx.notify()
                })),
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
        let id = self.world.as_ref().map(|t| t.0.clone());
        let service = self.svc.clone();
        let files = self.files.clone();
        let item = self.external.item().cloned();
        let verified = self.external.verified.clone();
        let repo = self.store.clone();
        let parent = if self.external.associate {
            self.current().cloned()
        } else {
            None
        };
        let pw = self.external.password.read(cx).value().to_string();
        let approved = self.external.confirmed;
        self.busy = true;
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
                                let store = repo.ok_or("请先打开独立历史库")?;
                                outside_server(&server, store.path())?;
                                return store
                                    .ingest(verified.as_deref().ok_or("请先核验")?, parent.as_ref())
                                    .map(Reply::Saved);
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
                match result {
                    Err(e) => s.message = Some(Err(e)),
                    Ok(Reply::Found(d)) => {
                        s.external.reset();
                        s.external.index = 0;
                        s.message = Some(Ok(format!(
                            "发现 {} 条外部记录，未收录到本地仓库。",
                            d.items.len()
                        )));
                        s.external.found = d;
                    }
                    Ok(Reply::Verified(v)) => s.external.verified = Some(v),
                    Ok(Reply::Saved(c)) => {
                        s.select(c);
                        s.external.visible = false;
                        s.external.confirmed = false;
                        s.message = Some(Ok("已独立收录并读回复核。原归档未改动。".into()));
                    }
                    Ok(Reply::Output(p)) => {
                        s.output = Some(p);
                        s.message = Some(Ok("已独立提取并核对内容。".into()));
                    }
                    Ok(Reply::Cancel) => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn ext_button(&self, label: &'static str, op: Op, cx: &Context<Self>) -> Button {
        Button::new(label)
            .outline()
            .label(label)
            .disabled(self.busy)
            .on_click(cx.listener(move |s, _, _, cx| s.external_op(op, cx)))
    }
    pub(super) fn source_view(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let b = &self.external;
        let mut actions = row();
        if self.world.is_some() || b.server.is_some() {
            actions = actions.child(self.ext_button("查找当前环境", Op::Scan, cx))
        }
        actions = actions
            .child(self.ext_button("浏览备份集合…", Op::Choose, cx))
            .child(self.ext_button("选择归档…", Op::File, cx))
            .child(self.ext_button("选择备份目录…", Op::Folder, cx));
        let selected_repository = self.incoming_repository.is_some();
        let expanded = b.show_repositories || selected_repository;
        let mut d = div().flex().flex_col().gap_2().child(actions).child(muted(
            "只读查找，不会触发保存。请选已完成的备份，并先核对内容和来源。",
            cx,
        ));
        if !selected_repository {
            d = d.child(
                row().child(
                    Button::new("more-backup-tools")
                        .ghost()
                        .label(if expanded {
                            "收起仓库工具"
                        } else {
                            "Git、FastBack 和 Restic…"
                        })
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.external.show_repositories = !s.external.show_repositories;
                            cx.notify()
                        })),
                ),
            );
        }
        if expanded {
            let repository_actions = row()
                .child(self.ext_button("Git / FastBack…", Op::Git, cx))
                .child(
                    div().flex_1().child(
                        Input::new(&b.password)
                            .id("external-password")
                            .aria_label("外部 Restic 口令")
                            .disabled(self.busy),
                    ),
                )
                .child(self.ext_button("Restic 仓库…", Op::Restic, cx));
            d = d.child(repository_actions).child(muted(
                "Git 和 Restic 只读取本机已有的内容。请勿在操作中移动或整理来源。",
                cx,
            ));
        }
        for hint in b.found.signals.iter().take(8) {
            d = d.child(muted(hint.clone(), cx))
        }
        if b.found.signals.len() > 8 {
            d = d.child(muted(
                format!(
                    "另有 {} 条线索，请缩小搜索目录。",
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
                    .accessibility_label("外部历史记录")
                    .disabled(self.busy),
            )
            .child(muted(
                format!("外部引用 · {} · {}", item.hint, item.path().display()),
                cx,
            ));
        if let Some(why) = &item.blocked {
            return d.child(muted(why.clone(), cx));
        }
        let mut tools = row().child(self.ext_button("验证所选记录", Op::Inspect, cx));
        if let Some(v) = &b.verified {
            tools = tools.child(self.ext_button("独立提取…", Op::Extract, cx));
            d = d
                .child(tools)
                .child(muted(details(v.proof()), cx))
                .child(format!(
                    "{} 个文件 · {} · {} · 尚未证明游戏一致性",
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
                            "目标：{}。将收录所有普通资料（不含会话锁），外部原件仍占空间。收录后请使用 5C-2B 或更新版本读取此库。",
                            store.path().display()
                        ),
                        cx,
                    ));
                    if let Some(p) = self.current()
                        && v.proof().roots.len() == 1
                        && !matches!(&p.record.evidence,history::Evidence::ArchiveV1(meta) if meta.roots.len()!=1)
                    {
                        d = d.child(
                            Checkbox::new("associate-history")
                                .label(format!(
                                    "关联到「{}」的独立分支 · {}",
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
                                    "已确认来源与范围，非增量片段。可能包含私人资料或仅部分区块。",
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
                    d = d.child(muted(
                        "需要长期去重保存时，请先在自主历史库中打开或新建仓库，再返回此页。",
                        cx,
                    ))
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
            d.child(tools)
        }
    }
}
