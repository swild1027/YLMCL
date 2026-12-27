//! Display-only thumbnails. Network, work queue and resident pixels have separate bounds.
use gpui_kit::*;
use reqwest::{Client, Url};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::runtime::Handle;

use crate::resource_policy::Mode;
const QUEUE_SIZE: usize = 32;
const WORKERS: usize = 4;
// The largest project artwork is 72 logical pixels.
const THUMB_AXIS: u32 = 144;

enum Status {
    Ready {
        image: Arc<RenderImage>,
        bytes: usize,
    },
    Unavailable,
}

enum Input {
    Remote(Url),
    Raster(PathBuf),
}

// Work can outlive a viewport and be shared by another. A ticket also
// distinguishes an old, already dispatched decoder from a new request
// for the same key.
struct Flight {
    explicit: bool,
    owners: HashSet<EntityId>,
    live: Arc<AtomicBool>,
    abort: tokio::task::AbortHandle,
}
impl Drop for Flight {
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
        self.abort.abort();
    }
}

struct Pending {
    key: String,
    input: Input,
    explicit: bool,
    interests: Vec<(EntityId, bool)>,
}

impl Pending {
    fn priority(&self) -> u8 {
        if self.explicit || self.interests.iter().any(|(_, visible)| *visible) {
            2
        } else if self.interests.is_empty() {
            0
        } else {
            1
        }
    }
}

pub(crate) struct Gallery {
    rt: Handle,
    client: Result<Client, String>,
    decoders: Arc<tokio::sync::Semaphore>,
    large_decode: Arc<Mutex<()>>,
    flights: HashMap<String, Flight>,
    inactive: bool,
    items: HashMap<String, Status>,
    order: VecDeque<String>,
    queued: Vec<Pending>,
    running: usize,
    bytes: usize,
    changes: HashSet<String>,
    published: HashSet<String>,
    pinned: HashMap<EntityId, HashSet<String>>,
    limits: (usize, usize),
}

struct Cache(Entity<Gallery>);
impl Global for Cache {}

pub(crate) fn existing(cx: &App) -> Option<Entity<Gallery>> {
    cx.try_global::<Cache>().map(|cache| cache.0.clone())
}

/// A visit can be discarded directly from navigation history. Don't rely
/// on receiving a final viewport event from a destroyed list.
pub(crate) fn for_viewport<T: 'static>(rt: Handle, cx: &mut Context<T>) -> Entity<Gallery> {
    let owner = cx.entity_id();
    let gallery = shared(rt, cx);
    let weak = gallery.downgrade();
    cx.on_release(move |_, cx| {
        let _ = weak.update(cx, |g, _| g.remove_viewport(owner));
    })
    .detach();
    gallery
}

pub(crate) fn shared(rt: Handle, cx: &mut App) -> Entity<Gallery> {
    if let Some(c) = cx.try_global::<Cache>() {
        return c.0.clone();
    }
    let limits = Mode::selected(cx).limits();
    let builder = Client::builder();
    #[cfg(any(test, feature = "headless-ui"))]
    let builder = builder.no_proxy();
    let a = cx.new(|_| Gallery {
        limits,
        pinned: HashMap::new(),
        rt,
        client: builder
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(9))
            .user_agent("YLMCL/desktop (catalog artwork)")
            .build()
            .map_err(|e| e.to_string()),
        decoders: Arc::new(tokio::sync::Semaphore::new(2)),
        large_decode: Default::default(),
        flights: Default::default(),
        inactive: false,
        items: HashMap::new(),
        order: VecDeque::new(),
        queued: Vec::new(),
        running: 0,
        bytes: 0,
        changes: HashSet::new(),
        published: HashSet::new(),
    });
    cx.set_global(Cache(a.clone()));
    a
}

fn web(raw: &str) -> Option<Url> {
    let u = Url::parse(raw).ok()?;
    (u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none())
    .then_some(u)
}

