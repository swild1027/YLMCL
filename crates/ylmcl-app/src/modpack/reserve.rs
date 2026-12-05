//! The player explicitly chooses to keep source bytes. Only the importer's known resource targets
//! can be filled back in. Player configuration, disabled files and worlds never enter that write set.
use super::{OverridesDir, PackArchive};
use crate::{instances, job::Job, runtime, AppService};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};
use ylmcl_contract::{CommandError, ErrorCode, PackRepairPreview, PackReserveEstimate};
use ylmcl_core::{ModpackPlan, SafeRelativePath};
use ylmcl_storage::{atomic::AtomicFile, sha1_file, sha1_hex, Integrity};

fn error(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, e.to_string())
}
fn eligible(name: &str) -> bool {
    let Ok(path) = SafeRelativePath::parse(name) else {
        return false;
    };
    let parts: Vec<_> = path.as_str().split('/').collect();
    match &parts[..] {
        ["mods", file] | ["versions", _, "mods", file] => {
            file.to_ascii_lowercase().ends_with(".jar")
        }
        ["resourcepacks" | "shaderpacks", file] => file.to_ascii_lowercase().ends_with(".zip"),
        _ => false,
    }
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

async fn preview(
    instance: &instances::LoadedInstance,
    index: &Reserve,
    supplied: Option<&Path>,
) -> Result<PackRepairPreview, CommandError> {
    if let Some(source) = supplied {
        if sha1_file(source).await.map_err(error)? != index.source_sha1 {
            return Err(error(
                "这份文件与导入时的原包指纹不同。请重新选原包，或到版本来源里把它作为候选新版比较。",
            ));
        }
    }
    let mut result = PackRepairPreview {
        retained: index.retained,
        source_sha1: index.source_sha1.clone(),
        retained_bytes: index.bytes,
        plan_token: String::new(),
        missing: Vec::new(),
        unavailable: Vec::new(),
        changed: Vec::new(),
        reference_files: Vec::new(),
        same: 0,
        external_components: index.components,
    };
    let root = instance.game_dir();
    for (relative, member) in &index.members {
        if !eligible(relative) {
            result.reference_files.push(relative.clone());
            continue;
        }
        let path = checked(&root, relative)?;
        if path.try_exists().map_err(error)? {
            if sha1_file(&path).await.map_err(error)? == member.sha1 {
                result.same += 1;
            } else {
                result.changed.push(relative.clone());
            }
        } else if checked(&root, &format!("{relative}.disabled"))?
            .try_exists()
            .map_err(error)?
        {
            result.changed.push(relative.clone());
        } else {
            let material = if member.archive_entry.is_some() {
                "pack-materials/source.pack".into()
            } else {
                format!("pack-materials/blobs/{}", member.sha1)
            };
            if (supplied.is_some() && member.archive_entry.is_some())
                || (index.retained && checked(&instance.dir, &material)?.is_file())
            {
                result.missing.push(relative.clone());
            } else {
                result.unavailable.push(relative.clone());
            }
        }
    }
    let stamp_path = checked(&root, ".ylmcl/pack-repairs/current.json")?;
    let stamp = match std::fs::read(stamp_path) {
        Ok(v) => Some(sha1_hex(&v)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(error(e)),
    };
    let publication = ylmcl_storage::revision::read_head(&root, instance.id())
        .map_err(error)?
        .map(|h| h.publication);
    let intent = serde_json::to_vec(&(
        instance.id(),
        index,
        stamp,
        publication,
        supplied.is_some(),
        &result,
    ))
    .map_err(error)?;
    result.plan_token = sha1_hex(&intent);
    Ok(result)
}

impl AppService {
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
    pub async fn pack_repair_preview(
        &self,
        id: &str,
    ) -> Result<Option<PackRepairPreview>, CommandError> {
        self.pack_repair_from_preview(id, None).await
    }

    pub async fn pack_repair_from_preview(
        &self,
        id: &str,
        source: Option<&Path>,
    ) -> Result<Option<PackRepairPreview>, CommandError> {
        let instance = instances::load(self.require_data_dir()?, id)?;
        let Some(index) = read_index(&instance)? else {
            return Ok(None);
        };
        preview(&instance, &index, source).await.map(Some)
    }

    pub async fn repair_pack_members(
        &self,
        id: &str,
        token: &str,
        request_id: &str,
    ) -> Result<usize, CommandError> {
        self.repair_pack_from(id, token, request_id, None).await
    }

    pub async fn repair_pack_from(
        &self,
        id: &str,
        token: &str,
        request_id: &str,
        supplied: Option<&Path>,
    ) -> Result<usize, CommandError> {
        if request_id.is_empty()
            || request_id.len() > 80
            || !request_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !valid_hash(token)
        {
            return Err(error("无效的修复请求编号。"));
        }
        let instance = instances::load(self.require_data_dir()?, id)?;
        let scope = runtime::SessionScope::for_instance(&instance);
        let _runtime = runtime::ScopeGuard::acquire(
            &self.coordination,
            scope.clone(),
            runtime::BusyOwner::Config("pack-repair".into()),
        )?;
        runtime::ensure_previous_session_is_settled(&self.coordination, &scope)?;
        let root = instance.game_dir();
        let _publication = ylmcl_orchestrator::lock_client_root(&root)
            .await
            .map_err(error)?;
        let receipt = format!(
            ".ylmcl/pack-repairs/{}.json",
            sha1_hex(request_id.as_bytes())
        );
        let receipt_path = checked(&root, &receipt)?;
        if receipt_path.try_exists().map_err(error)? {
            let (owner, old, count): (String, String, usize) =
                serde_json::from_slice(&std::fs::read(receipt_path).map_err(error)?)
                    .map_err(error)?;
            return if owner == id && old == token {
                Ok(count)
            } else {
                Err(error("同一请求编号已用于另一项修复。"))
            };
        }
        let index = read_index(&instance)?.ok_or_else(|| error("找不到这份游戏的材料清单。"))?;
        let plan = preview(&instance, &index, supplied).await?;
        if plan.plan_token != token {
            return Err(error("文件已发生变化，请重新核对后再补回。"));
        }
        if plan.missing.is_empty() {
            return Ok(0);
        }
        let mut tx = ylmcl_storage::InstallTransaction::begin(&root)
            .await
            .map_err(error)?;
        let source = match supplied {
            Some(path) => path.to_owned(),
            None => checked(&instance.dir, "pack-materials/source.pack")?,
        };
        let mut archive = None;
        let result = async {
            for (i, relative) in plan.missing.iter().enumerate() {
                let item = &index.members[relative];
                let material = if let Some(entry) = &item.archive_entry {
                    if archive.is_none() {
                        let opened = PackArchive::open(&source).map_err(error)?;
                        if sha1_file(&source).await.map_err(error)? != index.source_sha1 {
                            return Err(error("保留的原包校验失败。"));
                        }
                        archive = Some(opened);
                    }
                    let target = tx.scratch_dir().join(i.to_string());
                    let mut pack = archive.take().unwrap();
                    let entry = entry.to_owned();
                    let limit = item.size;
                    let dest = target.clone();
                    archive = Some(
                        tokio::task::spawn_blocking(move || {
                            pack.copy_member(&entry, &dest, limit).map_err(error)?;
                            Ok::<_, CommandError>(pack)
                        })
                        .await
                        .map_err(error)??,
                    );
                    target
                } else {
                    checked(
                        &instance.dir,
                        &format!("pack-materials/blobs/{}", item.sha1),
                    )?
                };
                let mut file = tokio::fs::File::open(material).await.map_err(error)?;
                tx.require_absent(Path::new(&format!("{relative}.disabled")))
                    .map_err(error)?;
                tx.require_current(Path::new(relative), None)
                    .map_err(error)?;
                tx.stage_file(
                    relative,
                    &mut file,
                    Integrity::sha1(&item.sha1, Some(item.size)).map_err(error)?,
                )
                .await
                .map_err(error)?;
            }
            tx.stage_metadata(
                Path::new(".ylmcl/pack-repairs/current.json"),
                &(id, request_id, token),
            )
            .await
            .map_err(error)?;
            tx.require_current(Path::new(&receipt), None)
                .map_err(error)?;
            tx.stage_json(&receipt, &(id, token, plan.missing.len()))
                .await
                .map_err(error)
        }
        .await;
        if let Err(reason) = result {
            tx.abort().await.map_err(error)?;
            return Err(reason);
        }
        let committed = tx.commit_retained().await.map_err(error)?;
        committed.cleanup().await.map_err(error)?;
        Ok(plan.missing.len())
    }
}
