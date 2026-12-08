//! Query session ordering, demand and request identity; no GPUI widgets or provider protocol code.
use crate::catalog_selection::ProviderSet;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::task::AbortHandle;
use ylmcl_app::catalog_provider::{CatalogProvider, canonical_work};
use ylmcl_contract::{PageInfo, PageRequest, ResourceProject, ResourceQueryResult};

const CATALOG_BYTES: usize = 12 * 1024 * 1024;
const CATALOG_ROWS: usize = 16_384;
const MAX_BATCH: u32 = 24;
const LOW_WATER: usize = 8;
const FUSION_WAIT: Duration = Duration::from_millis(65);
const RRF_K: f64 = 24.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Viewport {
    pub(crate) first: usize,
    pub(crate) end: usize,
    pub(crate) top: f32,
    pub(crate) height: f32,
    pub(crate) remaining: f32,
}

#[derive(Default)]
struct Motion {
    last: Option<(Viewport, Instant)>,
    velocity: f32,
}

impl Motion {
    fn update(&mut self, next: Viewport, now: Instant) {
        if let Some((last, previous)) = self.last {
            let dt = now.saturating_duration_since(previous).as_secs_f32();
            let delta = next.top - last.top;
            if next.height != last.height || delta < 0. {
                self.velocity = 0.;
            } else if delta > 0. {
                let sample = (delta / dt.max(1. / 240.)).min(7_000.);
                let old = self.decayed(now);
                self.velocity = 0.55 * old + 0.45 * sample;
            } else {
                self.velocity = self.decayed(now);
            }
        }
        self.last = Some((next, now));
    }

    fn decayed(&self, now: Instant) -> f32 {
        self.last.map_or(0., |(_, time)| {
            self.velocity * (-now.saturating_duration_since(time).as_secs_f32() / 0.32).exp()
        })
    }

    fn buffering(&self, latency: f32, now: Instant) -> Option<(f32, f32)> {
        let (viewport, _) = self.last?;
        let h = viewport.height;
        let lead = (self.decayed(now) * (latency + 0.12)).clamp(h, h * 3.);
        (viewport.remaining <= lead).then_some((lead, viewport.remaining))
    }
}

struct Flight {
    ticket: Ticket,
    started: Instant,
    abort: AbortHandle,
}

#[derive(Clone, Copy)]
pub(crate) struct Ticket {
    pub(crate) lane: usize,
    pub(crate) generation: u64,
    pub(crate) offset: u32,
    limit: u32,
}

#[derive(Default)]
pub(crate) struct Lane {
    pub(crate) page: Option<PageInfo>,
    pub(crate) issue: Option<(u32, String)>,
    pub(crate) empty: Option<String>,
    pub(crate) limited: bool,
    rows: Vec<Arc<ResourceProject>>,
    head: usize,
    credit: i32,
    seen: HashSet<String>,
    pending: Option<Flight>,
    // A small rolling high percentile avoids a single fast response shrinking the runway.
    latency: [f32; 8],
    samples: usize,
    empty_pages: u8,
}

impl Lane {
    fn buffered(&self) -> usize {
        self.rows.len() - self.head
    }
    pub(crate) fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub(crate) fn next(&self) -> Option<u32> {
        if self.limited {
            return None;
        }
        match self.page {
            None => Some(0),
            Some(page) if page.has_more => page.offset.checked_add(page.limit),
            Some(_) => None,
        }
    }

    fn latency(&self) -> f32 {
        let mut sample = self.latency;
        let count = self.samples.min(sample.len());
        if count == 0 {
            return 0.6;
        }
        sample[..count].sort_unstable_by(f32::total_cmp);
        let p90 = sample[(count * 9).div_ceil(10) - 1];
        // The first page may be cached; don't let it alone replace the
        // startup estimate for a cold continuation (plus fusion jitter).
        if count < 3 { p90.max(0.4) } else { p90 }
    }

    fn record_latency(&mut self, elapsed: Duration) {
        self.latency[self.samples % self.latency.len()] = elapsed.as_secs_f32().clamp(0.08, 2.5);
        self.samples += 1;
    }
}

