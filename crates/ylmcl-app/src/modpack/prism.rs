use serde::{Deserialize, Serialize};
use serde_json::Value;
use ylmcl_contract::{AcquisitionError, AcquisitionFailureReason, CommandError};
use ylmcl_core::{maven_path, ModpackPlan, PackLoader};
use ylmcl_orchestrator::zip::PackArchive;

use super::{checked_overrides_prefix, LocalPack, MAX_INDEX_BYTES};
use crate::instances::LoadedInstance;
use crate::source::{validate_segment, ResolvedSource, PRISM_PACK_ADAPTER};

/// A folder preview exposes only the same normalized metadata reads as the
/// final archive. Both paths share component, command and patch validation.
pub(super) trait Input {
    /// Normalized names in unspecified order. A failed format probe must
    /// not build a sorted copy of the entire directory for the next adapter.
    fn names(&self) -> impl Iterator<Item = &str>;
    fn contains(&self, name: &str) -> bool;
    fn read_optional(&mut self, name: &str, limit: usize) -> Result<Option<Vec<u8>>, String>;
    fn read(&mut self, name: &str, limit: usize) -> Result<Vec<u8>, String> {
        self.read_optional(name, limit)?
            .ok_or_else(|| format!("缺少 {name}"))
    }
}

impl Input for PackArchive {
    fn names(&self) -> impl Iterator<Item = &str> {
        self.entry_names()
    }
    fn contains(&self, name: &str) -> bool {
        self.member_size(name).is_some()
    }
    fn read_optional(&mut self, name: &str, limit: usize) -> Result<Option<Vec<u8>>, String> {
        PackArchive::read_optional(self, name, limit)
    }
}

mod legacy_forge;

const MANIFEST: &str = "mmc-pack.json";
const LAUNCH_PATCH_FILE: &str = "prism-launch-patch.json";

#[derive(Deserialize, Serialize)]
pub(crate) struct LaunchPatch {
    minecraft: String,
    loader: Option<(String, String)>,
    patches: Vec<Patch>,
    #[serde(default)]
    replacement: Option<ProfileReplacement>,
}

