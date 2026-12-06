use super::*;
use gpui_kit::component::{
    ActiveTheme, Disableable, WindowExt,
    button::{Button, ButtonVariants},
    input::{Textarea, TextareaState},
};

struct Exclusions {
    owner: WeakEntity<Discovery>,
    service: Arc<AppService>,
    files: FileWork,
    window: AnyWindowHandle,
    draft: Entity<TextareaState>,
    busy: bool,
    error: Option<String>,
}

impl Discovery {
    pub(super) fn open_exclusions(&self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        if self.busy || self.scan_id.is_some() {
            return;
        }
        let text = snapshot
            .excluded_roots
            .iter()
            .map(|p| p.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n");
        let owner = cx.weak_entity();
        let editor = cx.new(|cx| Exclusions {
            owner,
            service: self.service.clone(),
            files: self.files.clone(),
            window: w.window_handle(),
            draft: cx.new(|cx| TextareaState::new(w, cx).rows(6).default_value(text)),
            busy: false,
            error: None,
        });
        let restore = w.focused(cx);
        w.open_dialog(cx, move |d, w, cx| {
            let can = !editor.read(cx).busy;
            let restore = restore.clone();
            d.centered()
                .title("管理排除目录")
                .w((w.viewport_size().width - px(36.)).min(px(570.)))
                .keyboard(can)
                .close_button(can)
                .overlay_closable(can)
                .child(editor.clone())
                .on_close(move |_, w, cx| {
                    if let Some(f) = restore.clone() {
                        w.defer(cx, move |w, cx| f.focus(w, cx))
                    }
                })
        });
    }

    pub(super) fn confirm_deep(&self, w: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let restore = w.focused(cx);
        w.open_dialog(cx, move |d, w, cx| {
            let action = owner.clone();
            let restore = restore.clone();
            d.centered().title("在固定磁盘上查找 Minecraft 目录")
                .w((w.viewport_size().width - px(36.)).min(px(500.)))
                .child(div().flex().flex_col().gap_4()
                    .child(div().text_color(cx.theme().muted_foreground).child(
                        "先检查已知目录，再查找本机固定磁盘上的其它游戏目录。深度扫描只提供候选，不自动加入版本库；扫描时可以继续使用启动器。"
                    ))
                    .child(div().flex().flex_wrap().justify_end().gap_2()
                        .child(Button::new("dismiss-deep-version-scan").ghost().label("取消")
                            .on_click(|_, w, cx| w.close_dialog(cx)))
                        .child(Button::new("confirm-deep-version-scan").primary().label("开始深度扫描")
                            .on_click(move |_, w, cx| {
                                w.close_dialog(cx);
                                let _ = action.update(cx, |s, cx| s.start(true, cx));
                            }))))
                .on_close(move |_, w, cx| if let Some(f) = restore.clone() {
                    w.defer(cx, move |w, cx| f.focus(w, cx))
                })
        });
    }
}

impl Exclusions {
    fn pick(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择要排除的目录".into()),
        });
        let window = self.window;
        cx.spawn(async move |form, cx| {
            let result = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = window.update(cx, |_, w, cx| {
                form.update(cx, |s, cx| {
                    s.busy = false;
                    match result {
                        Ok(Some(paths)) => {
                            if let Some(path) = paths.into_iter().next() {
                                let mut new = s.draft.read(cx).value().trim_end().to_owned();
                                if !new.is_empty() {
                                    new.push('\n');
                                }
                                new.push_str(&path.to_string_lossy());
                                s.draft.update(cx, |i, cx| i.set_value(new, w, cx));
                            }
                        }
                        Ok(None) => {}
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let roots: Vec<PathBuf> = self
            .draft
            .read(cx)
            .value()
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect();
        self.busy = true;
        self.error = None;
        cx.notify();
        let service = self.service.clone();
        let job = self
            .files
            .run(move || service.set_version_discovery_exclusions(roots));
        let win = self.window;
        let owner = self.owner.clone();
        cx.spawn(async move |form, cx| {
            let result = job.await.and_then(|r| r.map_err(|e| e.message));
            let _ = win.update(cx, |_, w, cx| match result {
                Ok(()) => {
                    w.close_dialog(cx);
                    let _ = owner.update(cx, |s, cx| s.exclusions_saved(w, cx));
                }
                Err(e) => {
                    let _ = form.update(cx, |s, cx| {
                        s.busy = false;
                        s.error = Some(e);
                        cx.notify();
                    });
                }
            });
        })
        .detach();
    }
}

impl Render for Exclusions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap_3()
            .child(div().text_sm().text_color(cx.theme().muted_foreground)
                .child("这个目录及其子目录将从版本库隐藏，扫描也会跳过。不会删除文件、存档或登记；移除对应条目即可恢复。"))
            .child(div().flex().flex_col().gap_2()
                .child("排除目录 · 每行一个绝对路径")
                .child(div().id("library-exclusion-draft").test_support().child(Textarea::new(&self.draft)
                    .aria_label("排除目录，每行一个绝对路径").disabled(self.busy))))
            .child(div().child(Button::new("pick-library-exclusion").outline().label("选择要排除的目录…")
                .disabled(self.busy).on_click(cx.listener(|s, _, _, cx| s.pick(cx)))))
            .children(self.error.as_ref().map(|e| div().id("library-exclusion-error").role(Role::Alert)
                .aria_label(e.clone()).test_support().text_sm().text_color(cx.theme().danger).child(e.clone())))
            .child(div().flex().justify_end().gap_2()
                .child(Button::new("cancel-library-exclusions").ghost().label("取消")
                    .disabled(self.busy).on_click(|_, w, cx| w.close_dialog(cx)))
                .child(Button::new("save-library-exclusions").primary().label("保存排除目录")
                    .disabled(self.busy).on_click(cx.listener(|s, _, _, cx| s.save(cx)))))
    }
}