fn remote(raw: &str) -> Option<Url> {
    let u = web(raw)?;
    u.host_str()
        .is_some_and(|h| {
            matches!(
                h,
                "cdn.modrinth.com" | "hangarcdn.papermc.io" | "cdn.technicpack.net"
            ) || h.ends_with(".forgecdn.net")
        })
        .then_some(u)
}

pub(crate) fn site(raw: Option<&str>, hosts: &[&str]) -> Option<String> {
    let u = web(raw?)?;
    u.host_str()
        .is_some_and(|h| hosts.contains(&h))
        .then(|| u.to_string())
}

impl Gallery {
    pub(crate) fn loaded(&self, url: Option<&str>) -> Option<Arc<RenderImage>> {
        match url.and_then(|u| self.items.get(u)) {
            Some(Status::Ready { image, .. }) => Some(image.clone()),
            _ => None,
        }
    }

    pub(crate) fn changed(&self, url: &str) -> bool {
        self.published.contains(url)
    }

    pub(crate) fn knows(&self, url: &str) -> bool {
        self.items.contains_key(url)
            || self.flights.contains_key(url)
            || self.queued.iter().any(|p| p.key == url)
    }

    pub(crate) fn image(&self, url: Option<&str>, fallback: &Arc<Image>) -> ImageSource {
        self.loaded(url)
            .map_or_else(|| fallback.clone().into(), Into::into)
    }

    pub(crate) fn want(&mut self, url: Option<&str>, cx: &mut Context<Self>) {
        if let Some((key, url)) = url.and_then(|key| remote(key).map(|url| (key, url))) {
            self.queue(key, Input::Remote(url), None);
            self.pump(cx);
        }
    }

    pub(crate) fn set_viewport<'a>(
        &mut self,
        owner: EntityId,
        desired: impl IntoIterator<Item = (&'a str, bool)>,
        cx: &mut Context<Self>,
    ) {
        // Replace the viewport atomically. Do not cancel shared rows
        // merely because the list scrolled by one item.
        self.detach_viewport(owner);
        for (key, visible) in desired {
            if let Some(url) = remote(key) {
                if visible {
                    self.pinned.entry(owner).or_default().insert(key.to_owned());
                }
                self.queue(key, Input::Remote(url), Some((owner, visible)));
            }
        }
        self.cancel_orphans();
        self.pump(cx);
    }

    pub(crate) fn remove_viewport(&mut self, owner: EntityId) {
        self.detach_viewport(owner);
        self.cancel_orphans();
    }

    fn cancel_orphans(&mut self) {
        self.flights
            .retain(|_, work| work.explicit || !work.owners.is_empty());
    }

    fn detach_viewport(&mut self, owner: EntityId) {
        self.pinned.remove(&owner);
        for flight in self.flights.values_mut() {
            flight.owners.remove(&owner);
        }
        for work in &mut self.queued {
            work.interests.retain(|(id, _)| *id != owner);
        }
        self.queued.retain(|p| p.priority() > 0);
    }

    pub(crate) fn raster_key(digest: &str) -> Option<String> {
        (digest.len() == 40 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| format!("raster:{digest}"))
    }

    pub(crate) fn want_raster(&mut self, data: &Path, digest: &str, cx: &mut Context<Self>) {
        if let Some(key) = Self::raster_key(digest) {
            self.queue(
                &key,
                Input::Raster(data.join("cache/rasters").join(digest)),
                None,
            );
            self.pump(cx);
        }
    }

