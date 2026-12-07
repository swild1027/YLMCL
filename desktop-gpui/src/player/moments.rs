use crate::{
    file_work::FileWork,
    home_scene::{HomeScene, MomentFraming, storage::moment_preview},
    picker::{self, Choice, Confirm, Field, Picker},
};
use gpui_kit::{
    base::TestSupportExt as _,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogEntrance,
        input::{InputEvent, Textarea, TextareaState},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{path::PathBuf, sync::Arc};
use ylmcl_app::AppService;
use ylmcl_contract::player::{Moment, PlayerRequest as Request, PlayerResult as Reply};

#[cfg(all(test, feature = "headless-ui"))]
mod tests;

pub(super) fn open(
    instance: String,
    name: String,
    service: Arc<AppService>,
    files: FileWork,
    home: Entity<HomeScene>,
    w: &mut Window,
    cx: &mut App,
) {
    home.update(cx, |home, cx| home.ensure_loaded(cx));
    let book = cx.new(|cx| {
        let field = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(3)
                .placeholder("今天在这份游戏里发生了什么？")
        });
        let picker = picker::new(w, cx);
        let selection = cx.subscribe_in(&picker, w, |s: &mut Book, _, e: &Confirm, w, cx| {
            if s.work.is_none() {
                s.select(Some(e.0.clone()), w, cx);
            }
        });
        let input = cx.subscribe(&field, |s: &mut Book, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                s.pending_id = None;
                cx.notify();
            }
        });
        cx.on_release(|s: &mut Book, cx| {
            if let Some(Ok(image)) = s.preview.take() {
                cx.defer(move |cx| cx.drop_image(image, None));
            }
        })
        .detach();
        let mut book = Book {
            instance,
            service,
            files,
            home,
            field,
            picker,
            _subscriptions: [selection, input],
            records: None,
            selected: None,
            preview: None,
            loading_image: None,
            composing: false,
            attachment: None,
            pending_id: None,
            work: None,
            error: None,
        };
        book.read(w, cx);
        book
    });
    let title = format!("{name} · 游戏时刻");
    w.open_dialog(cx, move |d, w, cx| {
        let idle = book.read(cx).work.is_none();
        d.centered()
            .w((w.viewport_size().width - px(36.)).min(px(680.)))
            .max_h(w.viewport_size().height - px(32.))
            .title(title.clone())
            .entrance(DialogEntrance::FadeSlide)
            .keyboard(idle)
            .overlay_closable(idle)
            .close_button(idle)
            .child(book.clone())
    });
}

const NOTE_LIMIT: usize = 2048;

struct Book {
    instance: String,
    service: Arc<AppService>,
    files: FileWork,
    home: Entity<HomeScene>,
    field: Entity<TextareaState>,
    picker: Picker,
    _subscriptions: [Subscription; 2],
    records: Option<Vec<Moment>>,
    selected: Option<String>,
    preview: Option<Result<Arc<RenderImage>, String>>,
    loading_image: Option<Task<()>>,
    composing: bool,
    attachment: Option<PathBuf>,
    // Retry the same draft using the engine's existing idempotency key.
    pending_id: Option<String>,
    work: Option<Work>,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    Reading,
    Choosing,
    Saving,
    Framing,
}

impl Book {
    fn request(&self, request: Request) -> impl Future<Output = Result<Reply, String>> + use<> {
        let files = self.files.clone();
        let service = self.service.clone();
        async move {
            files
                .run_async(async move { service.player_tool(request).await.map_err(|e| e.message) })
                .await?
        }
    }

