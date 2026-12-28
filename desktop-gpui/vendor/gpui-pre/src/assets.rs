use crate::{DevicePixels, Pixels, Result, SharedString, Size, size};
use smallvec::SmallVec;

use image::{Delay, Frame};
use std::{
    borrow::Cow,
    fmt,
    hash::Hash,
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
};

/// A source of assets for this app to use.
pub trait AssetSource: 'static + Send + Sync {
    /// Load the given asset from the source path.
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>>;

    /// List the assets at the given path.
    fn list(&self, path: &str) -> Result<Vec<SharedString>>;
}

impl AssetSource for () {
    fn load(&self, _path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

/// A unique identifier for the image cache
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ImageId(pub usize);

#[derive(PartialEq, Eq, Hash, Clone)]
#[expect(missing_docs)]
pub struct RenderImageParams {
    pub image_id: ImageId,
    pub frame_index: usize,
}

// A compressed image is already retained by the asset cache. Transfer its
// only displayed frame to the atlas on the first upload, then keep just the
// encoded source. An atlas miss (new window/device) can recreate the exact
// same BGRA bytes without a new asset id or a placeholder frame.
mod packed;

enum Snapshot {
    Encoded(std::sync::Arc<crate::Image>),
    Pixels(packed::Packed),
}

struct Reloadable {
    source: Snapshot,
    size: Size<DevicePixels>,
    delay: Delay,
    initial: std::sync::Mutex<Option<image::RgbaImage>>,
    // Only API clients explicitly borrowing pixels require stable storage.
    borrowed: std::sync::OnceLock<image::RgbaImage>,
}
impl Reloadable {
    fn pixels(&self) -> Result<image::RgbaImage> {
        if let Some(first) = self.initial.lock().unwrap().take() {
            return Ok(first);
        }
        let source = match &self.source {
            Snapshot::Encoded(source) => source,
            Snapshot::Pixels(blocks) => {
                return blocks.unpack(self.size.width.0 as u32, self.size.height.0 as u32);
            }
        };
        let mut frames = source.decode_raster(true)?;
        let frame = frames
            .pop()
            .ok_or_else(|| anyhow::anyhow!("Raster decoder yielded no image"))?;
        anyhow::ensure!(
            frames.is_empty()
                && frame.buffer().dimensions()
                    == (self.size.width.0 as u32, self.size.height.0 as u32),
            "inconsistent image frame"
        );
        Ok(frame.into_buffer())
    }
}

/// A cached and processed image, in BGRA format
pub struct RenderImage {
    /// The ID associated with this image
    pub id: ImageId,
    /// The scale factor of this image on render.
    pub(crate) scale_factor: f32,
    data: SmallVec<[Frame; 1]>,
    reloadable: Option<Box<Reloadable>>,
}

impl PartialEq for RenderImage {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for RenderImage {}

impl RenderImage {
    /// Create a new image from the given data.
    pub fn new(data: impl Into<SmallVec<[Frame; 1]>>) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

        Self {
            id: ImageId(NEXT_ID.fetch_add(1, SeqCst)),
            scale_factor: 1.0,
            data: data.into(),
            reloadable: None,
        }
    }

    pub(crate) fn allow_atlas_transfer(&mut self, source: std::sync::Arc<crate::Image>) {
        use crate::ImageFormat;
        if !matches!(
            source.format,
            ImageFormat::Webp | ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif
        ) || self.data.len() != 1
            || self.data[0].buffer().as_raw().len() < 1024 * 1024
            || source.bytes.len() > self.data[0].buffer().as_raw().len() / 2
        {
            return;
        }
        self.install_snapshot(Snapshot::Encoded(source));
    }

    /// Prepare an immutable BGRA image on a worker. After upload a compact
    /// lossless snapshot can replace the CPU pixels without any file access.
    pub fn from_prepared_pixels(pixels: image::RgbaImage) -> Self {
        let snapshot = packed::Packed::try_pack(pixels.as_raw());
        let mut result = Self::new(vec![Frame::new(pixels)]);
        if let Some(snapshot) = snapshot {
            result.install_snapshot(Snapshot::Pixels(snapshot));
        }
        result
    }

    /// Temporary CPU filters do not need a stable slice for the lifetime
    /// of the image. Consume the initial pixels or rebuild them on demand.
    pub fn with_frame<R>(&self, apply: impl FnOnce(&image::RgbaImage) -> R) -> Result<R> {
        if let Some(data) = &self.reloadable {
            if let Some(stable) = data.borrowed.get() {
                return Ok(apply(stable));
            }
            return Ok(apply(&data.pixels()?));
        }
        Ok(apply(
            self.data
                .first()
                .ok_or_else(|| anyhow::anyhow!("empty image"))?
                .buffer(),
        ))
    }

    fn install_snapshot(&mut self, source: Snapshot) {
        let size = self.size(0);
        let frame = self.data.pop().unwrap();
        self.reloadable = Some(Box::new(Reloadable {
            source,
            size,
            delay: frame.delay(),
            initial: std::sync::Mutex::new(Some(frame.into_buffer())),
            borrowed: Default::default(),
        }));
    }

    pub(crate) fn upload_bytes(&self, index: usize) -> Result<Cow<'_, [u8]>> {
        if let Some(data) = &self.reloadable {
            anyhow::ensure!(index == 0, "invalid frame index");
            if let Some(stable) = data.borrowed.get() {
                return Ok(Cow::Borrowed(stable.as_raw()));
            }
            return data.pixels().map(|image| Cow::Owned(image.into_raw()));
        }
        Ok(Cow::Borrowed(
            self.as_bytes(index)
                .ok_or_else(|| anyhow::anyhow!("invalid frame index"))?,
        ))
    }

    /// Convert this image into a byte slice.
    pub fn as_bytes(&self, frame_index: usize) -> Option<&[u8]> {
        self.frame_buffer(frame_index)
            .map(|b| b.as_raw().as_slice())
    }

    /// Borrow the original BGRA storage for a read-only image operation.
    /// No full-size Vec copy is needed by filters that accept ImageBuffer.
    pub fn frame_buffer(&self, frame_index: usize) -> Option<&image::RgbaImage> {
        if let Some(data) = &self.reloadable {
            if frame_index != 0 {
                return None;
            }
            if data.borrowed.get().is_none() {
                let _ = data.borrowed.set(data.pixels().ok()?);
            }
            return data.borrowed.get();
        }
        self.data.get(frame_index).map(Frame::buffer)
    }

    /// Get the size of this image, in pixels.
    pub fn size(&self, frame_index: usize) -> Size<DevicePixels> {
        if frame_index == 0
            && let Some(data) = &self.reloadable
        {
            return data.size;
        }
        self.data
            .get(frame_index)
            .map(|frame| {
                let (width, height) = frame.buffer().dimensions();
                size(width.into(), height.into())
            })
            .unwrap_or_default()
    }

    /// Get the size of this image, in pixels for display, adjusted for the scale factor.
    pub(crate) fn render_size(&self, frame_index: usize) -> Size<Pixels> {
        self.size(frame_index)
            .map(|v| (v.0 as f32 / self.scale_factor).into())
    }

    /// Get the delay of this frame from the previous
    pub fn delay(&self, frame_index: usize) -> Delay {
        if frame_index == 0
            && let Some(data) = &self.reloadable
        {
            return data.delay;
        }
        self.data
            .get(frame_index)
            .map(|frame| frame.delay())
            .unwrap_or(Delay::from_numer_denom_ms(100, 1))
    }

    /// Get the number of frames for this image.
    pub fn frame_count(&self) -> usize {
        self.data.len() + usize::from(self.reloadable.is_some())
    }
}

impl fmt::Debug for RenderImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImageData")
            .field("id", &self.id)
            .field("size", &(self.frame_count() > 0).then(|| self.size(0)))
            .finish()
    }
}

