//! Profile-local playlist and managed audio copies. The saved document never
//! contains a path to the user's original file.
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use ylmcl_storage::{FileLease, write_atomic_blocking};

const MAX_TRACKS: usize = 100;
const MAX_BYTES: u64 = 96 * 1024 * 1024;
const MAX_BATCH_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Track {
    pub id: String,
    pub name: String,
    copy: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Options {
    pub volume: u8,
    pub shuffle: bool,
    pub autoplay: bool,
    pub pause_in_game: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            volume: 45,
            shuffle: false,
            autoplay: false,
            pause_in_game: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    pub(crate) tracks: Vec<Track>,
    pub options: Options,
}

fn id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_track(t: &Track) -> bool {
    valid_id(&t.id)
        && valid_id(&t.copy)
        && !t.name.is_empty()
        && t.name.chars().count() <= 255
        && !t.name.chars().any(char::is_control)
}

impl Config {
    fn validate(&self) -> Result<(), String> {
        let ids = self.tracks.iter().map(|t| &t.id).collect::<HashSet<_>>();
        let copies = self.tracks.iter().map(|t| &t.copy).collect::<HashSet<_>>();
        if self.options.volume > 100
            || self.tracks.len() > MAX_TRACKS
            || ids.len() != self.tracks.len()
            || copies.len() != self.tracks.len()
            || self.tracks.iter().any(|t| !valid_track(t))
        {
            return Err("背景音乐记录无效，未覆盖原文件。".into());
        }
        Ok(())
    }
}

fn directory(root: &Path) -> PathBuf {
    root.join("native-desktop/music")
}

pub(crate) fn path(root: &Path, track: &Track) -> PathBuf {
    directory(root)
        .join("tracks")
        .join(format!("{}.audio", track.copy))
}

pub(crate) fn read(root: &Path) -> Result<Config, String> {
    let file = match File::open(directory(root).join("library.json")) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(format!("无法读取背景音乐：{e}")),
    };
    let mut bytes = Vec::new();
    const MAX_DOCUMENT: u64 = 128 * 1024;
    file.take(MAX_DOCUMENT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_DOCUMENT {
        return Err("背景音乐记录过大。".into());
    }
    let config: Config =
        serde_json::from_slice(&bytes).map_err(|e| format!("背景音乐记录无效：{e}"))?;
    config.validate()?;
    Ok(config)
}

pub(crate) fn restore_options(
    root: &Path,
    expected: &Config,
    options: Options,
) -> Result<(), String> {
    change(root, expected.clone(), Change::Options(options)).map(|_| ())
}

pub(super) enum Change {
    Collect(Vec<PathBuf>),
    Replace(String, PathBuf),
    Remove(String),
    Options(Options),
}

pub(super) enum Changed {
    Imported(usize),
    Replaced,
    Removed,
    Options,
}

pub(super) struct Update {
    pub config: Config,
    pub changed: Changed,
    pub warning: Option<String>,
}

fn stage(dir: &Path, source: &Path) -> Result<(Track, tempfile::NamedTempFile, u64), String> {
    let extension = source.extension().and_then(|v| v.to_str()).unwrap_or("");
    if !["mp3", "ogg", "wav", "m4a"]
        .iter()
        .any(|ext| ext.eq_ignore_ascii_case(extension))
    {
        return Err("请选择 MP3、Ogg、WAV 或 M4A 文件。".into());
    }
    let track = Track {
        id: id(),
        copy: id(),
        name: source
            .file_name()
            .ok_or("请选择音乐文件。")?
            .to_string_lossy()
            .into_owned(),
    };
    if !valid_track(&track) {
        return Err("音乐文件名无效。".into());
    }
    let file = File::open(source).map_err(|e| format!("无法读取「{}」：{e}", track.name))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err("请选择不超过 96 MiB 的普通音乐文件。".into());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    let bytes = io::copy(&mut file.take(MAX_BYTES + 1), &mut temp).map_err(|e| e.to_string())?;
    if bytes > MAX_BYTES {
        return Err("单首音乐不得超过 96 MiB。".into());
    }
    verify(&track, &mut temp)?;
    Ok((track, temp, bytes))
}

fn verify(track: &Track, temp: &mut tempfile::NamedTempFile) -> Result<(), String> {
    temp.flush()
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    let mut decoded = super::audio::decode(temp.reopen().map_err(|e| e.to_string())?)
        .map_err(|e| format!("「{}」无法解码：{e}", track.name))?;
    if decoded.next().is_none() {
        return Err(format!("「{}」没有可播放的声音。", track.name));
    }
    Ok(())
}

fn remove_copy(root: &Path, track: &Track) -> Option<String> {
    match fs::remove_file(path(root, track)) {
        Ok(()) => None,
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => Some(format!("音乐库已更新，但旧副本未能清理：{e}")),
    }
}

pub(super) fn change(root: &Path, expected: Config, change: Change) -> Result<Update, String> {
    let dir = directory(root);
    let tracks = dir.join("tracks");
    let mut staged = Vec::new();
    let mut replacement = None;
    let mut removed = None;
    let mut updated_options = None;
    let changed = match change {
        Change::Collect(paths) => {
            if paths.is_empty() || expected.tracks.len().saturating_add(paths.len()) > MAX_TRACKS {
                return Err("音乐库最多保存 100 首。".into());
            }
            let mut total = 0;
            for path in paths {
                let (t, staged_copy, bytes) = stage(&tracks, &path)?;
                total += bytes;
                if total > MAX_BATCH_BYTES {
                    return Err("单次导入不能超过 256 MiB。".into());
                }
                staged.push((t, staged_copy));
            }
            Changed::Imported(staged.len())
        }
        Change::Replace(id, path) => {
            let (mut track, copy, _) = stage(&tracks, &path)?;
            track.id = id.clone();
            replacement = Some(id);
            staged.push((track, copy));
            Changed::Replaced
        }
        Change::Remove(id) => {
            removed = Some(id);
            Changed::Removed
        }
        Change::Options(options) => {
            updated_options = Some(options);
            Changed::Options
        }
    };
    commit(
        root,
        expected,
        Batch {
            staged,
            replacement,
            removed,
            options: updated_options,
            changed,
        },
    )
}

pub(super) fn migrate(
    root: &Path,
    file: &mut File,
    bundle: &crate::legacy_media::Bundle,
    use_options: bool,
) -> Result<Update, String> {
    let expected = read(root)?;
    let entries: Vec<_> = bundle
        .tracks
        .iter()
        .filter(|e| e.available() && !expected.tracks.iter().any(|t| t.id == e.id))
        .collect();
    if expected.tracks.len() + entries.len() > MAX_TRACKS {
        return Err("音乐库将超过 100 首；请先在新版腾出空间。".into());
    }
    let tracks = directory(root).join("tracks");
    if !entries.is_empty() {
        fs::create_dir_all(&tracks).map_err(|e| e.to_string())?;
    }
    let mut staged = Vec::new();
    for entry in entries {
        let track = Track {
            id: entry.id.clone(),
            name: entry.name.clone(),
            copy: id(),
        };
        let mut temp = tempfile::NamedTempFile::new_in(&tracks).map_err(|e| e.to_string())?;
        entry.copy(file, &mut temp)?;
        verify(&track, &mut temp)?;
        staged.push((track, temp));
    }
    let changed = Changed::Imported(staged.len());
    let options = use_options.then_some(Options {
        volume: bundle.music.volume,
        shuffle: bundle.music.shuffle,
        autoplay: bundle.music.autoplay,
        pause_in_game: bundle.music.pause_in_game,
    });
    if staged.is_empty() && options.is_none() {
        return Ok(Update {
            config: expected,
            changed,
            warning: None,
        });
    }
    commit(
        root,
        expected,
        Batch {
            staged,
            replacement: None,
            removed: None,
            options,
            changed,
        },
    )
}

struct Batch {
    staged: Vec<(Track, tempfile::NamedTempFile)>,
    replacement: Option<String>,
    removed: Option<String>,
    options: Option<Options>,
    changed: Changed,
}

fn commit(root: &Path, expected: Config, batch: Batch) -> Result<Update, String> {
    let dir = directory(root);
    let _lease =
        FileLease::acquire_exclusive(&dir.join("library.lease")).map_err(|e| e.to_string())?;
    let mut config = read(root)?;
    if config != expected {
        return Err("音乐库已在其他窗口改变，请重新读取后操作。".into());
    }
    let mut published = Vec::new();
    let mut previous = None;
    let result: Result<(), String> = (|| {
        if let Some(id) = batch.removed {
            let pos = config
                .tracks
                .iter()
                .position(|t| t.id == id)
                .ok_or("未找到此音乐。")?;
            previous = Some(config.tracks.remove(pos));
        }
        if let Some(options) = batch.options {
            config.options = options;
        }
        for (track, temp) in batch.staged {
            let target = path(root, &track);
            ylmcl_storage::atomic::publish_new_file(temp, &target).map_err(|e| e.to_string())?;
            published.push(target);
            if let Some(id) = &batch.replacement {
                let prior = config
                    .tracks
                    .iter_mut()
                    .find(|t| &t.id == id)
                    .ok_or("未找到此音乐。")?;
                previous = Some(std::mem::replace(prior, track));
            } else {
                config.tracks.push(track);
            }
        }
        config.validate()?;
        let data = serde_json::to_vec_pretty(&config).map_err(|e| e.to_string())?;
        write_atomic_blocking(dir.join("library.json"), &data).map_err(|e| e.to_string())
    })();
    if let Err(e) = result {
        let left = published
            .into_iter()
            .filter(|p| fs::remove_file(p).is_err())
            .count();
        return Err(if left == 0 {
            e
        } else {
            format!("{e}；{left} 个本次生成的副本未能清理。")
        });
    }
    let warning = previous.and_then(|t| remove_copy(root, &t));
    Ok(Update {
        config,
        changed: batch.changed,
        warning,
    })
}
