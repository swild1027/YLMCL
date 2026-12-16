//! Experimental perspective path. This is compiled only for tests: the
//! orthographic rail and the shipping wardrobe continue to use their current
//! renderers until a candidate meets the same-pixels and frame-time gates.
use super::{Point, edge, include};
use crate::portrait::{
    font::nameplate,
    gpu::{FrameSpec, Renderer},
    mesh::{Camera, Vertex, vertices},
    skin::{Skin, decode},
};
use gpui_kit::RenderImage;
use image::{Rgba, RgbaImage};
use std::{sync::Arc, time::Instant};

fn rasterize(
    vertices: &[Vertex],
    atlas: &RgbaImage,
    output: &mut RgbaImage,
    depth: &mut [f32],
    through: bool,
) {
    let (w, h) = output.dimensions();
    let bytes: &mut [u8] = output.as_mut();
    for tri in vertices.as_chunks::<3>().0 {
        let (a, mut b, mut c) = (tri[0], tri[1], tri[2]);
        let project = |v: Vertex| {
            let [x, y, _, hom] = v.clip;
            assert!(hom > 0.0, "the test pose must not cross the camera");
            Point {
                x: ((x / hom * 0.5 + 0.5) * w as f32 * 256.).round() as i64,
                y: ((0.5 - y / hom * 0.5) * h as f32 * 256.).round() as i64,
            }
        };
        let (p, mut q, mut r) = (project(a), project(b), project(c));
        let mut area = edge(p, q, r);
        if area == 0 {
            continue;
        }
        if area < 0 {
            std::mem::swap(&mut b, &mut c);
            std::mem::swap(&mut q, &mut r);
            area = -area;
        }
        let bounds = |p, q, r, limit| {
            let p: i64 = p;
            let left = (p.min(q).min(r) + 127).div_euclid(256).clamp(0, limit);
            let right = ((p.max(q).max(r) - 128).div_euclid(256) + 1).clamp(0, limit);
            left..right
        };
        let xs = bounds(p.x, q.x, r.x, i64::from(w));
        let ys = bounds(p.y, q.y, r.y, i64::from(h));
        let inv_area = 1.0 / area as f32;
        let inverse_w = [a, b, c].map(|v| 1.0 / v.clip[3]);
        let z = [a, b, c].map(|v| v.clip[2] / v.clip[3]);
        let minimum = [include(q, r), include(r, p), include(p, q)];
        for y in ys {
            let origin = Point {
                x: xs.start * 256 + 128,
                y: y * 256 + 128,
            };
            let mut edges = [edge(q, r, origin), edge(r, p, origin), edge(p, q, origin)];
            let advance = [(q.y - r.y) * 256, (r.y - p.y) * 256, (p.y - q.y) * 256];
            for x in xs.clone() {
                let v = edges;
                for i in 0..3 {
                    edges[i] += advance[i];
                }
                if v.iter().zip(minimum).any(|(got, minimum)| *got < minimum) {
                    continue;
                }
                let bary = v.map(|v| v as f32 * inv_area);
                let index = (y * i64::from(w) + x) as usize;
                let z = bary[0] * z[0] + bary[1] * z[1] + bary[2] * z[2];
                if !through && z >= depth[index] {
                    continue;
                }
                let rgba = if a.uv[0] < 0.0 {
                    a.tint
                } else {
                    let [u, v, s] = std::array::from_fn::<_, 3, _>(|i| bary[i] * inverse_w[i]);
                    let interp = |component: usize| {
                        (u * a.uv[component] + v * b.uv[component] + s * c.uv[component])
                            / (u + v + s)
                    };
                    let texel = |n, extent: u32| {
                        (interp(n) * extent as f32).clamp(0., (extent - 1) as f32) as u32
                    };
                    let color = atlas.get_pixel(texel(0, atlas.width()), texel(1, atlas.height()));
                    let rgba = std::array::from_fn(|i| f32::from(color[i]) * a.tint[i] / 255.);
                    if rgba[3] < 0.1 {
                        continue;
                    }
                    rgba
                };
                if !through {
                    depth[index] = z;
                }
                let a = rgba[3];
                let pix = &mut bytes[index * 4..index * 4 + 4];
                for i in 0..3 {
                    pix[i] =
                        (rgba[2 - i] * (255. * a) + f32::from(pix[i]) * (1. - a)).round() as u8;
                }
                pix[3] = (255. * a + f32::from(pix[3]) * (1. - a)).round() as u8;
            }
        }
    }
}

