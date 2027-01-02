//! Two separate decisions: free reusable scratch first, then yield physical
//! residency to Windows once after prolonged inactivity. Never drop the view.
use super::{Desktop, Mode};
use gpui_kit::{App, Context, Subscription, Task, Window};
use std::time::Duration;
use ylmcl_contract::LaunchStage;

#[derive(Default)]
pub(super) struct Idle {
    observers: Option<[Subscription; 2]>,
    timer: Option<Task<()>>,
    playing: bool,
    yielded: bool,
    pub(super) cold: bool,
    pub(super) hidden_scene: bool,
    #[cfg(test)]
    yields: std::cell::Cell<u32>,
}

impl Mode {
    fn idle_delays(self, playing: bool) -> (Duration, Duration) {
        let (cool, standby) = match (playing, self) {
            // A confirmed game window is different from a launcher
            // temporarily losing focus while the JVM is starting up.
            (true, Self::Economy) => (2, 6),
            (true, Self::Balanced) => (4, 12),
            (true, Self::Performance) => (10, 30),
            (false, Self::Economy) => (10, 60),
            (false, Self::Balanced) => (30, 180),
            (false, Self::Performance) => (180, 600),
        };
        (
            Duration::from_secs(cool),
            Duration::from_secs(standby - cool),
        )
    }
}

impl Desktop {
    #[cfg(all(test, feature = "headless-ui"))]
    pub(crate) fn idle_status(&self) -> (bool, u32, bool) {
        let idle = &self.retention.idle;
        (idle.cold, idle.yields.get(), idle.hidden_scene)
    }

    pub(crate) fn observe_idle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.retention.idle.observers = Some([
            cx.observe_window_activation(w, Self::idle_changed),
            cx.observe_window_visibility(w, |s, _, w, cx| s.idle_changed(w, cx)),
        ]);
        self.idle_changed(w, cx);
    }

    /// The launcher may have lost focus long before WindowReady, so the
    /// activation observer alone cannot accelerate an existing idle timer.
    pub(crate) fn game_idle_changed(&self, cx: &mut Context<Self>) {
        let window = self.window;
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |s, cx| s.idle_changed(w, cx));
            });
        });
    }

    fn playing(&self) -> bool {
        self.game_launch.stage() == Some(LaunchStage::WindowReady)
    }

    // A launcher visible on a second monitor still needs its scene. Only
    // discard a hidden game's reproducible backdrop. A visibility change can
    // arrive after the idle timer has already fired, in either direction.
    fn update_hidden_scene(&mut self, w: &mut Window) -> bool {
        let idle = &self.retention.idle;
        let hide = !w.is_visible() && (idle.hidden_scene || (self.playing() && idle.cold));
        let previous = std::mem::replace(&mut self.retention.idle.hidden_scene, hide);
        if previous && !hide {
            // Rebuild the view before reusing any old atlas references.
            w.refresh();
        }
        hide != previous
    }

    fn idle_changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let changed = self.update_hidden_scene(w);
        if w.is_window_active() && w.is_visible() {
            self.cancel_idle();
            if std::mem::take(&mut self.retention.idle.cold) {
                self.manage_resources(false, cx);
            }
            return;
        }
        if changed {
            self.manage_resources(false, cx);
        }
        let playing = self.playing();
        let idle = &mut self.retention.idle;
        if idle.yielded || (idle.timer.is_some() && idle.playing == playing) {
            return;
        }
        idle.playing = playing;
        let (cool, standby) = Mode::selected(cx).idle_delays(playing);
        let executor = cx.background_executor().clone();
        self.retention.idle.timer = Some(cx.spawn_in(w, async move |view, cx| {
            executor.timer(cool).await;
            let ok = cx.update(|w, cx| {
                if w.is_window_active() && w.is_visible() {
                    return false;
                }
                view.update(cx, |s, cx| {
                    s.retention.idle.cold = true;
                    s.update_hidden_scene(w);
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
                    let desktop = owner.read(cx);
                    if desktop.playing() != playing {
                        return false;
                    }
                    if desktop.background_busy(cx) {
                        return true;
                    }
                    owner.update(cx, |s, _| s.retention.idle.yielded = true);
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
                executor
                    .timer(Duration::from_secs(if playing { 10 } else { 60 }))
                    .await;
            }
        }));
    }

    pub(crate) fn cancel_idle(&mut self) {
        self.retention.idle.timer = None;
        self.retention.idle.yielded = false;
        self.retention.idle.hidden_scene = false;
    }

    fn background_busy(&self, cx: &App) -> bool {
        self.starting_install
            || self.deleting.is_some()
            || (self.game_launch.active() && !self.playing())
            || self.intake.pending()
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
            let (cold, delay) = mode.idle_delays(false);
            let (game, after) = mode.idle_delays(true);
            assert!(game > Duration::ZERO && after > Duration::ZERO);
            assert!(game + after < cold + delay);
            assert!(cold > Duration::ZERO && delay > Duration::ZERO);
            assert!(cold + delay > last);
            last = cold + delay;
        }
    }
}
