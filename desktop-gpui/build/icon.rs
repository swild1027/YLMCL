//! Build the file/Alt-Tab icon from the exact title-bar mark, with a fixed
//! opaque foreground, rounded corners and coverage at common Windows DPIs.
use image::codecs::ico::{IcoEncoder, IcoFrame};
use std::{fs::File, path::Path};

pub(super) fn write(out: &Path) {
    let mut frames = vec![];
    for size in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
        let mut pixels = Vec::with_capacity((size * size * 4) as usize);
        for row in 0..size {
            for column in 0..size {
                let mut rgba = [0u32; 4];
                for sy in 0..4 {
                    for sx in 0..4 {
                        let sample =
                            |p, s| (4 * p + s) as f32 * 9.0 / size as f32 + 4.5 / size as f32;
                        let x = sample(column, sx);
                        let y = sample(row, sy);
                        let dx = ((x - 18.0).abs() - 10.0).max(0.0);
                        let dy = ((y - 18.0).abs() - 10.0).max(0.0);
                        if dx * dx + dy * dy > 64.0 {
                            continue;
                        }
                        let x = (x - 7.5) * 30.0 / 21.0;
                        let y = (y - 7.5) * 32.0 / 21.0;
                        let ink = crate::brand::SPANS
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
