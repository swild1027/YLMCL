//! Plan from read-only facts. Only a confirmed plan can reach the transactional writer.
use super::{checked, eligible, error, read_index, valid_hash, Member, Reserve};
use crate::{instances, runtime, AppService};
use std::{
    io,
    path::{Path, PathBuf},
};
use ylmcl_contract::{CommandError, PackRepairPreview};
use ylmcl_core::pack_repair::{decide, Action, Observation};
use ylmcl_download::{materials::InstalledArtifacts, DownloadOptions, DownloadSpec};
use ylmcl_orchestrator::zip::VerifiedPackSource;
use ylmcl_storage::{sha1_file, sha1_hex, FileHash, Integrity};

enum RepairSource<'a> {
    Archive(&'a str),
    Blob(String),
    Acquire,
}

pub(crate) struct RepairAcquisition {
    cache: Option<PathBuf>,
    donors: InstalledArtifacts,
}

// No URL from a local game document is trusted. For Minecraft objects
// the digest itself determines the complete official address.
fn repair_url(hash: &FileHash, url: &str) -> bool {
    crate::recipe::public_url(url)
        || (hash.algorithm == ylmcl_storage::HashAlgorithm::Sha1
            && valid_hash(&hash.value)
            && url
                == format!(
                    "https://resources.download.minecraft.net/{}/{}",
                    &hash.value[..2],
                    hash.value
                ))
}

impl RepairAcquisition {
    pub(crate) async fn discover(
        service: &AppService,
        root: &Path,
        hashes: impl IntoIterator<Item = FileHash>,
    ) -> Result<Self, CommandError> {
        let cache = service.configured_file_cache(None)?;
        // A cache filename is only a hint; a bad cache hit must not prevent
        // trying an independent donor before network acquisition.
        let donors = service
            .installed_artifact_sources(hashes, None, None, root)
            .await;
        Ok(Self { cache, donors })
    }

    pub(crate) fn may_supply(&self, hash: &FileHash, url: Option<&str>) -> bool {
        url.is_some_and(|u| repair_url(hash, u))
            || self.donors.has_candidate(hash)
            || self
                .cache
                .as_ref()
                .is_some_and(|root| root.join(format!("{}.blob", hash.value)).is_file())
    }

    pub(crate) async fn materialize(
        &self,
        service: &AppService,
        hash: FileHash,
        size: u64,
        url: Option<&str>,
        dest: &Path,
    ) -> Result<(), CommandError> {
        let url = url.filter(|s| repair_url(&hash, s));
        let manager = service.file_downloader(None)?;
        let options = DownloadOptions {
            installed_artifacts: self.donors.clone(),
            max_bytes: Some(size),
            ..Default::default()
        };
        if let Some(cache) = &self.cache {
            let spec = DownloadSpec::with_checksum(url, hash, Some(size));
            manager
                .copy_cached(
                    cache,
                    &spec,
                    dest,
                    options,
                    service.config.cache_lock_timeout,
                    service.config.keep_resumable_parts,
                )
                .await
                .map_err(error)
        } else if let Some(url) = url {
            let spec = DownloadSpec::with_checksum([url], hash, Some(size));
            manager
                .download(&spec, dest, options)
                .await
                .map(|_| ())
                .map_err(error)
        } else if manager
            .copy_installed_material(&self.donors, &hash, size, dest)
            .await
            .map_err(error)?
        {
            Ok(())
        } else {
            Err(error("没有可用的下载地址或可信供体"))
        }
    }
}

struct RestoreFile<'a> {
    relative: &'a str,
    member: &'a Member,
    source: RepairSource<'a>,
}

struct RepairPlan<'a> {
    archive: Option<VerifiedPackSource>,
    view: PackRepairPreview,
    writes: Vec<RestoreFile<'a>>,
    acquisition: Option<RepairAcquisition>,
}

