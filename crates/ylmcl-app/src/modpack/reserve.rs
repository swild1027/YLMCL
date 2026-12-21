//! The player explicitly chooses to keep source bytes. Only the importer's known resource targets
//! can be filled back in. Player configuration, disabled files and worlds never enter that write set.
pub(crate) mod intent;
pub(crate) mod repair;
pub(crate) mod withdraw;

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
    checked_observation(root, name).map(|(path, _)| path)
}

// Consume the leaf metadata already observed while rejecting reparse points.
// This is a current observation, not a reusable permission or content proof.
pub(super) fn checked_observation(
    root: &Path,
    name: &str,
) -> Result<(PathBuf, Option<std::fs::Metadata>), CommandError> {
    let mut leaf = None;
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
                leaf = Some(m);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => leaf = None,
            Err(e) => return Err(error(e)),
        }
    }
    Ok((path, leaf))
}

/// During import the candidate is private. The guard covers just the current
/// directory chain, never the files or a later pass. Each leaf is still read.
#[derive(Default)]
struct ReceiptDirectory {
    #[cfg(windows)]
    held: Vec<(PathBuf, std::fs::File)>,
}
impl ReceiptDirectory {
    #[cfg(windows)]
    fn observe(
        &mut self,
        root: &Path,
        name: &str,
    ) -> Result<(PathBuf, Option<std::fs::Metadata>), CommandError> {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        // BACKUP_SEMANTICS allows directory reads; OPEN_REPARSE_POINT
        // inspects the named component itself. Only share read access.
        const DIRECTORY: u32 = 0x02000000;
        const OPEN_REPARSE: u32 = 0x00200000;
        let safe = SafeRelativePath::parse(name).map_err(error)?;
        let leaf = root.join(safe.as_str());
        let parent = leaf.parent().ok_or_else(|| error("材料路径无效"))?;
        while self
            .held
            .last()
            .is_some_and(|(p, _)| !parent.starts_with(p))
        {
            self.held.pop();
        }
        let current = self
            .held
            .last()
            .map_or(root, |(p, _)| p.as_path())
            .to_owned();
        let mut path = current.clone();
        for part in parent.strip_prefix(&current).map_err(error)?.components() {
            path.push(part);
            let handle = std::fs::File::options()
                .read(true)
                .share_mode(1)
                .custom_flags(DIRECTORY | OPEN_REPARSE)
                .open(&path);
            let Ok(handle) = handle else {
                self.held.clear();
                return checked_observation(root, name);
            };
            let m = handle.metadata().map_err(error)?;
            if !m.is_dir() || m.file_attributes() & 0x400 != 0 {
                return Err(error("材料路径指向链接或不是目录，请检查实例目录。"));
            }
            self.held.push((path.clone(), handle));
        }
        let meta = std::fs::symlink_metadata(&leaf).map_err(error)?;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(error("材料路径指向链接，请检查实例目录。"));
        }
        Ok((leaf, Some(meta)))
    }
    #[cfg(not(windows))]
    fn observe(
        &mut self,
        root: &Path,
        name: &str,
    ) -> Result<(PathBuf, Option<std::fs::Metadata>), CommandError> {
        checked_observation(root, name)
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<String>,
    sha1: String,
    /// Alternative cryptographic identity verified during the same import.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verified_upstream: Option<ylmcl_storage::FileHash>,
    size: u64,
    archive_entry: Option<String>,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Reserve {
    /// Earlier indexes only included explicit downloads under review-only roots.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) review_roots_v1: bool,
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
    /// U is members; E is the last published/settled snapshot, not a fresh scan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) effective: Option<ylmcl_core::environment::EnvironmentSnapshot>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    choices: intent::Choices,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending: Option<intent::PendingChanges>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) platform: Option<ylmcl_contract::PlatformPackOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prepared: Option<PreparedImport>,
}

#[derive(Serialize, Deserialize)]
struct PreparedImport {
    task: String,
    files: usize,
    overrides: usize,
}

pub(super) fn archive_members(
    archive: Option<&PackArchive>,
    overrides: &OverridesDir,
) -> BTreeMap<String, String> {
    if let Some(files) = &overrides.selected {
        return files
            .iter()
            .filter(|(path, _)| eligible(path) || super::upgrade::tracked(path))
            .map(|(path, source)| (path.clone(), source.clone()))
            .collect();
    }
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
    pub identities: intent::Identities,
    pub plan: &'a ModpackPlan,
    pub components: usize,
    pub update_from: Option<ylmcl_contract::PackUpdateBinding>,
}

pub(super) fn recordable_entries(
    members: &BTreeMap<String, String>,
    plan: &ModpackPlan,
) -> BTreeSet<String> {
    let declared: BTreeSet<_> = plan
        .files
        .iter()
        .map(|file| file.path.to_lowercase())
        .collect();
    members
        .iter()
        .filter(|(path, _)| !declared.contains(&path.to_lowercase()))
        .map(|(_, entry)| entry.clone())
        .collect()
}

pub(super) async fn retain(
    instance: &instances::LoadedInstance,
    input: ImportMaterials<'_>,
    proofs: &super::PopulateStats,
    job: &Job,
) -> Result<Reserve, CommandError> {
    let dir = checked(&instance.dir, "pack-materials")?;
    let mut index = Reserve {
        review_roots_v1: true,
        base_components: Some(crate::environment::profile(instance).components),
        owner: instance.id().into(),
        source_sha1: input.sha.into(),
        retained: input.keep,
        bytes: 0,
        components: input.components,
        update_from: input.update_from,
        members: BTreeMap::new(),
        effective: None,
        choices: BTreeMap::new(),
        pending: None,
        platform: None,
        prepared: None,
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
    let declared_folded: BTreeSet<_> = input
        .plan
        .files
        .iter()
        .map(|file| file.path.to_lowercase())
        .collect();
    let mut recorded_members = 0;
    let mut recorded_bytes = 0u64;
    let mut recorded_external = 0;
    let mut directory = ReceiptDirectory::default();
    for (relative, entry) in origins {
        if job.cancel.is_paused() {
            directory = ReceiptDirectory::default();
        }
        job.checkpoint().await?;
        tokio::task::consume_budget().await;
        let (path, observed) = directory.observe(&game, &relative)?;
        let size = observed
            .filter(|m| m.is_file())
            .ok_or_else(|| error(format!("导入的文件不存在或不再是普通文件：{relative}")))?
            .len();
        let sha = if let Some(f) = declared.get(relative.as_str()) {
            if let Some((proven_size, sha)) = proofs.verified_files.get(&relative) {
                if size != *proven_size {
                    return Err(error(format!("导入后文件长度已改变：{relative}")));
                }
                recorded_external += 1;
                recorded_bytes += size;
                sha.clone()
            } else {
                let expect =
                    ylmcl_storage::FileHash::new(&f.hash_format, &f.hash).map_err(error)?;
                let actual = ylmcl_storage::hash_file(&path, expect.algorithm)
                    .await
                    .map_err(error)?;
                if actual.value != expect.value {
                    return Err(error(format!("导入后文件已改变：{relative}")));
                }
                actual.sha1
            }
        } else if let Some(proof) = entry
            .as_ref()
            .and_then(|name| proofs.extracted.get(name))
            .filter(|_| !declared_folded.contains(&relative.to_lowercase()))
        {
            if size != proof.size {
                return Err(error(format!("导入后文件长度已改变：{relative}")));
            }
            recorded_members += 1;
            recorded_bytes += size;
            proof.sha1.clone()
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
        let identity = input.identities.get(&relative).cloned();
        let verified_upstream = declared
            .get(relative.as_str())
            .and_then(|file| ylmcl_storage::FileHash::new(&file.hash_format, &file.hash).ok())
            .filter(|hash| {
                matches!(
                    hash.algorithm,
                    ylmcl_storage::HashAlgorithm::Sha256 | ylmcl_storage::HashAlgorithm::Sha512
                )
            });
        index.members.insert(
            relative,
            Member {
                public_url,
                identity,
                sha1: sha,
                verified_upstream,
                size,
                archive_entry: entry,
            },
        );
    }
    #[cfg(windows)]
    drop(directory);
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
    ylmcl_storage::diagnostic!("pack provenance: extracted_members={recorded_members} avoided_receipt_read_bytes={recorded_bytes} verified_external_members={recorded_external}");
    job.checkpoint().await?;
    Ok(index)
}

pub(super) fn publish_index(
    instance: &instances::LoadedInstance,
    index: &Reserve,
) -> Result<(), CommandError> {
    ylmcl_storage::write_atomic_blocking(
        checked(&instance.dir, "pack-materials/index.json")?,
        &serde_json::to_vec(index).map_err(error)?,
    )
    .map_err(error)
}

/// A retry can arrive after pack publication but before the task's prepared
/// checkpoint. Reuse that exact staged instance instead of unpacking U over E.
pub(super) fn committed_import(
    instance: &instances::LoadedInstance,
    task: &str,
    sha1: &str,
    binding: Option<&ylmcl_contract::PackUpdateBinding>,
    platform: Option<&ylmcl_contract::PlatformPackOrigin>,
) -> Result<Option<(usize, usize)>, CommandError> {
    let Some(index) = read_index(instance)? else {
        return Ok(None);
    };
    let Some(prepared) = index.prepared else {
        return Ok(None);
    };
    if prepared.task != task
        || index.source_sha1 != sha1
        || index.update_from.as_ref() != binding
        || index.platform.as_ref() != platform
    {
        return Err(error("该实例已发布另一份导入材料，不能重新覆盖。"));
    }
    Ok(Some((prepared.files, prepared.overrides)))
}

pub(super) fn read_index(
    instance: &instances::LoadedInstance,
) -> Result<Option<Reserve>, CommandError> {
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
    let mut value: Reserve = serde_json::from_slice(&bytes).map_err(error)?;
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
    intent::validate(&value)?;
    intent::observe_pending(instance, &mut value)?;
    Ok(Some(value))
}

/// Only published distribution members; no attachment, generated JAR or
/// external user file is enrolled merely because it shares a name.
type SharingRelease = (String, BTreeMap<String, (String, u64)>);

pub(crate) fn sharing_release(
    instance: &instances::LoadedInstance,
) -> Result<SharingRelease, CommandError> {
    let value = read_index(instance)?.ok_or_else(|| error("实例没有可验证的发行材料收据。"))?;
    if !instances::pack_candidate::visible(instance)? || value.update_from.is_some() {
        return Err(error("并排升级或尚未发布的候选不加入共享试点。"));
    }
    let files = value
        .members
        .iter()
        .filter(|(path, member)| {
            eligible(path)
                && (member.archive_entry.is_some()
                    || member
                        .public_url
                        .as_deref()
                        .is_some_and(crate::recipe::public_url)
                    || value.retained)
                && !intent::suppresses(&value, path)
                && value.matches_member(path, &member.sha1)
        })
        .map(|(path, member)| (path.clone(), (member.sha1.clone(), member.size)))
        .collect();
    Ok((value.source_sha1, files))
}

pub(crate) struct SharingMember {
    pub release: String,
    pub entry: Option<String>,
    pub url: Option<String>,
}

pub(crate) fn sharing_member(
    instance: &instances::LoadedInstance,
    path: &str,
    sha: &str,
    len: u64,
) -> Result<SharingMember, CommandError> {
    let value = read_index(instance)?.ok_or_else(|| error("缺少发行材料收据"))?;
    if !instances::pack_candidate::visible(instance)?
        || intent::suppresses(&value, path)
        || !value.matches_member(path, sha)
    {
        return Err(error("该实例的发行来源已改变"));
    }
    value
        .members
        .get(path)
        .filter(|m| m.sha1 == sha && m.size == len)
        .map(|m| SharingMember {
            release: value.source_sha1.clone(),
            entry: m.archive_entry.clone(),
            url: m
                .public_url
                .clone()
                .filter(|url| crate::recipe::public_url(url)),
        })
        .ok_or_else(|| error("发行包没有可验证的原始成员"))
}

/// Look up potentially useful installed payloads without verifying the whole
/// edition, replaying pending player choices or inspecting the files yet.
pub(crate) fn donor_hints(
    instance: &instances::LoadedInstance,
    wanted: &BTreeSet<ylmcl_storage::FileHash>,
) -> Vec<(ylmcl_storage::FileHash, PathBuf)> {
    let Ok(index) = checked(&instance.dir, "pack-materials/index.json") else {
        return Vec::new();
    };
    ylmcl_orchestrator::pack_materials::donor_hints(&index, instance.id(), wanted)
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
    match checked_observation(root, relative)?.1 {
        Some(meta) if meta.is_file() => Ok(Some(meta.len())),
        Some(_) => Err(error(format!("修复材料不是普通文件：{relative}"))),
        None => Ok(None),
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

pub(crate) fn export_members(
    instance: &instances::LoadedInstance,
) -> Result<BTreeMap<String, String>, CommandError> {
    Ok(read_index(instance)?
        .into_iter()
        .flat_map(|index| index.members)
        .map(|(path, m)| (path, m.sha1))
        .collect())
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

/// Keep the existing serialized evidence byte for byte, without retaining
/// a second copy of a large pack in a contiguous JSON buffer.
pub(super) fn evidence_digest(value: &impl Serialize) -> Result<String, CommandError> {
    use sha1::{Digest, Sha1};
    use std::io::{BufWriter, Write};
    let mut digest = Sha1::new();
    {
        let mut output = BufWriter::new(&mut digest);
        serde_json::to_writer(&mut output, value).map_err(error)?;
        output.flush().map_err(error)?;
    }
    Ok(hex::encode(digest.finalize()))
}

pub(super) fn as_baseline(index: &Reserve) -> Option<ylmcl_core::environment::EnvironmentSnapshot> {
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

impl Reserve {
    // Callers also require the original member and its exact digest.
    // When no effective snapshot was published, as_baseline would contain
    // precisely the tracked members. Avoid building that map for one lookup.
    fn matches_member(&self, path: &str, sha: &str) -> bool {
        match &self.effective {
            Some(e) => e.files.get(path).and_then(Option::as_deref) == Some(sha),
            None => self.base_components.is_none() || super::upgrade::tracked(path),
        }
    }
    pub(super) fn choices(&self) -> &intent::Choices {
        &self.choices
    }
    pub(super) fn identities(&self) -> intent::Identities {
        self.members
            .iter()
            .filter_map(|(path, member)| {
                Some((
                    path.clone(),
                    member
                        .identity
                        .clone()
                        .or_else(|| intent::project(member.public_url.as_deref()?))?,
                ))
            })
            .collect()
    }
    pub(super) fn settle_upgrade(
        &mut self,
        effective: ylmcl_core::environment::EnvironmentSnapshot,
        choices: intent::Choices,
    ) {
        self.effective = Some(effective);
        self.choices = choices;
    }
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
                Some(PackArchive::open_fingerprinted(&path).map_err(error)?)
            };
            let candidate_sha1 = match archive.as_ref() {
                Some(archive) => archive
                    .source_sha1()
                    .expect("fingerprinted candidate")
                    .to_owned(),
                None => ylmcl_storage::sha1_file_blocking(&path).map_err(error)?,
            };
            let binding = ylmcl_contract::PackUpdateBinding {
                instance_id: id,
                previous_source: observed,
                merge_token: None,
                addons: None,
                candidate_sha1: candidate_sha1.clone(),
            };
            let (addon_offers, addons_unavailable) =
                match crate::addons::offers(&instance.game_dir()) {
                    Ok(offers) => (offers, false),
                    Err(_) => (Vec::new(), true),
                };
            let mut result = ylmcl_contract::PackUpdatePreview {
                addon_offers,
                binding,
                differences: Vec::new(),
                deferred: Vec::new(),
                transitions: Vec::new(),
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
                    let (target, overrides) = super::modrinth_contents(zip, &json)?;
                    result.game = Some(target.minecraft.clone());
                    if let Some(base) = index {
                        if base.effective.is_some() || base.base_components.is_some() {
                            let merged = (|| {
                                let mut next = super::upgrade::candidate(
                                    zip,
                                    &overrides,
                                    &target.files,
                                    None,
                                )?;
                                next.components
                                    .push(("game".into(), target.minecraft.clone()));
                                if let Some(loader) = &target.loader {
                                    next.components
                                        .push((loader.id.clone(), loader.version.clone()));
                                }
                                let identities = super::upgrade::identities(&target.files);
                                result.transitions =
                                    super::lineage::moves(&base.identities(), &identities);
                                super::upgrade::preview(
                                    &instance,
                                    &base,
                                    &next,
                                    &identities,
                                    &result.binding,
                                    false,
                                )
                            })();
                            match merged {
                                Ok(review) => {
                                    result.differences = review.changes;
                                    result.deferred = review.deferred;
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
                    if let Some(base) = index
                        .as_ref()
                        .filter(|index| index.base_components.is_some())
                    {
                        let reviewed = (|| {
                            let members = archive_members(Some(zip), &candidate.overrides);
                            let mut evidence = super::lineage::prism(zip, &members, || false);
                            let mut next = super::upgrade::candidate(
                                zip,
                                &candidate.overrides,
                                &candidate.plan.files,
                                Some(&mut evidence),
                            )?;
                            next.components
                                .push(("game".into(), candidate.plan.minecraft.clone()));
                            if let Some(loader) = &candidate.plan.loader {
                                next.components
                                    .push((loader.id.clone(), loader.version.clone()));
                            }
                            let identities = evidence.identities;
                            result.transitions =
                                super::lineage::moves(&base.identities(), &identities);
                            let review = super::upgrade::preview(
                                &instance,
                                base,
                                &next,
                                &identities,
                                &result.binding,
                                true,
                            )?;
                            Ok::<_, CommandError>((next, review))
                        })();
                        match reviewed {
                            Ok((next, review)) => {
                                result.differences = review.changes;
                                result.merge_token = review.token;
                                result.deferred = review.deferred;
                                result.merge_note = review.note;
                                let old: BTreeSet<_> = base
                                    .members
                                    .keys()
                                    .filter(|n| eligible(n))
                                    .cloned()
                                    .collect();
                                let new: BTreeSet<_> =
                                    next.files.keys().filter(|n| eligible(n)).cloned().collect();
                                result.added = new.difference(&old).cloned().collect();
                                result.absent = old.difference(&new).cloned().collect();
                                result.same_path = old.intersection(&new).count();
                                result.compared_paths = true;
                            }
                            Err(e) => {
                                result.merge_note =
                                    Some(format!("未能核对本机改动：{}。仍可独立试装。", e.message))
                            }
                        }
                    } else {
                        result.merge_note = Some(
                            "旧实例没有原包的内容记录，不会把当前磁盘猜作安装基线；请独立试装。"
                                .into(),
                        );
                    }
                }
            }
            if addons_unavailable {
                let note = result.merge_note.get_or_insert_with(String::new);
                note.push_str(" 无法核对附加集合，仍可独立试装。");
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
        pack_origin(&instance)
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
            let (plan, _) = super::modrinth_contents(&pack, &json)?;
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

pub(crate) fn pack_origin(
    instance: &instances::LoadedInstance,
) -> Result<Option<ylmcl_contract::PlatformPackOrigin>, CommandError> {
    #[derive(Deserialize)]
    struct Header {
        owner: String,
        source_sha1: String,
        platform: Option<ylmcl_contract::PlatformPackOrigin>,
    }
    let path = checked(&instance.dir, "pack-materials/index.json")?;
    let origin = match std::fs::File::open(&path) {
        Ok(file) => {
            let header: Header =
                serde_json::from_reader(std::io::BufReader::new(file)).map_err(error)?;
            if header.owner != instance.id() || !valid_hash(&header.source_sha1) {
                return Err(error("来源清单与这个实例不符。"));
            }
            header.platform
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(error(e)),
    };
    let origin = match origin {
        Some(origin) => origin,
        None => match std::fs::read(checked(&instance.dir, "platform-pack.json")?) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(error)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(error(e)),
        },
    };
    if !valid_hash(&origin.archive_sha1)
        || instance.document.source.id.rsplit_once('-').map(|(_, s)| s)
            != Some(origin.archive_sha1.as_str())
    {
        return Err(error("来源记录的发行文件与这个实例的原包指纹不一致。"));
    }
    Ok(Some(origin))
}

#[cfg(test)]
#[test]
fn streamed_review_matches_the_original_json_across_buffer_boundaries() {
    let data = (0..1000)
        .map(|i| {
            (
                format!("config/配置/文件 {i}.json"),
                (i, Some("x".repeat(49))),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        evidence_digest(&data).unwrap(),
        ylmcl_storage::sha1_hex(&serde_json::to_vec(&data).unwrap())
    );
}
