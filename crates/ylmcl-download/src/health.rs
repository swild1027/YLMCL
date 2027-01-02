//! Per-host failure memory, cooldown, and evidence-based source ranking.
//!
//! The cooldown shape follows Modrinth's FetchFence: failures are counted
//! inside a rolling window, four failures put the host into a cooldown, and
//! every new trip doubles the previous cooldown. A manual retry can test a
//! locally inferred outage once. Server deadlines remain authoritative.
//!
//! Ranking is deliberately a small, local scoreboard rather than a global
//! singleton: sources with no history keep their configured order, a host with
//! recent failures moves behind a clean host, and a host whose measured
//! throughput is below the neutral baseline moves behind an unmeasured host.
//! That last rule is what stops a slow-but-alive mirror from being tried first
//! forever.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use reqwest::Url;

/// Throughput assumed for a source that has not produced enough samples yet.
/// This is intentionally a neutral middle value, not a win for the mirror: a
/// measured host below it loses to an unmeasured host, and a measured host
/// above it keeps its place.
const UNKNOWN_SPEED_BPS: f64 = 1024.0 * 1024.0;
/// A source needs this many successful timed transfers before its measured
/// throughput can reorder it.
const SPEED_SAMPLE_MIN: u32 = 3;

#[derive(Clone, Copy, Debug)]
pub struct SourceHealthConfig {
    /// How far back failures count.
    pub failure_window: Duration,
    /// Failures inside the window that trip the cooldown.
    pub failure_threshold: usize,
    /// Shortest first cooldown.
    pub cooldown_base: Duration,
    /// Extra, host-dependent first-cooldown spread (0..=spread).
    pub cooldown_spread: Duration,
    /// Upper bound for a single cooldown.
    pub cooldown_cap: Duration,
}

