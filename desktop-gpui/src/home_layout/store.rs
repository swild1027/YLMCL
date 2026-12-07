//! Layouts describe the two optional shelves and a text note, not arbitrary UI.
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};
use ylmcl_storage::{FileLease, write_atomic_blocking};

const LIMIT: u64 = 64 * 1024;
const FORMAT: &str = "ylmcl-home/1";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Shelf {
    #[default]
    Library,
    Resources,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Layout {
    pub(super) library: bool,
    pub(super) resources: bool,
    pub(super) order: Shelf,
    #[serde(default)]
    pub(super) note: Option<String>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            library: true,
            resources: true,
            order: Shelf::Library,
            note: None,
        }
    }
}

impl Layout {
    pub(crate) fn shelves(
        &self,
        has_instance: bool,
        resources_ready: bool,
    ) -> impl Iterator<Item = Shelf> {
        match self.order {
            Shelf::Library => [Shelf::Library, Shelf::Resources],
            Shelf::Resources => [Shelf::Resources, Shelf::Library],
        }
        .into_iter()
        .filter(move |shelf| match shelf {
            Shelf::Library => has_instance && self.library,
            Shelf::Resources => resources_ready && self.resources,
        })
    }

    pub(crate) fn note(&self) -> Option<&str> {
        self.note.as_deref().filter(|note| !note.trim().is_empty())
    }

    pub(crate) fn normalize_note(&mut self) {
        if self.note().is_none() {
            self.note = None;
        }
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self
            .note
            .as_ref()
            .is_some_and(|note| note.encode_utf16().count() > 240)
        {
            return Err("首页留言最多 240 个字符单位。".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Source {
    #[default]
    BuiltIn,
    Local,
    Subscription {
        address: String,
    },
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Config {
    pub layout: Layout,
    pub source: Source,
}

#[derive(Deserialize, Serialize)]
struct Exchange {
    format: String,
    layout: Layout,
}

fn bytes(file: File) -> Result<Vec<u8>, String> {
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err("请选择不超过 64 KiB 的普通 JSON 文件。".into());
    }
    let mut contents = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut contents)
        .map_err(|e| e.to_string())?;
    if contents.len() as u64 > LIMIT {
        return Err("布局文件超过 64 KiB。".into());
    }
    Ok(contents)
}

pub(super) fn read_local(path: &Path) -> Result<Layout, String> {
    let file = File::open(path).map_err(|e| format!("无法打开布局文件：{e}"))?;
    let contents = bytes(file)?;
    let value = serde_json::from_slice(contents.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&contents))
        .map_err(|e| format!("布局 JSON 无效：{e}"))?;
    decode(value)
}

pub(super) fn decode(value: serde_json::Value) -> Result<Layout, String> {
    let mut exchange: Exchange =
        serde_json::from_value(value).map_err(|e| format!("主页布局格式无效：{e}"))?;
    if exchange.format != FORMAT {
        return Err("需要 ylmcl-home/1 布局文件。".into());
    }
    exchange.layout.validate()?;
    // Normalize empty text; the exchange format below always emits a string.
    exchange.layout.normalize_note();
    Ok(exchange.layout)
}

pub(super) fn encode(layout: &Layout) -> Result<String, String> {
    let mut layout = layout.clone();
    layout.note.get_or_insert_with(String::new);
    layout.validate()?;
    serde_json::to_string_pretty(&Exchange {
        format: FORMAT.into(),
        layout,
    })
    .map_err(|e| e.to_string())
}

pub(super) fn address(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("请输入布局订阅地址。".into());
    }
    let mut url = reqwest::Url::parse(raw).map_err(|_| "布局订阅地址无效。")?;
    if raw.len() > 2048
        || url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("布局订阅需要不含账号密码的 HTTPS 地址。".into());
    }
    url.set_fragment(None);
    if url.as_str().len() > 2048 {
        return Err("布局订阅地址过长。".into());
    }
    Ok(url.into())
}

fn read(root: &Path) -> Result<Config, String> {
    let file = match File::open(root.join("native-desktop/home-layout.json")) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(format!("无法读取首页布局偏好：{e}")),
    };
    let config: Config =
        serde_json::from_slice(&bytes(file)?).map_err(|e| format!("本机首页布局记录无效：{e}"))?;
    validate(&config)?;
    Ok(config)
}

fn validate(config: &Config) -> Result<(), String> {
    config.layout.validate()?;
    if let Source::Subscription { address: saved } = &config.source
        && address(saved)? != *saved
    {
        return Err("本机首页布局订阅地址无效。".into());
    }
    Ok(())
}

pub(crate) fn load(root: &Path) -> Result<Config, String> {
    read(root)
}

pub(crate) fn save(root: &Path, expected: &Config, next: &Config) -> Result<(), String> {
    validate(next)?;
    if expected == next {
        return Ok(());
    }
    let dir = root.join("native-desktop");
    let _lease =
        FileLease::acquire_exclusive(&dir.join("home-layout.lease")).map_err(|e| e.to_string())?;
    if read(root)? != *expected {
        return Err("首页布局已在其他窗口更改，请重新读取后再应用。".into());
    }
    let data = serde_json::to_vec_pretty(next).map_err(|e| e.to_string())?;
    write_atomic_blocking(dir.join("home-layout.json"), &data).map_err(|e| e.to_string())
}
