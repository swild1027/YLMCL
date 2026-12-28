//! A quiet-period gate for reclaiming unused D3D backing resources.
//! Only actual presentations move the deadline. Never trim during a gesture.
use std::time::{Duration, Instant};

const THRESHOLD: u64 = 2 * 1024 * 1024;
pub(super) const QUIET: Duration = Duration::from_millis(1800);

#[derive(Default)]
pub(super) struct Retirement {
    visible: u64,
    released: u64,
    pending: Option<Instant>,
}

impl Retirement {
    pub(super) fn presented(&mut self, native: u64, atlas: u64, now: Instant) -> bool {
        let decrease = self.visible.saturating_sub(native);
        self.visible = native;
        if let Some(last) = &mut self.pending {
            *last = now;
            return false;
        }
        self.released = self.released.saturating_add(decrease).saturating_add(atlas);
        if self.released < THRESHOLD {
            return false;
        }
        self.pending = Some(now);
        self.released = 0;
        true
    }

    pub(super) fn ready(&self, now: Instant) -> bool {
        self.pending
            .is_some_and(|last| now.saturating_duration_since(last) >= QUIET)
    }

    pub(super) fn disarm(&mut self) -> bool {
        self.pending.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn growth_and_repainting_do_not_schedule_retirement() {
        let mut r = Retirement::default();
        let t = Instant::now();
        for n in 0..100 {
            assert!(!r.presented(THRESHOLD * 8, 0, t + Duration::from_millis(n)));
        }
        assert!(!r.ready(t + QUIET * 2));
    }
    #[test]
    fn batches_coalesce_and_resume_defers_retirement() {
        let mut r = Retirement::default();
        let t = Instant::now();
        assert!(!r.presented(THRESHOLD, THRESHOLD / 2, t));
        assert!(r.presented(THRESHOLD / 2, 0, t));
        assert!(!r.presented(0, THRESHOLD * 2, t + QUIET / 2));
        assert!(!r.ready(t + QUIET));
        assert!(r.ready(t + QUIET * 2));
        assert!(r.disarm());
        assert!(!r.ready(t + QUIET * 3));
        assert!(!r.disarm());
        assert!(!r.presented(0, 0, t + QUIET * 4));
        assert!(r.presented(0, THRESHOLD, t + QUIET * 5));
    }
}
