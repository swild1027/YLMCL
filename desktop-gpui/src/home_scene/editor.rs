use super::*;
use gpui_kit::component::{
    Selectable,
    button::ButtonGroup,
    slider::{Slider, SliderEvent, SliderState, SliderValue},
};
use gpui_kit::{base::TestSupportExt as _, prelude::FluentBuilder as _};
use std::time::Duration;

#[derive(Clone, Copy)]
struct FramingDrag(EntityId);

struct DragMark;
impl Render for DragMark {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_0()
    }
}

pub(super) struct Draft {
    data: PathBuf,
    files: FileWork,
    owner: WeakEntity<HomeScene>,
    expected: Config,
    photo: Photo,
    image: Arc<RenderImage>,
    initial_image: Arc<RenderImage>,
    framing: Framing,
    comparing: bool,
    ready_blur: u8,
    sample: Sample,
    sliders: [Entity<SliderState>; 4],
    _changes: Vec<Subscription>,
    blur_task: Option<Task<()>>,
    blur_worker: Arc<tokio::sync::Semaphore>,
    blur_rev: u64,
    saving: bool,
    error: Option<String>,
}

const LIMITS: [u8; 4] = [100, 100, 85, 16];
const LABELS: [&str; 4] = ["水平取景", "垂直取景", "压暗", "模糊"];

