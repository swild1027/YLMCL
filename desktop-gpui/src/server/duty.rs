//! Handover notes use the manager's linked-object check, request receipt and
//! record revision. Changing the selected server invalidates only observation.
mod report;
#[cfg(all(test, windows, feature = "headless-ui"))]
mod tests;

use super::*;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        input::{Input, InputState},
    },
    *,
};
use tokio::runtime::Handle;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Todo {
    id: String,
    title: String,
    revision: u64,
    result: Option<String>,
    completed_at: Option<u64>,
    target: Option<Value>,
}
#[derive(Deserialize)]
struct Page {
    items: Vec<Todo>,
    next: Option<usize>,
}
pub(super) struct OpenLinked {
    pub server: String,
    pub link: Value,
}
impl EventEmitter<OpenLinked> for Duty {}
pub(super) struct Duty {
    updated: Option<(String, Value)>,
    data: PathBuf,
    runtime: Handle,
    server: Option<String>,
    serial: u64,
    window: AnyWindowHandle,
    title: Entity<InputState>,
    memo: Entity<InputState>,
    operator_note: Entity<InputState>,
    report: Option<Entity<report::Panel>>,
    editing: Option<String>,
    rows: Vec<Todo>,
    next: Option<usize>,
    history: Vec<Value>,
    busy: bool,
    error: Option<String>,
    intent: Option<(Value, String)>,
}
impl Duty {
    pub fn new(data: PathBuf, runtime: Handle, w: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            data,
            updated: None,
            runtime,
            server: None,
            serial: 0,
            window: w.window_handle(),
            title: cx.new(|cx| InputState::new(w, cx).placeholder("接下来要做什么")),
            memo: cx.new(|cx| InputState::new(w, cx).placeholder("实际处理结果")),
            operator_note: cx.new(|cx| InputState::new(w, cx).placeholder("记下这次处理经过")),
            report: None,
            editing: None,
            rows: vec![],
            next: None,
            history: vec![],
            busy: false,
            error: None,
            intent: None,
        }
    }
    pub fn open(&mut self, id: String, caption: String, w: &mut Window, cx: &mut Context<Self>) {
        self.window = w.window_handle();
        if self.server.as_ref() != Some(&id) {
            self.serial += 1;
            self.busy = false;
            self.rows.clear();
            self.next = None;
            self.history.clear();
            self.editing = None;
            self.intent = None;
            self.title.update(cx, |v, cx| v.set_value("", w, cx));
            self.memo.update(cx, |v, cx| v.set_value("", w, cx));
            self.operator_note
                .update(cx, |v, cx| v.set_value("", w, cx));
            self.updated = None;
            self.error = None;
            self.report = Some(cx.new(|_| {
                report::Panel::new(super::workshop::Binding::new(
                    self.data.clone(),
                    id.clone(),
                    caption,
                    self.runtime.clone(),
                ))
            }));
            self.server = Some(id);
        }
        if !self.busy {
            self.load(0, cx)
        }
    }

    fn save_operator_note(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.server.clone().filter(|_| !self.busy) else {
            return;
        };
        let value = self.operator_note.read(cx).value();
        let text = value.trim();
        if text.is_empty() {
            return;
        }
        let text = text.to_owned();
        self.busy = true;
        self.error = None;
        self.serial += 1;
        let serial = self.serial;
        let data = self.data.clone();
        let task = self.runtime.spawn_blocking(move || {
            request(&data, json!({"op":"note","id":id,"text":text})).map(drop)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.serial != serial {
                    return;
                }
                s.busy = false;
                match result {
                    Ok(()) => {
                        let field = s.operator_note.clone();
                        let _ = s.window.update(cx, |_, w, cx| {
                            field.update(cx, |i, cx| i.set_value("", w, cx))
                        });
                        s.load(0, cx);
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn open_link(&mut self, key: String, link: Value, cx: &mut Context<Self>) {
        let Some(id) = self.server.clone() else {
            return;
        };
        let b = self.data.clone();
        let id2 = id.clone();
        let t = self.runtime.spawn_blocking(move || {
            request(&b, json!({"op":"linkedTarget","id":id2,"target":link}))
        });
        cx.spawn(async move |v, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = v.update(cx, |s, cx| {
                if s.server.as_ref() != Some(&id) {
                    return;
                }
                match r {
                    Ok(link) if link["state"] == "current" => {
                        s.updated = None;
                        s.error = None;
                        cx.emit(OpenLinked { server: id, link })
                    }
                    Ok(mut link) if link["state"] == "changed" => {
                        s.error = Some("对象已更新。原待办不变，可以单独查看当前版本。".into());
                        if link["kind"] == "draft" {
                            link["id"] = link["version"].clone()
                        }
                        s.updated = Some((key, link));
                    }
                    Ok(_) => s.error = Some("原对象已不在当前服务器中。".into()),
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn load(&mut self, offset: usize, cx: &mut Context<Self>) {
        let Some(id) = self.server.clone() else {
            return;
        };
        self.serial += 1;
        let serial = self.serial;
        self.busy = true;
        let data = self.data.clone();
        let task = self.runtime.spawn_blocking(move || {
            let page: Page = decode(
                request(
                    &data,
                    json!({"op":"notebook","id":id,"section":"todos","offset":offset}),
                )?,
                "notebook",
            )?;
            Ok::<_, String>((
                page,
                if offset == 0 {
                    Some(rpc::<Vec<Value>>(&data, &id, "history")?)
                } else {
                    None
                },
            ))
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.serial == serial {
                    s.busy = false;
                    match r {
                        Ok((page, history)) => {
                            if let Some(h) = history {
                                s.history = h;
                                s.rows.clear()
                            }
                            s.rows.extend(page.items);
                            s.next = page.next;
                        }
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify()
    }
    fn save(&mut self, record: Option<Todo>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(id) = self.server.clone() else {
            return;
        };
        let mut msg = if let Some(t) = &record {
            let result = self.memo.read(cx).value();
            if result.trim().is_empty() {
                return;
            }
            json!({"op":"saveTodo","id":id,"recordId":t.id,"revision":t.revision,"result":result.to_string()})
        } else {
            let title = self.title.read(cx).value();
            if title.trim().is_empty() {
                return;
            }
            json!({"op":"saveTodo","id":id,"target":{"kind":"server","id":id},"title":title.to_string()})
        };
        let key = self
            .intent
            .as_ref()
            .filter(|(v, _)| v == &msg)
            .map(|(_, k)| k.clone())
            .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
        self.intent = Some((msg.clone(), key.clone()));
        msg["requestId"] = json!(key);
        self.serial += 1;
        let serial = self.serial;
        self.busy = true;
        self.error = None;
        let data = self.data.clone();
        let creating = record.is_none();
        let task = self.runtime.spawn_blocking(move || {
            if creating {
                let checked = request(
                    &data,
                    json!({"op":"linkedTarget","id":id,"target":msg["target"]}),
                )?;
                if checked["state"] != "current" {
                    return Err("交班对象已改变，请刷新".into());
                }
                msg["target"] = checked;
            }
            request(&data, msg).map(drop)
        });
        cx.spawn(async move |view, cx| {
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.serial == serial {
                    s.busy = false;
                    match r {
                        Ok(()) => {
                            s.intent = None;
                            s.editing = None;
                            let field = if creating {
                                s.title.clone()
                            } else {
                                s.memo.clone()
                            };
                            let _ = s.window.update(cx, |_, w, cx| {
                                field.update(cx, |i, cx| i.set_value("", w, cx))
                            });
                        }
                        Err(e) => s.error = Some(e),
                    }
                    s.load(0, cx)
                }
            });
        })
        .detach();
        cx.notify()
    }
}
impl Render for Duty {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut notes = crate::ui::panel(cx)
            .p_4()
            .child(crate::ui::section("交班待办"))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.title).disabled(self.busy)),
                    )
                    .child(
                        Button::new("write-todo")
                            .primary()
                            .label("留下待办")
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| s.save(None, cx))),
                    ),
            );
        if let Some(e) = &self.error {
            notes = notes.child(div().text_color(cx.theme().danger).child(e.clone()))
        }
        if self.rows.is_empty() {
            notes = notes.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(if self.busy {
                        "正在读取…"
                    } else {
                        "尚无交班待办"
                    }),
            )
        }
        for todo in &self.rows {
            let id = todo.id.clone();
            let edit_id = id.clone();
            let task = todo.clone();
            let mut row = div()
                .flex()
                .flex_col()
                .gap_1()
                .border_b_1()
                .border_color(cx.theme().border)
                .py_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().child(todo.title.clone()))
                        .children(todo.completed_at.is_none().then(|| {
                            Button::new(SharedString::from(format!("edit-{id}")))
                                .ghost()
                                .label("记录处理结果")
                                .disabled(self.busy)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.editing = Some(edit_id.clone());
                                    s.memo.update(cx, |v, cx| v.set_value("", w, cx));
                                    cx.notify()
                                }))
                        })),
                );
            if let Some(target) = &todo.target {
                let link = target.clone();
                let key = id.clone();
                let label = match link["kind"].as_str() {
                    Some("backup") => "查看这份备份",
                    Some("maintenance") => "查看这次维护",
                    Some("draft") => "查看这份草稿",
                    Some("plugin") => "查看这个插件",
                    _ => "打开控制面板",
                };
                row = row.child(
                    div().flex().child(
                        Button::new(SharedString::from(format!("link-{id}")))
                            .ghost()
                            .label(label)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.open_link(key.clone(), link.clone(), cx)
                            })),
                    ),
                );
                if let Some((_, latest)) = self.updated.as_ref().filter(|(k, _)| k == &id) {
                    let link = latest.clone();
                    let key = id.clone();
                    row = row.child(
                        div().flex().child(
                            Button::new(SharedString::from(format!("latest-{id}")))
                                .outline()
                                .label("查看当前版本")
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.open_link(key.clone(), link.clone(), cx)
                                })),
                        ),
                    );
                }
            }
            if self.editing.as_ref() == Some(&todo.id) {
                row = row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.memo).disabled(self.busy)),
                        )
                        .child(
                            Button::new("finish-todo")
                                .primary()
                                .label("完成待办")
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(move |s, _, _, cx| s.save(Some(task.clone()), cx)),
                                ),
                        ),
                )
            }
            if let Some(result) = &todo.result {
                row = row.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("已完成 · {result}")),
                )
            }
            notes = notes.child(row)
        }
        if let Some(next) = self.next {
            notes = notes.child(
                Button::new("older-todos")
                    .outline()
                    .label("读取更多待办")
                    .disabled(self.busy)
                    .on_click(cx.listener(move |s, _, _, cx| s.load(next, cx))),
            )
        }
        let mut history = crate::ui::panel(cx)
            .p_4()
            .child(crate::ui::section("维护记录"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .child(
                        div().flex_1().min_w(px(170.)).child(
                            Input::new(&self.operator_note)
                                .aria_label("服主备注")
                                .disabled(self.busy),
                        ),
                    )
                    .child(
                        Button::new("save-operator-note")
                            .outline()
                            .label("保存备注")
                            .disabled(self.busy || self.server.is_none())
                            .on_click(cx.listener(|s, _, _, cx| s.save_operator_note(cx))),
                    ),
            );
        if self.history.is_empty() && !self.busy {
            history = history.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("暂无记录"),
            )
        }
        for h in self.history.iter().take(50) {
            let op = match h["op"].as_str().unwrap_or("记录") {
                "start" => "启动服务端",
                "stop" => "保存并停服",
                "backup" => "创建备份",
                "note" => "服主备注",
                "maintain" => "执行维护",
                "saveTodo" => "交班待办",
                other => other,
            };
            let detail = ["text", "error", "id"]
                .iter()
                .find_map(|k| h[*k].as_str())
                .unwrap_or("");
            let at = h["time"]
                .as_i64()
                .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                .map(|v| {
                    v.with_timezone(&chrono::Local)
                        .format("%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_default();
            history = history.child(
                div()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        crate::ui::toolbar()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(op.to_owned()),
                            )
                            .child(crate::ui::note(at, cx)),
                    )
                    .children((!detail.is_empty()).then(|| {
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(detail.to_owned())
                    })),
            )
        }
        div()
            .flex()
            .flex_col()
            .gap_5()
            .children(self.report.clone())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_5()
                    .items_start()
                    .child(div().flex_1().min_w(px(294.)).child(notes))
                    .child(div().flex_1().min_w(px(294.)).child(history)),
            )
    }
}
