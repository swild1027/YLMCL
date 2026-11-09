use std::collections::HashSet;

use serde::{de::DeserializeOwned, Deserialize};
use serde_json::Value;
use ylmcl_contract::{AcquisitionError, AcquisitionFailureReason, CommandError};
use ylmcl_core::{ModpackPlan, PackLoader};
use ylmcl_orchestrator::zip::{read_zip_entry, zip_entry_names};

use super::{checked_overrides_prefix, LocalPack, MAX_INDEX_BYTES};
use crate::source::validate_segment;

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
    Addon { path: String },
    Curse,
}

pub(super) fn is_mcbbs_manifest(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes).is_ok_and(|value| {
        value.get("manifestType").and_then(Value::as_str) == Some("minecraftModpack")
            && value.get("addons").is_some()
    })
}

pub(super) fn hmcl(bytes: &[u8], manifest: &[u8]) -> Result<LocalPack, CommandError> {
    let metadata: HmclMetadata = parse(manifest, "HMCL")?;
    let document = read_zip_entry(bytes, HMCL_GAME_MANIFEST, MAX_INDEX_BYTES).map_err(|error| {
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

pub(super) fn mcbbs(bytes: &[u8], manifest: &[u8]) -> Result<LocalPack, CommandError> {
    let manifest: McbbsManifest = parse(manifest, "MCBBS")?;
    if manifest.manifest_type != "minecraftModpack" || !matches!(manifest.manifest_version, 1 | 2) {
        return Err(unsupported("仅支持 MCBBS 客户端清单版本 1 和 2。"));
    }
    if manifest
        .file_api
        .as_deref()
        .is_some_and(|url| !url.trim().is_empty())
    {
        return Err(unsupported(
            "此 MCBBS 整合包依赖在线更新源，当前仅支持完整的本地包。",
        ));
    }
    if !manifest.libraries.is_empty()
        || !manifest.launch_info.launch_argument.is_empty()
        || !manifest.launch_info.java_argument.is_empty()
    {
        return Err(unsupported(
            "此 MCBBS 整合包声明了额外启动库或启动参数，当前无法安装。",
        ));
    }
    let names = zip_entry_names(bytes).map_err(CommandError::invalid_argument)?;
    let names: HashSet<_> = names.iter().map(String::as_str).collect();
    for file in manifest.files {
        let McbbsFile::Addon { path } = file else {
            return Err(unsupported(
                "此 MCBBS 整合包含有待下载的 CurseForge 文件，当前仅支持完整的本地包。",
            ));
        };
        if !names.contains(format!("overrides/{}", path.replace('\\', "/")).as_str()) {
            return Err(CommandError::invalid_argument(format!(
                "MCBBS 整合包缺少清单文件 {path}。"
            )));
        }
    }
    Ok(LocalPack {
        plan: plan(manifest.addons, None)?,
        overrides: checked_overrides_prefix("overrides")?,
        name: manifest.name,
    })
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