// The writer consumes only the operations chosen by the checked plan. The
// public preview is a projection: paths sent by a client are never executed.
struct ConfirmedRepair<'a> {
    token: String,
    writes: Vec<RestoreFile<'a>>,
    archive: Option<VerifiedPackSource>,
    acquisition: Option<RepairAcquisition>,
}
impl<'a> RepairPlan<'a> {
    fn confirm(self, token: &str) -> Result<ConfirmedRepair<'a>, CommandError> {
        if self.view.plan_token != token {
            return Err(error("文件已发生变化，请重新核对后再补回。"));
        }
        Ok(ConfirmedRepair {
            token: self.view.plan_token,
            writes: self.writes,
            archive: self.archive,
            acquisition: self.acquisition,
        })
    }
}
async fn verify_archive_source(
    path: PathBuf,
    sha1: String,
) -> Result<VerifiedPackSource, CommandError> {
    tokio::task::spawn_blocking(move || VerifiedPackSource::open(&path, &sha1))
        .await
        .map_err(error)?
        .map_err(error)
}
async fn plan_repair<'a>(
    service: &AppService,
    instance: &instances::LoadedInstance,
    index: &'a Reserve,
    supplied: Option<&Path>,
) -> Result<RepairPlan<'a>, CommandError> {
    let archive = match supplied {
        Some(path) => {
            Some(verify_archive_source(path.to_owned(), index.source_sha1.clone()).await?)
        }
        None => None,
    };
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
    let (_, addon_paths) = crate::addons::claims(&root)?;
    let mut writes = Vec::new();
    let mut unresolved = Vec::new();
    let effective = index.effective();
    for (relative, member) in &index.members {
        if addon_paths.contains(&relative.to_lowercase())
            || super::intent::suppresses(index, relative)
            || (super::super::upgrade::tracked(relative)
                && effective.as_ref().is_some_and(|e| {
                    e.files.get(relative).and_then(Option::as_deref) != Some(member.sha1.as_str())
                }))
        {
            result.changed.push(relative.clone());
            continue;
        }
        let observed = if !eligible(relative) {
            Observation::ReferenceOnly
        } else {
            let path = checked(&root, relative)?;
            match tokio::fs::symlink_metadata(&path).await {
                Ok(meta) if meta.is_file() => {
                    Observation::File(sha1_file(&path).await.map_err(error)?)
                }
                Ok(_) => Observation::Occupied,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    if checked(&root, &format!("{relative}.disabled"))?
                        .try_exists()
                        .map_err(error)?
                    {
                        Observation::Disabled
                    } else {
                        let source = match &member.archive_entry {
                            Some(entry)
                                if supplied.is_some()
                                    || (index.retained
                                        && checked(
                                            &instance.dir,
                                            "pack-materials/source.pack",
                                        )?
                                        .is_file()) =>
                            {
                                Some(RepairSource::Archive(entry))
                            }
                            None if index.retained => {
                                let relative = format!("pack-materials/blobs/{}", member.sha1);
                                checked(&instance.dir, &relative)?
                                    .is_file()
                                    .then_some(RepairSource::Blob(relative))
                            }
                            _ => None,
                        };
                        Observation::Missing(source)
                    }
                }
                Err(e) => return Err(error(e)),
            }
        };
        match decide(&member.sha1, observed) {
            Action::KeepSame => result.same += 1,
            Action::KeepChanged | Action::KeepDisabled => result.changed.push(relative.clone()),
            Action::ReferenceOnly => result.reference_files.push(relative.clone()),
            Action::Unavailable => unresolved.push((relative, member)),
            Action::Restore(source) => {
                result.missing.push(relative.clone());
                writes.push(RestoreFile {
                    relative,
                    member,
                    source,
                });
            }
        }
    }
    let acquisition = if unresolved.is_empty() {
        None
    } else {
        let acquisition = RepairAcquisition::discover(
            service,
            &root,
            unresolved
                .iter()
                .map(|(_, member)| FileHash::sha1(&member.sha1)),
        )
        .await?;
        for (relative, member) in unresolved {
            if acquisition.may_supply(&FileHash::sha1(&member.sha1), member.public_url.as_deref()) {
                result.missing.push(relative.clone());
                writes.push(RestoreFile {
                    relative,
                    member,
                    source: RepairSource::Acquire,
                });
            } else {
                result.unavailable.push(relative.clone());
            }
        }
        result.missing.sort();
        Some(acquisition)
    };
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
    Ok(RepairPlan {
        view: result,
        writes,
        acquisition,
        archive,
    })
}

