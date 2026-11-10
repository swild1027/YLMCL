use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::Url;
use tokio::sync::Notify;

use crate::SourceHealth;

pub(crate) struct Admission {
    active: Mutex<Active>,
    released: Notify,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RequestClass {
    Metadata,
    Artifact,
}

const METADATA_BURST: u8 = 4;

struct Active {
    global_limit: usize,
    origin_limit: usize,
    total: usize,
    by_origin: HashMap<String, usize>,
    waiting: VecDeque<Waiting>,
    next_ticket: u64,
    last_origin: String,
    last_task: Option<u64>,
    metadata_streak: u8,
}

struct Waiting {
    ticket: u64,
    origin: String,
    url: Url,
    task: u64,
    class: RequestClass,
}

impl Active {
    fn next_ready(&self, health: &SourceHealth, now: Instant) -> Option<u64> {
        if self.total >= self.global_limit {
            return None;
        }
        self.waiting
            .iter()
            .filter(|waiting| {
                self.by_origin.get(&waiting.origin).copied().unwrap_or(0) < self.origin_limit
                    && health.remaining(&waiting.url, now).is_none()
            })
            .min_by_key(|waiting| {
                let preferred = if self.metadata_streak < METADATA_BURST {
                    RequestClass::Metadata
                } else {
                    RequestClass::Artifact
                };
                (
                    waiting.class != preferred,
                    waiting.origin == self.last_origin,
                    Some(waiting.task) == self.last_task,
                    waiting.ticket,
                )
            })
            .map(|waiting| waiting.ticket)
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
                waiting: VecDeque::new(),
                next_ticket: 0,
                last_origin: String::new(),
                last_task: None,
                metadata_streak: 0,
            }),
            released: Notify::new(),
        }
    }

    pub(crate) fn available(&self) -> usize {
        let active = self.active.lock().unwrap();
        active.global_limit.saturating_sub(active.total)
    }

    pub(crate) fn configure(&self, global_limit: usize, origin_limit: usize) {
        {
            let mut active = self.active.lock().unwrap();
            if active.global_limit == global_limit && active.origin_limit == origin_limit {
                return;
            }
            active.global_limit = global_limit;
            active.origin_limit = origin_limit;
        }
        self.released.notify_waiters();
    }

    pub(crate) async fn acquire(
        self: &Arc<Self>,
        url: &Url,
        health: &SourceHealth,
        task: u64,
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
                url: url.clone(),
                task,
                class,
            });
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
                if let Some(delay) = health.remaining(url, now) {
                    return Err(delay);
                }
                if active.next_ready(health, now) == queued.ticket {
                    let ticket = queued.ticket.take().unwrap();
                    active.waiting.retain(|waiting| waiting.ticket != ticket);
                    active.total += 1;
                    *active.by_origin.entry(origin.clone()).or_default() += 1;
                    active.last_origin.clone_from(&origin);
                    active.last_task = Some(task);
                    active.metadata_streak = match class {
                        RequestClass::Metadata => active.metadata_streak.saturating_add(1),
                        RequestClass::Artifact => 0,
                    };
                    let admit_another =
                        active.total < active.global_limit && !active.waiting.is_empty();
                    drop(active);
                    if admit_another {
                        self.released.notify_waiters();
                    }
                    return Ok(RequestPermit {
                        admission: Arc::clone(self),
                        origin,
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
            self.admission
                .active
                .lock()
                .unwrap()
                .waiting
                .retain(|waiting| waiting.ticket != ticket);
            self.admission.released.notify_waiters();
        }
    }
}

pub(crate) struct RequestPermit {
    admission: Arc<Admission>,
    origin: String,
}

impl Drop for RequestPermit {
    fn drop(&mut self) {
        {
            let mut active = self.admission.active.lock().unwrap();
            active.total -= 1;
            let count = active.by_origin.get_mut(&self.origin).unwrap();
            *count -= 1;
            if *count == 0 {
                active.by_origin.remove(&self.origin);
            }
        }
        self.admission.released.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Poll;

    #[tokio::test]
    async fn metadata_has_priority_but_cannot_starve_an_artifact() {
        let admission = Arc::new(Admission::new(1, 1));
        let health = SourceHealth::new(Default::default());
        let url = Url::parse("https://example.test/").unwrap();
        let held = admission
            .acquire(&url, &health, 0, RequestClass::Artifact)
            .await
            .unwrap();
        let mut artifact = Box::pin(admission.acquire(&url, &health, 1, RequestClass::Artifact));
        assert!(futures_util::poll!(&mut artifact).is_pending());
        let mut metadata: [_; 5] = std::array::from_fn(|i| {
            Box::pin(admission.acquire(&url, &health, (i + 2) as u64, RequestClass::Metadata))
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
}
