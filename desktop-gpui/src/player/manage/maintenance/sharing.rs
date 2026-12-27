//! Instance storage desk. Backend reports own eligibility, byte accounting,
//! file identity, and retirement progress.
use super::*;
use super::selection::SharingWork;
use crate::picker::{self, Choice, Confirm, Field, Picker};
use gpui_kit::component::Disableable;
use gpui_kit::component::checkbox::Checkbox;
use std::collections::BTreeSet;
use ylmcl_app::{SharingAction, SharingOverview, SharingPreview, SharingReport, SharingState};

pub(super) struct Panel {
    entries: Vec<(InstanceSummary, String)>,
    copy: Option<Arc<ylmcl_app::saves::ManagedCopy>>,
    expanded: bool,
    copy_page: usize,
    games: Option<(Picker, Subscription)>,
    target: Target,
    peers: Picker,
    files: Picker,
    _subscriptions: [Subscription; 2],
    peer: Option<String>,
    file: Option<String>,
    overview: Option<SharingOverview>,
    preview: Option<SharingPreview>,
    chosen: BTreeSet<String>,
    page: usize,
    busy: bool,
    writing: bool,
    leaving: bool,
    pause: bool,
    link_work: Option<Entity<SharingWork>>,
    confirm: Option<Confirmation>,
    notice: Option<String>,
    error: Option<String>,
}

#[derive(Clone, Copy)]
enum Confirmation {
    Leave,
    Repair,
    StopAll,
}

impl Panel {
    pub(super) fn new(target: Target, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let peers = picker::new(w, cx);
        let files = picker::new(w, cx);
        let peer_sub = cx.subscribe(&peers, |s: &mut Self, _, event: &Confirm, cx| {
            if !s.busy {
                s.peer = Some(event.0.clone());
                s.preview = None;
                s.confirm = None;
                s.chosen.clear();
                s.page = 0;
                s.notice = None;
                s.error = None;
                if s.local_pair() {
                    cx.notify();
                } else {
                    s.preview(cx);
                }
            }
        });
        let file_sub = cx.subscribe(&files, |s: &mut Self, _, event: &Confirm, cx| {
            if !s.busy {
                s.file = Some(event.0.clone());
                s.confirm = None;
                cx.notify();
            }
        });
        let mut panel = Self {
            entries: Vec::new(),
            copy: None,
            expanded: false,
            copy_page: 0,
            games: None,
            target,
            peers,
            files,
            _subscriptions: [peer_sub, file_sub],
            peer: None,
            file: None,
            overview: None,
            preview: None,
            chosen: BTreeSet::new(),
            page: 0,
            busy: false,
            writing: false,
            leaving: false,
            pause: false,
            link_work:None,
            confirm: None,
            notice: None,
            error: None,
        };
        panel.refresh(cx);
        panel
    }

    pub(super) fn with_games(
        target: Target,
        rows: Arc<Vec<crate::player::Row>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let games = picker::new(w, cx);
        let entries = rows
            .iter()
            .map(|r| (r.instance.clone(), r.display_name()))
            .collect::<Vec<_>>();
        let choices = Self::game_choices(&entries, None);
        picker::sync(&games, choices, Some(&target.instance.id), w, cx);
        let sub = cx.subscribe(&games, move |s: &mut Self, _, event: &Confirm, cx| {
            if s.busy || s.target.instance.id == event.0 {
                return;
            }
            let Some((row, _)) = s.entries.iter().find(|(r, _)| r.id == event.0) else {
                return;
            };
            s.target.instance = row.clone();
            s.overview = None;
            s.file = None;
            s.refresh(cx);
        });
        let mut panel = Self::new(target, w, cx);
        panel.entries = entries;
        panel.games = Some((games, sub));
        panel
    }