impl Draft {
    pub fn new(
        scene: &HomeScene,
        owner: WeakEntity<HomeScene>,
        expected: Config,
        applied: Applied,
        framing: Framing,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|s, cx| {
            let active = s
                .owner
                .upgrade()
                .and_then(|view| view.read(cx).active.clone());
            let mut released: Vec<Arc<RenderImage>> = Vec::new();
            for image in [s.image.clone(), s.initial_image.clone(), s.photo.render(0)] {
                let keep = active.as_ref().is_some_and(|a| a.uses(&image));
                if !keep && !released.iter().any(|old| Arc::ptr_eq(old, &image)) {
                    released.push(image);
                }
            }
            cx.defer(move |cx| {
                for image in released {
                    cx.drop_image(image, None);
                }
            });
        })
        .detach();
        let values = [framing.x, framing.y, framing.dim, framing.blur];
        let sliders = std::array::from_fn(|i| {
            cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(f32::from(LIMITS[i]))
                    .step(1.)
                    .default_value(f32::from(values[i]))
            })
        });
        let changes = sliders
            .iter()
            .enumerate()
            .map(|(i, slider)| {
                cx.subscribe_in(slider, w, move |s, _, e, _, cx| {
                    if s.saving {
                        return;
                    }
                    if let SliderEvent::Change(SliderValue::Single(n)) = *e {
                        s.set_value(i, (n.round() as u8).min(LIMITS[i]), cx);
                    }
                })
            })
            .collect();
        Self {
            data: scene.data.clone(),
            files: scene.files.clone(),
            owner,
            expected,
            photo: applied.photo,
            initial_image: applied.image.clone(),
            image: applied.image,
            framing,
            comparing: false,
            ready_blur: framing.blur,
            sample: scene.sample.clone(),
            sliders,
            _changes: changes,
            blur_task: None,
            blur_worker: Arc::new(tokio::sync::Semaphore::new(1)),
            blur_rev: 0,
            saving: false,
            error: None,
        }
    }

    pub fn saving(&self) -> bool {
        self.saving
    }

    fn set_value(&mut self, i: usize, n: u8, cx: &mut Context<Self>) {
        let old = self.framing;
        self.comparing = false;
        match i {
            0 => self.framing.x = n,
            1 => self.framing.y = n,
            2 => self.framing.dim = n,
            3 => self.framing.blur = n,
            _ => return,
        }
        if old == self.framing {
            return;
        }
        self.error = None;
        if i == 3 {
            self.prepare_blur(cx);
        }
        cx.notify();
    }

    fn drag(&mut self, e: &DragMoveEvent<FramingDrag>, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving || e.drag(cx).0 != cx.entity_id() {
            return;
        }
        let b = e.bounds;
        if b.size.width <= px(0.) || b.size.height <= px(0.) {
            return;
        }
        let p = e.event.position - b.origin;
        let x = ((p.x / b.size.width) * 100.).round().clamp(0., 100.) as u8;
        let y = ((p.y / b.size.height) * 100.).round().clamp(0., 100.) as u8;
        if x == self.framing.x && y == self.framing.y {
            return;
        }
        self.framing.x = x;
        self.framing.y = y;
        self.comparing = false;
        for (i, n) in [x, y].into_iter().enumerate() {
            self.sliders[i].update(cx, |s, cx| s.set_value(f32::from(n), w, cx));
        }
        self.error = None;
        cx.notify();
    }

    fn replace_image(&mut self, image: Arc<RenderImage>, cx: &mut Context<Self>) {
        if !Arc::ptr_eq(&self.image, &image) {
            let previous = std::mem::replace(&mut self.image, image);
            if !Arc::ptr_eq(&previous, &self.initial_image) {
                cx.defer(move |cx| cx.drop_image(previous, None));
            }
        }
    }

    fn prepare_blur(&mut self, cx: &mut Context<Self>) {
        self.blur_rev += 1;
        let rev = self.blur_rev;
        let n = self.framing.blur;
        let photo = self.photo.clone();
        if n == 0 {
            self.blur_task = None;
            self.replace_image(photo.render(0), cx);
            self.ready_blur = 0;
            return;
        }
        let files = self.files.clone();
        let worker = self.blur_worker.clone();
        let timer = cx.background_executor().timer(Duration::from_millis(100));
        self.blur_task = Some(cx.spawn(async move |view, cx| {
            timer.await;
            let Ok(permit) = worker.acquire_owned().await else {
                return;
            };
            let result = files
                .run(move || {
                    // A canceled GUI task does not abort an already-running
                    // blocking decode. Hold the permit inside the worker.
                    let _permit = permit;
                    photo.render(n)
                })
                .await;
            let _ = view.update(cx, |s, cx| {
                if s.blur_rev != rev {
                    return;
                }
                s.blur_task = None;
                match result {
                    Ok(image) => {
                        s.replace_image(image, cx);
                        s.ready_blur = n;
                    }
                    Err(e) => s.error = Some(format!("无法更新模糊预览：{e}")),
                }
                cx.notify();
            });
        }));
    }

    fn apply(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.saving
            || self.blur_task.is_some()
            || self.ready_blur != self.framing.blur
            || self.error.is_some()
        {
            return;
        }
        self.saving = true;
        let expected = self.expected.clone();
        let frame = self.framing;
        let photo = self.photo.clone();
        let data = self.data.clone();
        let owner = self.owner.clone();
        let window = w.window_handle();
        let image = self.image.clone();
        let job = self.files.run(move || {
            storage::select(&data, expected, Some(&photo), frame).map(|c| {
                (
                    c,
                    Applied {
                        photo: photo.saved(),
                        image,
                    },
                )
            })
        });
        cx.refresh_windows();
        cx.spawn(async move |view, cx| {
            let result = job.await.and_then(|r| r);
            match result {
                Ok((config, applied)) => {
                    let _ = owner.update(cx, |s, cx| {
                        s.install(config, Some(applied), Some(Ok("首页画面已应用。")), cx)
                    });
                    let _ = window.update(cx, |_, w, cx| w.close_dialog(cx));
                }
                Err(e) => {
                    let _ = owner.update(cx, |s, cx| {
                        s.notice = Some(Err(e.clone()));
                        cx.notify();
                    });
                    let _ = view.update(cx, |s, cx| {
                        s.saving = false;
                        s.error = Some(e);
                        cx.refresh_windows();
                        cx.notify();
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }
}

impl Render for Draft {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = cx.entity_id();
        let frame = self.framing;
        let busy = self.saving;
        let (image, displayed) = if self.comparing {
            (
                self.photo.render(0),
                Framing {
                    dim: 0,
                    blur: 0,
                    ..frame
                },
            )
        } else {
            (self.image.clone(), frame)
        };
        let view = div()
            .id("scene-drag-preview")
            .test_support()
            .overflow_hidden()
            .cursor_move()
            .when(!busy, |d| {
                d.on_drag(FramingDrag(id), |_, _, _, cx| cx.new(|_| DragMark))
                    .on_drag_move(
                        cx.listener(|s, e: &DragMoveEvent<FramingDrag>, w, cx| s.drag(e, w, cx)),
                    )
            })
            .child(picture(image, displayed, px(154.)));
        let rows = [frame.x, frame.y, frame.dim, frame.blur]
            .into_iter()
            .enumerate()
            .map(|(i, n)| {
                div()
                    .flex_1()
                    .min_w(rems(16.))
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().w_20().flex_shrink_0().child(LABELS[i]))
                    .child(
                        div().min_w_0().flex_1().child(
                            Slider::new(&self.sliders[i])
                                .accessibility_label(LABELS[i])
                                .disabled(busy),
                        ),
                    )
                    .child(
                        crate::settings::muted(
                            format!("{n}{}", if i == 3 { " px" } else { "%" }),
                            cx,
                        )
                        .w_12(),
                    )
            });
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .gap_3()
            .child(
                div()
                    .id("scene-preview-body")
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(sample_card(view, &self.sample, cx))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .items_center()
                            .justify_between()
                            .child(crate::settings::muted(
                                if self.comparing {
                                    "正在对照无效果的画面 · 取景位置不变"
                                } else {
                                    "直接拖动画面，或用下方控件微调。"
                                },
                                cx,
                            ))
                            .child(
                                Button::new("scene-compare")
                                    .ghost()
                                    .label(if self.comparing {
                                        "返回效果预览"
                                    } else {
                                        "对照无效果"
                                    })
                                    .disabled(busy || frame.dim == 0 && frame.blur == 0)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.comparing = !s.comparing;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        ButtonGroup::new("scene-fit")
                            .outline()
                            .child(
                                Button::new("scene-cover")
                                    .label("铺满画面")
                                    .selected(frame.fit == Fit::Cover)
                                    .disabled(busy),
                            )
                            .child(
                                Button::new("scene-contain")
                                    .label("保留整张图片")
                                    .selected(frame.fit == Fit::Contain)
                                    .disabled(busy),
                            )
                            .on_click(cx.listener(|s, values: &Vec<usize>, _, cx| {
                                if let Some(index) = values.first() {
                                    s.framing.fit = if *index == 0 {
                                        Fit::Cover
                                    } else {
                                        Fit::Contain
                                    };
                                    s.comparing = false;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(div().flex().flex_wrap().gap_3().children(rows))
                    .children(self.error.as_ref().map(|e| {
                        div()
                            .id("scene-error")
                            .role(Role::Alert)
                            .text_color(cx.theme().danger)
                            .text_sm()
                            .child(e.clone())
                    })),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .justify_between()
                    .gap_2()
                    .child(crate::settings::muted(
                        if busy {
                            "正在保存…"
                        } else if self.blur_task.is_some() {
                            "正在更新模糊预览…"
                        } else {
                            "未应用前，首页保持原样。"
                        },
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("scene-cancel")
                                    .outline()
                                    .label("取消")
                                    .disabled(busy)
                                    .on_click(|_, w, cx| w.close_dialog(cx)),
                            )
                            .child(
                                Button::new("scene-apply")
                                    .primary()
                                    .label("应用到首页")
                                    .disabled(
                                        busy || self.blur_task.is_some()
                                            || self.ready_blur != frame.blur
                                            || self.error.is_some(),
                                    )
                                    .on_click(cx.listener(|s, _, w, cx| s.apply(w, cx))),
                            ),
                    ),
            )
    }
}
