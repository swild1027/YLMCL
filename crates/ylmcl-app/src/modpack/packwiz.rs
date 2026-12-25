//! Native packwiz source ZIPs. Metadata is checked before reserving an instance;
//! only indexed game files are copied, and payloads use the shared downloader.
use super::{LocalPack, OverridesDir, MAX_INDEX_BYTES};
use crate::{curseforge, AppService};
use serde::{de::DeserializeOwned, Deserialize};
use std::collections::{BTreeMap, HashSet};
use ylmcl_contract::CommandError;
use ylmcl_core::{ModpackPlan, PackFile, PackLoader};
use ylmcl_orchestrator::zip::PackArchive;
use ylmcl_storage::{hash_bytes, FileHash};

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Pack {
    name: String,
    pack_format: Option<String>,
    index: IndexRef,
    versions: BTreeMap<String, String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct IndexRef {
    file: String,
    hash_format: String,
    hash: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Index {
    hash_format: String,
    #[serde(default)]
    files: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Entry {
    file: String,
    hash: String,
    hash_format: Option<String>,
    #[serde(default)]
    metafile: bool,
    alias: Option<String>,
}
#[derive(Deserialize)]
struct Meta {
    filename: String,
    side: Option<String>,
    download: Download,
    option: Option<Optional>,
    update: Option<Update>,
}
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Download {
    hash_format: String,
    hash: String,
    url: Option<String>,
    mode: Option<String>,
}
#[derive(Deserialize)]
struct Optional {
    optional: bool,
    #[serde(default)]
    default: bool,
}
#[derive(Deserialize)]
struct Update {
    curseforge: Option<Curse>,
}
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Curse {
    project_id: u32,
    file_id: u32,
}

pub(super) async fn identify(
    service: &AppService,
    archive: &mut PackArchive,
) -> Result<Option<LocalPack>, CommandError> {
    let manifest = {
        let mut manifests = archive
            .entry_names()
            .filter(|path| path.rsplit('/').next() == Some("pack.toml"));
        let Some(manifest) = manifests.next() else {
            return Ok(None);
        };
        if manifests.next().is_some() {
            return Err(invalid("压缩包包含多个 pack.toml，请单独打包所需整合包。"));
        }
        manifest.to_owned()
    };
    let root = manifest
        .strip_suffix("pack.toml")
        .expect("matched manifest");
    let pack: Pack = parse(&archive.read(&manifest, MAX_INDEX_BYTES).map_err(invalid)?)?;
    if let Some(format) = pack.pack_format.as_deref() {
        let version = format
            .strip_prefix("packwiz:")
            .and_then(|value| semver::Version::parse(value).ok())
            .ok_or_else(|| invalid("pack-format 无效。"))?;
        if version.major != 1 {
            return Err(invalid(format!("不支持 packwiz 格式 {format}。")));
        }
    }
    let mut versions = pack.versions;
    let minecraft = versions
        .remove("minecraft")
        .ok_or_else(|| invalid("未声明 Minecraft 版本。"))?;
    crate::source::validate_segment(&minecraft, "packwiz Minecraft version")?;
    let mut loader = None;
    for (id, version) in versions {
        if !matches!(id.as_str(), "fabric" | "forge" | "neoforge") {
            return Err(invalid(format!("尚未适配组件 {id}。")));
        }
        crate::source::validate_segment(&version, "packwiz loader version")?;
        if loader.replace(PackLoader { id, version }).is_some() {
            return Err(invalid("清单包含多个加载器。"));
        }
    }
    let index_path = join("", &pack.index.file)?;
    let index_bytes = checked_read(
        archive,
        &format!("{root}{index_path}"),
        &pack.index.hash_format,
        &pack.index.hash,
    )?;
    let index: Index = parse(&index_bytes)?;
    let mut selected = BTreeMap::new();
    let mut files = Vec::new();
    let mut paths = HashSet::new();
    let mut references = Vec::new();
    for entry in index.files {
        let path = join(parent(&index_path), &entry.file)?;
        let format = entry.hash_format.as_deref().unwrap_or(&index.hash_format);
        let expected = FileHash::new(format, entry.hash).map_err(invalid)?;
        if !entry.metafile {
            let target = match entry.alias {
                Some(alias) => join(parent(&path), &alias)?,
                None => path.clone(),
            };
            checked_target(&target, &mut paths)?;
            selected.insert(target.clone(), format!("{root}{path}"));
            files.push(PackFile {
                path: target,
                size: None,
                hash_format: expected.algorithm.name().into(),
                hash: expected.value,
                downloads: Vec::new(),
            });
            continue;
        }
        if entry.alias.is_some() {
            return Err(invalid("metafile 不能同时声明 alias。"));
        }
        let bytes = checked_read(
            archive,
            &format!("{root}{path}"),
            expected.algorithm.name(),
            &expected.value,
        )?;
        let meta: Meta = parse(&bytes)?;
        match meta.side.as_deref().unwrap_or("both") {
            "server" => continue,
            "client" | "both" => {}
            side => return Err(invalid(format!("未知运行端 {side}。"))),
        }
        let mut target = join(parent(&path), &meta.filename)?;
        if meta
            .option
            .as_ref()
            .is_some_and(|option| option.optional && !option.default)
        {
            // Mod management can enable these later with one click. Arbitrary
            // optional config/resource files have no disabled-file convention.
            if target.starts_with("mods/") && target.ends_with(".jar") {
                target.push_str(".disabled");
            } else {
                continue;
            }
        }
        checked_target(&target, &mut paths)?;
        let checksum =
            FileHash::new(&meta.download.hash_format, meta.download.hash).map_err(invalid)?;
        let downloads = match meta.download.mode.as_deref().unwrap_or("url") {
            "url" => vec![http_url(
                meta.download
                    .url
                    .as_deref()
                    .ok_or_else(|| invalid("缺少文件下载 URL。"))?,
            )?],
            "metadata:curseforge" => {
                let curse = meta
                    .update
                    .and_then(|update| update.curseforge)
                    .ok_or_else(|| invalid("CurseForge 元数据缺少项目与文件编号。"))?;
                references.push(((curse.project_id, curse.file_id), files.len()));
                Vec::new()
            }
            mode => return Err(invalid(format!("不支持下载模式 {mode}。"))),
        };
        files.push(PackFile {
            path: target,
            size: None,
            hash_format: checksum.algorithm.name().into(),
            hash: checksum.value,
            downloads,
        });
    }
    let mut keys = Vec::new();
    let mut seen = HashSet::new();
    for (key, _) in &references {
        if seen.insert(*key) {
            keys.push(*key);
        }
    }
    let resolved =
        curseforge::pack::prepare_references(keys.clone(), || service.curseforge()).await?;
    let resolved: BTreeMap<_, _> = keys.into_iter().zip(resolved).collect();
    for (key, index) in references {
        let source = &resolved[&key];
        files[index].downloads = source.downloads.clone();
        files[index].size = source.size;
    }
    Ok(Some(LocalPack {
        name: Some(pack.name),
        plan: ModpackPlan {
            minecraft,
            loader,
            files,
        },
        overrides: OverridesDir {
            pack_icon: None,
            dir: String::new(),
            // Packwiz is an allowlist. Do not clone and linearly exclude the whole ZIP.
            exclude: Vec::new(),
            prism_patch: None,
            mapped: Vec::new(),
            selected: Some(selected),
            memory_mb: None,
            archives: Vec::new(),
        },
    }))
}

fn checked_read(
    archive: &mut PackArchive,
    path: &str,
    format: &str,
    hash: &str,
) -> Result<Vec<u8>, CommandError> {
    let expected = FileHash::new(format, hash).map_err(invalid)?;
    let bytes = archive.read(path, MAX_INDEX_BYTES).map_err(invalid)?;
    if hash_bytes(&bytes, expected.algorithm) != expected.value {
        return Err(invalid(format!("元数据 {path} 校验失败。")));
    }
    Ok(bytes)
}
fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, CommandError> {
    toml::from_str(std::str::from_utf8(bytes).map_err(invalid)?).map_err(invalid)
}
fn parent(path: &str) -> &str {
    path.rsplit_once('/')
        .map(|(parent, _)| parent)
        .unwrap_or("")
}
fn join(parent: &str, path: &str) -> Result<String, CommandError> {
    let path = path.replace('\\', "/");
    if path.starts_with('/') || path.contains(':') {
        return Err(invalid("文件路径必须位于整合包目录内。"));
    }
    let mut parts: Vec<_> = parent.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(invalid("文件路径越出整合包目录。"));
                }
            }
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        return Err(invalid("文件路径为空。"));
    }
    Ok(parts.join("/"))
}
fn checked_target(path: &str, paths: &mut HashSet<String>) -> Result<(), CommandError> {
    ylmcl_core::modrinth::validate_game_path(path).map_err(invalid)?;
    if !paths.insert(path.to_ascii_lowercase()) {
        return Err(invalid(format!("重复目标路径 {path}。")));
    }
    Ok(())
}
fn http_url(value: &str) -> Result<String, CommandError> {
    let url = reqwest::Url::parse(value).map_err(invalid)?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid("下载地址需要不含凭据的 HTTP(S) URL。"));
    }
    Ok(url.into())
}
fn invalid(error: impl std::fmt::Display) -> CommandError {
    CommandError::invalid_argument(format!("packwiz 整合包：{error}"))
}
