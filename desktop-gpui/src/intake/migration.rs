//! A private transfer has no target instance. Inspect it even on a new
//! installation and use the same independently recoverable extraction.
use super::*;
use crate::file_work::FileWork;
use gpui_kit::component::button::{Button, ButtonVariants};
use std::sync::Arc;
use ylmcl_app::export_selection::Restore;

struct Transfer {
    files: FileWork,
    source: String,
    review: Option<Arc<Restore>>,
    failure: Option<String>,
    completed: Option<PathBuf>,
    busy: bool,
}

impl Desktop {
    pub(super) fn review_migration(&self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        let name = filename(&path);
        let pending = self
            .files
            .run(move || Restore::inspect(&path).map_err(|e| e.message));
        let transfer = cx.new(|cx: &mut Context<Transfer>| {
            cx.spawn(async move |v, cx| {
                let result = pending.await.and_then(|v| v);
                let _ = v.update(cx, |s, cx| {
                    s.busy = false;
                    match result {
                        Ok(review) => s.review = Some(Arc::new(review)),
                        Err(e) => s.failure = Some(e),
                    }
                    cx.notify()
                });
            })
            .detach();
            Transfer {
                files: self.files.clone(),
                source: name,
                review: None,
                failure: None,
                completed: None,
                busy: true,
            }
        });
        w.open_dialog(cx, move |d, _, cx| {
            let state = transfer.read(cx);
            let can_close = !state.busy || state.review.is_none();
            d.centered()
                .title("迁入游戏资料")
                .w(px(550.))
                .overlay_closable(can_close)
                .keyboard(can_close)
                .close_button(can_close)
                .child(transfer.clone())
        });
    }
}
impl Transfer {
    fn extract(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.completed.is_some() {
            return;
        }
        let Some(review) = self.review.clone() else {
            return;
        };
        self.busy = true;
        self.failure = None;
        let ask = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择父目录，将新建 Minecraft-资料".into()),
        });
        let files = self.files.clone();
        cx.spawn(async move |v, cx| {
            let result = async {
                let parent = ask
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?;
                let Some(parent) = parent.and_then(|p| p.into_iter().next()) else {
                    return Ok::<_, String>(None);
                };
                let destination = parent.join("Minecraft-资料");
                files
                    .run(move || {
                        review
                            .extract(&destination)
                            .map(|()| Some(destination))
                            .map_err(|e| e.message)
                    })
                    .await?
            }
            .await;
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(done) => s.completed = done,
                    Err(e) => s.failure = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Transfer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = ui::column().child(ui::section(self.source.clone()));
        if let Some(dir) = &self.completed {
            let path = dir.clone();
            return body
                .child(ui::note(format!("资料已解包至 {}。", dir.display()), cx))
                .child(
                    Button::new("open-recovered-data")
                        .primary()
                        .label("打开文件夹")
                        .on_click(move |_, _, cx| cx.open_with_system(&path)),
                );
        }
        if let Some(review) = &self.review {
            let total = review.names().count();
            let sample = review
                .names()
                .take(7)
                .map(|n| div().text_sm().truncate().child(n.to_owned()));
            body = body
                .child(ui::note(
                    format!(
                        "{}  ·  {total} 个文件  ·  {}",
                        if review.legacy() {
                            "旧版游戏 ZIP"
                        } else {
                            "私人迁移包"
                        },
                        crate::transfers::bytes(review.bytes())
                    ),
                    cx,
                ))
                .child(ui::panel(cx).gap_1().children(sample))
                .child(ui::note(
                    "只解到新建的 Minecraft-资料 文件夹。现有游戏、启动设置和原压缩包都不会改变。",
                    cx,
                ));
            if total > 7 {
                body = body.child(ui::note(format!("另有 {} 个文件。", total - 7), cx))
            }
        }
        body.children(
            self.failure
                .as_ref()
                .map(|m| ui::message(m.clone(), true, cx)),
        )
        .when(self.busy, |d| {
            d.child(ui::note(
                if self.review.is_some() {
                    "正在迁入…"
                } else {
                    "正在核对压缩包…"
                },
                cx,
            ))
        })
        .when(!self.busy && self.review.is_some(), |d| {
            d.child(
                Button::new("drop-extract")
                    .primary()
                    .label("选择父目录并迁入…")
                    .on_click(cx.listener(|s, _, _, cx| s.extract(cx))),
            )
        })
    }
}