#[derive(Deserialize, Serialize)]
struct ProfileReplacement {
    client_sha1: String,
    java_major: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    compatible_java_majors: Vec<u32>,
    minecraft_arguments: String,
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

struct PatchContext {
    built_in: bool,
    replaces_profile: bool,
    legacy_forge: bool,
}

fn read_patch(
    uid: &str,
    context: PatchContext,
    bytes: &[u8],
    archive: &impl Input,
    root: &str,
    mapped: &mut Vec<(String, String)>,
) -> Result<Patch, CommandError> {
    let PatchContext {
        built_in,
        replaces_profile,
        legacy_forge,
    } = context;
    let mut document: PatchDocument = serde_json::from_slice(bytes).map_err(|error| {
        CommandError::invalid_argument(format!("Prism 补丁 {uid} 无效：{error}"))
    })?;
    if document.format_version != 1 || document.uid != uid {
        return Err(unsupported(format!(
            "Prism 补丁 {uid} 的版本或 UID 不受支持。"
        )));
    }
    if let Some(field) = document.other.iter().find_map(|(field, value)| {
        let metadata = matches!(
            field.as_str(),
            "name" | "version" | "releaseTime" | "type" | "volatile"
        );
        let profile_metadata = replaces_profile
            && match field.as_str() {
                "assetIndex"
                | "compatibleJavaMajors"
                | "compatibleJavaName"
                | "mainJar"
                | "minecraftArguments" => uid == "net.minecraft",
                "requires" | "conflicts" => true,
                "+traits" => {
                    cfg!(windows)
                        && value.as_array().is_some_and(|traits| {
                            traits
                                .iter()
                                .all(|value| value.as_str() == Some("FirstThreadOnMacOS"))
                        })
                }
                _ => false,
            };
        (!metadata && !profile_metadata).then_some(field)
    }) {
        return Err(unsupported(format!(
            "Prism 补丁 {uid} 使用尚未适配的字段 {field}。"
        )));
    }
    if built_in && !replaces_profile && !document.libraries.is_empty() {
        return Err(unsupported(format!(
            "Prism 补丁 {uid} 需要替换标准组件的库列表。"
        )));
    }
    document.libraries.extend(document.added_libraries);
    let mut libraries = Vec::new();
    for mut library in document.libraries {
        if library.get("MMC-hint").and_then(Value::as_str) == Some("local") {
            map_local_library(&mut library, archive, root, mapped)?;
            libraries.push(library);
            continue;
        }
        if replaces_profile && !normalize_prism_native(&mut library) {
            continue;
        }
        let verified_download = library
            .pointer("/downloads/artifact")
            .is_some_and(verified_artifact)
            || library
                .pointer("/downloads/classifiers")
                .and_then(Value::as_object)
                .is_some_and(|classifiers| {
                    !classifiers.is_empty() && classifiers.values().all(verified_artifact)
                });
        if !verified_download
            && legacy_forge
            && legacy_forge::complete(
                document.other.get("version").and_then(Value::as_str),
                &mut library,
            )
        {
            libraries.push(library);
            continue;
        }
        if library.get("MMC-hint").is_some() || !verified_download {
            let name = library
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("未命名依赖");
            let name: String = name
                .chars()
                .filter(|ch| !ch.is_control())
                .take(140)
                .collect();
            return Err(unsupported(format!(
                "无法核对 Prism 组件 {uid} 所需的「{name}」。请使用提供完整下载地址和校验信息的整合包。"
            )));
        }
        libraries.push(library);
    }
    Ok(Patch {
        order: document.order,
        main_class: document.main_class,
        jvm: document.jvm,
        tweakers: document.tweakers,
        libraries,
    })
}

fn verified_artifact(artifact: &Value) -> bool {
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
}

fn normalize_prism_native(library: &mut Value) -> bool {
    let Some(name) = library
        .get("name")
        .and_then(Value::as_str)
        .and_then(|name| name.strip_prefix("org.lwjgl:"))
    else {
        return true;
    };
    let Some((artifact, version)) = name.split_once(':') else {
        return true;
    };
    let Some((artifact, classifier)) = artifact.split_once("-natives-") else {
        return true;
    };
    if cfg!(all(windows, target_arch = "x86_64")) && classifier != "windows" {
        return false;
    }
    library["name"] = Value::String(format!(
        "org.lwjgl:{artifact}:{version}:natives-{classifier}"
    ));
    true
}

fn map_local_library(
    library: &mut Value,
    archive: &impl Input,
    root: &str,
    mapped: &mut Vec<(String, String)>,
) -> Result<(), CommandError> {
    let coordinate = library
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| CommandError::invalid_argument("Prism 本地库缺少 Maven 坐标。"))?;
    for segment in coordinate.split(':') {
        validate_segment(segment, "Prism library coordinate")?;
        if matches!(segment, "." | "..") {
            return Err(CommandError::invalid_argument(
                "Prism 本地库坐标包含相对目录。",
            ));
        }
    }
    let path = maven_path(coordinate)
        .ok_or_else(|| CommandError::invalid_argument("Prism 本地库坐标无效。"))?;
    let filename = path.rsplit('/').next().expect("Maven path has a filename");
    let target = format!("libraries/{path}");
    let flat = format!("{root}libraries/{filename}");
    let nested = format!("{root}{target}");
    // Preserve the old lexical choice if both spellings happen to exist.
    let source = [flat, nested]
        .into_iter()
        .filter(|name| archive.contains(name))
        .min()
        .ok_or_else(|| {
            CommandError::invalid_argument(format!("Prism 整合包缺少本地库 {filename}。"))
        })?;
    if !mapped.iter().any(|(_, existing)| *existing == target) {
        mapped.push((source, target));
    }
    let document = library.as_object_mut().expect("local library has a name");
    document.remove("MMC-hint");
    document.remove("downloads");
    document.remove("url");
    Ok(())
}

