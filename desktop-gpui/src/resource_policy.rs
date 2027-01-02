//! Memory-only retention. This never owns a transfer, an editor, a game
//! process or a durable file. Rebuild on actual demand, never on a timer.
use super::{Desktop, Page, catalog_art, preferences::Preferences};
use gpui_kit::{App, Context, Task};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[cfg(windows)]
mod idle;

// Shared between local and online thumbnails. A permit covers allocation
// through resize, including blocking jobs whose requesting view was dropped.
pub(crate) static DECODERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
pub(crate) static LARGE_IMAGE: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
    #[cfg(windows)]
    idle: idle::Idle,
    pressured: bool,
    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) capacity_reads: u64,
    timer: Option<Task<()>>,
    pages: WorkingSet<4>,
    cover_deadline: Option<Instant>,
    cover_budget: Option<(bool, usize)>,
    artwork: Option<Instant>,
    inventory: Option<Instant>,
    native_scene: Option<Instant>,
    backdrop: Option<Instant>,
    backdrop_cold: bool,
}

// An admission limit for rebuildable data, not a process memory limit.
// Each slot reports only its owned, disposable bytes. Visible views and
// irreplaceable state never enter the queue. Rank by last use, then cost.
struct WorkingSet<const N: usize> {
    cold_since: [Option<Instant>; N],
}
impl<const N: usize> Default for WorkingSet<N> {
    fn default() -> Self {
        Self {
            cold_since: [None; N],
        }
    }
}

impl<const N: usize> WorkingSet<N> {
    fn plan(
        &mut self,
        costs: [Option<usize>; N],
        now: Instant,
        grace: Duration,
        budget: usize,
        next: &mut Option<Duration>,
    ) -> ([bool; N], usize) {
        let mut drop = [false; N];
        let mut left = budget;
        for (since, cost) in self.cold_since.iter_mut().zip(costs) {
            if cost.is_some() {
                since.get_or_insert(now);
            } else {
                *since = None;
            }
        }
        let mut order: [usize; N] = std::array::from_fn(|i| i);
        order.sort_unstable_by_key(|&i| (std::cmp::Reverse(self.cold_since[i]), costs[i], i));
        for i in order {
            let Some(cost) = costs[i] else { continue };
            if cost > left || expired(&mut self.cold_since[i], true, now, grace, next) {
                drop[i] = true;
                self.cold_since[i] = None;
            } else {
                left -= cost;
            }
        }
        (drop, left)
    }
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
        #[cfg(windows)]
        let cold = r.idle.cold;
        #[cfg(not(windows))]
        let cold = false;
        let mode = if parked || r.pressured || cold {
            Mode::Economy
        } else {
            Mode::selected(cx)
        };
        let grace = mode.grace();
        #[cfg(windows)]
        gpui_windows::set_file_dialog_reuse(!grace.is_zero());
        let mut next = None;
        let hidden = |page| parked || self.page != page;
        // One budget for cold pages and unpinned thumbnails. Page estimates
        // are lower bounds, so leave at least half for viewport churn.
        let (entries, bytes) = mode.limits();
        let costs = [
            (hidden(Page::Library) && self.library_rows.populated())
                .then(|| self.library_rows.cached_bytes()),
            self.transfers
                .as_ref()
                .filter(|t| hidden(Page::Transfers) && t.read(cx).cached())
                .map(|t| t.read(cx).cached_bytes()),
            self.diagnostics
                .as_ref()
                .filter(|d| hidden(Page::Diagnostics) && d.read(cx).cached_log())
                .map(|d| d.read(cx).cached_bytes()),
            self.operator
                .as_ref()
                .filter(|op| hidden(Page::Operator) && op.read(cx).can_release_tail())
                .map(|op| op.read(cx).cached_bytes()),
        ];
        let ([rows, tasks, logs, console], spare) =
            r.pages.plan(costs, now, grace, bytes / 2, &mut next);
        if rows {
            self.library_rows.release();
        }
        if tasks && let Some(t) = &self.transfers {
            t.update(cx, |t, _| t.release_page());
        }
        if logs && let Some(d) = &self.diagnostics {
            d.update(cx, |d, _| d.release_log_view());
        }
        if console && let Some(op) = &self.operator {
            op.update(cx, |op, _| op.release_tail());
        }
        let inactive =
            parked || !matches!(self.page, Page::Resources | Page::Manage | Page::Operator);
        let artwork = bytes / 2 + spare;
        // Let the active collection borrow capacity from idle collections.
        let local = if parked || r.pressured || cold {
            0
        } else if !inactive {
            artwork / 4
        } else if catalog_art::existing(cx).is_some_and(|g| g.read(cx).resident()) {
            artwork * 3 / 4
        } else {
            artwork
        };
        let show_covers = !parked
            && matches!(
                self.page,
                Page::Player | Page::Library | Page::Manage | Page::Java | Page::Diagnostics
            );
        crate::player::covers::budget(cx, (entries, local), !show_covers);
        // A full list (including unbounded home search results) owns its
        // visible tiles. Never guess which subset of a scrolling list is in
        // view. Only sweep once after leaving, on the existing retirement timer.
        let home = !hidden(Page::Player);
        let full_list = !hidden(Page::Library)
            || !hidden(Page::Manage)
            || (home && !self.search.read(cx).value().trim().is_empty());
        let limit = local;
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
        // Stop animation and input immediately. Reuse existing maps only
        // across a fast return, without copying or keeping a live controller.
        if expired(
            &mut r.native_scene,
            hidden(Page::Operator)
                && self
                    .operator
                    .as_ref()
                    .is_some_and(|op| op.read(cx).scene_resident(cx)),
            now,
            grace.min(Duration::from_millis(1250)),
            &mut next,
        ) && let Some(op) = &self.operator
        {
            op.update(cx, |op, cx| op.release_scene(cx));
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
        #[cfg(windows)]
        let scene_visible = scene_visible && !r.idle.hidden_scene;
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
        // A long browsing visit can have no eviction deadlines yet still
        // accumulate unpinned artwork. Reuse the single retirement timer.
        if !inactive && !cold && Mode::selected(cx) != Mode::Economy {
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
            let gallery_bytes = if r.pressured && inactive {
                0
            } else {
                artwork - local
            };
            gallery.update(cx, |g, cx| {
                g.budget((entries, gallery_bytes), inactive, clear || parked, cx)
            });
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
    fn admission_uses_recency_and_skips_oversized_entries_without_starving_small_ones() {
        let mut pool = WorkingSet::default();
        let t = Instant::now();
        let grace = Duration::from_secs(30);
        let run = |pool: &mut WorkingSet<4>, costs, age, bytes| {
            pool.plan(costs, t + Duration::from_secs(age), grace, bytes, &mut None)
        };
        assert_eq!(run(&mut pool, [Some(7), None, None, None], 0, 10).1, 3);
        let (evict, left) = run(&mut pool, [Some(7), Some(8), Some(2), Some(11)], 3, 10);
        assert_eq!(evict, [true, false, false, true]);
        assert_eq!(left, 0);
        // The last entry is now visible. Navigation cannot renew slot 1.
        assert_eq!(
            run(&mut pool, [None, Some(8), None, None], 33, 10),
            ([false, true, false, false], 10)
        );
    }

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
