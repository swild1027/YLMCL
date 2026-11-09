use serde::{Deserialize, Serialize};
use serde_json::Value;
use ylmcl_contract::{AcquisitionError, AcquisitionFailureReason, CommandError};
use ylmcl_core::{ModpackPlan, PackLoader};
use ylmcl_orchestrator::zip::PackArchive;

use super::{checked_overrides_prefix, LocalPack, MAX_INDEX_BYTES};
use crate::instances::LoadedInstance;
use crate::source::{validate_segment, ResolvedSource, PRISM_PACK_ADAPTER};

const MANIFEST: &str = "mmc-pack.json";
const LAUNCH_PATCH_FILE: &str = "prism-launch-patch.json";

#[derive(Deserialize, Serialize)]
pub(crate) struct LaunchPatch {
    minecraft: String,
    loader: Option<(String, String)>,
    patches: Vec<Patch>,
}

#[derive(Deserialize, Serialize)]
struct Patch {
    order: i32,
    main_class: Option<String>,
    jvm: Vec<String>,
    tweakers: Vec<String>,
    libraries: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PatchDocument {
    format_version: u32,
    uid: String,
    #[serde(default)]
    order: i32,
    main_class: Option<String>,
    #[serde(default, rename = "+jvmArgs")]
    jvm: Vec<String>,
    #[serde(default, rename = "+tweakers")]
    tweakers: Vec<String>,
    #[serde(default, rename = "+libraries")]
    added_libraries: Vec<Value>,
    #[serde(default)]
    libraries: Vec<Value>,
    #[serde(flatten)]
    other: serde_json::Map<String, Value>,
}

fn read_patch(uid: &str, built_in: bool, bytes: &[u8]) -> Result<Patch, CommandError> {
    let mut document: PatchDocument = serde_json::from_slice(bytes).map_err(|error| {
        CommandError::invalid_argument(format!("Prism 补丁 {uid} 无效：{error}"))
    })?;
    if document.format_version != 1 || document.uid != uid {
        return Err(unsupported(format!(
            "Prism 补丁 {uid} 的版本或 UID 不受支持。"
        )));
    }
    if let Some(field) = document.other.keys().find(|field| {
        !matches!(
            field.as_str(),
            "name" | "version" | "releaseTime" | "type" | "volatile"
        )
    }) {
        return Err(unsupported(format!(
            "Prism 补丁 {uid} 使用尚未适配的字段 {field}。"
        )));
    }
    if built_in && !document.libraries.is_empty() {
        return Err(unsupported(format!(
            "Prism 补丁 {uid} 需要替换标准组件的库列表。"
        )));
    }
    document.libraries.extend(document.added_libraries);
    for library in &document.libraries {
        let artifact = library.pointer("/downloads/artifact");
        let verified_download = artifact.is_some_and(|artifact| {
            artifact
                .get("url")
                .and_then(Value::as_str)
                .is_some_and(|url| url.starts_with("https://"))
                && artifact
                    .get("sha1")
                    .and_then(Value::as_str)
                    .is_some_and(|sha1| {
                        sha1.len() == 40 && sha1.bytes().all(|byte| byte.is_ascii_hexdigit())
                    })
        });
        if library.get("MMC-hint").is_some() || !verified_download {
            return Err(unsupported(format!(
                "Prism 补丁 {uid} 使用本地库或缺少可校验的下载地址。"
            )));
        }
    }
    Ok(Patch {
        order: document.order,
        main_class: document.main_class,
        jvm: document.jvm,
        tweakers: document.tweakers,
        libraries: document.libraries,
    })
}

pub(crate) fn save_patch(
    instance: &LoadedInstance,
    patch: &LaunchPatch,
) -> Result<(), CommandError> {
    let bytes = serde_json::to_vec(patch).map_err(install_error)?;
    ylmcl_storage::write_atomic_blocking(&instance.dir.join(LAUNCH_PATCH_FILE), &bytes)
        .map_err(install_error)
}

/// Apply the retained overlay before building the graph. The resolved root
/// document is also the one that the installer publishes for later launches.
pub(crate) async fn apply_patch(
    instance: &LoadedInstance,
    resolved: &mut ResolvedSource,
) -> Result<(), CommandError> {
    if instance.document.source.adapter.as_deref() != Some(PRISM_PACK_ADAPTER) {
        return Ok(());
    }
    let bytes = match tokio::fs::read(instance.dir.join(LAUNCH_PATCH_FILE)).await {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(install_error(error)),
    };
    let overlay: LaunchPatch = serde_json::from_slice(&bytes).map_err(install_error)?;
    let loader = crate::source::loader_component(&instance.document.components)?
        .map(|loader| (loader.id.clone(), loader.version.clone()));
    if overlay.minecraft != instance.game_version()? || overlay.loader != loader {
        return Err(CommandError::invalid_argument(
            "Prism 补丁与当前 Minecraft 或加载器版本不匹配，请恢复包内版本。",
        ));
    }
    let legacy = resolved
        .documents
        .iter()
        .find_map(|(_, doc)| {
            doc.get("minecraftArguments")
                .and_then(Value::as_str)
                .filter(|args| !args.is_empty())
        })
        .map(str::to_owned);
    let root = resolved
        .documents
        .iter_mut()
        .find(|(id, _)| id == &resolved.root_id)
        .and_then(|(_, json)| json.as_object_mut())
        .ok_or_else(|| install_error("missing root version document"))?;
    let mut tweakers = Vec::new();
    for patch in overlay.patches {
        if let Some(main_class) = patch.main_class {
            root.insert("mainClass".into(), Value::String(main_class));
        }
        if !patch.jvm.is_empty() {
            let args = root
                .entry("arguments")
                .or_insert_with(|| serde_json::json!({}));
            append(
                args.as_object_mut()
                    .ok_or_else(|| install_error("invalid arguments"))?,
                "jvm",
                patch.jvm.into_iter().map(Value::String),
            )?;
        }
        if !patch.libraries.is_empty() {
            append(root, "libraries", patch.libraries)?;
        }
        for tweaker in patch.tweakers {
            tweakers.extend(["--tweakClass".into(), tweaker]);
        }
    }
    if !tweakers.is_empty() {
        if let Some(legacy) = legacy {
            root.insert(
                "minecraftArguments".into(),
                Value::String(format!("{legacy} {}", tweakers.join(" "))),
            );
        } else {
            let args = root
                .entry("arguments")
                .or_insert_with(|| serde_json::json!({}));
            append(
                args.as_object_mut()
                    .ok_or_else(|| install_error("invalid arguments"))?,
                "game",
                tweakers.into_iter().map(Value::String),
            )?;
        }
    }
    Ok(())
}

fn append(
    root: &mut serde_json::Map<String, Value>,
    key: &str,
    values: impl IntoIterator<Item = Value>,
) -> Result<(), CommandError> {
    root.entry(key)
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| install_error(format!("invalid {key} in version document")))?
        .extend(values);
    Ok(())
}

