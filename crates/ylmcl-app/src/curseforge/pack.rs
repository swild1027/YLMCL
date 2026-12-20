//! Turn a CurseForge client manifest into the existing managed pack plan.
//! Resolve required references before creating an instance or copying files.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use ylmcl_contract::{CommandError, PackRequirement};
use ylmcl_core::{ModpackPlan, PackFile, PackLoader};

use super::{error, Api, Failure, File, Project};
use crate::{resource_source::safe_file_name, source::validate_segment};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    manifest_type: String,
    manifest_version: u32,
    minecraft: Minecraft,
    overrides: String,
    files: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Minecraft {
    #[serde(default)]
    recommended_ram: serde_json::Value,
    version: String,
    mod_loaders: Vec<Loader>,
}

#[derive(Deserialize)]
struct Loader {
    id: String,
    #[serde(default)]
    primary: bool,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "projectID")]
    project_id: u32,
    #[serde(rename = "fileID")]
    file_id: u32,
    required: bool,
}

impl Manifest {
    fn parse(bytes: &[u8]) -> Result<Self, CommandError> {
        let value: Self = serde_json::from_slice(bytes).map_err(|cause| {
            CommandError::invalid_argument(format!("CurseForge 整合包清单无效：{cause}"))
        })?;
        if value.manifest_type != "minecraftModpack" || value.manifest_version != 1 {
            return Err(error(
                Failure::NotAdapted,
                "仅支持 CurseForge Minecraft 客户端清单版本 1。",
            ));
        }
        validate_segment(&value.minecraft.version, "Minecraft version")?;
        Ok(value)
    }

    fn loader(&self) -> Result<Option<PackLoader>, CommandError> {
        let Some(loader) = self
            .minecraft
            .mod_loaders
            .iter()
            .find(|loader| loader.primary)
            .or_else(|| self.minecraft.mod_loaders.first())
        else {
            return Ok(None);
        };
        let (id, version) = loader.id.split_once('-').ok_or_else(|| {
            CommandError::invalid_argument("CurseForge 整合包缺少具体加载器版本。")
        })?;
        if !matches!(id, "fabric" | "forge" | "neoforge") {
            return Err(error(
                Failure::NotAdapted,
                format!("此整合包需要尚未适配的 {id} 加载器。"),
            ));
        }
        // Some Forge exports carry the Minecraft prefix that the adapter adds.
        let version = if id == "forge" {
            version
                .strip_prefix(self.minecraft.version.as_str())
                .and_then(|rest| rest.strip_prefix('-'))
                .unwrap_or(version)
        } else {
            version
        };
        validate_segment(version, "modpack loader version")?;
        Ok(Some(PackLoader {
            id: id.into(),
            version: version.into(),
        }))
    }
}

pub(crate) async fn prepare<'a>(
    bytes: &[u8],
    api: impl FnOnce() -> Result<Api<'a>, CommandError>,
) -> Result<(ModpackPlan, String, Option<i32>, Vec<PackRequirement>), CommandError> {
    let manifest = Manifest::parse(bytes)?;
    let loader = manifest.loader()?;
    let mut entries = HashSet::new();
    let required: Vec<_> = manifest
        .files
        .iter()
        .filter(|entry| entry.required && entries.insert((entry.project_id, entry.file_id)))
        .collect();
    let mut needs = Vec::new();
    let files = if required.is_empty() {
        Vec::new()
    } else {
        resolve_required(required, &api()?, Some(&mut needs)).await?
    };
    Ok((
        ModpackPlan {
            minecraft: manifest.minecraft.version,
            loader,
            files,
        },
        manifest.overrides,
        manifest
            .minecraft
            .recommended_ram
            .as_u64()
            .filter(|mb| (512..=65536).contains(mb))
            .map(|v| v as i32),
        needs,
    ))
}

