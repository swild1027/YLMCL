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
    pub(super) fn start_outside(&mut self, window: &Window, cx: &mut Context<Self>) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use std::time::Duration;
        if self.wardrobe
            || !self.visible
            || cx.reduce_motion()
            || !window.is_window_active()
            || self.outside_task.is_some()
        {
            return;
        }
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::Win32(native) = handle.as_raw() else {
            return;
        };
        let hwnd = native.hwnd.get();
        let handle = window.window_handle();
        self.outside_task = Some(cx.spawn(async move |entity, cx| {
            let mut delay = 16;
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
                        match ylmcl_desktop_host::pointer::cursor_if_foreground(hwnd) {
                            Ok(Some((x, y))) => {
                                let pos = point(
                                    px(x as f32 / window.scale_factor()),
                                    px(y as f32 / window.scale_factor()),
                                );
                                if s.outside == Some(pos) {
                                    return Some(120);
                                }
                                s.outside = Some(pos);
                                cx.notify();
                                Some(16)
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
