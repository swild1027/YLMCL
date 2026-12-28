//! The server supplies only a confirmed-running hint. Decorative feedback
//! is local: no command content, polling, server identity or system input.
mod motion;
#[cfg(windows)]
mod native;

use gpui_kit::{
    component::{
        WindowExt,
        button::{Button, ButtonVariants},
    },
    *,
};
use motion::Motion;
use std::{
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

#[cfg(windows)]
#[repr(C)]
#[derive(Copy, Clone, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Pose {
    size: f32,
    yaw: f32,
    pitch: f32,
    quality: f32,
    lamps: [f32; 20],
}

#[cfg(all(windows, feature = "ui-replay"))]
pub(crate) struct Preview(pub bool);
#[cfg(all(windows, feature = "ui-replay"))]
impl Global for Preview {}

static STILL: OnceLock<Arc<Image>> = OnceLock::new();

// The small icon is also used by the player's module picker.
pub(crate) fn release_poster(cx: &mut App) {
    if let Some(image) = STILL.get() {
        image.evict_decoded(cx);
    }
}

pub(crate) fn still() -> Arc<Image> {
    STILL
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Webp,
                include_bytes!("../../assets/command-core.webp").to_vec(),
            ))
        })
        .clone()
}

pub(crate) fn still_icon() -> Arc<Image> {
    static IMAGE: OnceLock<Arc<Image>> = OnceLock::new();
    IMAGE
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Webp,
                include_bytes!("../../assets/core-mini.webp").to_vec(),
            ))
        })
        .clone()
}

pub(crate) struct Core {
    painted: std::rc::Rc<std::cell::Cell<bool>>,
    pub(crate) icon: bool,
    small_since: Option<Instant>,
    loading: Option<Task<()>>,
    motion: Motion,
    detail: bool,
    failed: bool,
    observing: Option<(WindowId, [Subscription; 2])>,
    last: Option<Instant>,
    timer: Option<Task<()>>,
    fast: bool,
    born: Instant,
    detail_view: Option<WeakEntity<Core>>,
    #[cfg(windows)]
    session: Option<Arc<native::Session>>,
}

impl Core {
    pub(crate) fn new() -> Self {
        Self {
            painted: Default::default(),
            icon: false,
            small_since: None,
            loading: None,
            motion: Motion::default(),
            detail: false,
            failed: !cfg!(windows),
            observing: None,
            last: None,
            timer: None,
            fast: false,
            born: Instant::now(),
            detail_view: None,
            #[cfg(windows)]
            session: None,
        }
    }
    pub(crate) fn update_scene(&mut self, icon: bool, running: bool, cx: &mut Context<Self>) {
        if self.motion.running != running {
            self.motion.running = running;
            if let Some(viewer) = self.detail_view.as_ref().and_then(|v| v.upgrade()) {
                viewer.update(cx, |s, cx| {
                    s.motion.running = running;
                    cx.notify()
                });
            }
        }
        self.show_icon(icon);
    }
    fn show_icon(&mut self, icon: bool) {
        if icon == self.icon {
            return;
        }
        self.icon = icon;
        self.small_since = icon.then(Instant::now);
        self.loading = None;
        #[cfg(windows)]
        if !icon && self.session.as_ref().is_some_and(|s| s.compact) {
            self.session = None;
        }
    }

    pub(crate) fn suspend(&mut self) {
        self.pause();
        self.loading = None;
        self.motion = Motion::default();
        self.observing = None;
        self.detail_view = None;
    }

