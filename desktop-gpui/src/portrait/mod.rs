//! Retained portrait. Pointer events change the desired pose; a single worker
//! draws the newest request. No idle redraw timer, no game state in the view.
mod font;
mod gpu;
mod mesh;
mod pointer;
mod preferences;
mod skin;
mod wardrobe;

use gpu::{FrameSpec, Renderer};
use gpui_kit::component::{
    ActiveTheme,
    button::{Button, ButtonVariants},
};
use gpui_kit::*;
use mesh::{Camera, Pose};
use skin::Skin;
use std::sync::Arc;
use tokio::runtime::Handle;
use ylmcl_app::AppService;
use ylmcl_contract::AppearanceTarget;

pub struct Portrait {
    data: std::path::PathBuf,
    options_open: crate::disclosure::Disclosure,
    history_open: crate::disclosure::Disclosure,
    history_value: Option<bool>,
    history_seq: u64,
    picker_open: bool,
    runtime: Handle,
    service: Arc<AppService>,
    target: Option<AppearanceTarget>,
    skin: Option<Arc<Skin>>,
    worker: Option<Renderer>,
    frame: Option<Arc<RenderImage>>,
    desired: Option<FrameSpec>,
    painted: Option<FrameSpec>,
    busy: bool,
    visible: bool,
    revision: u64,
    error: Option<String>,
    outside: Option<Point<Pixels>>,
    outside_task: Option<Task<()>>,
    activation: Option<Subscription>,
    pub wardrobe: bool,
    focus: FocusHandle,
    yaw: f32,
    pitch: f32,
    layers: bool,
    model_slim: bool,
    saving: bool,
    drag: Option<(Point<Pixels>, f32, f32)>,
    reset: Option<(std::time::Instant, f32, f32)>,
    notice: Option<String>,
}
pub struct IdentityChanged;
impl EventEmitter<IdentityChanged> for Portrait {}
impl Portrait {
    pub fn identity(&self) -> Option<(&str, &str, Arc<RenderImage>)> {
        let skin = self.skin.as_ref()?;
        let kind = match self.target.as_ref() {
            Some(AppearanceTarget::Account(id)) if id.starts_with("littleskin-") => "LittleSkin",
            Some(AppearanceTarget::Account(id)) if !id.starts_with("offline-") => "微软正版",
            _ => "离线身份",
        };
        Some((&skin.name, kind, skin.face.clone()))
    }

