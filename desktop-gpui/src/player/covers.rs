//! Open user artwork only on demand. Each shelf refresh gets fresh tickets:
// an older asynchronous result cannot overwrite a replacement at the same path.
use super::{Row, image_format};
use crate::resource_policy::{DECODERS, LARGE_IMAGE, Mode};
use gpui_kit::{App, Asset, Global, Image, ImageSource, RenderImage};
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
    },
};
use ylmcl_app::AppService;

pub(crate) struct Cover {
    ticket: u64,
    service: Weak<AppService>,
    id: String,
    path: PathBuf,
}
impl Cover {
    pub(super) fn new(service: &Arc<AppService>, id: &str, path: PathBuf) -> Arc<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Arc::new(Self {
            ticket: NEXT.fetch_add(1, Ordering::Relaxed),
            service: Arc::downgrade(service),
            id: id.to_owned(),
            path,
        })
    }
}
impl Hash for Cover {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.ticket);
    }
}

impl Asset for Cover {
    type Source = Arc<Cover>;
    type Output = Option<Arc<RenderImage>>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            // Wait asynchronously before allocating the input or decoder.
            let _permit = DECODERS.acquire().await.ok()?;
            let bytes = source
                .service
                .upgrade()?
                .read_version_cover(&source.id, &source.path)
                .ok()?;
            let format = image_format(&bytes)?;
            let (w, h) = image::ImageReader::new(std::io::Cursor::new(&bytes))
                .with_guessed_format()
                .ok()?
                .into_dimensions()
                .ok()?;
            let pixels = u64::from(w) * u64::from(h);
            if pixels == 0 {
                return None;
            }
            let _large =
                (pixels > 1_048_576).then(|| LARGE_IMAGE.lock().unwrap_or_else(|e| e.into_inner()));
            let image = Image::from_bytes(format, bytes).into_icon();
            let frame = image.decode_for_element(renderer, true).ok()?;
            Some(share_pixels(frame))
        }
    }
}

// Only share the resulting thumbnail after each caller has independently
// passed the service checks. A weak index never owns pixels or source files.
fn share_pixels(image: Arc<RenderImage>) -> Arc<RenderImage> {
    use std::sync::{LazyLock, Mutex};
    static INDEX: LazyLock<Mutex<HashMap<u64, Weak<RenderImage>>>> =
        LazyLock::new(Default::default);
    let Some(pixels) = image.frame_buffer(0) else {
        return image;
    };
    let key = gpui_kit::hash(&(pixels.dimensions(), pixels.as_raw()));
    let mut index = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(other) = index.get(&key).and_then(Weak::upgrade)
        && other.frame_buffer(0) == Some(pixels)
    {
        return other;
    }
    let limit = Mode::Performance.limits().0;
    if index.len() >= limit {
        index.retain(|_, entry| entry.strong_count() != 0);
    }
    if index.len() < limit {
        index.insert(key, Arc::downgrade(&image));
    }
    image
}

impl Row {
    pub(crate) fn artwork(&self) -> ImageSource {
        let fallback = self.art.clone();
        let Some(source) = self.cover.clone() else {
            return fallback.into();
        };
        ImageSource::Custom(Arc::new(move |window, cx| {
            let frame = window.use_asset::<Cover>(&source, cx);
            let bytes = match &frame {
                Some(Some(img)) => img.as_bytes(0).map_or(0, <[u8]>::len),
                Some(None) => 0,
                None => 256 * 256 * 4,
            };
            Recent::touch(&source, bytes, cx);
            match frame {
                Some(Some(image)) => Some(Ok(image)),
                Some(None) | None => fallback.clone().use_render_image(window, cx).map(Ok),
            }
        }))
    }
}

// Aggregate all requests from one draw before evicting. This protects a tall
// viewport even when it alone exceeds the warm-cache allowance.
#[derive(Default)]
struct Recent {
    items: HashMap<u64, (Arc<Cover>, usize, u64)>,
    draw: u64,
    queued: bool,
    dirty: bool,
    allowance: Option<(usize, usize)>,
}
impl Global for Recent {}
impl Recent {
    fn touch(source: &Arc<Cover>, bytes: usize, cx: &mut App) {
        let recent = cx.default_global::<Self>();
        let entry = recent.items.entry(source.ticket).or_insert_with(|| {
            recent.dirty = true;
            (source.clone(), bytes, recent.draw)
        });
        recent.dirty |= entry.1 != bytes || entry.2 + 1 < recent.draw;
        entry.1 = bytes;
        entry.2 = recent.draw;
        if !recent.queued {
            recent.queued = true;
            cx.defer(|cx| {
                let limits = Mode::selected(cx).limits();
                let cache = cx.global_mut::<Self>();
                cache.queued = false;
                let visible = cache.draw;
                cache.draw += 1;
                if !std::mem::take(&mut cache.dirty) {
                    return;
                }
                let retired = cache.trim(cache.allowance.unwrap_or(limits), Some(visible));
                retire(retired, cx);
            });
        }
    }

