//! Memory-only retention. This never owns a transfer, an editor, a game
//! process or a durable file. Rebuild on actual demand, never on a timer.
use super::{Desktop, Page, catalog_art, preferences::Preferences};
use gpui_kit::{App, Context, Task};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Economy,
    #[default]
    Balanced,
    Performance,
}

impl Mode {
    pub(crate) const ALL: [Self; 3] = [Self::Economy, Self::Balanced, Self::Performance];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Economy => "节约",
            Self::Balanced => "均衡",
            Self::Performance => "性能",
        }
    }

    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Economy => "离开页面后尽快释放列表和缩略图，返回时按需重建。",
            Self::Balanced => "短暂保留最近看过的列表和缩略图，方便来回切换。",
            Self::Performance => "保留更多缩略图和最近的页面数据，适合频繁切换任务。",
        }
    }

    pub(crate) fn limits(self) -> (usize, usize) {
        let (entries, mib) = match self {
            Self::Economy => (48, 4),
            Self::Balanced => (160, 10),
            Self::Performance => (320, 20),
        };
        (entries, mib * 1024 * 1024)
    }

    fn grace(self) -> Duration {
        Duration::from_secs(match self {
            Self::Economy => 0,
            Self::Balanced => 30,
            Self::Performance => 180,
        })
    }

    pub(crate) fn selected(cx: &App) -> Self {
        cx.try_global::<Preferences>()
            .map(|p| p.resources)
            .unwrap_or_default()
    }
}

#[derive(Default)]
pub(super) struct Retention {
    pressured: bool,
    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) capacity_reads: u64,
    timer: Option<Task<()>>,
    library: Option<Instant>,
    cover_deadline: Option<Instant>,
    cover_budget: Option<(bool, usize)>,
    transfers: Option<Instant>,
    diagnostics: Option<Instant>,
    console: Option<Instant>,
    artwork: Option<Instant>,
    inventory: Option<Instant>,
    backdrop: Option<Instant>,
    backdrop_cold: bool,
}

fn pressure(previous: bool, total: u64, available: u64) -> bool {
    let low = (total / 10).clamp(512, 2048);
    available < if previous { low + low / 2 } else { low }
}

// Don't restart the grace period on unrelated navigation. Re-entering a
// view cancels its eviction, even if the old timer was already queued.
fn expired(
    since: &mut Option<Instant>,
    idle: bool,
    now: Instant,
    grace: Duration,
    next: &mut Option<Duration>,
) -> bool {
    if !idle {
        *since = None;
        return false;
    }
    let age = now.saturating_duration_since(*since.get_or_insert(now));
    if age >= grace {
        *since = None;
        return true;
    }
    let delay = (grace - age).min(Duration::from_secs(10));
    *next = Some(next.map_or(delay, |d| d.min(delay)));
    false
}

impl Desktop {
    pub(super) fn manage_resources(&mut self, parked: bool, cx: &mut Context<Self>) {
        #[cfg(all(windows, feature = "ui-replay"))]
        {
            self.retention.capacity_reads += 1;
        }
        let sample = self
            .service
            .host_memory_capacity()
            .ok()
            .map(|m| (m.total_mb, m.available_mb));
        self.apply_capacity(parked, sample, cx);
    }

