use super::mesh::atlas;
use image::{ImageFormat, RgbaImage};
use std::sync::Arc;
use ylmcl_app::AppService;
use ylmcl_contract::{AppearanceSnapshot, AppearanceTarget, SkinModel};

#[derive(Clone)]
pub struct Skin {
    // Exact source for an explicit save. Never reconstruct a user's skin
    // from the shaded mesh or the opaque, mirrored inventory atlas.
    pub encoded: Arc<[u8]>,
    pub face: Arc<gpui_kit::RenderImage>,
    pub preview: bool,
    pub name: String,
    pub label: String,
    pub slim: bool,
    pub pixels: RgbaImage,
}
macro_rules! skin {
    ($file:literal) => {
        include_bytes!(concat!("../../../frontend/public/minecraft/", $file)) as &[u8]
    };
}
const VANILLA: [&[u8]; 18] = [
    skin!("alex.png"),
    skin!("26.2/slim/ari.png"),
    skin!("26.2/slim/efe.png"),
    skin!("26.2/slim/kai.png"),
    skin!("26.2/slim/makena.png"),
    skin!("26.2/slim/noor.png"),
    skin!("26.2/slim/steve.png"),
    skin!("26.2/slim/sunny.png"),
    skin!("26.2/slim/zuri.png"),
    skin!("26.2/wide/alex.png"),
    skin!("26.2/wide/ari.png"),
    skin!("26.2/wide/efe.png"),
    skin!("26.2/wide/kai.png"),
    skin!("26.2/wide/makena.png"),
    skin!("26.2/wide/noor.png"),
    skin!("steve.png"),
    skin!("26.2/wide/sunny.png"),
    skin!("26.2/wide/zuri.png"),
];
fn default_index(uuid: &str) -> Result<usize, String> {
    let uuid = uuid::Uuid::parse_str(uuid).map_err(|_| "无效的角色 UUID")?;
    let hash = uuid
        .as_bytes()
        .as_chunks::<4>()
        .0
        .iter()
        .fold(0i32, |hash, word| hash ^ i32::from_be_bytes(*word));
    Ok(hash.rem_euclid(18) as usize)
}
pub fn decode(png: &[u8], slim: bool) -> Result<RgbaImage, String> {
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(png), ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(16 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|e| format!("皮肤 PNG：{e}"))?
        .into_rgba8();
    let (width, height) = decoded.dimensions();
    let decoded =
        if width > 64 && width.is_multiple_of(64) && (height == width || height * 2 == width) {
            image::imageops::resize(
                &decoded,
                64,
                if width == height { 64 } else { 32 },
                image::imageops::FilterType::Nearest,
            )
        } else {
            decoded
        };
    let mut pixels = match decoded.dimensions() {
        (64, 64) => decoded,
        (64, 32) if !slim => {
            let mut out = RgbaImage::new(64, 64);
            image::imageops::replace(&mut out, &decoded, 0, 0);
            for (src, dst) in [((0, 16), (16, 48)), ((40, 16), (32, 48))] {
                let a = atlas(src.0, src.1, 4, 12, 4);
                let b = atlas(dst.0, dst.1, 4, 12, 4);
                for (i, [dx, dy, _, _]) in b.into_iter().enumerate() {
                    let [x, y, w, h] = a[match i {
                        2 => 3,
                        3 => 2,
                        _ => i,
                    }];
                    for v in 0..h {
                        for u in 0..w {
                            out.put_pixel(dx + u, dy + v, *decoded.get_pixel(x + w - 1 - u, y + v));
                        }
                    }
                }
            }
            if (0..16).all(|v| (32..64).all(|u| decoded[(u, v)][3] >= 128)) {
                for v in 0..16 {
                    for u in 32..64 {
                        out[(u, v)][3] = 0;
                    }
                }
            }
            out
        }
        _ => return Err("皮肤需要 64×64，旧版 64×32 只支持经典模型".into()),
    };
    for (x, y, w, h) in [(0, 0, 32, 16), (0, 16, 64, 16), (16, 48, 32, 16)] {
        for v in y..y + h {
            for u in x..x + w {
                pixels[(u, v)][3] = 255;
            }
        }
    }
    Ok(pixels)
}
impl Skin {
    pub fn from_snapshot(snapshot: AppearanceSnapshot) -> Result<Self, String> {
        let (bytes, slim, label) = if let Some(ref bytes) = snapshot.png {
            (
                bytes.as_slice(),
                snapshot.model == SkinModel::Slim,
                if snapshot.source == ylmcl_contract::AppearanceSource::Account {
                    "账号当前穿戴的皮肤"
                } else {
                    "此身份的本地皮肤"
                }
                .to_owned(),
            )
        } else if let Some(id) = snapshot.default_uuid.as_deref() {
            let i = default_index(id)?;
            (
                VANILLA[i],
                i < 9,
                format!(
                    "默认角色 · {}",
                    [
                        "alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri"
                    ][i % 9]
                ),
            )
        } else {
            let slim = snapshot.model == SkinModel::Slim;
            (
                if slim { VANILLA[0] } else { VANILLA[15] },
                slim,
                if slim { "默认 Alex" } else { "默认 Steve" }.to_owned(),
            )
        };
        let pixels = decode(bytes, slim)?;
        let mut face = image::imageops::crop_imm(&pixels, 8, 8, 8, 8).to_image();
        let hat = image::imageops::crop_imm(&pixels, 40, 8, 8, 8).to_image();
        image::imageops::overlay(&mut face, &hat, 0, 0);
        let mut face = image::imageops::resize(&face, 64, 64, image::imageops::FilterType::Nearest);
        for pixel in face.pixels_mut() {
            pixel.0.swap(0, 2)
        }
        Ok(Self {
            encoded: Arc::from(bytes),
            preview: false,
            face: Arc::new(gpui_kit::RenderImage::new(vec![image::Frame::new(face)])),
            name: snapshot.display_name,
            slim,
            label,
            pixels,
        })
    }
}
pub async fn load(
    service: Arc<AppService>,
    target: AppearanceTarget,
    data: std::path::PathBuf,
    cached: tokio::sync::oneshot::Sender<Option<Skin>>,
) -> Result<Skin, String> {
    let key = target.clone();
    let preview = tokio::task::spawn_blocking(move || super::preferences::enabled(&data, &key))
        .await
        .map_err(|e| e.to_string())??;
    let snapshot = if let AppearanceTarget::Account(id) = &target
        && !preview
        && !id.starts_with("offline-")
    {
        let key = id.clone();
        let reader = service.clone();
        let prior = tokio::task::spawn_blocking(move || {
            reader
                .cached_equipped_skin(key)
                .map_err(|e| e.message)?
                .map(Skin::from_snapshot)
                .transpose()
        })
        .await
        .map_err(|e| e.to_string())?;
        match prior {
            Ok(skin) => {
                let _ = cached.send(skin.map(|mut s| {
                    s.label = "上次同步的账号皮肤".into();
                    s
                }));
            }
            Err(e) => {
                ylmcl_storage::diagnostic!("读取已缓存的皮肤失败：{e}");
                drop(cached)
            }
        }
        service
            .equipped_account_skin(id.clone())
            .await
            .map_err(|e| e.message)?
    } else {
        drop(cached);
        tokio::task::spawn_blocking(move || service.local_appearance(target, preview))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.message)?
    };
    let mut skin = Skin::from_snapshot(snapshot)?;
    skin.preview = preview;
    if preview {
        skin.label = "此身份的启动器预览".into()
    }
    Ok(skin)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_use_signed_uuid_hash_and_real_atlases() {
        for (i, png) in VANILLA.iter().enumerate() {
            assert_eq!(decode(png, i < 9).unwrap().dimensions(), (64, 64))
        }
        assert_eq!(
            default_index("ffffffff000000000000000000000000").unwrap(),
            17
        );
        assert!(default_index("invalid").is_err());
    }
    #[test]
    fn legacy_rgba_is_mirrored_face_by_face_and_opaque_hat_is_not_a_layer() {
        let mut source = RgbaImage::from_fn(64, 32, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
        source[(9, 9)][3] = 0;
        let encode = |im: &RgbaImage| {
            let mut out = std::io::Cursor::new(Vec::new());
            im.write_to(&mut out, ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let png = encode(&source);
        let out = decode(&png, false).unwrap();
        assert_eq!(out[(9, 9)][3], 255);
        assert_eq!(out[(40, 8)][3], 0);
        // Left-leg front is the right-leg front reflected, while its side
        // must use the opposite side of the source limb.
        assert_eq!(out[(20, 52)], source[(7, 20)]);
        assert_eq!(out[(16, 52)], source[(11, 20)]);
        assert_eq!(out[(48, 55)][3], 0);
        source[(35, 2)][3] = 0;
        assert_eq!(decode(&encode(&source), false).unwrap()[(40, 8)][3], 255);
        assert!(decode(&png, true).is_err());
        assert!(decode(b"not a PNG", false).is_err());
        assert!(decode(&encode(&RgbaImage::new(65, 64)), false).is_err());
    }
}
