use crate::{Desktop, Page, file_work::FileWork};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        notification::Notification,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{
    cell::Cell,
    sync::Arc,
    time::{Duration, Instant},
};
use ylmcl_app::{AppService, VersionRemovalProgress};
use ylmcl_contract::{
    DeleteLocalVersionRequest, LocalVersionDeletePreview, LocalVersionDeletePreviewRequest,
};

pub(crate) struct Removal {
    pub(super) id: String,
    pub(super) view: Entity<Activity>,
}

pub(super) struct Activity {
    title: String,
    progress: VersionRemovalProgress,
}

struct Delete {
    owner: WeakEntity<Desktop>,
    service: Arc<AppService>,
    files: FileWork,
    window: AnyWindowHandle,
    id: String,
    title: String,
    preview: Option<LocalVersionDeletePreview>,
    checking: Option<(LocalVersionDeletePreview, usize)>,
    progress: Option<Task<()>>,
    submitted: bool,
    cancel: FocusHandle,
    busy: bool,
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
        if self.deleting.is_some() {
            w.push_notification("上一份游戏还在删除，请等它完成后再删除下一份。", cx);
            return;
        }
        if self.page != Page::Library
            || self.starting_install
            || self.game_launch.active()
            || w.has_active_dialog(cx)
        {
            return;
        }
        self.delete_form(id, title, None, w, cx);
    }

    fn delete_form(
        &self,
        id: String,
        title: String,
        error: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                checking: None,
                progress: None,
                submitted: false,
                cancel: cx.focus_handle(),
                busy: false,
                error,
            };
            if form.error.is_none() {
                form.inspect(cx);
            }
            form
        });
        let restore = w.focused(cx);
        let cancel = form.read(cx).cancel.clone();
        w.open_dialog(cx, move |d, w, _| {
            let restore = restore.clone();
            let closing = form.clone();
            d.centered()
                .entrance(gpui_kit::component::dialog::DialogEntrance::Fade)
                .title("删除游戏")
                .w((w.viewport_size().width - px(36.)).min(px(565.)))
                .child(form.clone())
                .on_close(move |_, w, cx| {
                    // Closing a preview cancels only the read. A confirmed
                    // operation lives on its library row until the receipt.
                    if !closing.read(cx).submitted {
                        closing.update(cx, |s, _| s.progress = None);
                        if let Some(f) = restore.clone() {
                            w.defer(cx, move |w, cx| f.focus(w, cx))
                        }
                    }
                })
        });
        cancel.focus(w, cx);
    }
    pub(crate) fn removing(&self, id: &str) -> bool {
        self.deleting.as_ref().is_some_and(|d| d.id == id)
    }
    fn deleted_library_row(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let next = self.library_rows.neighbor(id);
        self.home_selection.removed(id);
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
        self.refresh_player();
        self.discovery.update(cx, |d, cx| d.refresh(cx));
        if self.page == Page::Library
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && let Some(id) = next
        {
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
        self.checking = None;
        // At most one pending update. Closing the dialog drops the receiver,
        // which also tells the storage worker to stop at its next checkpoint.
        let (updates, mut rx) = tokio::sync::watch::channel(None);
        self.progress = Some(cx.spawn(async move |form, cx| {
            while rx.changed().await.is_ok() {
                let next = rx.borrow_and_update().clone();
                if form
                    .update(cx, |s, cx| {
                        s.checking = next;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
        let job = self.files.run(move || {
            let last = Cell::<Option<Instant>>::new(None);
            service.review_local_version_delete(
                &LocalVersionDeletePreviewRequest { instance_id: id },
                |target, n| {
                    if updates.is_closed() {
                        return false;
                    }
                    if last
                        .get()
                        .is_none_or(|t| t.elapsed() >= Duration::from_millis(120))
                    {
                        last.set(Some(Instant::now()));
                        return updates.send(Some((target.clone(), n))).is_ok();
                    }
                    true
                },
            )
        });
        cx.spawn(async move |form, cx| {
            let result = job.await.and_then(|r| r.map_err(|e| e.message));
            let _ = form.update(cx, |s, cx| {
                s.progress = None;
                s.checking = None;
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

    fn remove(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(preview) = self.preview.as_ref() else {
            return;
        };
        if self.busy {
            return;
        }
        let ticket = cx.new(|_| Activity {
            title: self.title.clone(),
            progress: VersionRemovalProgress::Checking(0),
        });
        if !self
            .owner
            .update(cx, |s, cx| {
                if s.deleting.is_some()
                    || s.game_launch.active()
                    || s.starting_install
                    || s.page != Page::Library
                {
                    return false;
                }
                s.deleting = Some(Removal {
                    id: self.id.clone(),
                    view: ticket.clone(),
                });
                cx.notify();
                true
            })
            .unwrap_or(false)
        {
            w.push_notification("游戏状态已变化，请重新打开删除确认。", cx);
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
        self.submitted = true;
        let (tx, mut rx) = tokio::sync::watch::channel(VersionRemovalProgress::Checking(0));
        let activity = ticket.downgrade();
        cx.spawn(async move |_, cx| {
            while rx.changed().await.is_ok() {
                let state = *rx.borrow_and_update();
                if activity
                    .update(cx, |s, cx| {
                        s.progress = state;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let job = self.files.run(move || {
            let last = Cell::new(Instant::now());
            service.delete_local_version_with_progress(request, |state| {
                if matches!(state, VersionRemovalProgress::Removing { removed: 0, .. })
                    || last.get().elapsed() >= Duration::from_millis(120)
                {
                    last.set(Instant::now());
                    let _ = tx.send(state);
                }
            })
        });
        let window = self.window;
        let owner = self.owner.clone();
        w.close_dialog(cx);
        cx.spawn(async move |_, cx| {
            let result = job.await.and_then(|r| r.map_err(|e| e.message));
            let _ = window.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if s.deleting.as_ref().is_none_or(|d| d.view != ticket) {
                        return;
                    }
                    let removal = s.deleting.take().unwrap();
                    #[cfg(windows)]
                    s.game_write_finished(result.is_ok());
                    let name = ticket.read(cx).title.clone();
                    match result {
                        Ok(receipt) => {
                            s.deleted_library_row(&receipt.instance_id, w, cx);
                            let text = if receipt.directory_deleted {
                                format!("已删除「{name}」")
                            } else {
                                format!("已移除「{name}」的登记")
                            };
                            w.push_notification(
                                Notification::success(text).placement(Anchor::BottomRight),
                                cx,
                            );
                        }
                        Err(e) => {
                            // A partial removal can leave the game damaged.
                            // Refresh the real library and never dismiss a
                            // different dialog the player may have opened.
                            s.refresh_player();
                            if s.page == Page::Library
                                && !w.has_active_dialog(cx)
                                && !w.has_active_sheet(cx)
                            {
                                s.delete_form(removal.id, name, Some(e), w, cx);
                            } else {
                                w.push_notification(
                                    Notification::warning(e)
                                        .title(format!("「{name}」未能完成删除"))
                                        .autohide(false),
                                    cx,
                                );
                            }
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }
}

impl Render for Activity {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = match self.progress {
            VersionRemovalProgress::Checking(0) => "正在核对文件…".to_string(),
            VersionRemovalProgress::Checking(n) => format!("正在核对 · 已检查 {n} 项"),
            VersionRemovalProgress::Removing { removed, total } if removed == total => {
                "正在清理登记…".to_string()
            }
            VersionRemovalProgress::Removing { removed, total } => {
                format!("正在删除 · {removed} / {total} 项")
            }
        };
        let t = cx.theme();
        crate::ui::row()
            .w_full()
            .px_4()
            .gap_3()
            .child(
                crate::ui::icon(gpui_kit::assets::IconName::Trash).text_color(t.muted_foreground),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .id("library-delete-progress")
                    .test_support()
                    .role(Role::Status)
                    .aria_label(label.clone())
                    .text_color(t.muted_foreground)
                    .text_sm()
                    .child(label),
            )
    }
}
impl Render for Delete {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.submitted {
            return div();
        }
        let t = cx.theme();
        let mut content = div()
            .id("delete-scope-scroll")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_shrink_0()
                    .child(self.title.clone()),
            );
        if let Some(target) = self
            .preview
            .as_ref()
            .or_else(|| self.checking.as_ref().map(|(scope, _)| scope))
        {
            let scope = if !target.version_dir_exists {
                "版本目录已不存在，只会移除登记。"
            } else if target.managed {
                "会永久删除这份游戏，包括存档、模组和配置。确认后可在游戏库查看进度。"
            } else {
                "确认后将永久删除这个版本目录及其中的文件，并移除登记。"
            };
            content = content
                .child(div().flex_shrink_0().child(scope))
                .child(
                    div()
                        .id("library-delete-path")
                        .flex_shrink_0()
                        .test_support()
                        .role(Role::Status)
                        .aria_label(target.version_dir.display().to_string())
                        .font_family("monospace")
                        .rounded(t.radius)
                        .bg(t.secondary)
                        .p_3()
                        .text_sm()
                        .child(
                            target
                                .version_dir
                                .display()
                                .to_string()
                                .replace('\\', "\\\u{200b}"),
                        ),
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
                    .child("正在定位游戏目录…"),
            );
        }
        let content = content.children(self.error.iter().map(|e| {
            div()
                .id("library-delete-error")
                .role(Role::Alert)
                .aria_label(e.clone())
                .test_support()
                .text_color(t.danger)
                .text_sm()
                .child(e.clone())
        }));
        let status = self.checking.as_ref().map(|(_, n)| {
            if *n == 0 {
                "正在核对文件…".to_string()
            } else {
                format!("正在核对 · 已检查 {n} 项")
            }
        });
        // Keep the cancel target stationary from the very first frame.
        // The destructive action cannot receive focus or clicks until reviewed.
        let ready = self.preview.is_some() && !self.busy;
        div()
            .h((w.viewport_size().height - px(160.)).clamp(px(148.), px(224.)))
            .flex()
            .flex_col()
            .gap_3()
            .child(content)
            .child(
                crate::ui::row()
                    .w_full()
                    .flex_shrink_0()
                    .child(div().flex_1().min_w_0().when_some(status, |d, text| {
                        d.child(
                            div()
                                .id("library-delete-progress")
                                .test_support()
                                .role(Role::Status)
                                .aria_label(text.clone())
                                .text_color(t.muted_foreground)
                                .text_sm()
                                .child(text),
                        )
                    }))
                    .child(
                        Button::new("cancel-library-delete")
                            .track_focus(&self.cancel)
                            .outline()
                            .label("取消")
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.progress = None;
                                w.close_dialog(cx)
                            })),
                    )
                    .map(|bar| {
                        if self.error.is_some() {
                            bar.child(
                                Button::new("retry-library-delete")
                                    .w(px(120.))
                                    .outline()
                                    .label("重新检查")
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        s.cancel.focus(w, cx);
                                        s.inspect(cx)
                                    })),
                            )
                        } else {
                            bar.child(
                                Button::new("confirm-library-delete")
                                    .w(px(120.))
                                    .danger()
                                    .label(
                                        if self
                                            .preview
                                            .as_ref()
                                            .is_some_and(|p| !p.version_dir_exists)
                                        {
                                            "仅移除登记"
                                        } else {
                                            "永久删除"
                                        },
                                    )
                                    .disabled(!ready)
                                    .on_click(cx.listener(|s, _, w, cx| s.remove(w, cx))),
                            )
                        }
                    }),
            )
    }
}
