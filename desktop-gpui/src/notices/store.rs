use super::feed::{Item, Kind};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    fs::File,
    io::{self, Read},
    path::Path,
};
use ylmcl_storage::{FileLease, write_atomic_blocking};

const SEEN_LIMIT: usize = 300;
const FILE_LIMIT: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum AnnouncementMode {
    #[default]
    Off,
    Important,
    All,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Settings {
    pub releases: bool,
    pub snapshots: bool,
    pub updates: bool,
    pub announcements: AnnouncementMode,
    pub feed: String,
}

impl Settings {
    pub fn publisher_enabled(&self) -> bool {
        self.updates || self.announcements != AnnouncementMode::Off
    }

    pub fn scheduled(&self) -> bool {
        self.releases || self.snapshots || (self.publisher_enabled() && !self.feed.is_empty())
    }
}

pub(super) fn normalize_feed(address: &str) -> Result<String, String> {
    let address = address.trim();
    if address.is_empty() {
        return Ok(String::new());
    }
    let mut url = reqwest::Url::parse(address).map_err(|_| "通知源地址无效。")?;
    if address.len() > 2048
        || url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("请输入不含账号密码的 HTTPS 地址。".into());
    }
    url.set_fragment(None);
    if url.as_str().len() > 2048 {
        return Err("通知源地址过长。".into());
    }
    Ok(url.into())
}

#[derive(Clone, Debug, Hash, Eq, PartialEq, Serialize, Deserialize)]
struct Seen(Kind, String);

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    settings: Settings,
    seen: VecDeque<Seen>,
}

fn read(root: &Path) -> Result<Document, String> {
    let file = match File::open(root.join("native-desktop/notices.json")) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Document::default()),
        Err(e) => return Err(format!("无法读取订阅偏好：{e}")),
    };
    let mut data = Vec::new();
    file.take(FILE_LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > FILE_LIMIT {
        return Err("订阅偏好文件超出大小限制。".into());
    }
    let doc: Document =
        serde_json::from_slice(&data).map_err(|e| format!("本机订阅偏好格式无效：{e}"))?;
    if normalize_feed(&doc.settings.feed)? != doc.settings.feed || doc.seen.len() > SEEN_LIMIT {
        return Err("本机订阅偏好记录无效。".into());
    }
    Ok(doc)
}

pub(super) fn load(root: &Path) -> Result<Settings, String> {
    read(root).map(|d| d.settings)
}

fn edit<T>(
    root: &Path,
    expected: &Settings,
    update: impl FnOnce(&mut Document) -> T,
) -> Result<T, String> {
    let dir = root.join("native-desktop");
    let _lease =
        FileLease::acquire_exclusive(&dir.join("notices.lease")).map_err(|e| e.to_string())?;
    let mut doc = read(root)?;
    if doc.settings != *expected {
        return Err("订阅偏好已被其他窗口更改，请重新读取后再检查或保存。".into());
    }
    let before = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
    let result = update(&mut doc);
    let after = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
    if before != after {
        if after.len() as u64 > FILE_LIMIT {
            return Err("订阅记录超出大小限制。".into());
        }
        write_atomic_blocking(dir.join("notices.json"), &after).map_err(|e| e.to_string())?;
    }
    Ok(result)
}

pub(super) fn save(root: &Path, expected: &Settings, next: Settings) -> Result<Settings, String> {
    edit(root, expected, |doc| {
        if doc.settings.feed != next.feed {
            doc.seen.retain(|key| !key.0.publisher());
        }
        doc.settings = next.clone();
        next
    })
}

pub(super) fn remember(
    root: &Path,
    expected: &Settings,
    items: &[Item],
    automatic: bool,
) -> Result<Vec<String>, String> {
    let items: Vec<_> = items.iter().filter(|item| item.actionable).collect();
    if items.is_empty() {
        return Ok(Vec::new());
    }
    edit(root, expected, |doc| {
        let baselines: HashSet<_> = doc.seen.iter().map(|key| key.0).collect();
        let mut seen: HashSet<_> = doc.seen.iter().cloned().collect();
        let mut fresh = Vec::new();
        for item in items {
            let key = Seen(item.kind, item.id.clone());
            if seen.insert(key.clone()) {
                if !automatic || item.kind == Kind::Launcher || baselines.contains(&item.kind) {
                    fresh.push(item.title.clone());
                }
                doc.seen.push_back(key);
            }
        }
        while doc.seen.len() > SEEN_LIMIT {
            doc.seen.pop_front();
        }
        fresh
    })
}
