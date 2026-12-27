use super::*;
use crate::ui;
use gpui_kit::component::{Disableable, checkbox::Checkbox};
use std::collections::BTreeSet;
use ylmcl_app::{SharingControl, SharingProgress, SharingScan};

pub(super) struct Selection {
    app: Arc<AppService>,
    files: FileWork,
    entries: Arc<Vec<crate::player::Row>>,
    games: BTreeSet<String>,
    chosen: BTreeSet<usize>,
    plan: Option<SharingScan>,
    page: usize,
    busy: Option<&'static str>,
    error: Option<String>,
    done: Option<usize>,
    stopped: bool,
    work: Option<Entity<SharingWork>>,
}

pub(crate) fn open_selection(
    owner: &WeakEntity<Desktop>,
    preferred: Option<String>,
    w: &mut Window,
    cx: &mut App,
) {
    let Some(desktop) = owner.upgrade() else {
        return;
    };
    let d = desktop.read(cx);
    let Some(shelf) = d.shelf.as_ref() else {
        return;
    };
    let entries = shelf.rows.clone();
    let app = d.service.clone();
    let files = d.files.clone();
    let view = cx.new(|_| Selection {
        app,
        files,
        entries,
        games: preferred.into_iter().collect(),
        chosen: BTreeSet::new(),
        plan: None,
        page: 0,
        busy: None,
        error: None,
        done: None,
        stopped: false,
        work: None,
    });
    show(view, "游戏文件去重".into(), |s| s.busy.is_some(), w, cx);
}

pub(super) struct SharingWork {
    control: SharingControl,
    initial: &'static str,
    progress: Option<SharingProgress>,
    _watch: Task<()>,
}