    pub fn new(
        service: Arc<AppService>,
        runtime: Handle,
        data: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            data,
            options_open: Default::default(),
            history_open: Default::default(),
            history_value: None,
            history_seq: 0,
            picker_open: false,
            wardrobe: false,
            focus: cx.focus_handle(),
            yaw: 0.,
            pitch: -8.,
            layers: true,
            model_slim: false,
            saving: false,
            drag: None,
            reset: None,
            notice: None,
            runtime,
            service,
            target: None,
            skin: None,
            worker: None,
            frame: None,
            desired: None,
            painted: None,
            busy: false,
            visible: true,
            revision: 0,
            error: None,
            outside: None,
            outside_task: None,
            activation: None,
        }
    }
    pub fn select(&mut self, target: AppearanceTarget, cx: &mut Context<Self>) {
        if self.target.as_ref() == Some(&target) {
            return;
        }
        self.target = Some(target);
        self.read_skin(cx);
    }
    fn read_skin(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        let rev = self.revision;
        self.error = None;
        if let Some(old) = self.skin.take() {
            retire_image(old.face.clone(), cx)
        }
        self.painted = None;
        cx.emit(IdentityChanged);
        if let Some(frame) = self.frame.take() {
            retire_image(frame, cx)
        }
        let Some(target) = self.target.clone() else {
            return;
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        let task = self.runtime.spawn(skin::load(
            self.service.clone(),
            target,
            self.data.clone(),
            tx,
        ));
        cx.spawn(async move |view, cx| {
            if let Ok(Some(skin)) = rx.await {
                let _ = view.update(cx, |s, cx| {
                    if s.revision == rev {
                        s.install_skin(skin, cx);
                        cx.notify()
                    }
                });
            }
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.revision == rev {
                    match result {
                        Ok(skin) => s.install_skin(skin, cx),
                        Err(e) if s.skin.is_some() => {
                            s.notice = Some(format!("同步失败，显示上次皮肤：{e}"))
                        }
                        Err(e) => s.error = Some(e),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify()
    }
    fn install_skin(&mut self, skin: Skin, cx: &mut Context<Self>) {
        self.model_slim = skin.slim;
        if let Some(old) = self.skin.replace(Arc::new(skin)) {
            retire_image(old.face.clone(), cx)
        }
        self.painted = None;
        self.draw(cx);
        cx.emit(IdentityChanged)
    }
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if !visible {
            self.stop_outside();
            self.worker = None;
            self.painted = None;
            self.desired = None;
            if let Some(frame) = self.frame.take() {
                retire_image(frame, cx)
            }
        }
        cx.notify()
    }
    pub fn current_frame(&self) -> Option<Arc<RenderImage>> {
        self.frame.clone()
    }
    pub fn clear_target(&mut self, cx: &mut Context<Self>) {
        self.target = None;
        self.read_skin(cx);
        cx.notify()
    }
    fn request(&mut self, spec: FrameSpec, cx: &mut Context<Self>) {
        if !self.visible || self.desired == Some(spec) {
            return;
        }
        self.desired = Some(spec);
        self.draw(cx)
    }
    fn draw(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.visible || self.error.is_some() || self.desired == self.painted {
            return;
        }
        let (Some(spec), Some(skin)) = (self.desired, self.skin.clone()) else {
            return;
        };
        self.busy = true;
        let rev = self.revision;
        let requested = skin.clone();
        let runtime = self.runtime.clone();
        let worker = self.worker.take();
        let task = self.runtime.spawn_blocking(move || {
            let mut worker = match worker {
                Some(w) => w,
                None => runtime.block_on(Renderer::new())?,
            };
            let pixels = worker.render(skin, spec)?;
            Ok::<_, String>((worker, pixels))
        });
        cx.spawn(async move |view, cx| {
            let result = task
                .await
                .map_err(|e| format!("人物渲染线程：{e}"))
                .and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                if s.visible {
                    match result {
                        Ok((worker, frame)) => {
                            s.worker = Some(worker);
                            if s.revision == rev
                                && s.skin
                                    .as_ref()
                                    .is_some_and(|active| Arc::ptr_eq(active, &requested))
                                && matches!(spec.camera, Camera::Wardrobe { .. }) == s.wardrobe
                            {
                                s.painted = Some(spec);
                                if let Some(old) = s.frame.replace(frame) {
                                    retire_image(old, cx)
                                }
                            }
                        }
                        Err(e) if s.revision == rev => s.error = Some(e),
                        Err(_) => {}
                    }
                    s.draw(cx);
                    cx.notify()
                }
            });
        })
        .detach()
    }
    fn spec(bounds: Bounds<Pixels>, point: Point<Pixels>, window: &Window, cx: &App) -> FrameSpec {
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let pose = if !cx.reduce_motion() && window.is_window_active() && height > 0. {
            Pose::follow(
                width,
                height,
                f32::from(point.x - bounds.origin.x),
                f32::from(point.y - bounds.origin.y),
            )
        } else {
            Pose::REST
        };
        FrameSpec {
            width: (width * window.scale_factor()).round().max(1.) as u32,
            height: (height * window.scale_factor()).round().max(1.) as u32,
            camera: Camera::Inventory(pose),
            layers: true,
        }
    }
}
impl Render for Portrait {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.weak_entity();
        let mut panel = div().relative().size_full();
        if let Some(e) = &self.error {
            let error = panel
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(e.clone()),
                )
                .child(
                    Button::new("portrait-retry")
                        .ghost()
                        .label("重试人物预览")
                        .on_click(cx.listener(|s, _, _, cx| s.read_skin(cx))),
                );
            return if self.wardrobe {
                self.wardrobe_view(error, window, cx)
            } else {
                error
            };
        }
        if let Some(frame) = &self.frame {
            panel = panel.child(img(frame.clone()).absolute().inset_0().size_full())
        }
        let outside = self.outside;
        let dressing = self.wardrobe.then_some((self.yaw, self.pitch, self.layers));
        let preview = panel.child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    let mut spec = Self::spec(
                        bounds,
                        outside.unwrap_or_else(|| window.mouse_position()),
                        window,
                        cx,
                    );
                    if let Some((yaw, pitch, layers)) = dressing {
                        spec.camera = Camera::Wardrobe { yaw, pitch };
                        spec.layers = layers;
                    }
                    if view
                        .read_with(cx, |s, _| s.desired != Some(spec))
                        .unwrap_or(false)
                    {
                        let view = view.clone();
                        cx.defer(move |cx| {
                            let _ = view.update(cx, |s, cx| s.request(spec, cx));
                        });
                    }
                    #[cfg(windows)]
                    if dressing.is_none()
                        && !window.is_window_hovered()
                        && window.is_window_active()
                        && !cx.reduce_motion()
                        && view
                            .read_with(cx, |s, _| s.visible && s.outside_task.is_none())
                            .unwrap_or(false)
                    {
                        // On Windows GPUI refreshes the window's hover flag on
                        // WM_MOUSELEAVE; it does not dispatch a MouseExitEvent.
                        let owner = view.clone();
                        window.defer(cx, move |window, cx| {
                            if !window.is_window_hovered() {
                                let _ = owner.update(cx, |s, cx| s.start_outside(window, cx));
                            }
                        });
                    }
                    if dressing.is_some() {
                        let owner = view.clone();
                        window.on_mouse_event::<MouseUpEvent>(move |e, _, _, cx| {
                            if e.button == MouseButton::Left {
                                let _ = owner.update(cx, |s, _| s.drag = None);
                            }
                        });
                    }
                    window.on_mouse_event::<MouseMoveEvent>(move |event, phase, window, cx| {
                        if phase == DispatchPhase::Capture {
                            if dressing.is_some() {
                                let _ = view.update(cx, |s, cx| {
                                    if let Some((origin, yaw, pitch)) = s.drag {
                                        if event.pressed_button != Some(MouseButton::Left) {
                                            s.drag = None;
                                            return;
                                        }
                                        s.yaw = yaw + f32::from(event.position.x - origin.x) * 0.7;
                                        s.pitch = (pitch
                                            - f32::from(event.position.y - origin.y) * 0.4)
                                            .clamp(-65., 65.);
                                        cx.notify()
                                    }
                                });
                                return;
                            }
                            let spec = Self::spec(bounds, event.position, window, cx);
                            let _ = view.update(cx, |s, cx| {
                                s.stop_outside();
                                s.request(spec, cx)
                            });
                        }
                    });
                },
            )
            .size_full(),
        );
        if self.wardrobe {
            self.wardrobe_view(preview, window, cx)
        } else {
            preview
        }
    }
}

/// The current window may be borrowed by an input listener. Evict once GPUI
/// has returned it to the application, so closed dialogs do not leak atlas tiles.
pub(super) fn retire_image(image: Arc<RenderImage>, cx: &mut App) {
    cx.defer(move |cx| cx.drop_image(image, None))
}