    fn read(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.work.is_some() {
            return;
        }
        self.work = Some(Work::Reading);
        self.error = None;
        let job = self.request(Request::ListMoments {
            instance_id: self.instance.clone(),
        });
        let window = w.window_handle();
        cx.spawn(async move |view, cx| {
            let result = job.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| {
                    s.work = None;
                    match result {
                        Ok(Reply::Moments(records)) => {
                            s.composing = records.is_empty();
                            let first = records.first().map(|record| record.id.clone());
                            s.records = Some(records);
                            s.select(first, w, cx);
                        }
                        Ok(_) => s.error = Some("未收到相册记录。".into()),
                        Err(e) => s.error = Some(e),
                    }
                    s.changed(cx);
                });
            });
        })
        .detach();
        self.changed(cx);
    }

    fn current(&self) -> Option<&Moment> {
        let id = self.selected.as_ref()?;
        self.records.as_ref()?.iter().find(|m| &m.id == id)
    }

    fn select(&mut self, id: Option<String>, w: &mut Window, cx: &mut Context<Self>) {
        self.selected = id;
        self.error = None;
        picker::sync(
            &self.picker,
            self.records
                .iter()
                .flatten()
                .map(|m| {
                    let date = date(m.created_ms);
                    let line: String = m
                        .note
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .take(24)
                        .collect();
                    let label = if line.is_empty() { "截图" } else { &line };
                    Choice::new(&m.id, format!("{date} · {label}"), "")
                })
                .collect(),
            self.selected.as_ref(),
            w,
            cx,
        );
        self.read_preview(cx);
    }

    fn clear_preview(&mut self, cx: &mut Context<Self>) {
        self.loading_image = None;
        if let Some(Ok(image)) = self.preview.take() {
            cx.defer(move |cx| cx.drop_image(image, None));
        }
    }

    fn read_preview(&mut self, cx: &mut Context<Self>) {
        self.clear_preview(cx);
        if let Some(m) = self.current().filter(|m| m.image_digest.is_some()) {
            let id = m.id.clone();
            let service = self.service.clone();
            let instance = self.instance.clone();
            let job = self.files.run(move || {
                let bytes = service
                    .moment_image(&instance, &id)
                    .map_err(|e| e.message)?;
                moment_preview(&bytes)
            });
            self.loading_image = Some(cx.spawn(async move |view, cx| {
                let result = job.await.and_then(|r| r);
                let _ = view.update(cx, |s, cx| {
                    s.loading_image = None;
                    s.preview = Some(result);
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        if self.work.is_some() {
            return;
        }
        self.work = Some(Work::Choosing);
        self.error = None;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 PNG 截图".into()),
        });
        cx.spawn(async move |view, cx| {
            let result = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = view.update(cx, |s, cx| {
                s.work = None;
                match result {
                    Ok(Some(paths)) => {
                        if let Some(path) = paths.into_iter().next() {
                            if s.attachment.as_ref() != Some(&path) {
                                s.pending_id = None;
                            }
                            s.attachment = Some(path);
                        }
                    }
                    Ok(None) => {}
                    Err(e) => s.error = Some(e),
                }
                s.changed(cx);
            });
        })
        .detach();
        self.changed(cx);
    }

    fn save(&mut self, w: &Window, cx: &mut Context<Self>) {
        let value = self.field.read(cx).value();
        let note = value.trim();
        if self.work.is_some()
            || note.chars().count() > NOTE_LIMIT
            || (note.is_empty() && self.attachment.is_none())
        {
            return;
        }
        let id = self
            .pending_id
            .get_or_insert_with(|| uuid::Uuid::new_v4().simple().to_string());
        let id = id.clone();
        self.work = Some(Work::Saving);
        self.error = None;
        let job = self.request(Request::PinMoment {
            instance_id: self.instance.clone(),
            id,
            note: note.to_owned(),
            screenshot: self.attachment.clone(),
        });
        let window = w.window_handle();
        cx.spawn(async move |view, cx| {
            let result = job.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| {
                    s.work = None;
                    match result {
                        Ok(Reply::Moment(record)) => {
                            let id = record.id.clone();
                            if let Some(records) = &mut s.records {
                                records.retain(|m| m.id != id);
                                records.insert(0, record);
                            }
                            s.pending_id = None;
                            s.attachment = None;
                            s.field.update(cx, |f, cx| f.set_value("", w, cx));
                            s.composing = false;
                            s.select(Some(id), w, cx);
                        }
                        Ok(_) => s.error = Some("未收到保存结果。".into()),
                        Err(e) => s.error = Some(e),
                    }
                    s.changed(cx);
                });
            });
        })
        .detach();
        self.changed(cx);
    }

    fn frame(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.work.is_some() {
            return;
        }
        let Some(moment) = self.current().filter(|m| m.image_digest.is_some()) else {
            return;
        };
        let id = moment.id.clone();
        let name = format!("游戏时刻 · {}.png", date(moment.created_ms));
        self.work = Some(Work::Framing);
        self.error = None;
        let instance = self.instance.clone();
        let service = self.service.clone();
        let job = self.files.run(move || {
            let bytes = service
                .moment_image(&instance, &id)
                .map_err(|e| e.message)?;
            MomentFraming::prepare(name, bytes)
        });
        let window = w.window_handle();
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| {
                    s.work = None;
                    if let Err(e) = result.and_then(|photo| {
                        s.home
                            .update(cx, |home, cx| home.frame_moment(photo, w, cx))
                    }) {
                        s.error = Some(e);
                    }
                    s.changed(cx);
                });
            });
        })
        .detach();
        self.changed(cx);
    }

    fn changed(&self, cx: &mut Context<Self>) {
        // The overlay's close controls depend on the job state too.
        cx.refresh_windows();
        cx.notify();
    }
}

fn date(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms.min(i64::MAX as u64) as i64)
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%Y年%-m月%-d日")
                .to_string()
        })
        .unwrap_or_else(|| "日期未记录".into())
}

