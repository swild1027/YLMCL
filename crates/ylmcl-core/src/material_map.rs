//! A public byte map contains neither file names, download URLs nor instructions.
use serde::{Deserialize, Serialize};

pub const BLOCK_BYTES: usize = 256 * 1024;
pub const MAX_BLOCK_BYTES: usize = 4 * BLOCK_BYTES;
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MaterialChunk {
    pub size: u32,
    pub sha1: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zip: Option<ZipClockMap>,
}

/// Only DOS clock fields in validated local headers. No arbitrary byte patching.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ZipClockMap {
    pub normalized_sha1: String,
    pub clocks: Vec<(u32, u32)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MaterialMap {
    pub sha1: String,
    pub size: u64,
    /// Ordered raw byte ranges. Boundaries follow content rather than ZIP member offsets.
    pub blocks: Vec<MaterialChunk>,
}

impl MaterialMap {
    pub fn validate(&self) -> bool {
        let digest = |v: &str| {
            v.len() == 40
                && v.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        self.size > 0
            && self.size <= 8 * 1024 * 1024 * 1024
            && self.blocks.len() <= 131072
            && self.blocks.iter().map(|b| u64::from(b.size)).sum::<u64>() == self.size
            && digest(&self.sha1)
            && self.blocks.iter().all(|b| {
                b.size > 0
                    && b.size as usize <= MAX_BLOCK_BYTES
                    && digest(&b.sha1)
                    && b.zip.as_ref().is_none_or(|z| {
                        digest(&z.normalized_sha1)
                            && !z.clocks.is_empty()
                            && z.clocks.len() <= b.size as usize / 30
                            && z.clocks
                                .iter()
                                .all(|(at, _)| at.checked_add(30).is_some_and(|n| n <= b.size))
                            && z.clocks
                                .windows(2)
                                .all(|w| w[0].0.saturating_add(30) <= w[1].0)
                    })
            })
    }
}