pub(crate) struct Feed {
    pub(crate) lanes: Vec<Lane>,
    providers: &'static [CatalogProvider],
    selected: ProviderSet,
    relevance: bool,
    cancelled: bool,
    generation: u64,
    order: Vec<(usize, usize)>,
    works: HashMap<&'static str, Vec<Arc<ResourceProject>>>,
    published_works: HashSet<&'static str>,
    rank_timer: bool,
    accepted: usize,
    motion: Motion,
    bytes: usize,
    pub(crate) limited: bool,
    #[cfg(all(windows, feature = "ui-replay"))]
    samples: Vec<serde_json::Value>,
    #[cfg(all(windows, feature = "ui-replay"))]
    pages_started: u64,
}

impl Default for Feed {
    fn default() -> Self {
        Self::new(CatalogProvider::for_category(
            ylmcl_contract::AcquisitionCategory::Mod,
            false,
        ))
    }
}

impl Feed {
    pub(crate) fn new(providers: &'static [CatalogProvider]) -> Self {
        Self {
            lanes: providers.iter().map(|_| Lane::default()).collect(),
            providers,
            selected: ProviderSet::of(providers.iter().copied()),
            relevance: false,
            cancelled: false,
            generation: 0,
            order: Vec::new(),
            works: HashMap::new(),
            published_works: HashSet::new(),
            rank_timer: false,
            accepted: 0,
            motion: Motion::default(),
            bytes: 0,
            limited: false,
            #[cfg(all(windows, feature = "ui-replay"))]
            samples: Vec::new(),
            #[cfg(all(windows, feature = "ui-replay"))]
            pages_started: 0,
        }
    }

    pub(crate) fn providers(&self) -> &'static [CatalogProvider] {
        self.providers
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn len(&self) -> usize {
        self.order.len()
    }

    pub(crate) fn selected(&self, i: usize) -> bool {
        self.selected.contains(self.providers[i])
    }

    pub(crate) fn selected_count(&self) -> usize {
        (0..self.lanes.len()).filter(|&i| self.selected(i)).count()
    }

    pub(crate) fn loading(&self) -> bool {
        self.lanes
            .iter()
            .any(|lane| lane.pending() || lane.buffered() != 0)
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.cancelled
    }

    pub(crate) fn row(&self, index: usize) -> Option<(usize, &Arc<ResourceProject>)> {
        let &(lane, index) = self.order.get(index)?;
        Some((lane, &self.lanes[lane].rows[index]))
    }