    fn trim(&mut self, (entries, budget): (usize, usize), visible: Option<u64>) -> Vec<Arc<Cover>> {
        let mut retired = vec![];
        // Completed records no longer held by any row or history entry
        // should not displace recently used records from a refreshed shelf.
        self.items.retain(|_, (source, _, _)| {
            if Arc::strong_count(source) == 1 {
                retired.push(source.clone());
                return false;
            }
            true
        });
        let mut bytes: usize = self.items.values().map(|e| e.1).sum();
        if bytes <= budget && self.items.len() <= entries {
            return retired;
        }
        let mut cold: Vec<_> = self
            .items
            .iter()
            .filter(|(_, v)| Some(v.2) != visible)
            .map(|(&key, v)| (v.2, key))
            .collect();
        cold.sort_unstable();
        for (_, key) in cold {
            if bytes <= budget && self.items.len() <= entries {
                break;
            }
            if let Some((source, cost, _)) = self.items.remove(&key) {
                bytes -= cost;
                retired.push(source);
            }
        }
        retired
    }
}
fn retire(old: Vec<Arc<Cover>>, cx: &mut App) {
    for source in old {
        if let Some(Some(frame)) = cx.take_cached_asset::<Cover>(&source) {
            crate::portrait::retire_image(frame, cx);
        }
    }
}
pub(crate) fn budget(cx: &mut App, limits: (usize, usize), parked: bool) {
    let cache = cx.default_global::<Recent>();
    cache.allowance = Some(limits);
    let visible = if parked {
        None
    } else if cache.queued {
        Some(cache.draw)
    } else {
        cache.draw.checked_sub(1)
    };
    let retired = cache.trim(limits, visible);
    retire(retired, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ylmcl_app::AppConfig;
    use ylmcl_contract::CreateInstanceRequest;

    #[test]
    fn trim_keeps_the_draw_and_obeys_both_limits() {
        let app = Arc::new(AppService::new(AppConfig::default()).unwrap());
        let source = |id: &str| Cover::new(&app, id, PathBuf::from("ignored"));
        let a = source("a");
        let b = source("b");
        let c = source("c");
        let mut cache = Recent::default();
        for (i, source) in [&a, &b, &c].into_iter().enumerate() {
            cache
                .items
                .insert(source.ticket, (source.clone(), 8, i as u64));
        }
        assert_eq!(cache.trim((2, 30), Some(2))[0].ticket, a.ticket);
        assert_eq!(cache.trim((2, 0), Some(2))[0].ticket, b.ticket);
        assert!(cache.items.contains_key(&c.ticket));
        assert_eq!(cache.trim((0, 0), None).len(), 1);
    }

    #[gpui_kit::test]
    fn only_requested_rows_load_and_a_refresh_cannot_reuse_the_wrong_cover(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let app = Arc::new(
            AppService::new(AppConfig {
                data_dir: Some(dir.path().into()),
                ..Default::default()
            })
            .unwrap(),
        );
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        for i in 0..12 {
            let game = app
                .create_instance(CreateInstanceRequest::new(format!("Test {i}"), "1.20.1"))
                .unwrap();
            let path = dir
                .path()
                .join("instances")
                .join(game.id)
                .join("pack-cover.png");
            image::RgbaImage::from_pixel(33, 22, image::Rgba([33, 65, 90, 255]))
                .save(&path)
                .unwrap();
        }
        let shelf = rt
            .block_on(crate::player::shelf(app.clone(), None, None))
            .unwrap();
        let first = shelf.rows[0].cover.as_ref().unwrap();
        let second = shelf.rows[1].cover.as_ref().unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            assert!(
                shelf
                    .rows
                    .iter()
                    .all(|r| !cx.has_asset::<Cover>(r.cover.as_ref().unwrap()))
            );
            cx.fetch_asset::<Cover>(first);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let image = cx.fetch_asset::<Cover>(first).unwrap().unwrap();
            assert_eq!(image.frame_buffer(0).unwrap().dimensions(), (33, 22));
            assert!(
                shelf.rows[1..]
                    .iter()
                    .all(|r| !cx.has_asset::<Cover>(r.cover.as_ref().unwrap()))
            );
        });
        cx.update(|cx| {
            cx.fetch_asset::<Cover>(second);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let a = cx.fetch_asset::<Cover>(first).unwrap().unwrap();
            let b = cx.fetch_asset::<Cover>(second).unwrap().unwrap();
            assert!(Arc::ptr_eq(&a, &b));
        });
        image::RgbaImage::new(6, 7).save(&first.path).unwrap();
        let again = rt
            .block_on(crate::player::shelf(
                app.clone(),
                None,
                Some(shelf.rows.clone()),
            ))
            .unwrap();
        let changed = again
            .rows
            .iter()
            .find(|row| row.instance.id == first.id)
            .unwrap()
            .cover
            .as_ref()
            .unwrap();
        assert_ne!(changed.ticket, first.ticket);
        cx.update(|cx| {
            cx.fetch_asset::<Cover>(changed);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let image = cx.fetch_asset::<Cover>(changed).unwrap().unwrap();
            assert_eq!(image.frame_buffer(0).unwrap().dimensions(), (6, 7));
        });
    }
}