impl Drop for SharingWork {
    fn drop(&mut self) {
        self.control.cancel();
    }
}
impl SharingWork {
    pub(super) fn start(initial: &'static str, cx: &mut App) -> (SharingControl, Entity<Self>) {
        let control = SharingControl::default();
        let mut updates = control.subscribe();
        let entity = cx.new(|cx: &mut Context<Self>| Self {
            control: control.clone(),
            initial,
            progress: None,
            _watch: cx.spawn(async move |v, cx| {
                // Sample the current operation on GPUI's own scheduler. Never
                // wake a foreground task from the filesystem or HTTP worker.
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(90))
                        .await;
                    if !updates.has_changed().unwrap_or(false) {
                        continue;
                    }
                    let update = *updates.borrow_and_update();
                    if v.update(cx, |s, cx| {
                        s.progress = Some(update);
                        cx.notify();
                    })
                    .is_err()
                    {
                        break;
                    }
                }
            }),
        });
        (control, entity)
    }
}
impl Render for SharingWork {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stopping = self.control.cancelled();
        let busy = self.initial;
        let fraction = match self.progress {
            Some(
                SharingProgress::Verifying { done, total }
                | SharingProgress::Checking { done, total }
                | SharingProgress::Linking { done, total },
            ) if total > 0 => Some(done as f32 / total as f32),
            _ => None,
        };
        let (title, detail, writing) = match self.progress {
            Some(SharingProgress::Scanning(n)) => (
                format!("已比对 {n} 个文件"),
                "这里只读取文件，不会更改游戏。",
                false,
            ),
            Some(SharingProgress::Sources) => (
                "正在核对 Modrinth 发行记录".into(),
                "只发送文件指纹，不上传文件或路径。",
                false,
            ),
            Some(SharingProgress::Verifying { done, total }) => (
                format!("核对发行原件 · {done} / {total}"),
                "正在确认原件可下载。无法快速核对时会下载完整文件。",
                false,
            ),
            Some(SharingProgress::Checking { done, total }) => (
                format!("复查本地文件 · 已完成 {done} / {total} 组"),
                "可以停止剩余任务。已完成的组会保留。",
                false,
            ),
            Some(SharingProgress::Linking { done, total }) => (
                format!("建立硬链接 · 已完成 {done} / {total} 组"),
                "当前批次写完后可停止。已完成的组会保留。",
                true,
            ),
            None => (
                busy.to_owned(),
                "可取消，本次操作不会改动存档和配置。",
                false,
            ),
        };
        ui::column()
            .gap_3()
            .child(
                div()
                    .id("dedup-progress")
                    .test_support()
                    .role(Role::Status)
                    .aria_label(title.clone())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when_some(fraction, |d, p| {
                d.child(
                    div()
                        .w_full()
                        .h(px(5.))
                        .rounded_full()
                        .bg(cx.theme().secondary)
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(cx.theme().primary)
                                .w(relative(p)),
                        ),
                )
            })
            .child(quiet(
                if stopping {
                    "正在等待当前操作安全结束，请稍候。"
                } else {
                    detail
                },
                cx,
            ))
            .child(
                actions(cx).child(
                    Button::new("dedup-cancel")
                        .outline()
                        .label(if stopping {
                            "正在停止…"
                        } else if writing {
                            "本批后停止"
                        } else {
                            "取消"
                        })
                        .disabled(stopping)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.control.cancel();
                            cx.notify();
                        })),
                ),
            )
    }
}
impl Selection {
    fn begin(&mut self, initial: &'static str, cx: &mut Context<Self>) -> SharingControl {
        let (control, work) = SharingWork::start(initial, cx);
        self.busy = Some(initial);
        self.work = Some(work);
        self.stopped = false;
        control
    }
    fn finish_work(&mut self, cx: &App) -> bool {
        self.busy = None;
        self.work
            .take()
            .is_some_and(|task| task.read(cx).control.cancelled())
    }
    fn label(&self, id: &str) -> String {
        self.entries
            .iter()
            .find(|r| r.instance.id == id)
            .map(|r| r.display_name())
            .unwrap_or_else(|| id.to_owned())
    }
    fn scan(&mut self, online: bool, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let app = self.app.clone();
        let ids = self.games.clone();
        let work = self.files.clone();
        let plan = self.plan.take();
        self.error = None;
        if !online {
            self.chosen.clear();
        }
        self.page = 0;
        let control = self.begin(
            if online {
                "正在向 Modrinth 核验发行记录…"
            } else {
                "正在本机比对文件内容…"
            },
            cx,
        );
        cx.spawn(async move |v, cx| {
            let result = if let Some(mut plan) = plan.filter(|_| online) {
                work.run_async(async move {
                    let error = app
                        .check_sources_controlled(&mut plan, &control)
                        .await
                        .err()
                        .map(|e| e.message);
                    (plan, error)
                })
                .await
            } else {
                work.run(move || app.scan_sharing_controlled(ids, &control))
                    .await
                    .and_then(|r| r.map(|p| (p, None)).map_err(|e| e.message))
            };
            let _ = v.update(cx, |s, cx| {
                if s.finish_work(cx) {
                    s.stopped = true;
                    s.done = Some(0);
                    cx.notify();
                    return;
                }
                match result {
                    Ok((plan, error)) => {
                        s.error = error;
                        if !online {
                            s.chosen
                                .extend((0..plan.count()).filter(|i| !plan.external(*i)));
                        }
                        s.plan = Some(plan)
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn apply(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() || self.chosen.is_empty() {
            return;
        }
        let Some(plan) = self.plan.take() else { return };
        let files = self.files.clone();
        let app = self.app.clone();
        let choice = std::mem::take(&mut self.chosen);
        let control = self.begin("正在准备核对所选文件…", cx);
        let total = choice.len();
        cx.spawn(async move |v, cx| {
            let result = files
                .run_async(async move {
                    app.apply_sharing_controlled(Arc::new(plan), choice, control)
                        .await
                })
                .await
                .and_then(|r| r.map_err(|e| e.message));
            let _ = v.update(cx, |s, cx| {
                let cancelled = s.finish_work(cx);
                match result {
                    Ok(n) => {
                        s.stopped = cancelled && n < total;
                        s.done = Some(n)
                    }
                    Err(e) => s.error = Some(format!("请重新扫描并核对现有共享。{e}")),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn games(&self, w: &Window, cx: &Context<Self>) -> Div {
        let all = self.games.len() == self.entries.len();
        let mut body = ui::column()
            .gap_2()
            .child(
                ui::toolbar()
                    .child(ui::section("选择要一起去重的游戏"))
                    .child(
                        Button::new("dedup-all")
                            .outline()
                            .label(if all { "取消全选" } else { "全选游戏" })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.games.clear();
                                if !all {
                                    s.games
                                        .extend(s.entries.iter().map(|r| r.instance.id.clone()));
                                }
                                cx.notify()
                            })),
                    ),
            )
            .child(ui::note(
                "只在本机查找重复文件。存档、配置和个人改动保持独立。",
                cx,
            ));
        if let Some(e) = &self.error {
            body = body.child(message("dedup-error", e.clone(), true, cx));
        }
        for (i, row) in self.entries.iter().enumerate() {
            let id = row.instance.id.clone();
            let active = self.games.contains(&id);
            let name = row.display_name();
            let kind = if id.starts_with("local-") {
                "原目录"
            } else {
                "游戏库"
            };
            let label = format!("{}　·　{}", kind, crate::player::subtitle(&row.instance));
            body = body.child(
                ui::row()
                    .w_full()
                    .min_w_0()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(if active {
                        cx.theme().primary
                    } else {
                        cx.theme().border
                    })
                    .child(
                        Checkbox::new(("dedup-game", i))
                            .w_full()
                            .accessibility_label(name.clone())
                            .checked(active)
                            .on_click(cx.listener(move |s, on, _, cx| {
                                if *on {
                                    s.games.insert(id.clone());
                                } else {
                                    s.games.remove(&id);
                                }
                                cx.notify()
                            }))
                            .child(
                                ui::row()
                                    .w_full()
                                    .flex_wrap()
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                                    .child(quiet(label, cx)),
                            ),
                    ),
            )
        }
        let footer = actions(cx)
            .child(quiet(
                format!("已选 {} / {} 份游戏", self.games.len(), self.entries.len()),
                cx,
            ))
            .child(
                Button::new("dedup-close")
                    .outline()
                    .label("取消")
                    .on_click(|_, w, cx| w.close_dialog(cx)),
            )
            .child(
                Button::new("dedup-scan")
                    .primary()
                    .label("查找重复文件")
                    .disabled(self.games.len() < 2)
                    .on_click(cx.listener(|s, _, _, cx| s.scan(false, cx))),
            );
        surface(w, body, footer)
    }
    fn review(&self, plan: &SharingScan, w: &Window, cx: &Context<Self>) -> Div {
        let total: u64 = (0..plan.count())
            .filter(|i| !plan.checked_online() || plan.verified(*i))
            .map(|i| plan.savings(i))
            .sum();
        let external = (0..plan.count()).filter(|i| plan.external(*i)).count();
        let unknown = (0..plan.count()).filter(|i| !plan.verified(*i)).count();
        let mut body = ui::column().gap_3().child(message(
            "dedup-amount",
            format!(
                "{} 份游戏 · {} 组重复文件 · {} {}",
                self.games.len(),
                plan.count(),
                if plan.checked_online() {
                    "核验后最多可省"
                } else {
                    "重复占用约"
                },
                bytes(total)
            ),
            false,
            cx,
        ));
        if plan.common_roots > 0 {
            body=body.child(quiet("同一游戏目录的原版贴图、声音和依赖库本来就共用一套。不同原目录分别核对，不跨目录链接。",cx))
        }
        let mut categories = ui::row().flex_wrap().gap_2();
        for category in ["游戏资源", "游戏程序与依赖", "模组", "资源包", "光影"] {
            let size = (0..plan.count())
                .filter(|i| {
                    plan.category(*i) == category && (!plan.checked_online() || plan.verified(*i))
                })
                .map(|i| plan.savings(i))
                .sum::<u64>();
            if size > 0 {
                categories = categories.child(ui::tag(
                    format!("{category} {}", bytes(size)),
                    cx.theme().primary,
                ));
            }
        }
        if plan.count() > 0 {
            body = body.child(categories)
        }
        if plan.linked > 0 {
            body = body.child(quiet(
                format!("已登记的 {} 项共享文件不重复计算。", plan.linked),
                cx,
            ));
        }
        if let Some(e) = &self.error {
            body = body.child(message("dedup-error", e.clone(), true, cx));
        }
        if external > 0 && !plan.checked_online() {
            body=body.child(ui::column().gap_2()
                .child(ui::note(format!("原目录中有 {external} 组待核验。仅将这些文件的 SHA-1 指纹发给 Modrinth，不上传文件和路径。核验后由你勾选。"),cx))
                .child(Button::new("dedup-verify").primary().label("核验原目录文件").on_click(cx.listener(|s,_,_,cx|s.scan(true,cx)))));
        } else if unknown > 0 {
            body = body.child(quiet(
                format!("{unknown} 组缺少 Modrinth 发行记录，保持独立。"),
                cx,
            ))
        }
        if plan.count() == 0 {
            body = body.child(ui::section("没有需要合并的文件")).child(quiet(
                "请检查所选游戏是否有同名且内容相同的文件，或已通过硬链接共享。",
                cx,
            ))
        }
        if plan.count() > unknown {
            body=body.child(ui::message("确认后仅为勾选项建立硬链接。请先关闭游戏和其他启动器，手动修改前退出共享。原目录文件优先核对发行指纹和下载可用性，必要时下载完整原件。",true,cx));
        }
        if plan.count() > unknown {
            let all = self.chosen.len() == plan.count() - unknown;
            body = body.child(
                Button::new("dedup-toggle")
                    .outline()
                    .label(if all {
                        "取消全部勾选".to_string()
                    } else {
                        format!("勾选全部可处理项（共 {} 组）", plan.count() - unknown)
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.chosen.clear();
                        if !all && let Some(p) = &s.plan {
                            s.chosen.extend((0..p.count()).filter(|i| p.verified(*i)));
                        }
                        cx.notify()
                    })),
            );
        }
        let pages = plan.count().div_ceil(10);
        if pages > 1 {
            body = body.child(
                ui::row()
                    .gap_2()
                    .child(
                        Button::new("dedup-prev")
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
                        Button::new("dedup-next")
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
        let order = (0..plan.count())
            .filter(|i| plan.verified(*i))
            .chain((0..plan.count()).filter(|i| !plan.verified(*i)));
        for i in order.skip(self.page * 10).take(10) {
            let names = plan
                .participants(i)
                .zip(plan.filenames(i))
                .map(|(id, path)| {
                    let mut name = self.label(id);
                    if path != plan.path(i) {
                        name.push_str(&format!("（{}）", path.rsplit('/').next().unwrap_or(path)));
                    }
                    name
                })
                .collect::<Vec<_>>();
            let file = plan.path(i);
            let status = if plan.verified(i) {
                "预计节省"
            } else if plan.checked_online() {
                "保留独立"
            } else {
                "待核验"
            };
            let name = file.rsplit('/').next().unwrap_or(file);
            body = body.child(
                ui::column()
                    .gap_1()
                    .child(
                        Checkbox::new(("dedup-file", i))
                            .label(format!("{name}　{status} {}", bytes(plan.savings(i))))
                            .checked(self.chosen.contains(&i))
                            .disabled(!plan.verified(i))
                            .on_click(cx.listener(move |s, on, _, cx| {
                                if *on {
                                    s.chosen.insert(i);
                                } else {
                                    s.chosen.remove(&i);
                                }
                                cx.notify()
                            })),
                    )
                    .child(
                        quiet(format!("{} · {}", plan.category(i), names.join("、")), cx).pl_5(),
                    ),
            );
        }
        if !plan.skipped.is_empty() {
            body = body.child(ui::section(format!("{} 份游戏未参与", plan.skipped.len())));
            for (id, reason) in &plan.skipped {
                body = body.child(quiet(format!("{}　{}", self.label(id), reason), cx));
            }
        }
        let savings = self.chosen.iter().map(|i| plan.savings(*i)).sum();
        let footer = actions(cx)
            .child(quiet(
                format!(
                    "已选 {} 组 · 预计节省 {}",
                    self.chosen.len(),
                    bytes(savings)
                ),
                cx,
            ))
            .child(
                Button::new("dedup-back")
                    .outline()
                    .label("重新选择")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.plan = None;
                        s.chosen.clear();
                        cx.notify()
                    })),
            )
            .child(
                Button::new("dedup-apply")
                    .primary()
                    .label("确认去重")
                    .disabled(self.chosen.is_empty())
                    .on_click(cx.listener(|s, _, _, cx| s.apply(cx))),
            );
        surface(w, body, footer)
    }
}
impl Render for Selection {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(work) = &self.work {
            return ui::column().child(work.clone());
        }
        if let Some(n) = self.done {
            let (title, detail) = if self.stopped && n == 0 {
                ("已取消".to_owned(), "本次没有建立新的硬链接。")
            } else if self.stopped {
                (
                    format!("已停止 · 已完成 {n} 组"),
                    "已完成的硬链接会保留，剩余文件未处理。可在「管理已有链接」中退出共享。",
                )
            } else {
                (
                    format!("已完成 {n} 组文件去重"),
                    "存档和配置仍各自独立。手动修改共享文件前，请在「管理已有链接」中退出共享。",
                )
            };
            return surface(
                w,
                ui::column()
                    .gap_2()
                    .child(message("dedup-complete", title, false, cx))
                    .child(quiet(detail, cx)),
                actions(cx).child(
                    Button::new("dedup-finish")
                        .primary()
                        .label("完成")
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                ),
            );
        }
        if let Some(plan) = &self.plan {
            return self.review(plan, w, cx);
        }
        self.games(w, cx)
    }
}