async fn resolve_required(
    required: Vec<&Entry>,
    api: &Api<'_>,
    mut needs: Option<&mut Vec<PackRequirement>>,
) -> Result<Vec<PackFile>, CommandError> {
    let mut project_ids: Vec<_> = required.iter().map(|entry| entry.project_id).collect();
    project_ids.sort_unstable();
    project_ids.dedup();
    let file_ids: Vec<_> = required.iter().map(|entry| entry.file_id).collect();
    // Full packs can reference hundreds of files. Use the official bulk reads
    // rather than one round trip per entry.
    let (projects, files) = tokio::try_join!(
        async {
            let mut projects = HashMap::new();
            for batch in project_ids.chunks(50) {
                projects.extend(
                    api.batch_projects(batch)
                        .await?
                        .into_iter()
                        .map(|project| (project.id, project)),
                );
            }
            Ok::<_, CommandError>(projects)
        },
        async {
            let mut files = HashMap::new();
            for batch in file_ids.chunks(50) {
                files.extend(
                    api.batch_files(batch)
                        .await?
                        .into_iter()
                        .map(|file| ((file.mod_id, file.id), file)),
                );
            }
            Ok::<_, CommandError>(files)
        },
    )?;
    let mut paths = HashSet::new();
    required
        .into_iter()
        .map(|entry| {
            let missing = || {
                error(
                    Failure::NoCompatibleFile,
                    format!(
                        "CurseForge 整合包的必需文件已不可用：项目 {}，文件 {}。",
                        entry.project_id, entry.file_id,
                    ),
                )
            };
            let project = projects.get(&entry.project_id).ok_or_else(missing)?;
            let file = files
                .get(&(entry.project_id, entry.file_id))
                .ok_or_else(missing)?;
            let file = resolve_entry(project, file, needs.as_deref_mut())?;
            if !paths.insert(file.path.to_ascii_lowercase()) {
                return Err(CommandError::invalid_argument(format!(
                    "CurseForge 整合包含有重名文件：{}。",
                    file.path
                )));
            }
            Ok(file)
        })
        .collect()
}

pub(crate) async fn prepare_references<'a>(
    references: Vec<(u32, u32)>,
    api: impl FnOnce() -> Result<Api<'a>, CommandError>,
) -> Result<Vec<PackFile>, CommandError> {
    if references.is_empty() {
        return Ok(Vec::new());
    }
    let mut seen = HashSet::new();
    let entries: Vec<_> = references
        .into_iter()
        .filter(|pair| seen.insert(*pair))
        .map(|(project_id, file_id)| Entry {
            project_id,
            file_id,
            required: true,
        })
        .collect();
    resolve_required(entries.iter().collect(), &api()?, None).await
}

fn resolve_entry(
    project: &Project,
    file: &File,
    needs: Option<&mut Vec<PackRequirement>>,
) -> Result<PackFile, CommandError> {
    let directory = match project.class_id {
        Some(6) => "mods",
        Some(12) => "resourcepacks",
        Some(6552) => "shaderpacks",
        _ => {
            return Err(error(
                Failure::NotAdapted,
                format!(
                    "无法确定整合包必需项目「{}」的客户端安装目录。",
                    project.name
                ),
            ))
        }
    };
    if let Some(needs) = needs.filter(|_| {
        !file.is_server_pack
            && !file.is_early_access_content
            && file.artifact_url(project).is_none()
            && file.file_length > 0
    }) {
        if let Some(hash) = file.sha1() {
            let path = format!("{directory}/{}", safe_file_name(&file.file_name)?);
            let section = match directory {
                "mods" => "mc-mods",
                "shaderpacks" => "shaders",
                _ => "texture-packs",
            };
            if !project.slug.is_empty()
                && project
                    .slug
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                let page = format!(
                    "https://www.curseforge.com/minecraft/{section}/{}/files/{}",
                    project.slug, file.id
                );
                needs.push(PackRequirement {
                    unavailable: file.is_available == Some(false),
                    path: path.clone(),
                    size: file.file_length,
                    sha1: hash.to_ascii_lowercase(),
                    project: project.name.clone(),
                    page,
                    reason: file.blocked_reason(project).into(),
                });
                return Ok(PackFile {
                    path,
                    size: Some(file.file_length),
                    hash_format: "sha1".into(),
                    hash: hash.to_ascii_lowercase(),
                    downloads: Vec::new(),
                });
            }
        }
    }
    let file = file.resolve(project)?;
    Ok(PackFile {
        path: format!("{directory}/{}", safe_file_name(&file.file_name)?),
        size: Some(file.size),
        hash_format: "sha1".into(),
        hash: file.sha1,
        downloads: vec![file.url],
    })
}