    fn queue(&mut self, key: &str, input: Input, interest: Option<(EntityId, bool)>) {
        if self.inactive {
            return;
        }
        if let Some(flight) = self.flights.get_mut(key) {
            if let Some((owner, _)) = interest {
                flight.owners.insert(owner);
            } else {
                flight.explicit = true;
            }
            return;
        }
        if self.items.contains_key(key) {
            if let Some(i) = self.order.iter().position(|k| k == key)
                && let Some(key) = self.order.remove(i)
            {
                self.order.push_back(key);
            }
            return;
        }
        if let Some(p) = self.queued.iter_mut().find(|p| p.key == key) {
            if let Some(interest) = interest {
                if let Some(old) = p.interests.iter_mut().find(|(id, _)| *id == interest.0) {
                    old.1 |= interest.1;
                } else {
                    p.interests.push(interest);
                }
            } else {
                p.explicit = true;
            }
            return;
        }
        let work = Pending {
            key: key.to_owned(),
            input,
            explicit: interest.is_none(),
            interests: interest.into_iter().collect(),
        };
        if self.queued.len() >= QUEUE_SIZE {
            let weakest = self
                .queued
                .iter()
                .enumerate()
                .min_by_key(|(_, p)| p.priority());
            match weakest {
                Some((i, p)) if p.priority() < work.priority() => {
                    self.queued.remove(i);
                }
                _ => return,
            }
        }
        self.queued.push(work);
    }

