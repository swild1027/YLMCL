//! Static PNG posters can be filtered a row at a time. Coordinates use the
//! same integral area weights as icon_pixels, including fractional edge rows.
use image::RgbaImage;
use png::{BitDepth, ColorType, Decoder, Transformations};
use std::io::Cursor;

pub(super) fn decode(bytes: &[u8]) -> anyhow::Result<Option<RgbaImage>> {
    let mut decoder = Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(Transformations::EXPAND);
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    let (w, h) = (u64::from(info.width), u64::from(info.height));
    // Orientation, animation, Adam7 and deep colour keep the original decoder.
    if w.max(h) <= 256
        || info.interlaced
        || info.exif_metadata.is_some()
        || info.animation_control.is_some()
        || info.frame_control.is_some()
        || reader.output_color_type().1 != BitDepth::Eight
    {
        return Ok(None);
    }
    // Stay within the old decoder's allocation guard even though the output
    // is small. Neither an enormous row nor a compressed bomb gets a free pass.
    let channels = match reader.output_color_type().0 {
        ColorType::Rgba => 4,
        ColorType::Rgb => 3,
        ColorType::GrayscaleAlpha => 2,
        ColorType::Grayscale => 1,
        _ => return Ok(None),
    };
    if w.max(h) > 65536 || w * h > 64 * 1024 * 1024 {
        return Ok(None);
    }
    let edge = w.max(h);
    let scale = |n: u64| ((n * 256 + edge / 2) / edge).max(1);
    let (tw, th) = (scale(w), scale(h));
    let mut out = RgbaImage::new(tw as u32, th as u32);
    let mut sums = vec![[0u64; 4]; tw as usize];
    let area = w * h;
    let mut dy = 0;
    for sy in 0..h {
        let row = reader
            .next_row()?
            .ok_or_else(|| anyhow::anyhow!("missing PNG scanline"))?;
        let src = row.data();
        anyhow::ensure!(
            src.len() == w as usize * channels,
            "unexpected PNG row length"
        );
        let top = sy * th;
        let bottom = top + th;
        loop {
            let boundary = (dy + 1) * h;
            let height = bottom.min(boundary) - top.max(dy * h);
            for (x, sum) in sums.iter_mut().enumerate() {
                let left = x as u64 * w;
                let right = left + w;
                let start = left / tw;
                let end = right.div_ceil(tw);
                let segment = &src[start as usize * channels..end as usize * channels];
                for (i, pixel) in segment.chunks_exact(channels).enumerate() {
                    let a = (start + i as u64) * tw;
                    let width = right.min(a + tw) - left.max(a);
                    let (r, g, b, alpha) = match pixel {
                        &[r, g, b, a] => (r, g, b, a),
                        &[r, g, b] => (r, g, b, 255),
                        &[g, a] => (g, g, g, a),
                        &[g] => (g, g, g, 255),
                        _ => unreachable!(),
                    };
                    let weight = width * height * u64::from(alpha);
                    sum[0] += weight * u64::from(b);
                    sum[1] += weight * u64::from(g);
                    sum[2] += weight * u64::from(r);
                    sum[3] += weight;
                }
            }
            if bottom >= boundary {
                for (x, sum) in sums.iter_mut().enumerate() {
                    let [b, g, r, alpha] = std::mem::take(sum);
                    let channel = |n: u64| ((n + alpha / 2) / alpha.max(1)) as u8;
                    out.put_pixel(
                        x as u32,
                        dy as u32,
                        image::Rgba([
                            channel(b),
                            channel(g),
                            channel(r),
                            ((alpha + area / 2) / area) as u8,
                        ]),
                    );
                }
                dy += 1;
            }
            if bottom <= boundary {
                break;
            }
        }
    }
    anyhow::ensure!(dy == th && reader.next_row()?.is_none(), "incomplete PNG");
    reader.finish()?;
    Ok(Some(out))
}
