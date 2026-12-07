//! The player shell owns the applied scene. A framing dialog owns only a
//! draft; browsing/decoding media is not permission to change the homepage.
mod editor;
mod storage;
#[cfg(all(test, feature = "headless-ui"))]
mod tests;

use crate::{
    file_work::FileWork,
    picker::{self, Choice, Confirm, Field, Picker},
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogEntrance,
    },
    *,
};
use std::{path::PathBuf, sync::Arc};
use storage::{Config, Photo};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Fit {
    Cover,
    Contain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Framing {
    fit: Fit,
    x: u8,
    y: u8,
    dim: u8,
    blur: u8,
}

impl Default for Framing {
    fn default() -> Self {
        Self {
            fit: Fit::Cover,
            x: 50,
            y: 60,
            dim: 24,
            blur: 0,
        }
    }
}

#[derive(Clone)]
struct Applied {
    photo: Photo,
    image: Arc<RenderImage>,
}
impl Applied {
    fn uses(&self, image: &Arc<RenderImage>) -> bool {
        Arc::ptr_eq(&self.image, image) || Arc::ptr_eq(&self.photo.render(0), image)
    }
}

#[derive(Clone)]
struct Sample {
    title: String,
    detail: String,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            title: "从第一个世界开始".into(),
            detail: "选择 Minecraft 版本，或导入已有整合包。".into(),
        }
    }
}

fn sample_card(art: impl IntoElement, sample: &Sample, cx: &App) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .rounded_lg()
        .overflow_hidden()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().secondary)
        .child(art)
        .child(
            div()
                .px_4()
                .py_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(sample.title.clone()),
                )
                .child(crate::settings::muted(sample.detail.clone(), cx)),
        )
}

pub(crate) fn hero_height(window_width: f32) -> Pixels {
    px((window_width * 0.17).clamp(140., 254.))
}

pub(crate) struct HomeScene {
    data: PathBuf,
    files: FileWork,
    config: Option<Config>,
    active: Option<Applied>,
    notice: Option<Result<&'static str, String>>,
    working: bool,
    library: Option<(AnyWindowHandle, Picker, Subscription)>,
    valley: Arc<Image>,
    sample: Sample,
}

impl HomeScene {
    pub(crate) fn new(data: PathBuf, files: FileWork) -> Self {
        Self {
            data,
            files,
            config: None,
            active: None,
            notice: None,
            working: false,
            library: None,
            valley: Arc::new(Image::from_bytes(
                ImageFormat::Webp,
                include_bytes!("../../frontend/src/assets/taiga-valley.webp").to_vec(),
            )),
            sample: Sample::default(),
        }
    }

