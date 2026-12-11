//! Saved FTB version manifests use their exact paths and declared payload URLs.
use super::{LocalPack, OverridesDir};
use serde::Deserialize;
use std::collections::HashSet;
use ylmcl_contract::CommandError;
use ylmcl_core::{ModpackPlan, PackFile, PackLoader};
use ylmcl_storage::FileHash;

#[derive(Deserialize)]
struct Manifest {
    status: String,
    parent: u64,
    name: String,
    targets: Vec<Target>,
    files: Vec<File>,
    specs: Option<Specs>,
}
#[derive(Deserialize)]
struct Specs {
    minimum: Option<i32>,
    recommended: Option<i32>,
}
#[derive(Deserialize)]
struct Target {
    name: String,
    version: String,
    #[serde(rename = "type")]
    kind: String,
}
#[derive(Deserialize)]
struct File {
    path: String,
    name: String,
    url: String,
    #[serde(default)]
    mirrors: Vec<String>,
    sha1: String,
    size: u64,
    #[serde(default)]
    serveronly: bool,
    #[serde(default)]
    optional: bool,
}

pub(super) fn parse(bytes: &[u8]) -> Result<LocalPack, CommandError> {
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(invalid)?;
    if manifest.status != "success" {
        return Err(invalid("版本清单没有返回成功状态。"));
    }
    let mut minecraft = None;
    let mut loader = None;
    for target in manifest.targets {
        match (target.kind.as_str(), target.name.as_str()) {
            ("game", "minecraft") => {
                crate::source::validate_segment(&target.version, "FTB Minecraft version")?;
                if minecraft.replace(target.version).is_some() {
                    return Err(invalid("清单声明了多个 Minecraft 版本。"));
                }
            }
            ("modloader", id @ ("forge" | "fabric" | "neoforge")) => {
                crate::source::validate_segment(&target.version, "FTB loader version")?;
                if loader
                    .replace(PackLoader {
                        id: id.into(),
                        version: target.version,
                    })
                    .is_some()
                {
                    return Err(invalid("清单声明了多个加载器。"));
                }
            }
            ("runtime", "java") => {}
            (kind, name) => return Err(invalid(format!("尚未适配目标组件 {kind}/{name}。"))),
        }
    }
    let minecraft = minecraft.ok_or_else(|| invalid("缺少 Minecraft 目标版本。"))?;
    let mut paths = HashSet::new();
    let mut files = Vec::new();
    for file in manifest.files {
        if file.serveronly {
            continue;
        }
        let directory = file.path.replace('\\', "/");
        let directory = directory
            .strip_prefix("./")
            .unwrap_or(&directory)
            .trim_end_matches('/');
        let mut path = if directory.is_empty() {
            file.name
        } else {
            format!("{directory}/{}", file.name)
        };
        ylmcl_core::modrinth::validate_game_path(&path).map_err(invalid)?;
        if file.optional {
            if path.starts_with("mods/") && path.ends_with(".jar") {
                path.push_str(".disabled");
            } else {
                continue;
            }
        }
        if !paths.insert(path.to_ascii_lowercase()) {
            return Err(invalid(format!("文件目标重复：{path}")));
        }
        let checksum = FileHash::new("sha1", file.sha1).map_err(invalid)?;
        let mut downloads = Vec::new();
        for value in std::iter::once(file.url).chain(file.mirrors) {
            let url = reqwest::Url::parse(&value).map_err(invalid)?;
            if !matches!(url.scheme(), "http" | "https")
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err(invalid("文件下载 URL 无效。"));
            }
            downloads.push(url.into());
        }
        files.push(PackFile {
            path,
            size: Some(file.size),
            hash_format: "sha1".into(),
            hash: checksum.value,
            downloads,
        });
    }
    let memory_mb = manifest
        .specs
        .and_then(|specs| specs.recommended.or(specs.minimum));
    Ok(LocalPack {
        name: Some(format!("FTB {} · {}", manifest.parent, manifest.name)),
        plan: ModpackPlan {
            minecraft,
            loader,
            files,
        },
        overrides: OverridesDir {
            pack_icon: None,
            dir: String::new(),
            exclude: Vec::new(),
            prism_patch: None,
            mapped: Vec::new(),
            selected: None,
            memory_mb,
            archives: Vec::new(),
        },
    })
}
fn invalid(error: impl std::fmt::Display) -> CommandError {
    CommandError::invalid_argument(format!("FTB 版本清单：{error}"))
}