    pub(crate) fn editions(&self, row: &ResourceProject) -> &[Arc<ResourceProject>] {
        canonical_work(row)
            .and_then(|key| self.works.get(key))
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn observe(&mut self, generation: u64, viewport: Viewport) -> bool {
        if generation != self.generation {
            return false;
        }
        self.motion.update(viewport, Instant::now());
        #[cfg(all(windows, feature = "ui-replay"))]
        if self.samples.len() < 500 {
            self.samples.push(serde_json::json!({
                "first":viewport.first, "end":viewport.end, "top":viewport.top, "remaining":viewport.remaining,
                "rows":self.order.len(), "loading":self.lanes.iter().map(Lane::pending).collect::<Vec<_>>(),
            }));
        }
        true
    }

    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) fn replay_samples(&self) -> &[serde_json::Value] {
        &self.samples
    }

    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) fn replay_pages_started(&self) -> u64 {
        self.pages_started
    }

    pub(crate) fn demand(&self, i: usize) -> Option<u32> {
        let lane = &self.lanes[i];
        if self.cancelled
            || !self.selected(i)
            || self.limited
            || lane.pending()
            || lane.issue.is_some()
            || lane.buffered() > LOW_WATER
        {
            return None;
        }
        let offset = lane.next()?;
        if offset != 0 {
            self.motion.buffering(lane.latency(), Instant::now())?;
        }
        Some(offset)
    }

    pub(crate) fn page_request(
        &self,
        i: usize,
        offset: u32,
        base: u32,
        row: f32,
    ) -> Option<PageRequest> {
        let lane = &self.lanes[i];
        if self.cancelled
            || !self.selected(i)
            || self.limited
            || lane.pending()
            || lane.buffered() > LOW_WATER
            || lane.next()? != offset
        {
            return None;
        }
        let mut limit = base;
        if offset != 0 {
            if let Some((lead, remaining)) = self.motion.buffering(lane.latency(), Instant::now()) {
                limit = limit.max(((lead - remaining + row) / row).ceil() as u32);
            }
        }
        self.providers[i].request_page(offset, limit.min(MAX_BATCH))
    }

    pub(crate) fn start(&mut self, i: usize, page: PageRequest, abort: AbortHandle) -> Ticket {
        #[cfg(all(windows, feature = "ui-replay"))]
        {
            self.pages_started += 1;
        }
        let ticket = Ticket {
            lane: i,
            generation: self.generation,
            offset: page.offset,
            limit: page.limit,
        };
        let lane = &mut self.lanes[i];
        if lane.issue.take().is_some() {
            lane.empty_pages = 0;
        }
        lane.pending = Some(Flight {
            ticket,
            started: Instant::now(),
            abort,
        });
        ticket
    }

    pub(crate) fn receive(
        &mut self,
        ticket: Ticket,
        result: Result<ResourceQueryResult, String>,
    ) -> bool {
        let i = ticket.lane;
        let lane = &mut self.lanes[i];
        if self.generation != ticket.generation
            || !lane
                .pending
                .as_ref()
                .is_some_and(|flight| flight.ticket.offset == ticket.offset)
        {
            return false;
        }
        let flight = lane.pending.take().expect("validated in-flight request");
        let response = match result {
            Ok(page)
                if page.page.offset == ticket.offset
                    && (1..=ticket.limit).contains(&page.page.limit)
                    && page.items.len() <= page.page.limit as usize
                    && page
                        .items
                        .iter()
                        .all(|row| row.source_id == self.providers[i].id())
                    && page.page.offset.checked_add(page.page.limit).is_some() =>
            {
                page
            }
            Ok(_) => {
                lane.issue = Some((ticket.offset, "资源来源返回了无效的分页结果。".into()));
                self.publish_ready();
                return true;
            }
            Err(error) => {
                lane.issue = Some((ticket.offset, error));
                self.publish_ready();
                return true;
            }
        };
        let old = lane.rows.len();
        for row in response.items {
            if lane.seen.contains(&row.project_id) {
                continue;
            }
            let bytes = row_bytes(&row);
            if self.accepted >= CATALOG_ROWS || bytes > CATALOG_BYTES.saturating_sub(self.bytes) {
                self.limited = true;
                break;
            }
            self.bytes += bytes;
            self.accepted += 1;
            lane.seen.insert(row.project_id.clone());
            let row = Arc::new(row);
            if let Some(work) = canonical_work(&row) {
                self.works.entry(work).or_default().push(row.clone());
            }
            lane.rows.push(row);
        }
        lane.record_latency(flight.started.elapsed());
        lane.empty = response.empty_reason;
        lane.page = Some(response.page);
        lane.limited = self.providers[i].page_ceiling_reached(response.page);
        if lane.rows.len() == old && response.page.has_more {
            lane.empty_pages = lane.empty_pages.saturating_add(1);
            if lane.empty_pages >= 2 && !lane.limited {
                lane.issue = Some((
                    response.page.offset + response.page.limit,
                    "连续两个分页没有新结果，已暂停自动读取。".into(),
                ));
            }
        } else {
            lane.empty_pages = 0;
        }
        self.publish_ready();
        true
    }

    fn publish_ready(&mut self) {
        if self.selected_count() <= 1 || !self.lanes.iter().any(Lane::pending) || self.limited {
            self.publish();
        }
    }

    /// Arm at most one timer per uncommitted wave. It does not wait for
    /// the slowest provider, and belongs to this query generation only.
    pub(crate) fn take_rank_timer(&mut self) -> Option<(u64, Duration)> {
        if self.rank_timer || !self.lanes.iter().any(|lane| lane.buffered() != 0) {
            return None;
        }
        self.rank_timer = true;
        Some((self.generation, FUSION_WAIT))
    }

    pub(crate) fn flush_rank(&mut self, generation: u64) -> bool {
        if generation != self.generation {
            return false;
        }
        self.rank_timer = false;
        self.publish();
        true
    }

    fn weight(&self, lane: usize) -> i32 {
        use ylmcl_app::catalog_provider::AcquisitionCapability;
        match self.providers[lane].acquisition() {
            AcquisitionCapability::VisitProject => 3,
            _ => 4,
        }
    }

    fn push(&mut self, lane: usize, row: usize, multi: bool) {
        if multi
            && let Some(key) = canonical_work(&self.lanes[lane].rows[row])
            && !self.published_works.insert(key)
        {
            return;
        }
        self.order.push((lane, row));
    }

    fn publish(&mut self) {
        let multi = self.selected_count() > 1;
        let ready = self.lanes.iter().filter(|l| l.buffered() > 0).count();
        if self.relevance && multi && ready > 1 {
            // RRF only sees the current bounded pockets. A known work gets at
            // most one contribution per provider; single hits keep native ranks.
            let mut corroboration = HashMap::<&str, f64>::new();
            let mut ranked = Vec::new();
            for (i, lane) in self.lanes.iter().enumerate() {
                let mut seen = HashSet::new();
                for (index, row) in lane.rows.iter().enumerate().skip(lane.head) {
                    let score = f64::from(self.weight(i)) / (RRF_K + (index + 1) as f64);
                    let work = canonical_work(row);
                    if let Some(key) = work
                        && seen.insert(key)
                    {
                        *corroboration.entry(key).or_default() += score;
                    }
                    ranked.push((i, index, work, score));
                }
            }
            ranked.sort_unstable_by(|a, b| {
                let score = |item: &(usize, usize, Option<&str>, f64)| {
                    item.2.map_or(item.3, |key| corroboration[key])
                };
                score(b)
                    .total_cmp(&score(a))
                    .then_with(|| b.3.total_cmp(&a.3))
                    .then_with(|| (a.0, a.1).cmp(&(b.0, b.1)))
            });
            for (i, row, _, _) in ranked {
                self.push(i, row, multi);
            }
            for lane in &mut self.lanes {
                lane.head = lane.rows.len();
            }
        } else if ready > 0 {
            // Smooth weighted round robin for browse and degraded waves.
            // Empty/slow providers accrue no credit and never hold the list.
            loop {
                let mut best: Option<usize> = None;
                let mut total = 0;
                for i in 0..self.lanes.len() {
                    if self.lanes[i].buffered() == 0 {
                        continue;
                    }
                    let weight = self.weight(i);
                    total += weight;
                    self.lanes[i].credit += weight;
                    if best.is_none_or(|j| self.lanes[i].credit > self.lanes[j].credit) {
                        best = Some(i);
                    }
                }
                let Some(i) = best else { break };
                let lane = &mut self.lanes[i];
                lane.credit -= total;
                let row = lane.head;
                lane.head += 1;
                self.push(i, row, multi);
            }
        }
    }

    pub(crate) fn cancel(&mut self) {
        self.suspend();
        self.cancelled = true;
        self.publish();
    }

    pub(crate) fn suspend(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.park_viewport();
        self.rank_timer = false;
        for lane in &mut self.lanes {
            if let Some(flight) = lane.pending.take() {
                flight.abort.abort();
            }
        }
    }

    /// Drop speculative demand without discarding an admitted page. Returning
    /// to the same retained visit must not repeat a request already made.
    pub(crate) fn park_viewport(&mut self) {
        self.motion = Motion::default();
    }

    pub(crate) fn reset(&mut self, selected: ProviderSet, relevance: bool) {
        self.suspend();
        self.selected = selected;
        self.relevance = relevance;
        self.cancelled = false;
        self.lanes = self.providers.iter().map(|_| Lane::default()).collect();
        self.order = Vec::new();
        self.works = HashMap::new();
        self.published_works.clear();
        self.accepted = 0;
        self.bytes = 0;
        self.limited = false;
        #[cfg(all(windows, feature = "ui-replay"))]
        {
            self.samples.clear();
            self.pages_started = 0;
        }
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.suspend();
    }
}

