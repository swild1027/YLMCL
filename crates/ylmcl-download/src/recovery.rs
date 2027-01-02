//! Recovery is opt-in for live jobs. A parked batch owns only indices and
//! origin state. No connection, part writer or per-blob claim survives a wait.
use crate::{CancelToken, DownloadError, DownloadManager};
use reqwest::Url;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{watch, OwnedSemaphorePermit, Semaphore};

static PROBES: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(2)));
static NETWORK: LazyLock<watch::Sender<Instant>> =
    LazyLock::new(|| watch::channel(Instant::now()).0);

/// A connectivity change is a hint, never evidence of a successful transfer.
pub fn network_changed() {
    NETWORK.send_replace(Instant::now());
}

#[derive(Clone, Debug)]
pub struct NetworkWait {
    pub host: String,
    pub file: Option<String>,
    pub until: Option<Instant>,
    pub server: bool,
    pub files: usize,
}

#[derive(Debug)]
pub(crate) struct Control {
    wake: watch::Sender<()>,
    probes: Mutex<Vec<std::sync::Weak<Probe>>>,
    visible: Mutex<HashMap<usize, NetworkWait>>,
}
impl Default for Control {
    fn default() -> Self {
        Self {
            wake: watch::channel(()).0,
            visible: Default::default(),
            probes: Default::default(),
        }
    }
}
impl Control {
    pub fn pause(&self) {
        for probe in self
            .probes
            .lock()
            .unwrap()
            .drain(..)
            .filter_map(|p| p.upgrade())
        {
            probe.release(true);
        }
    }
    pub fn status(&self) -> Option<NetworkWait> {
        let rows = self.visible.lock().unwrap();
        let mut first = rows
            .values()
            .min_by_key(|v| (v.until.is_none(), v.until))?
            .clone();
        first.files = rows.values().map(|v| v.files).sum();
        Some(first)
    }
    pub fn nudge(&self) -> bool {
        if !self
            .visible
            .lock()
            .unwrap()
            .values()
            .any(|w| !w.server && w.until.is_some())
        {
            return false;
        }
        self.wake.send_replace(());
        true
    }
}

#[derive(Default, Clone, Copy, Debug)]
struct Window {
    recovered: u64,
    level: usize,
    next: Option<Instant>,
    last: Option<Instant>,
    hard: Option<Instant>,
    busy: bool,
}

#[derive(Debug)]
pub(crate) struct Site(watch::Sender<Window>);
impl Site {
    pub fn new(hard: Option<Instant>) -> Self {
        Self(
            watch::channel(Window {
                hard,
                ..Default::default()
            })
            .0,
        )
    }
    pub fn succeeded(&self) {
        self.0.send_if_modified(|w| {
            if w.next.is_none() && !w.busy {
                return false;
            }
            w.recovered = w.recovered.wrapping_add(1);
            w.next = None;
            w.level = 0;
            w.busy = false;
            w.last = None;
            true
        });
    }
    pub fn defer(&self, deadline: Option<Instant>) {
        self.0.send_modify(|w| w.hard = deadline);
    }
    fn ticket(self: &Arc<Self>, url: Url) -> RetryTicket {
        let now = Instant::now();
        let mut generation = 0;
        self.0.send_if_modified(|w| {
            generation = w.recovered;
            if w.next.is_some() {
                return false;
            }
            w.next = Some(w.hard.filter(|v| *v > now).unwrap_or(now + backoff(0)));
            true
        });
        RetryTicket {
            site: self.clone(),
            origin: url.origin().ascii_serialization(),
            host: url.host_str().unwrap_or_default().to_owned(),
            generation,
        }
    }
}

fn backoff(level: usize) -> Duration {
    use std::hash::BuildHasher;
    const SCHEDULE: [u64; 5] = [3, 7, 15, 30, 60];
    let millis = SCHEDULE[level.min(SCHEDULE.len() - 1)] * 1000;
    // Spread out clients recovering after a common outage. Never shorten a
    // server deadline, which is compared separately at admission.
    Duration::from_millis(
        millis - std::collections::hash_map::RandomState::new().hash_one(level) % (millis / 12),
    )
}

