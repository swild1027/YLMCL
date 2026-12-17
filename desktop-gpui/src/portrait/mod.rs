//! Retained portrait. Pointer events change the desired pose; a single worker
//! draws the newest request. No idle redraw timer, no game state in the view.
mod collection;
mod font;
mod gpu;
mod inventory;
mod mesh;
#[cfg(windows)]
mod native;
#[cfg(windows)]
mod native_mesh;
mod pointer;
mod preferences;
mod skin;
mod wardrobe;

/// Opt-in fixture input in an inactive window. Never relax the foreground
/// requirement for the OS pointer or the outside-window sampler.
#[cfg(all(windows, feature = "ui-replay"))]
pub(crate) struct ReplayPointer(pub bool);
#[cfg(all(windows, feature = "ui-replay"))]
impl gpui_kit::Global for ReplayPointer {}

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
    #[cfg(windows)]
    native: Option<native::Preview>,
    inventory: std::rc::Rc<std::cell::RefCell<inventory::Surface>>,
    frame: Option<Arc<RenderImage>>,
    desired: Option<FrameSpec>,
    painted: Option<FrameSpec>,
    busy: bool,
    visible: bool,
    revision: u64,
    error: Option<String>,
    outside: Option<Point<Pixels>>,
    outside_task: Option<Task<()>>,
    outside_epoch: u64,
    _motion: Subscription,
    activation: Option<Subscription>,
    pub wardrobe: bool,
    collection: Option<collection::Book>,
    collection_epoch: u64,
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
            collection: None,
            collection_epoch: 0,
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
            #[cfg(windows)]
            native: None,
            inventory: Default::default(),
            frame: None,
            desired: None,
            painted: None,
            busy: false,
            visible: true,
            revision: 0,
            error: None,
            outside: None,
            outside_task: None,
            outside_epoch: 0,
            _motion: cx.observe_global::<crate::preferences::Preferences>(|s, cx| {
                if s.outside_task.is_some()
                    && (cx.reduce_motion()
                        || cx.global::<crate::preferences::Preferences>().reduce_motion)
                {
                    s.stop_outside();
                    cx.notify();
                }
            }),

            activation: None,
        }
    }
    pub(crate) fn refresh_offline_name(&mut self, id: &str, cx: &mut Context<Self>) {
        if matches!(&self.target,Some(AppearanceTarget::Instance(active)) if active==id) {
            self.read_skin(cx);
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
        self.release_inventory(cx);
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
        self.release_inventory(cx);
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
            #[cfg(windows)]
            {
                self.native = None;
            }
            // Stop live work immediately. The existing page retention
            // policy owns just the most recent inventory surface.
            self.painted = None;
            self.desired = None;
            if let Some(frame) = self.frame.take() {
                retire_image(frame, cx)
            }
        }
        cx.notify()
    }
    pub(crate) fn inventory_cached(&self) -> bool {
        self.inventory.borrow().cached()
    }

    pub(crate) fn release_inventory(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.inventory.borrow_mut().release() {
            retire_image(old, cx);
        }
    }

    pub fn current_frame(&self) -> Option<Arc<RenderImage>> {
        if self.wardrobe {
            self.frame.clone()
        } else {
            self.inventory.borrow().poster()
        }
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
        if self.busy
            || !self.visible
            || !self.wardrobe
            || (self.error.is_some() && self.try_on().is_none())
            || self.desired == self.painted
        {
            return;
        }
        let (Some(spec), Some(skin)) = (self.desired, self.shown_skin().cloned()) else {
            return;
        };
        #[cfg(windows)]
        if native::enabled() && !self.native.as_ref().is_some_and(|n| n.failed()) {
            if self.native.is_none() {
                let (failed, ready) = tokio::sync::oneshot::channel();
                let session = Arc::new(native_mesh::NativeMeshSession::new(move || {
                    let _ = failed.send(());
                }));
                let identity = Arc::downgrade(&session);
                self.native = Some(native::Preview::new(session));
                cx.spawn(async move |view, cx| {
                    if ready.await.is_err() {
                        return;
                    }
                    let Some(identity) = identity.upgrade() else {
                        return;
                    };
                    let _ = view.update(cx, |s, cx| {
                        if s.visible
                            && s.wardrobe
                            && s.native.as_ref().is_some_and(|n| n.owns(&identity))
                        {
                            s.painted = None;
                            s.draw(cx);
                        }
                    });
                })
                .detach();
            }
            self.native.as_mut().unwrap().prepare(skin, spec);
            self.painted = Some(spec);
            cx.notify();
            return;
        }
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
                if s.visible && s.wardrobe {
                    match result {
                        Ok((worker, frame)) => {
                            s.worker = Some(worker);
                            if s.revision == rev
                                && s.shown_skin()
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
    fn inventory_panel(&self, cx: &Context<Self>) -> Div {
        let surface = self.inventory.clone();
        let skin = self.skin.clone();
        let view = cx.weak_entity();
        let outside = self.outside;
        div().track_focus(&self.focus).size_full().child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    if !bounds.intersects(&window.content_mask().bounds) {
                        return;
                    }
                    // Read the most recent pointer at the frame's paint phase instead
                    // of presenting a background result from an older input sample.
                    let mut pointer = outside.unwrap_or_else(|| window.mouse_position());
                    #[cfg(windows)]
                    if window.is_window_active() && crate::preferences::follow_pointer(cx) {
                        if let Ok(Some(point)) = Self::foreground_position(window) {
                            pointer = point
                        }
                        if !window.is_window_hovered()
                            && view
                                .read_with(cx, |s, _| s.visible && s.outside_task.is_none())
                                .unwrap_or(false)
                        {
                            let owner = view.clone();
                            window.defer(cx, move |window, cx| {
                                if !window.is_window_hovered() {
                                    let _ = owner.update(cx, |s, cx| s.start_outside(window, cx));
                                }
                            });
                        }
                    }
                    #[cfg(windows)]
                    let mut frame_pending = None;
                    #[cfg(not(windows))]
                    let frame_pending: Option<std::time::Instant> = None;
                    if let Some(skin) = &skin {
                        let spec = Self::spec(bounds, pointer, window, cx);
                        let mut surface = surface.borrow_mut();
                        let result = (|| -> Result<(), String> {
                            #[cfg(windows)]
                            if let Some(frame) = surface.native_frame(skin, spec, &view, cx) {
                                window.paint_d3d11_surface(bounds, frame);
                                return Ok(());
                            }
                            if let Some(image) = surface.update(skin, spec)? {
                                retire_image(image, cx)
                            }
                            if let Some(image) = surface.current() {
                                window
                                    .paint_image(
                                        bounds,
                                        bounds,
                                        Default::default(),
                                        image,
                                        0,
                                        false,
                                    )
                                    .map_err(|e| e.to_string())?
                            }
                            Ok(())
                        })();
                        #[cfg(windows)]
                        if window.is_window_active()
                            && crate::preferences::follow_pointer(cx)
                            && surface.moving()
                        {
                            // Coalesce high-rate pointer motion into the next display
                            // frame. Paint still samples the newest cursor, never a tween.
                            frame_pending = Some(std::time::Instant::now());
                            window.request_animation_frame()
                        }
                        if let Err(e) = result {
                            let owner = view.clone();
                            cx.defer(move |cx| {
                                let _ = owner.update(cx, |s, cx| {
                                    s.error = Some(e);
                                    cx.notify()
                                });
                            });
                        }
                    }
                    let last_request = std::cell::Cell::new(frame_pending);
                    window.on_mouse_event::<MouseMoveEvent>(move |_, phase, w, cx| {
                        if phase == DispatchPhase::Capture
                            && w.is_window_active()
                            && crate::preferences::follow_pointer(cx)
                        {
                            if view
                                .read_with(cx, |s, _| s.outside_task.is_some())
                                .unwrap_or(false)
                            {
                                let _ = view.update(cx, |s, _| s.stop_outside());
                            }
                            // A new native pointer event needs a frame, not an
                            // update to the portrait/account's owned state.
                            // A queued callback isn't proof the portrait painted.
                            // Bound coalescing even if another view skipped this draw.
                            let now = std::time::Instant::now();
                            if last_request.get().is_none_or(|at| {
                                now.duration_since(at) >= std::time::Duration::from_millis(20)
                            }) {
                                last_request.set(Some(now));
                                cx.notify(view.entity_id());
                            }
                        }
                    });
                },
            )
            .size_full(),
        )
    }
    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) fn inventory_probe(&self) -> serde_json::Value {
        if self.visible && !self.wardrobe {
            self.inventory.borrow().probe()
        } else {
            serde_json::Value::Null
        }
    }

    fn spec(bounds: Bounds<Pixels>, point: Point<Pixels>, window: &Window, cx: &App) -> FrameSpec {
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let active = window.is_window_active();
        #[cfg(all(windows, feature = "ui-replay"))]
        let active = active || cx.try_global::<ReplayPointer>().is_some_and(|m| m.0);
        let pose = if crate::preferences::follow_pointer(cx) && active && height > 0. {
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
        if let Some(e) = &self.error
            && self.try_on().is_none()
        {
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
        if !self.wardrobe {
            return self.inventory_panel(cx);
        }
        if let Some(frame) = &self.frame {
            panel = panel.child(img(frame.clone()).absolute().inset_0().size_full())
        }
        #[cfg(windows)]
        let native_frame = self.native.as_ref().and_then(|n| n.frame());
        let (yaw, pitch, layers) = (self.yaw, self.pitch, self.layers);
        let preview = panel.child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    let spec = FrameSpec {
                        width: (f32::from(bounds.size.width) * window.scale_factor())
                            .round()
                            .max(1.) as u32,
                        height: (f32::from(bounds.size.height) * window.scale_factor())
                            .round()
                            .max(1.) as u32,
                        camera: Camera::Wardrobe { yaw, pitch },
                        layers,
                    };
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
                    if let Some(frame) = &native_frame
                        && !frame.session.failed()
                    {
                        let size = size(
                            DevicePixels(frame.width as i32),
                            DevicePixels(frame.height as i32),
                        );
                        let visible =
                            bounds.intersect(&ObjectFit::Contain.get_bounds(bounds, size));
                        window.paint_d3d11_surface(visible, frame.clone());
                    }
                    let owner = view.clone();
                    window.on_mouse_event::<MouseUpEvent>(move |e, phase, _, cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            let _ = owner.update(cx, |s, _| s.drag = None);
                        }
                    });
                    window.on_mouse_event::<MouseMoveEvent>(move |event, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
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
                        }
                    });
                },
            )
            .size_full(),
        );
        self.wardrobe_view(preview, window, cx)
    }
}

/// The current window may be borrowed by an input listener. Evict once GPUI
/// has returned it to the application, so closed dialogs do not leak atlas tiles.
pub(super) fn retire_image(image: Arc<RenderImage>, cx: &mut App) {
    cx.defer(move |cx| cx.drop_image(image, None))
}

pub(crate) fn account_face(
    snapshot: ylmcl_contract::AppearanceSnapshot,
) -> Result<Arc<RenderImage>, String> {
    Ok(skin::Skin::from_snapshot(snapshot)?.face)
}
