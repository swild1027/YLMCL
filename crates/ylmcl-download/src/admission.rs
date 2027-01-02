use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::Url;
use tokio::sync::Notify;

use crate::adaptive::{AdaptiveConfig, AdaptiveController, ConcurrencyDecision, WindowMetrics};
use crate::SourceHealth;

pub(crate) struct Admission {
    active: Mutex<Active>,
    released: Notify,
    sampling: AtomicBool,
    rate_waits: AtomicU64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RequestClass {
    Metadata,
    Artifact,
    Recovery,
    Background,
}

impl RequestClass {
    fn blocked(self, health: &SourceHealth, origin: &str, now: Instant) -> Option<Duration> {
        match self {
            Self::Recovery => health.server_wait(origin, now),
            _ => health.remaining_origin(origin, now),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TaskAdmission {
    pub id: u64,
    pub total_limit: usize,
    pub origin_limit: usize,
}

const METADATA_BURST: u8 = 4;

struct Active {
    global_limit: usize,
    origin_limit: usize,
    total: usize,
    by_origin: HashMap<String, usize>,
    by_task: HashMap<u64, TaskActivity>,
    waiting: VecDeque<Waiting>,
    next_ticket: u64,
    last_origin: String,
    last_task: Option<u64>,
    metadata_streak: u8,
    adaptive: Option<AdaptiveConfig>,
    origins: HashMap<String, Origin>,
    decisions: VecDeque<ConcurrencyDecision>,
}

#[derive(Default)]
struct TaskActivity {
    total: usize,
    by_origin: HashMap<String, usize>,
}

#[derive(Default)]
struct Traffic {
    bytes: AtomicU64,
    // Permits with a nonempty response body, not just a request in flight.
    streaming: AtomicU64,
    first_payload: std::sync::OnceLock<Instant>,
}

struct Origin {
    controller: Option<AdaptiveController>,
    metrics: WindowMetrics,
    started: Instant,
    traffic: Arc<Traffic>,
    sampled_bytes: u64,
    rate_waits: u64,
}

impl Active {
    fn origin(&mut self, key: &str) -> &mut Origin {
        self.origins.entry(key.into()).or_insert_with(|| Origin {
            controller: self.adaptive.clone().map(|mut policy| {
                policy.max = policy.max.min(self.origin_limit).min(self.global_limit);
                AdaptiveController::new(policy)
            }),
            metrics: WindowMetrics::default(),
            started: Instant::now(),
            traffic: Arc::default(),
            sampled_bytes: 0,
            rate_waits: 0,
        })
    }

    fn origin_limit(&self, key: &str) -> usize {
        self.origins
            .get(key)
            .and_then(|origin| origin.controller.as_ref())
            .map_or(self.origin_limit, |controller| {
                controller.level().min(self.origin_limit)
            })
    }
}

struct Waiting {
    ticket: u64,
    origin: String,
    task: TaskAdmission,
    class: RequestClass,
}

impl Active {
    fn task_has_room(&self, waiting: &Waiting) -> bool {
        self.by_task.get(&waiting.task.id).is_none_or(|task| {
            task.total < waiting.task.total_limit
                && task.by_origin.get(&waiting.origin).copied().unwrap_or(0)
                    < waiting.task.origin_limit
        })
    }

    fn fits(&self, waiting: &Waiting) -> bool {
        let origin = &waiting.origin;
        self.by_origin.get(origin).copied().unwrap_or(0) < self.origin_limit(origin)
            && self.task_has_room(waiting)
    }

    fn remove_waiter(&mut self, ticket: u64) {
        if let Some(index) = self.waiting.iter().position(|w| w.ticket == ticket) {
            self.waiting.remove(index);
        }
    }

    fn room_for_waiter(&self) -> bool {
        self.total < self.global_limit && self.waiting.iter().any(|waiting| self.fits(waiting))
    }

    fn needs_sampling(&self) -> bool {
        self.adaptive.is_some()
            && (self.total != 0
                || !self.waiting.is_empty()
                || self
                    .origins
                    .values()
                    .any(|origin| origin.metrics != WindowMetrics::default()))
    }

    fn next_ready(&self, health: &SourceHealth, now: Instant) -> Option<u64> {
        if self.total >= self.global_limit {
            return None;
        }
        let preferred = if self.metadata_streak < METADATA_BURST {
            RequestClass::Metadata
        } else {
            RequestClass::Artifact
        };
        // Tickets enter in order and removals preserve it. Once a candidate
        // fits, only a strictly better class/origin/task can displace it.
        let mut best = None;
        for waiting in &self.waiting {
            let rank = (
                matches!(
                    waiting.class,
                    RequestClass::Recovery | RequestClass::Background
                ),
                waiting.class != preferred,
                waiting.origin == self.last_origin,
                Some(waiting.task.id) == self.last_task,
            );
            if best.is_some_and(|(prior, _)| prior <= rank)
                || !self.fits(waiting)
                || waiting
                    .class
                    .blocked(health, &waiting.origin, now)
                    .is_some()
            {
                continue;
            }
            if rank == (false, false, false, false) {
                return Some(waiting.ticket);
            }
            best = Some((rank, waiting.ticket));
        }
        best.map(|(_, ticket)| ticket)
    }
}

impl Admission {
    pub(crate) fn new(global_limit: usize, origin_limit: usize) -> Self {
        Self {
            active: Mutex::new(Active {
                global_limit,
                origin_limit,
                total: 0,
                by_origin: HashMap::new(),
                by_task: HashMap::new(),
                waiting: VecDeque::new(),
                next_ticket: 0,
                last_origin: String::new(),
                last_task: None,
                metadata_streak: 0,
                adaptive: None,
                origins: HashMap::new(),
                decisions: VecDeque::new(),
            }),
            released: Notify::new(),
            sampling: AtomicBool::new(false),
            rate_waits: AtomicU64::new(0),
        }
    }

    pub(crate) fn ceiling(&self) -> usize {
        self.active.lock().unwrap().global_limit
    }

    pub(crate) fn available(&self) -> usize {
        let active = self.active.lock().unwrap();
        active.global_limit.saturating_sub(active.total)
    }

    /// A hint only: queued and redirected requests must still be admitted normally.
    pub(crate) fn prefetch_slots(
        &self,
        origin: &str,
        task: TaskAdmission,
        during_loader: bool,
    ) -> usize {
        let mut active = self.active.lock().unwrap();
        // For an unseen origin this constructs the same initial adaptive
        // controller as a real request, without counting a sample.
        active.origin(origin);
        let used = active.by_origin.get(origin).copied().unwrap_or(0);
        let local = active.by_task.get(&task.id);
        let task_used = local
            .and_then(|t| t.by_origin.get(origin))
            .copied()
            .unwrap_or(0);
        let cap = active.origin_limit(origin);
        let free = cap
            .saturating_sub(used)
            .min(task.origin_limit.saturating_sub(task_used))
            .min(active.global_limit.saturating_sub(active.total))
            .min(
                task.total_limit
                    .saturating_sub(local.map_or(0, |t| t.total)),
            );
        // A single-lane origin cannot overlap two requests. Do not idle its
        // only lane while the loader is still running and nothing is queued.
        if during_loader && cap == 1 && active.waiting.is_empty() {
            free
        } else {
            free.saturating_sub(1)
        }
    }

    pub(crate) fn configure(
        self: &Arc<Self>,
        global_limit: usize,
        origin_limit: usize,
        adaptive: Option<AdaptiveConfig>,
    ) {
        let wake = {
            let mut active = self.active.lock().unwrap();
            if active.global_limit == global_limit
                && active.origin_limit == origin_limit
                && active.adaptive == adaptive
            {
                return;
            }
            active.global_limit = global_limit;
            active.origin_limit = origin_limit;
            active.adaptive = adaptive;
            // Live permits keep their counter across a policy change. Reset
            // its observation window together with the adaptive controller.
            for (key, origin) in std::mem::take(&mut active.origins) {
                if active.by_origin.contains_key(&key) {
                    origin.traffic.bytes.store(0, Ordering::Relaxed);
                    active.origin(&key).traffic = origin.traffic;
                }
            }
            active.decisions.clear();
            self.start_sampling(&active);
            active.room_for_waiter()
        };
        if wake {
            self.released.notify_waiters();
        }
    }

    pub(crate) fn tail_candidates(&self, routes: &[(usize, String)]) -> Vec<(usize, String)> {
        let active = self.active.lock().unwrap();
        if active.total > 2 || !active.waiting.is_empty() {
            return vec![];
        }
        routes
            .iter()
            .filter(|(_, s)| {
                Url::parse(s).is_ok_and(|url| {
                    let key = url.origin().ascii_serialization();
                    active.by_origin.get(&key).copied().unwrap_or(0) < active.origin_limit(&key)
                })
            })
            .cloned()
            .collect()
    }

    /// Approximate work ahead of a newly admitted request at each permitted origin.
    pub(crate) fn queued_waves(&self, sources: &[String]) -> HashMap<String, f64> {
        let active = self.active.lock().unwrap();
        let mut result = HashMap::new();
        for url in sources.iter().filter_map(|s| Url::parse(s).ok()) {
            let origin = url.origin().ascii_serialization();
            result.entry(origin).or_insert_with_key(|key| {
                let limit = active.origin_limit(key).max(1);
                let queued = active.waiting.iter().filter(|w| &w.origin == key).count();
                (active.by_origin.get(key).copied().unwrap_or(0) + queued + 1).saturating_sub(limit)
                    as f64
                    / limit as f64
            });
        }
        result
    }

    pub(crate) fn snapshots(&self, health: &SourceHealth) -> Vec<OriginActivity> {
        let active = self.active.lock().unwrap();
        let mut queued = std::collections::HashMap::new();
        for waiting in &active.waiting {
            *queued.entry(waiting.origin.as_str()).or_insert(0usize) += 1;
        }
        let now = Instant::now();
        active
            .origins
            .iter()
            .map(|(key, origin)| OriginActivity {
                origin: key.clone(),
                request_limit: active.origin_limit(key),
                active_requests: active.by_origin.get(key).copied().unwrap_or(0),
                queued_requests: queued.get(key.as_str()).copied().unwrap_or(0),
                network_bytes: origin.traffic.bytes.load(Ordering::Relaxed),
                retry_after_ms: health
                    .remaining_origin(key, now)
                    .map(|delay| delay.as_millis().min(u64::MAX as u128) as u64),
            })
            .collect()
    }

    pub(crate) fn pressure(&self, url: &str) {
        if let Ok(url) = Url::parse(url) {
            self.active
                .lock()
                .unwrap()
                .origin(&url.origin().ascii_serialization())
                .metrics
                .failures += 1;
        }
    }

    pub(crate) fn cooling(&self, url: &str) {
        let Ok(url) = Url::parse(url) else { return };
        let origin = url.origin().ascii_serialization();
        if self
            .active
            .lock()
            .unwrap()
            .waiting
            .iter()
            .any(|waiting| waiting.origin == origin)
        {
            self.released.notify_waiters();
        }
    }

    pub(crate) fn decisions(&self) -> Vec<ConcurrencyDecision> {
        self.active
            .lock()
            .unwrap()
            .decisions
            .iter()
            .cloned()
            .collect()
    }

    pub(crate) fn rate_limited(&self) {
        self.rate_waits.fetch_add(1, Ordering::Relaxed);
    }

    fn sample(&self, now: Instant) {
        let mut active = self.active.lock().unwrap();
        if active.adaptive.is_none() {
            return;
        }
        let mut decisions = Vec::new();
        let mut demanded = HashMap::<String, usize>::new();
        for request in &active.waiting {
            // Enlarging an origin window wouldn't serve this request if
            // the task's own policy is already saturated.
            if active.task_has_room(request) {
                *demanded.entry(request.origin.clone()).or_default() += 1;
            }
        }
        let rate_waits = self.rate_waits.load(Ordering::Relaxed);
        let Active {
            by_origin, origins, ..
        } = &mut *active;
        for (key, origin) in origins {
            let Some(controller) = origin.controller.as_mut() else {
                continue;
            };
            let elapsed = now.duration_since(origin.started);
            let received = origin.traffic.bytes.load(Ordering::Relaxed);
            let bytes = received.wrapping_sub(origin.sampled_bytes);
            let queued = demanded.get(key).copied().unwrap_or(0);
            let active = by_origin.get(key).copied().unwrap_or(0);
            let streaming = origin.traffic.streaming.load(Ordering::Relaxed) as usize;
            // If most outstanding requests are still waiting for their first
            // bytes, opening more may just grow a queue at the server. Completed
            // short responses still count as evidence of a working origin.
            let waiting_for_site = active >= 8
                && streaming * 4 < active * 3
                && origin.metrics.downloads < active as u64;
            // A cold connection spends part of the first sample on DNS/TLS
            // and the initial response. Do not attribute that delay to the
            // smaller budget when validating the first bulk trial.
            let payload_span = origin.traffic.first_payload.get().map_or(elapsed, |first| {
                now.saturating_duration_since(*first).min(elapsed)
            });
            let early = (elapsed >= Duration::from_millis(400)
                || (origin.sampled_bytes == 0
                    && streaming >= controller.level()
                    && elapsed >= Duration::from_millis(200)))
                && payload_span >= Duration::from_millis(100)
                && controller.window() == Duration::from_secs(1)
                && bytes >= 4 * 1024 * 1024
                && queued >= controller.level() / 2
                && active >= controller.level()
                && !waiting_for_site
                && rate_waits == origin.rate_waits
                && origin.metrics.retries == 0
                && origin.metrics.failures == 0
                && controller.can_sample_early(bytes, payload_span);
            if !early && elapsed < controller.window() {
                continue;
            }
            origin.metrics.bytes = bytes;
            origin.sampled_bytes = received;
            let span = if early { payload_span } else { elapsed };
            origin.metrics.elapsed_nanos = span.as_nanos().min(u64::MAX as u128) as u64;
            origin.metrics.queued_requests = if waiting_for_site { 0 } else { queued };
            origin.metrics.rate_limited = rate_waits != origin.rate_waits;
            origin.rate_waits = rate_waits;
            if let Some(mut decision) = controller.observe(&origin.metrics) {
                decision.origin.clone_from(key);
                decisions.push(decision);
            }
            origin.metrics = WindowMetrics::default();
            origin.started = now;
        }
        let wake = !decisions.is_empty() && active.room_for_waiter();
        for decision in decisions {
            if active.decisions.len() == 64 {
                active.decisions.pop_front();
            }
            active.decisions.push_back(decision);
        }
        drop(active);
        if wake {
            self.released.notify_waiters();
        }
    }

    /// Called while the admission lock is held, including the transition from
    /// idle to work. The exiting sampler checks under the same lock.
    fn start_sampling(self: &Arc<Self>, active: &Active) {
        if !active.needs_sampling() || self.sampling.swap(true, Ordering::AcqRel) {
            return;
        }
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let Some(admission) = weak.upgrade() else {
                    break;
                };
                admission.sample(Instant::now());
                let active = admission.active.lock().unwrap();
                if !active.needs_sampling() {
                    admission.sampling.store(false, Ordering::Release);
                    break;
                }
            }
        });
    }