#[derive(Debug)]
pub(crate) struct Probe {
    site: Arc<Site>,
    generation: u64,
    pub at: Instant,
    slot: Mutex<Option<OwnedSemaphorePermit>>,
}
impl Probe {
    pub fn revoked(&self) -> bool {
        self.slot.lock().unwrap().is_none()
    }
    fn release(&self, paused: bool) {
        let Some(_slot) = self.slot.lock().unwrap().take() else {
            return;
        };
        self.site.0.send_if_modified(|w| {
            if w.recovered != self.generation {
                return false;
            }
            w.busy = false;
            if paused {
                w.next = Some(Instant::now());
                return true;
            }
            w.level = w.level.saturating_add(1);
            w.next = Some(Instant::now() + backoff(w.level));
            true
        });
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.release(false)
    }
}

pub struct RetryTicket {
    site: Arc<Site>,
    origin: String,
    host: String,
    generation: u64,
}

fn io_cause(error: &reqwest::Error) -> Option<std::io::ErrorKind> {
    use std::error::Error;
    let mut cause = error.source();
    while let Some(e) = cause {
        if let Some(io) = e.downcast_ref::<std::io::Error>() {
            if io.kind() != std::io::ErrorKind::Other {
                return Some(io.kind());
            }
        }
        cause = e.source();
    }
    None
}

pub(crate) fn premature_eof(error: &reqwest::Error) -> bool {
    io_cause(error) == Some(std::io::ErrorKind::UnexpectedEof)
}
fn interrupted(error: &reqwest::Error) -> bool {
    use std::io::ErrorKind::*;
    match io_cause(error) {
        Some(InvalidData | InvalidInput | PermissionDenied) => false,
        Some(ConnectionAborted | ConnectionReset | BrokenPipe | TimedOut) => true,
        _ => error.is_timeout() || error.is_connect(),
    }
}

impl DownloadManager {
    // Run outside the per-key cache claim. Batch callers park in their
    // scheduler instead so unrelated files can immediately take the slot.
    pub(crate) async fn retry_file<T, F: std::future::Future<Output = Result<T, DownloadError>>>(
        &self,
        options: crate::DownloadOptions,
        mut fetch: impl FnMut(crate::DownloadOptions) -> F,
    ) -> Result<T, DownloadError> {
        let Some(token) = options
            .cancel
            .as_ref()
            .filter(|t| t.recovery_enabled() && !options.defer_initial_cooldown)
        else {
            return fetch(options).await;
        };
        let mut queue = RecoveryQueue::default();
        let mut next = options.clone();
        loop {
            let error = match fetch(next).await {
                Ok(value) => return Ok(value),
                Err(error) => error,
            };
            let Some(ticket) = self.recovery_ticket(token, &error) else {
                return Err(error);
            };
            queue.park(0, ticket);
            let abort = self.abort_handle();
            let action = tokio::select! {
                _=abort.wait()=>return Err(DownloadError::CircuitOpen{url:"download".into()}),
                action=queue.next(token)=>action,
            };
            let Some((_, probe)) = action else {
                return Err(DownloadError::Cancelled {
                    url: "download".into(),
                });
            };
            next = options.clone();
            next.cancel = Some(probe);
        }
    }

    /// Do not infer eligibility from a translated error or retry malformed
    /// input, a rejected hash, an authentication failure or a storage error.
    pub fn recovery_ticket(
        &self,
        token: &CancelToken,
        error: &DownloadError,
    ) -> Option<RetryTicket> {
        if !token.recovery_enabled() || token.is_cancelled() || self.abort_handle().is_aborted() {
            return None;
        }
        let now = Instant::now();
        let url = match error {
            DownloadError::Http { url, source } if interrupted(source) => Url::parse(url).ok()?,
            DownloadError::NetworkTimeout { url, .. }
            | DownloadError::InterruptedBody { url, .. }
            | DownloadError::Status {
                url,
                status: 408 | 429 | 500 | 502 | 503 | 504,
                ..
            } => Url::parse(url).ok()?,
            DownloadError::AllSourcesCooling {
                sources,
                retry_after: Some(_),
            } => sources
                .iter()
                .filter_map(|s| Url::parse(s).ok())
                .min_by_key(|url| {
                    self.health()
                        .server_wait(&url.origin().ascii_serialization(), now)
                        .unwrap_or_default()
                })?,
            _ => return None,
        };
        url.host_str()?;
        Some(self.health().site(&url).ticket(url))
    }
}

