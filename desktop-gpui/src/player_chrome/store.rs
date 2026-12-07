use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{self, Read},
    path::Path,
};
use ylmcl_storage::{FileLease, write_atomic_blocking};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Nav {
    Instances,
    Download,
    Java,
    Diagnostics,
    Settings,
}

impl Nav {
    pub(crate) const ALL: [(Nav, &str); 5] = [
        (Self::Instances, "游戏实例"),
        (Self::Download, "下载中心"),
        (Self::Java, "Java 环境"),
        (Self::Diagnostics, "运行与诊断"),
        (Self::Settings, "设置"),
    ];

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Instances => "chrome-nav-instances",
            Self::Download => "chrome-nav-download",
            Self::Java => "chrome-nav-java",
            Self::Diagnostics => "chrome-nav-diagnostics",
            Self::Settings => "chrome-nav-settings",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Align {
    #[default]
    Start,
    Center,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    pub title: String,
    pub align: Align,
    pub image: Option<String>,
    pub hidden: BTreeSet<Nav>,
}

impl Config {
    pub fn validate(&self) -> Result<(), String> {
        if self.title.encode_utf16().count() > 48 || self.title.chars().any(char::is_control) {
            return Err("标题限 48 个字符，并且不能换行。".into());
        }
        if self.image.as_ref().is_some_and(|v| {
            v.len() != 32
                || !v
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }) {
            return Err("标题栏图片编号无效。".into());
        }
        Ok(())
    }
}

pub(crate) fn load(data: &Path) -> Result<Config, String> {
    let file = match File::open(data.join("native-desktop/player-chrome.json")) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(format!("无法读取标题栏和导航偏好：{e}")),
    };
    let mut bytes = Vec::new();
    file.take(8193)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 8192 {
        return Err("标题栏和导航偏好文件过大。".into());
    }
    let config: Config =
        serde_json::from_slice(&bytes).map_err(|e| format!("标题栏和导航偏好格式无效：{e}"))?;
    config.validate()?;
    Ok(config)
}

pub(crate) fn save(data: &Path, expected: &Config, next: &Config) -> Result<(), String> {
    next.validate()?;
    let dir = data.join("native-desktop");
    let _lease = FileLease::acquire_exclusive(&dir.join("player-chrome.lease"))
        .map_err(|e| e.to_string())?;
    if load(data)? != *expected {
        return Err("其他窗口已修改标题栏或导航，请重新读取再应用。".into());
    }
    let bytes = serde_json::to_vec_pretty(next).map_err(|e| e.to_string())?;
    write_atomic_blocking(dir.join("player-chrome.json"), &bytes).map_err(|e| e.to_string())
}