    fn prepare_copy(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.copy_page = 0;
        self.error = None;
        self.notice = Some("正在读取版本依赖、核对文件并计算空间…".into());
        let t = self.target.clone();
        let job = t.files.run(move || {
            t.app
                .review_managed_copy(&t.instance.id)
                .map_err(|e| e.message)
        });
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                s.notice = None;
                match result {
                    Ok(copy) => s.copy = Some(Arc::new(copy)),
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn create_copy(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(copy) = self.copy.clone() else {
            return;
        };
        self.busy = true;
        self.writing = true;
        self.error = None;
        self.notice = Some("正在单独复制和校验文件，请稍候…".into());
        let t = self.target.clone();
        let w = t.window;
        let job = t
            .files
            .run(move || t.app.create_managed_copy(&copy).map_err(|e| e.message));
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = w.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| {
                    s.busy = false;
                    s.writing = false;
                    s.copy = None;
                    s.notice = None;
                    s.expanded = false;
                    match result {
                        Ok(row) => {
                            if let Some(d) = s.target.desktop.upgrade() {
                                d.update(cx, |d, _| d.refresh_after_copy());
                            }
                            s.entries.push((row.clone(), row.name.clone()));
                            s.target.instance = row;
                            s.overview = None;
                            s.file = None;
                            if let Some((games, _)) = &s.games {
                                picker::sync(
                                    games,
                                    Self::game_choices(&s.entries, None),
                                    Some(&s.target.instance.id),
                                    w,
                                    cx,
                                );
                            }
                            s.refresh(cx);
                            s.notice =
                                Some("已创建独立副本，原游戏未改动。还没有启用硬链接。".into());
                        }
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }

    fn game_choices(
        entries: &[(InstanceSummary, String)],
        checked: Option<&SharingOverview>,
    ) -> Vec<Choice> {
        entries
            .iter()
            .map(|(row, label)| {
                let kind = if row.id.starts_with("local-") {
                    match checked {
                        None => "原目录",
                        Some(v) if v.comparable.contains(&row.id) => "可原地对比",
                        Some(_) => "不能原地对比",
                    }
                } else if row.id.starts_with("copy-i-") {
                    "受管副本"
                } else {
                    "核对共享条件"
                };
                Choice::new(
                    &row.id,
                    label.clone(),
                    format!(
                        "{} · {} · {}",
                        kind,
                        crate::player::subtitle(row),
                        row.game_dir.display()
                    ),
                )
            })
            .collect()
    }

    fn review_copy(
        &self,
        copy: &ylmcl_app::saves::ManagedCopy,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let count = copy.candidates().count();
        let assets = copy
            .candidates()
            .filter(|s| s.starts_with("assets/"))
            .count();
        let short = copy.free().is_some_and(|n| n < copy.bytes());
        let free = copy.free().map(bytes).unwrap_or_else(|| "未知".into());
        let mut body=crate::ui::column().gap_3()
            .child(crate::ui::section("创建受管副本"))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(copy.name()))
            .child(quiet(format!("游戏目录　{}",copy.source_root().display()),cx))
            .when(copy.content_root()!=copy.source_root(),|d|d.child(quiet(format!("模组和设置　{}",copy.content_root().display()),cx)))
            .child(quiet(format!("副本位置　{}",copy.destination().display()),cx))
            .child(crate::ui::panel(cx).gap_2()
                .child(message("copy-space",format!("{} 个文件 · 预计新增约 {} · 可用 {}",copy.files(),bytes(copy.bytes()),free),short,cx))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(if count==0{"这份副本没有可共享文件，不会节省空间".into()}else{format!("可参与共享　{} 个文件 · {}",count,bytes(copy.eligible_bytes()))}))
                .when(count>0,|d|d.child(crate::ui::row().flex_wrap().gap_2()
                    .child(quiet(format!("游戏资源 {assets}　程序与依赖 {}",count-assets),cx))
                    .child(Button::new("copy-details").outline().label(if self.expanded{"收起文件"}else{"查看文件"}).on_click(cx.listener(|s,_,_,cx|{s.expanded = !s.expanded;cx.notify();})))))
                .when(count>0,|d|d.child(quiet("先独立复制，再与另一份受管游戏核对。只有双方相同且可恢复的文件才能节省空间。",cx))))
            .child(quiet("带走版本文件、模组、配置、资源包和光影。世界、账号、服务器列表和启动前命令留在原处。未经发行记录验证的模组仅复制，不共享。",cx));
        if copy.unverified_index() {
            body = body.child(quiet(
                "本地资源索引与版本记录不符或缺少指纹。这些资源只会独立复制，不会加入共享。",
                cx,
            ));
        }
        if copy.missing() > 0 {
            body = body.child(message(
                "copy-missing",
                format!(
                    "有 {} 项依赖或资源在原目录中缺失。只复制现有文件，可能需要补全才能启动。",
                    copy.missing()
                ),
                true,
                cx,
            ));
        }
        if short {
            body = body.child(message(
                "copy-short",
                "空间不足，请先腾出空间后重新预览。",
                true,
                cx,
            ));
        }
        if self.expanded {
            let page = self.copy_page;
            body = body
                .child(
                    crate::ui::row()
                        .gap_2()
                        .child(
                            Button::new("copy-prev")
                                .outline()
                                .label("上一页")
                                .disabled(page == 0)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.copy_page = s.copy_page.saturating_sub(1);
                                    cx.notify();
                                })),
                        )
                        .child(quiet(format!("{} / {}", page + 1, count.div_ceil(20)), cx))
                        .child(
                            Button::new("copy-next")
                                .outline()
                                .label("下一页")
                                .disabled((page + 1) * 20 >= count)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.copy_page += 1;
                                    cx.notify();
                                })),
                        ),
                )
                .children(
                    copy.candidates()
                        .skip(page * 20)
                        .take(20)
                        .map(|name| quiet(name.to_owned(), cx)),
                );
        }
        let footer = actions(cx)
            .children(self.notice.iter().map(|n| quiet(n.clone(), cx)))
            .child(
                Button::new("copy-back")
                    .outline()
                    .label("返回")
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.copy = None;
                        s.expanded = false;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("copy-confirm")
                    .primary()
                    .disabled(self.busy || short)
                    .label(if count > 0 {
                        "确认创建副本"
                    } else {
                        "只创建独立副本"
                    })
                    .on_click(cx.listener(|s, _, _, cx| s.create_copy(cx))),
            );
        surface(w, body, footer)
    }

    pub(super) fn committing(&self) -> bool {
        self.writing
    }

    fn load_view(&mut self, mut view: SharingOverview, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((picker, _)) = &self.games {
            picker::sync(
                picker,
                Self::game_choices(&self.entries, Some(&view)),
                Some(&self.target.instance.id),
                w,
                cx,
            );
        }
        // Keep the same qualifiers the player saw on the game cards. Never
        // renumber the subset of installed, eligible peers.
        if let Some(owner) = self.target.desktop.upgrade()
            && let Some(shelf) = owner.read(cx).shelf.as_ref()
        {
            let labels = shelf
                .rows
                .iter()
                .map(|row| (row.instance.id.as_str(), row))
                .collect::<std::collections::HashMap<_, _>>();
            for peer in view.choices.iter_mut().chain(view.affected.iter_mut()) {
                if let Some(row) = labels.get(peer.id.as_str())
                    && row.instance.name == peer.label
                {
                    peer.label = row.display_name();
                } else {
                    peer.label = format!("{} · {}", peer.label, peer.id);
                }
            }
        }
        if matches!(view.state, SharingState::Unverified(_)) {
            self.peer = None;
            self.file = None;
            self.preview = None;
            self.confirm = None;
        }
        if self
            .peer
            .as_ref()
            .is_some_and(|id| !view.choices.iter().any(|p| &p.id == id))
        {
            self.peer = None;
        }
        if self
            .file
            .as_ref()
            .is_some_and(|name| !view.files.iter().any(|f| &f.name == name))
        {
            self.file = None;
        }
        picker::sync(
            &self.peers,
            view.choices
                .iter()
                .map(|p| {
                    Choice::new(
                        &p.id,
                        &p.label,
                        if view.original_directory {
                            "同一游戏根目录 · 单独存放"
                        } else {
                            "受管游戏"
                        },
                    )
                })
                .collect(),
            self.peer.as_ref(),
            w,
            cx,
        );
        picker::sync(
            &self.files,
            view.files
                .iter()
                .map(|f| {
                    Choice::new(
                        &f.name,
                        &f.name,
                        if f.disabled {
                            format!("停用 · {}", bytes(f.size))
                        } else {
                            bytes(f.size)
                        },
                    )
                })
                .collect(),
            self.file.as_ref(),
            w,
            cx,
        );
        self.overview = Some(view);
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.peer = None;
        self.preview = None;
        self.confirm = None;
        self.notice = None;
        self.error = None;
        let target = self.target.clone();
        cx.spawn(async move |view, cx| {
            let window = target.window;
            let result = target
                .files
                .run_async(async move {
                    target
                        .app
                        .sharing_overview(&target.instance.id)
                        .await
                        .map_err(|e| e.message)
                })
                .await
                .and_then(|r| r);
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| {
                    s.busy = false;
                    match result {
                        Ok(data) => s.load_view(data, w, cx),
                        Err(e) => {
                            s.overview = None;
                            s.error = Some(e);
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }

    fn local_pair(&self) -> bool {
        self.overview.as_ref().is_some_and(|v| v.original_directory)
    }
    fn local_review(&self, plan: &SharingPreview, w: &Window, cx: &mut Context<Self>) -> Div {
        let mut files = plan.in_place_files().collect::<Vec<_>>();
        files.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
        let total = files
            .iter()
            .filter(|(path, _)| self.chosen.contains(*path))
            .map(|(_, size)| *size)
            .sum();
        let peer = self
            .overview
            .as_ref()
            .and_then(|v| v.choices.iter().find(|r| Some(&r.id) == self.peer.as_ref()))
            .map_or("", |r| r.label.as_str());
        let pages = plan.candidates.div_ceil(10);
        let mut body = crate::ui::column()
            .gap_2()
            .child(crate::ui::section("原地去重"))
            .child(quiet(
                format!(
                    "{}　与　{}",
                    self.entries
                        .iter()
                        .find(|(r, _)| r.id == self.target.instance.id)
                        .map_or(&self.target.instance.name, |(_, s)| s),
                    peer
                ),
                cx,
            ));
        if plan.candidates == 0 {
            body=body.child(message("in-place-none","没有可安全共享的重复文件。只核对两份游戏中同名、内容一致且能从 Modrinth 重新获取的模组、资源包和光影。",false,cx));
        } else {
            body=body.child(crate::ui::message("硬链接会让两个路径指向同一份文件。外部启动器可能无法更新，强行改写会同时影响两份游戏。请先退出游戏，手动修改前先解除共享。",true,cx))
                .child(quiet(format!("找到 {} 项。每次最多勾选 16 项，优先核对发行指纹和下载可用性，必要时下载完整原件。存档和配置保持独立。",plan.candidates),cx));
            if pages > 1 {
                body = body.child(
                    crate::ui::row()
                        .gap_2()
                        .child(
                            Button::new("place-prev")
                                .outline()
                                .label("上一页")
                                .disabled(self.page == 0)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.page = s.page.saturating_sub(1);
                                    cx.notify()
                                })),
                        )
                        .child(quiet(format!("{} / {}", self.page + 1, pages), cx))
                        .child(
                            Button::new("place-next")
                                .outline()
                                .label("下一页")
                                .disabled(self.page + 1 >= pages)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.page += 1;
                                    cx.notify()
                                })),
                        ),
                );
            }
            for (ix, (file, len)) in files.into_iter().enumerate().skip(self.page * 10).take(10) {
                let path = file.to_owned();
                let checked = self.chosen.contains(file);
                body = body.child(
                    Checkbox::new(("place-file", ix))
                        .checked(checked)
                        .label(format!("{}　{}", file, bytes(len)))
                        .disabled(!checked && self.chosen.len() >= 16)
                        .on_click(cx.listener(move |s, on, _, cx| {
                            if *on {
                                s.chosen.insert(path.clone());
                            } else {
                                s.chosen.remove(&path);
                            }
                            cx.notify()
                        })),
                );
            }
        }
        let footer = actions(cx)
            .child(quiet(
                format!(
                    "已选 {} 项 · 预计最多节省 {}",
                    self.chosen.len(),
                    bytes(total)
                ),
                cx,
            ))
            .child(
                Button::new("place-back")
                    .outline()
                    .label("返回")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.chosen.clear();
                        s.preview = None;
                        cx.notify()
                    })),
            )
            .when(plan.candidates > 0, |d| {
                d.child(
                    Button::new("place-apply")
                        .primary()
                        .label("确认原地去重")
                        .disabled(self.chosen.is_empty())
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(right) = s.peer.clone() {
                                s.run(
                                    SharingAction::Deploy {
                                        left: s.target.instance.id.clone(),
                                        right,
                                        archive: None,
                                    },
                                    "正在核对发行原件…",
                                    cx,
                                )
                            }
                        })),
                )
            });
        surface(w, body, footer)
    }
    fn preview(&mut self, cx: &mut Context<Self>) {
        let Some(peer) = self.peer.clone() else {
            return;
        };
        self.busy = true;
        self.error = None;
        let external = self.local_pair();
        self.page = 0;
        self.chosen.clear();
        let (control,work)=SharingWork::start("正在本机比对文件内容…",cx);
        self.link_work=Some(work);
        let target = self.target.clone();
        cx.spawn(async move |view, cx| {
            let result = target
                .files
                .run_async(async move {
                    if external {
                        target
                            .app
                            .preview_in_place_controlled(&target.instance.id, &peer,control)
                            .await
                    } else {
                        target.app.preview_sharing_controlled(&target.instance.id, &peer,control).await
                    }
                    .map_err(|e| e.message)
                })
                .await
                .and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                s.notice = None;
                s.link_work=None;
                match result {
                    Ok(p) => s.preview = Some(p),
                    Err(e) => {
                        if !external {
                            s.overview = None;
                        }
                        s.notice = None;
                        s.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn run(&mut self, action: SharingAction, started: &'static str, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let leaving = matches!(action, SharingAction::Leave { .. });
        let auditing = matches!(action, SharingAction::Status);
        let external = self.local_pair();
        let selected = std::mem::take(&mut self.chosen);
        let preview = self.preview.take();
        let was_enabled = self.overview.as_ref().is_some_and(|s| s.report.enabled);
        let deploying = matches!(action, SharingAction::Deploy { .. });
        let stopped_globally = matches!(action, SharingAction::Disable);
        if deploying && preview.is_none() {
            return;
        }
        self.busy = true;
        let preview=if deploying {
            let (control,work)=SharingWork::start("正在复查所选文件…",cx);
            self.link_work=Some(work);
            preview.map(|p|p.with_control(control))
        }else{preview};
        self.writing = !auditing;
        self.leaving = leaving;
        self.pause = false;
        self.error = None;
        self.notice = Some(started.into());
        self.confirm = None;
        self.peer = None;
        let target = self.target.clone();
        cx.spawn(async move |view, cx| {
            let id = target.instance.id.clone();
            let app = target.app.clone();
            let files = target.files.clone();
            let work = async move {
                match action {
                    SharingAction::Deploy { .. } if external => {
                        app.confirm_in_place(preview.ok_or("请先核验来源")?, selected)
                            .await
                    }
                    a @ (SharingAction::Collect
                    | SharingAction::Resume { .. }
                    | SharingAction::Status)
                        if external =>
                    {
                        app.in_place_control(target.instance.id.clone(), a).await
                    }
                    SharingAction::Deploy { .. } => {
                        app.confirm_sharing(preview.ok_or("请选择要共享的游戏")?)
                            .await
                    }
                    SharingAction::Resume { instance } => {
                        app.resume_game_sharing(instance, was_enabled).await
                    }
                    action => app.managed_sharing(action).await,
                }
                .map_err(|e| e.message)
            };
            let mut result = files.run_async(work).await.and_then(|r| r);
            if leaving {
                while let Ok(report) = &result {
                    let left = report.instances.get(&id).map_or(0, |i| i.pending_paths);
                    if left == 0 {
                        break;
                    }
                    let stop = view
                        .update(cx, |s, cx| {
                            s.notice = Some(format!("还需处理 {left} 个条目。"));
                            if let Some(view) = &mut s.overview {
                                view.report.free_bytes = report.free_bytes;
                                view.report.saved_file_allocation_bytes =
                                    report.saved_file_allocation_bytes;
                                if let Some(row) = report.instances.get(&id) {
                                    view.report.instances.insert(id.clone(), row.clone());
                                }
                            }
                            cx.notify();
                            s.pause
                        })
                        .unwrap_or(true);
                    if stop {
                        break;
                    }
                    let app = target.app.clone();
                    let instance = id.clone();
                    result = files
                        .run_async(async move {
                            app.managed_sharing(SharingAction::Leave { instance })
                                .await
                                .map_err(|e| e.message)
                        })
                        .await
                        .and_then(|r| r);
                }
            }
            let window = target.window;
            let snapshot = target
                .files
                .run_async(async move {
                    target
                        .app
                        .sharing_overview(&id)
                        .await
                        .map_err(|e| e.message)
                })
                .await
                .and_then(|r| r);
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| {
                    s.busy = false;
                    s.writing = false;
                    s.leaving = false;
                    s.link_work=None;
                    s.notice = None;
                    if stopped_globally
                        && let Some(d) = s.target.desktop.upgrade()
                        && let Some(settings) = d.read(cx).settings_page.clone()
                    {
                        settings.update(cx, |page, cx| page.refresh_storage(cx));
                    }
                    match (result, snapshot) {
                        (result, Ok(mut data)) => {
                            let unverified = matches!(data.state, SharingState::Unverified(_));
                            match result {
                                Ok(report) if !unverified => {
                                    s.notice = s.result_message(&report, &data, leaving, auditing);
                                    if auditing {
                                        data.report.issues = report.issues;
                                    }
                                }
                                Err(e) if !unverified => {
                                    let changed = data
                                        .report
                                        .instances
                                        .get(&s.target.instance.id)
                                        .map_or(0, |r| r.remaining);
                                    s.error = Some(if deploying {
                                        format!("{e} 这份游戏当前有 {changed} 个共享文件。")
                                    } else {
                                        e
                                    });
                                }
                                _ => {}
                            }
                            s.load_view(data, w, cx);
                        }
                        (result, Err(e)) => {
                            s.overview = None;
                            s.error = Some(result.err().unwrap_or(e));
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }

    fn result_message(
        &self,
        report: &SharingReport,
        current: &SharingOverview,
        leaving: bool,
        auditing: bool,
    ) -> Option<String> {
        if leaving {
            return match &current.state {
                SharingState::Independent => Some("这份游戏已退出受管硬链接。".into()),
                SharingState::Enrolled => {
                    let pending = current
                        .report
                        .instances
                        .get(&self.target.instance.id)
                        .map_or(0, |row| row.pending_paths);
                    Some(if pending == 0 {
                        "共享登记仍在；请继续退出或刷新状态。".into()
                    } else {
                        format!("已暂停，仍有 {pending} 个条目。不会新增共享，可随时继续。")
                    })
                }
                SharingState::Unverified(_) => None,
            };
        }
        Some(if auditing {
            if report.issues.is_empty() {
                "未发现共享文件异常。".into()
            } else {
                format!("有 {} 项需要处理。", report.issues.len())
            }
        } else if report.projected > 0 {
            format!(
                "已完成共享，这份游戏目前有 {} 个共享文件。",
                current.files.len()
            )
        } else if report.detached > 0 {
            format!("已独立化 {} 个文件。", report.detached)
        } else if report.reclaimed > 0 {
            format!("已回收 {} 个未使用的共享对象。", report.reclaimed)
        } else if !report.enabled {
            "已停止新增共享。已有共享文件保持原状，可从对应实例逐步退出。".into()
        } else {
            "共享设置已更新。".into()
        })
    }

    fn repair(&mut self, source: Option<PathBuf>, cx: &mut Context<Self>) {
        if let Some(file) = self.file.clone() {
            self.run(
                SharingAction::Repair {
                    instance: self.target.instance.id.clone(),
                    file,
                    archive: source,
                    keep_changed: false,
                },
                "正在独立修复发行文件…",
                cx,
            );
        }
    }

    fn runtime_file(&self) -> bool {
        self.local_pair()
            || self.file.as_ref().is_some_and(|p| {
                p.starts_with("libraries/")
                    || p.starts_with("assets/")
                    || (p.starts_with("versions/") && !p.contains("/mods/"))
            })
    }
    fn choose_repair_archive(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let chosen = archive_picker(
            if self.runtime_file() {
                "选择与安装记录匹配的独立原文件"
            } else {
                "选择这个实例的原始整合包"
            },
            None,
            cx,
        );
        cx.spawn(async move |view, cx| {
            let result = chosen.await;
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(Some(path)) => s.repair(Some(path), cx),
                    Ok(None) => {}
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(work)=&self.link_work {return crate::ui::column().child(work.clone());}
        if let Some(copy) = &self.copy {
            return self.review_copy(copy, w, cx);
        }
        if self.local_pair()
            && let Some(plan) = &self.preview
        {
            return self.local_review(plan, w, cx);
        }
        let mut body = div().flex().flex_col().gap_3();
        if let Some((games, _)) = &self.games {
            body = body.child(
                crate::ui::column()
                    .gap_1()
                    .child(quiet(
                        if self.overview.as_ref().is_some_and(|v| v.original_directory) {
                            "选择原游戏"
                        } else {
                            "第一份游戏"
                        },
                        cx,
                    ))
                    .child(
                        Field::new(games)
                            .accessibility_label("选择要管理的游戏")
                            .disabled(self.busy),
                    ),
            );
        }
        if self.games.is_none() {
            body = body.child(crate::ui::section(self.target.instance.name.clone()));
        }
        body = body
            .children(
                self.notice
                    .iter()
                    .map(|notice| message("sharing-progress", notice.clone(), false, cx)),
            )
            .children(
                self.error
                    .iter()
                    .map(|error| message("sharing-error", error.clone(), true, cx)),
            );
        if self.busy && self.overview.is_none() {
            body = body.child(quiet("正在核对这份游戏的存放位置与共享记录…", cx));
        }
        if let Some(view) = &self.overview {
            let report = &view.report;
            let row = report.instances.get(&self.target.instance.id);
            if let SharingState::Unverified(reason) = &view.state {
                body = body
                    .child(message("sharing-unverified", "暂时无法确认共享状态", true, cx))
                    .child(quiet(reason.clone(), cx))
                    .child(quiet(
                        "不会继续拆分。若有原共享记录，可恢复后刷新；也可把现有玩家资料迁出成独立副本。迁出不会解除原实例的共享关系。",
                        cx,
                    ));
            } else if !view.supported {
                if view.original_directory {
                    body = body
                        .child(crate::ui::section("这份游戏不能原地去重"))
                        .when(self.games.is_some() && !view.comparable.is_empty(), |d| {
                            d.child(
                                Button::new("place-choose")
                                    .primary()
                                    .label(format!(
                                        "选择其他可对比的版本 · {}",
                                        view.comparable.len()
                                    ))
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        if let Some((games, _)) = &s.games {
                                            games.update(cx, |p, cx| p.open(w, cx));
                                        }
                                    })),
                            )
                        })
                        .child(quiet(
                            view.unavailable_reason
                                .unwrap_or("请选用有独立模组目录的版本。"),
                            cx,
                        ));
                } else if view.block_clone_capable {
                    body=body.child(message("sharing-cow","此卷支持 ReFS 写时复制",false,cx))
                        .child(quiet("复制已校验的同卷大文件时，启动器会自动尝试块克隆。两份文件能独立修改，条件不符时使用普通复制。",cx))
                        .child(quiet("卷支持这项技术，不能据此判断每一个文件都使用了克隆。",cx));
                } else {
                    body = body
                        .child(quiet(
                            view.unavailable_reason
                                .unwrap_or("硬链接仅适用于资料区内同一 NTFS 卷上的受管游戏。"),
                            cx,
                        ))
                        .child(quiet(
                            "可在启动器资料区安装或导入两份游戏，再从这里选择。原目录不用搬动。",
                            cx,
                        ));
                }
            } else {
                let members = row.map_or(0, |r| r.remaining);
                let pending = row.map_or(0, |r| r.pending_paths);
                let stopped = row.is_some_and(|r| !r.enabled);
                let enrolled = matches!(view.state, SharingState::Enrolled);
                body = body
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(
                        match (members, stopped, &view.state) {
                            (0, _, SharingState::Independent) => {
                                if view.original_directory {
                                    if view.choices.is_empty() {
                                        "同目录中没有其他可对比版本".into()
                                    } else {
                                        "原地去重 · 无需创建副本".into()
                                    }
                                } else if view.choices.is_empty() {
                                    "准备第二份游戏".into()
                                } else {
                                    "选择两份游戏，启用硬链接".into()
                                }
                            }
                            (0, _, _) => "已登记，当前没有正在共享的文件".into(),
                            (_, true, _) => format!("已停止新增 · 仍有 {members} 个共享文件"),
                            (_, false, _) => format!("当前通过硬链接共享 {members} 个文件"),
                        },
                    ))
                    .when(!view.choices.is_empty() && !enrolled && !stopped, |d| {
                        d.child(quiet(
                            "只在你选择的两份游戏之间查找重复文件。版本隔离保持不变。",
                            cx,
                        ))
                    })
                    .when(report.enrolled_instances > 0, |d| {
                        d.child(quiet(
                            format!(
                                "当前共享区合计节省的文件分配量约为 {}。",
                                bytes(report.saved_file_allocation_bytes)
                            ),
                            cx,
                        ))
                    });
                if !view.affected.is_empty() {
                    let names = view
                        .affected
                        .iter()
                        .take(8)
                        .map(|p| p.label.as_str())
                        .collect::<Vec<_>>()
                        .join("、");
                    let suffix = if view.affected.len() > 8 {
                        format!("等 {} 个实例", view.affected.len())
                    } else {
                        "".into()
                    };
                    body = body.child(quiet(format!("与 {names}{suffix} 共用部分发行文件。"), cx));
                }
                if pending > 0 {
                    let copy = row.map_or(0, |r| r.remaining_copy_bytes);
                    let free = report
                        .free_bytes
                        .map(bytes)
                        .unwrap_or_else(|| "未知".into());
                    let peak = row.map_or(0, |r| r.next_batch_peak_bytes);
                    body = body.child(quiet(
                        format!("退出需另存约 {} · 本卷可用 {}", bytes(copy), free),
                        cx,
                    ));
                    if peak > 0 {
                        let next = if report.free_bytes.is_some_and(|free| free < peak) {
                            "空间不足以处理一整批。会先尝试较小的批次；若仍不够，可腾出空间后继续。"
                                .to_owned()
                        } else {
                            format!("下一整批预计需要约 {}，含临时回退空间。", bytes(peak))
                        };
                        body = body.child(quiet(next, cx));
                    }
                }
                if stopped {
                    body = body.child(
                        Button::new("sharing-resume")
                            .outline()
                            .label(if report.enabled {
                                "允许这份游戏再次参与共享"
                            } else {
                                "重新允许全局新增，并让这份游戏参与"
                            })
                            .tooltip("只恢复参与资格。要共享文件，仍需选择另一份游戏并确认。")
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.run(
                                    SharingAction::Resume {
                                        instance: s.target.instance.id.clone(),
                                    },
                                    "正在更新选择…",
                                    cx,
                                )
                            })),
                    );
                } else if !view.choices.is_empty() {
                    body = body.child(quiet("第二份游戏", cx)).child(
                        Field::new(&self.peers)
                            .accessibility_label("选择另一个实例")
                            .placeholder("选择要比较的另一份游戏")
                            .disabled(self.busy),
                    );
                    if view.original_directory {
                        body=body.child(quiet("对比两份游戏的模组、资源包和光影。点击核验会把重复文件的 SHA-1 指纹发给 Modrinth，不上传文件、路径或账号。仅核对同名文件。",cx))
                            .child(Button::new("place-review").primary().label("核验来源并选择重复文件…").disabled(self.busy||self.peer.is_none()).on_click(cx.listener(|s,_,_,cx|s.preview(cx))));
                    } else if let Some(estimate) = &self.preview {
                        body = if estimate.candidates == 0 {
                            body.child(quiet("没有新的可共享文件。内容不一致、记录不完整、缺少独立修复材料或已退出共享的文件会保留原状。", cx))
                        } else {
                            body.child(
                                div().flex().flex_col().gap_1()
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(
                                        format!("预计最多节省 {}", bytes(estimate.logical_savings_bytes)),
                                    ))
                                    .child(quiet(format!(
                                        "共 {} 个文件　{}",
                                        estimate.candidates,
                                        [("游戏资源",estimate.assets),("程序与依赖",estimate.game_files),("模组",estimate.mods),("资源包与光影",estimate.packs)].into_iter().filter(|(_,n)|*n>0).map(|(s,n)|format!("{s} {n}")).collect::<Vec<_>>().join(" · ")
                                    ), cx))
                                    .child(quiet(
                                        "存档、配置和手改文件不共享。用启动器替换文件只改当前游戏，停用 Mod 也只影响这一份。",
                                        cx,
                                    )),
                            )
                            .child(crate::ui::message("请用启动器管理共享文件。直接在文件夹中改写可能影响另一份游戏。手动编辑前，请先把该文件转为独立文件，不要解除写保护。",true,cx))
                            .when(estimate.enables_pool(),|d|d.child(quiet("这次只为选中的两份游戏启用硬链接。不会合并游戏目录或更改版本隔离。",cx)))
                            .child(
                                Button::new("sharing-deploy")
                                    .primary()
                                    .label(if estimate.enables_pool(){"为这两份游戏启用硬链接"}else{"共享这些文件"})
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        if let Some(right) = s.peer.clone() {
                                            s.run(
                                                SharingAction::Deploy {
                                                    left: s.target.instance.id.clone(),
                                                    right,
                                                    archive: None,
                                                },
                                                "正在验证并部署共享文件…",
                                                cx,
                                            );
                                        }
                                    })),
                            )
                        };
                    }
                } else if pending == 0 {
                    body = body.child(quiet(
                        view.unavailable_reason.unwrap_or(
                            "请选择或添加另一份游戏，两份游戏都需位于资料区内的同一 NTFS 卷上。",
                        ),
                        cx,
                    ));
                }
                if !view.files.is_empty() {
                    body = body.child(
                        Field::new(&self.files)
                            .accessibility_label("共享文件")
                            .placeholder("选择要单独处理的共享文件")
                            .search_placeholder("搜索发行文件")
                            .disabled(self.busy),
                    );
                    if self.file.is_some() {
                        body = body.child(
                            actions(cx)
                                .child(
                                    Button::new("sharing-detach")
                                        .outline()
                                        .label("保留现有内容并转为独立文件")
                                        .disabled(self.busy)
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            if let Some(file) = s.file.clone() {
                                                s.run(
                                                    SharingAction::Detach {
                                                        instance: s.target.instance.id.clone(),
                                                        file,
                                                        keep_changed: true,
                                                    },
                                                    "正在转为独立文件…",
                                                    cx,
                                                );
                                            }
                                        })),
                                )
                                .child(
                                    Button::new("sharing-repair")
                                        .ghost()
                                        .label("独立修复")
                                        .disabled(self.busy)
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.confirm = Some(Confirmation::Repair);
                                            cx.notify();
                                        })),
                                ),
                        );
                    }
                }
                if enrolled {
                    body = body.child(
                        crate::ui::row().child(
                            Button::new("sharing-leave")
                                .outline()
                                .label(if stopped {
                                    "继续转为独立文件"
                                } else {
                                    "这份游戏退出共享"
                                })
                                .disabled(self.busy)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.confirm = Some(Confirmation::Leave);
                                    cx.notify()
                                })),
                        ),
                    );
                }
                if report.enrolled_instances > 0
                    || report.enabled
                    || report.unused_anchor_allocation_bytes > 0
                {
                    body=body.child(crate::ui::column().border_t_1().border_color(cx.theme().border).pt_3().gap_2()
                        .child(quiet(if view.original_directory{"当前游戏目录的共享设置"}else{"受管游戏的共享设置"},cx))
                        .child(crate::ui::row().flex_wrap()
                            .when(report.enrolled_instances>0,|d|d.child(Button::new("sharing-audit").ghost()
                                .label("核对所有共享文件").disabled(self.busy)
                                .on_click(cx.listener(|s,_,_,cx|s.run(SharingAction::Status,"正在核对共享文件内容…",cx)))))
                            .when(report.enabled&&!view.original_directory,|d|d.child(Button::new("sharing-stop-new").ghost()
                                .label("停止所有游戏新增共享…").disabled(self.busy)
                                .on_click(cx.listener(|s,_,_,cx|{s.confirm=Some(Confirmation::StopAll);cx.notify()}))))
                            .when(report.unused_anchor_allocation_bytes>0,|d|d.child(Button::new("sharing-collect").ghost()
                                .label(format!("回收未使用的文件 · {}",bytes(report.unused_anchor_allocation_bytes)))
                                .tooltip("只清理所有游戏都不再引用的共享文件，仍在使用的文件会保留。").disabled(self.busy)
                                .on_click(cx.listener(|s,_,_,cx|s.run(SharingAction::Collect,"正在回收…",cx)))))
                         ));
                }
            }
        }
        if self.local_pair()
            && self
                .overview
                .as_ref()
                .is_some_and(|v| matches!(v.state, SharingState::Independent))
        {
            body = body.child(
                crate::ui::column()
                    .gap_1()
                    .child(quiet(
                        if self.target.instance.installed {
                            "需要另存一份游戏时可创建副本。保留原件会增加占用，去重无需此步骤。"
                        } else {
                            "版本说明缺失，暂时不能复制。请先在原启动器补全游戏。"
                        },
                        cx,
                    ))
                    .child(
                        Button::new("sharing-copy")
                            .outline()
                            .label("从现有游戏创建受管副本…")
                            .disabled(self.busy || !self.target.instance.installed)
                            .on_click(cx.listener(|s, _, _, cx| s.prepare_copy(cx))),
                    ),
            );
        }
        if let Some(confirmation) = self.confirm {
            let repair = matches!(confirmation, Confirmation::Repair);
            let stop_all = matches!(confirmation, Confirmation::StopAll);
            body = crate::ui::column()
                .gap_3()
                .child(crate::ui::section(if stop_all {
                    "停止新增共享".to_owned()
                } else {
                    self.target.instance.name.clone()
                }))
                .when(repair, |d| {
                    d.child(quiet(self.file.clone().unwrap_or_default(), cx))
                })
                .child(quiet(
                    if stop_all {
                        "将停止所有游戏新增共享。已有链接继续保留，想拆开时请在对应游戏中退出共享。"
                    } else if repair {
                        "仅为当前游戏恢复原始文件。若想保留现有内容，请转为独立文件。"
                    } else {
                        "仅让这份游戏停止新增共享，再分批复制为独立文件。可在一批结束后暂停。"
                    },
                    cx,
                ))
                .child(
                    actions(cx)
                        .child(
                            Button::new("sharing-confirm")
                                .primary()
                                .label(if stop_all {
                                    "停止所有游戏新增共享"
                                } else if repair {
                                    "恢复发行文件"
                                } else {
                                    "停止新增并开始拆分"
                                })
                                .disabled(self.busy)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if stop_all {
                                        s.run(SharingAction::Disable, "正在停止新增共享…", cx)
                                    } else if repair {
                                        s.repair(None, cx)
                                    } else {
                                        s.run(
                                            SharingAction::Leave {
                                                instance: s.target.instance.id.clone(),
                                            },
                                            "正在分批退出共享…",
                                            cx,
                                        )
                                    }
                                })),
                        )
                        .when(repair, |d| {
                            d.child(
                                Button::new("sharing-repair-archive")
                                    .outline()
                                    .label(if self.runtime_file() {
                                        "提供原文件修复"
                                    } else {
                                        "提供原包修复"
                                    })
                                    .disabled(self.busy)
                                    .on_click(
                                        cx.listener(|s, _, _, cx| s.choose_repair_archive(cx)),
                                    ),
                            )
                        })
                        .child(
                            Button::new("sharing-cancel-confirm")
                                .ghost()
                                .label("取消")
                                .disabled(self.busy)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.confirm = None;
                                    cx.notify();
                                })),
                        ),
                );
        }
        if self
            .overview
            .as_ref()
            .is_some_and(|v| v.choices.is_empty() && matches!(v.state, SharingState::Independent))
        {
            if self.games.is_some()
                && !self.target.instance.id.starts_with("local-")
                && self.entries.iter().any(|(r, _)| r.id.starts_with("local-"))
            {
                body = body
                    .child(quiet("还可以从原目录创建另一份受管副本。", cx))
                    .child(
                        Button::new("sharing-next-copy")
                            .primary()
                            .label("选择另一份原目录游戏…")
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, w, cx| {
                                if let Some((games, _)) = &s.games {
                                    games.update(cx, |p, cx| p.open(w, cx));
                                }
                            })),
                    );
            }
            body = body.child(
                crate::ui::row()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("sharing-install")
                            .outline()
                            .label("下载游戏")
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, w, cx| {
                                w.close_dialog(cx);
                                let _ = s.target.desktop.update(cx, |d, cx| d.open_catalog(w, cx));
                            })),
                    )
                    .child(
                        Button::new("sharing-import")
                            .outline()
                            .label("导入整合包…")
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, w, cx| {
                                w.close_dialog(cx);
                                let _ = s.target.desktop.update(cx, |d, cx| d.import_pack(w, cx));
                            })),
                    ),
            );
        }
        let issues = self
            .overview
            .as_ref()
            .map(|v| v.report.issues.as_slice())
            .unwrap_or_default();
        if self.overview.is_none() && !self.busy {
            body = body.child(message(
                "sharing-unverified",
                "暂时无法确认共享状态",
                true,
                cx,
            ));
        }
        body = body
            .children(issues.iter().take(5).map(|line| quiet(line.clone(), cx)))
            .when(issues.len() > 5, |d| {
                d.child(quiet(
                    format!("另有 {} 项，请在下载或修复前核对。", issues.len() - 5),
                    cx,
                ))
            });
        let footer = actions(cx)
            .when(self.leaving, |d| {
                d.child(
                    Button::new("sharing-pause")
                        .outline()
                        .label(if self.pause {
                            "本批结束后暂停"
                        } else {
                            "本批后暂停"
                        })
                        .disabled(self.pause)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.pause = true;
                            cx.notify();
                        })),
                )
            })
            .when(
                self.games.is_none()
                    && self.overview.as_ref().is_none_or(|v| {
                        !matches!(v.state, SharingState::Independent) || !v.report.issues.is_empty()
                    }),
                |d| {
                    d.child(
                        Button::new("sharing-migrate")
                            .ghost()
                            .label("前往迁出玩家资料")
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, w, cx| {
                                let manager = s
                                    .target
                                    .desktop
                                    .upgrade()
                                    .and_then(|d| d.read(cx).manager.clone())
                                    .filter(|m| m.read(cx).row.instance.id == s.target.instance.id);
                                w.close_dialog(cx);
                                if let Some(manager) = manager {
                                    manager.update(cx, |m, cx| m.show_archive(cx));
                                }
                            })),
                    )
                },
            )
            .child(
                Button::new("sharing-refresh")
                    .ghost()
                    .label("刷新状态")
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, _, cx| s.refresh(cx))),
            )
            .child(
                Button::new("sharing-close")
                    .ghost()
                    .label("关闭")
                    .disabled(self.committing())
                    .on_click(|_, w, cx| w.close_dialog(cx)),
            );
        surface(w, body, footer)
    }
}