fn row_bytes(row: &ResourceProject) -> usize {
    let strings = [&row.source_id, &row.project_id, &row.title]
        .into_iter()
        .map(String::capacity)
        .sum::<usize>();
    let optional = [
        &row.localized_title,
        &row.icon_url,
        &row.project_url,
        &row.mcmod_url,
        &row.updated_at,
        &row.summary,
    ]
    .into_iter()
    .filter_map(Option::as_ref)
    .map(String::capacity)
    .sum::<usize>();
    let arrays = [&row.game_versions, &row.loaders, &row.categories]
        .into_iter()
        .map(|v| v.capacity() * size_of::<String>() + v.iter().map(String::capacity).sum::<usize>())
        .sum::<usize>();
    // Include the second project id in the exact dedup index and allow for allocation overhead.
    strings + optional + arrays + row.project_id.len() + size_of::<ResourceProject>() + 192
}

#[cfg(test)]
mod tests {
    use super::{CATALOG_BYTES, Feed, Motion, ProviderSet, Ticket, Viewport};
    use std::time::{Duration, Instant};
    use ylmcl_app::catalog_provider::CatalogProvider as Provider;
    use ylmcl_contract::AcquisitionCategory;
    use ylmcl_contract::{PageInfo, ResourceProject, ResourceQueryResult};

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    fn item(i: usize, id: &str) -> ResourceProject {
        let sources = Provider::for_category(AcquisitionCategory::Modpack, false);
        serde_json::from_value(serde_json::json!({
            "source_id": sources[i].id(), "project_id": id, "title": id
        }))
        .unwrap()
    }

