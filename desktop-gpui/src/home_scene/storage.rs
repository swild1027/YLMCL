//! Profile-local images; never read a path from a saved manifest. The source
//! file is only read when selected and is never edited or removed.
use super::*;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage, imageops::FilterType};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    path::Path,
};
use ylmcl_storage::{FileLease, write_atomic_blocking};
mod library;
pub(super) use library::{collect_folder, relink, remove, set_rotation};

const BYTES: u64 = 24 * 1024 * 1024;
const MAX_PIXELS: u64 = 24_000_000;
const MAX_SIDE: u32 = 8192;
const TEXTURE_SIDE: u32 = 4096;
const MAX_IMAGES: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Asset {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copy: Option<String>,
}

impl Asset {
    pub(crate) fn copy_id(&self) -> &str {
        self.copy.as_deref().unwrap_or(&self.id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Default,
    Custom,
    Off,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    pub assets: Vec<Asset>,
    pub active: Option<String>,
    pub framing: Framing,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) display: Option<Mode>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rotate: bool,
}

impl Config {
    pub(crate) fn mode(&self) -> Mode {
        // Before display was explicit, the pin or rotation chose the mode.
        self.display
            .unwrap_or(if self.active.is_some() || self.rotate {
                Mode::Custom
            } else {
                Mode::Default
            })
    }

    pub(super) fn rotates_on_visit(&self) -> bool {
        self.mode() == Mode::Custom && self.rotate
    }

    pub fn selected(&self) -> Option<&Asset> {
        let id = self.active.as_ref()?;
        self.assets.iter().find(|a| &a.id == id)
    }

    pub(crate) fn scene_name(&self) -> &str {
        match self.mode() {
            Mode::Off => "关闭",
            Mode::Default => "默认山谷",
            Mode::Custom => self.saved_picture_name().unwrap_or("默认山谷"),
        }
    }

    pub(crate) fn saved_picture_name(&self) -> Option<&str> {
        if let Some(preset) = self.active.as_deref().and_then(Preset::from_id) {
            Some(preset.name())
        } else {
            self.selected().map(|a| a.name.as_str())
        }
    }

