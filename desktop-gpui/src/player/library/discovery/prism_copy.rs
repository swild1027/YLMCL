use super::*;
use crate::{transfers::bytes, ui};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        input::Input,
    },
    prelude::FluentBuilder as _,
};
use std::sync::atomic::{AtomicBool, Ordering};
use ylmcl_contract::{DownloadRecipe, PrismCopyPreview};

struct Review {
    owner: WeakEntity<Discovery>,
    service: Arc<AppService>,
    files: FileWork,
    source: GameLocation,
    name: Entity<component::input::InputState>,
    stop: Arc<AtomicBool>,
    snapshot: Option<PrismCopyPreview>,
    problem: Option<String>,
    submitting: bool,
    details: crate::disclosure::Disclosure,
    _typing: Subscription,
}

impl Drop for Review {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Discovery {
    pub(super) fn review_prism(&self, item: &GameLocation, w: &mut Window, cx: &mut Context<Self>) {
        let Some(scan_id) = self.scan.as_ref().map(|s| s.scan_id.clone()) else {
            return;
        };
        let owner = cx.weak_entity();
        let stop = Arc::new(AtomicBool::new(false));
        let work_stop = stop.clone();
        let service = self.service.clone();
        let root = item.root.clone();
        let read = self
            .files
            .run(move || service.preview_prism_copy(&scan_id, &root, &work_stop));
        let focus = w.focused(cx);
        let review = cx.new(|cx| {
            let name =
                cx.new(|cx| component::input::InputState::new(w, cx).placeholder("为副本取个名字"));
            let sub = cx.subscribe(
                &name,
                |_: &mut Review, _, _: &component::input::InputEvent, cx| cx.notify(),
            );
            Review {
                owner,
                service: self.service.clone(),
                files: self.files.clone(),
                source: item.clone(),
                name,
                stop: stop.clone(),
                snapshot: None,
                problem: None,
                submitting: false,
                details: Default::default(),
                _typing: sub,
            }
        });
        review.update(cx, |_, cx| {
            let window = w.window_handle();
            cx.spawn(async move |panel, cx| {
                let result = read.await.and_then(|r| r.map_err(|e| e.message));
                let _ = window.update(cx, |_, w, cx| {
                    panel.update(cx, |s, cx| {
                        if s.stop.load(Ordering::Relaxed) {
                            return;
                        }
                        match result {
                            Ok(snapshot) => {
                                if let Some(request) = &snapshot.request {
                                    s.name.update(cx, |name, cx| {
                                        name.set_value(request.name.clone(), w, cx)
                                    });
                                }
                                s.problem = snapshot.problem.clone();
                                s.snapshot = Some(snapshot);
                            }
                            Err(e) => s.problem = Some(e),
                        }
                        cx.notify();
                    })
                });
            })
            .detach()
        });
        w.open_dialog(cx, move |dlg, w, cx| {
            let close = !review.read(cx).submitting;
            let focus = focus.clone();
            let stop = stop.clone();
            dlg.centered()
                .w((w.viewport_size().width - px(32.)).min(px(606.)))
                .title("导入为独立副本")
                .overlay_closable(close)
                .keyboard(close)
                .close_button(close)
                .child(review.clone())
                .on_close(move |_, w, cx| {
                    stop.store(true, Ordering::Relaxed);
                    if let Some(f) = focus.clone() {
                        w.defer(cx, move |w, cx| {
                            if f.is_rendered(w) {
                                f.focus(w, cx)
                            }
                        })
                    }
                })
        });
    }
}

impl Review {
    fn submit(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.submitting || self.stop.load(Ordering::Relaxed) {
            return;
        }
        let Some(mut request) = self.snapshot.as_ref().and_then(|v| v.request.clone()) else {
            return;
        };
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        request.name = name;
        self.submitting = true;
        self.problem = None;
        let service = self.service.clone();
        let action = self
            .files
            .run(move || service.start_download(DownloadRecipe::PreparePrismCopy(request)));
        let win = w.window_handle();
        let owner = self.owner.clone();
        cx.spawn(async move |panel, cx| {
            match action.await.and_then(|r| r.map_err(|e| e.message)) {
                Ok(task) => {
                    let _ = win.update(cx, |_, w, cx| {
                        if panel.upgrade().is_some() {
                            w.close_dialog(cx);
                        }
                        let _ = owner.update(cx, |d, cx| {
                            d.return_to_games(w, cx);
                            cx.emit(Changed::CopyStarted(task.task_id))
                        });
                    });
                }
                Err(message) => {
                    let _ = panel.update(cx, |s, cx| {
                        s.problem = Some(message);
                        s.submitting = false;
                        cx.notify();
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }
}

impl Render for Review {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.snapshot.as_ref();
        let request = view.and_then(|v| v.request.as_ref());
        let reading = view.is_none() && self.problem.is_none();
        let t = cx.theme();
        let dir = self.source.root.clone();
        let title = view.map(|v| v.name.clone()).unwrap_or_else(|| {
            dir.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        });
        let version = view
            .and_then(|v| v.minecraft.as_ref())
            .or(self.source.minecraft.as_ref());
        let detail = match version {
            Some(version) => format!(
                "Minecraft {version}  ·  {}",
                view.and_then(|v| v.loader.as_deref())
                    .unwrap_or("Prism / MultiMC")
            ),
            None => "Prism / MultiMC".to_owned(),
        };
        let mut body = ui::column()
            .gap_3()
            .id("prism-copy-details")
            .max_h((w.viewport_size().height - px(208.)).max(px(180.)))
            .overflow_y_scroll()
            .pr_2()
            .child(
                ui::row()
                    .gap_3()
                    .child(
                        img(crate::art::island(1))
                            .size(px(54.))
                            .object_fit(ObjectFit::Contain)
                            .flex_shrink_0(),
                    )
                    .child(
                        ui::column()
                            .gap_1()
                            .flex_1()
                            .child(ui::section(title).truncate())
                            .child(ui::note(detail, cx).truncate()),
                    )
                    .child(
                        Button::new("prism-copy-locate")
                            .ghost()
                            .icon(ui::icon(IconName::FolderOpen))
                            .label("原目录")
                            .tooltip(dir.display().to_string())
                            .disabled(self.submitting)
                            .on_click(move |_, _, cx| cx.reveal_path(&dir)),
                    ),
            );
        if reading {
            body = body.child(
                ui::row()
                    .py_4()
                    .child(ui::icon(IconName::ShieldCheck).text_color(t.primary))
                    .child(ui::note(
                        "正在核对原文件、组件和存储空间。现在取消不会创建副本。",
                        cx,
                    )),
            );
        }
        if let Some(preview) = view {
            let figure = |caption: &'static str, value: String| {
                ui::column()
                    .flex_1()
                    .gap_1()
                    .child(ui::note(caption, cx))
                    .child(ui::section(value).truncate())
            };
            body = body.child(
                ui::row()
                    .bg(t.secondary)
                    .rounded(px(10.))
                    .p_3()
                    .child(figure("源文件", format!("{} 个", preview.files)))
                    .child(figure("模组文件", format!("{} 个", preview.mods)))
                    .child(figure("世界", format!("{} 个", preview.worlds)))
                    .child(figure("内容大小", bytes(preview.bytes))),
            );
            body = body.child(
                self.details
                    .button("prism-files", "查看包含的内容", w, cx)
                    .aria_expanded(self.details.open())
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.details.toggle(cx.reduce_motion());
                        cx.notify();
                    })),
            );
            if self.details.open() {
                let entries = preview.groups.iter().map(|(name, (count, size))| {
                    ui::row()
                        .justify_between()
                        .child(div().text_sm().child(name.clone()))
                        .child(ui::note(format!("{count} 个文件  ·  {}", bytes(*size)), cx))
                });
                body = body.child(
                    ui::column()
                        .gap_2()
                        .px_2()
                        .children(entries)
                        .child(ui::note(
                            "版本定义用于生成启动配置。游戏内的脚本与模组只会作为文件复制。",
                            cx,
                        )),
                );
            }
            if let Some(req) = request {
                body = body
                    .child(
                        ui::column().gap_1().child(ui::note("副本名称", cx)).child(
                            Input::new(&self.name)
                                .id("prism-copy-name")
                                .aria_label("副本名称")
                                .disabled(self.submitting),
                        ),
                    )
                    .child(
                        ui::column()
                            .gap_1()
                            .child(
                                ui::note(format!("保存到  {}", req.destination.display()), cx)
                                    .truncate(),
                            )
                            .child(ui::note(
                                format!(
                                    "导入时另需约 {} 临时空间{}。不含游戏本体和 Java。",
                                    bytes(preview.temporary_bytes),
                                    preview
                                        .available_bytes
                                        .map(|v| format!("，当前可用 {}", bytes(v)))
                                        .unwrap_or_default()
                                ),
                                cx,
                            )),
                    );
            }
            for warning in &preview.warnings {
                body = body.child(ui::note(warning.clone(), cx));
            }
            if request.is_some() {
                body=body.child(ui::note(format!("原实例保留。日志、运行锁及已知账号文件等共略过 {} 项。不会执行原启动命令。",preview.excluded),cx))
                    .child(div().text_sm().child("副本创建后，可在游戏库安装对应版本再启动。"));
            }
        }
        if let Some(reason) = &self.problem {
            body = body.child(ui::message(reason.clone(), true, cx));
        }
        let owner = self.owner.clone();
        ui::column().w_full().gap_3().child(body).child(
            ui::row()
                .w_full()
                .justify_end()
                .when(!reading && request.is_none(), |row| {
                    row.child(
                        Button::new("prism-fallback")
                            .ghost()
                            .label("从导出包导入…")
                            .on_click(move |_, w, cx| {
                                w.close_dialog(cx);
                                let _ = owner.update(cx, |_, cx| cx.emit(Changed::Import));
                            }),
                    )
                })
                .child(
                    Button::new("cancel-prism-copy")
                        .ghost()
                        .label("取消")
                        .disabled(self.submitting)
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .when(request.is_some(), |row| {
                    row.child(
                        Button::new("confirm-prism-copy")
                            .primary()
                            .label(if self.submitting {
                                "正在提交…"
                            } else {
                                "创建独立副本"
                            })
                            .disabled(
                                self.submitting || self.name.read(cx).value().trim().is_empty(),
                            )
                            .on_click(cx.listener(|s, _, w, cx| s.submit(w, cx))),
                    )
                }),
        )
    }
}
