//! A single speculative range for a slow, checksum-bound transfer. The
//! original body remains live until the challenger has actually pulled ahead.
//! Both requests use normal permits. Only the foreground writes to disk.
use super::*;
use bytes::Bytes;
use futures_util::future::BoxFuture;

const SAMPLE: Duration = Duration::from_secs(6);
const TARGET: usize = 96 * 1024;
const MIN_LEFT: u64 = 256 * 1024;
static TRIALS: Semaphore = Semaphore::const_new(2);

pub(super) struct Winner {
    pub index: usize,
    pub response: reqwest::Response,
    pub permit: RequestPermit,
    pub prefix: Bytes,
    from: u64,
    _guard: tokio::sync::SemaphorePermit<'static>,
}

pub(super) struct Race<'a> {
    current: (Instant, u64, Duration),
    size: u64,
    trial: Option<BoxFuture<'a, Option<Winner>>>,
    ready: Option<Winner>,
    ranges: bool,
    trial_start: u64,
    pub index: Option<usize>,
}

impl<'a> Race<'a> {
    pub fn new(size: u64, from: u64, ranges: bool) -> Self {
        Self {
            current: (Instant::now(), from, Duration::ZERO),
            size,
            trial: None,
            ready: None,
            ranges,
            trial_start: 0,
            index: None,
        }
    }

    pub fn can_bridge(&self, at: u64) -> bool {
        at < self.size && self.trial.is_some() && self.trial_start <= at
    }

    pub async fn advance(
        &mut self,
        manager: &'a DownloadManager,
        routes: &'a [(usize, String)],
        token: &Option<CancelToken>,
        at: u64,
        waited: Duration,
        bytes: &'a AtomicU64,
    ) -> Option<Winner> {
        if let Some(future) = self.trial.as_mut() {
            let result = future.await;
            self.trial = None;
            self.ready = result;
        }
        if let Some(winner) = &self.ready {
            // This suffix begins ahead of the original stream. Never stop
            // the original for a gap, even if the second endpoint is faster.
            if at < winner.from {
                return std::future::pending().await;
            }
            let mut winner = self.ready.take()?;
            let overlap = at.checked_sub(winner.from)? as usize;
            if overlap >= winner.prefix.len() / 2 || manager.runtime.limiter.borrow().is_some() {
                return None;
            }
            winner.prefix = winner.prefix.slice(overlap..);
            return Some(winner);
        }
        if self.index.is_some() || self.size.saturating_sub(at) < MIN_LEFT {
            return std::future::pending().await;
        }
        let (start, prev, prior) = self.current;
        let since = Instant::now();
        tokio::time::sleep_until((start + SAMPLE).into()).await;
        let now = Instant::now();
        let elapsed = now.duration_since(start);
        let network = waited + now.duration_since(since);
        self.current = (now, at, network);
        let bps = (at - prev) as f64 / elapsed.as_secs_f64();
        if network.saturating_sub(prior) < elapsed / 2
            || manager.runtime.limiter.borrow().is_some()
            || manager.available_permits() == 0
        {
            return None;
        }
        let lead = lead_bytes(self.size - at, bps, self.ranges)?;
        let (index, route) = manager
            .runtime
            .admission
            .tail_candidates(routes)
            .into_iter()
            .find(|(_, src)| {
                Url::parse(src)
                    .is_ok_and(|url| manager.runtime.health.remaining(&url, now).is_none())
            })?;
        let guard = TRIALS.try_acquire().ok()?;
        self.index = Some(index);
        let size = self.size;
        let token = token.clone();
        let at = at + lead;
        self.trial_start = at;
        let target = TARGET.max(lead as usize * 3 / 4);
        self.trial = Some(Box::pin(async move {
            let fetch = async {
                let url = crate::transport::automatic(Url::parse(&route).ok()?).ok()?;
                let mut transport = manager.clone();
                transport.meter = None;
                let (mut response, permit, ..) = transport
                    .send_file_request(url, at, None, None, &token, RequestClass::Artifact)
                    .await
                    .ok()??;
                let from = match response.status() {
                    StatusCode::PARTIAL_CONTENT
                        if response.headers().get(CONTENT_RANGE)?.to_str().ok()?
                            == format!("bytes {at}-{}/{size}", size - 1) =>
                    {
                        at
                    }
                    StatusCode::OK if lead == 0 && at <= 128 * 1024 => 0,
                    status if !status.is_success() => {
                        manager.response_error(&response, 1);
                        return None;
                    }
                    _ => return None,
                };
                if response.content_length().is_some_and(|n| n != size - from) {
                    return None;
                }
                let mut data = Vec::with_capacity(target + 64 * 1024);
                while data.len() < target + (at - from) as usize {
                    let chunk = response.chunk().await.ok()??;
                    let n = chunk.len() as u64;
                    permit.received(n);
                    bytes.fetch_add(n, Ordering::Relaxed);
                    manager.network_bytes.fetch_add(n, Ordering::Relaxed);
                    manager.limit_network_bytes(n).await;
                    if manager.runtime.limiter.borrow().is_some()
                        || data.len().saturating_add(chunk.len()) > target + 512 * 1024
                    {
                        return None;
                    }
                    data.extend_from_slice(&chunk);
                }
                let prefix = Bytes::from(data).slice((at - from) as usize..);
                Some(Winner {
                    index,
                    response,
                    permit,
                    prefix,
                    from: at,
                    _guard: guard,
                })
            };
            timeout(Duration::from_secs(if lead == 0 { 4 } else { 7 }), fetch)
                .await
                .ok()
                .flatten()
        }));
        None
    }
}

// A nearly stalled body races from the current position. On a sustained,
// moderate single-connection cap, overlap up to four seconds of useful suffix
// with the foreground. Require an advertised range and substantial work left.
fn lead_bytes(left: u64, bps: f64, ranges: bool) -> Option<u64> {
    if bps <= 256. * 1024. && left as f64 >= bps * 20. {
        return Some(0);
    }
    if ranges && left >= 8 * 1024 * 1024 && left as f64 >= bps * 12. && bps <= 2. * 1024. * 1024. {
        return Some(((bps * 4.) as u64).min(4 * 1024 * 1024));
    }
    None
}

#[test]
fn an_extra_request_needs_time_to_pay_for_itself() {
    let large = 32 * 1024 * 1024;
    assert_eq!(lead_bytes(large, 1024., false), Some(0));
    assert_eq!(lead_bytes(large, 1048576., true), Some(4 * 1024 * 1024));
    assert_eq!(lead_bytes(large, 1048576., false), None);
    assert_eq!(lead_bytes(large, 10_000_000., true), None);
    assert_eq!(lead_bytes(1024 * 1024, 200_000., true), None);
}
