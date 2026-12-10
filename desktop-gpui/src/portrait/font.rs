use image::RgbaImage;
use std::{collections::HashMap, sync::LazyLock};
struct Font {
    atlas: RgbaImage,
    glyphs: HashMap<char, (u32, u32, u32)>,
    cell: [u32; 2],
}
static FONT: LazyLock<Font> = LazyLock::new(|| {
    let data = include_bytes!("../../../frontend/public/minecraft/26.2/ascii.png");
    let atlas = image::load_from_memory(data)
        .expect("bundled vanilla font")
        .into_rgba8();
    let data: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../frontend/public/minecraft/26.2/ascii-provider.json"
    ))
    .expect("bundled font provider");
    let rows = data["chars"].as_array().unwrap();
    let cw = atlas.width() / rows[0].as_str().unwrap().chars().count() as u32;
    let ch = atlas.height() / rows.len() as u32;
    let mut glyphs = HashMap::new();
    for (r, row) in rows.iter().enumerate() {
        for (c, letter) in row.as_str().unwrap().chars().enumerate() {
            if letter == '\0' {
                continue;
            }
            let (x, y) = (c as u32 * cw, r as u32 * ch);
            let ink = (0..cw)
                .rev()
                .find(|dx| (0..ch).any(|dy| atlas[(x + dx, y + dy)][3] != 0))
                .map_or(0, |dx| dx + 1);
            glyphs.insert(
                letter,
                (x, y, (ink as f32 * 8. / ch as f32).round() as u32 + 1),
            );
        }
    }
    glyphs.insert(' ', (0, 0, 4));
    Font {
        atlas,
        glyphs,
        cell: [cw, ch],
    }
});
pub fn nameplate(name: &str) -> RgbaImage {
    let f = &*FONT;
    let glyph = |c: char| *f.glyphs.get(&c).unwrap_or(&f.glyphs[&'?']);
    let width = name.chars().map(|c| glyph(c).2).sum::<u32>().max(1);
    let mut out = RgbaImage::new(width, 8);
    let mut pen = 0;
    for c in name.chars() {
        let (x, y, adv) = glyph(c);
        if c != ' ' {
            for dy in 0..8 {
                for dx in 0..8.min(width - pen) {
                    let pixel = f.atlas[(x + dx * f.cell[0] / 8, y + dy * f.cell[1] / 8)];
                    if pixel[3] != 0 {
                        out.put_pixel(pen + dx, dy, pixel);
                    }
                }
            }
        }
        pen += adv;
    }
    out
}
