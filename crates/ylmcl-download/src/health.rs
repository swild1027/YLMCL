//! Per-host failure memory and cooldown.
//!
//! The shape follows Modrinth's FetchFence: failures are counted inside a
//! rolling window, four failures put the host into a cooldown, and every new
//! trip doubles the previous cooldown.  A request is never sent to a host
//! while it is cooling down; the host returns automatically when the cooldown
//! expires.  A single success clears the failure memory and the escalation.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use reqwest::Url;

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

#[derive(Debug, Default)]
struct HostState {
    failures: Vec<Instant>,
    cooldown_until: Option<Instant>,
    level: u32,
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

    /// Split sources into the ones that may be requested now and the ones
    /// currently cooling down.  The original index is preserved so a report
    /// can still say which source actually served the bytes.
    pub fn available(
        &self,
        sources: &[String],
        now: Instant,
    ) -> (Vec<(usize, String)>, Vec<CoolingHost>) {
        let mut hosts = self.hosts.lock().unwrap();
        let mut available = Vec::new();
        let mut cooling = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            let Some(host) = host_of(source) else {
                available.push((index, source.clone()));
                continue;
            };
            let state = hosts.entry(host.clone()).or_default();
            match state.cooldown_until {
                Some(until) if until > now => cooling.push(CoolingHost {
                    host,
                    remaining: until.saturating_duration_since(now),
                    level: state.level,
                }),
                Some(_) => {
                    // The cooldown expired; keep the escalation level for the
                    // next trip but allow requests again.
                    state.cooldown_until = None;
                    available.push((index, source.clone()));
                }
                None => available.push((index, source.clone())),
            }
        }
        (available, cooling)
    }

    /// Record a success for the source's host.  Success resets both the
    /// failure window and the cooldown escalation.
    pub fn record_success(&self, source: &str) {
        let Some(host) = host_of(source) else {
            return;
        };
        let mut hosts = self.hosts.lock().unwrap();
        if let Some(state) = hosts.get_mut(&host) {
            state.failures.clear();
            state.cooldown_until = None;
            state.level = 0;
        }
    }

    /// Record a failure and return the cooldown length when this failure
    /// tripped the host.
    pub fn record_failure(&self, source: &str, now: Instant) -> Option<Duration> {
        let host = host_of(source)?;
        let mut hosts = self.hosts.lock().unwrap();
        let state = hosts.entry(host.clone()).or_default();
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
        state.cooldown_until = Some(now + cooldown);
        Some(cooldown)
    }

    /// A diagnostic snapshot of every host currently cooling down.
    pub fn snapshot(&self, now: Instant) -> Vec<CoolingHost> {
        let hosts = self.hosts.lock().unwrap();
        let mut cooling: Vec<CoolingHost> = hosts
            .iter()
            .filter_map(|(host, state)| {
                let until = state.cooldown_until?;
                (until > now).then(|| CoolingHost {
                    host: host.clone(),
                    remaining: until.saturating_duration_since(now),
                    level: state.level,
                })
            })
            .collect();
        cooling.sort_by(|a, b| a.host.cmp(&b.host));
        cooling
    }
}

/// Extract the lower-case host of a URL, or `None` when the URL is malformed.
pub fn host_of(source: &str) -> Option<String> {
    Url::parse(source)
        .ok()
        .and_then(|url| url.host_str().map(|host| host.to_ascii_lowercase()))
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

        health.record_success(&source);
        assert!(health.snapshot(again + Duration::from_secs(4)).is_empty());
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
}