    pub(crate) async fn acquire(
        self: &Arc<Self>,
        url: &Url,
        health: &SourceHealth,
        task: TaskAdmission,
        class: RequestClass,
    ) -> Result<RequestPermit, Duration> {
        let origin = url.origin().ascii_serialization();
        let mut queued = {
            let mut active = self.active.lock().unwrap();
            let ticket = active.next_ticket;
            active.next_ticket += 1;
            active.waiting.push_back(Waiting {
                ticket,
                origin: origin.clone(),
                task,
                class,
            });
            self.start_sampling(&active);
            Queued {
                admission: self,
                ticket: Some(ticket),
            }
        };
        loop {
            let released = self.released.notified();
            {
                let mut active = self.active.lock().unwrap();
                let now = Instant::now();
                if let Some(delay) = class.blocked(health, &origin, now) {
                    return Err(delay);
                }
                if active.next_ready(health, now) == queued.ticket {
                    let ticket = queued.ticket.take().unwrap();
                    active.remove_waiter(ticket);
                    active.total += 1;
                    let count = active.by_origin.entry(origin.clone()).or_default();
                    *count += 1;
                    let first = *count == 1;
                    let activity = active.by_task.entry(task.id).or_default();
                    activity.total += 1;
                    *activity.by_origin.entry(origin.clone()).or_default() += 1;
                    let origin_state = active.origin(&origin);
                    if first && origin_state.metrics == WindowMetrics::default() {
                        origin_state.started = now;
                    }
                    origin_state.metrics.attempts += 1;
                    let traffic = Arc::clone(&origin_state.traffic);
                    active.last_origin.clone_from(&origin);
                    active.last_task = Some(task.id);
                    active.metadata_streak = match class {
                        RequestClass::Metadata => active.metadata_streak.saturating_add(1),
                        RequestClass::Artifact
                        | RequestClass::Recovery
                        | RequestClass::Background => 0,
                    };
                    let admit_another = active.room_for_waiter();
                    drop(active);
                    if admit_another {
                        self.released.notify_waiters();
                    }
                    return Ok(RequestPermit {
                        admission: Arc::clone(self),
                        origin,
                        task: task.id,
                        traffic,
                        has_payload: AtomicBool::new(false),
                    });
                }
            }
            released.await;
        }
    }
}

struct Queued<'a> {
    admission: &'a Admission,
    ticket: Option<u64>,
}