impl AppService {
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
        plan_repair(self, &instance, &index, source)
            .await
            .map(|plan| Some(plan.view))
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
        let _runtime = runtime::GameWriteGuard::acquire(
            &self.coordination,
            scope,
            runtime::BusyOwner::Config("pack-repair".into()),
        )?;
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
        let confirmed = plan_repair(self, &instance, &index, supplied)
            .await?
            .confirm(token)?;
        apply_confirmed(self, &instance, &index, confirmed, &receipt, request_id).await
    }
}

async fn apply_confirmed(
    service: &AppService,
    instance: &instances::LoadedInstance,
    index: &Reserve,
    plan: ConfirmedRepair<'_>,
    receipt: &str,
    request_id: &str,
) -> Result<usize, CommandError> {
    let root = instance.game_dir();
    let id = instance.id();
    let ConfirmedRepair {
        token,
        writes,
        archive: mut verified,
        acquisition,
    } = plan;
    let count = writes.len();
    let mut tx = ylmcl_storage::InstallTransaction::begin(&root)
        .await
        .map_err(error)?;
    let mut archive = None;
    let result = async {
        for (
            i,
            RestoreFile {
                relative,
                member: item,
                source: input,
            },
        ) in writes.into_iter().enumerate()
        {
            let private_part = !matches!(input, RepairSource::Blob(_));
            let material = match input {
                RepairSource::Archive(entry) => {
                    if archive.is_none() {
                        let source = match verified.take() {
                            Some(source) => source,
                            None => {
                                verify_archive_source(
                                    checked(&instance.dir, "pack-materials/source.pack")?,
                                    index.source_sha1.clone(),
                                )
                                .await?
                            }
                        };
                        let opened = tokio::task::spawn_blocking(move || source.into_archive())
                            .await
                            .map_err(error)?
                            .map_err(error)?;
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
                }
                RepairSource::Blob(path) => checked(&instance.dir, &path)?,
                RepairSource::Acquire => {
                    let part = tx.scratch_dir().join(i.to_string());
                    acquisition
                        .as_ref()
                        .expect("planned acquisition")
                        .materialize(
                            service,
                            FileHash::sha1(&item.sha1),
                            item.size,
                            item.public_url.as_deref(),
                            &part,
                        )
                        .await
                        .map_err(|e| {
                            error(format!(
                                "无法取得 {relative}：{}。可重新提供原包（包内成员）或稍后重试。",
                                e.message
                            ))
                        })?;
                    part
                }
            };
            tx.require_absent(Path::new(&format!("{relative}.disabled")))
                .map_err(error)?;
            tx.require_current(Path::new(relative), None)
                .map_err(error)?;
            let integrity = Integrity::sha1(&item.sha1, Some(item.size)).map_err(error)?;
            if private_part {
                // The extractor wrote this private file on the transaction
                // volume. Check it and promote it without a second write.
                tx.stage_part(relative, &material, integrity)
                    .await
                    .map_err(error)?;
            } else {
                let mut file = tokio::fs::File::open(material).await.map_err(error)?;
                tx.stage_file(relative, &mut file, integrity)
                    .await
                    .map_err(error)?;
            }
        }
        if count > 0 {
            tx.stage_metadata(
                Path::new(".ylmcl/pack-repairs/current.json"),
                &(id, request_id, &token),
            )
            .await
            .map_err(error)?;
        }
        tx.require_current(Path::new(receipt), None)
            .map_err(error)?;
        tx.stage_json(receipt, &(id, token, count))
            .await
            .map_err(error)
    }
    .await;
    if let Err(reason) = result {
        tx.abort().await.map_err(error)?;
        return Err(reason);
    }
    let committed = tx.commit_retained().await.map_err(error)?;
    if let Err(e) = committed.cleanup().await {
        ylmcl_storage::diagnostic!("修复已提交，临时目录将在恢复时继续清理：{e}");
    }
    Ok(count)
}
