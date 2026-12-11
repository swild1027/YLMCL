//! The modern ATLauncher Configs.json distribution format.
use std::collections::HashSet;

use serde::Deserialize;
use ylmcl_contract::CommandError;
use ylmcl_core::{ModpackPlan, PackFile, PackLoader};
use ylmcl_storage::FileHash;

use super::{ComponentArchive, LocalPack, OverridesDir};

const CDN: &str = "https://download.nodecdn.net/containers/atl";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    version: String,
    minecraft: String,
    loader: Option<Loader>,
    memory: Option<i32>,
    configs: Option<Configs>,
    #[serde(default)]
    no_configs: bool,
    case_all_files: Option<String>,
    main_class: Option<serde_json::Value>,
    extra_arguments: Option<serde_json::Value>,
    #[serde(default)]
    libraries: Vec<serde_json::Value>,
    mods: Vec<Mod>,
}

#[derive(Deserialize)]
struct Loader {
    #[serde(rename = "type")]
    kind: String,
    metadata: LoaderMetadata,
}

#[derive(Deserialize)]
struct LoaderMetadata {
    minecraft: String,
    loader: Option<String>,
    version: Option<String>,
}

#[derive(Deserialize)]
struct Configs {
    filesize: u64,
    sha1: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mod {
    file: String,
    url: String,
    download: String,
    #[serde(rename = "type")]
    kind: String,
    filesize: Option<u64>,
    md5: Option<String>,
    sha1: Option<String>,
    sha512: Option<String>,
    fingerprint: Option<u32>,
    file_prefix: Option<String>,
    client: bool,
    #[serde(default)]
    optional: bool,
    #[serde(default)]
    selected: bool,
}

pub(super) fn parse(bytes: &[u8]) -> Result<LocalPack, CommandError> {
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(invalid)?;
    if manifest.main_class.is_some()
        || manifest.extra_arguments.is_some()
        || !manifest.libraries.is_empty()
    {
        return Err(invalid(
            "此清单带有独立启动配置或运行库，请使用完整客户端或标准导出。",
        ));
    }
    crate::source::validate_segment(&manifest.minecraft, "ATLauncher Minecraft version")?;
    crate::source::validate_segment(&manifest.version, "ATLauncher pack version")?;
    let loader = manifest
        .loader
        .map(|loader| {
            if loader.metadata.minecraft != manifest.minecraft {
                return Err(invalid("加载器的 Minecraft 版本与整合包不一致。"));
            }
            let version = match loader.kind.as_str() {
                "fabric" => loader.metadata.loader,
                "forge" | "neoforge" => loader.metadata.version,
                kind => return Err(invalid(format!("尚未适配加载器 {kind}。"))),
            }
            .ok_or_else(|| invalid("加载器缺少具体版本。"))?;
            crate::source::validate_segment(&version, "ATLauncher loader version")?;
            Ok(PackLoader {
                id: loader.kind,
                version,
            })
        })
        .transpose()?;

    let mut pack_slug: Option<String> = None;
    let mut paths = HashSet::new();
    let mut files = Vec::new();
    for item in manifest.mods.into_iter().filter(|item| item.client) {
        let directory = match item.kind.as_str() {
            "mods" => "mods",
            "resourcepack" => "resourcepacks",
            "shaderpack" => "shaderpacks",
            kind => return Err(invalid(format!("尚未适配文件类别 {kind}。"))),
        };
        if directory == "mods" && loader.is_none() {
            return Err(invalid("清单包含 Mod，但未声明标准加载器。"));
        }
        let mut file_name = format!("{}{}", item.file_prefix.as_deref().unwrap_or(""), item.file);
        match manifest.case_all_files.as_deref() {
            Some("lower") => file_name.make_ascii_lowercase(),
            Some("upper") => file_name.make_ascii_uppercase(),
            None => {}
            Some(value) => return Err(invalid(format!("未知文件名大小写规则 {value}。"))),
        }
        let file_name = crate::resource_source::safe_file_name(&file_name)?;
        let mut path = format!("{directory}/{file_name}");
        if item.optional && !item.selected {
            if directory != "mods" {
                continue;
            }
            path.push_str(".disabled");
        }
        if !paths.insert(path.to_ascii_lowercase()) {
            return Err(invalid(format!("重复文件目标 {path}。")));
        }
        let url = item.url.replace("&amp;", "&");
        let url = match item.download.as_str() {
            "server" => {
                let (slug, _) = url
                    .strip_prefix("packs/")
                    .and_then(|path| path.split_once("/files/"))
                    .ok_or_else(|| invalid("官方 CDN 文件未声明整合包目录。"))?;
                crate::source::validate_segment(slug, "ATLauncher pack slug")?;
                if pack_slug
                    .as_deref()
                    .is_some_and(|previous| previous != slug)
                {
                    return Err(invalid("清单引用多个官方整合包目录，无法定位配置 ZIP。"));
                }
                pack_slug = Some(slug.to_owned());
                format!("{CDN}/{url}")
            }
            "direct" => url,
            mode => return Err(invalid(format!("文件 {file_name} 使用 {mode} 下载方式。"))),
        };
        let url = reqwest::Url::parse(&url).map_err(invalid)?;
        if !matches!(url.scheme(), "https" | "http")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(invalid("文件下载 URL 无效。"));
        }
        let (format, hash) = item
            .sha512
            .map(|value| ("sha512", value))
            .or_else(|| item.sha1.map(|value| ("sha1", value)))
            .or_else(|| item.md5.map(|value| ("md5", value)))
            .or_else(|| item.fingerprint.map(|value| ("murmur2", value.to_string())))
            .ok_or_else(|| invalid(format!("文件 {file_name} 缺少校验值。")))?;
        let checksum = FileHash::new(format, hash).map_err(invalid)?;
        files.push(PackFile {
            path,
            size: item.filesize,
            hash_format: format.into(),
            hash: checksum.value,
            downloads: vec![url.into()],
        });
    }

    let mut archives = Vec::new();
    if !manifest.no_configs {
        let configs = manifest
            .configs
            .ok_or_else(|| invalid("缺少配置 ZIP 清单。"))?;
        if configs.filesize != 0 {
            let slug = pack_slug
                .as_deref()
                .ok_or_else(|| invalid("缺少官方整合包目录，无法定位配置 ZIP。"))?;
            archives.push(ComponentArchive {
                url: format!(
                    "{CDN}/packs/{slug}/versions/{}/Configs.zip",
                    manifest.version
                ),
                checksum: FileHash::new("sha1", configs.sha1).map_err(invalid)?,
                size: Some(configs.filesize),
            });
        }
    }
    Ok(LocalPack {
        name: pack_slug.map(|slug| format!("{slug} {}", manifest.version)),
        plan: ModpackPlan {
            minecraft: manifest.minecraft,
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
            memory_mb: manifest.memory,
            archives,
        },
    })
}

fn invalid(error: impl std::fmt::Display) -> CommandError {
    CommandError::invalid_argument(format!("ATLauncher 版本清单：{error}"))
}