    fn receive(feed: &mut Feed, ticket: Ticket, ids: &[&str], has_more: bool) -> bool {
        let result = ResourceQueryResult {
            category: AcquisitionCategory::Mod,
            page: PageInfo {
                offset: ticket.offset,
                limit: ticket.limit,
                total: None,
                has_more,
            },
            items: ids.iter().map(|id| item(ticket.lane, id)).collect(),
            empty_reason: None,
        };
        feed.receive(ticket, Ok(result))
    }

    fn begin(feed: &mut Feed, rt: &tokio::runtime::Runtime, i: usize, offset: u32) -> Ticket {
        let page = feed
            .page_request(i, offset, 10, 95.)
            .expect("eligible page");
        feed.start(
            i,
            page,
            rt.spawn(std::future::pending::<()>()).abort_handle(),
        )
    }

    #[test]
    fn sources_do_not_block_each_other_and_append_without_reordering() {
        let rt = runtime();
        let mut feed = Feed::default();
        let slow = begin(&mut feed, &rt, 1, 0);
        let first = begin(&mut feed, &rt, 0, 0);
        let generation = feed.generation();
        assert!(feed.page_request(0, 0, 10, 95.).is_none());
        assert!(receive(&mut feed, first, &["a", "b"], true));
        assert_eq!(
            feed.take_rank_timer(),
            Some((generation, super::FUSION_WAIT))
        );
        assert!(feed.take_rank_timer().is_none());
        assert!(feed.flush_rank(generation));
        let second = begin(&mut feed, &rt, 0, 10);
        assert!(receive(&mut feed, second, &["b", "c"], false));
        assert!(feed.flush_rank(generation));
        assert!(feed.lanes[1].pending());
        assert!(receive(&mut feed, slow, &["a"], false));
        let keys: Vec<_> = (0..feed.len())
            .map(|i| {
                let (lane, row) = feed.row(i).unwrap();
                (lane, row.project_id.as_str())
            })
            .collect();
        assert_eq!(keys, [(0, "a"), (0, "b"), (0, "c"), (1, "a")]);
    }

