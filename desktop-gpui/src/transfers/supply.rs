use super::*;
use std::path::PathBuf;
impl Transfers {
    pub(crate) fn waiting_pack(&self) -> Option<&Snapshot> {
        let d = self.page.as_ref()?.detail.as_ref()?.as_ref().ok()?;
        (self.visible
            && self.selected.as_ref() == Some(&d.task_id)
            && !d.required_files.is_empty()
            && needs_files(d.state, &d.phase)
            && d.can_cancel)
            .then_some(d)
    }
    pub(crate) fn takes_pack_files(&self, paths: &[PathBuf]) -> bool {
        self.waiting_pack().is_some()
            && !paths.is_empty()
            && paths.iter().all(|path| {
                path.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("jar") || s.eq_ignore_ascii_case("zip"))
            })
    }
    pub(crate) fn drop_pack_files(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if let Some(d) = self.waiting_pack() {
            self.submit_files(
                d.task_id.clone(),
                d.execution_id.clone(),
                paths.to_vec(),
                cx,
            );
        }
    }
    fn submit_files(
        &mut self,
        id: String,
        execution: String,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.action_pending().is_some() {
            self.note = Some("正在处理这次操作，尚未接收文件。".into());
            cx.notify();
            return;
        }
        let service = self.service.clone();
        let target = (id.clone(), execution.clone());
        let task = self.runtime.spawn_blocking(move || {
            service
                .supply_pack_files(&id, &execution, paths)
                .map_err(|e| e.message)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.active_attempt() != Some((&target.0, &target.1))
                    || s.action_pending().is_some()
                {
                    return;
                }
                s.note = result.err();
                s.read(cx);
                cx.notify()
            });
        })
        .detach()
    }
    fn pick_files(&mut self, cx: &mut Context<Self>) {
        let Some(task) = self.waiting_pack() else {
            return;
        };
        let id = task.task_id.clone();
        let execution = task.execution_id.clone();
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("选择已下载的文件".into()),
        });
        cx.spawn(async move |view, cx| {
            let result = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = view.update(cx, |s, cx| {
                if s.active_attempt() != Some((&id, &execution)) {
                    return;
                }
                match result {
                    Ok(Some(files)) if !files.is_empty() => {
                        s.submit_files(id, execution, files, cx)
                    }
                    Err(e) => {
                        s.note = Some(e);
                        cx.notify()
                    }
                    _ => {}
                }
            });
        })
        .detach()
    }
    pub(super) fn supply_panel(d: &Snapshot, busy: bool, cx: &mut Context<Self>) -> Div {
        let ink = waiting_ink(cx);
        let heading = format!("还需补齐 {} 个文件", d.required_files.len());
        let mut panel = ui::panel(cx)
            .gap_2()
            .border_color(ink.opacity(0.36))
            .child(
                ui::row()
                    .flex_wrap()
                    .justify_between()
                    .child(
                        ui::row()
                            .child(ui::icon(Glyph::PackagePlus).text_color(ink))
                            .child(
                                div()
                                    .id("waiting-file-count")
                                    .role(Role::Status)
                                    .aria_label(heading.clone())
                                    .test_support()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(17.))
                                    .child(heading),
                            ),
                    )
                    .child(
                        Button::new("choose-pack-files")
                            .outline()
                            .icon(ui::icon(Glyph::FolderOpen))
                            .label("选择文件…")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.pick_files(cx))),
                    ),
            )
            .child(ui::note(
                "把对应版本的文件拖到这里，或保存到系统「下载」文件夹。核对通过后会自动继续安装。",
                cx,
            ));
        if let Some(note) = &d.file_feedback {
            panel = panel.child(ui::message(note.clone(), false, cx));
        }
        for (i, n) in d.required_files.iter().enumerate() {
            let name = n.path.rsplit('/').next().unwrap_or(&n.path);
            let page = n.page.clone();
            panel = panel.child(
                ui::row()
                    .py_2()
                    .gap_4()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        ui::column()
                            .flex_1()
                            .gap_1()
                            .child(
                                ui::row()
                                    .flex_wrap()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(n.project.clone()),
                                    )
                                    .child(ui::note(n.reason.clone(), cx)),
                            )
                            .child(ui::note(format!("{}   ·   {}", name, bytes(n.size)), cx)),
                    )
                    .child(
                        Button::new(("pack-file-page", i))
                            .outline()
                            .label(if n.unavailable {
                                "查看文件页"
                            } else {
                                "前往下载"
                            })
                            .tooltip("在浏览器打开这个版本的 CurseForge 文件页")
                            .on_click(move |_, _, cx| cx.open_url(&page)),
                    ),
            );
        }
        panel
    }
}