    pub(crate) fn resident(&self) -> bool {
        #[cfg(windows)]
        {
            self.session.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub(crate) fn leave(&mut self) {
        self.suspend();
        #[cfg(windows)]
        {
            self.session = None;
        }
    }
    fn pause(&mut self) {
        self.painted.set(false);
        self.timer = None;
        self.last = None;
        self.fast = false;
    }
    fn observe(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let id = w.window_handle().window_id();
        if self.observing.as_ref().is_some_and(|(old, _)| *old == id) {
            return;
        }
        self.pause();
        self.observing = Some((
            id,
            [
                cx.observe_window_activation(w, |s, _, cx| {
                    s.pause();
                    crate::preferences::apply_motion(cx);
                    cx.notify()
                }),
                cx.observe_window_visibility(w, |s, _, _, cx| {
                    s.pause();
                    cx.notify()
                }),
            ],
        ));
    }
    fn static_art(&self, cx: &App) -> bool {
        #[cfg(feature = "ui-replay")]
        if std::env::var_os("YLMCL_REPLAY_STATIC_ART").is_some() {
            return true;
        }
        self.failed || cx.reduce_motion()
    }
    fn active(&self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.static_art(cx) {
            return false;
        }
        let active = w.is_window_active() && w.is_visible();
        #[cfg(all(windows, feature = "ui-replay"))]
        let active = active || cx.try_global::<Preview>().is_some_and(|p| p.0);
        active && (self.detail || (!w.has_active_dialog(cx) && !w.has_active_sheet(cx)))
    }

    // One wake-up, renewed only by a visible render. A parked workspace,
    // closed inspector or invalidated surface never leaves a polling loop.
    fn request(&mut self, cx: &mut Context<Self>) {
        let fast = self.motion.moving() || self.motion.responding();
        if self.timer.is_some() && (!fast || self.fast) {
            return;
        }
        self.fast = fast;
        let delay = match (self.detail, self.icon, fast) {
            (true, _, true) => 21,
            (_, true, true) => 40,
            (_, _, true) => 28,
            (true, _, false) => {
                if self.motion.running {
                    38
                } else {
                    51
                }
            }
            (_, true, false) => {
                if self.motion.running {
                    89
                } else {
                    124
                }
            }
            (_, _, false) => {
                if self.motion.running {
                    46
                } else {
                    76
                }
            }
        };
        let wait = cx.background_executor().timer(Duration::from_millis(delay));
        self.timer = Some(cx.spawn(async move |view, cx| {
            wait.await;
            let _ = view.update(cx, |s, cx| {
                s.timer = None;
                if !s.painted.replace(false) {
                    // A scrolled-off or unmounted view cannot renew its timer.
                    s.pause();
                    return;
                }
                let now = Instant::now();
                if let Some(last) = s.last.replace(now) {
                    s.motion.step(now.duration_since(last).as_secs_f64());
                    cx.notify();
                }
            });
        }));
    }
    fn strike(&mut self, cx: &mut Context<Self>) {
        if self.last.is_some() {
            self.motion.pulse(self.born.elapsed().as_nanos() as u64);
            self.request(cx);
        }
    }
    pub(crate) fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
            self.strike(cx);
        }
    }
    #[cfg(windows)]
    fn prepare(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.loading.is_some()
            || self
                .session
                .as_ref()
                .is_some_and(|s| s.compact == self.icon)
        {
            return;
        }
        let detail = self.detail;
        let icon = self.icon;
        let device = window.concurrent_d3d11_device();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let pool = cx.background_executor().clone();
        let task = cx.background_executor().spawn(async move {
            // Do not load the tiny title atlas just because the server
            // list is still coming in. Navigating away cancels this task.
            if icon {
                pool.timer(Duration::from_millis(180)).await;
            }
            native::Session::load(tx, detail, icon, device)
        });
        self.loading = Some(cx.spawn(async move |view, cx| {
            let prepared = task.await;
            let _ = view.update(cx, move |s, cx| {
                s.loading = None;
                if let Ok(ready) = prepared {
                    let session = Arc::new(ready);
                    let original = Arc::downgrade(&session);
                    s.session = Some(session);
                    cx.spawn(async move |view, cx| {
                        if let Ok(fault) = rx.await
                            && let Some(gpu) = original.upgrade()
                        {
                            let _ = view.update(cx, |s, cx| {
                                if s.session
                                    .as_ref()
                                    .is_some_and(|current| Arc::ptr_eq(&gpu, current))
                                {
                                    s.failed = matches!(fault, native::Fault::Unavailable);
                                    s.session = None;
                                    s.pause();
                                    cx.notify();
                                }
                            });
                        }
                    })
                    .detach();
                } else {
                    s.failed = true;
                }
                cx.notify();
            });
        }));
    }

    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) fn probe(&self, cx: &App) -> serde_json::Value {
        let zoom = self.detail_view.as_ref().and_then(|w| w.upgrade());
        serde_json::json!({
            "running":self.motion.running,
            "scheduled":self.timer.is_some(),"fast":self.fast,"angle":self.motion.angle,
            "lamps":&self.motion.lamps()[..19],"impulse":self.motion.responding(),
            "loading":self.loading.is_some(),"icon":self.icon,
            "small_maps":self.session.as_ref().is_some_and(|s|s.compact),
            "failed":self.failed,"draws":self.session.as_ref().map(|s|s.draws()),
            "detail":zoom.map(|v|v.read(cx).probe(cx)),
        })
    }

    pub(crate) fn badge(view: &Entity<Self>, edge: f32) -> Button {
        let badge = view.clone();
        Button::new("command-core")
            .ghost()
            .p_0()
            .size(px(edge))
            .flex_shrink_0()
            .accessibility_label("放大命令方块")
            .tooltip("放大命令方块 · 灯光响应交互与运行节奏，实际状态见文字")
            .child(div().size_full().child(badge.clone()))
            .on_click(move |_, w, cx| {
                if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
                    return;
                }
                let motion = badge.read(cx).motion.clone();
                let viewer = cx.new(|_| Self {
                    motion,
                    detail: true,
                    ..Self::new()
                });
                badge.update(cx, |s, cx| {
                    s.pause();
                    s.detail_view = Some(viewer.downgrade());
                    cx.notify()
                });
                let from = badge.downgrade();
                let trigger = w.focused(cx);
                w.open_dialog(cx, move |d, w, cx| {
                    let edge = (w.viewport_size().height - px(177.))
                        .min(w.viewport_size().width - px(84.))
                        .clamp(px(214.), px(690.));
                    let label = if viewer.read(cx).static_art(cx) {
                        "静态展示。服务器状态请查看概况文字。"
                    } else {
                        "移动指针改变视角，轻点激活灯簇。运行时节奏更快，状态以文字为准。"
                    };
                    let back = from.clone();
                    let focus = trigger.clone();
                    let close = viewer.clone();
                    d.centered()
                        .w(edge + px(42.))
                        .title("命令方块")
                        .child(
                            div().w_full().flex().justify_center().child(
                                div()
                                    .id("command-core-detail")
                                    .role(Role::Image)
                                    .aria_label("命令方块 · 灯光细节")
                                    .size(edge)
                                    .bg(rgb(0x06080d))
                                    .child(viewer.clone()),
                            ),
                        )
                        .child(crate::ui::note(label, cx).mt_2())
                        .on_close(move |_, w, cx| {
                            let motion = close.read(cx).motion.clone();
                            close.update(cx, |s, _| s.leave());
                            let _ = back.update(cx, |s, cx| {
                                s.detail_view = None;
                                s.motion = motion;
                                cx.notify()
                            });
                            if let Some(f) = focus.clone() {
                                w.defer(cx, move |w, cx| f.focus(w, cx));
                            }
                        })
                });
            })
    }
}