    pub(super) fn apply_capacity(
        &mut self,
        parked: bool,
        sample: Option<(u64, u64)>,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let r = &mut self.retention;
        r.timer = None;
        if let Some((total, available)) = sample {
            r.pressured = pressure(r.pressured, total, available);
        }
        let mode = if parked || r.pressured {
            Mode::Economy
        } else {
            Mode::selected(cx)
        };
        let grace = mode.grace();
        #[cfg(windows)]
        gpui_windows::set_file_dialog_reuse(!grace.is_zero());
        let mut next = None;
        let hidden = |page| parked || self.page != page;
        // A full list (including unbounded home search results) owns its
        // visible tiles. Never guess which subset of a scrolling list is in
        // view. Only sweep once after leaving, on the existing retirement timer.
        let home = !hidden(Page::Player);
        let full_list = !hidden(Page::Library)
            || !hidden(Page::Manage)
            || (home && !self.search.read(cx).value().trim().is_empty());
        let limit = if parked || r.pressured {
            0
        } else {
            mode.limits().1
        };
        if full_list {
            r.cover_budget = None;
        }
        // A brief look at the server or another page should not cold-start
        // the library again. Economy, pressure and a parked window skip the wait.
        if expired(
            &mut r.cover_deadline,
            !full_list
                && r.cover_budget != Some((home, limit))
                && self.shelf.as_ref().is_some_and(|s| !s.rows.is_empty()),
            now,
            grace.min(Duration::from_secs(6)),
            &mut next,
        ) && let Some(shelf) = &self.shelf
        {
            shelf.trim_cover_cache(home, limit, cx);
            r.cover_budget = Some((home, limit));
        }
        if expired(
            &mut r.library,
            hidden(Page::Library) && self.library_rows.populated(),
            now,
            grace,
            &mut next,
        ) {
            self.library_rows.release();
        }
        if let Some(t) = &self.transfers
            && expired(
                &mut r.transfers,
                hidden(Page::Transfers) && t.read(cx).cached(),
                now,
                grace,
                &mut next,
            )
        {
            t.update(cx, |t, _| t.release_page());
        }
        if let Some(d) = &self.diagnostics
            && expired(
                &mut r.diagnostics,
                hidden(Page::Diagnostics) && d.read(cx).cached_log(),
                now,
                grace,
                &mut next,
            )
        {
            d.update(cx, |d, _| d.release_log_view());
        }
        if let Some(op) = &self.operator
            && expired(
                &mut r.console,
                hidden(Page::Operator) && op.read(cx).can_release_tail(),
                now,
                grace,
                &mut next,
            )
        {
            op.update(cx, |op, _| op.release_tail());
        }
        if expired(
            &mut r.inventory,
            (parked || !self.page.has_portrait()) && self.portrait.read(cx).inventory_cached(),
            now,
            if self.page == Page::Operator {
                Duration::ZERO
            } else {
                grace
            },
            &mut next,
        ) {
            self.portrait.update(cx, |p, cx| p.release_inventory(cx));
        }
        let scene_visible =
            !parked && matches!(self.page, Page::Player | Page::Manage | Page::Settings);
        if scene_visible {
            r.backdrop_cold = false;
        }
        if expired(
            &mut r.backdrop,
            !scene_visible && !r.backdrop_cold && self.home_scene.read(cx).has_backdrop(),
            now,
            grace,
            &mut next,
        ) {
            r.backdrop_cold = true;
            self.home_scene
                .update(cx, |scene, cx| scene.release_backdrop(cx));
        }
        let inactive =
            parked || !matches!(self.page, Page::Resources | Page::Manage | Page::Operator);
        // A long browsing visit can have no eviction deadlines yet still
        // accumulate unpinned artwork. Reuse the single retirement timer.
        if !inactive && Mode::selected(cx) != Mode::Economy {
            let sample = Duration::from_secs(10);
            next = Some(next.map_or(sample, |delay| delay.min(sample)));
        }
        if let Some(gallery) = catalog_art::existing(cx) {
            let clear = expired(
                &mut r.artwork,
                inactive && gallery.read(cx).resident(),
                now,
                grace,
                &mut next,
            );
            gallery.update(cx, |g, cx| g.budget(mode, inactive, clear || parked, cx));
        }
        if let Some(delay) = next {
            let timer = cx.background_executor().timer(delay);
            r.timer = Some(cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |s, cx| s.manage_resources(false, cx));
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_return_cancels_only_its_own_deadline() {
        let start = Instant::now();
        let mut since = None;
        let mut next = None;
        let grace = Mode::Balanced.grace();
        assert!(!expired(&mut since, true, start, grace, &mut next));
        assert!(!expired(
            &mut since,
            true,
            start + grace / 2,
            grace,
            &mut next
        ));
        assert!(expired(&mut since, true, start + grace, grace, &mut next));
        assert!(!expired(&mut since, true, start, grace, &mut next));
        assert!(!expired(&mut since, false, start + grace, grace, &mut next));
        assert!(since.is_none());
        assert!(expired(
            &mut since,
            true,
            start,
            Mode::Economy.grace(),
            &mut None
        ));
        assert!(!expired(
            &mut since,
            true,
            start,
            Mode::Performance.grace(),
            &mut None
        ));
    }

    #[test]
    fn memory_pressure_has_hysteresis_and_bounded_thresholds() {
        assert!(pressure(false, 4096, 420));
        assert!(!pressure(false, 16384, 1900));
        assert!(pressure(true, 16384, 1900));
        assert!(!pressure(true, 16384, 2500));
        assert!(!pressure(false, 131072, 4096));
        assert!(pressure(false, 32768, 1024));
        assert!(
            Mode::ALL
                .windows(2)
                .all(|m| m[0].limits().1 < m[1].limits().1 && m[0].grace() < m[1].grace())
        );
    }
}
