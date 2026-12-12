use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::time::{Duration, Instant};

/// Unstarted files in input order, plus compact tickets for files that the
/// downloader yielded before any HTTP attempt. This owns no transfer, permit,
/// file handle or staging buffer. The caller still owns its execution window.
pub struct FileWorkQueue<I> {
    fresh: I,
    waiting: BinaryHeap<Reverse<(Instant, usize, Duration)>>,
}

impl<I: Iterator<Item = usize>> FileWorkQueue<I> {
    pub fn new(fresh: I) -> Self {
        Self {
            fresh,
            waiting: BinaryHeap::new(),
        }
    }

    /// A due file precedes new arrivals. A resumed file carries its already
    /// charged wait budget; time queued behind actual work is not charged.
    pub fn next_ready(&mut self) -> Option<(usize, Option<Duration>)> {
        if self.next_wakeup().is_some_and(|at| at <= Instant::now()) {
            let Reverse((_, index, left)) = self.waiting.pop().expect("observed ticket");
            return Some((index, Some(left)));
        }
        self.fresh.next().map(|index| (index, None))
    }

    pub fn defer(&mut self, index: usize, until: Instant, remaining_budget: Duration) {
        self.waiting.push(Reverse((until, index, remaining_budget)));
    }

    /// When the window has room but no item is ready, the caller can sleep
    /// until this deadline or an active fetch completes (whichever is first).
    pub fn next_wakeup(&self) -> Option<Instant> {
        self.waiting.peek().map(|Reverse((at, _, _))| *at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn due_items_go_first_and_keep_their_budget() {
        let now = Instant::now();
        let later = now + Duration::from_secs(30);
        let mut queue = FileWorkQueue::new(3..5);
        queue.defer(1, later, Duration::ZERO);
        queue.defer(2, now, Duration::from_secs(3));
        assert_eq!(queue.next_ready(), Some((2, Some(Duration::from_secs(3)))));
        assert_eq!(queue.next_ready(), Some((3, None)));
        assert_eq!(queue.next_ready(), Some((4, None)));
        assert_eq!(queue.next_ready(), None);
        assert_eq!(queue.next_wakeup(), Some(later));
    }
}
