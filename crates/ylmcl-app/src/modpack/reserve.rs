//! The player explicitly chooses to keep source bytes. Only the importer's known resource targets
//! can be filled back in. Player configuration, disabled files and worlds never enter that write set.
mod repair;

use super::{OverridesDir, PackArchive};
use crate::{instances, job::Job, AppService};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};
use ylmcl_contract::{CommandError, ErrorCode, PackReserveEstimate};
use ylmcl_core::pack_repair::eligible;
use ylmcl_core::{ModpackPlan, SafeRelativePath};
use ylmcl_storage::{atomic::AtomicFile, sha1_file, Integrity};

fn error(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, e.to_string())
}

pub(super) fn checked(root: &Path, name: &str) -> Result<PathBuf, CommandError> {
    let safe = SafeRelativePath::parse(name).map_err(error)?;
    let mut path = root.to_path_buf();
    for part in safe.as_str().split('/') {
        path.push(part);
        match std::fs::symlink_metadata(&path) {
            Ok(m) => {
                #[cfg(windows)]
                let linked = std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0;
                #[cfg(not(windows))]
                let linked = m.is_symlink();
                if linked {
                    return Err(error("材料路径指向链接，请检查实例目录。"));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(error(e)),
        }
    }
    Ok(path)
}
fn valid_hash(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[derive(Clone, Serialize, Deserialize)]
struct Member {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    public_url: Option<String>,
    sha1: String,
    size: u64,
    archive_entry: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Reserve {
    #[serde(default)]
    base_components: Option<Vec<(String, String)>>,
    owner: String,
    source_sha1: String,
    retained: bool,
    bytes: u64,
    components: usize,
    members: BTreeMap<String, Member>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    update_from: Option<ylmcl_contract::PackUpdateBinding>,
}

pub(super) fn archive_members(
    archive: Option<&PackArchive>,
    overrides: &OverridesDir,
) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    if let Some(archive) = archive {
        let prefix = Path::new(&overrides.dir);
        for name in archive.names().filter(|name| !name.ends_with('/')) {
            if let Ok(relative) = Path::new(name).strip_prefix(prefix) {
                let relative = relative.to_string_lossy().replace('\\', "/");
                if (eligible(&relative) || super::upgrade::tracked(&relative))
                    && !overrides.exclude.iter().any(|e| e == name)
                {
                    result.insert(relative, name.into());
                }
            }
        }
        for (entry, relative) in &overrides.mapped {
            if eligible(relative) || super::upgrade::tracked(relative) {
                result.insert(relative.clone(), entry.clone());
            }
        }
    }
    result
}

async fn copy(source: &Path, dest: &Path, sha: &str, size: u64) -> Result<(), CommandError> {
    let mut input = tokio::fs::File::open(source).await.map_err(error)?;
    let mut file = AtomicFile::create(dest, Integrity::sha1(sha, Some(size)).map_err(error)?)
        .await
        .map_err(error)?;
    file.copy_from(&mut input).await.map_err(error)?;
    file.commit().await.map_err(error)
}

pub(super) struct ImportMaterials<'a> {
    pub source: &'a Path,
    pub sha: &'a str,
    pub keep: bool,
    pub archive_members: BTreeMap<String, String>,
    pub plan: &'a ModpackPlan,
    pub components: usize,
    pub update_from: Option<ylmcl_contract::PackUpdateBinding>,
}

pub(super) async fn retain(
    instance: &instances::LoadedInstance,
    input: ImportMaterials<'_>,
    job: &Job,
) -> Result<(), CommandError> {
    let dir = checked(&instance.dir, "pack-materials")?;
    let mut index = Reserve {
        base_components: Some(crate::environment::profile(instance).components),
        owner: instance.id().into(),
        source_sha1: input.sha.into(),
        retained: input.keep,
        bytes: 0,
        components: input.components,
        update_from: input.update_from,
        members: BTreeMap::new(),
    };
    let mut origins: BTreeMap<String, Option<String>> = input
        .archive_members
        .into_iter()
        .map(|(r, e)| (r, Some(e)))
        .collect();
    let mut declared = BTreeMap::new();
    for f in &input.plan.files {
        SafeRelativePath::parse(&f.path).map_err(error)?;
        origins.insert(f.path.clone(), None);
        declared.insert(f.path.as_str(), f);
    }
    let game = instance.game_dir();
    let mut blobs = BTreeSet::new();
    for (relative, entry) in origins {
        job.checkpoint().await?;
        let path = checked(&game, &relative)?;
        let size = tokio::fs::metadata(&path).await.map_err(error)?.len();
        let sha = if let Some(f) = declared.get(relative.as_str()) {
            let expect = ylmcl_storage::FileHash::new(&f.hash_format, &f.hash).map_err(error)?;
            let actual = ylmcl_storage::hash_file(&path, expect.algorithm)
                .await
                .map_err(error)?;
            if actual.value != expect.value {
                return Err(error(format!("导入后文件已改变：{relative}")));
            }
            actual.sha1
        } else {
            sha1_file(&path).await.map_err(error)?
        };
        if input.keep && entry.is_none() && blobs.insert(sha.clone()) {
            let target = checked(&dir, &format!("blobs/{sha}"))?;
            copy(&path, &target, &sha, size).await?;
            index.bytes = index.bytes.saturating_add(size);
        }
        let public_url = declared.get(relative.as_str()).and_then(|f| {
            f.downloads
                .iter()
                .find(|u| crate::recipe::public_url(u))
                .cloned()
        });
        index.members.insert(
            relative,
            Member {
                public_url,
                sha1: sha,
                size,
                archive_entry: entry,
            },
        );
    }
    if input.keep {
        job.checkpoint().await?;
        let size = tokio::fs::metadata(input.source)
            .await
            .map_err(error)?
            .len();
        copy(
            input.source,
            &checked(&dir, "source.pack")?,
            input.sha,
            size,
        )
        .await?;
        index.bytes = index.bytes.saturating_add(size);
    }
    job.checkpoint().await?;
    ylmcl_storage::write_atomic(
        checked(&instance.dir, "pack-materials/index.json")?,
        &serde_json::to_vec(&index).map_err(error)?,
    )
    .await
    .map_err(error)
}

fn read_index(instance: &instances::LoadedInstance) -> Result<Option<Reserve>, CommandError> {
    let file = checked(&instance.dir, "pack-materials/index.json")?;
    match std::fs::symlink_metadata(&file) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Err(error("修复材料清单不是普通文件。")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(error(e)),
    }
    let bytes = match std::fs::read(file) {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(error(e)),
    };
    let value: Reserve = serde_json::from_slice(&bytes).map_err(error)?;
    if value.owner != instance.id()
        || !valid_hash(&value.source_sha1)
        || !value.members.iter().all(|(k, v)| {
            SafeRelativePath::parse(k).is_ok()
                && valid_hash(&v.sha1)
                && (v.archive_entry.is_none() || eligible(k) || super::upgrade::tracked(k))
        })
    {
        return Err(error("修复材料清单与这份游戏不符。"));
    }
    Ok(Some(value))
}

/// Observed logical lengths for the instance's own declared repair material.
/// Presence and length are not integrity checks or a promise of offline repair.
#[derive(Debug, Serialize)]
pub struct PackMaterialUsage {
    pub path: PathBuf,
    pub retain_requested: bool,
    pub recorded_payload_bytes: u64,
    pub index_bytes: u64,
    /// None means the original archive isn't present.
    pub archive_bytes: Option<u64>,
    pub blobs: ylmcl_download::gc::LogicalFiles,
    pub expected_blobs: usize,
    pub blobs_with_wrong_length: usize,
}

fn observed_length(root: &Path, relative: &str) -> Result<Option<u64>, CommandError> {
    let path = checked(root, relative)?;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(meta.len())),
        Ok(_) => Err(error(format!("修复材料不是普通文件：{relative}"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(error(e)),
    }
}

fn material_usage(
    instance: &instances::LoadedInstance,
) -> Result<Option<PackMaterialUsage>, CommandError> {
    let Some(index) = read_index(instance)? else {
        return Ok(None);
    };
    let path = checked(&instance.dir, "pack-materials")?;
    let mut usage = PackMaterialUsage {
        archive_bytes: observed_length(&path, "source.pack")?,
        index_bytes: observed_length(&path, "index.json")?
            .ok_or_else(|| error("修复材料清单已变化，请重新查看。"))?,
        path,
        retain_requested: index.retained,
        recorded_payload_bytes: index.bytes,
        blobs: Default::default(),
        expected_blobs: 0,
        blobs_with_wrong_length: 0,
    };
    if index.retained {
        let unique: BTreeMap<_, _> = index
            .members
            .values()
            .filter(|member| member.archive_entry.is_none())
            .map(|member| (&member.sha1, member.size))
            .collect();
        usage.expected_blobs = unique.len();
        for (sha, expected) in unique {
            if let Some(actual) = observed_length(&usage.path, &format!("blobs/{sha}"))? {
                usage.blobs.files += 1;
                usage.blobs.logical_bytes = usage.blobs.logical_bytes.saturating_add(actual);
                usage.blobs_with_wrong_length += usize::from(actual != expected);
            }
        }
    }
    Ok(Some(usage))
}

pub(crate) fn recorded_public_mods(
    service: &AppService,
    id: &str,
) -> Result<BTreeMap<String, (String, String)>, CommandError> {
    let instance = instances::load(service.require_data_dir()?, id)?;
    Ok(read_index(&instance)?
        .into_iter()
        .flat_map(|v| v.members)
        .filter_map(|(path, m)| {
            let url = m.public_url.filter(|u| crate::recipe::public_url(u))?;
            Some((path, (m.sha1, url)))
        })
        .collect())
}

fn as_baseline(index: &Reserve) -> Option<ylmcl_core::environment::EnvironmentSnapshot> {
    index
        .base_components
        .as_ref()
        .map(|components| ylmcl_core::environment::EnvironmentSnapshot {
            components: components.clone(),
            files: index
                .members
                .iter()
                .filter(|(p, _)| super::upgrade::tracked(p))
                .map(|(p, m)| (p.clone(), Some(m.sha1.clone())))
                .collect(),
        })
}
pub(super) fn baseline(
    instance: &instances::LoadedInstance,
) -> Result<Option<ylmcl_core::environment::EnvironmentSnapshot>, CommandError> {
    Ok(read_index(instance)?.as_ref().and_then(as_baseline))
}

impl AppService {
    pub async fn pack_material_usage(
        &self,
        id: &str,
    ) -> Result<Option<PackMaterialUsage>, CommandError> {
        let data = self.require_data_dir()?.to_path_buf();
        let id = id.to_owned();
        tokio::task::spawn_blocking(move || material_usage(&instances::load(&data, &id)?))
            .await
            .map_err(error)?
    }

    pub async fn pack_update_preview(
        &self,
        id: &str,
        path: PathBuf,
    ) -> Result<ylmcl_contract::PackUpdatePreview, CommandError> {
        let instance = instances::load(self.require_data_dir()?, id)?;
        let index = read_index(&instance)?;
        let previous_sha1 = match &index {
            Some(index) => Some(index.source_sha1.clone()),
            None => self.platform_pack_origin(id)?.map(|o| o.archive_sha1),
        };
        let observed = instance.document.source.id.clone();
        let id = id.to_owned();
        tokio::task::spawn_blocking(move || {
            let mut archive = if path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("json"))
            {
                None
            } else {
                Some(PackArchive::open(&path).map_err(error)?)
            };
            let candidate_sha1 = ylmcl_storage::sha1_file_blocking(&path).map_err(error)?;
            let binding = ylmcl_contract::PackUpdateBinding {
                instance_id: id,
                previous_source: observed,
                merge_token: None,
                candidate_sha1: candidate_sha1.clone(),
            };
            let mut result = ylmcl_contract::PackUpdatePreview {
                binding,
                differences: Vec::new(),
                merge_note: None,
                merge_token: None,
                same_archive: previous_sha1.as_ref() == Some(&candidate_sha1),
                previous_sha1,
                game: None,
                added: Vec::new(),
                absent: Vec::new(),
                same_path: 0,
                compared_paths: false,
            };
            if let Some(zip) = archive.as_mut() {
                if let Some(bytes) = zip
                    .read_optional(ylmcl_core::MODRINTH_INDEX_ENTRY, super::MAX_INDEX_BYTES)
                    .map_err(error)?
                {
                    let json = serde_json::from_slice(&bytes).map_err(error)?;
                    let target = ylmcl_core::parse_index(&json).map_err(error)?;
                    result.game = Some(target.minecraft.clone());
                    if let Some(base) = index {
                        let overrides =
                            super::checked_overrides_prefix(&ylmcl_core::overrides_prefix(&json))?;
                        if let Some(old) = as_baseline(&base) {
                            let merged = (|| {
                                let mut next = super::upgrade::candidate(
                                    zip,
                                    &overrides,
                                    &target.files,
                                    &json,
                                )?;
                                next.components
                                    .push(("game".into(), target.minecraft.clone()));
                                if let Some(loader) = &target.loader {
                                    next.components
                                        .push((loader.id.clone(), loader.version.clone()));
                                }
                                super::upgrade::preview(&instance, &old, &next, &result.binding)
                            })();
                            match merged {
                                Ok(review) => {
                                    result.differences = review.changes;
                                    result.merge_token = review.token;
                                    result.merge_note = review.note;
                                }
                                Err(e) => {
                                    result.merge_note = Some(format!(
                                        "未能核对本机改动：{}。仍可独立试装。",
                                        e.message
                                    ))
                                }
                            }
                        }
                        let mut keys: BTreeSet<String> = archive_members(Some(zip), &overrides)
                            .into_keys()
                            .filter(|p| eligible(p))
                            .collect();
                        keys.extend(
                            target
                                .files
                                .into_iter()
                                .map(|f| f.path)
                                .filter(|p| eligible(p)),
                        );
                        let old: BTreeSet<String> =
                            base.members.into_keys().filter(|p| eligible(p)).collect();
                        result.added = keys.difference(&old).cloned().collect();
                        result.absent = old.difference(&keys).cloned().collect();
                        result.same_path = keys.intersection(&old).count();
                        result.compared_paths = true;
                    }
                } else if let Some(candidate) = super::prism::identify(zip)? {
                    result.game = Some(candidate.plan.minecraft.clone());
                    if let Some(base) = index.as_ref().and_then(as_baseline) {
                        let reviewed = (|| {
                            let next = super::upgrade::candidate(
                                zip,
                                &candidate.overrides,
                                &candidate.plan.files,
                                &serde_json::Value::Null,
                            )?;
                            let changes = super::upgrade::prism_differences(&instance, &base, &next)?;
                            Ok::<_, CommandError>((next, changes))
                        })();
                        match reviewed {
                            Ok((next, changes)) => {
                                result.differences = changes;
                                result.merge_note = Some(
                                    "已比较内容。Prism 启动补丁及本地库可能变化，当前只提供只读对照，请安装到独立实例。".into()
                                );
                                let old: BTreeSet<_> = base.files.keys().filter(|n| eligible(n)).cloned().collect();
                                let new: BTreeSet<_> = next.files.keys().filter(|n| eligible(n)).cloned().collect();
                                result.added = new.difference(&old).cloned().collect();
                                result.absent = old.difference(&new).cloned().collect();
                                result.same_path = old.intersection(&new).count();
                                result.compared_paths = true;
                            }
                            Err(e) => result.merge_note = Some(format!("未能核对本机改动：{}。仍可独立试装。", e.message)),
                        }
                    } else {
                        result.merge_note = Some("旧实例没有原包的内容记录，不会把当前磁盘猜作安装基线；请独立试装。".into());
                    }
                }
            }
            Ok(result)
        })
        .await
        .map_err(error)?
    }

    pub fn platform_pack_origin(
        &self,
        id: &str,
    ) -> Result<Option<ylmcl_contract::PlatformPackOrigin>, CommandError> {
        let instance = instances::load(self.require_data_dir()?, id)?;
        match std::fs::read(checked(&instance.dir, "platform-pack.json")?) {
            Ok(bytes) => {
                let origin: ylmcl_contract::PlatformPackOrigin =
                    serde_json::from_slice(&bytes).map_err(error)?;
                if !valid_hash(&origin.archive_sha1)
                    || instance.document.source.id.rsplit_once('-').map(|(_, s)| s)
                        != Some(&origin.archive_sha1)
                {
                    return Err(error("来源记录的发行文件与这个实例的原包指纹不一致。"));
                }
                Ok(Some(origin))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(error(e)),
        }
    }

    pub fn pack_reserve_estimate(path: &Path) -> Result<PackReserveEstimate, CommandError> {
        let archive_bytes = std::fs::metadata(path).map_err(error)?.len();
        let declared_bytes = if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("mrpack"))
        {
            let mut pack = PackArchive::open(path).map_err(error)?;
            let bytes = pack
                .read(ylmcl_core::MODRINTH_INDEX_ENTRY, super::MAX_INDEX_BYTES)
                .map_err(error)?;
            let json = serde_json::from_slice(&bytes).map_err(error)?;
            let plan = ylmcl_core::parse_index(&json).map_err(error)?;
            plan.files
                .iter()
                .try_fold(0u64, |total, f| total.checked_add(f.size?))
        } else {
            None
        };
        Ok(PackReserveEstimate {
            archive_bytes,
            declared_bytes,
        })
    }
}
