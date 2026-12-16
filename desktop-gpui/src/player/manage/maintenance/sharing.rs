//! Instance storage desk. Backend reports own eligibility, byte accounting,
//! file identity, and retirement progress.
use super::*;
use crate::picker::{self, Choice, Confirm, Field, Picker};
use gpui_kit::component::Disableable;
use ylmcl_app::{SharingAction, SharingOverview, SharingPreview, SharingReport, SharingState};

pub(super) struct Panel {
    games: Option<(Picker, Subscription)>,
    target: Target,
    peers: Picker,
    files: Picker,
    _subscriptions: [Subscription; 2],
    peer: Option<String>,
    file: Option<String>,
    overview: Option<SharingOverview>,
    preview: Option<SharingPreview>,
    busy: bool,
    writing: bool,
    leaving: bool,
    pause: bool,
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
                s.preview(cx);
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
            games: None,
            target,
            peers,
            files,
            _subscriptions: [peer_sub, file_sub],
            peer: None,
            file: None,
            overview: None,
            preview: None,
            busy: false,
            writing: false,
            leaving: false,
            pause: false,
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
        let choices = rows
            .iter()
            .map(|row| {
                Choice::new(
                    &row.instance.id,
                    row.display_name(),
                    format!(
                        "{} · {}",
                        crate::player::subtitle(&row.instance),
                        row.instance.game_dir.display()
                    ),
                )
            })
            .collect();
        picker::sync(&games, choices, Some(&target.instance.id), w, cx);
        let sub = cx.subscribe(&games, move |s: &mut Self, _, event: &Confirm, cx| {
            if s.busy || s.target.instance.id == event.0 {
                return;
            }
            let Some(row) = rows.iter().find(|r| r.instance.id == event.0) else {
                return;
            };
            s.target.instance = row.instance.clone();
            s.overview = None;
            s.file = None;
            s.refresh(cx);
        });
        let mut panel = Self::new(target, w, cx);
        panel.games = Some((games, sub));
        panel
    }

    pub(super) fn committing(&self) -> bool {
        self.writing
    }

    fn load_view(&mut self, mut view: SharingOverview, w: &mut Window, cx: &mut Context<Self>) {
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
                .map(|p| Choice::new(&p.id, &p.label, "受管游戏"))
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

    fn preview(&mut self, cx: &mut Context<Self>) {
        let Some(peer) = self.peer.clone() else {
            return;
        };
        self.busy = true;
        self.error = None;
        self.notice = None;
        let target = self.target.clone();
        cx.spawn(async move |view, cx| {
            let result = target
                .files
                .run_async(async move {
                    target
                        .app
                        .preview_sharing(&target.instance.id, &peer)
                        .await
                        .map_err(|e| e.message)
                })
                .await
                .and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(p) => s.preview = Some(p),
                    Err(e) => {
                        s.overview = None;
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
        let preview = self.preview.take();
        let was_enabled = self.overview.as_ref().is_some_and(|s| s.report.enabled);
        let deploying = matches!(action, SharingAction::Deploy { .. });
        if deploying && preview.is_none() {
            return;
        }
        self.busy = true;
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
                    s.notice = None;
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
        self.file.as_ref().is_some_and(|p| {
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
        let mut body = div().flex().flex_col().gap_3();
        if let Some((games, _)) = &self.games {
            body = body.child(
                crate::ui::column()
                    .gap_1()
                    .child(quiet("要管理的游戏", cx))
                    .child(
                        Field::new(games)
                            .accessibility_label("选择要管理的游戏")
                            .disabled(self.busy),
                    ),
            );
        }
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
                body = body.child(crate::ui::section("未启用受管硬链接"));
                if view.block_clone_capable {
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
                            (0, _, SharingState::Independent) => "未启用受管硬链接".into(),
                            (0, _, _) => "已登记，当前没有正在共享的文件".into(),
                            (_, true, _) => format!("已停止新增 · 仍有 {members} 个共享文件"),
                            (_, false, _) => format!("当前通过硬链接共享 {members} 个文件"),
                        },
                    ))
                    .when(!enrolled && !stopped, |d| {
                        d.child(quiet(
                            "只在你选择的两份游戏之间查找重复文件。版本隔离保持不变。",
                            cx,
                        ))
                    })
                    .when(report.enrolled_instances > 0, |d| {
                        d.child(quiet(
                            format!(
                                "所有游戏合计节省的文件分配量约为 {}。",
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
                    body = body.child(quiet("与哪份游戏共享？", cx)).child(
                        Field::new(&self.peers)
                            .accessibility_label("选择另一个实例")
                            .placeholder("选择另一份游戏，预览可节省的空间")
                            .disabled(self.busy),
                    );
                    if let Some(estimate) = &self.preview {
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
                        view.unavailable_reason.unwrap_or("还需要另一份由启动器安装或导入的游戏。两份游戏都要在资料区内的同一 NTFS 卷上。"),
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
                        .child(quiet("所有游戏的共享设置",cx))
                        .child(crate::ui::row().flex_wrap()
                            .when(report.enrolled_instances>0,|d|d.child(Button::new("sharing-audit").ghost()
                                .label("核对所有共享文件").disabled(self.busy)
                                .on_click(cx.listener(|s,_,_,cx|s.run(SharingAction::Status,"正在核对共享文件内容…",cx)))))
                            .when(report.enabled,|d|d.child(Button::new("sharing-stop-new").ghost()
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
        if let Some(confirmation) = self.confirm {
            let repair = matches!(confirmation, Confirmation::Repair);
            let stop_all = matches!(confirmation, Confirmation::StopAll);
            body = body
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
            })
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
