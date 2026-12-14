use super::*;
use gpui_kit::component::{
    Disableable,
    button::{Button, ButtonVariants},
};
struct ConfirmRemoval {
    preview: JavaDeletePreview,
    owner: WeakEntity<Environment>,
    service: Arc<AppService>,
    rt: Handle,
    window: AnyWindowHandle,
    busy: bool,
    error: Option<String>,
}
impl Environment {
    pub(super) fn confirm_remove(
        &self,
        preview: JavaDeletePreview,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = format!("删除 Java {}", preview.version.as_deref().unwrap_or(""));
        let owner = cx.weak_entity();
        let f = cx.new(|_| ConfirmRemoval {
            preview,
            owner,
            service: self.service.clone(),
            rt: self.rt.clone(),
            window: w.window_handle(),
            busy: false,
            error: None,
        });
        w.open_dialog(cx, move |d, _, cx| {
            let allow = !f.read(cx).busy;
            d.centered()
                .title(title.clone())
                .w(px(550.))
                .overlay_closable(allow)
                .keyboard(allow)
                .close_button(allow)
                .child(f.clone())
        })
    }
}
impl ConfirmRemoval {
    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let p = self.preview.clone();
        let svc = self.service.clone();
        let w = self.window;
        let owner = self.owner.clone();
        let job = self
            .rt
            .spawn(async move { svc.delete_java_confirmed(p).await });
        cx.spawn(async move |v, cx| {
            let r = job
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.message));
            match r {
                Err(e) => {
                    let _ = v.update(cx, |s, cx| {
                        s.busy = false;
                        s.error = Some(e);
                        cx.notify()
                    });
                }
                Ok(_) => {
                    let _ = w.update(cx, |_, w, cx| {
                        w.close_dialog(cx);
                        let _ = owner.update(cx, |s, cx| {
                            s.notice = Some("已删除 Java。".into());
                            s.inventory_read(InventoryAction::Enter, cx)
                        });
                    });
                }
            }
        })
        .detach();
        cx.notify()
    }
}
impl Render for ConfirmRemoval {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = path_text(&self.preview.root);
        let confirm_name = if self.preview.instances.is_empty() {
            format!("确认删除安装目录：{root}")
        } else {
            format!(
                "确认删除安装目录：{root}；固定使用：{}",
                self.preview.instances.join("、")
            )
        };
        let affected = (!self.preview.instances.is_empty()).then(|| {
            format!(
                "以下实例固定使用这套 Java，删除后需要重新选择。{}",
                self.preview.instances.join("、")
            )
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child("将删除此安装目录。这里只检查可读取实例中明确指定的路径，未检查全局默认值和其他软件。")
            .child(
                div()
                    .id("remove-root")
                    .role(Role::Label)
                    .aria_label(root.clone())
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(root),
            )
            .children(affected.map(|s| {
                div()
                    .id("affected-instances")
                    .role(Role::Label)
                    .aria_label(s.clone())
                    .child(s)
            }))
            .children(self.error.clone().map(|e| {
                div()
                    .id("delete-error")
                    .role(Role::Alert)
                    .text_color(cx.theme().danger)
                    .child(e)
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-remove-java")
                            .outline()
                            .label("取消")
                            .disabled(self.busy)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        Button::new("confirm-remove-java")
                            .accessibility_label(confirm_name)
                            .danger()
                            .label(if self.busy {
                                "正在删除…"
                            } else {
                                "确认删除"
                            })
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| s.confirm(cx))),
                    ),
            )
    }
}