impl Default for SourceHealthConfig {
    fn default() -> Self {
        Self {
            failure_window: Duration::from_secs(180),
            failure_threshold: 4,
            cooldown_base: Duration::from_secs(120),
            cooldown_spread: Duration::from_secs(180),
            cooldown_cap: Duration::from_secs(1800),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoolingHost {
    pub host: String,
    pub remaining: Duration,
    pub level: u32,
}

/// One source in the order the downloader should try it. index is the
/// position in the configured list, so reports can still say which source
/// actually served the bytes.
#[derive(Clone, Debug)]
pub struct RankedSource {
    pub index: usize,
    pub source: String,
    pub cooling: bool,
    pub failures: usize,
    pub last_success: bool,
    pub speed_bps: f64,
    pub cooldown_remaining: Option<Duration>,
    pub level: u32,
}

#[derive(Debug, Default)]
struct HostState {
    asset_cost: crate::asset_route::RouteCost,
    failures: Vec<Instant>,
    cooldown_until: Option<Instant>,
    server_deadline: Option<Instant>,
    recovery: Option<std::sync::Arc<crate::recovery::Site>>,
    tripped: Option<Instant>,
    last_probe: Option<Instant>,
    probe: Option<std::sync::Arc<tokio::sync::Mutex<()>>>,
    level: u32,
    last_success: Option<Instant>,
    success_samples: u32,
    speed_bps: Option<f64>,
    /// A cooling host is announced once per trip. Per-file callers must not
    /// turn one incident into hundreds of identical lines.
    announced: bool,
}

impl HostState {
    fn probe_allowed(&self, retry: Instant, now: Instant) -> bool {
        self.cooldown_until.is_some_and(|until| until > now)
            && self.tripped.is_some_and(|at| at < retry)
            && self.server_deadline.is_none_or(|until| until <= now)
    }
    fn recent(&self, now: Instant) -> bool {
        self.last_success
            .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(300))
    }
    fn succeeded(&mut self, now: Instant) {
        if !self.recent(now) {
            self.success_samples = 0;
            self.speed_bps = None;
        }
        self.failures.clear();
        self.last_success = Some(now);
        // Successful in-flight work can disprove a locally inferred outage.
        // A deadline sent by the server remains authoritative.
        if self.server_deadline.is_none_or(|until| until <= now) {
            self.cooldown_until = None;
            self.server_deadline = None;
            self.level = 0;
            self.tripped = None;
            if let Some(site) = &self.recovery {
                site.succeeded();
            }
            self.announced = false;
        }
    }
}

#[derive(Debug)]
pub struct SourceHealth {
    config: SourceHealthConfig,
    hosts: Mutex<HashMap<String, HostState>>,
}

impl SourceHealth {
    pub fn new(config: SourceHealthConfig) -> Self {
        Self {
            config,
            hosts: Mutex::new(HashMap::new()),
        }
    }

    pub fn config(&self) -> SourceHealthConfig {
        self.config
    }

    /// Order every source for this request. Cooling hosts stay in the list so
    /// the caller can decide whether to wait for the earliest one; they sort
    /// after every usable host.
    pub fn rank(&self, sources: &[String], now: Instant) -> Vec<RankedSource> {
        let mut hosts = self.hosts.lock().unwrap();
        let mut ranked = Vec::with_capacity(sources.len());
        for (index, source) in sources.iter().enumerate() {
            let Some(host) = origin_of(source) else {
                ranked.push(RankedSource {
                    index,
                    source: source.clone(),
                    cooling: false,
                    failures: 0,
                    last_success: false,
                    speed_bps: UNKNOWN_SPEED_BPS,
                    cooldown_remaining: None,
                    level: 0,
                });
                continue;
            };
            let state = hosts.entry(host).or_default();
            if let Some(until) = state.cooldown_until {
                if until <= now {
                    state.cooldown_until = None;
                    state.announced = false;
                }
            }
            let cooling = state.cooldown_until.is_some_and(|until| until > now);
            let failures = state
                .failures
                .iter()
                .filter(|stamp| {
                    now.saturating_duration_since(**stamp) <= self.config.failure_window
                })
                .count();
            let speed_bps = if state.recent(now) && state.success_samples >= SPEED_SAMPLE_MIN {
                state.speed_bps.unwrap_or(UNKNOWN_SPEED_BPS)
            } else {
                UNKNOWN_SPEED_BPS
            };
            ranked.push(RankedSource {
                index,
                source: source.clone(),
                cooling,
                failures,
                last_success: state.recent(now),
                speed_bps,
                cooldown_remaining: state
                    .cooldown_until
                    .filter(|until| *until > now)
                    .map(|until| until.saturating_duration_since(now)),
                level: state.level,
            });
        }
        ranked.sort_by(|a, b| {
            a.cooling
                .cmp(&b.cooling)
                .then(a.failures.cmp(&b.failures))
                .then(b.speed_bps.total_cmp(&a.speed_bps))
                .then(b.last_success.cmp(&a.last_success))
                .then(a.index.cmp(&b.index))
        });
        ranked
    }

    /// Split sources into the ones that may be requested now and the ones
    /// currently cooling down.  The original index is preserved so a report
    /// can still say which source actually served the bytes.
    pub fn available(
        &self,
        sources: &[String],
        now: Instant,
    ) -> (Vec<(usize, String)>, Vec<CoolingHost>) {
        Self::split_ranked(self.rank(sources, now))
    }

    pub(crate) fn record_asset_sample(
        &self,
        url: &str,
        now: Instant,
        first: Duration,
        span: Duration,
        bytes_after_first: u64,
    ) {
        if let Some(key) = origin_of(url) {
            self.hosts
                .lock()
                .unwrap()
                .entry(key)
                .or_default()
                .asset_cost
                .sample(now, first, span, bytes_after_first);
        }
    }

    pub(crate) fn rank_for_asset(
        &self,
        sources: &[String],
        now: Instant,
        remaining: u64,
        load: &HashMap<String, f64>,
    ) -> Vec<RankedSource> {
        let ranked = self.rank(sources, now);
        let hosts = self.hosts.lock().unwrap();
        let mut rows: Vec<_> = ranked
            .into_iter()
            .map(|r| {
                let key = origin_of(&r.source);
                let waves = key
                    .as_ref()
                    .and_then(|k| load.get(k))
                    .copied()
                    .unwrap_or_default();
                let cost = key
                    .as_ref()
                    .and_then(|k| hosts.get(k))
                    .and_then(|h| h.asset_cost.seconds(now, remaining, waves));
                (r, waves, cost)
            })
            .collect();
        drop(hosts);
        // rank() has already separated cooldown and failure tiers. Never let a
        // timing prediction override health, and never compare unlike evidence.
        for tier in
            rows.chunk_by_mut(|a, b| a.0.cooling == b.0.cooling && a.0.failures == b.0.failures)
        {
            let measured = tier.iter().all(|r| r.2.is_some());
            tier.sort_by(|a, b| {
                if measured {
                    a.2.unwrap().total_cmp(&b.2.unwrap())
                } else {
                    (a.1 > 0.).cmp(&(b.1 > 0.))
                }
                .then_with(|| a.0.index.cmp(&b.0.index))
            });
        }
        rows.into_iter().map(|r| r.0).collect()
    }

    pub(crate) fn tail_route(
        &self,
        alternatives: &[(usize, String)],
        selected: &str,
        responding: &str,
        size: u64,
        now: Instant,
    ) -> Option<(usize, f64)> {
        let current = origin_of(responding)?;
        let selected = origin_of(selected)?;
        let hosts = self.hosts.lock().unwrap();
        alternatives
            .iter()
            .filter_map(|(i, url)| {
                let key = origin_of(url)?;
                let h = hosts.get(&key)?;
                if key == current
                    || key == selected
                    || h.cooldown_until.is_some_and(|t| t > now)
                    || h.failures
                        .iter()
                        .any(|t| now.saturating_duration_since(*t) <= self.config.failure_window)
                {
                    return None;
                }
                h.asset_cost.seconds(now, size, 0.).map(|cost| (*i, cost))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn split_ranked(ranked: Vec<RankedSource>) -> (Vec<(usize, String)>, Vec<CoolingHost>) {
        let mut available = Vec::new();
        let mut cooling = Vec::new();
        for item in ranked {
            if item.cooling {
                cooling.push(CoolingHost {
                    host: host_of(&item.source).unwrap_or_else(|| item.source.clone()),
                    remaining: item.cooldown_remaining.unwrap_or_default(),
                    level: item.level,
                });
            } else {
                available.push((item.index, item.source));
            }
        }
        (available, cooling)
    }

    /// Return each cooling host once per trip, for the user-facing log.
    pub fn take_announcements(&self, now: Instant) -> Vec<CoolingHost> {
        let mut hosts = self.hosts.lock().unwrap();
        let mut out = Vec::new();
        for (host, state) in hosts.iter_mut() {
            let Some(until) = state.cooldown_until else {
                continue;
            };
            if until <= now {
                state.cooldown_until = None;
                state.announced = false;
                continue;
            }
            if !state.announced {
                state.announced = true;
                out.push(CoolingHost {
                    host: host_of(host).unwrap_or_else(|| host.clone()),
                    remaining: until.saturating_duration_since(now),
                    level: state.level,
                });
            }
        }
        out.sort_by(|a, b| a.host.cmp(&b.host));
        out
    }

    pub(crate) fn site(&self, url: &Url) -> std::sync::Arc<crate::recovery::Site> {
        let mut hosts = self.hosts.lock().unwrap();
        let state = hosts.entry(url.origin().ascii_serialization()).or_default();
        let hard = state.server_deadline;
        state
            .recovery
            .get_or_insert_with(|| std::sync::Arc::new(crate::recovery::Site::new(hard)))
            .clone()
    }

    /// A later successful transfer is evidence for a bounded recheck,
    /// provided no server or local deadline still applies to this origin.
    pub fn recovered_since(&self, source: &str, since: Instant) -> bool {
        let Some(origin) = origin_of(source) else {
            return false;
        };
        let now = Instant::now();
        self.hosts
            .lock()
            .unwrap()
            .get(&origin)
            .is_some_and(|state| {
                state.last_success.is_some_and(|at| at > since)
                    && state.cooldown_until.is_none_or(|until| until <= now)
            })
    }

    /// How long this host still has to cool. None means it is usable now.
    pub fn remaining(&self, source: &Url, now: Instant) -> Option<Duration> {
        self.remaining_origin(&source.origin().ascii_serialization(), now)
    }

    pub(crate) fn remaining_origin(&self, origin: &str, now: Instant) -> Option<Duration> {
        let mut hosts = self.hosts.lock().unwrap();
        let state = hosts.get_mut(origin)?;
        match state.cooldown_until {
            Some(until) if until > now => Some(until.saturating_duration_since(now)),
            Some(_) => {
                state.cooldown_until = None;
                state.announced = false;
                None
            }
            None => None,
        }
    }

    /// A server deadline applies to every request to this origin. A shorter
    /// instruction or an already in-flight success cannot lift it early.
    pub(crate) fn defer(&self, source: &Url, now: Instant, delay: Duration) {
        if delay.is_zero() {
            return;
        }
        let Some(until) = now.checked_add(delay) else {
            return;
        };
        let mut hosts = self.hosts.lock().unwrap();
        let state = hosts
            .entry(source.origin().ascii_serialization())
            .or_default();
        state.server_deadline = Some(state.server_deadline.map_or(until, |old| old.max(until)));
        if let Some(site) = &state.recovery {
            site.defer(state.server_deadline);
        }
        if state.cooldown_until.is_none_or(|current| until > current) {
            state.announced &= state.cooldown_until.is_some_and(|current| current > now);
            state.cooldown_until = Some(until);
        }
    }

    /// Record a success for the source's host.  Success resets both the
    /// failure window and the cooldown escalation.
    pub fn record_success(&self, source: &str) {
        self.record_success_at(source, Instant::now());
    }

    /// Deterministic form used by tests.
    pub fn record_success_at(&self, source: &str, now: Instant) {
        let Some(host) = origin_of(source) else {
            return;
        };
        let mut hosts = self.hosts.lock().unwrap();
        if let Some(state) = hosts.get_mut(&host) {
            state.succeeded(now);
        } else {
            hosts.insert(
                host,
                HostState {
                    last_success: Some(now),
                    ..HostState::default()
                },
            );
        }
    }

    /// Record a success together with the transfer sample that produced it.
    /// A source needs SPEED_SAMPLE_MIN valid samples before its measured
    /// throughput can move it in the ranking.
    pub fn record_success_sample(&self, source: &str, now: Instant, elapsed: Duration, bytes: u64) {
        let Some(host) = origin_of(source) else {
            return;
        };
        let sample =
            (elapsed > Duration::ZERO && bytes > 0).then(|| bytes as f64 / elapsed.as_secs_f64());
        let mut hosts = self.hosts.lock().unwrap();
        let state = hosts.entry(host).or_default();
        state.succeeded(now);
        if let Some(sample) = sample {
            state.success_samples = state.success_samples.saturating_add(1);
            state.speed_bps = Some(match state.speed_bps {
                Some(previous) => previous * 0.7 + sample * 0.3,
                None => sample,
            });
        }
    }

    /// Record a failure and return the cooldown length when this failure
    /// tripped the host.
    pub fn record_failure(&self, source: &str, now: Instant) -> Option<Duration> {
        let host = origin_of(source)?;
        let mut hosts = self.hosts.lock().unwrap();
        let state = hosts.entry(host.clone()).or_default();
        if state.cooldown_until.is_some_and(|until| until > now) {
            // Requests already in flight can still fail after the trip. They
            // neither extend the cooldown nor announce a second time.
            return None;
        }
        state.last_success = None;
        state
            .failures
            .retain(|stamp| now.saturating_duration_since(*stamp) <= self.config.failure_window);
        state.failures.push(now);
        if state.failures.len() < self.config.failure_threshold {
            return None;
        }
        state.failures.clear();
        state.level = state.level.saturating_add(1);
        let exponent = state.level.saturating_sub(1).min(4);
        let spread = self.config.cooldown_spread.as_secs();
        let base = self
            .config
            .cooldown_base
            .as_secs()
            .saturating_add(if spread == 0 {
                0
            } else {
                host_hash(&host) % (spread + 1)
            });
        let seconds = base
            .saturating_mul(1_u64 << exponent)
            .min(self.config.cooldown_cap.as_secs());
        let cooldown = Duration::from_secs(seconds);
        state.tripped = Some(now);
        state.cooldown_until = Some(now + cooldown);
        state.announced = false;
        Some(cooldown)
    }

    // Only a player retry begun after a locally inferred outage may test it.
    // Hold the per-origin gate through the response headers, never through
    // body delivery. Other files wait here without a connection permit.
    pub(crate) async fn retry_gate(
        &self,
        url: &Url,
        retry: Instant,
    ) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        let origin = url.origin().ascii_serialization();
        let gate = {
            let mut hosts = self.hosts.lock().unwrap();
            let state = hosts.get_mut(&origin)?;
            if !state.probe_allowed(retry, Instant::now()) {
                return None;
            }
            state.probe.get_or_insert_with(Default::default).clone()
        };
        let guard = gate.lock_owned().await;
        let mut hosts = self.hosts.lock().unwrap();
        let state = hosts.get_mut(&origin)?;
        let now = Instant::now();
        if !state.probe_allowed(retry, now)
            || state.last_probe.is_some_and(|at| {
                at >= retry || now.saturating_duration_since(at) < Duration::from_secs(2)
            })
        {
            return None;
        }
        state.last_probe = Some(now);
        Some(guard)
    }

    pub(crate) fn server_wait(&self, origin: &str, now: Instant) -> Option<Duration> {
        self.hosts
            .lock()
            .unwrap()
            .get(origin)?
            .server_deadline
            .filter(|until| *until > now)
            .map(|until| until.saturating_duration_since(now))
    }

    /// A diagnostic snapshot of every host currently cooling down.
    pub fn snapshot(&self, now: Instant) -> Vec<CoolingHost> {
        let hosts = self.hosts.lock().unwrap();
        let mut cooling: Vec<CoolingHost> = hosts
            .iter()
            .filter_map(|(host, state)| {
                let until = state.cooldown_until?;
                (until > now).then(|| CoolingHost {
                    host: host_of(host).unwrap_or_else(|| host.clone()),
                    remaining: until.saturating_duration_since(now),
                    level: state.level,
                })
            })
            .collect();
        cooling.sort_by(|a, b| a.host.cmp(&b.host));
        cooling
    }
}

/// Extract the lower-case host of a URL, or None when the URL is malformed.
pub fn host_of(source: &str) -> Option<String> {
    Url::parse(source)
        .ok()
        .and_then(|url| url.host_str().map(|host| host.to_ascii_lowercase()))
}

fn origin_of(source: &str) -> Option<String> {
    let url = Url::parse(source).ok()?;
    url.host_str()?;
    Some(url.origin().ascii_serialization())
}

fn host_hash(host: &str) -> u64 {
    // FNV-1a, kept local so the cooldown spread needs no dependency.
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in host.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> SourceHealthConfig {
        SourceHealthConfig {
            failure_window: Duration::from_secs(180),
            failure_threshold: 3,
            cooldown_base: Duration::from_secs(10),
            cooldown_spread: Duration::ZERO,
            cooldown_cap: Duration::from_secs(600),
        }
    }

    fn source(host: &str, path: &str) -> String {
        format!("https://{host}{path}")
    }

    #[test]
    fn asset_ranking_respects_health_freshness_and_real_demand() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let urls = [
            source("preferred.test", "/file"),
            source("alternate.test", "/file"),
        ];
        let empty = HashMap::new();
        let mut load = HashMap::new();
        load.insert(origin_of(&urls[0]).unwrap(), 1.);
        let choose =
            |at, load: &HashMap<String, f64>| health.rank_for_asset(&urls, at, 1024, load)[0].index;
        assert_eq!(choose(now, &empty), 0);
        assert_eq!(choose(now, &load), 1);
        for _ in 0..3 {
            health.record_asset_sample(
                &urls[0],
                now,
                Duration::from_millis(500),
                Duration::ZERO,
                0,
            );
            health.record_asset_sample(&urls[1], now, Duration::from_millis(10), Duration::ZERO, 0);
        }
        assert_eq!(choose(now, &empty), 1);
        health.record_failure(&urls[1], now);
        assert_eq!(choose(now, &empty), 0);
        assert_eq!(choose(now + Duration::from_secs(360), &empty), 0);
    }

    #[test]
    fn a_failure_below_the_threshold_does_not_cool_the_host() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let first = source("libraries.minecraft.net", "/a.jar");
        assert_eq!(health.record_failure(&first, now), None);
        assert_eq!(
            health.record_failure(&first, now + Duration::from_secs(1)),
            None
        );
        assert!(health.snapshot(now + Duration::from_secs(2)).is_empty());
    }

    #[test]
    fn four_failures_inside_the_window_start_a_cooldown() {
        let health = SourceHealth::new(SourceHealthConfig::default());
        let now = Instant::now();
        let first = source("libraries.minecraft.net", "/a.jar");
        for index in 0..3 {
            assert_eq!(
                health.record_failure(&first, now + Duration::from_secs(index)),
                None
            );
        }
        let cooldown = health
            .record_failure(&first, now + Duration::from_secs(3))
            .expect("fourth failure trips the host");
        assert!(cooldown >= Duration::from_secs(120));
        assert!(cooldown <= Duration::from_secs(300));
    }

    #[test]
    fn a_cooling_host_is_skipped_until_the_cooldown_expires() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let cooling = source("libraries.minecraft.net", "/a.jar");
        let official = source("piston-data.mojang.com", "/b.jar");
        let sources = vec![cooling.clone(), official.clone()];
        for index in 0..3 {
            health.record_failure(&cooling, now + Duration::from_secs(index));
        }
        let (available, skipped) = health.available(&sources, now + Duration::from_secs(3));
        assert_eq!(available.len(), 1);
        assert_eq!(available[0], (1, official.clone()));
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].host, "libraries.minecraft.net");
        assert!(skipped[0].remaining <= Duration::from_secs(10));

