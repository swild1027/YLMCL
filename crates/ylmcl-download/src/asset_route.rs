//! Timings from verified asset bodies, scoped to the route we actually selected.
use std::time::{Duration, Instant};

const FRESH: Duration = Duration::from_secs(300);
const RATE_BODY: u64 = 32 * 1024;

#[derive(Debug, Default)]
struct Average {
    value: f64,
    count: u8,
    at: Option<Instant>,
}
impl Average {
    fn add(&mut self, value: f64, now: Instant) {
        if !self.fresh(now) {
            self.count = 0;
        }
        self.value = if self.count == 0 {
            value
        } else {
            self.value * 0.7 + value * 0.3
        };
        self.count = self.count.saturating_add(1);
        self.at = Some(now);
    }
    fn fresh(&self, now: Instant) -> bool {
        self.at
            .is_some_and(|at| now.saturating_duration_since(at) < FRESH)
    }
    fn estimate(&self, now: Instant) -> Option<f64> {
        (self.count >= 3 && self.fresh(now)).then_some(self.value)
    }
}

#[derive(Default, Debug)]
pub(crate) struct RouteCost {
    first: Average,
    body_bps: Average,
    service: Average,
}
impl RouteCost {
    pub fn sample(
        &mut self,
        now: Instant,
        first: Duration,
        span: Duration,
        bytes_after_first: u64,
    ) {
        self.first.add(first.as_secs_f64(), now);
        self.service.add((first + span).as_secs_f64(), now);
        if bytes_after_first >= RATE_BODY && !span.is_zero() {
            self.body_bps
                .add(bytes_after_first as f64 / span.as_secs_f64(), now);
        }
    }
    pub fn seconds(&self, now: Instant, bytes: u64, queued_waves: f64) -> Option<f64> {
        let setup = self.first.estimate(now)? + queued_waves * self.service.estimate(now)?;
        let body = match self.body_bps.estimate(now) {
            Some(rate) => bytes as f64 / rate,
            // Do not infer a bulk rate from a one-chunk response.
            None if bytes <= RATE_BODY => 0.,
            None => return None,
        };
        Some(setup + body)
    }
}

/// Only re-evaluate a streaming tail after two sustained slow windows.
/// Compare with a complete restart at the alternative (Range is not assumed).
pub(crate) struct TailWatch {
    at: Instant,
    bytes: u64,
    waited: Duration,
    candidate: Option<usize>,
}
impl TailWatch {
    pub fn new(at: Instant, bytes: u64) -> Self {
        Self {
            at,
            bytes,
            waited: Duration::ZERO,
            candidate: None,
        }
    }
    pub fn check(
        &mut self,
        now: Instant,
        bytes: u64,
        size: u64,
        waited: Duration,
        pick: impl FnOnce() -> Option<(usize, f64)>,
    ) -> Option<usize> {
        let elapsed = now.saturating_duration_since(self.at);
        if elapsed < Duration::from_secs(2) {
            return None;
        }
        let moved = bytes.saturating_sub(self.bytes);
        let network_bound = waited.saturating_sub(self.waited) >= elapsed / 2;
        self.at = now;
        self.bytes = bytes;
        self.waited = waited;
        let eta = size.saturating_sub(bytes) as f64 * elapsed.as_secs_f64() / moved.max(1) as f64;
        let next = if network_bound && eta > 5. {
            pick()
                .filter(|(_, other)| eta > other * 2. && eta - other > 5.)
                .map(|r| r.0)
        } else {
            None
        };
        let repeated = next == self.candidate;
        self.candidate = next;
        next.filter(|_| repeated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_single_probe_or_stale_bulk_sample_can_authorize_a_tail_switch() {
        let start = Instant::now();
        let mut model = RouteCost::default();
        model.sample(
            start,
            Duration::from_millis(30),
            Duration::from_secs(1),
            1024 * 1024,
        );
        assert!(model.seconds(start, 512 * 1024, 0.).is_none());
        for _ in 0..2 {
            model.sample(
                start,
                Duration::from_millis(30),
                Duration::from_secs(1),
                1024 * 1024,
            );
        }
        assert!(
            model.seconds(start, 512 * 1024, 2.).unwrap()
                > model.seconds(start, 512 * 1024, 0.).unwrap()
        );
        assert!(model.seconds(start + FRESH, 512 * 1024, 0.).is_none());
        let mut t = TailWatch::new(start, 0);
        let mut check = |sec, bytes, size, route| {
            t.check(
                start + Duration::from_secs(sec),
                bytes,
                size,
                Duration::from_secs(sec),
                || route,
            )
        };
        assert_eq!(check(2, 100, 5000, Some((1, 1.))), None);
        assert_eq!(check(4, 200, 5000, None), None); // queue or limit no longer permits it
        assert_eq!(check(6, 300, 5000, Some((1, 1.))), None);
        assert_eq!(check(8, 4990, 5000, Some((1, 1.))), None); // almost done, even on a slow origin
    }
}
