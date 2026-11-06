//! A task-wide byte-rate limiter.
//!
//! One limiter is shared by every download of one manager (one install/import
//! job). Callers reserve bytes in bounded slices so a slice can always fit in
//! the bucket even when the rate is far below the network chunk size; the whole
//! task therefore sees one aggregate rate, not one rate per file.

use std::sync::Mutex;
use std::time::{Duration, Instant};

const RATE_SLICE: u64 = 8 * 1024;

pub(crate) fn slice_size() -> u64 {
    RATE_SLICE
}

pub(crate) struct RateLimiter {
    bytes_per_second: f64,
    /// The bucket must hold at least one slice, otherwise a low rate could
    /// never admit a complete slice and every caller would wait forever.
    capacity: f64,
    state: Mutex<State>,
}

struct State {
    tokens: f64,
    updated: Instant,
}

impl RateLimiter {
    pub(crate) fn new(bytes_per_second: u64) -> Self {
        let rate = bytes_per_second as f64;
        Self {
            bytes_per_second: rate,
            capacity: rate.max(RATE_SLICE as f64),
            state: Mutex::new(State {
                // No free burst: the aggregate rate holds from the first
                // slice, so a tiny task cannot exceed the limit before it is
                // observable.
                tokens: 0.0,
                updated: Instant::now(),
            }),
        }
    }

    /// Reserve `bytes`. `Ok(())` means admitted; `Err(wait)` means the caller
    /// should sleep and retry, without holding the bucket lock. A caller that
    /// is cancelled while sleeping never reserves anything.
    pub(crate) fn reserve(&self, bytes: u64) -> Result<(), Duration> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(state.updated).as_secs_f64();
        state.tokens = (state.tokens + elapsed * self.bytes_per_second).min(self.capacity);
        state.updated = now;
        let needed = bytes as f64;
        if state.tokens >= needed {
            state.tokens -= needed;
            return Ok(());
        }
        Err(Duration::from_secs_f64(
            (needed - state.tokens) / self.bytes_per_second,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_low_rate_waits_for_the_missing_tokens_without_holding_a_lock() {
        let limiter = RateLimiter::new(1000);
        let first = limiter.reserve(4_000).unwrap_err();
        assert!(
            (Duration::from_secs(3)..=Duration::from_secs(4)).contains(&first),
            "{first:?}"
        );
        std::thread::sleep(Duration::from_millis(150));
        let wait = limiter.reserve(4_000).unwrap_err();
        assert!(wait < first, "{wait:?} did not shrink");
        assert!(
            limiter.reserve(500).unwrap_err() <= wait,
            "an exhausted bucket waits about the same, not longer"
        );
        std::thread::sleep(Duration::from_millis(400));
        assert!(limiter.reserve(500).is_ok(), "refilled tokens are usable");
    }

    #[test]
    fn the_bucket_can_always_admit_one_full_slice() {
        let limiter = RateLimiter::new(1);
        // A one byte rate still cannot admit 8 KiB immediately, but the wait
        // is finite and the bucket capacity holds exactly one slice.
        let wait = limiter.reserve(slice_size()).unwrap_err();
        assert!(
            (Duration::from_secs(slice_size() - 1)..=Duration::from_secs(slice_size()))
                .contains(&wait),
            "{wait:?}"
        );
    }
}