    pub(crate) fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        if self.config.is_none() && self.notice.is_none() {
            self.load(cx);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        self.working = true;
        let data = self.data.clone();
        let job = self.files.run(move || {
            let config = storage::read(&data)?;
            let applied = config
                .selected()
                .map(|asset| {
                    let photo = storage::open(&data, asset)?;
                    let image = photo.render(config.framing.blur);
                    Ok::<_, String>(Applied { photo, image })
                })
                .transpose();
            Ok::<_, String>((config, applied))
        });
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.working = false;
                match result {
                    Ok((config, applied)) => {
                        let (image, notice) = match applied {
                            Ok(image) => (image, None),
                            Err(e) => (None, Some(Err(format!("当前图片不可用，已显示山谷。{e}")))),
                        };
                        s.install(config, image, notice, cx);
                    }
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn install(
        &mut self,
        config: Config,
        image: Option<Applied>,
        notice: Option<Result<&'static str, String>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(old) = self.active.take() {
            let original = old.photo.render(0);
            let distinct = !Arc::ptr_eq(&original, &old.image);
            let kept = image.as_ref().is_some_and(|new| new.uses(&old.image));
            let kept_original = image.as_ref().is_some_and(|new| new.uses(&original));
            cx.defer(move |cx| {
                if !kept {
                    cx.drop_image(old.image, None);
                }
                if distinct && !kept_original {
                    cx.drop_image(original, None);
                }
            });
        }
        self.active = image;
        self.config = Some(config);
        self.notice = notice;
        cx.notify();
    }

    pub(crate) fn set_sample(&mut self, launch: Option<(String, String)>, cx: &mut Context<Self>) {
        self.sample = launch
            .map(|(title, detail)| Sample { title, detail })
            .unwrap_or_default();
        cx.notify();
    }

    pub(crate) fn backdrop(&self, height: Pixels) -> AnyElement {
        let framing = self.config.as_ref().map(|c| c.framing).unwrap_or_default();
        self.active.as_ref().map_or_else(
            || {
                div()
                    .relative()
                    .w_full()
                    .h(height)
                    .overflow_hidden()
                    .child(
                        img(self.valley.clone())
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                    .child(div().absolute().inset_0().bg(black().opacity(0.24)))
                    .into_any_element()
            },
            |a| picture(a.image.clone(), framing, height).into_any_element(),
        )
    }

    pub(crate) fn preset_valley(&self) -> Arc<Image> {
        self.valley.clone()
    }

    pub(crate) fn missing_active_picture(&self) -> bool {
        self.active.is_none() && self.config.as_ref().is_some_and(|s| s.active.is_some())
    }

    fn choose(&mut self, collect: bool, w: &Window, cx: &mut Context<Self>) {
        if self.working || self.config.is_none() {
            return;
        }
        self.working = true;
        self.notice = None;
        let window = w.window_handle();
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: collect,
            prompt: Some("选择 PNG、JPEG 或 WebP 图片".into()),
        });
        cx.spawn(async move |view, cx| {
            let result = prompt
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |s, cx| {
                    s.working = false;
                    match result {
                        Ok(Some(paths)) => {
                            if collect && !paths.is_empty() {
                                s.collect(paths, cx);
                            } else if let Some(path) = paths.into_iter().next() {
                                s.open(storage::Selection::New(path), w, cx);
                            }
                        }
                        Ok(None) => (),
                        Err(e) => s.notice = Some(Err(e)),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
        cx.notify();
    }

    fn collect(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(expected) = self.config.clone() else {
            return;
        };
        self.working = true;
        let data = self.data.clone();
        let job = self
            .files
            .run(move || storage::collect(&data, expected, &paths));
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.working = false;
                match result {
                    Ok(config) => {
                        s.config = Some(config);
                        s.notice = Some(Ok("已存入图片库；首页画面没有改变。"));
                    }
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open(&mut self, selection: storage::Selection, w: &Window, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let Some(snapshot) = self.config.clone() else {
            return;
        };
        self.working = true;
        self.notice = None;
        let data = self.data.clone();
        let cached = self.active.clone();
        let window = w.window_handle();
        let job = self.files.run(move || {
            let framed = match &selection {
                storage::Selection::Known(asset) if snapshot.active.as_ref() == Some(&asset.id) => {
                    cached
                        .map_or_else(
                            || storage::open(&data, asset).map(|p| p.framed(snapshot.framing)),
                            Ok,
                        )
                        .map(|loaded| (loaded, snapshot.framing))
                }
                storage::Selection::Known(asset) => storage::open(&data, asset)
                    .map(|p| (p.framed(Framing::default()), Framing::default())),
                storage::Selection::New(path) => storage::import(path)
                    .map(|p| (p.framed(Framing::default()), Framing::default())),
            }?;
            Ok::<_, String>((snapshot, framed))
        });
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |s, cx| match result {
                    Ok((expected, (applied, framing))) => {
                        s.working = false;
                        if !w.has_active_dialog(cx) {
                            let owner = cx.weak_entity();
                            let data = s.data.clone();
                            let tasks = s.files.clone();
                            let sample = s.sample.clone();
                            let draft = cx.new(|cx| {
                                editor::Draft::new(
                                    data, tasks, owner, expected, applied, framing, sample, w, cx,
                                )
                            });
                            w.open_dialog(cx, move |d, w, cx| {
                                let idle = !draft.read(cx).saving();
                                d.centered()
                                    .w((w.viewport_size().width - px(36.)).min(px(740.)))
                                    .max_h(w.viewport_size().height - px(32.))
                                    .title("首页取景")
                                    .entrance(DialogEntrance::FadeSlide)
                                    .keyboard(idle)
                                    .overlay_closable(idle)
                                    .close_button(idle)
                                    .child(draft.clone())
                            });
                        }
                        cx.notify();
                    }
                    Err(e) => {
                        s.working = false;
                        s.notice = Some(Err(e));
                        cx.notify();
                    }
                })
            });
        })
        .detach();
        cx.notify();
    }

    fn fallback(&mut self, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let Some(old) = self.config.clone().filter(|c| c.active.is_some()) else {
            return;
        };
        self.working = true;
        let data = self.data.clone();
        let job = self
            .files
            .run(move || storage::select(&data, old, None, Framing::default()));
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.working = false;
                match result {
                    Ok(config) => s.install(
                        config,
                        None,
                        Some(Ok("首页已恢复山谷；图片仍可重新选择。")),
                        cx,
                    ),
                    Err(e) => s.notice = Some(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn library(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let config = self.config.as_ref()?;
        let choices: Vec<_> = config
            .assets
            .iter()
            .filter(|a| Some(&a.id) != config.active.as_ref())
            .map(|a| Choice::new(&a.id, &a.name, ""))
            .collect();
        if choices.is_empty() {
            return None;
        }
        if self
            .library
            .as_ref()
            .is_none_or(|(old, _, _)| *old != w.window_handle())
        {
            let picker = picker::new(w, cx);
            let sub = cx.subscribe_in(&picker, w, |s, _, Confirm(id), w, cx| {
                if let Some(asset) = s
                    .config
                    .as_ref()
                    .and_then(|c| c.assets.iter().find(|a| &a.id == id))
                {
                    s.open(storage::Selection::Known(asset.clone()), w, cx);
                }
            });
            self.library = Some((w.window_handle(), picker, sub));
        }
        let model = &self.library.as_ref().unwrap().1;
        picker::sync(model, choices, None, w, cx);
        Some(
            div().w(rems(22.)).max_w_full().h_9().child(
                Field::new(model)
                    .accessibility_label("重新取景已保存的图片")
                    .placeholder("选择已保存的图片…")
                    .search_placeholder("查找图片")
                    .disabled(self.working),
            ),
        )
    }
}

impl Render for HomeScene {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.library(w, cx);
        let present = self.config.as_ref().and_then(Config::selected);
        let busy = self.working;
        let panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .min_w_0()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("首页画面"),
            )
            .child(sample_card(self.backdrop(px(124.)), &self.sample, cx))
            .child(crate::settings::muted(
                if let Some(asset) = present {
                    format!("当前图片：{}", asset.name)
                } else {
                    "默认山谷 · 可以选择本机图片；预览满意后再应用到首页。".into()
                },
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("scene-choose")
                            .outline()
                            .label("选择图片并取景…")
                            .disabled(busy || self.config.is_none())
                            .on_click(cx.listener(|s, _, w, cx| s.choose(false, w, cx))),
                    )
                    .child(
                        Button::new("scene-add-library")
                            .ghost()
                            .label("只存入图片库…")
                            .disabled(busy || self.config.is_none())
                            .on_click(cx.listener(|s, _, w, cx| s.choose(true, w, cx))),
                    )
                    .children(present.cloned().map(|asset| {
                        Button::new("scene-adjust")
                            .outline()
                            .label("调整当前取景…")
                            .disabled(busy)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.open(storage::Selection::Known(asset.clone()), w, cx)
                            }))
                    }))
                    .children(present.map(|_| {
                        Button::new("scene-default")
                            .ghost()
                            .label("使用默认山谷")
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.fallback(cx)))
                    }))
                    .children(
                        (self.config.is_none() || self.notice.as_ref().is_some_and(Result::is_err))
                            .then(|| {
                                Button::new("scene-retry")
                                    .ghost()
                                    .label("重新读取")
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| s.load(cx)))
                            }),
                    ),
            );
        panel.children(library).children(if busy {
            Some(crate::settings::muted("正在准备画面…", cx))
        } else {
            self.notice.as_ref().map(|notice| match notice {
                Ok(msg) => crate::settings::muted(*msg, cx),
                Err(e) => div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(e.clone()),
            })
        })
    }
}

