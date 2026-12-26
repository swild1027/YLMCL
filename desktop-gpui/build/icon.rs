//! Build the file/Alt-Tab icon from the exact title-bar mark, with a fixed
//! opaque foreground, rounded corners and coverage at common Windows DPIs.
use crate::brand::{BADGE, GRID, MARK, RADIUS, SPANS};
use image::codecs::ico::{IcoEncoder, IcoFrame};
use std::{fs::File, path::Path};

pub(super) fn write(out: &Path) {
    let mut frames = vec![];
    for size in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
        // Snap the small shell icons to pixels, keeping both narrow joins
        // at least one row tall. At 16 px they would otherwise disappear.
        let edge = |p: f32| ((BADGE - MARK) / 2. + p * MARK / GRID) * size as f32 / BADGE;
        let x = |p| if size <= 32 { edge(p).round() } else { edge(p) };
        let y = |p| {
            if size <= 32 && (p == 5. || p == 8.) {
                x(p).min(x(p + 1.) - 1.)
            } else {
                x(p)
            }
        };
        let spans = SPANS.map(|(l, t, r, b)| (x(l), y(t), x(r), y(b)));
        let mut pixels = Vec::with_capacity((size * size * 4) as usize);
        for row in 0..size {
            for column in 0..size {
                let mut rgba = [0u32; 4];
                for sy in 0..4 {
                    for sx in 0..4 {
                        let sample = |p, s| ((4 * p + s) as f32 + 0.5) / 4.;
                        let x = sample(column, sx);
                        let y = sample(row, sy);
                        let corner = |p: f32| {
                            ((p * BADGE / size as f32 - BADGE / 2.).abs() - (BADGE / 2. - RADIUS))
                                .max(0.)
                        };
                        let (dx, dy) = (corner(x), corner(y));
                        if dx * dx + dy * dy > RADIUS * RADIUS {
                            continue;
                        }
                        let ink = spans
                            .iter()
                            .any(|&(l, t, r, b)| x >= l && x < r && y >= t && y < b);
                        let rgb = if ink { [23, 49, 18] } else { [183, 237, 128] };
                        for i in 0..3 {
                            rgba[i] += rgb[i];
                        }
                        rgba[3] += 1;
                    }
                }
                let coverage = rgba[3];
                for channel in &rgba[..3] {
                    pixels.push((channel / coverage.max(1)) as u8);
                }
                pixels.push(((coverage * 255 + 8) / 16) as u8);
            }
        }
        frames
            .push(IcoFrame::as_png(&pixels, size, size, image::ExtendedColorType::Rgba8).unwrap());
    }
    IcoEncoder::new(File::create(out.join("ylmcl.ico")).unwrap())
        .encode_images(&frames)
        .unwrap();
}
