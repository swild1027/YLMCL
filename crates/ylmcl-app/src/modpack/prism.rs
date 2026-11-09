use serde::Deserialize;
use ylmcl_contract::{AcquisitionError, AcquisitionFailureReason, CommandError};
use ylmcl_core::{ModpackPlan, PackLoader};
use ylmcl_orchestrator::zip::PackArchive;

use super::{checked_overrides_prefix, LocalPack, MAX_INDEX_BYTES};
use crate::source::validate_segment;

const MANIFEST: &str = "mmc-pack.json";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format_version: u32,
    components: Vec<Component>,
}

#[derive(Deserialize)]
struct Component {
    uid: String,
    version: String,
}

pub(super) fn identify(archive: &mut PackArchive) -> Result<Option<LocalPack>, CommandError> {
    let manifest = {
        let mut manifests = archive
            .names()
            .filter(|name| name.rsplit('/').next() == Some(MANIFEST));
        let Some(manifest) = manifests.next() else {
            return Ok(None);
        };
        if manifests.next().is_some() {
            return Err(CommandError::invalid_argument(
                "此 Prism / MultiMC 压缩包包含多个实例，请单独导出所需实例。",
            ));
        }
        manifest.to_owned()
    };
    let root = manifest
        .strip_suffix(MANIFEST)
        .expect("manifest suffix was matched");
    let cfg = archive
        .read_optional(&format!("{root}instance.cfg"), MAX_INDEX_BYTES)
        .map_err(archive_error)?
        .ok_or_else(|| {
            CommandError::invalid_argument("Prism / MultiMC 整合包缺少 instance.cfg。")
        })?;
    let index = archive
        .read(&manifest, MAX_INDEX_BYTES)
        .map_err(archive_error)?;
    let plan = parse_manifest(&index)?;
    let patches = format!("{root}patches/");
    if let Some(patch) = archive.names().find_map(|name| {
        name.strip_prefix(&patches)
            .filter(|path| path.ends_with(".json"))
    }) {
        return Err(unsupported(format!(
            "此 Prism / MultiMC 整合包使用自定义补丁 {patch}，当前无法安装。"
        )));
    }
    let prism_directory = format!("{root}minecraft/");
    let game_directory = if archive
        .names()
        .any(|name| name.starts_with(&prism_directory))
    {
        prism_directory
    } else {
        format!("{root}.minecraft")
    };
    Ok(Some(LocalPack {
        plan,
        overrides: checked_overrides_prefix(&game_directory)?,
        name: String::from_utf8_lossy(&cfg)
            .lines()
            .find_map(|line| line.strip_prefix("name="))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
    }))
}

fn parse_manifest(bytes: &[u8]) -> Result<ModpackPlan, CommandError> {
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|error| {
        CommandError::invalid_argument(format!("Prism / MultiMC 组件清单无效：{error}"))
    })?;
    if manifest.format_version != 1 {
        return Err(unsupported("仅支持 Prism / MultiMC 组件清单版本 1。"));
    }
    let mut minecraft = None;
    let mut loader = None;
    for component in manifest.components {
        let id = match component.uid.as_str() {
            "net.minecraft" => {
                validate_segment(&component.version, "Minecraft version")?;
                if minecraft.replace(component.version).is_some() {
                    return Err(CommandError::invalid_argument(
                        "组件清单包含多个 Minecraft 版本。",
                    ));
                }
                continue;
            }
            "org.lwjgl" | "org.lwjgl3" | "net.fabricmc.intermediary" => continue,
            "net.fabricmc.fabric-loader" => "fabric",
            "net.minecraftforge" => "forge",
            "net.neoforged" => "neoforge",
            uid => {
                return Err(unsupported(format!(
                    "此 Prism / MultiMC 整合包需要尚未适配的组件 {uid}。"
                )))
            }
        };
        validate_segment(&component.version, "modpack loader version")?;
        if loader
            .replace(PackLoader {
                id: id.into(),
                version: component.version,
            })
            .is_some()
        {
            return Err(unsupported("此 Prism / MultiMC 整合包声明了多个加载器。"));
        }
    }
    Ok(ModpackPlan {
        minecraft: minecraft.ok_or_else(|| {
            CommandError::invalid_argument("Prism / MultiMC 整合包未声明 Minecraft 版本。")
        })?,
        loader,
        files: Vec::new(),
    })
}

fn archive_error(error: String) -> CommandError {
    CommandError::invalid_argument(format!("无法读取 Prism / MultiMC 整合包：{error}"))
}

fn unsupported(message: impl Into<String>) -> CommandError {
    AcquisitionError::new(AcquisitionFailureReason::NotAdapted, message).to_command_error()
}
