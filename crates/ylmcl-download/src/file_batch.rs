//! Bounded batches of independently published pack files. The window applies
//! to actual work (local materialization included), not to source cooldowns.
use crate::{CancelToken, DownloadError, FileWorkQueue};
use std::future::Future;
use std::time::{Duration, Instant};
use tokio::task::{JoinError, JoinSet};

pub enum Attempt<T> {
    Complete(T),
    Wait { until: Instant, remaining: Duration },
}

impl<T> Attempt<T> {
    pub fn from_download(result: Result<T, DownloadError>) -> Result<Self, DownloadError> {
        match result {
            Ok(value) => Ok(Self::Complete(value)),
            Err(DownloadError::InitialCooldown {
                until,
                remaining_budget,
            }) => Ok(Self::Wait {
                until,
                remaining: remaining_budget,
            }),
            Err(error) => Err(error),
        }
    }
}

#[derive(Debug)]
pub enum BatchError<E> {
    File(E),
    Cancelled,
    Worker(JoinError),
}

/// Only disjoint final paths belong here. Ordering and publication of overlays,
/// processor outputs and whole instances remain with their respective owners.
pub async fn run<T, E, Fut>(
    count: usize,
    width: usize,
    parent: &CancelToken,
    mut start: impl FnMut(usize, Option<Duration>, CancelToken) -> Fut,
    mut complete: impl FnMut(T),
) -> Result<(), BatchError<E>>
where
    T: Send + 'static,
    E: Send + 'static,
    Fut: Future<Output = Result<Attempt<T>, E>> + Send + 'static,
{
    let token = parent.child();
    let mut pending = FileWorkQueue::new(0..count);
    let mut active = JoinSet::new();
    let width = width.max(1);
    let error = loop {
        if !token.ready().await {
            break BatchError::Cancelled;
        }
        while active.len() < width {
            let Some((index, budget)) = pending.next_ready() else {
                break;
            };
            let work = start(index, budget, token.clone());
            active.spawn(async move { (index, work.await) });
        }
        let wake = pending.next_wakeup().filter(|_| active.len() < width);
        if active.is_empty() && wake.is_none() {
            return Ok(());
        }
        let joined = tokio::select! {
            biased;
            _ = token.wait() => break BatchError::Cancelled,
            item = active.join_next(), if !active.is_empty() => item.expect("nonempty window"),
            _ = async { tokio::time::sleep_until(wake.expect("guarded deadline").into()).await }, if wake.is_some() => continue,
        };
        match joined {
            Ok((_, Ok(Attempt::Complete(value)))) => complete(value),
            Ok((index, Ok(Attempt::Wait { until, remaining }))) => {
                pending.defer(index, until, remaining)
            }
            Ok((_, Err(error))) => break BatchError::File(error),
            Err(error) => break BatchError::Worker(error),
        }
    };
    token.cancel();
    while active.join_next().await.is_some() {}
    Err(error)
}