    #[test]
    fn a_new_query_ignores_an_old_result_even_with_the_same_offset() {
        let rt = runtime();
        let mut feed = Feed::default();
        let obsolete = begin(&mut feed, &rt, 0, 0);
        feed.reset(ProviderSet::of([Provider::Modrinth]), true);
        let current = begin(&mut feed, &rt, 0, 0);
        assert!(!receive(&mut feed, obsolete, &["previous"], false));
        assert!(feed.lanes[0].pending());
        assert!(receive(&mut feed, current, &["current"], false));
        assert_eq!(feed.row(0).unwrap().1.project_id, "current");
    }

    #[test]
    fn parking_preserves_admitted_work_but_clears_speculative_demand() {
        let rt = runtime();
        let mut feed = Feed::default();
        feed.reset(ProviderSet::of([Provider::Modrinth]), false);
        let first = begin(&mut feed, &rt, 0, 0);
        assert!(receive(&mut feed, first, &["a"], true));
        let viewport = Viewport {
            first: 0,
            end: 1,
            top: 0.,
            height: 480.,
            remaining: 0.,
        };
        assert!(feed.observe(first.generation, viewport));
        assert_eq!(feed.demand(0), Some(10));
        let admitted = begin(&mut feed, &rt, 0, 10);
        feed.park_viewport();
        assert_eq!(feed.generation(), first.generation);
        assert!(receive(&mut feed, admitted, &["b"], true));
        assert_eq!(feed.demand(0), None);
        assert_eq!(feed.row(0).unwrap().1.project_id, "a");
        assert_eq!(feed.row(1).unwrap().1.project_id, "b");
        assert!(feed.observe(first.generation, viewport));
        assert_eq!(feed.demand(0), Some(admitted.offset + admitted.limit));
    }

    #[test]
    fn duplicate_only_pages_pause_instead_of_looping_or_claiming_exhaustion() {
        let rt = runtime();
        let mut feed = Feed::default();
        feed.reset(ProviderSet::of([Provider::Modrinth]), true);
        for (page, ids) in [(0, &["a"][..]), (10, &["a"][..]), (20, &[][..])] {
            let ticket = begin(&mut feed, &rt, 0, page);
            assert!(receive(&mut feed, ticket, ids, true));
        }
        assert_eq!(feed.len(), 1);
        assert_eq!(feed.lanes[0].issue.as_ref().unwrap().0, 30);
        assert_eq!(feed.demand(0), None);
        let retry = begin(&mut feed, &rt, 0, 30);
        assert!(receive(&mut feed, retry, &["b"], false));
        assert_eq!(feed.row(1).unwrap().1.project_id, "b");
    }

    #[test]
    fn fast_scroll_preloads_sooner_at_144_hz_and_reversal_drops_the_speculation() {
        let start = Instant::now();
        let mut motion = Motion::default();
        let view = Viewport {
            first: 0,
            end: 6,
            top: 0.,
            height: 600.,
            remaining: 1100.,
        };
        motion.update(view, start);
        assert!(motion.buffering(0.8, start).is_none());
        for n in 1..=4 {
            motion.update(
                Viewport {
                    top: 20. * n as f32,
                    ..view
                },
                start + Duration::from_millis(7 * n),
            );
        }
        let fast = start + Duration::from_millis(28);
        assert!(motion.buffering(0.8, fast).is_some());
        assert!(
            motion
                .buffering(0.8, fast + Duration::from_secs(2))
                .is_none()
        );
        motion.update(
            Viewport { top: 60., ..view },
            fast + Duration::from_millis(7),
        );
        assert!(
            motion
                .buffering(0.8, fast + Duration::from_millis(7))
                .is_none()
        );
    }

