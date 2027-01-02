//! Transfer byte counts are replaceable observations, not a completion receipt.
use tokio::sync::{mpsc, watch};

use crate::manager::DownloadProgress;

// Progress for one logical file. A transfer updates an atomic counter;
// calculating rates and formatting them belongs to the reader.
#[derive(Default, Clone)]
pub struct TransferMeter(std::sync::Arc<Sample>);
struct Route {
    host: String,
    last: std::time::Instant,
    previous: u64,
    speed: Option<u64>,
}

#[derive(Default)]
struct Sample {
    received: std::sync::atomic::AtomicU64,
    route: std::sync::Mutex<Option<Route>>,
    waiting: std::sync::Mutex<Option<std::time::Instant>>,
}
impl TransferMeter {
    pub(crate) fn connecting(&self, url: &reqwest::Url) {
        *self.0.waiting.lock().unwrap() = None;
        self.0
            .received
            .store(0, std::sync::atomic::Ordering::Relaxed);
        *self.0.route.lock().unwrap() = Some(Route {
            host: url.host_str().unwrap_or_default().to_owned(),
            last: std::time::Instant::now(),
            previous: 0,
            speed: None,
        });
    }
    pub(crate) fn waiting(&self, until: std::time::Instant) {
        *self.0.waiting.lock().unwrap() = Some(until);
    }
    pub(crate) fn received(&self, n: u64) {
        self.0
            .received
            .fetch_add(n, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn remaining(&self) -> Option<std::time::Duration> {
        self.0
            .waiting
            .lock()
            .unwrap()
            .map(|t| t.saturating_duration_since(std::time::Instant::now()))
    }
    pub fn sample(&self) -> Option<(String, Option<u64>)> {
        let mut guard = self.0.route.lock().unwrap();
        let Route {
            host,
            last,
            previous,
            speed,
        } = guard.as_mut()?;
        let elapsed = last.elapsed();
        if elapsed.as_millis() >= 750 {
            let count = self.0.received.load(std::sync::atomic::Ordering::Relaxed);
            *speed = Some((count.saturating_sub(*previous) as f64 / elapsed.as_secs_f64()) as u64);
            *previous = count;
            *last = std::time::Instant::now();
        }
        Some((host.clone(), *speed))
    }
}

#[derive(Clone, Debug)]
pub struct DownloadProgressObserver(Delivery);

#[derive(Clone, Debug)]
enum Delivery {
    Latest(watch::Sender<Option<DownloadProgress>>),
    EverySample(mpsc::UnboundedSender<DownloadProgress>),
}

/// One latest observation per transfer. This never queues an older count
/// behind a newer one, or makes file I/O wait for a consumer to catch up.
pub fn download_progress_channel() -> (DownloadProgressObserver, DownloadProgressReceiver) {
    let (send, receive) = watch::channel(None);
    (
        DownloadProgressObserver(Delivery::Latest(send)),
        DownloadProgressReceiver(receive),
    )
}

impl DownloadProgressObserver {
    pub fn publish(&self, progress: DownloadProgress) {
        match &self.0 {
            Delivery::Latest(sender) => {
                sender.send_replace(Some(progress));
            }
            Delivery::EverySample(sender) => {
                let _ = sender.send(progress);
            }
        }
    }
}

// Preserve the existing opt-in stream contract for Rust callers that pass
// a sender explicitly. Application status observers use the latest channel.
impl From<mpsc::UnboundedSender<DownloadProgress>> for DownloadProgressObserver {
    fn from(sender: mpsc::UnboundedSender<DownloadProgress>) -> Self {
        Self(Delivery::EverySample(sender))
    }
}

pub struct DownloadProgressReceiver(watch::Receiver<Option<DownloadProgress>>);

impl DownloadProgressReceiver {
    /// Get the newest unseen count, including the last one after the producer
    /// closes. Never lend a watch borrow to user code or across an await.
    pub async fn recv(&mut self) -> Option<DownloadProgress> {
        self.0.changed().await.ok()?;
        *self.0.borrow_and_update()
    }
}