impl Render for Core {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.observe(w, cx);
        let surface = div().size_full();
        let poster = |icon: bool| {
            img(if icon { still_icon() } else { still() })
                .size_full()
                .object_fit(ObjectFit::Contain)
        };
        if self.static_art(cx) {
            self.pause();
            self.loading = None;
            #[cfg(windows)]
            {
                self.session = None;
            }
            return surface.child(poster(self.icon));
        }
        let animate = self.active(w, cx);
        #[cfg(windows)]
        if animate
            && self.icon
            && self
                .small_since
                .is_some_and(|t| t.elapsed() > Duration::from_secs(8))
            && self.session.as_ref().is_some_and(|s| !s.compact)
        {
            // Keep a hot atlas over quick page changes; after a longer
            // stay in a tool, replace it without blanking the current draw.
            self.prepare(w, cx);
        }
        #[cfg(windows)]
        let session = match self.session.clone() {
            Some(s) => s,
            None => {
                self.pause();
                if animate {
                    self.prepare(w, cx);
                }
                return surface.child(poster(self.icon));
            }
        };
        if animate {
            self.last.get_or_insert_with(Instant::now);
            self.request(cx);
        } else {
            self.pause();
        }
        let painted = self.painted.clone();
        #[cfg(windows)]
        let mut pose = Pose {
            size: 0.,
            yaw: self.motion.angle[0].to_radians(),
            pitch: self.motion.angle[1].to_radians(),
            quality: if self.detail {
                3.
            } else if self.icon {
                if session.compact { -1. } else { 0. }
            } else {
                2.
            },
            lamps: self.motion.lamps(),
        };
        let owner = cx.weak_entity();
        surface.child(
            canvas(
                |_, _, _| (),
                move |bounds, (), w, _| {
                    if bounds.size.width <= px(0.)
                        || bounds.size.height <= px(0.)
                        || !bounds.intersects(&w.content_mask().bounds)
                    {
                        return;
                    }
                    painted.set(true);
                    #[cfg(windows)]
                    {
                        let side = bounds.size.width.min(bounds.size.height);
                        pose.size = (f32::from(side) * w.scale_factor())
                            .round()
                            .clamp(1., native::MAX_EDGE as f32);
                        let at = bounds.center() - point(side * 0.5, side * 0.5);
                        let area = Bounds::new(at, size(side, side));
                        w.paint_d3d11_surface(area, Arc::new(native::Frame { session, pose }));
                    }
                    if !animate {
                        return;
                    }
                    let click = owner.clone();
                    w.on_mouse_event::<MouseDownEvent>(move |e, phase, _, cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            let _ = click.update(cx, |s, cx| s.strike(cx));
                        }
                    });
                    w.on_mouse_event::<MouseMoveEvent>(move |e, phase, _, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let delta = e.position - bounds.center();
                        let half = f32::from(bounds.size.width).max(1.) * 0.5;
                        let _ = owner.update(cx, |s, cx| {
                            if s.last.is_some() {
                                s.motion.aim(
                                    f32::from(delta.x) / half,
                                    f32::from(delta.y) / half,
                                    s.detail,
                                );
                                s.request(cx);
                            }
                        });
                    });
                },
            )
            .size_full(),
        )
    }
}
