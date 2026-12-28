//! Two separate decisions: free reusable scratch first, then yield physical
//! residency to Windows once after prolonged inactivity. Never drop the view.
use super::{Desktop, Mode};
use gpui_kit::{App, Context, Subscription, Task, Window};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Idle {
    observers: Option<[Subscription; 2]>,
    timer: Option<Task<()>>,
    pub(super) cold: bool,
    #[cfg(test)]
    yields: std::cell::Cell<u32>,
}

impl Mode {
    fn idle_delays(self) -> (Duration, Duration) {
        let (cool, standby) = match self {
            Self::Economy => (10, 60),
            Self::Balanced => (30, 180),
            Self::Performance => (180, 600),
        };
        (
            Duration::from_secs(cool),
            Duration::from_secs(standby - cool),
        )
    }
}

impl Desktop {
    #[cfg(all(test, feature = "headless-ui"))]
    pub(crate) fn idle_status(&self) -> (bool, u32) {
        (self.retention.idle.cold, self.retention.idle.yields.get())
    }

    pub(crate) fn observe_idle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.retention.idle.observers = Some([
            cx.observe_window_activation(w, Self::idle_changed),
            cx.observe_window_visibility(w, |s, _, w, cx| s.idle_changed(w, cx)),
        ]);
        self.idle_changed(w, cx);
    }

    fn idle_changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if w.is_window_active() && w.is_visible() {
            self.cancel_idle();
            if std::mem::take(&mut self.retention.idle.cold) {
                self.manage_resources(false, cx);
            }
            return;
        }
        if self.retention.idle.timer.is_some() {
            return;
        }

        let (cool, standby) = Mode::selected(cx).idle_delays();
        let executor = cx.background_executor().clone();
        self.retention.idle.timer = Some(cx.spawn_in(w, async move |view, cx| {
            executor.timer(cool).await;
            let ok = cx.update(|w, cx| {
                if w.is_window_active() && w.is_visible() {
                    return false;
                }
                view.update(cx, |s, cx| {
                    s.retention.idle.cold = true;
                    s.manage_resources(false, cx);
                    w.retire_idle_resources(cx);
                })
                .is_ok()
            });
            if !matches!(ok, Ok(true)) {
                return;
            }
            executor.timer(standby).await;
            loop {
                let defer = cx.update(|w, cx| {
                    if (w.is_window_active() && w.is_visible()) || !in_background() {
                        return false;
                    }
                    let Some(owner) = view.upgrade() else {
                        return false;
                    };
                    if owner.read(cx).background_busy(cx) {
                        return true;
                    }
                    // A real release already ran on the previous deadline.
                    // Never repeat this operation within one idle interval.
                    #[cfg(not(test))]
                    yield_resident_pages();
                    #[cfg(test)]
                    {
                        let count = &owner.read(cx).retention.idle.yields;
                        count.set(count.get() + 1);
                    }
                    false
                });
                if !matches!(defer, Ok(true)) {
                    break;
                }
                executor.timer(Duration::from_secs(60)).await;
            }
        }));
    }

    pub(crate) fn cancel_idle(&mut self) {
        self.retention.idle.timer = None;
    }

    fn background_busy(&self, cx: &App) -> bool {
        self.starting_install
            || self.game_launch.active()
            || self.music.read(cx).busy_for_idle()
            || self.service.background_work_is_running()
    }
}

fn in_background() -> bool {
    use windows::Win32::{
        System::Threading::GetCurrentProcessId,
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    };
    let mut pid = 0;
    // The native foreground can change before the activation observer runs.
    unsafe {
        let hwnd = GetForegroundWindow();
        hwnd.0.is_null()
            || (GetWindowThreadProcessId(hwnd, Some(&mut pid)) != 0 && pid != GetCurrentProcessId())
    }
}

#[cfg(not(test))]
fn yield_resident_pages() {
    use windows::Win32::System::{ProcessStatus::K32EmptyWorkingSet, Threading::GetCurrentProcess};
    // Best effort, current process only. No hard limit, no changes to the
    // user's paging settings, no handles to the game or the server.
    if unsafe { !K32EmptyWorkingSet(GetCurrentProcess()).as_bool() } {
        ylmcl_storage::diagnostic!("无法交还闲置驻留页：{}", std::io::Error::last_os_error());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_precedes_residency_and_respects_preferences() {
        let mut last = Duration::ZERO;
        for mode in Mode::ALL {
            let (cold, delay) = mode.idle_delays();
            assert!(cold > Duration::ZERO && delay > Duration::ZERO);
            assert!(cold + delay > last);
            last = cold + delay;
        }
    }
}