    fn validate(&self) -> Result<(), String> {
        let ids = self
            .assets
            .iter()
            .map(|a| &a.id)
            .collect::<std::collections::HashSet<_>>();
        let copies = self
            .assets
            .iter()
            .map(Asset::copy_id)
            .collect::<std::collections::HashSet<_>>();
        if self.assets.len() > MAX_IMAGES
            || ids.len() != self.assets.len()
            || copies.len() != self.assets.len()
            || self
                .assets
                .iter()
                .any(|a| !valid_id(&a.id) || !valid_id(a.copy_id()) || !valid_name(&a.name))
            || self
                .active
                .as_ref()
                .is_some_and(|id| Preset::from_id(id).is_none() && !ids.contains(id))
            || !self.framing.valid()
        {
            return Err("首页取景记录无效，未覆盖原文件。".into());
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(super) enum Selection {
    New(PathBuf),
    Known(Asset),
    Preset(Preset),
}

#[derive(Clone)]
pub(super) enum Picture {
    Gallery(Asset),
    Builtin(Preset),
}

impl Picture {
    pub fn id(&self) -> &str {
        match self {
            Self::Gallery(asset) => &asset.id,
            Self::Builtin(preset) => preset.id(),
        }
    }

    pub fn asset(&self) -> Option<&Asset> {
        match self {
            Self::Gallery(asset) => Some(asset),
            Self::Builtin(_) => None,
        }
    }
}

#[derive(Clone)]
pub(super) struct Photo {
    pub picture: Picture,
    // The render frame also owns the unmodified pixels used by the editor.
    original: Arc<RenderImage>,
    // Only a not-yet-imported photo retains the source bytes in memory.
    // Share the existing file buffer rather than copying it into an Arc slice.
    source: Option<Arc<Vec<u8>>>,
}

impl Photo {
    pub fn render(&self, blur: u8) -> Arc<RenderImage> {
        if blur == 0 {
            return self.original.clone();
        }
        let dimensions = self.original.size(0);
        let (width, height) = (dimensions.width.0 as u32, dimensions.height.0 as u32);
        let scale = width.max(height) as f32 / 1600.;
        let blurred = {
            // The pinned image API needs a Vec. Keep that input in this job,
            // not in Photo. Blur treats channels independently, so BGRA stays
            // BGRA and doesn't need a second colour conversion.
            let source = self.original.as_bytes(0).expect("prepared photo frame");
            let input = RgbaImage::from_raw(width, height, source.to_vec())
                .expect("render frame matches its dimensions");
            image::imageops::fast_blur(&input, f32::from(blur) * scale.max(0.5))
        };
        texture_from_bgra(blurred)
    }

    pub fn saved(mut self) -> Self {
        self.source = None;
        self
    }
}

fn texture_from_rgba(mut image: RgbaImage) -> Arc<RenderImage> {
    let bytes: &mut [u8] = image.as_mut();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    texture_from_bgra(image)
}

fn texture_from_bgra(image: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.chars().count() <= 255 && !s.chars().any(char::is_control)
}

fn directory(root: &Path) -> PathBuf {
    root.join("native-desktop/home-scene")
}

pub(crate) fn photo_path(root: &Path, id: &str) -> PathBuf {
    directory(root).join("images").join(format!("{id}.image"))
}

pub(crate) fn is_present(root: &Path, asset: &Asset) -> bool {
    valid_id(asset.copy_id())
        && fs::symlink_metadata(photo_path(root, asset.copy_id()))
            .is_ok_and(|m| m.file_type().is_file())
}

pub(crate) fn read(root: &Path) -> Result<Config, String> {
    let file = match File::open(directory(root).join("scene.json")) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(format!("无法读取首页场景：{e}")),
    };
    let mut bytes = Vec::new();
    const MAX: u64 = 128 * 1024;
    file.take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX {
        return Err("首页取景记录过大。".into());
    }
    let config: Config =
        serde_json::from_slice(&bytes).map_err(|e| format!("首页取景记录无效：{e}"))?;
    config.validate()?;
    Ok(config)
}

fn raster(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| format!("无法读取图片：{e}"))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > BYTES {
        return Err("请选择不超过 24 MiB 的图片文件。".into());
    }
    // The length is for capacity only. The handle may change after metadata
    // was read, so still limit the read and validate its actual length.
    let mut bytes = Vec::with_capacity(meta.len() as usize + 1);
    file.take(BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > BYTES {
        return Err("请选择不超过 24 MiB 的图片文件。".into());
    }
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> Result<RgbaImage, String> {
    decode_raster(bytes, Some(MAX_SIDE), MAX_PIXELS, TEXTURE_SIDE)
}

fn decode_raster(
    bytes: &[u8],
    max_side: Option<u32>,
    max_pixels: u64,
    texture_side: u32,
) -> Result<RgbaImage, String> {
    let format =
        image::guess_format(bytes).map_err(|_| "无法识别图片，请选择 PNG、JPEG 或 WebP。")?;
    if !matches!(
        format,
        image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP
    ) {
        return Err("只支持 PNG、JPEG 和 WebP 图片。".into());
    }
    let mut r = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = max_side;
    limits.max_image_height = max_side;
    limits.max_alloc = Some(max_pixels * 8);
    r.limits(limits);
    let mut decoder = r.into_decoder().map_err(|e| format!("无法解码图片：{e}"))?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > max_pixels {
        return Err(format!("图片尺寸超出 {} 万像素。", max_pixels / 10_000));
    }
    let orientation = decoder
        .orientation()
        .map_err(|e| format!("无法读取图片方向：{e}"))?;
    let mut image =
        DynamicImage::from_decoder(decoder).map_err(|e| format!("无法解码图片：{e}"))?;
    image.apply_orientation(orientation);
    if width.max(height) > texture_side {
        image = image.resize(texture_side, texture_side, FilterType::Triangle);
    }
    Ok(image.into_rgba8())
}

fn prepared(asset: Asset, pixels: RgbaImage, source: Option<Arc<Vec<u8>>>) -> Photo {
    Photo {
        picture: Picture::Gallery(asset),
        original: texture_from_rgba(pixels),
        source,
    }
}

pub(super) fn open_preset(preset: Preset) -> Result<Photo, String> {
    if let Some(bytes) = preset.webp() {
        return Ok(Photo {
            picture: Picture::Builtin(preset),
            original: texture_from_rgba(decode(bytes)?),
            source: None,
        });
    }
    let svg: &[u8] = include_bytes!("../../../frontend/src/assets/blue-camp.svg");
    // Only the bundled art enters the SVG decoder. Use the locked GPUI
    // renderer on FileWork, with a bounded texture reused by home and editor.
    let renderer = SvgRenderer::new(Arc::new(()));
    let parsed = renderer.parse_svg(svg).map_err(|e| e.to_string())?;
    let original = renderer
        .render_parsed(
            &parsed,
            SvgSize::ExactSize(size(DevicePixels(2880), DevicePixels(960))),
        )
        .map_err(|e| format!("内置场景无法绘制：{e}"))?;
    if original.frame_count() == 0 {
        return Err("内置场景无图像数据。".into());
    }
    Ok(Photo {
        picture: Picture::Builtin(preset),
        original,
        source: None,
    })
}

fn photo(asset: Asset, bytes: Vec<u8>, is_new: bool) -> Result<Photo, String> {
    let pixels = decode(&bytes)?;
    let source = is_new.then(|| {
        let mut bytes = bytes;
        // A file that changed during the read, or another caller's Vec, may
        // have spare capacity that would otherwise outlive the decode.
        if bytes.capacity() > bytes.len() + 1 {
            bytes.shrink_to_fit();
        }
        Arc::new(bytes)
    });
    Ok(prepared(asset, pixels, source))
}

pub(super) fn import(path: &Path) -> Result<Photo, String> {
    let name = path
        .file_name()
        .ok_or("请选择图片文件。")?
        .to_string_lossy()
        .into_owned();
    import_bytes(name, raster(path)?)
}

pub(super) fn import_bytes(name: String, bytes: Vec<u8>) -> Result<Photo, String> {
    if !valid_name(&name) {
        return Err("图片文件名无效。".into());
    }
    if bytes.len() as u64 > BYTES {
        return Err("请选择不超过 24 MiB 的图片文件。".into());
    }
    photo(
        Asset {
            id: uuid::Uuid::new_v4().simple().to_string(),
            name,
            copy: None,
        },
        bytes,
        true,
    )
}

/// Album display accepts the engine's saved screenshot pixel limit without
/// retaining an album full of textures or using full-resolution GPU images.
pub(crate) fn moment_preview(bytes: &[u8]) -> Result<Arc<RenderImage>, String> {
    decode_raster(bytes, None, 32_000_000, 1600).map(texture_from_rgba)
}

fn stored_raster(root: &Path, asset: &Asset) -> Result<Vec<u8>, String> {
    if !valid_id(&asset.id) || !valid_id(asset.copy_id()) || !valid_name(&asset.name) {
        return Err("图片记录无效。".into());
    }
    let path = photo_path(root, asset.copy_id());
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.file_type().is_file()) {
        return Err("图片副本不是普通文件。".into());
    }
    raster(&path)
}

pub(super) fn open(root: &Path, asset: &Asset) -> Result<Photo, String> {
    photo(asset.clone(), stored_raster(root, asset)?, false)
}

pub(super) fn title_thumbnail(root: &Path, asset: &Asset) -> Result<Arc<RenderImage>, String> {
    let image = decode(&stored_raster(root, asset)?)?;
    Ok(texture_from_rgba(
        DynamicImage::ImageRgba8(image)
            .thumbnail(112, 112)
            .into_rgba8(),
    ))
}

pub(super) fn select(
    root: &Path,
    expected: Config,
    picture: Option<&Photo>,
    framing: Framing,
) -> Result<Config, String> {
    let dir = directory(root);
    let _lease =
        FileLease::acquire_exclusive(&dir.join("scene.lease")).map_err(|e| e.to_string())?;
    let mut next = read(root)?;
    if next != expected {
        return Err("首页画面已在其他窗口改变。请重新读取后再取景。".into());
    }
    let mut added = None;
    if let Some((photo, asset)) = picture.and_then(|photo| Some((photo, photo.picture.asset()?))) {
        if let Some(bytes) = &photo.source {
            if next.assets.len() == MAX_IMAGES {
                return Err("首页图片库已达到 100 张的上限。".into());
            }
            let path = photo_path(root, &asset.id);
            let parent = path.parent().expect("profile-owned image folder");
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
            temp.write_all(bytes.as_slice())
                .and_then(|()| temp.as_file().sync_all())
                .map_err(|e| e.to_string())?;
            ylmcl_storage::atomic::publish_new_file(temp, &path).map_err(|e| e.to_string())?;
            next.assets.push(asset.clone());
            added = Some(path);
        } else if !is_present(root, asset) {
            return Err("这张图片的副本已找不到，请重新选择图片。".into());
        }
    }
    next.active = picture.map(|photo| photo.picture.id().to_owned());
    next.framing = framing;
    next.rotate = false;
    next.display = None;
    let result = save(&dir, &next);
    if let Err(e) = result {
        if let Some(path) = added
            && let Err(cleanup) = fs::remove_file(path)
        {
            return Err(format!(
                "首页未保存：{e}；未能清理这次产生的素材副本：{cleanup}"
            ));
        }
        return Err(format!("首页未保存：{e}"));
    }
    Ok(next)
}

pub(super) fn set_mode(root: &Path, expected: Config, mode: Mode) -> Result<Config, String> {
    let dir = directory(root);
    let _lease =
        FileLease::acquire_exclusive(&dir.join("scene.lease")).map_err(|e| e.to_string())?;
    let mut next = read(root)?;
    if next != expected {
        return Err("首页画面已在其他窗口改变。请重新读取后再切换。".into());
    }
    next.display = Some(mode);
    save(&dir, &next)?;
    Ok(next)
}

fn save(dir: &Path, config: &Config) -> Result<(), String> {
    config.validate()?;
    let bytes = serde_json::to_vec_pretty(config).map_err(|e| e.to_string())?;
    write_atomic_blocking(dir.join("scene.json"), &bytes).map_err(|e| e.to_string())
}

pub(crate) fn restore_selection(
    root: &Path,
    expected: &Config,
    next: &Config,
) -> Result<(), String> {
    if next.assets != expected.assets {
        return Err("设置备份不能替换本机图库。".into());
    }
    let dir = directory(root);
    let _lease =
        FileLease::acquire_exclusive(&dir.join("scene.lease")).map_err(|e| e.to_string())?;
    if read(root)? != *expected {
        return Err("首页图库已更改，请重新预览。".into());
    }
    if next.active != expected.active
        && let Some(asset) = next.selected()
        && !is_present(root, asset)
    {
        return Err("已选图片的本机副本找不到，请重新预览。".into());
    }
    save(&dir, next)
}

pub(super) fn collect(root: &Path, expected: Config, paths: &[PathBuf]) -> Result<Config, String> {
    if paths.is_empty() || expected.assets.len().saturating_add(paths.len()) > MAX_IMAGES {
        return Err("每个首页图片库最多保存 100 张图片。".into());
    }
    let dir = directory(root);
    let image_dir = dir.join("images");
    fs::create_dir_all(&image_dir).map_err(|e| e.to_string())?;
    let mut staged = Vec::new();
    let mut total = 0;
    for path in paths {
        let name = path
            .file_name()
            .ok_or("请选择图片文件。")?
            .to_string_lossy()
            .into_owned();
        if !valid_name(&name) {
            return Err("图片文件名无效。".into());
        }
        let bytes = raster(path)?;
        total += bytes.len();
        if total > 256 * 1024 * 1024 {
            return Err("单次导入不能超过 256 MiB。".into());
        }
        // Verify each image before changing the library. Keep neither decoded
        // pixels nor the whole collection in RAM.
        decode(&bytes).map_err(|e| format!("{name}：{e}"))?;
        let asset = Asset {
            id: uuid::Uuid::new_v4().simple().to_string(),
            name,
            copy: None,
        };
        let mut temp = tempfile::NamedTempFile::new_in(&image_dir).map_err(|e| e.to_string())?;
        temp.write_all(&bytes)
            .and_then(|()| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        staged.push((asset, temp));
    }
    commit_batch(root, expected, staged, None)
}

pub(super) fn migrate(
    root: &Path,
    file: &mut File,
    bundle: &crate::legacy_media::Bundle,
    use_scene: bool,
) -> Result<(Config, usize, bool), String> {
    let expected = read(root)?;
    let entries: Vec<_> = bundle
        .pictures
        .iter()
        .filter(|p| p.available() && !expected.assets.iter().any(|a| a.id == p.id))
        .collect();
    if expected.assets.len() + entries.len() > MAX_IMAGES {
        return Err("图片库将超过 100 张；请先在新版腾出空间。".into());
    }
    let dir = directory(root).join("images");
    let mut staged = Vec::new();
    if !entries.is_empty() {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    for entry in entries {
        let mut temp = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        entry.copy(file, &mut bytes)?;
        decode(&bytes).map_err(|e| format!("「{}」：{e}", entry.name))?;
        temp.write_all(&bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        staged.push((
            Asset {
                id: entry.id.clone(),
                name: entry.name.clone(),
                copy: Some(uuid::Uuid::new_v4().simple().to_string()),
            },
            temp,
        ));
    }
    let count = staged.len();
    let scene = &bundle.scene;
    let use_scene = use_scene
        && !scene.unavailable_preset
        && scene.active.as_ref().is_none_or(|id| {
            Preset::from_id(id).is_some()
                || staged.iter().any(|(a, _)| a.id == *id)
                || expected
                    .assets
                    .iter()
                    .any(|a| a.id == *id && is_present(root, a))
        });
    commit_batch(root, expected, staged, use_scene.then_some(scene))
        .map(|config| (config, count, use_scene))
}

fn commit_batch(
    root: &Path,
    expected: Config,
    staged: Vec<(Asset, tempfile::NamedTempFile)>,
    scene: Option<&crate::legacy_media::Scene>,
) -> Result<Config, String> {
    if staged.is_empty() && scene.is_none() {
        return Ok(expected);
    }
    let dir = directory(root);
    let _lease =
        FileLease::acquire_exclusive(&dir.join("scene.lease")).map_err(|e| e.to_string())?;
    let mut next = read(root)?;
    if next != expected {
        return Err("首页画面已在其他窗口改变。请重新读取图片库。".into());
    }
    let mut published = Vec::new();
    let result: Result<(), String> = (|| {
        for (asset, temp) in staged {
            let path = photo_path(root, asset.copy_id());
            ylmcl_storage::atomic::publish_new_file(temp, &path).map_err(|e| e.to_string())?;
            published.push(path);
            next.assets.push(asset);
        }
        if let Some(scene) = scene {
            next.active.clone_from(&scene.active);
            next.framing = scene.framing;
            next.rotate = scene.rotate;
            next.display = scene.display;
        }
        save(&dir, &next)
    })();
    if let Err(e) = result {
        let cleanup = published
            .into_iter()
            .filter(|p| fs::remove_file(p).is_err())
            .count();
        return Err(if cleanup == 0 {
            e
        } else {
            format!("{e}；有 {cleanup} 份本次生成的副本未能清理。")
        });
    }
    Ok(next)
}

#[cfg(test)]
mod source_buffer_tests {
    use super::{Framing, import_bytes, photo_path, raster, read, select};
    use std::{fs, sync::Arc};

    #[test]
    fn import_adopts_the_bounded_read_and_saves_the_original_encoding() {
        use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage, codecs::png::PngEncoder};

        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("source.png");
        let profile = temp.path().join("profile");
        fs::create_dir(&profile).unwrap();
        let rgba = RgbaImage::from_pixel(24, 16, Rgba([26, 119, 223, 171]));
        let mut encoded = Vec::new();
        PngEncoder::new(&mut encoded)
            .write_image(rgba.as_raw(), 24, 16, ExtendedColorType::Rgba8)
            .unwrap();
        fs::write(&input, &encoded).unwrap();

        let bytes = raster(&input).unwrap();
        assert!(bytes.capacity() <= bytes.len() + 1);
        let original = bytes.as_ptr();
        let photo = import_bytes("source.png".into(), bytes).unwrap();
        assert_eq!(photo.source.as_ref().unwrap().as_ptr(), original);
        assert!(Arc::ptr_eq(
            photo.source.as_ref().unwrap(),
            photo.clone().source.as_ref().unwrap(),
        ));
        let before = read(&profile).unwrap();
        let saved = select(&profile, before, Some(&photo), Framing::default()).unwrap();
        let asset = saved.selected().unwrap();
        assert_eq!(fs::read(photo_path(&profile, &asset.id)).unwrap(), encoded);
        assert!(photo.saved().source.is_none());
    }
}