pub(crate) fn save_patch(
    instance: &LoadedInstance,
    patch: &LaunchPatch,
) -> Result<(), CommandError> {
    let bytes = serde_json::to_vec(patch).map_err(install_error)?;
    ylmcl_storage::write_atomic_blocking(instance.dir.join(LAUNCH_PATCH_FILE), &bytes)
        .map_err(install_error)
}

/// Apply the retained overlay before building the graph. The resolved root
/// document is also the one that the installer publishes for later launches.
pub(crate) async fn load_patch(
    instance: &LoadedInstance,
) -> Result<Option<LaunchPatch>, CommandError> {
    if instance.document.source.adapter.as_deref() != Some(PRISM_PACK_ADAPTER) {
        return Ok(None);
    }
    let bytes = match tokio::fs::read(instance.dir.join(LAUNCH_PATCH_FILE)).await {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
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
    Ok(Some(overlay))
}

impl LaunchPatch {
    pub(crate) fn replaces_profile(&self) -> bool {
        self.replacement.is_some()
    }

    pub(crate) fn apply(self, resolved: &mut ResolvedSource) -> Result<(), CommandError> {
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
        let legacy = if let Some(replacement) = self.replacement {
            let official_sha1 = root
                .get("downloads")
                .and_then(|downloads| downloads.pointer("/client/sha1"))
                .and_then(Value::as_str);
            if official_sha1 != Some(replacement.client_sha1.as_str()) {
                return Err(unsupported(
                    "Prism 替换配置使用了与官方版本不同的客户端 JAR。",
                ));
            }
            root.insert("libraries".into(), Value::Array(Vec::new()));
            root.remove("arguments");
            let mut java = serde_json::json!({"majorVersion": replacement.java_major});
            if !replacement.compatible_java_majors.is_empty() {
                java["compatibleMajors"] = serde_json::json!(replacement.compatible_java_majors);
            }
            root.insert("javaVersion".into(), java);
            root.insert(
                "minecraftArguments".into(),
                Value::String(replacement.minecraft_arguments.clone()),
            );
            Some(replacement.minecraft_arguments)
        } else {
            legacy
        };
        let mut tweakers = Vec::new();
        for patch in self.patches {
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

pub(super) fn identify(archive: &mut impl Input) -> Result<Option<LocalPack>, CommandError> {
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
    let cfg_text = String::from_utf8_lossy(&cfg);
    let settings: std::collections::BTreeMap<_, _> = cfg_text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| line.trim().split_once('='))
        .map(|(key, value)| (key.trim(), value.trim()))
        .collect();
    let enabled = |key: &str| {
        settings.get(key).is_some_and(|value| {
            let value = value.trim_matches('"');
            value.eq_ignore_ascii_case("true") || value == "1"
        })
    };
    if enabled("OverrideCommands") {
        for key in ["PreLaunchCommand", "WrapperCommand", "PostExitCommand"] {
            if let Some(command) = settings
                .get(key)
                .filter(|value| !value.trim_matches('"').is_empty())
            {
                let message = if command.to_ascii_lowercase().contains("packwiz") {
                    "此实例需要 packwiz 引导器下载内容，当前尚未接入原生 packwiz 清单安装。请先使用 packwiz 导出为 Modrinth 或 CurseForge 整合包再导入。".into()
                } else {
                    format!("此实例启用了 {key} 外部命令，当前无法保留其启动行为。请提供不依赖外部命令的完整客户端或标准整合包。")
                };
                return Err(unsupported(message));
            }
        }
    }
    let index = archive
        .read(&manifest, MAX_INDEX_BYTES)
        .map_err(archive_error)?;
    let mut mapped = Vec::new();
    let (plan, patch) = parse_manifest(archive, root, &index, &mut mapped)?;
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
    // MultiMC can use one switch for both Java overrides. Neither launcher
    // makes the mere presence of a stale value evidence of a local choice.
    let java = enabled("OverrideJava");
    let memory = enabled("OverrideMemory");
    let java_path = java || enabled("OverrideJavaLocation");
    let jvm_args = java || enabled("OverrideJavaArgs");
    if memory || java_path || jvm_args {
        overrides.skipped_launch = Some(crate::instances::pack_candidate::SkippedLaunch {
            memory,
            java_path,
            jvm_args,
        });
    }
    overrides.pack_icon = settings
        .get("iconKey")
        .filter(|key| validate_segment(key, "Prism iconKey").is_ok())
        .map(|key| format!("{root}{key}.png"));
    overrides.prism_patch = patch;
    overrides.mapped = mapped;
    Ok(Some(LocalPack {
        plan,
        overrides,
        name: settings
            .get("name")
            .copied()
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
    }))
}

fn parse_manifest(
    archive: &mut impl Input,
    root: &str,
    bytes: &[u8],
    mapped: &mut Vec<(String, String)>,
) -> Result<(ModpackPlan, Option<LaunchPatch>), CommandError> {
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|error| {
        CommandError::invalid_argument(format!("Prism / MultiMC 组件清单无效：{error}"))
    })?;
    if manifest.format_version != 1 {
        return Err(unsupported("仅支持 Prism / MultiMC 组件清单版本 1。"));
    }
    let base_path = format!("{root}patches/net.minecraft.json");
    let replacement = archive
        .read_optional(&base_path, MAX_INDEX_BYTES)
        .map_err(archive_error)?
        .map(|bytes| parse_replacement(&bytes))
        .transpose()?
        .flatten();
    let game_version = manifest
        .components
        .iter()
        .find(|c| c.uid == "net.minecraft")
        .and_then(|c| c.version.as_deref());
    let mut minecraft = None;
    let mut loader = None;
    let mut patches = Vec::new();
    for component in &manifest.components {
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
            if replacement.is_some() {
                check_dependencies(&bytes, &manifest.components)?;
            }
            patches.push(read_patch(
                &component.uid,
                PatchContext {
                    built_in: id.is_some(),
                    replaces_profile: replacement.is_some(),
                    legacy_forge: legacy_forge::applies(
                        component,
                        game_version,
                        replacement.as_ref(),
                    ),
                },
                &bytes,
                archive,
                root,
                mapped,
            )?);
        } else if replacement.is_some() || id.is_none() {
            return Err(unsupported(format!(
                "此 Prism / MultiMC 整合包缺少组件 {} 的本地定义。",
                component.uid
            )));
        }
        if let Some(id) = id.filter(|id| *id != "dependency") {
            let version = component.version.clone().ok_or_else(|| {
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
        replacement,
    });
    Ok((plan, overlay))
}

fn parse_replacement(bytes: &[u8]) -> Result<Option<ProfileReplacement>, CommandError> {
    let document: Value = serde_json::from_slice(bytes).map_err(archive_error_value)?;
    let Some(client) = document.get("mainJar") else {
        return Ok(None);
    };
    let client_sha1 = client
        .pointer("/downloads/artifact/sha1")
        .and_then(Value::as_str)
        .ok_or_else(|| unsupported("Prism 替换配置缺少客户端 SHA-1。"))?;
    let mut compatible_java_majors: Vec<u32> = document
        .get("compatibleJavaMajors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .filter_map(|major| u32::try_from(major).ok())
        .filter(|major| *major > 0 && *major <= i32::MAX as u32)
        .collect();
    compatible_java_majors.sort_unstable();
    compatible_java_majors.dedup();
    let java_major = [25, 21, 17, 11, 8]
        .into_iter()
        .find(|major| compatible_java_majors.contains(major))
        .or_else(|| compatible_java_majors.first().copied())
        .ok_or_else(|| unsupported("Prism 替换配置未声明 Java 版本。"))?;
    let minecraft_arguments = document
        .get("minecraftArguments")
        .and_then(Value::as_str)
        .ok_or_else(|| unsupported("当前仅支持声明了经典 Minecraft 参数的 Prism 替换配置。"))?;
    Ok(Some(ProfileReplacement {
        client_sha1: client_sha1.to_owned(),
        java_major,
        compatible_java_majors,
        minecraft_arguments: minecraft_arguments.to_owned(),
    }))
}

fn check_dependencies(bytes: &[u8], components: &[Component]) -> Result<(), CommandError> {
    let document: Value = serde_json::from_slice(bytes).map_err(archive_error_value)?;
    let component_for = |item: &Value| {
        let uid = item.get("uid").and_then(Value::as_str)?;
        components.iter().find(|component| component.uid == uid)
    };
    if let Some(requirements) = document.get("requires").and_then(Value::as_array) {
        for requirement in requirements {
            let expected = requirement.get("equals").and_then(Value::as_str);
            let matching = component_for(requirement).is_some_and(|component| {
                expected.is_none_or(|version| component.version.as_deref() == Some(version))
            });
            if !matching {
                return Err(unsupported(format!(
                    "Prism 组件依赖无法满足：{requirement}"
                )));
            }
        }
    }
    if document
        .get("conflicts")
        .and_then(Value::as_array)
        .is_some_and(|conflicts| conflicts.iter().any(|item| component_for(item).is_some()))
    {
        return Err(unsupported("Prism 清单同时启用了互斥组件。"));
    }
    Ok(())
}

fn archive_error_value(error: serde_json::Error) -> CommandError {
    archive_error(error.to_string())
}

fn archive_error(error: String) -> CommandError {
    CommandError::invalid_argument(format!("无法读取 Prism / MultiMC 整合包：{error}"))
}

fn unsupported(message: impl Into<String>) -> CommandError {
    AcquisitionError::new(AcquisitionFailureReason::NotAdapted, message).to_command_error()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_complete_prism_profile_replaces_the_original_libraries() {
        let mut resolved = ResolvedSource {
            root_id: "1.7.10".into(),
            documents: vec![(
                "1.7.10".into(),
                json!({
                    "id":"1.7.10",
                    "downloads":{"client":{"sha1":"official-sha1"}},
                    "libraries":[{"name":"org.lwjgl:lwjgl:2.9.1"}],
                    "minecraftArguments":"original arguments"
                }),
            )],
            checksum_policy: ylmcl_core::ChecksumPolicy::RequireDeclared,
            loader: ylmcl_core::LoaderSelection::Auto,
            installer: None,
        };
        LaunchPatch {
            minecraft: "1.7.10".into(),
            loader: None,
            replacement: Some(ProfileReplacement {
                client_sha1: "official-sha1".into(),
                java_major: 17,
                compatible_java_majors: vec![17, 21, 25],
                minecraft_arguments: "--username ${auth_player_name}".into(),
            }),
            patches: vec![Patch {
                order: 1,
                main_class: Some("example.Bootstrap".into()),
                jvm: vec!["-Dexample=true".into()],
                tweakers: vec!["example.Tweaker".into()],
                libraries: vec![json!({"name":"org.lwjgl:lwjgl:3.4.3"})],
            }],
        }
        .apply(&mut resolved)
        .unwrap();
        let document = &resolved.documents[0].1;
        assert_eq!(
            document["libraries"],
            json!([{"name":"org.lwjgl:lwjgl:3.4.3"}])
        );
        assert_eq!(document["mainClass"], "example.Bootstrap");
        assert_eq!(document["javaVersion"]["majorVersion"], 17);
        assert_eq!(
            document["javaVersion"]["compatibleMajors"],
            json!([17, 21, 25])
        );
        assert_eq!(
            document["minecraftArguments"],
            "--username ${auth_player_name} --tweakClass example.Tweaker"
        );
    }
}
