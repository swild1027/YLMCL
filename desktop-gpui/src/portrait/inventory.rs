//! Orthographic inventory view. Windows keeps the mesh on the compositor.
//! A CPU raster is retained for non-Windows, fallback and a frozen poster
//! behind an open account panel. No GPU readback on the input path.
use super::{
    gpu::FrameSpec,
    mesh::{self, Camera, Vertex},
    skin::Skin,
};
use gpui_kit::RenderImage;
use std::sync::Arc;

#[cfg(all(test, windows))]
mod wardrobe_probe;
#[derive(Default)]
pub struct Surface {
    #[cfg(windows)]
    native: Option<super::native::Preview>,
    skin: Option<Arc<Skin>>,
    spec: Option<FrameSpec>,
    image: Option<Arc<RenderImage>>,
    depth: Vec<f32>,
    changed_at: Option<std::time::Instant>,
    #[cfg(all(windows, feature = "ui-replay"))]
    rendered: u64,
}
impl Surface {
    /// Coast only while the cursor is moving. The foreground poll wakes a
    /// stopped animation; the display, not a coarse timer, paces the sweep.
    #[cfg(windows)]
    pub fn moving(&self) -> bool {
        self.changed_at
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(40))
    }
    #[cfg(all(windows, feature = "ui-replay"))]
    pub(super) fn probe(&self) -> serde_json::Value {
        let Some(FrameSpec {
            camera: Camera::Inventory(p),
            width,
            height,
            ..
        }) = self.spec
        else {
            return serde_json::Value::Null;
        };
        serde_json::json!({"body":p.body,"head":p.head,"nod":p.nod,"pitch":p.pitch,
            "width":width,"height":height,"renders":self.rendered,
            "backend":if self.image.is_some(){"raster"}else{"native"}})
    }
    pub fn cached(&self) -> bool {
        self.spec.is_some()
    }
    pub fn poster(&self) -> Option<Arc<RenderImage>> {
        if let Some(im) = self.current() {
            return Some(im);
        }
        let mut still = Self::default();
        still.update(self.skin.as_ref()?, self.spec?).ok()?;
        still.current()
    }
    #[cfg(windows)]
    pub(super) fn native_frame(
        &mut self,
        skin: &Arc<Skin>,
        spec: FrameSpec,
        view: &gpui_kit::WeakEntity<super::Portrait>,
        cx: &mut gpui_kit::App,
    ) -> Option<Arc<super::native_mesh::NativeMeshFrame>> {
        use super::{native, native_mesh::NativeMeshSession};
        if !native::enabled()
            || self.image.is_some()
            || !(1..=4096).contains(&spec.width)
            || !(1..=4096).contains(&spec.height)
        {
            return None;
        }
        let renderer = self.native.get_or_insert_with(|| {
            let (failure, signal) = tokio::sync::oneshot::channel();
            let session = Arc::new(NativeMeshSession::new(move || {
                let _ = failure.send(());
            }));
            let who = Arc::downgrade(&session);
            let owner = view.clone();
            cx.spawn(async move |cx| {
                if signal.await.is_ok()
                    && let Some(who) = who.upgrade()
                {
                    let _ = owner.update(cx, |s, cx| {
                        if s.visible
                            && !s.wardrobe
                            && s.inventory
                                .borrow()
                                .native
                                .as_ref()
                                .is_some_and(|n| n.owns(&who))
                        {
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
            native::Preview::new(session)
        });
        if renderer.failed() {
            return None;
        }
        if self.spec != Some(spec) || self.skin.as_ref().is_none_or(|s| !Arc::ptr_eq(s, skin)) {
            renderer.prepare(skin.clone(), spec);
            self.skin = Some(skin.clone());
            self.spec = Some(spec);
            self.changed_at = Some(std::time::Instant::now());
            #[cfg(feature = "ui-replay")]
            {
                self.rendered += 1;
            }
        }
        renderer.frame()
    }
    pub fn current(&self) -> Option<Arc<RenderImage>> {
        self.image.clone()
    }
    pub fn release(&mut self) -> Option<Arc<RenderImage>> {
        let image = self.image.take();
        *self = Self::default();
        image
    }
    pub fn update(
        &mut self,
        skin: &Arc<Skin>,
        spec: FrameSpec,
    ) -> Result<Option<Arc<RenderImage>>, String> {
        if self.image.is_some()
            && self.spec == Some(spec)
            && self.skin.as_ref().is_some_and(|s| Arc::ptr_eq(s, skin))
        {
            return Ok(None);
        }
        let Camera::Inventory(_) = spec.camera else {
            return Err("物品栏视角无效".into());
        };
        let (w, h) = (spec.width as usize, spec.height as usize);
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            return Err("人物预览尺寸超过范围".into());
        }
        let mesh = mesh::vertices(skin.slim, spec.layers, spec.camera, w as f32 / h as f32);
        let mut color = vec![0u8; w * h * 4];
        self.depth.resize(w * h, 1.);
        self.depth.fill(1.);
        for tri in mesh.as_chunks::<3>().0 {
            triangle(tri, &mut color, &mut self.depth, skin.pixels.as_raw(), w, h)
        }
        let image = image::RgbaImage::from_raw(spec.width, spec.height, color)
            .expect("one BGRA sample per pixel");
        self.changed_at = Some(std::time::Instant::now());
        self.spec = Some(spec);
        #[cfg(all(windows, feature = "ui-replay"))]
        {
            self.rendered += 1;
        }
        self.skin = Some(skin.clone());
        Ok(self
            .image
            .replace(Arc::new(RenderImage::new(vec![image::Frame::new(image)]))))
    }
}
#[derive(Clone, Copy)]
struct Point {
    x: i64,
    y: i64,
}
fn edge(a: Point, b: Point, p: Point) -> i64 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}
fn include(a: Point, b: Point) -> i64 {
    if b.y < a.y || b.y == a.y && b.x > a.x {
        0
    } else {
        1
    }
}
fn sample(v: &Vertex, w: usize, h: usize) -> Point {
    Point {
        x: ((v.clip[0] * 0.5 + 0.5) * w as f32 * 256.).round() as i64,
        y: ((0.5 - v.clip[1] * 0.5) * h as f32 * 256.).round() as i64,
    }
}
fn triangle(tri: &[Vertex], color: &mut [u8], depth: &mut [f32], atlas: &[u8], w: usize, h: usize) {
    let (a, mut b, mut c) = (&tri[0], &tri[1], &tri[2]);
    let (p, mut q, mut r) = (sample(a, w, h), sample(b, w, h), sample(c, w, h));
    let mut area = edge(p, q, r);
    if area == 0 {
        return;
    }
    if area < 0 {
        std::mem::swap(&mut b, &mut c);
        std::mem::swap(&mut q, &mut r);
        area = -area;
    }
    let x0 = ((p.x.min(q.x).min(r.x) + 127).div_euclid(256)).clamp(0, w as i64);
    let x1 = ((p.x.max(q.x).max(r.x) - 128).div_euclid(256) + 1).clamp(0, w as i64);
    let y0 = ((p.y.min(q.y).min(r.y) + 127).div_euclid(256)).clamp(0, h as i64);
    let y1 = ((p.y.max(q.y).max(r.y) - 128).div_euclid(256) + 1).clamp(0, h as i64);
    // Top-left fill and subpixel coverage match the native GPU convention;
    // no downsampling, alpha flattening or pose quantization.
    let origin = Point {
        x: x0 * 256 + 128,
        y: y0 * 256 + 128,
    };
    let (mut wa, mut wb, mut wc) = (edge(q, r, origin), edge(r, p, origin), edge(p, q, origin));
    let (ia, ib, ic) = (include(q, r), include(r, p), include(p, q));
    let (ax, bx, cx) = ((q.y - r.y) * 256, (r.y - p.y) * 256, (p.y - q.y) * 256);
    let inv = 1. / area as f32;
    let light = a.tint[0];
    for y in y0..y1 {
        let (mut i, mut j, mut k) = (wa, wb, wc);
        for x in x0..x1 {
            if i >= ia && j >= ib && k >= ic {
                let (u, v) = (j as f32 * inv, k as f32 * inv);
                let z = a.clip[2] + u * (b.clip[2] - a.clip[2]) + v * (c.clip[2] - a.clip[2]);
                let index = y as usize * w + x as usize;
                if z < depth[index] {
                    let uv = |n: usize| {
                        ((a.uv[n] + u * (b.uv[n] - a.uv[n]) + v * (c.uv[n] - a.uv[n])) * 64.)
                            .clamp(0., 63.) as usize
                    };
                    let t = (uv(1) * 64 + uv(0)) * 4;
                    let alpha = atlas[t + 3];
                    if alpha >= 26 {
                        depth[index] = z;
                        let pix = &mut color[index * 4..index * 4 + 4];
                        if alpha == 255 {
                            for n in 0..3 {
                                pix[n] = (atlas[t + 2 - n] as f32 * light).round() as u8
                            }
                            pix[3] = 255;
                        } else {
                            let a = alpha as f32 / 255.;
                            let remain = 1. - a;
                            for n in 0..3 {
                                pix[n] = (atlas[t + 2 - n] as f32 * light * a
                                    + pix[n] as f32 * remain)
                                    .round() as u8
                            }
                            pix[3] = (alpha as f32 + pix[3] as f32 * remain).round() as u8;
                        }
                    }
                }
            }
            i += ax;
            j += bx;
            k += cx;
        }
        wa += (r.x - q.x) * 256;
        wb += (p.x - r.x) * 256;
        wc += (q.x - p.x) * 256;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn tri(z: f32) -> [Vertex; 3] {
        [[-1., 1.], [1., 1.], [-1., -1.]].map(|[x, y]| Vertex {
            clip: [x, y, z, 1.],
            uv: [0., 0.],
            tint: [1.; 4],
        })
    }
    #[test]
    fn transparent_outer_pixels_do_not_occlude_a_deeper_face() {
        let mut pixels = vec![0; 4 * 4 * 4];
        let mut depth = vec![1.; 16];
        let mut atlas = vec![0; 64 * 64 * 4];
        atlas[..4].copy_from_slice(&[180, 10, 20, 25]);
        triangle(&tri(0.2), &mut pixels, &mut depth, &atlas, 4, 4);
        assert_eq!(depth[0], 1.);
        atlas[..4].copy_from_slice(&[8, 18, 28, 255]);
        triangle(&tri(0.5), &mut pixels, &mut depth, &atlas, 4, 4);
        assert_eq!(&pixels[..4], &[28, 18, 8, 255]);
        atlas[..4].copy_from_slice(&[200, 10, 0, 255]);
        triangle(&tri(0.6), &mut pixels, &mut depth, &atlas, 4, 4);
        assert_eq!(&pixels[..4], &[28, 18, 8, 255]);
    }
    /// Opt-in: compares two actual renderers. No display/driver is required
    /// for normal unit tests. This measures pose fidelity, not motion timing.
    #[test]
    #[ignore = "requires a hardware graphics adapter"]
    fn reference_device_and_rail_render_the_same_pose() {
        use crate::portrait::{gpu::Renderer, mesh::Pose, skin::decode};
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut gpu = rt.block_on(Renderer::new()).unwrap();
        for slim in [false, true] {
            let png: &[u8] = if slim {
                include_bytes!("../../../frontend/public/minecraft/alex.png")
            } else {
                include_bytes!("../../../frontend/public/minecraft/steve.png")
            };
            let mut atlas = decode(png, slim).unwrap();
            for y in 8..16 {
                for x in 40..48 {
                    atlas.put_pixel(x, y, image::Rgba([203, 32, 17, 128]));
                }
            }
            let skin = Arc::new(Skin {
                encoded:Arc::from(png),
                face: Arc::new(RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(1, 1),
                )])),
                preview: false,
                name: "QA".into(),
                label: "QA".into(),
                slim,
                pixels: atlas,
            });
            let mut surface = Surface::default();
            for (w, h) in [(168u32, 149u32), (252, 224)] {
                for (x, y, layers) in [
                    (0., 0., false),
                    (32., 40., true),
                    (451., -89., true),
                    (-190., 280., true),
                ] {
                    let spec = FrameSpec {
                        width: w,
                        height: h,
                        camera: Camera::Inventory(Pose::follow(w as f32, h as f32, x, y)),
                        layers,
                    };
                    let original = gpu.render(skin.clone(), spec).unwrap();
                    surface.update(&skin, spec).unwrap();
                    let actual = surface.current().unwrap();
                    let (mut shared, mut union, mut diff) = (0usize, 0usize, 0usize);
                    for (a, b) in original
                        .as_bytes(0)
                        .unwrap()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(actual.as_bytes(0).unwrap().as_chunks::<4>().0)
                    {
                        if a[3] > 0 || b[3] > 0 {
                            union += 1;
                            if a[3] > 0 && b[3] > 0 {
                                shared += 1
                            }
                            if a.iter().zip(b).any(|(i, j)| i.abs_diff(*j) > 4) {
                                diff += 1
                            }
                        }
                    }
                    let iou = shared as f64 / union as f64;
                    let mismatch = diff as f64 / union as f64;
                    println!(
                        "slim={slim} {w}x{h} pointer={x},{y} layers={layers}: alpha IoU {iou:.5}, colour delta>4 {mismatch:.5}"
                    );
                    assert!(
                        iou >= 0.995 && mismatch <= 0.015,
                        "rail changed visible skin: {iou}, {mismatch}"
                    );
                }
            }
        }
    }
}
