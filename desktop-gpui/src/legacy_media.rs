//! An explicitly selected media-only export from the old WebView.
//! Lengths are checked against the ordinary file before any media is read.
use crate::home_scene::{Framing, Preset};
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

const MAGIC: &[u8; 12] = b"YLMCLMEDIA1\n";
const MAX_MANIFEST: u32 = 256 * 1024;
const MIB: u64 = 1024 * 1024;

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    pub id: String,
    pub name: String,
    bytes: u64,
    #[serde(skip)]
    offset: u64,
}

impl Entry {
    pub fn available(&self) -> bool {
        self.bytes != 0
    }

    pub fn copy(&self, package: &mut File, target: &mut impl Write) -> Result<(), String> {
        let mut copy = || -> io::Result<u64> {
            package.seek(SeekFrom::Start(self.offset))?;
            io::copy(&mut package.take(self.bytes), target)
        };
        match copy() {
            Ok(n) if n == self.bytes => Ok(()),
            Ok(_) => Err("迁移包不完整，请从旧版重新导出。".into()),
            Err(e) => Err(format!("无法复制「{}」：{e}", self.name)),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Scene {
    pub active: Option<String>,
    pub unavailable_preset: bool,
    pub rotate: bool,
    pub framing: Framing,
}

impl Scene {
    pub(crate) fn preset(&self) -> Option<Preset> {
        self.active.as_deref().and_then(Preset::from_id)
    }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Music {
    pub volume: u8,
    pub autoplay: bool,
    pub shuffle: bool,
    pub pause_in_game: bool,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bundle {
    pub pictures: Vec<Entry>,
    pub tracks: Vec<Entry>,
    pub scene: Scene,
    pub music: Music,
}

impl Bundle {
    pub(crate) fn can_apply_scene(&self) -> bool {
        !self.scene.unavailable_preset
            && self.scene.active.as_ref().is_none_or(|id| {
                self.scene.preset().is_some()
                    || self
                        .pictures
                        .iter()
                        .any(|entry| &entry.id == id && entry.available())
            })
    }
}

pub(crate) fn open(source: &Path) -> Result<(File, Bundle), String> {
    if !fs::symlink_metadata(source).is_ok_and(|m| m.file_type().is_file()) {
        return Err("请选择旧版导出的普通媒体迁移文件。".into());
    }
    let mut file = File::open(source).map_err(|e| format!("无法打开迁移包：{e}"))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("请选择旧版导出的普通媒体迁移文件。".into());
    }
    let mut magic = [0; MAGIC.len()];
    let mut size = [0; 4];
    file.read_exact(&mut magic)
        .and_then(|_| file.read_exact(&mut size))
        .map_err(|_| "不是完整的 YLMCL 媒体迁移包。")?;
    let size = u32::from_le_bytes(size);
    if &magic != MAGIC || !(1..=MAX_MANIFEST).contains(&size) {
        return Err("不是支持的 YLMCL 媒体迁移包。".into());
    }
    let mut contents = vec![0; size as usize];
    file.read_exact(&mut contents)
        .map_err(|_| "迁移包清单不完整。")?;
    let mut bundle: Bundle =
        serde_json::from_slice(&contents).map_err(|e| format!("媒体清单无效：{e}"))?;
    let mut offset = (MAGIC.len() + 4) as u64 + u64::from(size);
    let mut seen = HashSet::new();
    for (entries, max_bytes) in [
        (&mut bundle.pictures, 24 * MIB),
        (&mut bundle.tracks, 96 * MIB),
    ] {
        if entries.len() > 100 {
            return Err("图库和音乐库分别最多 100 项。".into());
        }
        for entry in entries {
            if entry.id.len() != 32
                || !entry
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                || !seen.insert(entry.id.clone())
                || entry.name.is_empty()
                || entry.name.chars().count() > 255
                || entry.name.chars().any(char::is_control)
                || entry.bytes > max_bytes
            {
                return Err("媒体清单含无效的素材条目。".into());
            }
            entry.offset = offset;
            offset += entry.bytes; // bounded by the per-entry and per-library maxima above
        }
    }
    if meta.len() != offset {
        return Err("媒体文件长度与清单不符，请从旧版重新导出。".into());
    }
    if bundle.music.volume > 100
        || !bundle.scene.framing.valid()
        || bundle.scene.active.as_ref().is_some_and(|id| {
            bundle.scene.unavailable_preset
                || (bundle.scene.preset().is_none() && !bundle.pictures.iter().any(|p| &p.id == id))
        })
    {
        return Err("媒体清单含无效的取景或音乐偏好。".into());
    }
    Ok((file, bundle))
}