#[cfg(test)]
mod atlas_transfer_tests {
    use super::*;
    use crate::{Image, ImageFormat};
    use std::io::Cursor;
    use std::sync::Arc;

    fn check_reload(source: Image) {
        let mut image = RenderImage::new(source.decode_raster(true).unwrap());
        let (size, delay) = (image.size(0), image.delay(0));
        let expected = image.as_bytes(0).unwrap().to_vec();
        image.allow_atlas_transfer(Arc::new(source));
        assert!(image.data.is_empty());
        assert_eq!(image.frame_count(), 1);
        assert_eq!(image.size(0), size);
        assert_eq!(image.delay(0), delay);
        assert_eq!(&*image.upload_bytes(0).unwrap(), &expected);
        assert!(
            image
                .reloadable
                .as_ref()
                .unwrap()
                .initial
                .lock()
                .unwrap()
                .is_none()
        );
        assert_eq!(&*image.upload_bytes(0).unwrap(), &expected);
        assert_eq!(image.as_bytes(0).unwrap(), &expected);
        assert!(matches!(image.upload_bytes(0).unwrap(), Cow::Borrowed(_)));
        assert!(image.upload_bytes(1).is_err());
    }

    #[test]
    fn large_cover_has_identical_pixels_after_upload_and_device_recovery() {
        let rgb = image::RgbImage::from_pixel(512, 512, image::Rgb([15, 42, 79]));
        for (format, encoder) in [
            (ImageFormat::Png, image::ImageFormat::Png),
            (ImageFormat::Jpeg, image::ImageFormat::Jpeg),
            (ImageFormat::Webp, image::ImageFormat::WebP),
        ] {
            let mut out = Cursor::new(Vec::new());
            rgb.write_to(&mut out, encoder).unwrap();
            check_reload(Image::from_bytes(format, out.into_inner()));
        }
    }

    #[test]
    fn large_gif_recreates_only_the_poster_and_leaves_playback_intact() {
        let mut bytes = Vec::new();
        image::codecs::gif::GifEncoder::new(&mut bytes)
            .encode_frames([0, 255].map(|r| {
                Frame::new(image::RgbaImage::from_pixel(
                    512,
                    512,
                    image::Rgba([r, 50, 70, 255]),
                ))
            }))
            .unwrap();
        let source = Image::from_bytes(ImageFormat::Gif, bytes);
        let mut animated = RenderImage::new(source.decode_raster(false).unwrap());
        check_reload(source.clone());
        animated.allow_atlas_transfer(Arc::new(source));
        assert!(animated.reloadable.is_none());
        assert_eq!(animated.frame_count(), 2);
        assert_ne!(animated.as_bytes(0), animated.as_bytes(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smallvec::SmallVec;

    #[test]
    fn empty_render_image_does_not_panic() {
        let image = RenderImage::new(SmallVec::new());
        assert_eq!(image.frame_count(), 0);
        assert_eq!(image.size(0), Size::default());
        assert_eq!(image.as_bytes(0), None);
        assert_eq!(image.render_size(0), Size::default());
        assert_eq!(image.delay(0), Delay::from_numer_denom_ms(100, 1));
        let _ = format!("{image:?}");
    }
}
