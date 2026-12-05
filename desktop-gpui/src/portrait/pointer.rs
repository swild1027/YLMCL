use super::Portrait;
use gpui_kit::*;

impl Portrait {
    pub fn bind_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::preferences::apply_motion(cx);
        self.activation = Some(cx.observe_window_activation(window, |s, window, cx| {
            s.stop_outside();
            if window.is_window_active() {
                crate::preferences::apply_motion(cx);
                if !window.is_window_hovered() {
                    s.start_outside(window, cx)
                }
            }
            cx.notify()
        }));
    }
    pub(super) fn stop_outside(&mut self) {
        self.outside = None;
        self.outside_task = None;
    }
    #[cfg(not(windows))]
    pub(super) fn start_outside(&mut self, _: &Window, _: &mut Context<Self>) {}
    #[cfg(windows)]
    pub(super) fn foreground_position(window: &Window) -> Result<Option<Point<Pixels>>, String> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
        let RawWindowHandle::Win32(native) = handle.as_raw() else {
            return Ok(None);
        };
        ylmcl_desktop_host::pointer::cursor_if_foreground(native.hwnd.get()).map(|p| {
            p.map(|(x, y)| {
                point(
                    px(x as f32 / window.scale_factor()),
                    px(y as f32 / window.scale_factor()),
                )
            })
        })
    }
    #[cfg(windows)]
    pub(super) fn start_outside(&mut self, window: &Window, cx: &mut Context<Self>) {
        use std::time::Duration;
        if self.wardrobe
            || !self.visible
            || cx.reduce_motion()
            || !window.is_window_active()
            || self.outside_task.is_some()
        {
            return;
        }
        let handle = window.window_handle();
        self.outside_task = Some(cx.spawn(async move |entity, cx| {
            let mut delay = 6;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                let result = handle.update(cx, |_, window, cx| {
                    entity.update(cx, |s, cx| {
                        if !s.visible
                            || s.wardrobe
                            || cx.reduce_motion()
                            || !window.is_window_active()
                        {
                            return None;
                        }
                        match Self::foreground_position(window) {
                            Ok(Some(pos)) => {
                                if s.outside == Some(pos) {
                                    return Some(12);
                                }
                                s.outside = Some(pos);
                                cx.notify();
                                Some(6)
                            }
                            Ok(None) => None,
                            Err(_) => Some(150), // Transient foreground/coordinate transition.
                        }
                    })
                });
                match result {
                    Ok(Ok(Some(next))) => delay = next,
                    _ => break,
                }
            }
            let _ = entity.update(cx, |s, cx| {
                s.stop_outside();
                cx.notify()
            });
        }));
    }
}