    fn pump(&mut self, cx: &mut Context<Self>) {
        while self.running < WORKERS {
            let Some((i, _)) = self
                .queued
                .iter()
                .enumerate()
                .max_by_key(|(i, p)| (p.priority(), std::cmp::Reverse(*i)))
            else {
                break;
            };
            let Pending {
                key,
                input,
                explicit,
                interests,
            } = self.queued.remove(i);
            self.running += 1;
            let client = self.client.clone();
            let decoders = self.decoders.clone();
            let large = self.large_decode.clone();
            let ticket = Arc::new(AtomicBool::new(true));
            let live = ticket.clone();
            let job = self.rt.spawn(async move {
                let (remote, local) = match input {
                    Input::Remote(url) => (Some(download(&client.ok()?, url).await?), None),
                    Input::Raster(path) => (None, Some(path)),
                };
                let permit = decoders.acquire_owned().await.ok()?;
                tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    if !live.load(Ordering::Acquire) {
                        return None;
                    }
                    let bytes = remote.or_else(|| read_raster(local?))?;
                    decode_thumb(&bytes, &live, &large)
                })
                .await
                .ok()
                .flatten()
            });
            self.flights.insert(
                key.clone(),
                Flight {
                    explicit,
                    owners: interests.into_iter().map(|(id, _)| id).collect(),
                    live: ticket.clone(),
                    abort: job.abort_handle(),
                },
            );
            cx.spawn(async move |view, cx| {
                let decoded = job.await.ok().flatten();
                let _ = view.update(cx, |s, cx| {
                    s.running -= 1;
                    if ticket.load(Ordering::Acquire) {
                        s.flights.remove(&key);
                        s.finish(key, decoded, cx);
                    }
                    s.pump(cx);
                });
            })
            .detach();
        }
    }

    fn finish(&mut self, key: String, decoded: Option<Arc<RenderImage>>, cx: &mut Context<Self>) {
        let was_pending = !self.changes.is_empty();
        let status = decoded.map_or(Status::Unavailable, |image| {
            let size = image.size(0);
            let bytes = usize::from(size.width) * usize::from(size.height) * 4;
            self.bytes += bytes;
            self.changes.insert(key.clone());
            Status::Ready { image, bytes }
        });
        self.items.insert(key.clone(), status);
        self.order.push_back(key);
        self.trim(|image| crate::portrait::retire_image(image, cx));
        self.publish(was_pending, cx);
    }

    pub(crate) fn resident(&self) -> bool {
        self.bytes > 0 || self.running > 0
    }

    pub(crate) fn budget(
        &mut self,
        mode: Mode,
        inactive: bool,
        clear: bool,
        cx: &mut Context<Self>,
    ) {
        self.inactive = inactive;
        if inactive {
            self.queued.clear();
            self.flights.clear();
            self.pinned.clear();
        }
        let was_pending = !self.changes.is_empty();
        self.limits = if clear { (0, 0) } else { mode.limits() };
        self.trim(|image| crate::portrait::retire_image(image, cx));
        self.publish(was_pending, cx);
    }

    fn trim(&mut self, mut retire: impl FnMut(Arc<RenderImage>)) {
        // A visible row must not enter a fetch/evict loop on a tall display.
        // Scan at most one rotation if the live viewport exceeds its budget.
        for _ in 0..self.order.len() {
            if self.order.len() <= self.limits.0 && self.bytes <= self.limits.1 {
                break;
            }
            let key = self
                .order
                .pop_front()
                .expect("cache order contains resident entries");
            if self.pinned.values().any(|keys| keys.contains(&key)) {
                self.order.push_back(key);
                continue;
            }
            if let Some(Status::Ready { image, bytes }) = self.items.remove(&key) {
                self.bytes -= bytes;
                self.changes.insert(key);
                retire(image);
            }
        }
    }

    fn publish(&mut self, was_pending: bool, cx: &mut Context<Self>) {
        if !was_pending && !self.changes.is_empty() {
            cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(12))
                    .await;
                let _ = view.update(cx, |s, cx| {
                    s.published = std::mem::take(&mut s.changes);
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

async fn download(client: &Client, url: Url) -> Option<Vec<u8>> {
    const MAX: usize = 2 * 1024 * 1024;
    let mut response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > MAX as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX - bytes.len() {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

fn read_raster(path: PathBuf) -> Option<Vec<u8>> {
    const MAX: usize = 4 * 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take((MAX + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    Some(bytes)
}

/// World previews use a single local PNG bounded to 512 square by the
/// service. Reuse the thumbnail decoder without opening a network gallery.
pub(crate) fn world_preview(bytes:&[u8])->Option<Arc<RenderImage>>{
    decode_thumb(bytes,&AtomicBool::new(true),&Mutex::new(()))
}

fn decode_thumb(buf: &[u8], live: &AtomicBool, large: &Mutex<()>) -> Option<Arc<RenderImage>> {
    use image::ImageDecoder;
    if !live.load(Ordering::Acquire) {
        return None;
    }
    let mut reader = image::ImageReader::new(Cursor::new(buf))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || w > 4096 || h > 4096 || u64::from(w) * u64::from(h) > 4_194_304 {
        return None;
    }
    // A 144px thumbnail may require decoding millions of source pixels.
    // Keep small icons parallel, but never overlap two large decodes.
    let _guard =
        if u64::from(w) * u64::from(h) > 1_048_576 || decoder.total_bytes() > 4 * 1024 * 1024 {
            Some(large.lock().unwrap_or_else(|e| e.into_inner()))
        } else {
            None
        };
    if !live.load(Ordering::Acquire) {
        return None;
    }
    let decoded = image::DynamicImage::from_decoder(decoder).ok()?;
    if !live.load(Ordering::Acquire) {
        return None;
    }
    let mut pixels = decoded.thumbnail(THUMB_AXIS, THUMB_AXIS).into_rgba8();
    // GPUI's atlas expects BGRA. Supply an already decoded image so the
    // UI image cache does not decode a second PNG or outlive our bounded cache.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

#[cfg(test)]
mod tests {
    use super::{Gallery, Input, Mode, QUEUE_SIZE};
    use gpui_kit::EntityId;

    fn gallery(rt: &tokio::runtime::Runtime) -> Gallery {
        Gallery {
            rt: rt.handle().clone(),
            client: Err("queue tests never make requests".into()),
            decoders: std::sync::Arc::new(tokio::sync::Semaphore::new(2)),
            large_decode: Default::default(),
            flights: Default::default(),
            inactive: false,
            items: Default::default(),
            order: Default::default(),
            queued: Vec::new(),
            running: 0,
            bytes: 0,
            changes: Default::default(),
            published: Default::default(),
            pinned: Default::default(),
            limits: Mode::Balanced.limits(),
        }
    }

    #[test]
    fn low_budget_keeps_shared_visible_art_and_retires_each_image_once() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut g = gallery(&rt);
        let frame = image::Frame::new(image::RgbaImage::new(2, 2));
        for key in ["shown", "old", "recent"] {
            let image = std::sync::Arc::new(super::RenderImage::new(vec![frame.clone()]));
            g.order.push_back(key.into());
            g.items
                .insert(key.into(), super::Status::Ready { image, bytes: 16 });
            g.bytes += 16;
        }
        let left = EntityId::from(11);
        let right = EntityId::from(12);
        for id in [left, right] {
            g.pinned.entry(id).or_default().insert("shown".into());
        }
        g.limits = (0, 0);
        let mut retired = 0;
        g.trim(|_| retired += 1);
        assert_eq!((retired, g.bytes), (2, 16));
        assert!(g.loaded(Some("shown")).is_some());
        g.remove_viewport(left);
        g.trim(|_| retired += 1);
        assert_eq!((retired, g.bytes), (2, 16));
        g.remove_viewport(right);
        g.trim(|_| retired += 1);
        assert_eq!((retired, g.bytes), (3, 0));
        assert!(g.items.is_empty());
    }

    #[test]
    fn abandoning_a_shared_flight_cancels_only_the_last_ticket() {
        use super::*;
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut g = gallery(&rt);
        let a = EntityId::from(1);
        let b = EntityId::from(2);
        let task = rt.spawn(std::future::pending::<()>());
        let live = Arc::new(AtomicBool::new(true));
        g.flights.insert(
            "same".into(),
            Flight {
                owners: HashSet::from([a]),
                explicit: false,
                live: live.clone(),
                abort: task.abort_handle(),
            },
        );
        g.detach_viewport(a);
        g.queue("same", Input::Raster("unused".into()), Some((a, true)));
        g.cancel_orphans();
        g.queue("same", Input::Raster("unused".into()), Some((b, false)));
        g.remove_viewport(a);
        assert!(live.load(Ordering::Acquire));
        g.remove_viewport(b);
        assert!(!live.load(Ordering::Acquire));
        assert!(rt.block_on(task).unwrap_err().is_cancelled());
        assert!(!g.knows("same"));
        g.queue("same", Input::Raster("unused".into()), Some((b, true)));
        assert!(g.knows("same"));
        assert_eq!(g.queued.len(), 1);
    }

    #[test]
    fn queued_decoder_rechecks_interest_and_bounds_the_thumbnail() {
        use super::*;
        let mut bytes = Cursor::new(Vec::new());
        image::RgbaImage::new(256, 128)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let live = AtomicBool::new(false);
        let lock = Mutex::new(());
        assert!(decode_thumb(bytes.get_ref(), &live, &lock).is_none());
        live.store(true, Ordering::Release);
        let result = decode_thumb(bytes.get_ref(), &live, &lock).unwrap();
        let size = result.size(0);
        assert_eq!(
            (usize::from(size.width), usize::from(size.height)),
            (144, 72)
        );
    }

    #[test]
    fn changing_viewport_does_not_remove_another_views_interests() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut g = gallery(&rt);
        let left = EntityId::from(11);
        let right = EntityId::from(12);
        let input = || Input::Raster("unused".into());
        g.queue("shared", input(), Some((left, true)));
        g.queue("shared", input(), Some((right, false)));
        g.queue("left-only", input(), Some((left, false)));
        assert_eq!(g.queued.len(), 2);
        assert_eq!(g.queued[0].priority(), 2);
        g.remove_viewport(left);
        assert_eq!(g.queued.len(), 1);
        assert_eq!(g.queued[0].key, "shared");
        assert_eq!(g.queued[0].priority(), 1);
        g.remove_viewport(right);
        assert!(g.queued.is_empty());
    }

    #[test]
    fn a_visible_request_can_replace_speculative_work_but_the_queue_stays_bounded() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut g = gallery(&rt);
        let owner = EntityId::from(11);
        let input = || Input::Raster("unused".into());
        for i in 0..QUEUE_SIZE {
            g.queue(&i.to_string(), input(), Some((owner, false)));
        }
        g.queue("visible", input(), Some((owner, true)));
        g.queue("extra speculative", input(), Some((owner, false)));
        assert_eq!(g.queued.len(), QUEUE_SIZE);
        assert!(g.knows("visible"));
        assert!(!g.knows("extra speculative"));
    }
}