#[test]
#[ignore = "compare experimental perspective rendering against the actual hardware backend"]
fn measure_wardrobe_candidate() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut gpu = rt.block_on(Renderer::new()).unwrap();
    for (slim, bytes) in [
        (
            false,
            include_bytes!("../../../../frontend/public/minecraft/steve.png").as_slice(),
        ),
        (
            true,
            include_bytes!("../../../../frontend/public/minecraft/alex.png").as_slice(),
        ),
    ] {
        let mut atlas = decode(bytes, slim).unwrap();
        for y in 8..16 {
            for x in 40..48 {
                atlas.put_pixel(x, y, Rgba([203, 32, 17, 128]));
            }
        }
        let skin = Arc::new(Skin {
            encoded:Arc::from(bytes),
            face: Arc::new(RenderImage::new(vec![image::Frame::new(RgbaImage::new(
                1, 1,
            ))])),
            preview: false,
            name: "WorkshopQA".into(),
            label: "QA".into(),
            slim,
            pixels: atlas,
        });
        let tag = nameplate(&skin.name);
        for (width, height) in [(640, 540), (1024, 768), (1536, 1024)] {
            for (yaw, pitch, layers) in [(0., -8., true), (27., 15., false), (91., -34., true)] {
                let camera = Camera::Wardrobe { yaw, pitch };
                let spec = FrameSpec {
                    width,
                    height,
                    camera,
                    layers,
                };
                let _ = gpu.render(skin.clone(), spec).unwrap();
                let start = Instant::now();
                let reference = gpu.render(skin.clone(), spec).unwrap();
                let gpu_ms = start.elapsed().as_secs_f64() * 1000.;
                let start = Instant::now();
                let aspect = width as f32 / height as f32;
                let mut pixels = RgbaImage::new(width, height);
                let mut depth = vec![1.; (width * height) as usize];
                rasterize(
                    &vertices(slim, layers, camera, aspect),
                    &skin.pixels,
                    &mut pixels,
                    &mut depth,
                    false,
                );
                let mut label = Vec::with_capacity(18);
                camera.append_label(tag.width() as f32, aspect, &mut label);
                rasterize(&label[..12], &tag, &mut pixels, &mut depth, true);
                rasterize(&label[12..], &tag, &mut pixels, &mut depth, false);
                let cpu_ms = start.elapsed().as_secs_f64() * 1000.;
                let ref_pixels = reference.as_bytes(0).unwrap().as_chunks::<4>().0;
                let observed = pixels.as_raw().as_chunks::<4>().0;
                let (mut union, mut shared, mut changed, mut delta4) = (0, 0, 0, 0);
                for (a, b) in ref_pixels.iter().zip(observed) {
                    union += usize::from(a[3] != 0 || b[3] != 0);
                    shared += usize::from(a[3] != 0 && b[3] != 0);
                    changed += usize::from(a != b);
                    delta4 += usize::from(a.iter().zip(b).any(|(x, y)| x.abs_diff(*y) > 4));
                }
                let overlap = shared as f64 / union as f64;
                println!(
                    "{width}x{height} slim={slim} yaw={yaw} layers={layers}: gpu={gpu_ms:.3}ms cpu={cpu_ms:.3}ms changed={changed} delta4={delta4} alpha_overlap={overlap:.6}"
                );
                assert!(
                    overlap > 0.98,
                    "candidate must render the same pose to be a useful comparison"
                );
            }
        }
    }
}
