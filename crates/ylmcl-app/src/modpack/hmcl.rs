use std::collections::HashSet;

use serde::{de::DeserializeOwned, Deserialize};
use serde_json::Value;
use ylmcl_contract::{AcquisitionError, AcquisitionFailureReason, CommandError};
use ylmcl_core::{ModpackPlan, PackFile, PackLoader, SafeRelativePath};
use ylmcl_orchestrator::zip::PackArchive;

use super::{checked_overrides_prefix, LocalPack, MAX_INDEX_BYTES};
use crate::source::validate_segment;
use crate::{curseforge, AppService};

const HMCL_GAME_MANIFEST: &str = "minecraft/pack.json";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HmclMetadata {
    name: Option<String>,
    game_version: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HmclGame {
    jar: Option<String>,
    main_class: Option<String>,
    patches: Option<Vec<Component>>,
}

#[derive(Deserialize)]
struct Component {
    id: String,
    version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct McbbsManifest {
    name: Option<String>,
    manifest_type: String,
    manifest_version: u32,
    addons: Vec<Component>,
    files: Vec<McbbsFile>,
    file_api: Option<String>,
    #[serde(default)]
    libraries: Vec<Value>,
    #[serde(default)]
    launch_info: LaunchInfo,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LaunchInfo {
    #[serde(default)]
    launch_argument: Vec<String>,
    #[serde(default)]
    java_argument: Vec<String>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum McbbsFile {
    Addon {
        path: String,
        hash: Option<String>,
    },
    Curse {
        #[serde(rename = "projectID")]
        project_id: u32,
        #[serde(rename = "fileID")]
        file_id: u32,
    },
}

pub(super) fn is_mcbbs_manifest(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes).is_ok_and(|value| {
        value.get("manifestType").and_then(Value::as_str) == Some("minecraftModpack")
            && value.get("addons").is_some()
    })
}

pub(super) fn hmcl(archive: &mut PackArchive, manifest: &[u8]) -> Result<LocalPack, CommandError> {
    let metadata: HmclMetadata = parse(manifest, "HMCL")?;
    let document = archive
        .read(HMCL_GAME_MANIFEST, MAX_INDEX_BYTES)
        .map_err(|error| {
            CommandError::invalid_argument(format!("无法读取 HMCL 游戏清单：{error}"))
        })?;
    let game: HmclGame = parse(&document, "HMCL")?;
    let plan = plan(
        game.patches.unwrap_or_default(),
        game.jar.or(metadata.game_version),
    )?;
    if plan.loader.is_none()
        && game.main_class.as_deref().is_some_and(|class| {
            !matches!(
                class,
                "net.minecraft.client.main.Main" | "net.minecraft.client.Minecraft"
            )
        })
    {
        return Err(unsupported(
            "此 HMCL 整合包使用自定义启动入口，当前无法安装。",
        ));
    }
    let mut overrides = checked_overrides_prefix("minecraft")?;
    overrides.exclude.push(HMCL_GAME_MANIFEST.into());
    Ok(LocalPack {
        plan,
        overrides,
        name: metadata.name,
    })
}

pub(super) async fn mcbbs(
    service: &AppService,
    archive: &PackArchive,
    manifest: &[u8],
) -> Result<LocalPack, CommandError> {
    let manifest: McbbsManifest = parse(manifest, "MCBBS")?;
    if manifest.manifest_type != "minecraftModpack" || !matches!(manifest.manifest_version, 1 | 2) {
        return Err(unsupported("仅支持 MCBBS 客户端清单版本 1 和 2。"));
    }
    let file_api = manifest
        .file_api
        .as_deref()
        .filter(|url| !url.trim().is_empty())
        .map(file_api_url)
        .transpose()?;
    if !manifest.libraries.is_empty()
        || !manifest.launch_info.launch_argument.is_empty()
        || !manifest.launch_info.java_argument.is_empty()
    {
        return Err(unsupported(
            "此 MCBBS 整合包声明了额外启动库或启动参数，当前无法安装。",
        ));
    }
    let names: HashSet<_> = archive.names().collect();
    let mut plan = plan(manifest.addons, None)?;
    let mut references = Vec::new();
    let mut paths = HashSet::new();
    for file in manifest.files {
        let (path, hash) = match file {
            McbbsFile::Addon { path, hash } => (path, hash),
            McbbsFile::Curse {
                project_id,
                file_id,
            } => {
                references.push((project_id, file_id));
                continue;
            }
        };
        let path = path.replace('\\', "/");
        SafeRelativePath::parse(&path)
            .map_err(|error| CommandError::invalid_argument(error.to_string()))?;
        if !paths.insert(path.to_ascii_lowercase()) {
            return Err(CommandError::invalid_argument(format!(
                "MCBBS 整合包包含重复路径 {path}。"
            )));
        }
        let embedded = names.contains(format!("overrides/{path}").as_str());
        if !embedded && file_api.is_none() {
            return Err(CommandError::invalid_argument(format!(
                "MCBBS 整合包缺少清单文件 {path}。"
            )));
        }
        if let Some(hash) = hash {
            let expected = ylmcl_storage::ExpectedSha1::new(hash, None).map_err(|error| {
                CommandError::invalid_argument(format!("MCBBS 文件 {path} 的 SHA-1 无效：{error}"))
            })?;
            let downloads = match &file_api {
                Some(base) => {
                    let mut url = base.clone();
                    url.path_segments_mut()
                        .expect("HTTPS base URL")
                        .push("overrides")
                        .extend(path.split('/'));
                    vec![url.into()]
                }
                None => Vec::new(),
            };
            plan.files.push(PackFile {
                path,
                size: None,
                hash_format: "sha1".into(),
                hash: expected.hex().into(),
                downloads,
            });
        } else if !embedded {
            return Err(unsupported(format!(
                "MCBBS 远程文件 {path} 未提供 SHA-1，无法校验下载。"
            )));
        }
    }
    let remote = curseforge::pack::prepare_references(references, || service.curseforge()).await?;
    for file in remote {
        if !paths.insert(file.path.to_ascii_lowercase()) {
            return Err(CommandError::invalid_argument(format!(
                "MCBBS 远程文件与本地文件路径冲突：{}。",
                file.path
            )));
        }
        plan.files.push(file);
    }
    Ok(LocalPack {
        plan,
        overrides: checked_overrides_prefix("overrides")?,
        name: manifest.name,
    })
}

fn file_api_url(raw: &str) -> Result<reqwest::Url, CommandError> {
    let mut url = reqwest::Url::parse(raw.trim())
        .map_err(|_| CommandError::invalid_argument("MCBBS 文件源 URL 无效。"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(CommandError::invalid_argument(
            "MCBBS 文件源需要不含凭据、查询和片段的 HTTPS URL。",
        ));
    }
    url.path_segments_mut()
        .expect("HTTPS base URL")
        .pop_if_empty();
    Ok(url)
}

fn plan(components: Vec<Component>, fallback: Option<String>) -> Result<ModpackPlan, CommandError> {
    let mut minecraft = None;
    let mut loader = None;
    for component in components {
        validate_segment(&component.version, "modpack component version")?;
        match component.id.as_str() {
            "game" => {
                if minecraft.replace(component.version).is_some() {
                    return Err(CommandError::invalid_argument(
                        "整合包声明了多个 Minecraft 版本。",
                    ));
                }
            }
            "fabric" | "forge" | "neoforge" => {
                if loader
                    .replace(PackLoader {
                        id: component.id,
                        version: component.version,
                    })
                    .is_some()
                {
                    return Err(unsupported("此整合包声明了多个加载器。"));
                }
            }
            id => return Err(unsupported(format!("此整合包需要尚未适配的组件 {id}。"))),
        }
    }
    let minecraft = minecraft
        .or(fallback)
        .ok_or_else(|| CommandError::invalid_argument("整合包未声明 Minecraft 版本。"))?;
    validate_segment(&minecraft, "Minecraft version")?;
    Ok(ModpackPlan {
        minecraft,
        loader,
        files: Vec::new(),
    })
}

fn parse<T: DeserializeOwned>(bytes: &[u8], name: &str) -> Result<T, CommandError> {
    serde_json::from_slice(bytes)
        .map_err(|error| CommandError::invalid_argument(format!("{name} 整合包清单无效：{error}")))
}

fn unsupported(message: impl Into<String>) -> CommandError {
    AcquisitionError::new(AcquisitionFailureReason::NotAdapted, message).to_command_error()
}