struct Group {
    ticket: RetryTicket,
    indices: VecDeque<(usize, Option<String>)>,
}
#[derive(Default)]
pub struct RecoveryQueue(HashMap<String, Group>);

struct Visible<'a>(&'a Control, usize);
impl Drop for Visible<'_> {
    fn drop(&mut self) {
        self.0.visible.lock().unwrap().remove(&self.1);
    }
}

impl RecoveryQueue {
    pub fn park(&mut self, index: usize, ticket: RetryTicket) {
        self.park_named(index, ticket, None)
    }
    pub fn park_named(
        &mut self,
        index: usize,
        ticket: RetryTicket,
        file: Option<&std::path::Path>,
    ) {
        let name = file.and_then(std::path::Path::file_name).map(|s| {
            s.to_string_lossy()
                .chars()
                .filter(|c| !c.is_control())
                .take(100)
                .collect()
        });
        let group = self
            .0
            .entry(ticket.origin.clone())
            .or_insert_with(|| Group {
                ticket,
                indices: VecDeque::new(),
            });
        group.indices.push_back((index, name));
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Return a single real file as a probe, or release a group after a
    /// successful transfer. Callers drop the returned token before waiting again.
    pub async fn next(&mut self, token: &CancelToken) -> Option<(Vec<usize>, CancelToken)> {
        let control = token.recovery_control()?;
        let key = self as *const Self as usize;
        let _visible = Visible(control, key);
        let mut manual = control.wake.subscribe();
        let mut network = NETWORK.subscribe();
        // A single Windows notification has one timestamp for every job.
        // Another waiter's probe can consume it before this task is scheduled.
        let mut hint = None;
        loop {
            if self.is_empty() || !token.ready().await {
                return None;
            }
            let now = Instant::now();
            let mut earliest = None;
            let mut changes = futures_util::stream::FuturesUnordered::new();
            let mut free = None;
            for (origin, group) in &self.0 {
                let mut events = group.ticket.site.0.subscribe();
                let w = *events.borrow_and_update();
                let hard = w.hard.filter(|v| *v > now);
                if hard.is_none() && w.recovered != group.ticket.generation {
                    free = Some(origin.clone());
                    break;
                }
                changes.push(async move {
                    let _ = events.changed().await;
                });
                if w.busy {
                    continue;
                }
                let mut due = if hint > w.last {
                    now
                } else {
                    w.next.unwrap_or(now)
                };
                if let Some(last) = w.last {
                    due = due.max(last + Duration::from_secs(2));
                }
                if let Some(limit) = hard {
                    due = due.max(limit);
                }
                if earliest.as_ref().is_none_or(|(time, _, _)| due < *time) {
                    earliest = Some((due, origin.clone(), hard.is_some()));
                }
            }
            if let Some(origin) = free {
                return Some((
                    self.0
                        .remove(&origin)?
                        .indices
                        .into_iter()
                        .map(|(index, _)| index)
                        .collect(),
                    token.clone(),
                ));
            }
            let origin = earliest
                .as_ref()
                .map(|(_, name, _)| name)
                .or_else(|| self.0.keys().next())?
                .clone();
            let group = &self.0[&origin];
            let status = NetworkWait {
                file: group.indices.front()?.1.clone(),
                host: group.ticket.host.clone(),
                until: earliest.as_ref().map(|e| e.0),
                server: earliest.as_ref().is_some_and(|e| e.2),
                files: self.0.values().map(|g| g.indices.len()).sum(),
            };
            control.visible.lock().unwrap().insert(key, status);
            use futures_util::StreamExt;
            let slot = tokio::select! {
                biased;
                _ = token.wait()=>return None,
                _ = token.paused()=>continue,
                _ = changes.next()=>continue,
                _ = manual.changed()=>{hint=Some(Instant::now());continue;}
                _ = network.changed()=>{hint=Some(*network.borrow_and_update());continue;}
                slot = async {
                    if let Some((due,..))=&earliest{
                        tokio::time::sleep_until((*due).into()).await;
                    }else{
                        std::future::pending::<()>().await;
                    }
                    PROBES.clone().acquire_owned().await
                }=>slot.ok()?,
            };
            let now = Instant::now();
            let site = group.ticket.site.clone();
            let generation = group.ticket.generation;
            if !site.0.send_if_modified(|w| {
                if w.busy
                    || w.recovered != generation
                    || w.hard.is_some_and(|v| v > now)
                    || w.last
                        .is_some_and(|v| now.saturating_duration_since(v) < Duration::from_secs(2))
                    || (hint <= w.last && w.next.is_some_and(|v| v > now))
                {
                    return false;
                }
                w.busy = true;
                w.last = Some(now);
                true
            }) {
                continue;
            }
            let probe = Arc::new(Probe {
                site,
                generation,
                at: now,
                slot: Mutex::new(Some(slot)),
            });
            {
                let mut probes = control.probes.lock().unwrap();
                probes.retain(|p| p.strong_count() > 0);
                probes.push(Arc::downgrade(&probe));
            }
            if token.is_paused() {
                probe.release(true);
                continue;
            }
            let group = self.0.get_mut(&origin)?;
            let (index, _) = group.indices.pop_front()?;
            if group.indices.is_empty() {
                self.0.remove(&origin);
            }
            return Some((vec![index], token.with_probe(probe)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_transient_errors_on_live_required_work_recover() {
        let download = DownloadManager::new(Default::default()).unwrap();
        let token = CancelToken::default();
        let failure = |status| DownloadError::Status {
            url: "https://example.org/a".into(),
            attempts: 3,
            status,
            retry_after: None,
        };
        assert!(download.recovery_ticket(&token, &failure(503)).is_none());
        token.enable_recovery();
        for status in [400, 401, 403, 404, 410, 416, 501, 505] {
            assert!(download.recovery_ticket(&token, &failure(status)).is_none());
        }
        for status in [408, 429, 500, 502, 503, 504] {
            assert!(download.recovery_ticket(&token, &failure(status)).is_some());
            assert!(download
                .recovery_ticket(&token.bounded(), &failure(status))
                .is_none());
        }
        token.cancel();
        assert!(download.recovery_ticket(&token, &failure(503)).is_none());
        assert!((Duration::from_secs(55)..=Duration::from_secs(60)).contains(&backoff(usize::MAX)));
    }

    #[tokio::test]
    async fn pausing_during_a_probe_yields_its_slot_and_does_not_reset_a_newer_probe() {
        let token = CancelToken::default();
        token.enable_recovery();
        let site = Arc::new(Site::new(None));
        let mut pending = RecoveryQueue::default();
        for i in 0..3 {
            pending.park(i, site.ticket(Url::parse("https://example.org/a").unwrap()));
        }
        site.0.send_modify(|w| w.next = Some(Instant::now()));
        let (first, probe) = pending.next(&token).await.unwrap();
        assert_eq!(first, [0]);
        token.set_paused(true);
        assert!(token
            .recovery_control()
            .unwrap()
            .probes
            .lock()
            .unwrap()
            .is_empty());
        assert!(!site.0.borrow().busy);
        token.set_paused(false);
        site.0.send_modify(|w| w.last = None);
        let (second, active) = pending.next(&token).await.unwrap();
        drop(probe);
        assert_eq!(second, [1]);
        assert!(site.0.borrow().busy);
        site.succeeded();
        drop(active);
        let (rest, normal) = pending.next(&token).await.unwrap();
        assert_eq!(rest, [2]);
        assert!(normal.recovery_enabled() && !site.0.borrow().busy && pending.is_empty());
    }
}