    #[test]
    fn source_window_and_local_budget_are_not_reported_as_no_results() {
        let rt = runtime();
        let mut feed = Feed::default();
        feed.lanes[1].page = Some(PageInfo {
            offset: 9980,
            limit: 15,
            total: Some(20_000),
            has_more: true,
        });
        let page = feed.page_request(1, 9995, 20, 95.).unwrap();
        assert_eq!(page.limit, 5);
        let ticket = feed.start(
            1,
            page,
            rt.spawn(std::future::pending::<()>()).abort_handle(),
        );
        assert!(receive(&mut feed, ticket, &["last"], true));
        assert!(feed.lanes[1].limited);
        assert!(feed.lanes[1].next().is_none());
        feed.bytes = CATALOG_BYTES;
        let ticket = begin(&mut feed, &rt, 0, 0);
        assert!(receive(&mut feed, ticket, &["does-not-fit"], true));
        assert!(feed.limited);
        assert_eq!(feed.row(0).unwrap().1.project_id, "last");
    }
    #[test]
    fn cross_source_duplicate_resolves_to_one_row_with_independent_editions() {
        let rt = runtime();
        let mut feed = Feed::new(Provider::for_category(AcquisitionCategory::Modpack, false));
        feed.reset(
            ProviderSet::of([Provider::CurseForge, Provider::Gtnh]),
            true,
        );
        let cf = begin(&mut feed, &rt, 1, 0);
        let official_lane = feed
            .providers()
            .iter()
            .position(|p| *p == Provider::Gtnh)
            .unwrap();
        let ticket = begin(&mut feed, &rt, official_lane, 0);
        assert!(receive(&mut feed, cf, &["first-from-cf", "252507"], false));
        assert_eq!(feed.len(), 0); // first response is held only until the deadline
        assert!(receive(&mut feed, ticket, &["gt-new-horizons"], false));
        assert_eq!(feed.len(), 2);
        let (_, row) = feed.row(0).unwrap();
        assert_eq!(row.source_id, "gtnh");
        assert_eq!(feed.row(1).unwrap().1.project_id, "first-from-cf");
        assert_eq!(
            feed.editions(row)
                .iter()
                .map(|r| r.source_id.as_str())
                .collect::<Vec<_>>(),
            ["curseforge-v1", "gtnh"]
        );
    }

    #[test]
    fn subset_backpressure_and_cancellation_preserve_independent_cursors() {
        let rt = runtime();
        let mut feed = Feed::new(Provider::for_category(AcquisitionCategory::Modpack, false));
        feed.reset(ProviderSet::of([Provider::Ftb, Provider::Technic]), true);
        assert_eq!(feed.selected_count(), 2);
        assert_eq!(feed.demand(0), None);
        let ftb = begin(&mut feed, &rt, 2, 0);
        let technic = begin(&mut feed, &rt, 3, 0);
        assert_eq!((ftb.limit, technic.limit), (8, 20));
        assert!(receive(
            &mut feed,
            technic,
            &["1", "2", "3", "4", "5", "6", "7", "8", "9"],
            true
        ));
        assert_eq!(feed.lanes[3].next(), Some(20));
        assert!(feed.page_request(3, 20, 10, 95.).is_none());
        assert_eq!(feed.demand(3), None);
        feed.cancel();
        assert!(feed.cancelled());
        assert!(feed.page_request(3, 20, 10, 95.).is_none());
        assert!(!receive(&mut feed, ftb, &["stale"], false));
        assert!(!feed.flush_rank(ftb.generation));
        assert_eq!(feed.len(), 9);
    }

    #[test]
    fn native_order_and_same_name_isolation() {
        let rt = runtime();
        let mut feed = Feed::default();
        feed.reset(ProviderSet::of([Provider::CurseForge]), true);
        let cf = begin(&mut feed, &rt, 1, 0);
        assert!(receive(&mut feed, cf, &["z", "a", "z", "m"], false));
        let ids = |feed: &Feed| {
            (0..feed.len())
                .map(|i| feed.row(i).unwrap().1.project_id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&feed), ["z", "a", "m"]);
        feed.reset(
            ProviderSet::of([Provider::Modrinth, Provider::CurseForge]),
            false,
        );
        let a = begin(&mut feed, &rt, 0, 0);
        let b = begin(&mut feed, &rt, 1, 0);
        assert!(receive(&mut feed, b, &["shared-name", "b2"], false));
        assert!(receive(&mut feed, a, &["shared-name", "a2"], false));
        assert_eq!(ids(&feed), ["shared-name", "shared-name", "a2", "b2"]);
    }
}