        let (available, skipped) = health.available(&sources, now + Duration::from_secs(14));
        assert_eq!(available.len(), 2);
        assert!(skipped.is_empty());
    }

    #[test]
    fn a_repeat_offence_doubles_the_cooldown_and_a_success_resets_it() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let source = source("libraries.minecraft.net", "/a.jar");
        for index in 0..2 {
            health.record_failure(&source, now + Duration::from_secs(index));
        }
        let first = health
            .record_failure(&source, now + Duration::from_secs(2))
            .unwrap();
        assert_eq!(first, Duration::from_secs(10));

        let again = now + Duration::from_secs(20);
        for index in 0..2 {
            health.record_failure(&source, again + Duration::from_secs(index));
        }
        let second = health
            .record_failure(&source, again + Duration::from_secs(2))
            .unwrap();
        assert_eq!(second, Duration::from_secs(20));

        // A success inside the cooldown does not lift it; a success after the
        // cooldown expires resets the escalation level.
        let reset = again + Duration::from_secs(23);
        health.record_success_at(&source, reset);
        assert!(health.snapshot(reset).is_empty());
        for index in 0..2 {
            health.record_failure(&source, reset + Duration::from_secs(index));
        }
        let third = health
            .record_failure(&source, reset + Duration::from_secs(2))
            .unwrap();
        assert_eq!(third, Duration::from_secs(10));
    }

    #[test]
    fn failures_outside_the_window_do_not_accumulate() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let source = source("libraries.minecraft.net", "/a.jar");
        for index in 0..3 {
            health.record_failure(&source, now + Duration::from_secs(index));
        }
        let much_later = now + Duration::from_secs(1_000);
        assert_eq!(health.record_failure(&source, much_later), None);
        assert_eq!(
            health.record_failure(&source, much_later + Duration::from_secs(1)),
            None
        );
    }

    #[test]
    fn malformed_urls_have_no_host_and_are_always_available() {
        assert_eq!(host_of("not a url"), None);
        let health = SourceHealth::new(config());
        let sources = vec!["not a url".to_string()];
        let (available, skipped) = health.available(&sources, Instant::now());
        assert_eq!(available.len(), 1);
        assert!(skipped.is_empty());
    }

    #[test]
    fn recovery_needs_a_new_success_on_this_origin_and_no_server_deadline() {
        let h = SourceHealth::new(config());
        let site = "https://cdn.example.org/one";
        let other = "https://cdn.example.org:9443/other";
        let at = Instant::now() - Duration::from_secs(2);
        h.record_success_at(site, at);
        h.record_success(other);
        assert!(!h.recovered_since(site, at));
        h.record_success("https://cdn.example.org/two");
        assert!(h.recovered_since(site, at));
        h.defer(
            &Url::parse(site).unwrap(),
            Instant::now(),
            Duration::from_secs(60),
        );
        h.record_success(site);
        assert!(!h.recovered_since(site, at));
    }

    #[test]
    fn a_source_without_history_keeps_the_configured_order() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let mirror = source("bmclapi2.bangbang93.com", "/maven/a.jar");
        let official = source("libraries.minecraft.net", "/a.jar");
        let ranked = health.rank(&[mirror, official], now);
        assert_eq!(ranked[0].index, 0);
        assert_eq!(ranked[1].index, 1);
    }

    #[test]
    fn a_measured_slow_source_moves_behind_an_unmeasured_one() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let mirror = source("bmclapi2.bangbang93.com", "/maven/a.jar");
        let official = source("libraries.minecraft.net", "/a.jar");
        for index in 0..3 {
            health.record_success_sample(
                &mirror,
                now + Duration::from_secs(index),
                Duration::from_secs(1),
                10_000,
            );
        }
        let ranked = health.rank(&[mirror, official], now + Duration::from_secs(3));
        assert_eq!(ranked[0].index, 1);
        assert_eq!(ranked[1].index, 0);
        assert!(ranked[0].speed_bps > ranked[1].speed_bps);
        let later = now + Duration::from_secs(310);
        let urls = ranked
            .into_iter()
            .rev()
            .map(|r| r.source)
            .collect::<Vec<_>>();
        assert_eq!(health.rank(&urls, later)[0].index, 0);
        health.record_success_sample(&urls[0], later, Duration::from_secs(1), 10_000);
        assert_eq!(health.rank(&urls, later)[0].index, 0);
    }

    #[test]
    fn a_cooling_host_is_announced_once_per_trip() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let source = source("libraries.minecraft.net", "/a.jar");
        for index in 0..3 {
            health.record_failure(&source, now + Duration::from_secs(index));
        }
        let first = health.take_announcements(now + Duration::from_secs(4));
        assert_eq!(first.len(), 1);
        let second = health.take_announcements(now + Duration::from_secs(5));
        assert!(second.is_empty());
    }

    #[test]
    fn an_in_flight_success_preserves_the_server_deadline() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let source = source("libraries.minecraft.net", "/a.jar");
        for index in 0..4 {
            health.record_failure(&source, now + Duration::from_secs(index));
        }
        let at = now + Duration::from_secs(5);
        health.defer(&Url::parse(&source).unwrap(), at, Duration::from_secs(20));
        assert_eq!(health.take_announcements(at).len(), 1);
        health.record_success_sample(&source, at, Duration::from_secs(1), 10_000);
        let ranked = health.rank(std::slice::from_ref(&source), at);
        assert!(
            ranked[0].cooling,
            "an in-flight success must not lift a server deadline"
        );
        assert!(health
            .take_announcements(at + Duration::from_secs(1))
            .is_empty());
    }

    #[test]
    fn an_in_flight_success_reopens_a_locally_inferred_outage() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let source = source("libraries.minecraft.net", "/a.jar");
        for index in 0..4 {
            health.record_failure(&source, now + Duration::from_secs(index));
        }
        let at = now + Duration::from_secs(5);
        assert!(health.rank(std::slice::from_ref(&source), at)[0].cooling);
        health.record_success_sample(&source, at, Duration::from_secs(1), 10_000);
        assert!(!health.rank(std::slice::from_ref(&source), at)[0].cooling);
    }

    #[test]
    fn a_failure_while_cooling_neither_extends_nor_reannounces() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let source = source("libraries.minecraft.net", "/a.jar");
        for index in 0..4 {
            health.record_failure(&source, now + Duration::from_secs(index));
        }
        let at = now + Duration::from_secs(5);
        assert_eq!(health.take_announcements(at).len(), 1);
        assert_eq!(
            health.record_failure(&source, at + Duration::from_secs(1)),
            None
        );
        let ranked = health.rank(std::slice::from_ref(&source), at + Duration::from_secs(1));
        assert!(ranked[0].cooling);
        assert_eq!(ranked[0].level, 1);
        assert!(health
            .take_announcements(at + Duration::from_secs(2))
            .is_empty());
    }

    #[test]
    fn an_expired_cooldown_returns_the_host_to_the_ranking() {
        let health = SourceHealth::new(config());
        let now = Instant::now();
        let source = source("libraries.minecraft.net", "/a.jar");
        for index in 0..3 {
            health.record_failure(&source, now + Duration::from_secs(index));
        }
        let at = now + Duration::from_secs(4);
        let ranked = health.rank(std::slice::from_ref(&source), at);
        assert!(ranked[0].cooling);
        let url = Url::parse(&source).unwrap();
        let remaining = health
            .remaining(&url, at)
            .expect("the host is cooling down");
        assert!(remaining > Duration::ZERO && remaining <= Duration::from_secs(20));
        let after = at + remaining + Duration::from_secs(1);
        let ranked = health.rank(&[source], after);
        assert!(!ranked[0].cooling);
        assert_eq!(health.remaining(&url, after), None);
    }
}