impl Render for Book {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (muted, border, danger, panel) = {
            let t = cx.theme();
            (t.muted_foreground, t.border, t.danger, t.background)
        };
        let busy = self.work.is_some();
        let mut body = div().flex().flex_col().gap_3();
        if self.records.is_none() {
            body = body
                .when(self.work == Some(Work::Reading), |b| {
                    b.child(div().text_color(muted).child("正在翻开相册…"))
                })
                .when(!busy, |b| {
                    b.child(
                        Button::new("retry-moments")
                            .outline()
                            .label("重新读取")
                            .on_click(cx.listener(|s, _, w, cx| s.read(w, cx))),
                    )
                });
        } else if self.composing {
            let note = self.field.read(cx).value();
            let size = note.trim().chars().count();
            let has_records = self.records.as_ref().is_some_and(|all| !all.is_empty());
            body = body
                .child(
                    div()
                        .text_color(muted)
                        .text_sm()
                        .child(chrono::Local::now().format("%Y年%-m月%-d日").to_string()),
                )
                .child(
                    div()
                        .id("moment-compose")
                        .test_support()
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if has_records {
                            "写下新的时刻"
                        } else {
                            "写下第一个游戏时刻"
                        }),
                )
                .child(
                    div().flex().flex_col().gap_1().child("记下这一刻").child(
                        Textarea::new(&self.field)
                            .aria_label("记下这一刻")
                            .disabled(busy),
                    ),
                )
                .when(size > NOTE_LIMIT, |b| {
                    b.child(
                        div()
                            .text_sm()
                            .text_color(danger)
                            .child(format!("便签最多 {NOTE_LIMIT} 字，当前 {size} 字。")),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("attach-moment-image")
                                .outline()
                                .label(if self.attachment.is_some() {
                                    "更换截图"
                                } else {
                                    "添加 PNG 截图"
                                })
                                .disabled(busy)
                                .on_click(cx.listener(|s, _, _, cx| s.choose(cx))),
                        )
                        .when(self.attachment.is_some(), |b| {
                            b.child(
                                Button::new("remove-moment-image")
                                    .ghost()
                                    .label("移除截图")
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.attachment = None;
                                        s.pending_id = None;
                                        s.error = None;
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .children(
                    self.attachment
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|name| {
                            div()
                                .id("moment-attachment")
                                .test_support()
                                .text_sm()
                                .text_color(muted)
                                .truncate()
                                .child(name.to_string_lossy().into_owned())
                        }),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .when(has_records, |b| {
                            b.child(
                                Button::new("return-to-moments")
                                    .ghost()
                                    .label("返回相册")
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.composing = false;
                                        s.error = None;
                                        s.read_preview(cx);
                                    })),
                            )
                        })
                        .child(
                            Button::new("save-moment")
                                .primary()
                                .label(if self.work == Some(Work::Saving) {
                                    "正在保存…"
                                } else {
                                    "保存时刻"
                                })
                                .disabled(
                                    busy || size > NOTE_LIMIT
                                        || (size == 0 && self.attachment.is_none()),
                                )
                                .on_click(cx.listener(|s, _, w, cx| s.save(w, cx))),
                        ),
                );
        } else if let Some(moment) = self.current() {
            body = body
                .child(
                    div()
                        .flex()
                        .items_end()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(176.))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child("我的时刻")
                                .child(
                                    div().h(px(36.)).child(
                                        Field::new(&self.picker)
                                            .accessibility_label("我的时刻")
                                            .search_placeholder("按日期或便签查找…")
                                            .disabled(busy),
                                    ),
                                ),
                        )
                        .child(
                            Button::new("compose-moment")
                                .outline()
                                .label("记录时刻")
                                .disabled(busy)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.composing = true;
                                    s.error = None;
                                    s.clear_preview(cx);
                                    cx.notify();
                                })),
                        ),
                )
                .when(moment.image_digest.is_some(), |b| {
                    b.child(match &self.preview {
                        Some(Ok(image)) => div()
                            .id("moment-photo")
                            .test_support()
                            .w_full()
                            .h((w.viewport_size().height * 0.43).min(px(390.)))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(border)
                            .bg(panel)
                            .overflow_hidden()
                            .child(
                                img(image.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            )
                            .into_any_element(),
                        Some(Err(e)) => div()
                            .text_color(danger)
                            .child(e.clone())
                            .child(
                                Button::new("retry-moment-photo")
                                    .ghost()
                                    .label("重试读取图片")
                                    .on_click(cx.listener(|s, _, _, cx| s.read_preview(cx))),
                            )
                            .into_any_element(),
                        None => div()
                            .text_color(muted)
                            .child("正在读取截图…")
                            .into_any_element(),
                    })
                    .child(
                        div().flex().justify_end().child(
                            Button::new("frame-moment")
                                .outline()
                                .label(if self.work == Some(Work::Framing) {
                                    "正在准备取景…"
                                } else {
                                    "用作首页背景"
                                })
                                .disabled(busy)
                                .on_click(cx.listener(|s, _, w, cx| s.frame(w, cx))),
                        ),
                    )
                })
                .when(!moment.note.is_empty(), |b| {
                    b.child(
                        div()
                            .id("moment-note")
                            .test_support()
                            .border_l_2()
                            .border_color(border)
                            .pl_3()
                            .text_base()
                            .child(moment.note.clone()),
                    )
                });
        }
        body.children(self.error.clone().map(|e| {
            div()
                .id("moments-error")
                .test_support()
                .text_color(danger)
                .child(e)
        }))
    }
}
