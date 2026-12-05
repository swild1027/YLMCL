use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    io::{Cursor, Read},
    path::Path,
    sync::Arc,
};
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bookmark {
    id: String,
    revision: u64,
    title: String,
    created_at: u64,
    backup_id: Option<String>,
    photo: Option<String>,
}
#[derive(Deserialize)]
struct BookPage {
    items: Vec<Bookmark>,
    next: Option<usize>,
}
pub(super) struct Bookmarks {
    fold: Disclosure,
    title: Entity<InputState>,
    linked: bool,
    photo: Option<(String, Arc<Image>)>,
    list: Option<BookPage>,
    selected: Option<String>,
    edit: Entity<InputState>,
    link: Picker,
    choice: String,
    shown_photo: Option<Arc<Image>>,
    seq: u64,
    loading: bool,
    image_busy: bool,
    notice: Option<Result<String, String>>,
    _sub: Subscription,
}
impl Bookmarks {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Archive>) -> Self {
        let link = picker::new(w, cx);
        let sub = cx.subscribe(&link, |s: &mut Archive, _, Confirm(k): &Confirm, cx| {
            s.bookmarks.choice = k.clone();
            cx.notify()
        });
        Self {
            fold: Default::default(),
            title: cx.new(|cx| InputState::new(w, cx).placeholder("记住这一刻")),
            linked: false,
            photo: None,
            list: None,
            selected: None,
            edit: cx.new(|cx| InputState::new(w, cx)),
            link,
            choice: "none".into(),
            shown_photo: None,
            seq: 0,
            loading: false,
            image_busy: false,
            notice: None,
            _sub: sub,
        }
    }
}
fn photo(url: &str) -> Result<Arc<Image>, String> {
    let encoded = url
        .strip_prefix("data:image/jpeg;base64,")
        .filter(|s| s.len() < 44000)
        .ok_or("不是有效的本机书签缩略图")?;
    let bytes = STANDARD.decode(encoded).map_err(|e| e.to_string())?;
    if !bytes.starts_with(&[255, 216, 255]) {
        return Err("书签缩略图格式不符".into());
    }
    Ok(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)))
}
fn thumbnail(path: &Path) -> Result<String, String> {
    const MAX: u64 = 12 * 1024 * 1024;
    let mut bytes = vec![];
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX {
        return Err("请选择 12 MiB 以内的截图。".into());
    }
    let format = image::guess_format(&bytes).map_err(|_| "无法识别图片格式")?;
    if !matches!(
        format,
        image::ImageFormat::Jpeg | image::ImageFormat::Png | image::ImageFormat::WebP
    ) {
        return Err("请选择 PNG、JPEG 或 WebP 图片。".into());
    }
    let reader = || image::ImageReader::with_format(Cursor::new(&bytes), format);
    let (w, h) = reader().into_dimensions().map_err(|e| e.to_string())?;
    if w as u64 * h as u64 > 40_000_000 || w == 0 || h == 0 {
        return Err("图片像素过多或尺寸无效，请选择较小的截图。".into());
    }
    let img = reader().decode().map_err(|e| e.to_string())?;
    let mut size = 512u32;
    while size >= 64 {
        let mut pixels = if w.max(h) <= size {
            img.to_rgba8()
        } else {
            img.thumbnail(size, size).to_rgba8()
        };
        for pixel in pixels.pixels_mut() {
            let a = pixel[3] as u16;
            for c in 0..3 {
                pixel[c] = (pixel[c] as u16 * a / 255) as u8
            }
            pixel[3] = 255
        }
        let rgb = image::DynamicImage::ImageRgba8(pixels).to_rgb8();
        let mut buf = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 75)
            .encode_image(&rgb)
            .map_err(|e| e.to_string())?;
        let uri = format!("data:image/jpeg;base64,{}", STANDARD.encode(buf));
        if uri.len() <= 44_000 {
            return Ok(uri);
        }
        size = size * 7 / 10;
    }
    Err("这张图无法生成合适大小的书签缩略图。".into())
}
impl Archive {
    fn book_page(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.bookmarks.seq += 1;
        let seq = self.bookmarks.seq;
        self.bookmarks.loading = true;
        let b = self.b.clone();
        cx.spawn(async move |v, cx| {
            let r = b
                .get::<BookPage>("notebook", json!({"section":"bookmarks","offset":offset}))
                .await;
            let _ = v.update(cx, |s, cx| {
                if seq != s.bookmarks.seq {
                    return;
                }
                s.bookmarks.loading = false;
                match r {
                    Ok(mut page) => {
                        if offset != 0
                            && let Some(prev) = s.bookmarks.list.take()
                        {
                            let mut items = prev.items;
                            items.append(&mut page.items);
                            page.items = items
                        }
                        s.bookmarks.list = Some(page)
                    }
                    Err(e) => s.bookmarks.notice = Some(Err(e)),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn book_photo(&mut self, cx: &mut Context<Self>) {
        if self.bookmarks.image_busy || self.writing {
            return;
        }
        self.bookmarks.image_busy = true;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择书签截图".into()),
        });
        let rt = self.b.rt.clone();
        cx.spawn(async move |v, cx| {
            let res = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let result = match res {
                Ok(Some(paths)) if !paths.is_empty() => {
                    let p = paths[0].clone();
                    rt.spawn_blocking(move || thumbnail(&p))
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r)
                        .and_then(|uri| photo(&uri).map(|im| Some((uri, im))))
                }
                Ok(_) => Ok(None),
                Err(e) => Err(e),
            };
            let _ = v.update(cx, |s, cx| {
                s.bookmarks.image_busy = false;
                match result {
                    Ok(Some(pair)) => s.bookmarks.photo = Some(pair),
                    Ok(None) => {}
                    Err(e) => s.bookmarks.notice = Some(Err(e)),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn edit_bookmark(&mut self, item: Bookmark, w: &mut Window, cx: &mut Context<Self>) {
        let bm = &mut self.bookmarks;
        if bm.selected.as_ref() == Some(&item.id) {
            bm.selected = None;
            bm.shown_photo = None;
            cx.notify();
            return;
        }
        bm.selected = Some(item.id.clone());
        bm.shown_photo = None;
        bm.edit.update(cx, |i, cx| i.set_value(item.title, w, cx));
        bm.choice = if item.backup_id.is_some() {
            "keep"
        } else {
            "none"
        }
        .into();
        let mut choices = vec![Choice::new("none", "先记事件", "不关联备份")];
        if self.selected.is_some() {
            choices.push(Choice::new(
                "timeline",
                "时间轴所选",
                "保存时使用当前选中的快照",
            ))
        }
        if let Some(id) = item.backup_id {
            choices.push(Choice::new("keep", "保留原关联", id))
        }
        picker::sync(&bm.link, choices, Some(&bm.choice), w, cx);
        if item.photo.is_some() {
            let b = self.b.clone();
            let id = item.id;
            cx.spawn(async move |v, cx| {
                let r = b
                    .get::<Option<String>>("bookmarkPhoto", json!({"recordId":id}))
                    .await
                    .and_then(|s| s.as_deref().map(photo).transpose());
                let _ = v.update(cx, |s, cx| {
                    if s.bookmarks.selected.as_ref() == Some(&id) {
                        match r {
                            Ok(im) => s.bookmarks.shown_photo = im,
                            Err(e) => s.bookmarks.notice = Some(Err(e)),
                        }
                        cx.notify()
                    }
                });
            })
            .detach()
        }
        cx.notify()
    }
    fn save_bookmark(&mut self, item: Option<Bookmark>, w: &Window, cx: &mut Context<Self>) {
        if self.writing || self.bookmarks.image_busy {
            return;
        }
        let b = &self.bookmarks;
        let mut args = json!({"requestId":intent()});
        let existing = item.is_some();
        let timeline = self
            .selected
            .as_ref()
            .filter(|id| {
                self.items
                    .as_ref()
                    .is_some_and(|rows| rows.iter().any(|r| &r.id == *id))
            })
            .cloned();
        if (existing && b.choice == "timeline" || !existing && b.linked) && timeline.is_none() {
            self.bookmarks.notice = Some(Err("请先在时间轴选择一份仍存在的备份。".into()));
            cx.notify();
            return;
        }
        if let Some(i) = item {
            args["recordId"] = i.id.into();
            args["revision"] = i.revision.into();
            args["title"] = json!(b.edit.read(cx).value().trim());
            args["backupId"] = json!(match b.choice.as_str() {
                "keep" => i.backup_id,
                "timeline" => timeline,
                _ => None,
            })
        } else {
            args["title"] = json!(b.title.read(cx).value().trim());
            args["backupId"] = json!(if b.linked { timeline } else { None });
            if let Some((thumb, _)) = &b.photo {
                args["photo"] = json!(thumb)
            }
        }
        if args["title"].as_str() == Some("") {
            self.bookmarks.notice = Some(Err("请写下要记住的事件。".into()));
            cx.notify();
            return;
        }
        let binding = self.b.clone();
        self.writing = true;
        let win = w.window_handle();
        cx.spawn(async move |v, cx| {
            let r = binding.get::<Value>("saveBookmark", args).await;
            let _ = win.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    s.writing = false;
                    match r {
                        Ok(_) => {
                            s.bookmarks.notice = Some(Ok("世界书签已保存。".into()));
                            if !existing {
                                s.bookmarks.title.update(cx, |i, cx| i.set_value("", w, cx));
                                s.bookmarks.photo = None
                            }
                            s.bookmarks.selected = None;
                            s.book_page(0, cx)
                        }
                        Err(e) => s.bookmarks.notice = Some(Err(e)),
                    }
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn bookmark_view(&self, w: &Window, cx: &Context<Self>) -> Div {
        let bm = &self.bookmarks;
        let mut d = div().flex().flex_col().gap_2().child(
            bm.fold
                .button("world-bookmarks", "世界书签", w, cx)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.bookmarks.fold.toggle(cx.reduce_motion());
                    if s.bookmarks.fold.open() {
                        s.book_page(0, cx)
                    }
                    cx.notify()
                })),
        );
        if !bm.fold.open() {
            return d;
        }
        let locked = self.writing || bm.image_busy;
        d = d
            .child(message(&bm.notice, cx))
            .child(quiet(
                "先记下此刻的事件，也可以关联时间轴中的备份。书签不是备份。",
                cx,
            ))
            .child(
                Input::new(&bm.title)
                    .aria_label("记住这一刻")
                    .disabled(locked),
            )
            .child(
                row()
                    .child(
                        Button::new("bookmark-photo")
                            .outline()
                            .label("可选截图…")
                            .disabled(locked)
                            .on_click(cx.listener(|s, _, _, cx| s.book_photo(cx))),
                    )
                    .child(
                        Checkbox::new("bookmark-linked")
                            .label("关联时间轴选中的备份")
                            .checked(bm.linked)
                            .disabled(locked || self.selected.is_none())
                            .on_click(cx.listener(|s, v, _, cx| {
                                s.bookmarks.linked = *v;
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("add-bookmark")
                            .primary()
                            .label("保存世界书签")
                            .disabled(locked)
                            .on_click(cx.listener(|s, _, w, cx| s.save_bookmark(None, w, cx))),
                    ),
            );
        if let Some((_, photo)) = &bm.photo {
            d = d
                .child(
                    img(photo.clone())
                        .w(px(184.))
                        .h(px(104.))
                        .object_fit(ObjectFit::Contain),
                )
                .child(
                    row().child(
                        Button::new("unset-photo")
                            .ghost()
                            .label("移除待保存截图")
                            .disabled(locked)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.bookmarks.photo = None;
                                cx.notify()
                            })),
                    ),
                )
        }
        if bm.loading {
            d = d.child(quiet("正在读取世界书签…", cx))
        }
        if let Some(page) = &bm.list {
            for (ix, i) in page.items.iter().enumerate() {
                let item = i.clone();
                d = d.child(
                    row()
                        .child(
                            Button::new(("bookmark", ix))
                                .ghost()
                                .label(i.title.clone())
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.edit_bookmark(item.clone(), w, cx)
                                })),
                        )
                        .child(quiet(moment(i.created_at), cx)),
                );
                if bm.selected.as_ref() == Some(&i.id) {
                    let current = i.clone();
                    d = d
                        .child(quiet(
                            i.backup_id
                                .as_ref()
                                .and_then(|id| self.items.as_ref()?.iter().find(|b| &b.id == id))
                                .map(|b| format!("备份　{}", moment(b.created_at)))
                                .unwrap_or_else(|| "尚未关联可用的备份。".into()),
                            cx,
                        ))
                        .children(bm.shown_photo.clone().map(|im| {
                            img(im)
                                .w(px(256.))
                                .h(px(144.))
                                .object_fit(ObjectFit::Contain)
                        }))
                        .child(
                            row()
                                .child(
                                    div()
                                        .flex_1()
                                        .child(Input::new(&bm.edit).aria_label("书签名")),
                                )
                                .child(
                                    div().w(px(172.)).h(px(34.)).child(
                                        Field::new(&bm.link).accessibility_label("书签关联到"),
                                    ),
                                )
                                .child(
                                    Button::new("update-bookmark")
                                        .outline()
                                        .label("保存书签修改")
                                        .disabled(locked)
                                        .on_click(cx.listener(move |s, _, w, cx| {
                                            s.save_bookmark(Some(current.clone()), w, cx)
                                        })),
                                ),
                        );
                }
            }
            if let Some(next) = page.next {
                d = d.child(
                    row().child(
                        Button::new("more-bookmarks")
                            .ghost()
                            .label("更多书签")
                            .disabled(bm.loading)
                            .on_click(cx.listener(move |s, _, _, cx| s.book_page(next, cx))),
                    ),
                )
            }
        }
        d
    }
}
