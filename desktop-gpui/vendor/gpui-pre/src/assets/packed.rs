//! A display-only snapshot. Independent blocks keep the scratch allocation
//! bounded and limit incompressible input to a short trial.
use lz4_flex::block::{compress_into, decompress_into, get_maximum_output_size};

const CHUNK: usize = 256 * 1024;

pub(super) struct Packed(Vec<Box<[u8]>>);

impl Packed {
    pub(super) fn try_pack(src: &[u8]) -> Option<Self> {
        if src.len() < 1024 * 1024 {
            return None;
        }
        let mut scratch = vec![0; get_maximum_output_size(CHUNK)];
        let mut blocks = Vec::with_capacity(src.len().div_ceil(CHUNK));
        let mut used = 0;
        for (index, part) in src.chunks(CHUNK).enumerate() {
            let size = compress_into(part, &mut scratch).ok()?;
            used += size;
            // Stop early on photos where a second representation would
            // barely help. Never keep both a large trial and a full copy.
            if used > ((index + 1) * CHUNK).min(src.len()) / 2 {
                return None;
            }
            blocks.push(Box::from(&scratch[..size]));
        }
        Some(Self(blocks))
    }

    pub(super) fn unpack(&self, width: u32, height: u32) -> anyhow::Result<image::RgbaImage> {
        let mut image = image::RgbaImage::new(width, height);
        let bytes: &mut [u8] = image.as_mut();
        anyhow::ensure!(
            self.0.len() == bytes.len().div_ceil(CHUNK),
            "unexpected snapshot length"
        );
        for (input, output) in self.0.iter().zip(bytes.chunks_mut(CHUNK)) {
            anyhow::ensure!(
                decompress_into(input, output)? == output.len(),
                "short pixel block"
            );
        }
        Ok(image)
    }
}
