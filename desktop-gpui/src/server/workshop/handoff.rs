use super::*;
use gpui_kit::component::WindowExt;
/// Freeze the manager's identity (including version) when the handoff form
/// opens. A subsequent draft revision must not silently retarget the note.
struct LinkedNote {
    b: Binding,
    link: Option<Value>,
    title: Entity<InputState>,
    error: Option<String>,
    pending: bool,
    win: AnyWindowHandle,
    intent: Option<(String, String)>,
}
impl Binding {
    pub(super) fn handoff(&self, target: Value, w: &mut Window, cx: &mut App) {
        let note = cx.new(|cx| {
            let field = cx.new(|cx| InputState::new(w, cx).placeholder("给接班的人留下具体的事"));
            let b = self.clone();
            let task = b.get::<Value>("linkedTarget", json!({"target":target}));
            cx.spawn(async move |v, cx| {
                let r = task.await;
                let _ = v.update(cx, |s: &mut LinkedNote, cx| {
                    match r {
                        Ok(t) if t["state"] == "current" => s.link = Some(t),
                        Ok(_) => s.error = Some("对象已变化或已移除，请重新打开。".into()),
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify()
                });
            })
            .detach();
            LinkedNote {
                b: self.clone(),
                link: None,
                title: field,
                error: None,
                pending: false,
                win: w.window_handle(),
                intent: None,
            }
        });
        let caption = format!("{} · 留下交班待办", self.caption);
        w.open_dialog(cx, move |d, _, cx| {
            let allow = !note.read(cx).pending;
            d.centered()
                .title(caption.clone())
                .w(px(480.))
                .keyboard(allow)
                .overlay_closable(allow)
                .close_button(allow)
                .child(note.clone())
        })
    }
}
impl Render for LinkedNote {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(quiet(
                "待办会关联当前看到的对象与版本，不替你执行维护。",
                cx,
            ))
            .child(
                Input::new(&self.title)
                    .aria_label("交班待办内容")
                    .disabled(self.pending),
            )
            .children(
                self.error
                    .clone()
                    .map(|s| div().text_color(cx.theme().danger).child(s)),
            )
            .child(
                row()
                    .justify_end()
                    .child(
                        Button::new("cancel-handoff")
                            .outline()
                            .label("取消")
                            .disabled(self.pending)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        Button::new("save-handoff")
                            .primary()
                            .label("留下待办")
                            .disabled(self.link.is_none() || self.pending)
                            .on_click(cx.listener(|s, _, _, cx| {
                                let Some(link) = s.link.clone() else { return };
                                if s.pending {
                                    return;
                                }
                                let text = s.title.read(cx).value().trim().to_owned();
                                if text.is_empty() {
                                    s.error = Some("请填写待办内容。".into());
                                    cx.notify();
                                    return;
                                }
                                if !s.intent.as_ref().is_some_and(|(t, _)| t == &text) {
                                    s.intent = Some((text.clone(), intent()))
                                }
                                let req = s.intent.as_ref().unwrap().1.clone();
                                let b = s.b.clone();
                                let win = s.win;
                                s.pending = true;
                                s.error = None;
                                cx.spawn(async move |v, cx| {
                                    let r = b
                                        .get::<Value>(
                                            "saveTodo",
                                            json!({"target":link,"title":text,"requestId":req}),
                                        )
                                        .await;
                                    let _ = win.update(cx, |_, w, cx| match r {
                                        Ok(_) => w.close_dialog(cx),
                                        Err(e) => {
                                            let _ = v.update(cx, |s, cx| {
                                                s.pending = false;
                                                s.error = Some(e);
                                                cx.notify()
                                            });
                                        }
                                    });
                                })
                                .detach();
                                cx.notify()
                            })),
                    ),
            )
    }
}
