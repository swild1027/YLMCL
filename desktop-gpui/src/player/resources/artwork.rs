//! Display-only provider thumbnails. No credentials, project identity or installation
//! authority travel with an image. Cap response bytes, decode dimensions and memory.
use super::*;
use reqwest::{Client, Url};
use std::{
    collections::{HashMap, VecDeque},
    io::Cursor,
    time::Duration,
};
const CAP: usize = 160;
enum Status {
    Loading,
    Ready(Arc<Image>),
    Unavailable,
}
pub(super) struct Gallery {
    rt: Handle,
    client: Result<Client, String>,
    limit: Arc<tokio::sync::Semaphore>,
    items: HashMap<String, Status>,
    order: VecDeque<String>,
}
struct Cache(Entity<Gallery>);
impl Global for Cache {}
pub(super) fn shared(rt: Handle, cx: &mut App) -> Entity<Gallery> {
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
pub(super) fn site(raw: Option<&str>, hosts: &[&str]) -> Option<String> {
    let u = web(raw?)?;
    u.host_str()
        .is_some_and(|h| hosts.contains(&h))
        .then(|| u.to_string())
}
impl Gallery {
    pub(super) fn image(&self, url: Option<&str>, fallback: &Arc<Image>) -> Arc<Image> {
        match url.and_then(|u| self.items.get(u)) {
            Some(Status::Ready(im)) => im.clone(),
            _ => fallback.clone(),
        }
    }
    pub(super) fn want(&mut self, url: Option<&str>, cx: &mut Context<Self>) {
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
        while self.items.len() >= CAP {
            let Some(pos) = self
                .order
                .iter()
                .position(|k| !matches!(self.items.get(k), Some(Status::Loading)))
            else {
                return;
            };
            let k = self.order.remove(pos).unwrap();
            self.items.remove(&k);
        }
        let Ok(client) = self.client.clone() else {
            return;
        };
        let key = raw.to_owned();
        self.order.push_back(key.clone());
        self.items.insert(key.clone(), Status::Loading);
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
            tokio::task::spawn_blocking(move || {
                let reader = image::ImageReader::new(Cursor::new(&buf))
                    .with_guessed_format()
                    .ok()?;
                let (w, h) = reader.into_dimensions().ok()?;
                if w == 0
                    || h == 0
                    || w > 4096
                    || h > 4096
                    || u64::from(w) * u64::from(h) > 4_194_304
                {
                    return None;
                }
                let pic = image::load_from_memory(&buf).ok()?.thumbnail(96, 96);
                let mut out = Cursor::new(vec![]);
                pic.write_to(&mut out, image::ImageFormat::Png).ok()?;
                Some(out.into_inner())
            })
            .await
            .ok()
            .flatten()
        });
        cx.spawn(async move |v, cx| {
            let img = job.await.ok().flatten();
            let _ = v.update(cx, |s, cx| {
                s.items.insert(
                    key,
                    img.map_or(Status::Unavailable, |b| {
                        Status::Ready(Arc::new(Image::from_bytes(ImageFormat::Png, b)))
                    }),
                );
                cx.notify()
            });
        })
        .detach()
    }
}
