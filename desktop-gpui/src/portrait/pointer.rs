use super::Portrait;
use gpui_kit::*;

impl Portrait {
    pub fn bind_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_outside();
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
        self.outside_epoch = self.outside_epoch.wrapping_add(1);
        self.outside = None;
        self.outside_task = None;
    }
    #[cfg(not(windows))]
    pub(super) fn start_outside(&mut self, _: &Window, _: &mut Context<Self>) {}
    #[cfg(windows)]
    fn owned_hwnd(window: &Window) -> Result<Option<isize>, String> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
        Ok(match handle.as_raw() {
            RawWindowHandle::Win32(native) => Some(native.hwnd.get()),
            _ => None,
        })
    }
    #[cfg(windows)]
    pub(super) fn foreground_position(window: &Window) -> Result<Option<Point<Pixels>>, String> {
        // The foreground DXGI probe posts client messages and never moves
        // the user's cursor. Only the replay build can use that test input.
        #[cfg(feature = "ui-replay")]
        {
            static MESSAGE_PROBE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if *MESSAGE_PROBE
                .get_or_init(|| std::env::var("YLMCL_PORTRAIT_MESSAGE_PROBE").as_deref() == Ok("1"))
            {
                return Ok(None);
            }
        }
        let Some(hwnd) = Self::owned_hwnd(window)? else {
            return Ok(None);
        };
        ylmcl_desktop_host::pointer::cursor_if_foreground(hwnd).map(|p| {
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
            || !self.focus.is_rendered(window)
            || cx.reduce_motion()
            || !window.is_window_active()
            || self.outside_task.is_some()
        {
            return;
        }
        let Ok(Some(hwnd)) = Self::owned_hwnd(window) else {
            return;
        };
        let handle = window.window_handle();
        let epoch = self.outside_epoch;
        let executor = cx.background_executor().clone();
        let timer = executor.clone();
        let (movement, mut updates) = tokio::sync::watch::channel(());
        let sampling = executor.spawn(async move {
            let mut previous = None;
            let mut delay = 6;
            let mut stationary = 0_u8;
            loop {
                timer.timer(Duration::from_millis(delay)).await;
                match ylmcl_desktop_host::pointer::pointer_activity(hwnd) {
                    Ok(Some(sample)) if previous == Some(sample) => {
                        stationary = stationary.saturating_add(1);
                        // Only the out-of-window foreground portrait sampler.
                        // Active movement remains display paced.
                        delay = if stationary >= 80 { 32 } else { 12 };
                    }
                    Ok(Some(sample)) => {
                        stationary = 0;
                        previous = Some(sample);
                        if movement.send(()).is_err() {
                            break;
                        }
                        delay = 6;
                    }
                    Ok(None) => break,
                    Err(_) => delay = 150,
                }
            }
        });
        self.outside_task = Some(cx.spawn(async move |entity, cx| {
            // Dropping the view task also stops sampling. A watch channel keeps
            // the most recent change; never queue one UI job per worker tick.
            let _sampling = sampling;
            while updates.changed().await.is_ok() {
                let result = handle.update(cx, |_, window, cx| {
                    entity.update(cx, |s, cx| {
                        if s.outside_epoch != epoch
                            || !s.visible
                            || !s.focus.is_rendered(window)
                            || s.wardrobe
                            || cx.reduce_motion()
                            || !window.is_window_active()
                            || window.is_window_hovered()
                        {
                            return false;
                        }
                        if let Ok(Some(point)) = Self::foreground_position(window)
                            && s.outside != Some(point)
                        {
                            s.outside = Some(point);
                            cx.notify();
                        }
                        true
                    })
                });
                if !matches!(result, Ok(Ok(true))) {
                    break;
                }
            }
            let _ = entity.update(cx, |s, cx| {
                if s.outside_epoch == epoch {
                    let had_pointer = s.outside.is_some();
                    s.stop_outside();
                    if had_pointer {
                        cx.notify();
                    }
                }
            });
        }));
    }
}
