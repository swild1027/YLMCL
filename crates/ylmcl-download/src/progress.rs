//! Transfer byte counts are replaceable observations, not a completion receipt.
use tokio::sync::{mpsc, watch};

use crate::manager::DownloadProgress;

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