fn place(frame: Bounds<Pixels>, size: Size<Pixels>, framing: Framing) -> Bounds<Pixels> {
    let x = frame.size.width / size.width;
    let y = frame.size.height / size.height;
    let scale = match framing.fit {
        Fit::Cover => x.max(y),
        Fit::Contain => x.min(y),
    };
    let size = gpui_kit::size(size.width * scale, size.height * scale);
    let origin = frame.origin
        + point(
            (frame.size.width - size.width) * (f32::from(framing.x) / 100.),
            (frame.size.height - size.height) * (f32::from(framing.y) / 100.),
        );
    Bounds { origin, size }
}

fn picture(image: Arc<RenderImage>, framing: Framing, height: Pixels) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
                return;
            }
            let pixels = image.size(0);
            let size = size(px(pixels.width.0 as f32), px(pixels.height.0 as f32));
            let target = place(bounds, size, framing);
            window.paint_quad(fill(bounds, cx.theme().background));
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                if let Err(e) =
                    window.paint_image(target, target, Default::default(), image.clone(), 0, false)
                {
                    ylmcl_storage::diagnostic!("home scene not painted: {e}");
                }
            });
            window.paint_quad(fill(bounds, black().opacity(f32::from(framing.dim) / 100.)));
        },
    )
    .w_full()
    .h(height)
}

impl Photo {
    fn framed(self, frame: Framing) -> Applied {
        let image = self.render(frame.blur);
        Applied { photo: self, image }
    }
}