fn install_error(error: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        ylmcl_contract::ErrorCode::InstallFailed,
        format!("无法应用 Prism 启动补丁：{error}"),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format_version: u32,
    components: Vec<Component>,
}

#[derive(Deserialize)]
struct Component {
    uid: String,
    version: Option<String>,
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
    let (plan, patch) = parse_manifest(archive, root, &index)?;
    let prism_directory = format!("{root}minecraft/");
    let game_directory = if archive
        .names()
        .any(|name| name.starts_with(&prism_directory))
    {
        prism_directory
    } else {
        format!("{root}.minecraft")
    };
    let mut overrides = checked_overrides_prefix(&game_directory)?;
    overrides.prism_patch = patch;
    Ok(Some(LocalPack {
        plan,
        overrides,
        name: String::from_utf8_lossy(&cfg)
            .lines()
            .find_map(|line| line.strip_prefix("name="))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
    }))
}

fn parse_manifest(
    archive: &mut PackArchive,
    root: &str,
    bytes: &[u8],
) -> Result<(ModpackPlan, Option<LaunchPatch>), CommandError> {
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|error| {
        CommandError::invalid_argument(format!("Prism / MultiMC 组件清单无效：{error}"))
    })?;
    if manifest.format_version != 1 {
        return Err(unsupported("仅支持 Prism / MultiMC 组件清单版本 1。"));
    }
    let mut minecraft = None;
    let mut loader = None;
    let mut patches = Vec::new();
    for component in manifest.components {
        validate_segment(&component.uid, "Prism component UID")?;
        let id = match component.uid.as_str() {
            "net.minecraft" => Some("game"),
            "org.lwjgl" | "org.lwjgl3" | "net.fabricmc.intermediary" => Some("dependency"),
            "net.fabricmc.fabric-loader" => Some("fabric"),
            "net.minecraftforge" => Some("forge"),
            "net.neoforged" => Some("neoforge"),
            _ => None,
        };
        let path = format!("{root}patches/{}.json", component.uid);
        let patch = archive
            .read_optional(&path, MAX_INDEX_BYTES)
            .map_err(archive_error)?;
        if let Some(bytes) = patch {
            patches.push(read_patch(&component.uid, id.is_some(), &bytes)?);
        } else if id.is_none() {
            return Err(unsupported(format!(
                "此 Prism / MultiMC 整合包缺少组件 {} 的本地定义。",
                component.uid
            )));
        }
        if let Some(id) = id.filter(|id| *id != "dependency") {
            let version = component.version.ok_or_else(|| {
                CommandError::invalid_argument(format!("组件 {} 缺少版本。", component.uid))
            })?;
            validate_segment(&version, "modpack component version")?;
            if id == "game" {
                if minecraft.replace(version).is_some() {
                    return Err(CommandError::invalid_argument(
                        "组件清单包含多个 Minecraft 版本。",
                    ));
                }
            } else if loader
                .replace(PackLoader {
                    id: id.into(),
                    version,
                })
                .is_some()
            {
                return Err(unsupported("此 Prism / MultiMC 整合包声明了多个加载器。"));
            }
        }
    }
    let plan = ModpackPlan {
        minecraft: minecraft.ok_or_else(|| {
            CommandError::invalid_argument("Prism / MultiMC 整合包未声明 Minecraft 版本。")
        })?,
        loader,
        files: Vec::new(),
    };
    patches.sort_by_key(|patch| patch.order);
    let overlay = (!patches.is_empty()).then(|| LaunchPatch {
        minecraft: plan.minecraft.clone(),
        loader: plan
            .loader
            .as_ref()
            .map(|loader| (loader.id.clone(), loader.version.clone())),
        patches,
    });
    Ok((plan, overlay))
}

fn archive_error(error: String) -> CommandError {
    CommandError::invalid_argument(format!("无法读取 Prism / MultiMC 整合包：{error}"))
}

fn unsupported(message: impl Into<String>) -> CommandError {
    AcquisitionError::new(AcquisitionFailureReason::NotAdapted, message).to_command_error()
}