impl Drop for Queued<'_> {
    fn drop(&mut self) {
        if let Some(ticket) = self.ticket {
            let mut active = self.admission.active.lock().unwrap();
            active.remove_waiter(ticket);
            if active.room_for_waiter() {
                self.admission.released.notify_waiters();
            }
        }
    }
}

pub(crate) struct RequestPermit {
    has_payload: AtomicBool,
    admission: Arc<Admission>,
    origin: String,
    task: u64,
    traffic: Arc<Traffic>,
}

impl RequestPermit {
    pub(crate) fn received(&self, bytes: u64) {
        if bytes > 0
            && !self.has_payload.load(Ordering::Relaxed)
            && !self.has_payload.swap(true, Ordering::Relaxed)
        {
            self.traffic.first_payload.get_or_init(Instant::now);
            self.traffic.streaming.fetch_add(1, Ordering::Relaxed);
        }
        self.traffic.bytes.fetch_add(bytes, Ordering::Relaxed);
    }
}

impl Drop for RequestPermit {
    fn drop(&mut self) {
        let wake = {
            let mut active = self.admission.active.lock().unwrap();
            if *self.has_payload.get_mut() {
                self.traffic.streaming.fetch_sub(1, Ordering::Relaxed);
            }
            active.total -= 1;
            active
                .origins
                .get_mut(&self.origin)
                .expect("permitted origin")
                .metrics
                .downloads += 1;
            let count = active.by_origin.get_mut(&self.origin).unwrap();
            *count -= 1;
            if *count == 0 {
                active.by_origin.remove(&self.origin);
            }
            let task = active.by_task.get_mut(&self.task).unwrap();
            task.total -= 1;
            if task.total == 0 {
                active.by_task.remove(&self.task);
            } else {
                let count = task.by_origin.get_mut(&self.origin).unwrap();
                *count -= 1;
                if *count == 0 {
                    task.by_origin.remove(&self.origin);
                }
            }
            active.room_for_waiter()
        };
        if wake {
            self.admission.released.notify_waiters();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Poll;

    #[test]
    fn queue_order_matches_full_ranking_with_cooling_and_cancellation() {
        let health = SourceHealth::new(Default::default());
        let now = Instant::now();
        health.defer(
            &Url::parse("https://cold.test/path").unwrap(),
            now,
            Duration::from_secs(1),
        );
        let admission = Admission::new(4, 1);
        let mut active = admission.active.lock().unwrap();
        let origins = [
            "https://cold.test",
            "https://a.test",
            "https://b.test",
            "https://busy.test",
        ];
        active.by_origin.insert(origins[3].into(), 1);
        for ticket in 0..48 {
            active.waiting.push_back(Waiting {
                ticket,
                origin: origins[ticket as usize % 4].into(),
                task: task((ticket / 4) % 3),
                class: if ticket % 5 < 2 {
                    RequestClass::Metadata
                } else {
                    RequestClass::Artifact
                },
            });
        }
        for ticket in (0..48).map(|i| i * 13 % 48) {
            for streak in [0, METADATA_BURST] {
                active.metadata_streak = streak;
                let class = if streak == 0 {
                    RequestClass::Metadata
                } else {
                    RequestClass::Artifact
                };
                for last in origins {
                    active.last_origin = last.into();
                    for task in 0..3 {
                        active.last_task = Some(task);
                        let reference = active
                            .waiting
                            .iter()
                            .filter(|w| {
                                active.fits(w)
                                    && health
                                        .remaining(&Url::parse(&w.origin).unwrap(), now)
                                        .is_none()
                            })
                            .min_by_key(|w| {
                                (
                                    w.class != class,
                                    w.origin == last,
                                    w.task.id == task,
                                    w.ticket,
                                )
                            })
                            .map(|w| w.ticket);
                        assert_eq!(active.next_ready(&health, now), reference);
                    }
                }
            }
            active.remove_waiter(ticket);
        }
        assert!(active.waiting.is_empty());
    }

    #[tokio::test]
    #[ignore = "release microbenchmark without network traffic"]
    async fn admission_burst_cost() {
        let health = SourceHealth::new(Default::default());
        let url = Url::parse(&format!("https://assets.test/{}", "a".repeat(256))).unwrap();
        for n in [1, 16, 64] {
            let admission = Arc::new(Admission::new(1, 1));
            let mut times = Vec::new();
            for _ in 0..5 {
                let start = Instant::now();
                for _ in 0..(8192 / n) {
                    let first = admission
                        .acquire(&url, &health, task(0), RequestClass::Artifact)
                        .await
                        .unwrap();
                    let mut queue = Vec::with_capacity(n);
                    for _ in 0..n {
                        let mut next = Box::pin(admission.acquire(
                            &url,
                            &health,
                            task(1),
                            RequestClass::Artifact,
                        ));
                        assert!(futures_util::poll!(&mut next).is_pending());
                        queue.push(next);
                    }
                    drop(first);
                    for next in queue {
                        drop(next.await.unwrap());
                    }
                }
                times.push(start.elapsed().as_micros());
            }
            eprintln!("depth {n} elapsed_us {times:?}");
        }
    }
    fn task(id: u64) -> TaskAdmission {
        TaskAdmission {
            id,
            total_limit: usize::MAX,
            origin_limit: usize::MAX,
        }
    }

    #[tokio::test]
    async fn task_caps_combine_with_runtime_caps_without_leaking_slots() {
        let admission = Arc::new(Admission::new(4, 3));
        let health = SourceHealth::new(Default::default());
        let urls = ["https://a.test/", "https://b.test/", "https://c.test/"]
            .map(|s| Url::parse(s).unwrap());
        let [a, b, c] = &urls;
        let scoped = TaskAdmission {
            id: 41,
            total_limit: 2,
            origin_limit: 1,
        };
        let other = task(42);
        let one = admission
            .acquire(a, &health, scoped, RequestClass::Artifact)
            .await
            .unwrap();
        let mut same = Box::pin(admission.acquire(a, &health, scoped, RequestClass::Artifact));
        assert!(futures_util::poll!(&mut same).is_pending());
        let two = admission
            .acquire(b, &health, scoped, RequestClass::Metadata)
            .await
            .unwrap();
        let mut across = Box::pin(admission.acquire(c, &health, scoped, RequestClass::Artifact));
        assert!(futures_util::poll!(&mut across).is_pending());
        let other_one = admission
            .acquire(a, &health, other, RequestClass::Artifact)
            .await
            .unwrap();
        let other_two = admission
            .acquire(a, &health, other, RequestClass::Artifact)
            .await
            .unwrap();
        let mut blocked_shared =
            Box::pin(admission.acquire(a, &health, task(43), RequestClass::Artifact));
        assert!(futures_util::poll!(&mut blocked_shared).is_pending());
        drop(two);
        assert!(
            futures_util::poll!(&mut blocked_shared).is_pending(),
            "the runtime-origin cap survives a free global slot"
        );
        assert!(futures_util::poll!(&mut same).is_pending());
        let three = across.await.unwrap();
        drop(same); // a cancelled waiter must not tie up task/origin capacity
        drop((one, three, other_one, other_two));
        drop(blocked_shared.await.unwrap());
        assert_eq!(admission.available(), 4);
        assert!(admission.active.lock().unwrap().by_task.is_empty());
    }

    #[tokio::test]
    async fn two_tasks_share_a_busy_origin_in_ticket_order_after_rotation() {
        let admission = Arc::new(Admission::new(1, 1));
        let health = SourceHealth::new(Default::default());
        let url = Url::parse("https://a.test/").unwrap();
        let held = admission
            .acquire(&url, &health, task(1), RequestClass::Artifact)
            .await
            .unwrap();
        let enqueue =
            |id| Box::pin(admission.acquire(&url, &health, task(id), RequestClass::Artifact));
        let (mut a1, mut a2, mut b1, mut b2) = (enqueue(1), enqueue(1), enqueue(2), enqueue(2));
        for waiter in [&mut a1, &mut a2, &mut b1, &mut b2] {
            assert!(futures_util::poll!(waiter).is_pending());
        }
        drop(held);
        assert!(futures_util::poll!(&mut a1).is_pending());
        drop(b1.await.unwrap());
        assert!(futures_util::poll!(&mut b2).is_pending());
        drop(a1.await.unwrap());
        assert!(futures_util::poll!(&mut a2).is_pending());
        drop(b2.await.unwrap());
        drop(a2.await.unwrap());
        assert_eq!(admission.available(), 1);
    }

    #[tokio::test]
    async fn origin_pressure_does_not_reduce_another_origin_or_global_budget() {
        let admission = Arc::new(Admission::new(8, 4));
        admission.configure(
            8,
            4,
            Some(AdaptiveConfig {
                initial: 4,
                min: 1,
                max: 4,
                window: Duration::from_millis(200),
            }),
        );
        let health = SourceHealth::new(Default::default());
        let bad = Url::parse("https://bad.test/").unwrap();
        let good = Url::parse("https://good.test/").unwrap();
        let held = admission
            .acquire(&bad, &health, task(1), RequestClass::Artifact)
            .await
            .unwrap();
        let other = admission
            .acquire(&good, &health, task(2), RequestClass::Artifact)
            .await
            .unwrap();
        for _ in 0..3 {
            admission.pressure(bad.as_str());
        }
        admission.sample(Instant::now() + Duration::from_secs(1));
        {
            let active = admission.active.lock().unwrap();
            assert_eq!(active.origin_limit(&bad.origin().ascii_serialization()), 2);
            assert_eq!(active.origin_limit(&good.origin().ascii_serialization()), 4);
            assert_eq!(active.global_limit, 8);
        }
        assert_eq!(
            admission.prefetch_slots(&bad.origin().ascii_serialization(), task(1), true),
            0
        );
        assert_eq!(
            admission.prefetch_slots(&good.origin().ascii_serialization(), task(2), true),
            2
        );
        drop((held, other));
        assert_eq!(
            admission.prefetch_slots(&bad.origin().ascii_serialization(), task(1), true),
            1
        );
    }

    #[tokio::test]
    async fn metadata_has_priority_but_cannot_starve_an_artifact() {
        let admission = Arc::new(Admission::new(1, 1));
        let health = SourceHealth::new(Default::default());
        let url = Url::parse("https://example.test/").unwrap();
        let held = admission
            .acquire(&url, &health, task(0), RequestClass::Artifact)
            .await
            .unwrap();
        let mut artifact =
            Box::pin(admission.acquire(&url, &health, task(1), RequestClass::Artifact));
        assert!(futures_util::poll!(&mut artifact).is_pending());
        let mut metadata: [_; 5] = std::array::from_fn(|i| {
            Box::pin(admission.acquire(&url, &health, task((i + 2) as u64), RequestClass::Metadata))
        });
        for request in &mut metadata {
            assert!(futures_util::poll!(request).is_pending());
        }
        drop(held);
        for request in &mut metadata[..4] {
            assert!(futures_util::poll!(&mut artifact).is_pending());
            let Poll::Ready(Ok(permit)) = futures_util::poll!(request) else {
                panic!("ready metadata must precede the regular request");
            };
            drop(permit);
        }
        assert!(futures_util::poll!(&mut metadata[4]).is_pending());
        let Poll::Ready(Ok(permit)) = futures_util::poll!(&mut artifact) else {
            panic!("an artifact must run after a bounded metadata burst");
        };
        drop(permit);
        assert!(matches!(
            futures_util::poll!(&mut metadata[4]),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(admission.available(), 1);
    }

    #[tokio::test]
    async fn accelerate_only_real_parallel_bodies_and_keep_the_site_limit() {
        for (responses, limited, expected) in [(8, false, 16), (16, true, 16), (16, false, 32)] {
            let admission = Arc::new(Admission::new(128, 128));
            admission.configure(128, 128, Some(AdaptiveConfig::guarded()));
            admission.sampling.store(true, Ordering::Relaxed);
            let health = SourceHealth::new(Default::default());
            let url = Url::parse("https://fixture.test/a").unwrap();
            let mut in_flight = Vec::new();
            for _ in 0..16 {
                in_flight.push(
                    admission
                        .acquire(&url, &health, task(1), RequestClass::Artifact)
                        .await
                        .unwrap(),
                );
            }
            let mut pending = Vec::new();
            for _ in 0..16 {
                let mut wait =
                    Box::pin(admission.acquire(&url, &health, task(1), RequestClass::Artifact));
                assert!(futures_util::poll!(&mut wait).is_pending());
                pending.push(wait);
            }
            for request in in_flight.iter().take(responses) {
                request.received(0);
                request.received(512 * 1024);
                request.received(512 * 1024);
            }
            if limited {
                admission.rate_limited();
            }
            let now = Instant::now();
            admission.sample(now + Duration::from_millis(250));
            assert_eq!(admission.snapshots(&health)[0].request_limit, expected);
            if responses == 8 {
                admission.sample(now + Duration::from_millis(1200));
                assert_eq!(admission.snapshots(&health)[0].request_limit, 16);
            }
            admission.configure(32, 32, None);
            drop(pending);
            drop(in_flight);
            assert_eq!(admission.available(), 32);
            let state = admission.active.lock().unwrap();
            assert_eq!(
                state
                    .origins
                    .values()
                    .next()
                    .unwrap()
                    .traffic
                    .streaming
                    .load(Ordering::Relaxed),
                0
            );
        }
    }

    #[tokio::test]
    async fn an_inflight_response_counts_against_the_new_sampling_window() {
        let admission = Arc::new(Admission::new(4, 2));
        let health = SourceHealth::new(Default::default());
        let url = Url::parse("https://fixture.test/asset").unwrap();
        let first = admission
            .acquire(&url, &health, task(1), RequestClass::Artifact)
            .await
            .unwrap();
        first.received(100);
        assert_eq!(admission.snapshots(&health)[0].network_bytes, 100);
        admission.configure(3, 2, None);
        let second = admission
            .acquire(&url, &health, task(2), RequestClass::Metadata)
            .await
            .unwrap();
        first.received(7);
        second.received(11);
        drop((first, second));
        let activity = &admission.snapshots(&health)[0];
        assert_eq!((activity.active_requests, activity.network_bytes), (0, 18));
    }

    #[tokio::test]
    async fn task_bound_waiting_does_not_prompt_a_shared_origin_ramp() {
        let admission = Arc::new(Admission::new(8, 4));
        admission.configure(
            8,
            4,
            Some(AdaptiveConfig {
                initial: 1,
                min: 1,
                max: 4,
                window: Duration::from_millis(200),
            }),
        );
        admission.sampling.store(true, Ordering::Relaxed);
        let health = SourceHealth::new(Default::default());
        let origin = Url::parse("https://fixture.test/").unwrap();
        let bounded = TaskAdmission {
            id: 1,
            total_limit: 1,
            origin_limit: 1,
        };
        let held = admission
            .acquire(&origin, &health, bounded, RequestClass::Artifact)
            .await
            .unwrap();
        let mut bounded_waiter =
            Box::pin(admission.acquire(&origin, &health, bounded, RequestClass::Artifact));
        assert!(futures_util::poll!(&mut bounded_waiter).is_pending());
        let now = Instant::now();
        held.received(100_000);
        admission.sample(now + Duration::from_millis(300));
        assert!(admission.decisions().is_empty());
        let mut other_waiter =
            Box::pin(admission.acquire(&origin, &health, task(2), RequestClass::Artifact));
        assert!(futures_util::poll!(&mut other_waiter).is_pending());
        held.received(100_000);
        admission.sample(now + Duration::from_millis(600));
        assert_eq!(
            admission.snapshots(&health)[0].request_limit,
            2,
            "real shared pressure can still ramp"
        );
        drop(other_waiter.await.unwrap());
    }

    #[tokio::test]
    async fn a_shared_rate_wait_is_seen_by_every_origin() {
        let admission = Arc::new(Admission::new(8, 4));
        admission.configure(
            8,
            4,
            Some(AdaptiveConfig {
                initial: 1,
                min: 1,
                max: 4,
                window: Duration::from_millis(200),
            }),
        );
        admission.sampling.store(true, Ordering::Relaxed);
        let health = SourceHealth::new(Default::default());
        let a = Url::parse("https://a.test/").unwrap();
        let b = Url::parse("https://b.test/").unwrap();
        let held_a = admission
            .acquire(&a, &health, task(1), RequestClass::Artifact)
            .await
            .unwrap();
        let held_b = admission
            .acquire(&b, &health, task(2), RequestClass::Artifact)
            .await
            .unwrap();
        let mut wait_a = Box::pin(admission.acquire(&a, &health, task(1), RequestClass::Artifact));
        let mut wait_b = Box::pin(admission.acquire(&b, &health, task(2), RequestClass::Artifact));
        assert!(futures_util::poll!(&mut wait_a).is_pending());
        assert!(futures_util::poll!(&mut wait_b).is_pending());
        let now = Instant::now();
        for permit in [&held_a, &held_b] {
            permit.received(100_000);
        }
        admission.sample(now + Duration::from_millis(300));
        assert!(admission
            .snapshots(&health)
            .iter()
            .all(|s| s.request_limit == 2));
        admission.rate_limited();
        for permit in [&held_a, &held_b] {
            permit.received(100_000);
        }
        admission.sample(now + Duration::from_millis(600));
        assert!(admission
            .snapshots(&health)
            .iter()
            .all(|s| s.request_limit == 1));
        drop((wait_a, wait_b, held_a, held_b));
        assert_eq!(admission.available(), 8);
    }
    #[tokio::test]
    async fn the_controller_uses_the_real_ceiling_and_pressure_reduces_it_immediately() {
        let admission = Arc::new(Admission::new(2, 32));
        admission.configure(2, 32, Some(AdaptiveConfig::guarded()));
        admission.sampling.store(true, Ordering::Relaxed);
        let health = SourceHealth::new(Default::default());
        let url = Url::parse("https://limited.test/").unwrap();
        let first = admission
            .acquire(&url, &health, task(0), RequestClass::Artifact)
            .await
            .unwrap();
        let second = admission
            .acquire(&url, &health, task(0), RequestClass::Artifact)
            .await
            .unwrap();
        let mut queued =
            Box::pin(admission.acquire(&url, &health, task(0), RequestClass::Artifact));
        assert!(futures_util::poll!(&mut queued).is_pending());
        let now = Instant::now();
        first.received(100_000);
        admission.sample(now + Duration::from_secs(2));
        assert!(
            admission.decisions().is_empty(),
            "a trial cannot exceed the physical budget"
        );
        assert_eq!(admission.snapshots(&health)[0].request_limit, 2);
        for _ in 0..3 {
            admission.pressure(url.as_str());
        }
        admission.sample(now + Duration::from_secs(4));
        assert_eq!(admission.snapshots(&health)[0].request_limit, 1);
        drop((queued, first, second));
        assert_eq!(admission.available(), 2);
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OriginActivity {
    pub origin: String,
    pub request_limit: usize,
    pub active_requests: usize,
    pub queued_requests: usize,
    pub network_bytes: u64,
    pub retry_after_ms: Option<u64>,
}
