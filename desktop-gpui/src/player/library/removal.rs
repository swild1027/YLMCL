use crate::{Desktop, Page, file_work::FileWork};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::sync::Arc;
use ylmcl_app::AppService;
use ylmcl_contract::{
    DeleteLocalVersionRequest, LocalVersionDeletePreview, LocalVersionDeletePreviewRequest,
};

struct Delete {
    owner: WeakEntity<Desktop>,
    service: Arc<AppService>,
    files: FileWork,
    window: AnyWindowHandle,
    id: String,
    title: String,
    preview: Option<LocalVersionDeletePreview>,
    busy: bool,
    removed: bool,
    error: Option<String>,
}

impl Desktop {
    pub(super) fn review_library_delete(
        &self,
        id: String,
        title: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::Library
            || self.starting_install
            || self.launching
            || w.has_active_dialog(cx)
        {
            return;
        }
        let owner = cx.weak_entity();
        let form = cx.new(|cx| {
            let mut form = Delete {
                owner,
                service: self.service.clone(),
                files: self.files.clone(),
                window: w.window_handle(),
                id,
                title,
                preview: None,
                busy: false,
                removed: false,
                error: None,
            };
            form.inspect(cx);
            form
        });
        let restore = w.focused(cx);
        w.open_dialog(cx, move |d, w, cx| {
            let can_close = !form.read(cx).busy || form.read(cx).preview.is_none();
            let restore = restore.clone();
            let closing = form.clone();
            d.centered()
                .title("删除本机版本")
                .w((w.viewport_size().width - px(36.)).min(px(565.)))
                .overlay_closable(can_close)
                .close_button(can_close)
                .keyboard(can_close)
                .child(form.clone())
                .on_close(move |_, w, cx| {
                    if !closing.read(cx).removed
                        && let Some(f) = restore.clone()
                    {
                        w.defer(cx, move |w, cx| f.focus(w, cx))
                    }
                })
        });
    }

    fn deleted_library_row(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let next = self.library_rows.neighbor(id);
        self.registry_epoch += 1; // discard a read that began before deletion
        if self.player_preview.as_deref() == Some(id) {
            self.player_preview = None;
        }
        if let Some(shelf) = &mut self.shelf {
            std::sync::Arc::make_mut(&mut shelf.rows).retain(|r| r.instance.id != id);
            if shelf.selected.as_deref() == Some(id) {
                shelf.selected = None;
                shelf.login = Ok(None);
            }
        }
        // Returning or going forward must never reopen a retained editor
        // whose files were just removed.
        self.trail.forget_instance(id, cx);
        if self
            .manager
            .as_ref()
            .is_some_and(|m| m.read(cx).instance_id() == id)
        {
            self.manager = None;
        }
        self.library_rows.invalidate();
        self.refresh_player(None);
        self.discovery.update(cx, |d, cx| d.refresh(cx));
        if let Some(id) = next {
            self.restore_library_focus(id, w, cx);
        }
        cx.notify();
    }
}

impl Delete {
    fn inspect(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.preview = None;
        self.error = None;
        cx.notify();
        let service = self.service.clone();
        let id = self.id.clone();
        let job = self.files.run(move || {
            service
                .local_version_delete_preview(&LocalVersionDeletePreviewRequest { instance_id: id })
        });
        cx.spawn(async move |form, cx| {
            let result = job.await.and_then(|r| r.map_err(|e| e.message));
            let _ = form.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(preview) => s.preview = Some(preview),
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        let Some(preview) = self.preview.as_ref() else {
            return;
        };
        if self.busy {
            return;
        }
        let request = DeleteLocalVersionRequest {
            instance_id: preview.instance_id.clone(),
            confirmed_path: preview.version_dir.clone(),
            confirmation: preview.confirmation.clone(),
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let service = self.service.clone();
        let job = self
            .files
            .run(move || service.delete_local_version_confirmed(request));
        let window = self.window;
        let owner = self.owner.clone();
        cx.spawn(
            async move |form, cx| match job.await.and_then(|r| r.map_err(|e| e.message)) {
                Ok(receipt) => {
                    let _ = form.update(cx, |s, _| s.removed = true);
                    let _ = window.update(cx, |_, w, cx| {
                        w.close_dialog(cx);
                        let _ = owner.update(cx, |s, cx| {
                            s.deleted_library_row(&receipt.instance_id, w, cx)
                        });
                    });
                }
                Err(e) => {
                    let _ = form.update(cx, |s, cx| {
                        s.busy = false;
                        s.preview = None;
                        s.error = Some(e);
                        cx.notify();
                    });
                }
            },
        )
        .detach();
    }
}

impl Render for Delete {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let mut content = div().flex().flex_col().gap_3().child(
            div()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .child(self.title.clone()),
        );
        if let Some(target) = &self.preview {
            let scope = if !target.version_dir_exists {
                "版本目录已不存在，只会移除登记。"
            } else if target.managed {
                "将永久删除这个实例及其存档、Mod 和配置。"
            } else {
                "将永久删除这个版本目录及其中的文件，并移除登记。"
            };
            content = content
                .child(scope)
                .child(
                    div()
                        .id("library-delete-path")
                        .test_support()
                        .role(Role::Status)
                        .aria_label(target.version_dir.display().to_string())
                        .font_family("monospace")
                        .rounded(t.radius)
                        .bg(t.secondary)
                        .p_3()
                        .text_sm()
                        .child(target.version_dir.display().to_string()),
                )
                .when(!target.managed, |d| {
                    d.child(
                        div()
                            .text_sm()
                            .text_color(t.muted_foreground)
                            .child(format!(
                                "共用资源、库及其他版本保留在 {}。",
                                target.game_root.display()
                            )),
                    )
                });
        } else if self.busy {
            content = content.child(
                div()
                    .text_sm()
                    .text_color(t.muted_foreground)
                    .child("正在检查删除范围…"),
            );
        }
        content
            .children(self.error.iter().map(|e| {
                div()
                    .id("library-delete-error")
                    .role(Role::Alert)
                    .aria_label(e.clone())
                    .test_support()
                    .text_color(t.danger)
                    .text_sm()
                    .child(e.clone())
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("cancel-library-delete")
                            .outline()
                            .label("取消")
                            .disabled(self.busy && self.preview.is_some())
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .when(self.preview.is_some(), |d| {
                        d.child(
                            Button::new("confirm-library-delete")
                                .danger()
                                .label(if self.busy {
                                    "正在删除…"
                                } else if self
                                    .preview
                                    .as_ref()
                                    .is_some_and(|p| !p.version_dir_exists)
                                {
                                    "仅移除登记"
                                } else {
                                    "确认删除版本"
                                })
                                .disabled(self.busy)
                                .on_click(cx.listener(|s, _, _, cx| s.remove(cx))),
                        )
                    })
                    .when(self.error.is_some() && !self.busy, |d| {
                        d.child(
                            Button::new("retry-library-delete")
                                .outline()
                                .label("重新检查")
                                .on_click(cx.listener(|s, _, _, cx| s.inspect(cx))),
                        )
                    }),
            )
    }
}
