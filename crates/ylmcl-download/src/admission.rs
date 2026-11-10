use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::Url;
use tokio::sync::Notify;

use crate::SourceHealth;

pub(crate) struct Admission {
    global_limit: usize,
    origin_limit: usize,
    active: Mutex<Active>,
    released: Notify,
}

#[derive(Default)]
struct Active {
    total: usize,
    by_origin: HashMap<String, usize>,
}

impl Admission {
    pub(crate) fn new(global_limit: usize, origin_limit: usize) -> Self {
        Self {
            global_limit,
            origin_limit,
            active: Mutex::new(Active::default()),
            released: Notify::new(),
        }
    }

    pub(crate) fn available(&self) -> usize {
        self.global_limit - self.active.lock().unwrap().total
    }

    pub(crate) async fn acquire(
        self: &Arc<Self>,
        url: &Url,
        health: &SourceHealth,
    ) -> Result<RequestPermit, Duration> {
        let origin = url.origin().ascii_serialization();
        loop {
            let released = self.released.notified();
            {
                let mut active = self.active.lock().unwrap();
                if let Some(delay) = health.remaining(url, Instant::now()) {
                    return Err(delay);
                }
                let origin_count = active.by_origin.get(&origin).copied().unwrap_or(0);
                if active.total < self.global_limit && origin_count < self.origin_limit {
                    active.total += 1;
                    active.by_origin.insert(origin.clone(), origin_count + 1);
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
