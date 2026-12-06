//! Display-only provider thumbnails. No credentials, project identity or installation
//! authority travel with an image. Cap response bytes, decode dimensions and memory.
use gpui_kit::*;
use reqwest::{Client, Url};
use std::sync::Arc;
use std::{
    collections::{HashMap, VecDeque},
    io::{Cursor, Read},
    path::Path,
    time::Duration,
};
use tokio::runtime::Handle;
const CAP: usize = 160;
// The largest project artwork is 72 logical pixels. Keep a 2x thumbnail
// instead of either retaining the original decode or enlarging a 1x icon.
const THUMB_AXIS: u32 = 144;
enum Status {
    Loading,
    Ready(Arc<RenderImage>),
    Unavailable,
}
pub(crate) struct Gallery {
    rt: Handle,
    client: Result<Client, String>,
    limit: Arc<tokio::sync::Semaphore>,
    items: HashMap<String, Status>,
    order: VecDeque<String>,
}
struct Cache(Entity<Gallery>);
impl Global for Cache {}
pub(crate) fn shared(rt: Handle, cx: &mut App) -> Entity<Gallery> {
    if let Some(c) = cx.try_global::<Cache>() {
        return c.0.clone();
    }
    let a = cx.new(|_| Gallery {
        rt,
        client: Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(9))
            .user_agent("YLMCL/desktop (catalog artwork)")
            .build()
            .map_err(|e| e.to_string()),
        limit: Arc::new(tokio::sync::Semaphore::new(4)),
        items: HashMap::new(),
        order: VecDeque::new(),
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
pub(crate) fn site(raw: Option<&str>, hosts: &[&str]) -> Option<String> {
    let u = web(raw?)?;
    u.host_str()
        .is_some_and(|h| hosts.contains(&h))
        .then(|| u.to_string())
}
impl Gallery {
    pub(crate) fn loaded(&self, url: Option<&str>) -> Option<Arc<RenderImage>> {
        match url.and_then(|u| self.items.get(u)) {
            Some(Status::Ready(im)) => Some(im.clone()),
            _ => None,
        }
    }

    pub(crate) fn knows(&self, url: &str) -> bool {
        self.items.contains_key(url)
    }

    pub(crate) fn image(&self, url: Option<&str>, fallback: &Arc<Image>) -> ImageSource {
        match url.and_then(|u| self.items.get(u)) {
            Some(Status::Ready(im)) => im.clone().into(),
            _ => fallback.clone().into(),
        }
    }
    pub(crate) fn want(&mut self, url: Option<&str>, cx: &mut Context<Self>) {
        let Some(raw) = url else { return };
        if self.items.contains_key(raw) {
            return;
        }
        let Some(u) = web(raw) else { return };
        if !u
            .host_str()
            .is_some_and(|h| h == "cdn.modrinth.com" || h.ends_with(".forgecdn.net"))
        {
            return;
        }
        let Ok(client) = self.client.clone() else {
            return;
        };
        let key = raw.to_owned();
        if !self.reserve(&key, cx) {
            return;
        }
        let limit = self.limit.clone();
        let job = self.rt.spawn(async move {
            let _permit = limit.acquire_owned().await.ok()?;
            let mut r = client.get(u).send().await.ok()?.error_for_status().ok()?;
            const MAX: usize = 2 * 1024 * 1024;
            if !r.status().is_success() || r.content_length().is_some_and(|n| n > MAX as u64) {
                return None;
            }
            let mut buf = vec![];
            while let Some(chunk) = r.chunk().await.ok()? {
                if chunk.len() > MAX - buf.len() {
                    return None;
                }
                buf.extend_from_slice(&chunk)
            }
            tokio::task::spawn_blocking(move || decode_thumb(&buf))
                .await
                .ok()
                .flatten()
        });
        self.finish(key, job, cx);
    }

    pub(crate) fn raster_key(digest: &str) -> Option<String> {
        (digest.len() == 40 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| format!("raster:{digest}"))
    }

    pub(crate) fn want_raster(&mut self, data: &Path, digest: &str, cx: &mut Context<Self>) {
        let Some(key) = Self::raster_key(digest) else {
            return;
        };
        if !self.reserve(&key, cx) {
            return;
        }
        let path = data.join("cache/rasters").join(digest);
        let limit = self.limit.clone();
        let job = self.rt.spawn(async move {
            let _permit = limit.acquire_owned().await.ok()?;
            tokio::task::spawn_blocking(move || {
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
                decode_thumb(&bytes)
            })
            .await
            .ok()
            .flatten()
        });
        self.finish(key, job, cx);
    }

    fn reserve(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.items.contains_key(key) {
            return false;
        }
        while self.items.len() >= CAP {
            let Some(pos) = self
                .order
                .iter()
                .position(|k| !matches!(self.items.get(k), Some(Status::Loading)))
            else {
                return false;
            };
            let k = self.order.remove(pos).unwrap();
            if let Some(Status::Ready(image)) = self.items.remove(&k) {
                crate::portrait::retire_image(image, cx);
            }
        }
        self.order.push_back(key.to_owned());
        self.items.insert(key.to_owned(), Status::Loading);
        true
    }

    fn finish(
        &mut self,
        key: String,
        job: tokio::task::JoinHandle<Option<Arc<RenderImage>>>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |v, cx| {
            let img = job.await.ok().flatten();
            let _ = v.update(cx, |s, cx| {
                s.items
                    .insert(key, img.map_or(Status::Unavailable, Status::Ready));
                cx.notify()
            });
        })
        .detach()
    }
}

fn decode_thumb(buf: &[u8]) -> Option<Arc<RenderImage>> {
    let reader = image::ImageReader::new(Cursor::new(buf))
        .with_guessed_format()
        .ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w == 0 || h == 0 || w > 4096 || h > 4096 || u64::from(w) * u64::from(h) > 4_194_304 {
        return None;
    }
    let mut pixels = image::load_from_memory(buf)
        .ok()?
        .thumbnail(THUMB_AXIS, THUMB_AXIS)
        .into_rgba8();
    // GPUI's atlas expects BGRA. Supply an already decoded image so the
    // UI image cache does not decode a second PNG or outlive our bounded cache.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}
