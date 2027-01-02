//! Import a prepared client pack as a new managed instance.
//!
//! The pack document is parsed by core; this module owns the file work: read
//! the container, create the instance, download its managed files, copy its
//! `overrides/` tree, and remove the instance if any step fails. An imported
//! instance has no install marker, so it cannot launch until the normal
//! install job commits.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use tokio::task::JoinSet;
use ylmcl_contract::{
    CommandError, CreateInstanceRequest, ErrorCode, ImportModpackRequest, ImportModpackResponse,
    InstanceComponent, InstanceSource, InstanceSourceKind,
};
use ylmcl_core::{
    modrinth, overrides_prefix, parse_index, IsolationFacts, ModpackError, ModpackPlan,
    MODRINTH_INDEX_ENTRY,
};
use ylmcl_download::{CancelToken, DownloadError, DownloadManager, DownloadOptions, DownloadSpec};
use ylmcl_orchestrator::zip::PackArchive;

use crate::source::{
    cancellation_error, CLIENT_PACK_ADAPTER, CURSEFORGE_PACK_ADAPTER, HMCL_PACK_ADAPTER,
    MCBBS_PACK_ADAPTER, MODRINTH_ADAPTER, PRISM_PACK_ADAPTER,
};
use crate::{curseforge, instances, AppService};

const MAX_INDEX_BYTES: usize = 16 * 1024 * 1024;
use ylmcl_contract::PackImportUpdate;

mod atlauncher;
mod client;
mod ftb;
mod hmcl;
pub(crate) mod independent;
pub mod intake;
mod lineage;
mod overlap;
mod packwiz;
pub(crate) mod prism;
mod reserve;
pub(crate) use reserve::intent as pack_intent;
pub(crate) use reserve::pack_origin;
pub(crate) use reserve::recorded_public_mods;
pub(crate) use reserve::repair::RepairAcquisition;
pub(crate) use reserve::withdraw::Prepared as PreparedWithdrawal;
pub use reserve::PackMaterialUsage;
pub(crate) use reserve::{donor_hints, export_members};
pub(crate) use reserve::{sharing_member, sharing_release};
mod solder;
mod upgrade;
pub(crate) use upgrade::review_only;

enum PackFormat {
    Modrinth(Option<ylmcl_contract::PlatformPackOrigin>),
    CurseForge(
        Option<ylmcl_contract::PlatformPackOrigin>,
        Vec<ylmcl_contract::PackRequirement>,
    ),
    Prism,
    Hmcl,
    Mcbbs,
    Client,
    Packwiz,
    Ftb,
    Solder,
    Atlauncher,
}

struct LocalPack {
    plan: ModpackPlan,
    overrides: OverridesDir,
    name: Option<String>,
}

// This optional sidecar is untrusted display data, never an install plan.
fn manual_notice(pack: &mut PackArchive) -> Option<String> {
    const BAD: &str = "无法核对包内 ylmcl-manual.json，请手动检查补件说明。";
    let bytes = match pack.read_optional("ylmcl-manual.json", 1024 * 1024) {
        Ok(bytes) => bytes?,
        Err(_) => return Some(BAD.into()),
    };
    #[derive(serde::Deserialize)]
    struct Note {
        manual: Vec<Entry>,
        unreadable: u64,
    }
    #[derive(serde::Deserialize)]
    struct Entry {
        mod_id: Option<String>,
        sha1: Option<String>,
    }
    let Ok(note) = serde_json::from_slice::<Note>(&bytes) else {
        return Some(BAD.into());
    };
    if note.manual.len() > 4096 {
        return Some(BAD.into());
    }
    let mut details = vec![];
    let mut count = 0;
    for entry in note.manual {
        let id = entry.mod_id.filter(|s| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        });
        let hash = entry
            .sha1
            .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()));
        if id.is_none() && hash.is_none() {
            continue;
        }
        count += 1;
        if details.len() < 3 {
            details.push(
                format!("{} {}", id.unwrap_or_default(), hash.unwrap_or_default())
                    .trim()
                    .to_owned(),
            );
        }
    }
    if count == 0 && note.unreadable == 0 {
        return Some(BAD.into());
    }
    let mut text = format!(
        "发送方提示：需手动取得 {count} 项，未能核验 {} 项。",
        note.unreadable
    );
    if !details.is_empty() {
        text.push_str(&details.join("、"));
    }
    if count > details.len() {
        text.push_str("… 全部条目见包内 ylmcl-manual.json");
    }
    Some(text)
}
impl AppService {
    pub fn pack_manual_notice(path: &Path) -> Option<String> {
        let mut pack = PackArchive::open(path).ok()?;
        if !pack
            .entry_names()
            .any(|name| name == ylmcl_core::MODRINTH_INDEX_ENTRY)
        {
            return None;
        }
        manual_notice(&mut pack)
    }
}

pub(crate) async fn import_local(
    service: &AppService,
    job: &crate::job::Job,
    data_dir: &Path,
    request: ImportModpackRequest,
) -> Result<ImportModpackResponse, CommandError> {
    job.import_update(&PackImportUpdate::ReadingManifest);
    if request
        .path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        use tokio::io::AsyncReadExt;
        let mut bytes = Vec::new();
        tokio::fs::File::open(&request.path)
            .await
            .map_err(|error| CommandError::invalid_argument(error.to_string()))?
            .take(MAX_INDEX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .await
            .map_err(|error| CommandError::invalid_argument(error.to_string()))?;
        if bytes.len() > MAX_INDEX_BYTES {
            return Err(CommandError::invalid_argument("整合包清单超过 16 MiB。"));
        }
        let json: Value = serde_json::from_slice(&bytes)
            .map_err(|error| CommandError::invalid_argument(error.to_string()))?;
        let (format, pack) = match intake::distribution(&json) {
            Some(intake::Pack::Ftb) => (PackFormat::Ftb, ftb::parse(&bytes)?),
            Some(intake::Pack::AtLauncher) => (PackFormat::Atlauncher, atlauncher::parse(&bytes)?),
            Some(intake::Pack::Solder) => (PackFormat::Solder, solder::parse(&bytes)?),
            _ => {
                return Err(CommandError::invalid_argument(
                    "无法识别此分发清单，请选择具体版本的 FTB、Solder 或 ATLauncher 清单。",
                ))
            }
        };
        return import_plan(service, job, data_dir, request, None, pack, format).await;
    }
    let mut archive = open_pack(&request.path).await?;
    let metadata = |archive: &mut PackArchive, name| {
        archive
            .read_optional(name, MAX_INDEX_BYTES)
            .map_err(|error| CommandError::invalid_argument(format!("无法读取整合包：{error}")))
    };
    if let Some(index) = metadata(&mut archive, MODRINTH_INDEX_ENTRY)? {
        let notice = manual_notice(&mut archive);
        let mut result =
            import_modrinth_index(service, job, data_dir, request, archive, &index, None).await?;
        result.manual_notice = notice;
        return Ok(result);
    }
    let (format, pack) = if let Some(manifest) = metadata(&mut archive, "mcbbs.packmeta")? {
        (
            PackFormat::Mcbbs,
            job.metadata(|| hmcl::mcbbs(service, &archive, &manifest))
                .await?,
        )
    } else if let Some(manifest) = metadata(&mut archive, "manifest.json")? {
        if hmcl::is_mcbbs_manifest(&manifest) {
            (
                PackFormat::Mcbbs,
                job.metadata(|| hmcl::mcbbs(service, &archive, &manifest))
                    .await?,
            )
        } else {
            let path = request.path.clone();
            let imported = import_curseforge_manifest(
                service,
                job,
                data_dir,
                request,
                archive,
                &manifest,
                None,
                || service.curseforge(),
            )
            .await?;
            let cover = crate::version_pools::pack_cover(data_dir, &imported.instance.id);
            if !cover.exists() {
                if let Ok(api) = service.curseforge() {
                    let lookup = async {
                        let hashes =
                            ylmcl_storage::hash_file(&path, ylmcl_storage::HashAlgorithm::Murmur2)
                                .await
                                .ok()?;
                        let url = api
                            .pack_icon_by_fingerprint(hashes.value.parse().ok()?, &hashes.sha1)
                            .await?;
                        crate::resource_install::download_project_cover(&url).await
                    };
                    if let Ok(Some(bytes)) =
                        tokio::time::timeout(std::time::Duration::from_secs(8), lookup).await
                    {
                        let _ = ylmcl_storage::write_atomic_blocking(&cover, &bytes);
                    }
                }
            }
            return Ok(imported);
        }
    } else if let Some(manifest) = metadata(&mut archive, "modpack.json")? {
        (PackFormat::Hmcl, hmcl::hmcl(&mut archive, &manifest)?)
    } else if let Some(pack) = prism::identify(&mut archive)? {
        (PackFormat::Prism, pack)
    } else if let Some(pack) = packwiz::identify(service, &mut archive).await? {
        (PackFormat::Packwiz, pack)
    } else if let Some(pack) = client::identify(&mut archive)? {
        (PackFormat::Client, pack)
    } else {
        return Err(CommandError::invalid_argument(
            "未找到支持的客户端整合包清单或完整客户端。请选择 Modrinth、CurseForge、Prism / MultiMC、HMCL、MCBBS 整合包或包含 versions 目录的完整客户端 ZIP。",
        ));
    };
    import_plan(service, job, data_dir, request, Some(archive), pack, format).await
}

pub(crate) async fn import(
    service: &AppService,
    job: &crate::job::Job,
    data_dir: &Path,
    request: ImportModpackRequest,
    origin: ylmcl_contract::PlatformPackOrigin,
) -> Result<ImportModpackResponse, CommandError> {
    job.import_update(&PackImportUpdate::ReadingManifest);
    let mut archive = open_pack(&request.path).await?;
    let index_bytes = archive
        .read(MODRINTH_INDEX_ENTRY, MAX_INDEX_BYTES)
        .map_err(|error| {
            CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "{} is not a readable .mrpack: {error}",
                    request.path.display()
                ),
            )
        })?;
    import_modrinth_index(
        service,
        job,
        data_dir,
        request,
        archive,
        &index_bytes,
        Some(origin),
    )
    .await
}

async fn import_modrinth_index(
    service: &AppService,
    job: &crate::job::Job,
    data_dir: &Path,
    request: ImportModpackRequest,
    archive: PackArchive,
    index: &[u8],
    origin: Option<ylmcl_contract::PlatformPackOrigin>,
) -> Result<ImportModpackResponse, CommandError> {
    let index_json: Value = serde_json::from_slice(index).map_err(|error| {
        CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "{} has an invalid {MODRINTH_INDEX_ENTRY}: {error}",
                request.path.display()
            ),
        )
    })?;
    let (plan, overrides) = modrinth_contents(&archive, &index_json)?;
    import_plan(
        service,
        job,
        data_dir,
        request,
        Some(archive),
        LocalPack {
            plan,
            overrides,
            name: None,
        },
        PackFormat::Modrinth(origin),
    )
    .await
}

/// Use the same selected transfer plan for cost preview and import.
pub(crate) fn modrinth_file_plan(
    archive: &PackArchive,
    index: &[u8],
) -> Result<ModpackPlan, CommandError> {
    let json = serde_json::from_slice(index).map_err(|e| {
        CommandError::invalid_argument(format!("无法读取 Modrinth 整合包清单：{e}"))
    })?;
    modrinth_contents(archive, &json).map(|(plan, _)| plan)
}

fn modrinth_contents(
    archive: &PackArchive,
    json: &Value,
) -> Result<(ModpackPlan, OverridesDir), CommandError> {
    if archive.has_duplicate_names() {
        return Err(CommandError::invalid_argument(
            "Modrinth 整合包包含重复的 ZIP 项目。",
        ));
    }
    let mut plan = parse_index(json).map_err(modpack_error)?;
    let mut overrides = checked_overrides_prefix(&overrides_prefix(json))?;
    overrides.selected = Some(
        modrinth::select_overrides(
            &mut plan,
            &overrides.dir.replace('\\', "/"),
            modrinth::PackSide::Client,
            archive.names(),
        )
        .map_err(modpack_error)?,
    );
    Ok((plan, overrides))
}

pub(crate) async fn import_curseforge(
    service: &AppService,
    job: &crate::job::Job,
    data_dir: &Path,
    request: ImportModpackRequest,
    api: curseforge::Api<'_>,
    origin: ylmcl_contract::PlatformPackOrigin,
) -> Result<ImportModpackResponse, CommandError> {
    job.import_update(&PackImportUpdate::ReadingManifest);
    let mut archive = open_pack(&request.path).await?;
    let manifest = archive
        .read("manifest.json", MAX_INDEX_BYTES)
        .map_err(|error| {
            CommandError::invalid_argument(format!("无法读取 CurseForge 整合包清单：{error}"))
        })?;
    import_curseforge_manifest(
        service,
        job,
        data_dir,
        request,
        archive,
        &manifest,
        Some(origin),
        || Ok(api.clone()),
    )
    .await
}

#[expect(
    clippy::too_many_arguments,
    reason = "local and platform inputs both use this single verified manifest import"
)]
async fn import_curseforge_manifest<'a>(
    service: &AppService,
    job: &crate::job::Job,
    data_dir: &Path,
    request: ImportModpackRequest,
    archive: PackArchive,
    manifest: &[u8],
    origin: Option<ylmcl_contract::PlatformPackOrigin>,
    api: impl Fn() -> Result<curseforge::Api<'a>, CommandError>,
) -> Result<ImportModpackResponse, CommandError> {
    job.import_update(&PackImportUpdate::ResolvingDependencies);
    let (plan, prefix, recommended, needs) = job
        .metadata(|| curseforge::pack::prepare(manifest, &api))
        .await?;
    let mut overrides = checked_overrides_prefix(&prefix)?;
    overrides.memory_mb = recommended;
    if service.config.pack_inbox.is_none() && !needs.is_empty() {
        let n = &needs[0];
        return Err(ylmcl_contract::AcquisitionError::new(
            ylmcl_contract::AcquisitionFailureReason::SourceRestricted,
            format!(
                "有 {} 个必需文件无法自动下载。{} · {}。{}",
                needs.len(),
                n.path,
                n.reason,
                n.page
            ),
        )
        .to_command_error());
    }
    import_plan(
        service,
        job,
        data_dir,
        request,
        Some(archive),
        LocalPack {
            plan,
            overrides,
            name: None,
        },
        PackFormat::CurseForge(origin, needs),
    )
    .await
}

fn check_import_layout(
    policy: ylmcl_core::IsolationPolicy,
    mod_capable: bool,
    existing_client: bool,
) -> Result<(), CommandError> {
    // An imported pack's overrides are written before the install root (and
    // therefore the isolated writable directory) is known. Applying an
    // isolating policy here would silently split user data, so refuse instead
    // of guessing. Any undecidable policy is refused for the same reason.
    let layout = if existing_client {
        // Existing clients already carry their writable directory layout.
        Ok(false)
    } else {
        policy.resolve(IsolationFacts {
            mod_capable,
            release: None,
        })
    };
    match layout {
        Ok(false) => {}
        Ok(true) => {
            return Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "the launcher isolation policy {policy} would put the imported pack in an \
                     isolated writable directory, but its overrides are copied before the install \
                     root is known; choose Off for this import, or create and install the instance explicitly"
                ),
            ));
        }
        Err(error) => {
            return Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "the launcher isolation policy {policy} cannot be applied to an imported \
                     pack: {error}"
                ),
            ));
        }
    }
    Ok(())
}

async fn import_plan(
    service: &AppService,
    job: &crate::job::Job,
    data_dir: &Path,
    request: ImportModpackRequest,
    mut archive: Option<PackArchive>,
    pack: LocalPack,
    source: PackFormat,
) -> Result<ImportModpackResponse, CommandError> {
    let LocalPack {
        mut plan,
        overrides,
        name,
    } = pack;
    // Modrinth has already selected and checked its two layers. Other
    // adapters still meet the single-transferring-writer contract at the
    // common import boundary, before creating a candidate or a file task.
    if !matches!(source, PackFormat::Modrinth(_)) {
        plan.files = modrinth::resolve_pack_files(plan.files).map_err(modpack_error)?;
    }
    let (adapter, format) = match source {
        PackFormat::Modrinth(_) => (MODRINTH_ADAPTER, "mrpack"),
        PackFormat::CurseForge(..) => (CURSEFORGE_PACK_ADAPTER, "curseforge"),
        PackFormat::Prism => (PRISM_PACK_ADAPTER, "prism"),
        PackFormat::Hmcl => (HMCL_PACK_ADAPTER, "hmcl"),
        PackFormat::Mcbbs => (MCBBS_PACK_ADAPTER, "mcbbs"),
        PackFormat::Client => (CLIENT_PACK_ADAPTER, "client"),
        PackFormat::Packwiz => (crate::source::PACKWIZ_ADAPTER, "packwiz"),
        PackFormat::Ftb => (crate::source::FTB_PACK_ADAPTER, "ftb"),
        PackFormat::Solder => (crate::source::SOLDER_PACK_ADAPTER, "solder"),
        PackFormat::Atlauncher => (crate::source::ATLAUNCHER_PACK_ADAPTER, "atlauncher"),
    };
    let pack_sha1 = if let Some(container) = &archive {
        container
            .source_sha1()
            .expect("import opens a fingerprinted archive")
            .to_owned()
    } else {
        ylmcl_storage::sha1_file(&request.path)
            .await
            .map_err(|error| {
                CommandError::invalid_argument(format!("无法读取整合包校验值：{error}"))
            })?
    };
    let platform = match &source {
        PackFormat::Modrinth(origin) | PackFormat::CurseForge(origin, _) => origin.as_ref(),
        _ => None,
    };
    if platform.is_some_and(|origin| origin.archive_sha1 != pack_sha1) {
        return Err(CommandError::invalid_argument(
            "发行文件的实际字节与平台记录不一致。",
        ));
    }
    let name = request
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .or_else(|| {
            name.as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
        })
        .map(str::to_string)
        .or_else(|| {
            request
                .path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "Modpack".to_string());
    let loader_component = plan.loader.as_ref().map(|loader| InstanceComponent {
        id: loader.id.clone(),
        version: loader.version.clone(),
        source: Some(format.into()),
    });

    check_import_layout(
        instances::launcher_isolation_policy(data_dir)?,
        loader_component.is_some(),
        matches!(source, PackFormat::Client),
    )?;

    job.checkpoint().await?;
    let input = instances::pack_candidate::Input {
        archive_sha1: pack_sha1.clone(),
        predecessor: request.update_from.clone(),
        platform: platform.cloned(),
    };
    let id = job
        .owned_instance()
        .unwrap_or_else(|| instances::pack_candidate::id(&job.id));
    // Persist ownership before creating even the empty candidate directory.
    let binding_root = job.pack_root(data_dir)?;
    job.remember_instance(&id)?;
    let existing = instances::pack_candidate::load(data_dir, &id, &binding_root)?;
    if let Some(existing) = existing {
        if existing.document.source.id != format!("{format}-{pack_sha1}")
            || existing.game_version()? != plan.minecraft
        {
            return Err(CommandError::invalid_argument(
                "整合包或目标配置已改变，无法继续上次任务。请重新创建任务。",
            ));
        }
        let scope = crate::runtime::SessionScope::for_instance(&existing);
        job.reserve_scope(&service.coordination, scope)?;
        let existing = instances::pack_candidate::recover(existing, &job.id, &binding_root).await?;
        let ready = match instances::pack_candidate::prepared(&existing, &input)? {
            Some(counts) => Some(counts),
            None => reserve::committed_import(
                &existing,
                &job.id,
                &pack_sha1,
                request.update_from.as_ref(),
                platform,
            )?,
        };
        if let Some((files, overrides)) = ready {
            return Ok(pack_response(&existing, files, overrides));
        }
        if !instances::pack_candidate::owns(&existing, &job.id)
            || instances::pack_candidate::visible(&existing)?
        {
            return Err(CommandError::invalid_argument(
                "旧任务的实例已可见，不能覆盖；请独立重新导入。",
            ));
        }
        // Retry rebuilds the task-owned, unpublished payload. No attempt is
        // made to resume halfway through copying edits or placing overrides.
        let guard = job
            .scope_guard
            .lock()
            .unwrap()
            .take()
            .expect("candidate owns scope");
        remove_import_under_guard(&existing, guard)?;
    }
    if let Some(binding) = &request.update_from {
        let prior = instances::load(data_dir, &binding.instance_id)?;
        if prior.document.source.id != binding.previous_source
            || pack_sha1 != binding.candidate_sha1
        {
            return Err(CommandError::invalid_argument(
                "原实例或候选包已改变，请重新查看两份包。",
            ));
        }
    }

    let mut instance = instances::pack_candidate::create(
        data_dir,
        &job.id,
        &id,
        &binding_root,
        CreateInstanceRequest {
            name,
            version: plan.minecraft.clone(),
            source: Some(InstanceSource {
                kind: InstanceSourceKind::Local,
                id: format!("{format}-{pack_sha1}"),
                adapter: Some(adapter.into()),
                note: request
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_string),
            }),
            java: request.java,
            player_name: None,
            memory_mb: None,
            components: loader_component.clone().into_iter().collect(),
        },
    )?;
    instance.document.pack_memory_mb = overrides.memory_mb.filter(|mb| (512..=65536).contains(mb));
    let scope = crate::runtime::SessionScope::for_instance(&instance);
    job.reserve_scope(&service.coordination, scope)?;
    let game_dir = instance.game_dir();
    let result = async {
        if let Some(patch) = &overrides.prism_patch {
            prism::save_patch(&instance, patch)?;
        }
        if let Some(container) = archive.as_mut() {
            let mut candidates = Vec::new();
            if let Some(icon) = overrides.pack_icon.as_ref() {
                candidates.push(icon.clone());
            }
            let prefix = overrides.dir.replace('\\', "/");
            for prefix in ["", prefix.trim_end_matches('/')] {
                for name in crate::version_pools::COVER_PATHS {
                    candidates.push(if prefix.is_empty() {
                        name.to_string()
                    } else {
                        format!("{prefix}/{name}")
                    });
                }
            }
            for name in candidates {
                if let Ok(Some(bytes)) = container.read_optional(&name, 8 * 1024 * 1024) {
                    if crate::version_pools::is_cover_image(&bytes) {
                        // Artwork is optional; a failure to retain it must not reject the pack.
                        let _ = ylmcl_storage::write_atomic_blocking(
                            instance.dir.join("pack-cover.png"),
                            &bytes,
                        );
                        break;
                    }
                }
            }
        }
        // A digest-only baseline is enough to compare a future standard or Prism pack. Retaining
        // source bytes remains opt-in and is independent of that baseline.
        let keep_materials = request.keep_repair_materials.or_else(|| {
            matches!(
                source,
                PackFormat::Modrinth(_) | PackFormat::CurseForge(..) | PackFormat::Prism
            )
            .then_some(false)
        });
        let mut materials = None;
        let mut prism_evidence = None;
        if let Some(keep) = keep_materials {
            let members = reserve::archive_members(archive.as_ref(), &overrides);
            let (archive_members, identities) = if matches!(source, PackFormat::Prism) {
                let mut container = archive.take().expect("Prism uses a ZIP");
                let cancel = job.cancel.clone();
                let (opened, members, evidence) = tokio::task::spawn_blocking(move || {
                    let evidence =
                        lineage::prism(&mut container, &members, || cancel.is_cancelled());
                    (container, members, evidence)
                })
                .await
                .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
                archive = Some(opened);
                job.checkpoint().await?;
                prism_evidence = Some(evidence);
                (members, Default::default())
            } else {
                (members, upgrade::identities(&plan.files))
            };
            materials = Some(reserve::ImportMaterials {
                source: &request.path,
                sha: &pack_sha1,
                keep,
                archive_members,
                identities,
                plan: &plan,
                components: overrides.archives.len(),
                update_from: request.update_from.clone(),
            });
        }
        let wanted = materials
            .as_ref()
            .map(|m| reserve::recordable_entries(&m.archive_members, &plan))
            .unwrap_or_default();
        let skipped_launch = overrides.skipped_launch;
        let mut stats = Box::pin(populate(
            service,
            job,
            &game_dir,
            archive,
            overrides,
            &plan,
            &source,
            MaterializationHints {
                predecessor: request
                    .update_from
                    .as_ref()
                    .map(|binding| binding.instance_id.as_str()),
                archive_entries: wanted,
                prism_evidence,
                record_members: materials.is_some(),
            },
        ))
        .await?;
        job.set_phase("finalizing_import");
        let mut index = match materials {
            Some(mut materials) => {
                if let Some(identities) = stats.prism_identities.take() {
                    materials.identities = identities;
                }
                Some(reserve::retain(&instance, materials, &stats, job).await?)
            }
            None => None,
        };
        if let Some((binding, token)) = request
            .update_from
            .as_ref()
            .and_then(|b| Some((b, b.merge_token.as_deref()?)))
        {
            let mut materials = index
                .take()
                .ok_or_else(|| CommandError::invalid_argument("新版缺少内容清单"))?;
            let service = service.clone();
            let data = data_dir.to_owned();
            let candidate = instance.clone();
            let (binding, token) = (binding.clone(), token.to_owned());
            index = Some(
                tokio::task::spawn_blocking(move || {
                    let prior = instances::load(&data, &binding.instance_id)?;
                    upgrade::merge(
                        &service,
                        &prior,
                        &candidate,
                        &binding,
                        &token,
                        &mut materials,
                    )?;
                    Ok::<_, CommandError>(materials)
                })
                .await
                .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))??,
            );
        }
        if let Some((binding, addons)) = request
            .update_from
            .as_ref()
            .and_then(|binding| Some((binding, binding.addons.as_ref()?)))
        {
            // Existing three-way edits are applied first, so a carried
            // collection must not overwrite the resulting player intent.
            let mut protected = std::collections::BTreeSet::new();
            if let Some(base) = index.as_ref().filter(|_| binding.merge_token.is_some()) {
                if let (Some(upstream), Some(effective)) =
                    (reserve::as_baseline(base), base.effective.as_ref())
                {
                    protected.extend(
                        upstream
                            .files
                            .keys()
                            .chain(effective.files.keys())
                            .filter(|p| upstream.files.get(*p) != effective.files.get(*p))
                            .map(|p| p.to_lowercase()),
                    );
                }
            }
            service
                .inherit_addons(&binding.instance_id, &game_dir, addons, protected)
                .await?;
        }
        job.checkpoint().await?;
        // An optional remote cover must not delay the first required file or its controls.
        let pack_cover = instance.dir.join("pack-cover.png");
        if let PackFormat::Modrinth(origin) = &source {
            let lookup = async {
                let url = match origin.as_ref().map(|o| &o.project_id) {
                    Some(id) => {
                        crate::resource_source::pack_icon_by_project(
                            &service.client,
                            &service.config,
                            id,
                        )
                        .await?
                    }
                    None if !pack_cover.is_file() => {
                        crate::resource_source::pack_icon_by_hash(
                            &service.client,
                            &service.config,
                            &pack_sha1,
                        )
                        .await?
                    }
                    None => return None,
                };
                crate::resource_install::download_project_cover(&url).await
            };
            if let Ok(Some(bytes)) =
                tokio::time::timeout(std::time::Duration::from_secs(5), lookup).await
            {
                let _ = ylmcl_storage::write_atomic_blocking(&pack_cover, &bytes);
            }
        }
        job.checkpoint().await?;
        if matches!(source, PackFormat::Client) {
            instances::pin_imported_client(&mut instance, &plan.minecraft)?;
        }
        if let Some(index) = index.as_mut() {
            index.platform = platform.cloned();
        }
        instances::pack_candidate::publish(
            &mut instance,
            job,
            index.as_ref(),
            instances::pack_candidate::Receipt {
                input,
                managed_files: stats.files,
                overrides: stats.overrides,
                skipped_launch,
            },
        )
        .await?;
        job.note_prepared(&instance);
        job.finish_stage("finalizing_import");
        Ok::<_, CommandError>(stats)
    }
    .await;
    match result {
        Ok(stats) => Ok(pack_response(&instance, stats.files, stats.overrides)),
        Err(error) => {
            if job.preserve_for_exit() {
                return Err(error);
            }
            // All writers have joined before removing the unfinished instance.
            let guard = job
                .scope_guard
                .lock()
                .unwrap()
                .take()
                .expect("import owns scope");
            if let Err(cleanup) = remove_import_under_guard(&instance, guard) {
                return Err(CommandError::new(
                    ErrorCode::InstallFailed,
                    format!(
                        "导入已停止，但未能清理 {}：{}。原始原因：{}",
                        game_dir.display(),
                        cleanup.message,
                        error.message
                    ),
                ));
            }
            job.forget_instance(Some(&id));
            Err(error)
        }
    }
}

pub(crate) fn pack_response(
    instance: &instances::LoadedInstance,
    files: usize,
    overrides: usize,
) -> ImportModpackResponse {
    ImportModpackResponse {
        instance: instance.summary(false),
        manual_notice: None,
        launch_notice: instances::pack_candidate::launch_notice(instance),
        managed_files: files,
        overrides,
        loader: instance
            .document
            .components
            .iter()
            .find(|component| component.id != "game")
            .cloned(),
    }
}

struct PopulateStats {
    prism_identities: Option<pack_intent::Identities>,
    files: usize,
    overrides: usize,
    extracted: std::collections::BTreeMap<String, ylmcl_orchestrator::zip::ExtractedMember>,
    verified_files: std::collections::BTreeMap<String, (u64, String)>,
}

struct MaterializationHints<'a> {
    prism_evidence: Option<lineage::PrismEvidence>,
    predecessor: Option<&'a str>,
    archive_entries: std::collections::BTreeSet<String>,
    record_members: bool,
}

/// Keep the runtime lock while removing content and the registration, then
/// remove its now-unreachable empty directories after the lock handle closes.
pub(crate) fn remove_import_under_guard(
    instance: &instances::LoadedInstance,
    guard: crate::runtime::GameWriteGuard,
) -> Result<(), CommandError> {
    let scope = crate::runtime::SessionScope::for_instance(instance);
    if !guard.owns(&scope) {
        return Err(CommandError::invalid_argument(
            "导入目录的写入范围已改变，未清理。",
        ));
    }
    instances::pack_candidate::check_private(instance)?;
    let state = ylmcl_storage::install::state_dir_for(&instance.dir);
    if !ylmcl_storage::install::transaction_dirs(&state).is_empty() {
        return Err(CommandError::invalid_argument(
            "导入事务仍需恢复，已保留候选目录。",
        ));
    }
    crate::storage_center::protect_removal(instance.data_dir(), &instance.dir)?;
    let files = instances::removal::Inventory::inspect(&instance.dir, true, true)?;
    instances::remove_managed_version_contents(
        instance,
        &instance.dir,
        &scope.lock_path,
        &files,
        &|_, _| {},
    )?;
    drop(guard);
    instances::finish_managed_version_delete(&scope.lock_path, &instance.dir)
}

#[derive(Default)]
struct OverridesDir {
    pack_icon: Option<String>,
    dir: String,
    exclude: Vec<String>,
    prism_patch: Option<prism::LaunchPatch>,
    skipped_launch: Option<instances::pack_candidate::SkippedLaunch>,
    mapped: Vec<(String, String)>,
    selected: Option<std::collections::BTreeMap<String, String>>,
    memory_mb: Option<i32>,
    archives: Vec<ComponentArchive>,
}

struct ComponentArchive {
    url: String,
    checksum: ylmcl_storage::FileHash,
    size: Option<u64>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "acquisition hints are optional for this private import"
)]
async fn populate(
    service: &AppService,
    job: &crate::job::Job,
    game_dir: &Path,
    archive: Option<PackArchive>,
    overrides: OverridesDir,
    plan: &ModpackPlan,
    source: &PackFormat,
    hints: MaterializationHints<'_>,
) -> Result<PopulateStats, CommandError> {
    let token = job.cancel.child();
    job.checkpoint().await?;
    let download = if matches!(source, PackFormat::Atlauncher) {
        // The ATLauncher CDN serves many small files on one host. Bursting at the
        // general ceiling caused healthy artifacts to stall and trip host cooldown.
        let mut policy = crate::install::file_download_config(&service.config)?;
        policy.concurrency = policy.concurrency.min(6);
        policy.origin_concurrency = policy.origin_concurrency.min(3);
        policy.adaptive = None;
        policy.idle_timeout = policy.idle_timeout.max(std::time::Duration::from_secs(65));
        policy.first_byte_timeout = policy
            .first_byte_timeout
            .max(std::time::Duration::from_secs(20));
        let manager = service
            .download_runtime
            .manager(policy)
            .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))?;
        job.track_download(&manager);
        manager
    } else {
        service.file_downloader(Some(job))?
    };
    let cache = service.configured_file_cache(Some(job))?.map(Arc::new);
    let needs = match source {
        PackFormat::CurseForge(_, needs) => needs.as_slice(),
        _ => &[],
    };
    let mut transfers = plan
        .files
        .iter()
        .filter(|file| needs.is_empty() || !file.downloads.is_empty())
        .map(|file| {
            let checksum = ylmcl_storage::FileHash::new(&file.hash_format, &file.hash)
                .map_err(|e| CommandError::invalid_argument(format!("{}：{e}", file.path)))?;
            Ok((file, checksum))
        })
        .collect::<Result<Vec<_>, CommandError>>()?;
    // For disjoint pack members, give larger bodies a head start. The
    // manifest and overlay order are untouched.
    if transfers.len() >= 16
        && matches!(source, PackFormat::Modrinth(_) | PackFormat::CurseForge(..))
    {
        transfers.sort_by_key(|(file, _)| std::cmp::Reverse(file.size.unwrap_or(0)));
    }
    let installed = service
        .installed_artifact_sources(
            transfers.iter().map(|(_, checksum)| checksum.clone()),
            cache.as_deref().map(PathBuf::as_path),
            hints.predecessor,
            game_dir,
        )
        .await;
    let cache_lock_timeout = service.config.cache_lock_timeout;
    let keep_resumable_parts = service.config.keep_resumable_parts;
    let pending = if overlap::eligible(archive.as_ref(), &overrides, plan, source) {
        tempfile::Builder::new()
            .prefix(".pack-download-")
            .tempdir_in(game_dir)
            .ok()
    } else {
        None
    };
    let total = plan.files.len();
    let interim = std::sync::atomic::AtomicUsize::new(0);
    let archives = overrides.archives;
    // A validated transfer targets one final path. Later component
    // archives still invalidate this evidence for adapters that have them.
    let record_files = hints.record_members && archives.is_empty();
    job.import_update(&PackImportUpdate::FilesPlanned {
        extract_overrides: archive.is_some(),
        files: plan.files.len(),
        components: archives.len(),
    });
    let destination = game_dir.to_path_buf();
    // A component may overwrite an earlier member. Its producer is not this
    // extraction, so it stays on the observed-file path.
    let wanted = if archives.is_empty() {
        hints.archive_entries
    } else {
        Default::default()
    };
    let extract = async {
        let result = if let Some(archive) = archive {
            let mut evidence = hints.prism_evidence;
            job.import_update(&PackImportUpdate::ExtractingOverrides);
            let extraction_stages = Arc::clone(&job.stages);
            let token = token.clone();
            let result = tokio::task::spawn_blocking(move || {
                let scratch = tempfile::Builder::new()
                    .prefix(".import-")
                    .tempdir_in(&destination)
                    .map_err(|e| {
                        CommandError::new(
                            ErrorCode::InstallFailed,
                            format!("无法准备整合包暂存目录。{e}"),
                        )
                    })?;
                let staging = scratch.path();
                let mut remaining = ylmcl_orchestrator::zip::MAX_UNPACKED_BYTES;
                let checkpoint = || blocking_checkpoint(&token).map_err(|error| error.message);
                let progress = |written: usize, total: usize| {
                    if total == 0 {
                        return;
                    }
                    if let Some(stage) = extraction_stages
                        .lock()
                        .unwrap()
                        .iter_mut()
                        .find(|s| s.id == "extracting_overrides")
                    {
                        stage.completed = Some(written as u64);
                        stage.total = Some(total as u64);
                        stage.unit = Some("files".into());
                    }
                };
                let mut receipts = match overrides.selected.as_ref() {
                    Some(files) => archive.unpack_selected(
                        files,
                        &staging.join(&overrides.dir),
                        &mut remaining,
                        &wanted,
                        &checkpoint,
                        &progress,
                    ),
                    None => archive.unpack_layer(
                        Path::new(&overrides.dir),
                        staging,
                        &overrides.exclude,
                        &overrides.mapped,
                        &mut remaining,
                        &wanted,
                        evidence
                            .as_mut()
                            .map(|e| e as &mut dyn ylmcl_orchestrator::zip::MemberInspector),
                        &checkpoint,
                        &progress,
                    ),
                }
                .map_err(|error| {
                    if token.is_cancelled() {
                        return cancellation_error("while extracting pack");
                    }
                    CommandError::new(
                        ErrorCode::InstallFailed,
                        format!("cannot extract the modpack container: {error}"),
                    )
                })?;
                let source = staging.join(&overrides.dir);
                let (count, copied) = if source.is_dir() {
                    merge_directory(&source, &destination, &token)?
                } else {
                    (0, false)
                };
                // Only the successful same-volume rename carries the producer's
                // proof unchanged. Unusual copy fallbacks are observed later.
                if copied {
                    receipts.clear();
                }
                drop(scratch);
                Ok::<_, CommandError>((count, receipts, evidence.map(|e| e.identities)))
            })
            .await
            .map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("modpack extraction task failed: {error}"),
                )
            })??;
            job.finish_stage("extracting_overrides");
            result
        } else {
            (0, Default::default(), None)
        };
        Ok::<_, CommandError>(result)
    };
    let delivery = curseforge::supply::Delivery {
        service,
        job,
        cancel: &token,
        cache: cache.as_deref().map(PathBuf::as_path),
        game: pending.as_ref().map_or(game_dir, |d| d.path()),
        download: &download,
    };
    let bulk = async {
        let game_dir = delivery.game;
        if total != 0 && pending.is_none() {
            job.import_update(&PackImportUpdate::ProcessingFiles {
                completed: 0,
                total,
            });
        }
        use ylmcl_download::file_batch::{self, Attempt, BatchError};
        let mut parked = ylmcl_download::RecoveryQueue::default();
        let mut completed = 0;
        let mut verified_files = std::collections::BTreeMap::new();
        let start_file = |index: usize, budget, token: ylmcl_download::CancelToken| {
            let (file, checksum) = &transfers[index];
            let checksum = checksum.clone();
            let mut download = download.clone();
            let cache = cache.clone();
            let target = game_dir.join(&file.path);
            job.start_pack_file(index, target.clone(), download.begin_pack_file());
            let size = file.size;
            let proof_path = record_files.then(|| file.path.clone());
            let sources = file.downloads.clone();
            let installed = installed.clone();
            let work = async move {
                if !token.ready().await {
                    return Err(cancellation_error("before downloading pack file"));
                }
                if std::fs::metadata(&target).is_ok_and(|meta| {
                    meta.is_file() && size.is_none_or(|expected| expected == meta.len())
                }) {
                    if let Ok(actual) = ylmcl_storage::hash_file(&target, checksum.algorithm).await
                    {
                        if actual.value == checksum.value {
                            let proof = proof_path
                                .zip(size)
                                .map(|(path, size)| (path, (size, actual.sha1)));
                            return Ok::<_, CommandError>(Attempt::Complete((index, Ok(proof))));
                        }
                    }
                }
                if sources.is_empty() {
                    return Err(CommandError::invalid_argument(format!(
                        "整合包内文件 {} 的校验失败，且清单未提供补全地址。请重新下载完整整合包。",
                        target.display(),
                    )));
                }
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent).map_err(|error| {
                        CommandError::new(
                            ErrorCode::InstallFailed,
                            format!("cannot create {}: {error}", parent.display()),
                        )
                    })?;
                }
                let known_sha = (checksum.algorithm == ylmcl_storage::HashAlgorithm::Sha1)
                    .then(|| checksum.value.clone());
                let spec = DownloadSpec::with_checksum(sources, checksum, size);
                let options = DownloadOptions {
                    cancel: Some(token.clone()),
                    defer_initial_cooldown: true,
                    cooldown_wait_limit: budget,
                    installed_artifacts: installed,
                    ..Default::default()
                };
                let result = if let Some(cache) = cache {
                    download
                        .copy_cached(
                            &cache,
                            &spec,
                            &target,
                            options,
                            cache_lock_timeout,
                            keep_resumable_parts,
                        )
                        .await
                } else {
                    download.download(&spec, &target, options).await.map(|_| ())
                };
                if let Err(error) = &result {
                    if let Some(ticket) = download.recovery_ticket(&token, error) {
                        return Ok(Attempt::Complete((index, Err(ticket))));
                    }
                }
                Attempt::from_download(result.map(|()| {
                    let proof = proof_path
                        .zip(size)
                        .zip(known_sha)
                        .map(|((path, size), sha)| (path, (size, sha)));
                    (index, Ok(proof))
                }))
                .map_err(|error| match error {
                    DownloadError::Cancelled { .. } => {
                        cancellation_error("while downloading a pack file")
                    }
                    other => crate::download_problem::pack_file(&target, &other),
                })
            };
            async move { work.await.map_err(|error| (index, error)) }
        };
        // Drain healthy work before parking. A probe only re-enters the
        // ordinary per-file path, never the importer or publication step.
        let mut retry: Option<Vec<usize>> = None;
        let mut wave = token.clone();
        loop {
            file_batch::run(
                retry.as_ref().map_or(transfers.len(), Vec::len),
                download.work_window(),
                &wave,
                |slot, budget, token| match &retry {
                    Some(files) => start_file(files[slot], Some(std::time::Duration::ZERO), token),
                    None => start_file(slot, budget, token),
                },
                |(index, result)| {
                    job.finish_pack_file(index);
                    let proof = match result {
                        Ok(proof) => proof,
                        Err(ticket) => {
                            parked.park_named(
                                index,
                                ticket,
                                Some(std::path::Path::new(&transfers[index].0.path)),
                            );
                            return;
                        }
                    };
                    if let Some((path, verified)) = proof {
                        verified_files.insert(path, verified);
                    }
                    completed += 1;
                    // The reader samples this in-memory counter. Throttling
                    // the writer can freeze it until a slow last file ends.
                    job.stage_count("processing_files", completed as u64, total as u64, "files");
                    interim.store(completed, std::sync::atomic::Ordering::Relaxed);
                },
            )
            .await
            .map_err(|error| match error {
                BatchError::File((index, error)) => {
                    if error.code != ErrorCode::Cancelled {
                        job.pack_failure(std::path::Path::new(&transfers[index].0.path), &error);
                    }
                    error
                }
                BatchError::Cancelled => cancellation_error("while downloading pack files"),
                BatchError::Worker(error) => CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("pack download task failed: {error}"),
                ),
            })?;
            drop(wave);
            if parked.is_empty() {
                break;
            }
            let (indices, next) = parked
                .next(&token)
                .await
                .ok_or_else(|| cancellation_error("while waiting for pack sources"))?;
            retry = Some(indices);
            wave = next;
        }
        Ok::<_, CommandError>(verified_files)
    };

    let files = async {
        if needs.is_empty() {
            return Ok((bulk.await?, Vec::new()));
        }
        overlap::join(
            Box::pin(bulk),
            Box::pin(delivery.automatic(needs.to_vec())),
            &token,
            || {},
        )
        .await
    };
    let prepare_files = async {
        if pending.is_some() {
            overlap::join(Box::pin(extract), Box::pin(files), &token, || {
                job.import_update(&PackImportUpdate::ProcessingFiles {
                    completed: interim.load(std::sync::atomic::Ordering::Relaxed),
                    total,
                });
            })
            .await
        } else {
            Ok((extract.await?, files.await?))
        }
    };
    let ((overrides_count, extracted, prism_identities), (verified_files, remaining)) =
        if let Some(cache) = cache.as_ref().filter(|_| {
            needs.is_empty()
                && transfers.len() >= 16
                && download.work_window() > 1
                && job.installing_pack()
                && matches!(source, PackFormat::Modrinth(_) | PackFormat::CurseForge(..))
        }) {
            let prime_cancel = token.child().bounded();
            let prime = crate::source::prime_installer(
                &service.config,
                job,
                &download,
                plan,
                cache,
                &prime_cancel,
            );
            tokio::pin!(prime, prepare_files);
            tokio::select! {
                biased;
                result = &mut prepare_files => {
                    prime_cancel.cancel();
                    prime.await;
                    result?
                }
                _ = &mut prime => prepare_files.await?,
            }
        } else {
            prepare_files.await?
        };
    if !needs.is_empty() {
        Box::pin(delivery.wait(remaining, total)).await?;
        job.import_update(&PackImportUpdate::ProcessingFiles {
            completed: total,
            total,
        });
    }
    if let Some(pending) = pending {
        job.checkpoint().await?;
        let target = game_dir.to_owned();
        let merge_token = token.clone();
        let paths = plan
            .files
            .iter()
            .map(|f| (f.path.clone(), f.size))
            .collect();
        tokio::task::spawn_blocking(move || {
            overlap::publish(pending, &target, paths, &merge_token)
        })
        .await
        .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))??;
    }
    let archive_count = populate_components(
        service,
        job,
        &download,
        game_dir,
        archives,
        plan.loader.is_some(),
    )
    .await?;
    Ok(PopulateStats {
        prism_identities,
        files: plan.files.len() + archive_count,
        overrides: overrides_count,
        extracted,
        verified_files,
    })
}

async fn populate_components(
    service: &AppService,
    job: &crate::job::Job,
    download: &DownloadManager,
    game_dir: &Path,
    archives: Vec<ComponentArchive>,
    has_loader: bool,
) -> Result<usize, CommandError> {
    if archives.is_empty() {
        return Ok(0);
    }
    let count = archives.len();
    let cache = service.configured_file_cache(Some(job))?;
    let lock_timeout = service.config.cache_lock_timeout;
    let keep_parts = service.config.keep_resumable_parts;
    let token = job.cancel.child();
    job.import_update(&PackImportUpdate::DownloadingComponents {
        completed: 0,
        total: count,
    });
    let state_dir = game_dir.join(".ylmcl");
    tokio::fs::create_dir_all(&state_dir)
        .await
        .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))?;
    let scratch = tempfile::Builder::new()
        .prefix("pack-import-")
        .tempdir_in(&state_dir)
        .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))?;
    let directory = scratch.path();
    let staging = directory.join("extracted");
    let mut set = JoinSet::new();
    let mut pending = archives.into_iter().enumerate().peekable();
    let mut containers = std::collections::BTreeMap::new();
    let mut admitted = std::collections::BTreeMap::new();
    let mut reserved = 0u64;
    let max_zip = ylmcl_orchestrator::zip::MAX_UNPACKED_BYTES;
    const WINDOW_BYTES: u64 = 512 * 1024 * 1024;
    let mut remaining = max_zip;
    for next in 0..count {
        // Both finished and in-flight archives count against the window.
        // Old Solder manifests can omit sizes, so reserve the full cap then.
        while let Some((_, component)) = pending.peek() {
            let bytes = component.size.unwrap_or(max_zip).min(max_zip);
            if admitted.len() == 8 || (!admitted.is_empty() && reserved + bytes > WINDOW_BYTES) {
                break;
            }
            let (index, component) = pending.next().expect("peeked component");
            admitted.insert(index, bytes);
            reserved += bytes;
            let download = download.clone();
            let destination = directory.join(format!("{index}.zip"));
            let token = token.clone();
            let cache = cache.clone();
            set.spawn(async move {
                let spec = DownloadSpec::with_checksum(
                    [component.url],
                    component.checksum,
                    component.size,
                );
                let options = DownloadOptions {
                    cancel: Some(token),
                    max_bytes: Some(bytes),
                    ..Default::default()
                };
                let fetched = if let Some(cache) = cache {
                    download
                        .copy_cached(
                            &cache,
                            &spec,
                            &destination,
                            options,
                            lock_timeout,
                            keep_parts,
                        )
                        .await
                } else {
                    download
                        .download(&spec, &destination, options)
                        .await
                        .map(|_| ())
                };
                fetched.map_err(|error| {
                    CommandError::new(
                        ErrorCode::InstallFailed,
                        format!("组件 ZIP 下载失败：{error}"),
                    )
                })?;
                Ok::<_, CommandError>((index, destination))
            });
        }
        while !containers.contains_key(&next) {
            collect_component(&mut set, &mut containers, &token).await?;
        }
        job.import_update(&PackImportUpdate::DownloadingComponents {
            completed: next + 1,
            total: count,
        });
        if next + 1 == count {
            job.import_update(&PackImportUpdate::ExtractingComponents);
        }
        let path = containers.remove(&next).expect("next archive downloaded");
        let staging = staging.clone();
        let game_dir = game_dir.to_path_buf();
        let extract_token = token.clone();
        let result = tokio::task::spawn_blocking(move || {
            extract_component(
                &path,
                &staging,
                &game_dir,
                has_loader,
                &extract_token,
                &mut remaining,
            )?;
            std::fs::remove_file(path)
                .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))?;
            Ok(remaining)
        })
        .await
        .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))
        .and_then(|result| result);
        match result {
            Ok(budget) => remaining = budget,
            Err(error) => {
                token.cancel();
                while set.join_next().await.is_some() {}
                return Err(error);
            }
        }
        reserved -= admitted.remove(&next).expect("next archive had a budget");
    }
    if count > 0 {
        job.finish_stage("extracting_components");
    }
    Ok(count)
}

fn extract_component(
    path: &Path,
    staging: &Path,
    game_dir: &Path,
    has_loader: bool,
    token: &CancelToken,
    remaining: &mut u64,
) -> Result<(), CommandError> {
    let mut archive = PackArchive::open(path).map_err(CommandError::invalid_argument)?;
    for name in archive.names() {
        let lower = name.to_ascii_lowercase();
        if lower.split('/').next() == Some(".ylmcl") {
            return Err(CommandError::invalid_argument(
                "组件 ZIP 不能覆盖启动器管理目录。",
            ));
        }
        if !has_loader
            && (matches!(lower.as_str(), "bin/modpack.jar" | "bin/version.json")
                || (lower.starts_with("mods/") && lower.ends_with(".jar")))
        {
            return Err(CommandError::invalid_argument(
                "组件包含 Mod 或自定义启动入口，但清单没有声明受支持的加载器，无法按原版安装。",
            ));
        }
    }
    archive
        .extract_controlled(Path::new(""), staging, &[], &[], remaining, &|| {
            blocking_checkpoint(token).map_err(|error| error.message)
        })
        .map_err(|error| {
            if token.is_cancelled() {
                cancellation_error("while extracting components")
            } else {
                CommandError::invalid_argument(error)
            }
        })?;
    if staging.is_dir() {
        merge_directory(staging, game_dir, token)?;
        std::fs::remove_dir_all(staging)
            .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))?;
    }
    Ok(())
}

async fn collect_component(
    set: &mut JoinSet<Result<(usize, PathBuf), CommandError>>,
    containers: &mut std::collections::BTreeMap<usize, PathBuf>,
    token: &CancelToken,
) -> Result<(), CommandError> {
    let result = set
        .join_next()
        .await
        .expect("component is in flight")
        .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))
        .and_then(|result| result);
    let (index, path) = match result {
        Ok(value) => value,
        Err(error) => {
            token.cancel();
            while set.join_next().await.is_some() {}
            return Err(error);
        }
    };
    containers.insert(index, path);
    Ok(())
}

fn blocking_checkpoint(token: &CancelToken) -> Result<(), CommandError> {
    if token.ready_blocking() {
        Ok(())
    } else {
        Err(cancellation_error("while extracting pack"))
    }
}

// Only adopt a whole subtree from private extraction into a vacant slot.
// Count actual directory entries (ZIP aliases can collapse on Windows).
#[cfg(windows)]
fn staged_file_count(root: &Path, token: &CancelToken) -> Result<usize, CommandError> {
    use std::os::windows::fs::MetadataExt;
    let io = |e: std::io::Error| CommandError::new(ErrorCode::InstallFailed, e.to_string());
    let mut dirs = vec![root.to_owned()];
    let mut count = 0;
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).map_err(io)? {
            blocking_checkpoint(token)?;
            let entry = entry.map_err(io)?;
            let meta = entry.metadata().map_err(io)?;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(CommandError::invalid_argument(
                    "整合包暂存目录不能包含链接。",
                ));
            }
            if meta.is_dir() {
                dirs.push(entry.path());
            } else if meta.is_file() {
                count += 1;
            }
        }
    }
    Ok(count)
}

fn merge_directory(
    source: &Path,
    destination: &Path,
    token: &CancelToken,
) -> Result<(usize, bool), CommandError> {
    let mut files = 0usize;
    let mut copied = false;
    let entries = std::fs::read_dir(source).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot read overrides {}: {error}", source.display()),
        )
    })?;
    for entry in entries {
        blocking_checkpoint(token)?;
        let entry = entry.map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot read an overrides entry: {error}"),
            )
        })?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        let metadata = entry.metadata().map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot stat {}: {error}", from.display()),
            )
        })?;
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&metadata) & 0x400 != 0 {
            return Err(CommandError::invalid_argument(
                "整合包暂存目录不能包含链接。",
            ));
        }
        if metadata.is_dir() {
            #[cfg(windows)]
            if matches!(std::fs::symlink_metadata(&to), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
            {
                let count = staged_file_count(&from, token)?;
                blocking_checkpoint(token)?;
                if ylmcl_storage::atomic::rename_noclobber_blocking(&from, &to).is_ok() {
                    files += count;
                    continue;
                }
            }
            if !to.is_dir() {
                std::fs::create_dir_all(&to).map_err(|error| {
                    CommandError::new(
                        ErrorCode::InstallFailed,
                        format!("cannot create {}: {error}", to.display()),
                    )
                })?;
            }
            let (sub, sub_copied) = merge_directory(&from, &to, token)?;
            files += sub;
            copied |= sub_copied;
        } else if metadata.is_file() {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(|error| {
                    CommandError::new(
                        ErrorCode::InstallFailed,
                        format!("cannot create {}: {error}", parent.display()),
                    )
                })?;
            }
            match std::fs::rename(&from, &to) {
                Ok(()) => files += 1,
                Err(_) => {
                    copied = true;
                    ylmcl_storage::atomic::copy_atomic_blocking(&from, &to).map_err(|error| {
                        CommandError::new(
                            ErrorCode::InstallFailed,
                            format!("cannot copy overrides {}: {error}", from.display()),
                        )
                    })?;
                    files += 1;
                }
            }
        }
    }
    Ok((files, copied))
}

fn checked_overrides_prefix(prefix: &str) -> Result<OverridesDir, CommandError> {
    let path = Path::new(prefix);
    let mut safe = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => safe.push(part),
            Component::CurDir => {}
            _ => {
                return Err(CommandError::new(
                    ErrorCode::InvalidArgument,
                    format!("modpack overrides prefix {prefix:?} is not a safe path"),
                ));
            }
        }
    }
    if safe.as_os_str().is_empty() {
        return Err(CommandError::new(
            ErrorCode::InvalidArgument,
            "modpack overrides prefix is empty",
        ));
    }
    Ok(OverridesDir {
        dir: safe.to_string_lossy().into_owned(),
        ..Default::default()
    })
}

async fn open_pack(path: &Path) -> Result<PackArchive, CommandError> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        PackArchive::open_for_import(&path).map_err(|error| {
            use ylmcl_contract::CommandProblem;
            use ylmcl_orchestrator::zip::PackReadError;
            let kind = match error {
                PackReadError::Source(_) => CommandProblem::Archive,
                PackReadError::Archive(_) => CommandProblem::InvalidArchive,
            };
            CommandError::invalid_argument(format!("无法打开整合包 {}：{error}", path.display()))
                .with_problem(kind)
        })
    })
    .await
    .map_err(|error| CommandError::invalid_argument(format!("无法打开整合包：{error}")))?
}
fn modpack_error(error: ModpackError) -> CommandError {
    CommandError::new(
        ErrorCode::InvalidArgument,
        format!("无法导入整合包：{error}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppConfig;
    use ylmcl_contract::ConcurrencyLimit;
    use ylmcl_download::DownloadConfig;

    fn data_dir() -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/modpack");
        std::fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(base).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn staging_adopts_vacant_subtrees_but_merges_existing_directories() {
        use std::fs;
        let temp = data_dir();
        let from = temp.path().join("staging");
        let to = temp.path().join("candidate");
        for path in [
            from.join("config/nested"),
            from.join("mods"),
            to.join("mods"),
        ] {
            fs::create_dir_all(path).unwrap();
        }
        fs::write(from.join("config/nested/one.cfg"), b"release").unwrap();
        fs::write(from.join("mods/replaced.jar"), b"after").unwrap();
        fs::write(to.join("mods/replaced.jar"), b"before").unwrap();
        fs::write(to.join("mods/unrelated.jar"), b"keep").unwrap();
        let identity = ylmcl_storage::directory_identity(&from.join("config"))
            .unwrap()
            .unwrap();
        let old = ylmcl_storage::directory_identity(&to.join("mods"))
            .unwrap()
            .unwrap();
        let cancelled = CancelToken::default();
        cancelled.cancel();
        assert!(merge_directory(&from, &to, &cancelled).is_err());
        assert!(!to.join("config").exists());
        assert_eq!(
            merge_directory(&from, &to, &CancelToken::default()).unwrap(),
            (2, false)
        );
        assert_eq!(
            ylmcl_storage::directory_identity(&to.join("config")).unwrap(),
            Some(identity)
        );
        assert_eq!(
            ylmcl_storage::directory_identity(&to.join("mods")).unwrap(),
            Some(old)
        );
        assert_eq!(
            fs::read(to.join("config/nested/one.cfg")).unwrap(),
            b"release"
        );
        assert_eq!(fs::read(to.join("mods/replaced.jar")).unwrap(), b"after");
        assert_eq!(fs::read(to.join("mods/unrelated.jar")).unwrap(), b"keep");
    }

    #[test]
    fn an_import_uses_the_persisted_file_source_and_fixed_concurrency() {
        let data = data_dir();
        std::fs::write(
            data.path().join("launcher.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 1,
                "settings": {
                    "sources": {"file_downloads": "mirror_first", "version_list": "official_first"},
                    "download": {
                        "concurrency": {"fixed": {"level": 32}},
                        "speed_limit": {"bytes_per_second": {"bytes_per_second": 2097152}}
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };
        let download = crate::install::file_download_config(&config).unwrap();
        assert_eq!(
            download.source_mode,
            ylmcl_download::DownloadSourceMode::Bmclapi
        );
        assert_eq!(download.concurrency, 32);
        assert_eq!(download.speed_limit, Some(2 * 1024 * 1024));
    }

    #[test]
    fn an_import_without_a_data_dir_keeps_the_legacy_default() {
        let config = AppConfig {
            default_source_mode: ylmcl_contract::SourceMode::Bmclapi,
            ..AppConfig::default()
        };
        let download = crate::install::file_download_config(&config).unwrap();
        assert_eq!(
            download.source_mode,
            ylmcl_download::DownloadSourceMode::Bmclapi
        );
        assert_eq!(download.concurrency, DownloadConfig::default().concurrency);
    }

    #[test]
    fn missing_launcher_uses_the_same_download_policy_before_and_after_selection() {
        let data = data_dir();
        let config = AppConfig {
            data_dir: Some(data.path().to_owned()),
            ..AppConfig::default()
        };
        let before = crate::install::file_download_config(&config).unwrap();
        instances::create(
            data.path(),
            ylmcl_contract::CreateInstanceRequest::new("Demo", "1.20.1"),
        )
        .unwrap();
        let after = crate::install::file_download_config(&config).unwrap();
        assert_eq!(before.source_mode, after.source_mode);
        assert_eq!(before.concurrency, after.concurrency);
    }

    #[test]
    fn an_import_with_explicit_default_settings_overrides_config_source() {
        let data = data_dir();
        instances::set_launcher_settings(
            data.path(),
            ylmcl_contract::SetLauncherSettingsRequest {
                settings: Default::default(),
            },
            None,
        )
        .unwrap();
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            default_source_mode: ylmcl_contract::SourceMode::Official,
            default_concurrency: ConcurrencyLimit::Fixed { level: 4 },
            ..AppConfig::default()
        };
        let download = crate::install::file_download_config(&config).unwrap();
        assert_eq!(
            download.source_mode,
            ylmcl_download::DownloadSourceMode::Auto
        );
        assert_eq!(download.concurrency, DownloadConfig::default().concurrency);
    }

    /// A stored (uncompressed) zip with the given entries.
    pub(super) fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut local = Vec::new();
        let mut central = Vec::new();
        for (name, content) in entries {
            let offset = local.len() as u32;
            let crc = crc32fast::hash(content).to_le_bytes();
            local.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
            local.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            local.extend_from_slice(&crc);
            local.extend_from_slice(&(content.len() as u32).to_le_bytes());
            local.extend_from_slice(&(content.len() as u32).to_le_bytes());
            local.extend_from_slice(&(name.len() as u16).to_le_bytes());
            local.extend_from_slice(&[0, 0]);
            local.extend_from_slice(name.as_bytes());
            local.extend_from_slice(content);

            central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
            central.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&crc);
            central.extend_from_slice(&(content.len() as u32).to_le_bytes());
            central.extend_from_slice(&(content.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let directory_offset = local.len() as u32;
        let directory_size = central.len() as u32;
        let mut bytes = local;
        bytes.extend_from_slice(&central);
        bytes.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
        bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&directory_size.to_le_bytes());
        bytes.extend_from_slice(&directory_offset.to_le_bytes());
        bytes.extend_from_slice(&[0, 0]);
        bytes
    }

    fn pack(index: &str, overrides: bool) -> Vec<u8> {
        let mut entries: Vec<(&str, &[u8])> = vec![(MODRINTH_INDEX_ENTRY, index.as_bytes())];
        if overrides {
            entries.push(("overrides/config/example.txt", b"user data"));
        }
        zip(&entries)
    }

    #[test]
    fn pack_names_keep_the_original_entry_index_after_normalization() {
        let data = tempfile::tempdir().unwrap();
        let path = data.path().join("pack.zip");
        std::fs::write(
            &path,
            zip(&[
                ("z.xml", b"last"),
                (r"overrides\config.txt", b"config"),
                ("a.txt", b"first"),
            ]),
        )
        .unwrap();
        let mut pack = PackArchive::open(&path).unwrap();
        assert_eq!(pack.read("overrides/config.txt", 64).unwrap(), b"config");
        assert_eq!(pack.read("a.txt", 64).unwrap(), b"first");
        drop(pack);
        std::fs::write(&path, zip(&[(r"a\b", b"first"), ("a/b", b"second")])).unwrap();
        assert!(PackArchive::open(&path).is_err());
    }

    #[tokio::test]
    async fn a_complete_client_zip_preserves_its_inherited_profile_and_game_files() {
        let data = data_dir();
        let path = data.path().join("complete-client.zip");
        std::fs::write(&path, zip(&[
            ("Client/.minecraft/versions/base/base.json", br#"{"id":"base","mainClass":"example.Main","minecraftArguments":"--username ${auth_player_name}"}"#),
            ("Client/.minecraft/versions/base/base.jar", b"client"),
            ("Client/.minecraft/versions/custom/custom.json", br#"{"id":"custom","inheritsFrom":"base","mainClass":"example.Custom"}"#),
            ("Client/.minecraft/mods/example.jar", b"mod"),
            ("Client/.minecraft/options.txt", b"lang:en_us"),
            ("Client/launcher.exe", b"outside game root"),
        ])).unwrap();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        let result = service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path,
                name: None,
                java: None,
            })
            .await
            .unwrap();
        assert_eq!(result.instance.name, "custom");
        assert_eq!(
            result.instance.source.adapter.as_deref(),
            Some(CLIENT_PACK_ADAPTER)
        );
        assert_eq!(
            std::fs::read(result.instance.game_dir.join("mods/example.jar")).unwrap(),
            b"mod"
        );
        assert!(!result.instance.game_dir.join("launcher.exe").exists());
        let launch = ylmcl_core::resolve_legacy_launch_plan(
            &ylmcl_core::LaunchPaths::new(&result.instance.game_dir, &result.instance.game_dir),
            "custom",
            &Default::default(),
        )
        .unwrap();
        assert_eq!(launch.jar_id, "base");
        assert_eq!(launch.main_class, "example.Custom");
    }

    #[tokio::test]
    async fn a_complete_client_install_preserves_isolated_mods_and_inherited_jar() {
        let data = data_dir();
        let path = data.path().join("isolated-client.zip");
        let client = b"fixture client jar";
        let base = serde_json::json!({
            "id":"base","clientVersion":"1.20.1","mainClass":"example.Main",
            "minecraftArguments":"--username ${auth_player_name}",
            "downloads":{"client":{"url":"https://example.invalid/client.jar",
                "sha1":ylmcl_storage::sha1_hex(client),"size":client.len()}}
        })
        .to_string();
        std::fs::write(
            &path,
            zip(&[
                ("versions/base/base.json", base.as_bytes()),
                ("versions/base/base.jar", client),
                (
                    "versions/Pack/Pack.json",
                    br#"{"id":"Pack","inheritsFrom":"base","mainClass":"example.Custom"}"#,
                ),
                ("versions/Pack/mods/example.jar", b"mod"),
                ("versions/Pack/options.txt", b"lang:zh_cn"),
            ]),
        )
        .unwrap();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            launch_test_hook: Some(crate::LaunchTestHook {
                program: std::env::current_exe().unwrap(),
                args: vec![
                    "--exact".into(),
                    "modpack::tests::client_launch_child".into(),
                ],
            }),
            ..Default::default()
        })
        .unwrap();
        let result = service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path,
                name: None,
                java: None,
            })
            .await
            .unwrap();
        let request = ylmcl_contract::StartInstallRequest::for_instance(&result.instance.id);
        let job = service.start_install(request).unwrap();
        let outcome = service.wait(&job.job_id).await.unwrap();
        assert!(
            matches!(outcome, crate::JobOutcome::Succeeded { .. }),
            "{outcome:?}"
        );
        let registry = instances::find(data.path(), &result.instance.id).unwrap();
        let installed = registry.find(&result.instance.id).unwrap();
        assert!(installed.is_installed());
        assert_eq!(installed.runtime_version().unwrap(), "Pack");
        assert_eq!(installed.game_version().unwrap(), "1.20.1");
        let error = service
            .set_instance_loader(ylmcl_contract::SetInstanceLoaderRequest {
                instance_id: result.instance.id.clone(),
                loader: None,
            })
            .unwrap_err();
        assert!(error.message.contains("现有版本文件"));
        let writable = installed.writable_game_dir("Pack", None);
        assert_eq!(writable, result.instance.game_dir.join("versions/Pack"));
        assert_eq!(
            std::fs::read(writable.join("mods/example.jar")).unwrap(),
            b"mod"
        );
        let launch = ylmcl_core::resolve_legacy_launch_plan(
            &ylmcl_core::LaunchPaths::new(&result.instance.game_dir, &result.instance.game_dir)
                .with_local_writable_dir(&writable),
            "Pack",
            &Default::default(),
        )
        .unwrap();
        assert_eq!(launch.jar_id, "base");
        assert_eq!(launch.main_class, "example.Custom");
        let mut request = ylmcl_contract::LaunchRequest::new("", "");
        request.instance_id = Some(result.instance.id);
        request.wait = true;
        request.timeout_ms = Some(10_000);
        let report = service.launch(request).await.unwrap();
        assert_eq!(report.game_dir, writable);
        assert_eq!(report.exit_code, Some(0));
    }

    #[test]
    fn client_launch_child() {}

    #[tokio::test]
    async fn solder_zip_components_merge_in_declared_order_and_require_a_loader_for_mods() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use ylmcl_storage::{hash_bytes, HashAlgorithm};
        for declared_loader in [true, false] {
            let first = zip(&[
                ("config/order.txt", b"first"),
                ("bin/modpack.jar", b"source bootstrap"),
            ]);
            let second = zip(&[
                ("config/order.txt", b"second"),
                ("mods/example.jar", b"mod payload"),
            ]);
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let manifest = serde_json::json!({"minecraft":"1.12.2","forge":null,"memory":3072,"mods":[
                {"name":if declared_loader{"forge"}else{"bootstrap"},"version":"14.23.5.2860","url":format!("{base}/one.zip"),"md5":hash_bytes(&first,HashAlgorithm::Md5),"filesize":first.len()},
                {"name":"content","version":"1","url":format!("{base}/two.zip"),"md5":hash_bytes(&second,HashAlgorithm::Md5),"filesize":second.len()}]});
            let server = tokio::spawn(async move {
                for _ in 0..2 {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let mut request = [0; 4096];
                    let read = socket.read(&mut request).await.unwrap();
                    let payload =
                        if String::from_utf8_lossy(&request[..read]).starts_with("GET /one.zip ") {
                            &first
                        } else {
                            &second
                        };
                    socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",payload.len()).as_bytes()).await.unwrap();
                    socket.write_all(payload).await.unwrap();
                }
            });
            let data = data_dir();
            let path = data.path().join("solder.json");
            std::fs::write(&path, manifest.to_string()).unwrap();
            let service = AppService::new(AppConfig {
                data_dir: Some(data.path().to_path_buf()),
                ..Default::default()
            })
            .unwrap();
            let imported = service
                .import_modpack(ImportModpackRequest {
                    update_from: None,
                    keep_repair_materials: None,
                    path,
                    name: None,
                    java: None,
                })
                .await;
            if declared_loader {
                let imported = imported.unwrap();
                assert_eq!(imported.loader.unwrap().version, "14.23.5.2860");
                assert_eq!(
                    std::fs::read(imported.instance.game_dir.join("config/order.txt")).unwrap(),
                    b"second"
                );
                assert_eq!(
                    std::fs::read(imported.instance.game_dir.join("mods/example.jar")).unwrap(),
                    b"mod payload"
                );
                assert!(!imported
                    .instance
                    .game_dir
                    .join(".ylmcl/pack-import")
                    .exists());
            } else {
                let error = imported.unwrap_err();
                assert!(error.message.contains("没有声明受支持的加载器"), "{error}");
                assert!(instances::list(data.path()).unwrap().instances.is_empty());
            }
            server.await.unwrap();
        }
    }

    #[tokio::test]
    async fn public_references_round_trip_without_embedding_the_downloaded_jar() {
        let data = data_dir();
        let jar=zip(&[("fabric.mod.json",br#"{"schemaVersion":1,"id":"fixture","name":"Fixture","version":"1","environment":"client"}"#)]);
        let digest = ylmcl_storage::sha1_hex(&jar);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let local = format!("http://{}/fixture.jar", listener.local_addr().unwrap());
        let served = jar.clone();
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut s, _) = listener.accept().await.unwrap();
            let mut b = [0; 4096];
            assert!(
                s.read(&mut b).await.unwrap() > 0,
                "client sent no HTTP request"
            );
            s.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    served.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
            s.write_all(&served).await.unwrap();
        });
        let public = "https://cdn.modrinth.com/data/example/versions/fixture/fixture.jar";
        let index = serde_json::json!({"formatVersion":1,"game":"minecraft","versionId":"fixture","name":"local","dependencies":{"minecraft":"1.20.1","fabric-loader":"0.16.9"},
             "files":[{"path":"mods/fixture.jar","fileSize":jar.len(),"hashes":{"sha1":digest},"downloads":[local,public]}]});
        let pack = data.path().join("input.mrpack");
        std::fs::write(
            &pack,
            zip(&[(MODRINTH_INDEX_ENTRY, index.to_string().as_bytes())]),
        )
        .unwrap();
        let app = AppService::new(AppConfig {
            data_dir: Some(data.path().into()),
            ..Default::default()
        })
        .unwrap();
        let result = app
            .import_modpack(ImportModpackRequest {
                path: pack,
                name: None,
                java: None,
                keep_repair_materials: Some(false),
                update_from: None,
            })
            .await
            .unwrap();
        server.await.unwrap();
        let id = &result.instance.id;
        let preview = app.environment_recipe(id).await.unwrap();
        assert!(preview.manual.is_empty());
        let subset = data.path().join("selected.mrpack");
        app.export_recipe_selection(
            id,
            &preview.token,
            &subset,
            &std::collections::BTreeSet::from([0]),
        )
        .await
        .unwrap();
        let reimport = app
            .import_modpack(ImportModpackRequest {
                path: subset,
                name: None,
                java: None,
                keep_repair_materials: Some(false),
                update_from: None,
            })
            .await
            .unwrap();
        assert!(!reimport.instance.game_dir.join("mods/fixture.jar").exists());
        let out = data.path().join("public.mrpack");
        app.export_environment_recipe(id, &preview.token, &out)
            .await
            .unwrap();
        let mut z = ::zip::ZipArchive::new(std::fs::File::open(out).unwrap()).unwrap();
        assert_eq!(z.len(), 1);
        let actual: Value =
            serde_json::from_reader(z.by_name(MODRINTH_INDEX_ENTRY).unwrap()).unwrap();
        let parsed = ylmcl_core::parse_index(&actual).unwrap();
        assert_eq!(parsed.files[0].hash, digest);
        assert_eq!(parsed.files[0].downloads, [public]);
        assert_eq!(
            actual["files"][0]["hashes"]["sha512"]
                .as_str()
                .unwrap()
                .len(),
            128
        );
        assert!(ylmcl_core::modrinth::parse_server_index(&actual)
            .unwrap()
            .files
            .is_empty());
        std::fs::write(
            result.instance.game_dir.join("mods/fixture.jar"),
            b"new local contents",
        )
        .unwrap();
        assert!(app
            .export_environment_recipe(id, &preview.token, &data.path().join("stale.mrpack"))
            .await
            .is_err());
    }

    #[tokio::test]
    async fn an_interrupted_mod_choice_is_settled_by_evidence_not_replayed() {
        let data = data_dir();
        let app = AppService::new(AppConfig {
            data_dir: Some(data.path().into()),
            ..Default::default()
        })
        .unwrap();
        let path = data.path().join("initial.zip");
        std::fs::write(&path, zip(&[
            (MODRINTH_INDEX_ENTRY,b"{\"formatVersion\":1,\"game\":\"minecraft\",\"versionId\":\"1\",\"dependencies\":{\"minecraft\":\"1.20.1\"},\"files\":[]}"),
            ("overrides/mods/sample.jar",b"known bytes"),
        ])).unwrap();
        let r = app
            .import_modpack(ImportModpackRequest {
                path,
                name: None,
                java: None,
                update_from: None,
                keep_repair_materials: Some(true),
            })
            .await
            .unwrap()
            .instance;
        // Simulate the two filesystem states around process interruption.
        std::mem::forget(
            pack_intent::prepare(
                data.path(),
                &r.id,
                &r.game_dir,
                "mods/sample.jar",
                pack_intent::Choice::Removed,
            )
            .unwrap()
            .unwrap(),
        );
        assert!(app
            .pack_repair_preview(&r.id)
            .await
            .unwrap()
            .unwrap()
            .changed
            .is_empty());
        assert!(r.game_dir.join("mods/sample.jar").exists());
        std::fs::remove_file(r.game_dir.join("mods/sample.jar")).unwrap();
        let settled = app.pack_repair_preview(&r.id).await.unwrap().unwrap();
        assert!(settled.changed.iter().any(|p| p == "mods/sample.jar"));
        assert!(settled.missing.is_empty());
        // Different bytes are neither the verified before nor the after.
        std::fs::write(
            r.game_dir.join("mods/sample.jar"),
            b"unexpected local bytes",
        )
        .unwrap();
        assert!(app.pack_repair_preview(&r.id).await.is_err());
        assert_eq!(
            std::fs::read(r.game_dir.join("mods/sample.jar")).unwrap(),
            b"unexpected local bytes"
        );
    }

    #[tokio::test]
    async fn explicit_choices_survive_absent_releases_repairs_and_multiple_updates() {
        use ylmcl_contract::{
            ListLocalModsRequest, RemoveLocalModRequest, SetLocalModEnabledRequest,
        };
        let data = data_dir();
        let app = AppService::new(AppConfig {
            data_dir: Some(data.path().into()),
            ..Default::default()
        })
        .unwrap();
        let files = [
            ("overrides/mods/remove.jar", b"remove me".as_slice()),
            ("overrides/mods/disable.jar", b"disable me".as_slice()),
            ("overrides/mods/keep.jar", b"keep me".as_slice()),
        ];
        let package = |number: u32, members: &[(&str, &[u8])]| {
            let path = data.path().join(format!("release-{number}.zip"));
            let index = serde_json::json!({"formatVersion":1,"game":"minecraft","versionId":number.to_string(),
                "name":"Test","dependencies":{"minecraft":"1.20.1"},"files":[]}).to_string();
            let mut entries = vec![(MODRINTH_INDEX_ENTRY, index.as_bytes())];
            entries.extend_from_slice(members);
            std::fs::write(&path, zip(&entries)).unwrap();
            path
        };
        let request = |path, update_from| ImportModpackRequest {
            path,
            name: None,
            java: None,
            keep_repair_materials: Some(true),
            update_from,
        };
        let first_path = package(1, &files);
        let first = app
            .import_modpack(request(first_path, None))
            .await
            .unwrap()
            .instance;
        let owner = instances::load(data.path(), &first.id).unwrap();
        assert!(instances::pack_candidate::visible(&owner).unwrap());
        let document: Value =
            serde_json::from_slice(&std::fs::read(owner.instance_file()).unwrap()).unwrap();
        assert_eq!(document["pack_candidate"]["phase"], "prepared");
        assert_eq!(document["pack_candidate"]["receipt"]["overrides"], 3);
        let rows = app
            .list_local_mods(ListLocalModsRequest {
                instance_id: first.id.clone(),
            })
            .unwrap()
            .rows;
        let row = |name: &str| {
            rows.iter()
                .find(|row| row.file_name == name)
                .unwrap()
                .row_id
                .clone()
        };
        app.remove_local_mod(RemoveLocalModRequest {
            instance_id: first.id.clone(),
            row_id: row("remove.jar"),
            confirmation: app
                .local_mod_remove_preview(&first.id, &row("remove.jar"))
                .unwrap()
                .confirmation,
        })
        .unwrap();
        app.set_local_mod_enabled(SetLocalModEnabledRequest {
            instance_id: first.id.clone(),
            row_id: row("disable.jar"),
            enabled: false,
        })
        .unwrap();
        app.set_local_mod_enabled(SetLocalModEnabledRequest {
            instance_id: first.id.clone(),
            row_id: row("keep.jar"),
            enabled: true,
        })
        .unwrap();
        let review = app.pack_repair_preview(&first.id).await.unwrap().unwrap();
        assert!(review.missing.is_empty());
        assert!(review.changed.iter().any(|p| p == "mods/remove.jar"));

        let mut prev = first;
        for (n, members) in [(2, &[][..]), (3, &files[..]), (4, &files[..])] {
            let path = package(n, members);
            let preview = app
                .pack_update_preview(&prev.id, path.clone())
                .await
                .unwrap();
            let mut binding = preview.binding;
            binding.merge_token = Some(
                preview
                    .merge_token
                    .unwrap_or_else(|| panic!("{:?}", preview.merge_note)),
            );
            let next = app
                .import_modpack(request(path, Some(binding)))
                .await
                .unwrap()
                .instance;
            assert_ne!(next.game_dir, prev.game_dir);
            assert!(!next.game_dir.join("mods/remove.jar").exists());
            assert!(!next.game_dir.join("mods/disable.jar").exists());
            assert_eq!(
                std::fs::read(next.game_dir.join("mods/keep.jar")).unwrap(),
                b"keep me"
            );
            if n >= 3 {
                assert_eq!(
                    std::fs::read(next.game_dir.join("mods/disable.jar.disabled")).unwrap(),
                    b"disable me"
                );
            }
            let repair = app.pack_repair_preview(&next.id).await.unwrap().unwrap();
            assert!(repair.missing.is_empty());
            prev = next;
        }
        let local = data.path().join("remove.jar");
        std::fs::write(&local, b"remove me").unwrap();
        app.install_local_mod(ylmcl_contract::InstallLocalModRequest {
            instance_id: prev.id.clone(),
            path: local,
            overwrite: false,
        })
        .unwrap();
        std::fs::remove_file(prev.game_dir.join("mods/remove.jar")).unwrap();
        let repair = app.pack_repair_preview(&prev.id).await.unwrap().unwrap();
        assert!(repair.missing.iter().any(|p| p == "mods/remove.jar"));
    }

    #[tokio::test]
    async fn content_upgrade_carries_only_reviewed_edits_into_a_new_instance() {
        use ylmcl_core::environment::FileAction;
        let data = data_dir();
        let app = AppService::new(AppConfig {
            data_dir: Some(data.path().into()),
            ..Default::default()
        })
        .unwrap();
        let index=serde_json::json!({"formatVersion":1,"game":"minecraft","versionId":"1","name":"Test","dependencies":{"minecraft":"1.20.1","fabric-loader":"0.16.9"},"files":[]}).to_string();
        let old = data.path().join("old.mrpack");
        let new = data.path().join("new.mrpack");
        let package = |core: &'static [u8], conf: &'static [u8]| {
            zip(&[
                (MODRINTH_INDEX_ENTRY, index.as_bytes()),
                ("overrides/mods/core.jar", core),
                ("overrides/kubejs/server_scripts/test.js", core),
                ("overrides/scripts/test.zs", conf),
                ("overrides/config/settings.txt", conf),
            ])
        };
        std::fs::write(&old, package(b"old jar", b"base")).unwrap();
        std::fs::write(&new, package(b"new jar", b"base")).unwrap();
        let req = |path: &Path, binding| ImportModpackRequest {
            path: path.into(),
            name: None,
            java: None,
            keep_repair_materials: Some(false),
            update_from: binding,
        };
        let previous = app.import_modpack(req(&old, None)).await.unwrap().instance;
        let root = &previous.game_dir;
        std::fs::write(root.join("config/settings.txt"), b"local").unwrap();
        let catalog = app
            .export_catalog(&previous.id, &Default::default())
            .unwrap();
        let script = catalog
            .items
            .iter()
            .find(|i| i.path == "kubejs/server_scripts/test.js")
            .unwrap();
        assert_eq!(script.origin, crate::export_selection::Origin::Publisher);
        let plan =
            crate::export_selection::Plan::new(&catalog, crate::export_selection::Preset::Share);
        assert!(!plan.files.contains(&script.path));
        std::fs::write(root.join("kubejs/server_scripts/test.js"), b"local").unwrap();
        std::fs::write(root.join("scripts/test.zs"), b"local").unwrap();
        // Emulate a pre-5D receipt in this fixture. No guesses based on the current bytes.
        let owner = instances::load(data.path(), &previous.id).unwrap();
        let receipt = owner.dir.join("pack-materials/index.json");
        let original = std::fs::read(&receipt).unwrap();
        let mut legacy: Value = serde_json::from_slice(&original).unwrap();
        legacy.as_object_mut().unwrap().remove("review_roots_v1");
        legacy["members"]
            .as_object_mut()
            .unwrap()
            .remove("scripts/test.zs");
        std::fs::write(&receipt, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let legacy_review = app
            .pack_update_preview(&previous.id, new.clone())
            .await
            .unwrap();
        assert!(legacy_review
            .differences
            .iter()
            .any(|d| d.path == "scripts/test.zs" && d.action == FileAction::Unknown));
        std::fs::write(&receipt, original).unwrap();
        std::fs::write(root.join("mods/mine.jar"), b"mine").unwrap();
        std::fs::create_dir_all(root.join("saves/w")).unwrap();
        std::fs::write(root.join("saves/w/level.dat"), b"world").unwrap();
        let plan = app
            .pack_update_preview(&previous.id, new.clone())
            .await
            .unwrap();
        assert!(plan
            .differences
            .iter()
            .any(|d| d.path == "mods/core.jar" && d.action == FileAction::AuthorChanged));
        assert!(plan
            .differences
            .iter()
            .any(|d| d.path == "config/settings.txt" && d.action == FileAction::PlayerChanged));
        assert!(
            plan.differences
                .iter()
                .any(|d| d.path == "kubejs/server_scripts/test.js"
                    && d.action == FileAction::Conflict)
        );
        assert!(plan
            .differences
            .iter()
            .any(|d| d.path == "scripts/test.zs" && d.action == FileAction::PlayerChanged));
        let mut binding = plan.binding;
        binding.merge_token = Some(plan.merge_token.unwrap());
        std::fs::write(root.join("mods/mine.jar"), b"other bytes").unwrap();
        assert!(
            app.import_modpack(req(&new, Some(binding.clone())))
                .await
                .is_err(),
            "stale preview must not publish"
        );
        std::fs::write(root.join("mods/mine.jar"), b"mine").unwrap();
        let upgraded = app
            .import_modpack(req(&new, Some(binding)))
            .await
            .unwrap()
            .instance;
        assert_ne!(upgraded.id, previous.id);
        assert_eq!(
            std::fs::read(upgraded.game_dir.join("mods/core.jar")).unwrap(),
            b"new jar"
        );
        assert_eq!(
            std::fs::read(upgraded.game_dir.join("mods/mine.jar")).unwrap(),
            b"mine"
        );
        assert_eq!(
            std::fs::read(upgraded.game_dir.join("config/settings.txt")).unwrap(),
            b"local"
        );
        assert_eq!(
            std::fs::read(upgraded.game_dir.join("scripts/test.zs")).unwrap(),
            b"base"
        );
        assert_eq!(
            std::fs::read(upgraded.game_dir.join("kubejs/server_scripts/test.js")).unwrap(),
            b"new jar"
        );
        assert!(!upgraded.game_dir.join("saves/w/level.dat").exists());
        assert_eq!(
            std::fs::read(root.join("mods/core.jar")).unwrap(),
            b"old jar"
        );
        assert_eq!(
            std::fs::read(root.join("saves/w/level.dat")).unwrap(),
            b"world"
        );
        std::fs::write(&new, package(b"new jar", b"author edited too")).unwrap();
        let conflict = app.pack_update_preview(&previous.id, new).await.unwrap();
        assert!(conflict.merge_token.is_none());
        assert!(conflict
            .differences
            .iter()
            .any(|d| d.action == FileAction::Conflict && d.path == "config/settings.txt"));
    }

    #[tokio::test]
    async fn prism_carries_independent_resources_across_two_generations_without_claiming_compatibility(
    ) {
        use ylmcl_contract::{ListLocalModsRequest, SetLocalModEnabledRequest};
        use ylmcl_core::environment::FileAction;
        let data = data_dir();
        let app = AppService::new(AppConfig {
            data_dir: Some(data.path().into()),
            ..Default::default()
        })
        .unwrap();
        let pack = |edition: u32| {
            let jar_name = format!("custom-{edition}.jar");
            let jar = zip(&[("owner.txt", format!("upstream {edition}").as_bytes())]);
            let hash = ylmcl_storage::sha1_hex(&jar);
            let descriptor = format!("filename = \"{jar_name}\"\n[download]\nhash-format = \"sha1\"\nhash = \"{hash}\"\n[update.curseforge]\nproject-id = 401\nfile-id = {edition}\n");
            let jar_path = format!("Pack/.minecraft/mods/{jar_name}");
            let preset = format!("edition {edition}");
            let path = data.path().join(format!("edition-{edition}.zip"));
            std::fs::write(&path, zip(&[
                ("Pack/instance.cfg", b"name=Prism QA\n"),
                ("Pack/mmc-pack.json", br#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.7.10"}]}"#),
                (&jar_path, &jar),
                ("Pack/.minecraft/mods/.index/custom.pw.toml", descriptor.as_bytes()),
                ("Pack/.minecraft/config/recipes.cfg", preset.as_bytes()),
                ("Pack/.minecraft/config/lang/Dual.lang", b"release upper spelling"),
                ("Pack/.minecraft/config/lang/dual.lang", b"release lower spelling"),
                ("Pack/.minecraft/resourcepacks/conflict.zip", preset.as_bytes()),
            ])).unwrap();
            path
        };
        let request = |path, update_from| ImportModpackRequest {
            path,
            update_from,
            java: None,
            name: None,
            keep_repair_materials: Some(false),
        };
        let old = app
            .import_modpack(request(pack(1), None))
            .await
            .unwrap()
            .instance;
        let mods = app
            .list_local_mods(ListLocalModsRequest {
                instance_id: old.id.clone(),
            })
            .unwrap();
        let row = mods
            .rows
            .iter()
            .find(|r| r.file_name == "custom-1.jar")
            .unwrap();
        app.set_local_mod_enabled(SetLocalModEnabledRequest {
            instance_id: old.id.clone(),
            row_id: row.row_id.clone(),
            enabled: false,
        })
        .unwrap();
        // A protected cohort can have a useful carry operation with no
        // eligible file writes. Clean trial must still start without choices.
        let intent_only = pack(9);
        let quote = app
            .pack_update_preview(&old.id, intent_only.clone())
            .await
            .unwrap();
        assert!(quote
            .deferred
            .iter()
            .any(|change| change.path == "mods/custom-1.jar"));
        let clean = app
            .import_modpack(request(intent_only.clone(), Some(quote.binding.clone())))
            .await
            .unwrap()
            .instance;
        let mut carry = quote.binding;
        carry.merge_token = Some(
            quote
                .merge_token
                .expect("record the deferred choice without changing the pack"),
        );
        let carried = app
            .import_modpack(request(intent_only, Some(carry)))
            .await
            .unwrap()
            .instance;
        for (row, expected) in [(&clean, false), (&carried, true)] {
            assert!(row.game_dir.join("mods/custom-9.jar").is_file());
            assert!(!row.game_dir.join("mods/custom-9.jar.disabled").exists());
            let owner = instances::load(data.path(), &row.id).unwrap();
            let index: Value = serde_json::from_slice(
                &std::fs::read(owner.dir.join("pack-materials/index.json")).unwrap(),
            )
            .unwrap();
            let choice = &index["choices"]["mods/custom-1.jar"];
            assert_eq!(choice["deferred"].as_bool(), expected.then_some(true));
            if expected {
                assert_eq!(choice["action"], "disabled");
            }
        }
        std::fs::create_dir_all(old.game_dir.join("saves/world")).unwrap();
        std::fs::write(old.game_dir.join("saves/world/level.dat"), b"not migrated").unwrap();
        let mut prior = old.clone();
        for generation in [2, 3] {
            let path = pack(generation);
            std::fs::write(prior.game_dir.join("config/recipes.cfg"), b"my change").unwrap();
            std::fs::write(
                prior.game_dir.join("resourcepacks/conflict.zip"),
                b"local conflict",
            )
            .unwrap();
            let independent = prior.game_dir.join("resourcepacks/independent.zip");
            std::fs::write(&independent, b"my resource").unwrap();
            let review = app
                .pack_update_preview(&prior.id, path.clone())
                .await
                .unwrap();
            assert!(review
                .differences
                .iter()
                .any(|d| d.action == FileAction::Conflict));
            assert!(review
                .deferred
                .iter()
                .any(|d| d.path == "config/recipes.cfg"));
            assert!(review
                .deferred
                .iter()
                .any(|d| d.path == "resourcepacks/conflict.zip"));
            assert_eq!(
                &review.transitions[0].from,
                &format!("mods/custom-{}.jar", generation - 1)
            );
            assert_eq!(
                &review.transitions[0].to,
                &format!("mods/custom-{generation}.jar")
            );
            let mut binding = review.binding;
            if generation == 2 {
                let clean = app
                    .import_modpack(request(path.clone(), Some(binding.clone())))
                    .await
                    .unwrap()
                    .instance;
                assert!(!clean
                    .game_dir
                    .join("resourcepacks/independent.zip")
                    .exists());
            }
            binding.merge_token = review.merge_token;
            assert!(binding.merge_token.is_some());
            let result = app
                .import_modpack(request(path, Some(binding)))
                .await
                .unwrap()
                .instance;
            assert_eq!(
                std::fs::read(result.game_dir.join("resourcepacks/independent.zip")).unwrap(),
                b"my resource"
            );
            for protected in ["config/recipes.cfg", "resourcepacks/conflict.zip"] {
                assert_eq!(
                    std::fs::read_to_string(result.game_dir.join(protected)).unwrap(),
                    format!("edition {generation}")
                );
            }
            assert!(!result.game_dir.join("saves/world/level.dat").exists());
            assert!(result
                .game_dir
                .join(format!("mods/custom-{generation}.jar"))
                .exists());
            let published = instances::load(data.path(), &result.id).unwrap();
            let index: Value = serde_json::from_slice(
                &std::fs::read(published.dir.join("pack-materials/index.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(index["choices"]["mods/custom-1.jar"]["action"], "disabled");
            assert_eq!(index["choices"]["mods/custom-1.jar"]["deferred"], true);
            prior = result;
        }
        assert!(old.game_dir.join("mods/custom-1.jar.disabled").exists());
        assert_eq!(
            std::fs::read(old.game_dir.join("saves/world/level.dat")).unwrap(),
            b"not migrated"
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires two official GTNH client ZIPs and Windows tar"]
    async fn gtnh_release_reconciliation_and_migration_drill() {
        use ylmcl_core::environment::FileAction;
        let archive = |key| PathBuf::from(std::env::var_os(key).expect(key));
        let old = archive("YLMCL_GTNH_OLD");
        let next = archive("YLMCL_GTNH_NEW");
        let temp = tempfile::tempdir_in(archive("YLMCL_GTNH_LAB")).unwrap();
        let sender = temp.path().join("sender");
        let receiver = temp.path().join("receiver");
        std::fs::create_dir(&receiver).unwrap();
        let app = AppService::new(AppConfig {
            data_dir: Some(sender.clone()),
            ..Default::default()
        })
        .unwrap();
        let imported = app
            .import_modpack(ImportModpackRequest {
                path: old,
                name: None,
                java: None,
                keep_repair_materials: None,
                update_from: None,
            })
            .await
            .unwrap();
        let row = imported.instance;
        let first = app
            .pack_update_preview(&row.id, next.clone())
            .await
            .unwrap();
        assert!(first.compared_paths, "{:?}", first.merge_note);
        let path = first
            .differences
            .iter()
            .find(|d| d.path.starts_with("config/") && d.action == FileAction::AuthorChanged)
            .expect("real changed config common to the two versions")
            .path
            .clone();
        let settings = row.game_dir.join(&path);
        let mut edit = std::fs::read(&settings).unwrap();
        edit.extend_from_slice(b"\n# YLMCL QA local edit\n");
        std::fs::write(&settings, &edit).unwrap();
        let extra = "resourcepacks/ylmcl-isolated-lineage-check.zip";
        std::fs::create_dir_all(row.game_dir.join("resourcepacks")).unwrap();
        let resource = zip(&[(
            "pack.mcmeta",
            br#"{"pack":{"pack_format":1,"description":"YLMCL isolated fixture"}}"#,
        )]);
        std::fs::write(row.game_dir.join(extra), &resource).unwrap();
        let review = app
            .pack_update_preview(&row.id, next.clone())
            .await
            .unwrap();
        assert!(
            !review.transitions.is_empty(),
            "real GTNH has evidenced versioned Mod paths"
        );
        assert!(review.deferred.iter().any(|d| d.path == path));
        assert!(review
            .differences
            .iter()
            .any(|d| d.path == path && d.action == FileAction::Conflict));
        let mut binding = review.binding;
        binding.merge_token = Some(
            review
                .merge_token
                .expect("isolated resource can be carried"),
        );
        let upgraded = app
            .import_modpack(ImportModpackRequest {
                path: next,
                name: Some("GTNH reconciliation QA".into()),
                java: None,
                keep_repair_materials: Some(false),
                update_from: Some(binding),
            })
            .await
            .unwrap()
            .instance;
        assert_ne!(upgraded.game_dir, row.game_dir);
        assert_ne!(std::fs::read(upgraded.game_dir.join(&path)).unwrap(), edit);
        assert_eq!(
            std::fs::read(upgraded.game_dir.join(extra)).unwrap(),
            resource
        );
        println!(
            "gt_nh_verified_lineage_moves={} held_paths={}",
            review.transitions.len(),
            review.deferred.len()
        );
        assert_eq!(std::fs::read(&settings).unwrap(), edit);
        let target = receiver.join("personal.zip");
        let receipt = app.export_game_data(&row.id, &target).unwrap();
        let mut expected = std::collections::BTreeMap::new();
        fn digest_tree(
            root: &Path,
            relative: &Path,
            out: &mut std::collections::BTreeMap<PathBuf, String>,
        ) {
            for item in std::fs::read_dir(root.join(relative)).unwrap() {
                let item = item.unwrap();
                let child = relative.join(item.file_name());
                if item.file_type().unwrap().is_dir() {
                    digest_tree(root, &child, out);
                } else {
                    out.insert(
                        child,
                        ylmcl_storage::copy_hash::sha256_file(&item.path()).unwrap(),
                    );
                }
            }
        }
        for section in ["mods", "config"] {
            digest_tree(&row.game_dir, Path::new(section), &mut expected);
        }
        drop(app);
        std::fs::rename(&sender, temp.path().join("sender-offline")).unwrap();
        let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/tar.exe");
        assert!(std::process::Command::new(tar)
            .current_dir(&receiver)
            .arg("-xf")
            .arg(&target)
            .status()
            .unwrap()
            .success());
        let mut recovered = std::collections::BTreeMap::new();
        for section in ["mods", "config"] {
            digest_tree(&receiver, Path::new(section), &mut recovered);
        }
        assert_eq!(std::fs::read(receiver.join(&path)).unwrap(), edit);
        assert_eq!(expected, recovered);
        let mods = recovered.keys().filter(|p| p.starts_with("mods")).count();
        println!(
            "{}",
            serde_json::json!({
                "same_upstream_paths": review.same_path, "total_differences": review.differences.len(),
                "known_config_conflict": path, "migration_archive_bytes": receipt.bytes,
                "migration_archive_entries": receipt.entries, "matching_mod_files": mods,
                "matching_config_files": recovered.len()-mods, "unclassified_top_level": receipt.skipped,
                "minecraft_started": false
            })
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires the official GTNH client ZIP, Java and official metadata/material network access"]
    async fn real_gtnh_cold_and_warm_install_drill() {
        let path = |key| PathBuf::from(std::env::var_os(key).expect(key));
        let lab = tempfile::Builder::new()
            .prefix("gtnh-install-")
            .tempdir_in(path("YLMCL_GTNH_LAB"))
            .unwrap();
        let profile = lab.path().join("profile");
        let app = AppService::new(AppConfig {
            data_dir: Some(profile),
            cache: Some(lab.path().join("shared-cas")),
            default_source_mode: ylmcl_contract::SourceMode::Official,
            ..Default::default()
        })
        .unwrap();
        let source = path("YLMCL_GTNH_CLIENT_ZIP");
        let imported = app
            .import_modpack(ImportModpackRequest {
                path: source,
                name: Some("GTNH cold and warm lab".into()),
                java: Some(path("YLMCL_GTNH_JAVA")),
                keep_repair_materials: None,
                update_from: None,
            })
            .await
            .unwrap();
        let attempt = |name: &'static str| {
            let app = &app;
            let id = &imported.instance.id;
            async move {
                let start = std::time::Instant::now();
                let job = app
                    .start_install(ylmcl_contract::StartInstallRequest::for_instance(id))
                    .unwrap();
                let result = app.wait(&job.job_id).await.unwrap();
                let crate::JobOutcome::Succeeded(outcome) = result else {
                    panic!("{name}: {result:?}")
                };
                serde_json::json!({
                    "elapsed_ms":start.elapsed().as_millis(),"files_installed":outcome.files_installed,
                    "files_already_valid":outcome.skipped_by_reason.already_valid,"network_bytes":outcome.bytes_downloaded,
                    "asset_objects":outcome.asset_objects
                })
            }
        };
        let cold = attempt("cold").await;
        println!("GTNH cold: {cold}");
        let warm = attempt("warm").await;
        println!("GTNH same instance warm: {warm}");
        assert_eq!(warm["files_installed"], 0);
        assert_eq!(warm["network_bytes"], 0);
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires an isolated installed GTNH profile or an official GTNH client ZIP and saved GTNH world"]
    async fn export_actual_gtnh_world_for_an_independent_receiver() {
        fn files(root: &Path) -> std::collections::BTreeMap<PathBuf, String> {
            fn walk(
                root: &Path,
                dir: &Path,
                out: &mut std::collections::BTreeMap<PathBuf, String>,
            ) {
                for row in std::fs::read_dir(dir).unwrap() {
                    let row = row.unwrap();
                    let kind = row.file_type().unwrap();
                    if kind.is_dir() {
                        walk(root, &row.path(), out);
                    } else {
                        assert!(kind.is_file());
                        let rel = row.path().strip_prefix(root).unwrap().to_path_buf();
                        if rel != Path::new("session.lock") {
                            out.insert(
                                rel,
                                ylmcl_storage::copy_hash::sha256_file(&row.path()).unwrap(),
                            );
                        }
                    }
                }
            }
            let mut out = std::collections::BTreeMap::new();
            walk(root, root, &mut out);
            out
        }
        let path = |key| PathBuf::from(std::env::var_os(key).expect(key));
        let receiver = path("YLMCL_GTNH_RECEIVER");
        std::fs::create_dir(&receiver).unwrap();
        let sender = tempfile::tempdir_in(receiver.parent().unwrap()).unwrap();
        let existing = std::env::var_os("YLMCL_GTNH_INSTALLED_PROFILE").map(PathBuf::from);
        let profile = existing
            .clone()
            .unwrap_or_else(|| sender.path().join("profile"));
        if existing.is_some() {
            let parent = receiver.parent().unwrap().canonicalize().unwrap();
            assert!(profile.canonicalize().unwrap().starts_with(parent));
        }
        let app = AppService::new(AppConfig {
            data_dir: Some(profile.clone()),
            ..Default::default()
        })
        .unwrap();
        let (row, world, save_name) = if existing.is_some() {
            let id = std::env::var("YLMCL_GTNH_INSTANCE").unwrap();
            let row = app.instance(&id).unwrap();
            let saved = std::env::var("YLMCL_GTNH_SAVE_NAME").unwrap();
            assert!(
                saved == "IsolationLab",
                "use the designated test save, not a user save"
            );
            let world = row.game_dir.join("saves").join(&saved);
            (row, world, saved)
        } else {
            let row = app
                .import_modpack(ImportModpackRequest {
                    path: path("YLMCL_GTNH_CLIENT_ZIP"),
                    name: Some("GTNH isolated migration drill".into()),
                    java: None,
                    keep_repair_materials: None,
                    update_from: None,
                })
                .await
                .unwrap()
                .instance;
            (row, path("YLMCL_GTNH_SAVED_WORLD"), "Transfer".to_owned())
        };
        let expected = files(&world);
        assert!(expected.contains_key(Path::new("level.dat")));
        assert!(expected
            .keys()
            .any(|file| file.extension().is_some_and(|ext| ext == "mca")));
        if existing.is_none() {
            let game_save = row.game_dir.join("saves").join(&save_name);
            for rel in expected.keys() {
                let output = game_save.join(rel);
                std::fs::create_dir_all(output.parent().unwrap()).unwrap();
                std::fs::copy(world.join(rel), output).unwrap();
            }
        }
        let additional = ["journeymap", "serverutilities"];
        for name in additional {
            assert!(
                row.game_dir.join(name).is_dir(),
                "this acceptance uses the official client layout"
            );
        }
        let archive = receiver.join("gtnh-personal.zip");
        let export = app
            .export_game_data_with_directories(&row.id, &archive, &additional.map(str::to_owned))
            .unwrap();
        drop(app);
        if existing.is_none() {
            std::fs::rename(profile, sender.path().join("sender-offline")).unwrap();
        }
        let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/tar.exe");
        assert!(std::process::Command::new(tar)
            .current_dir(&receiver)
            .arg("-xf")
            .arg(&archive)
            .status()
            .unwrap()
            .success());
        assert_eq!(files(&receiver.join("saves").join(&save_name)), expected);
        let exclusive_file = receiver.join("accepted-migration.json");
        std::fs::write(&exclusive_file, serde_json::to_vec_pretty(&serde_json::json!({
            "world_sha256_count":expected.len(), "zip_bytes":export.bytes, "zip_entries":export.entries, "save_name":save_name,
            "explicit_additional_directories":additional, "remaining_top_level_not_included":export.skipped,
        })).unwrap()).unwrap();
    }

    #[tokio::test]
    async fn private_archive_repairs_only_confirmed_missing_materials_after_reopening() {
        for keep in [true, false] {
            let data = data_dir();
            let path = data.path().join("from-a-friend.mrpack");
            let index = serde_json::json!({"formatVersion":1,"game":"minecraft","versionId":"private-1","name":"Private",
                "dependencies":{"minecraft":"1.20.1","fabric-loader":"0.16.9"},"files":[]});
            std::fs::write(
                &path,
                zip(&[
                    (MODRINTH_INDEX_ENTRY, index.to_string().as_bytes()),
                    ("overrides/mods/shared.jar", b"from archive"),
                    ("overrides/mods/optional.jar", b"optional"),
                    ("overrides/config/custom.txt", b"default"),
                ]),
            )
            .unwrap();
            let config = AppConfig {
                data_dir: Some(data.path().to_path_buf()),
                ..Default::default()
            };
            let service = AppService::new(config.clone()).unwrap();
            let imported = service
                .import_modpack(ImportModpackRequest {
                    path: path.clone(),
                    name: None,
                    java: None,
                    keep_repair_materials: Some(keep),
                    update_from: None,
                })
                .await
                .unwrap();
            let game = &imported.instance.game_dir;
            let id = &imported.instance.id;
            drop(service);
            let update_service = AppService::new(config.clone()).unwrap();
            assert!(
                update_service
                    .pack_update_preview(id, path.clone())
                    .await
                    .unwrap()
                    .same_archive
            );
            if keep {
                let new_path = data.path().join("same-name-new-pack.mrpack");
                let new_bytes = zip(&[
                    (MODRINTH_INDEX_ENTRY, index.to_string().as_bytes()),
                    ("overrides/mods/new.jar", b"new"),
                ]);
                std::fs::write(&new_path, &new_bytes).unwrap();
                let comparison = update_service
                    .pack_update_preview(id, new_path.clone())
                    .await
                    .unwrap();
                assert_eq!(comparison.added, ["mods/new.jar"]);
                assert_eq!(comparison.absent, ["mods/optional.jar", "mods/shared.jar"]);
                let update = ImportModpackRequest {
                    path: new_path.clone(),
                    name: Some("Private".into()),
                    java: None,
                    keep_repair_materials: Some(false),
                    update_from: Some(comparison.binding),
                };
                std::fs::copy(&path, &new_path).unwrap();
                assert!(update_service.import_modpack(update.clone()).await.is_err());
                std::fs::write(&new_path, new_bytes).unwrap();
                let next = update_service.import_modpack(update).await.unwrap();
                assert_ne!(next.instance.id, *id);
                assert!(next.instance.game_dir.join("mods/new.jar").is_file());
                assert!(game.join("mods/shared.jar").is_file());
            }
            drop(update_service);
            let original_bytes = std::fs::read(&path).unwrap();
            std::fs::remove_file(&path).unwrap();
            std::fs::write(game.join("config/custom.txt"), b"my changes").unwrap();
            std::fs::rename(
                game.join("mods/optional.jar"),
                game.join("mods/optional.jar.disabled"),
            )
            .unwrap();
            std::fs::remove_file(game.join("mods/shared.jar")).unwrap();
            let reopened = AppService::new(config).unwrap();
            let materials = reopened.pack_material_usage(id).await.unwrap().unwrap();
            assert_eq!(materials.retain_requested, keep);
            assert_eq!(
                materials.archive_bytes,
                keep.then_some(original_bytes.len() as u64)
            );
            assert!(materials.index_bytes > 0);
            assert_eq!(
                materials.expected_blobs, 0,
                "the mods are in the original archive"
            );
            let plan = reopened.pack_repair_preview(id).await.unwrap().unwrap();
            assert_eq!(plan.retained, keep);
            assert_eq!(plan.changed, ["mods/optional.jar"]);
            if keep {
                assert_eq!(plan.missing, ["mods/shared.jar"]);
                std::fs::write(game.join("mods/shared.jar"), b"late external edit").unwrap();
                assert!(reopened
                    .repair_pack_members(id, &plan.plan_token, "repair-A")
                    .await
                    .is_err());
                assert_eq!(
                    std::fs::read(game.join("mods/shared.jar")).unwrap(),
                    b"late external edit"
                );
                std::fs::remove_file(game.join("mods/shared.jar")).unwrap();
                let plan = reopened.pack_repair_preview(id).await.unwrap().unwrap();
                for _ in 0..2 {
                    assert_eq!(
                        reopened
                            .repair_pack_members(id, &plan.plan_token, "repair-B")
                            .await
                            .unwrap(),
                        1
                    );
                }
                assert_eq!(
                    std::fs::read(game.join("mods/shared.jar")).unwrap(),
                    b"from archive"
                );
                // Even an empty explicit command is idempotent. Its request ID
                // must never later authorize a different plan after a deletion.
                let empty = reopened.pack_repair_preview(id).await.unwrap().unwrap();
                assert_eq!(
                    reopened
                        .repair_pack_members(id, &empty.plan_token, "empty-repair")
                        .await
                        .unwrap(),
                    0
                );
                std::fs::remove_file(game.join("mods/shared.jar")).unwrap();
                let new_plan = reopened.pack_repair_preview(id).await.unwrap().unwrap();
                assert_eq!(
                    reopened
                        .repair_pack_members(id, &empty.plan_token, "empty-repair")
                        .await
                        .unwrap(),
                    0
                );
                assert!(reopened
                    .repair_pack_members(id, &new_plan.plan_token, "empty-repair")
                    .await
                    .is_err());
                assert_eq!(
                    reopened
                        .repair_pack_members(id, &new_plan.plan_token, "repair-C")
                        .await
                        .unwrap(),
                    1
                );
                assert!(game.join("mods/optional.jar.disabled").is_file());
            } else {
                assert_eq!(plan.unavailable, ["mods/shared.jar"]);
                assert_eq!(plan.retained_bytes, 0);
                std::fs::write(&path, b"different archive").unwrap();
                assert!(reopened
                    .pack_repair_from_preview(id, Some(&path))
                    .await
                    .is_err());
                std::fs::write(&path, &original_bytes).unwrap();
                let supplied = reopened
                    .pack_repair_from_preview(id, Some(&path))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(supplied.missing, ["mods/shared.jar"]);
                std::fs::write(&path, b"changed after preview").unwrap();
                assert!(reopened
                    .repair_pack_from(id, &supplied.plan_token, "provided-A", Some(&path))
                    .await
                    .is_err());
                assert!(!game.join("mods/shared.jar").exists());
                std::fs::write(&path, &original_bytes).unwrap();
                assert_eq!(
                    reopened
                        .repair_pack_from(id, &supplied.plan_token, "provided-A", Some(&path))
                        .await
                        .unwrap(),
                    1
                );
                assert_eq!(
                    std::fs::read(game.join("mods/shared.jar")).unwrap(),
                    b"from archive"
                );
            }
            assert_eq!(
                std::fs::read(game.join("config/custom.txt")).unwrap(),
                b"my changes"
            );
            assert!(game.join("mods/optional.jar.disabled").is_file());
            assert!(!game.join("mods/optional.jar").exists());
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn explicit_ntfs_deployment_keeps_player_files_independent_and_can_leave() {
        use crate::SharingAction;
        use ylmcl_storage::deployment::CheckedFile;

        let data = data_dir();
        let path = data.path().join("sharing.mrpack");
        let index = serde_json::json!({"formatVersion":1,"game":"minecraft","versionId":"pilot","name":"Pilot",
            "dependencies":{"minecraft":"1.20.1","fabric-loader":"0.16.9"},"files":[]});
        std::fs::write(
            &path,
            zip(&[
                (MODRINTH_INDEX_ENTRY, index.to_string().as_bytes()),
                ("overrides/mods/distribution.jar", b"distribution bytes"),
                ("overrides/config/private.txt", b"not a shared category"),
            ]),
        )
        .unwrap();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().into()),
            ..Default::default()
        })
        .unwrap();
        let mut participants = Vec::new();
        for name in ["left", "right"] {
            participants.push(
                service
                    .import_modpack(ImportModpackRequest {
                        path: path.clone(),
                        name: Some(name.into()),
                        java: None,
                        keep_repair_materials: Some(false),
                        update_from: None,
                    })
                    .await
                    .unwrap()
                    .instance,
            );
        }
        let left = &participants[0];
        let right = &participants[1];
        let ld = &left.game_dir;
        let rd = &right.game_dir;
        let lf = ld.join("mods/distribution.jar");
        let rf = rd.join("mods/distribution.jar");
        let recovery = data.path().join("original-moved.mrpack");
        std::fs::rename(&path, &recovery).unwrap();
        let deploy = || SharingAction::Deploy {
            left: left.id.clone(),
            right: right.id.clone(),
            archive: None,
        };
        assert!(service.managed_sharing(deploy()).await.is_err());
        service
            .managed_sharing(SharingAction::Enable)
            .await
            .unwrap();
        let report = service.managed_sharing(deploy()).await.unwrap();
        assert_eq!(report.projected, 2);
        assert_eq!(report.remaining, 2);
        assert!(report.issues.is_empty(), "{:?}", report.issues);
        let identity = |p: &std::path::Path| CheckedFile::open(p).unwrap().state().unwrap().id;
        assert_eq!(identity(&lf), identity(&rf));
        let other = data.path().join("another-release.mrpack");
        let mut other_index = index;
        other_index["versionId"] = serde_json::json!("different-edition");
        std::fs::write(
            &other,
            zip(&[
                (MODRINTH_INDEX_ENTRY, other_index.to_string().as_bytes()),
                ("overrides/mods/distribution.jar", b"distribution bytes"),
            ]),
        )
        .unwrap();
        let mut another = Vec::new();
        for name in ["other left", "other right"] {
            another.push(
                service
                    .import_modpack(ImportModpackRequest {
                        path: other.clone(),
                        name: Some(name.into()),
                        java: None,
                        keep_repair_materials: Some(false),
                        update_from: None,
                    })
                    .await
                    .unwrap()
                    .instance,
            );
        }
        let other_report = service
            .managed_sharing(SharingAction::Deploy {
                left: left.id.clone(),
                right: another[0].id.clone(),
                archive: None,
            })
            .await
            .unwrap();
        assert_eq!(other_report.projected, 1);
        assert_eq!(
            identity(&another[0].game_dir.join("mods/distribution.jar")),
            identity(&lf)
        );
        assert_ne!(
            identity(&another[1].game_dir.join("mods/distribution.jar")),
            identity(&lf)
        );
        assert_ne!(
            identity(&ld.join("config/private.txt")),
            identity(&rd.join("config/private.txt"))
        );
        assert!(std::fs::write(&lf, b"write through").is_err());
        let validate = |game: &std::path::Path, id: &str| {
            let instance = crate::instances::load(data.path(), id).unwrap();
            crate::managed_sharing::validate_launch(Some(data.path()), Some(&instance), game)
        };
        let lock = ylmcl_storage::FileLease::try_acquire(
            &data.path().join("managed-sharing/lease"),
            false,
        )
        .unwrap()
        .unwrap();
        validate(&another[1].game_dir, &another[1].id).unwrap();
        assert!(validate(ld, &left.id).is_err());
        drop(lock);
        let ledger = data.path().join("managed-sharing/ledger.json");
        let state = std::fs::read(&ledger).unwrap();
        std::fs::write(&ledger, b"broken pool unrelated to ordinary launch").unwrap();
        validate(&another[1].game_dir, &another[1].id).unwrap();
        assert!(validate(ld, &left.id).is_err());
        std::fs::write(&ledger, state).unwrap();
        service
            .managed_sharing(SharingAction::Leave {
                instance: another[0].id.clone(),
            })
            .await
            .unwrap();
        validate(ld, &left.id).unwrap();
        let unknown = ld.join("mods/unknown.jar");
        std::fs::hard_link(&lf, &unknown).unwrap();
        assert!(validate(rd, &right.id).is_err());
        assert!(validate(ld, &left.id).is_err());
        std::fs::remove_file(unknown).unwrap();
        let update = ld.join("plain-replacement");
        std::fs::write(&update, b"user replacement").unwrap();
        ylmcl_storage::atomic::atomic_replace_blocking(&update, &lf).unwrap();
        validate(ld, &left.id).unwrap();
        let disabled = rd.join("mods/distribution.jar.disabled");
        std::fs::rename(&rf, &disabled).unwrap();
        let result = service
            .managed_sharing(SharingAction::Repair {
                instance: right.id.clone(),
                file: "mods/distribution.jar".into(),
                archive: Some(recovery),
                keep_changed: false,
            })
            .await
            .unwrap();
        assert_eq!(result.detached, 1);
        assert!(!rf.exists(), "repair must preserve disabled state");
        assert_eq!(std::fs::read(&disabled).unwrap(), b"distribution bytes");
        assert_eq!(std::fs::read(&lf).unwrap(), b"user replacement");
        assert!(!rd.join(".ylmcl/sharing-preserved").exists());
        service
            .managed_sharing(SharingAction::Disable)
            .await
            .unwrap();
        service.managed_sharing(SharingAction::Drain).await.unwrap();
        service.managed_sharing(SharingAction::Drain).await.unwrap();
        let collected = service
            .managed_sharing(SharingAction::Collect)
            .await
            .unwrap();
        assert_eq!(collected.remaining, 0);
        assert_eq!(collected.reclaimed, 1);
        assert!(collected.issues.is_empty(), "{:?}", collected.issues);
        validate(rd, &right.id).unwrap();
        assert!(!ld.join(".ylmcl/managed-sharing.json").exists());
        assert!(!rd.join(".ylmcl/managed-sharing.json").exists());
        std::fs::rename(
            data.path().join("managed-sharing"),
            data.path().join("retired-pool"),
        )
        .unwrap();
        validate(rd, &right.id).unwrap();
        crate::managed_sharing::validate_launch(None, None, ld).unwrap();
    }

    #[tokio::test]
    async fn modrinth_rejects_conflicting_destinations_before_scheduling_transfers() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", server.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let reverse_delays = Arc::new(AtomicBool::new(false));
        let worker = tokio::spawn({
            let requests = requests.clone();
            let reverse_delays = reverse_delays.clone();
            async move {
                while let Ok((mut socket, _)) = server.accept().await {
                    let mut request = [0; 4096];
                    let Ok(n) = socket.read(&mut request).await else {
                        continue;
                    };
                    let first = String::from_utf8_lossy(&request[..n]);
                    let is_a = first.starts_with("GET /aaa ");
                    let is_b = first.starts_with("GET /bbb ");
                    if !(is_a || is_b) {
                        let _ = socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                        continue;
                    }
                    requests.fetch_add(1, Ordering::SeqCst);
                    let slow = is_a ^ reverse_delays.load(Ordering::SeqCst);
                    tokio::spawn(async move {
                        if slow {
                            tokio::time::sleep(std::time::Duration::from_millis(180)).await;
                        }
                        let bytes = if is_a { b"aaa" } else { b"bbb" };
                        let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\n").await;
                        let _ = socket.write_all(bytes).await;
                    });
                }
            }
        });
        let data = data_dir();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            modrinth_api_url: endpoint.clone(),
            ..Default::default()
        })
        .unwrap();
        let file = |path, bytes: &'static [u8], name| {
            serde_json::json!({
                "path":path, "fileSize": bytes.len(), "hashes":{"sha1":ylmcl_storage::sha1_hex(bytes)},
                "downloads":[format!("{endpoint}/{name}")]
            })
        };
        let index = |files| {
            serde_json::json!({
            "formatVersion":1, "game":"minecraft", "versionId":"duplicates", "name":"duplicates",
            "dependencies":{"minecraft":"1.20.1"}, "files":files
        }).to_string()
        };
        let request = |path, name| ImportModpackRequest {
            path,
            name: Some(name),
            java: None,
            keep_repair_materials: None,
            update_from: None,
        };
        let a = file("mods/z.jar", b"aaa", "aaa");
        let b = file("mods/z.jar", b"bbb", "bbb");
        for (n, declarations) in [vec![a.clone(), b.clone()], vec![b.clone(), a.clone()]]
            .into_iter()
            .enumerate()
        {
            reverse_delays.store(n != 0, Ordering::SeqCst);
            let path = data.path().join(format!("conflict-{n}.mrpack"));
            std::fs::write(&path, pack(&index(declarations), false)).unwrap();
            let problem = service
                .import_modpack(request(path, format!("case-{n}")))
                .await
                .unwrap_err();
            assert_eq!(problem.code, ErrorCode::InvalidArgument);
            assert!(
                problem.message.contains("mods/z.jar"),
                "{}",
                problem.message
            );
        }
        assert_eq!(requests.load(Ordering::SeqCst), 0);
        assert!(service.list_instances().unwrap().instances.is_empty());

        let mut settings = ylmcl_contract::LauncherSettings::default();
        settings.download.cache_dir = Some(data.path().join("cache"));
        service
            .set_launcher_settings(ylmcl_contract::SetLauncherSettingsRequest { settings })
            .unwrap();
        let mut case = a.clone();
        case["path"] = serde_json::json!("mods/Z.jar");
        let path = data.path().join("case-alias.mrpack");
        std::fs::write(&path, pack(&index(vec![a.clone(), case]), false)).unwrap();
        assert!(service
            .import_modpack(request(path, "case-alias".into()))
            .await
            .is_err());
        assert_eq!(requests.load(Ordering::SeqCst), 0);

        // Identical declarations coalesce; a fresh candidate can then use
        // the verified cache with the HTTP source completely closed.
        let mut without_size = a.clone();
        without_size.as_object_mut().unwrap().remove("fileSize");
        for (n, files) in [vec![a.clone(), without_size.clone()], vec![without_size, a]]
            .into_iter()
            .enumerate()
        {
            let path = data.path().join(format!("identical-{n}.mrpack"));
            std::fs::write(&path, pack(&index(files), false)).unwrap();
            let row = service
                .import_modpack(request(path, format!("identical-{n}")))
                .await
                .unwrap();
            assert_eq!(row.managed_files, 1);
            assert_eq!(
                std::fs::read(row.instance.game_dir.join("mods/z.jar")).unwrap(),
                b"aaa"
            );
            assert_eq!(requests.load(Ordering::SeqCst), 1);
            if n == 0 {
                worker.abort();
            }
        }
    }

    #[tokio::test]
    async fn modrinth_client_overrides_drive_import_preview_receipt_and_repair() {
        use ylmcl_core::environment::FileAction;
        let data = data_dir();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            // Local cover lookup is optional and must not use the public API
            // in this offline fixture.
            modrinth_api_url: endpoint.clone(),
            http_timeout: std::time::Duration::from_millis(400),
            ..Default::default()
        })
        .unwrap();
        let make = |version, bytes: &[u8]| {
            let index = serde_json::json!({
                "formatVersion":1, "game":"minecraft", "versionId":version, "name":"Layered",
                "dependencies":{"minecraft":"1.20.1"},
                "files":[{"path":"config/a.cfg", "fileSize":3,
                    "hashes":{"sha1":ylmcl_storage::sha1_hex(b"net")},
                    "downloads":[format!("{endpoint}/shadowed")]}],
            });
            zip(&[
                (MODRINTH_INDEX_ENTRY, index.to_string().as_bytes()),
                // ZIP member ordering deliberately differs from layer order.
                ("client-overrides/config/a.cfg", bytes),
                ("server-overrides/config/c.cfg", b"server"),
                ("overrides/config/a.cfg", b"common"),
                ("client-overrides/mods/b.jar", b"client mod"),
            ])
        };
        let request = |path, update_from| ImportModpackRequest {
            path,
            name: None,
            java: None,
            keep_repair_materials: Some(true),
            update_from,
        };
        let old_path = data.path().join("old.mrpack");
        let next_path = data.path().join("next.mrpack");
        std::fs::write(&old_path, make("a", b"client default")).unwrap();
        std::fs::write(&next_path, make("b", b"client updated")).unwrap();
        let imported = service
            .import_modpack(request(old_path, None))
            .await
            .unwrap();
        assert_eq!(
            imported.managed_files, 0,
            "there is no transfer for a shadowed target"
        );
        assert_eq!(imported.overrides, 2);
        assert!(service
            .server_pack_donor_ids()
            .await
            .contains(&imported.instance.id));
        let game = &imported.instance.game_dir;
        let id = &imported.instance.id;
        let loaded = instances::load(data.path(), id).unwrap();
        let receipt: Value = serde_json::from_slice(
            &std::fs::read(loaded.dir.join("pack-materials/index.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            receipt["members"]["config/a.cfg"]["archive_entry"],
            "client-overrides/config/a.cfg"
        );
        assert_eq!(
            receipt["members"]["config/a.cfg"]["sha1"],
            ylmcl_storage::sha1_hex(b"client default")
        );
        assert_eq!(
            std::fs::read(game.join("config/a.cfg")).unwrap(),
            b"client default"
        );
        assert_eq!(
            std::fs::read(game.join("mods/b.jar")).unwrap(),
            b"client mod"
        );
        assert!(!game.join("config/c.cfg").exists());
        std::fs::remove_file(game.join("mods/b.jar")).unwrap();
        let repair = service.pack_repair_preview(id).await.unwrap().unwrap();
        assert_eq!(repair.missing, ["mods/b.jar"]);
        assert_eq!(
            service
                .repair_pack_members(id, &repair.plan_token, "layered-repair")
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            std::fs::read(game.join("mods/b.jar")).unwrap(),
            b"client mod"
        );
        let quote = service
            .pack_update_preview(id, next_path.clone())
            .await
            .unwrap();
        assert!(quote
            .differences
            .iter()
            .any(|d| d.path == "config/a.cfg" && d.action == FileAction::AuthorChanged));
        let mut binding = quote.binding;
        binding.merge_token = quote.merge_token;
        let newer = service
            .import_modpack(request(next_path, Some(binding)))
            .await
            .unwrap();
        assert_eq!(
            std::fs::read(newer.instance.game_dir.join("config/a.cfg")).unwrap(),
            b"client updated"
        );
        assert_eq!(
            std::fs::read(game.join("config/a.cfg")).unwrap(),
            b"client default"
        );
        // Any body request against this listener would have stalled rather
        // than allowed the import to claim a successful shadowed transfer.
    }

    #[tokio::test]
    async fn a_cached_pack_member_can_be_imported_again_after_the_source_closes() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/member", listener.local_addr().unwrap());
        let payload = b"shared modpack bytes";
        let sha1 = ylmcl_storage::sha1_hex(payload);
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            assert!(socket.read(&mut request).await.unwrap() > 0);
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            socket.write_all(payload).await.unwrap();
        });
        let data = data_dir();
        let path = data.path().join("shared.mrpack");
        let cache = data.path().join("cache");
        let index = serde_json::json!({
            "formatVersion": 1, "game": "minecraft", "versionId": "fixture-1", "name": "Shared",
            "dependencies": {"minecraft": "1.20.1", "fabric-loader": "0.16.9"},
            "files": [{"path": "mods/shared.jar", "fileSize": payload.len(),
                "hashes": {"sha1": sha1}, "downloads": [url]}]
        });
        std::fs::write(
            &path,
            zip(&[(MODRINTH_INDEX_ENTRY, index.to_string().as_bytes())]),
        )
        .unwrap();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        let mut settings = ylmcl_contract::LauncherSettings::default();
        settings.download.cache_dir = Some(cache.clone());
        service
            .set_launcher_settings(ylmcl_contract::SetLauncherSettingsRequest { settings })
            .unwrap();

        let first = service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path: path.clone(),
                name: Some("First".into()),
                java: None,
            })
            .await
            .unwrap();
        server.await.unwrap();
        let first_file = first.instance.game_dir.join("mods/shared.jar");
        std::fs::write(&first_file, b"local edit").unwrap();
        let second = service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path,
                name: Some("Second".into()),
                java: None,
            })
            .await
            .unwrap();
        assert_eq!(
            std::fs::read(second.instance.game_dir.join("mods/shared.jar")).unwrap(),
            payload
        );
        assert_eq!(std::fs::read(&first_file).unwrap(), b"local edit");
        assert_eq!(
            std::fs::read(cache.join(format!("{sha1}.blob"))).unwrap(),
            payload
        );
        let id = &second.instance.id;
        let missing = second.instance.game_dir.join("mods/shared.jar");
        std::fs::remove_file(&missing).unwrap();
        let plan = service.pack_repair_preview(id).await.unwrap().unwrap();
        assert_eq!(plan.missing, ["mods/shared.jar"]);
        assert_eq!(
            service
                .repair_pack_members(id, &plan.plan_token, "cache")
                .await
                .unwrap(),
            1
        );
        assert_eq!(std::fs::read(&missing).unwrap(), payload);
        assert_eq!(std::fs::read(&first_file).unwrap(), b"local edit");

        // After removing the cache setting and with the origin already
        // closed, a matching published sibling can supply independent bytes.
        service
            .set_launcher_settings(ylmcl_contract::SetLauncherSettingsRequest {
                settings: Default::default(),
            })
            .unwrap();
        std::fs::write(&first_file, payload).unwrap();
        std::fs::remove_file(&missing).unwrap();
        let plan = service.pack_repair_preview(id).await.unwrap().unwrap();
        assert_eq!(plan.missing, ["mods/shared.jar"]);
        assert_eq!(
            service
                .repair_pack_members(id, &plan.plan_token, "donor")
                .await
                .unwrap(),
            1
        );
        std::fs::write(&missing, b"separate private bytes").unwrap();
        assert_eq!(std::fs::read(first_file).unwrap(), payload);
        let plan = service.pack_repair_preview(id).await.unwrap().unwrap();
        assert!(plan.missing.is_empty());
        assert_eq!(plan.changed, ["mods/shared.jar"]);
    }

    #[tokio::test]
    async fn ftb_manifest_preserves_paths_filters_server_files_and_recommends_memory() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let payload = include_bytes!("../../../fixtures/pack-auth/ftb-additions-client.toml");
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = [0; 4096];
            assert!(socket.read(&mut bytes).await.unwrap() > 0);
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            socket.write_all(payload).await.unwrap();
        });
        let data = data_dir();
        let path = data.path().join("ftb.json");
        let manifest = serde_json::json!({"status":"success","parent":125,"name":"1.0.0",
            "specs":{"minimum":4096,"recommended":6144},
            "targets":[{"name":"minecraft","version":"1.21.1","type":"game"},{"name":"neoforge","version":"21.1.72","type":"modloader"},{"name":"java","version":"21.0.4+7-LTS","type":"runtime"}],
            "files":[{"path":"./kubejs/data/","name":"client.toml","type":"mod","url":url,"size":payload.len(),"sha1":ylmcl_storage::sha1_hex(payload)},
                {"path":"./mods/","name":"server.jar","url":"https://example.invalid/never-requested","size":0,"sha1":"","serveronly":true}]
        });
        std::fs::write(&path, manifest.to_string()).unwrap();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        let imported = service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path,
                name: None,
                java: None,
            })
            .await
            .unwrap();
        assert_eq!(imported.instance.memory_mb, None);
        assert!(service
            .version_memory_preview(&imported.instance.id, None)
            .unwrap()
            .reason
            .contains("6144"));
        assert_eq!(imported.loader.unwrap().version, "21.1.72");
        assert_eq!(
            std::fs::read(imported.instance.game_dir.join("kubejs/data/client.toml")).unwrap(),
            payload
        );
        assert!(!imported.instance.game_dir.join("mods/server.jar").exists());
        server.await.unwrap();
    }

    #[tokio::test]
    async fn packwiz_import_checks_the_index_and_installs_only_client_content() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use ylmcl_storage::{hash_bytes, HashAlgorithm};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mod.jar", server.local_addr().unwrap());
        let payload = b"packwiz fixture mod";
        let server_task = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut socket, _) = server.accept().await.unwrap();
                let mut request = [0; 4096];
                assert!(socket.read(&mut request).await.unwrap() > 0);
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            payload.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                socket.write_all(payload).await.unwrap();
            }
        });
        let metadata = |filename: &str, side: &str, optional: bool| {
            format!(
                "name='Fixture'\nfilename='{filename}'\nside='{side}'\n[download]\nurl='{url}'\nhash-format='sha256'\nhash='{}'\n[option]\noptional={optional}\ndefault=false\n",
                hash_bytes(payload, HashAlgorithm::Sha256),
            )
        };
        let required = metadata("required.jar", "client", false);
        let optional = metadata("optional.jar", "both", true);
        let server_only = metadata("server.jar", "server", false);
        let raw = b"indexed settings";
        let mut index = format!(
            "hash-format='sha256'\n[[files]]\nfile='../config/original.txt'\nalias='[settings].cfg'\nhash-format='sha512'\nhash='{}'\n",
            hash_bytes(raw, HashAlgorithm::Sha512)
        );
        for (path, content) in [
            ("required", &required),
            ("optional", &optional),
            ("server", &server_only),
        ] {
            index.push_str(&format!(
                "[[files]]\nfile='../mods/{path}.pw.toml'\nmetafile=true\nhash='{}'\n",
                hash_bytes(content.as_bytes(), HashAlgorithm::Sha256)
            ));
        }
        let data = data_dir();
        let path = data.path().join("packwiz.zip");
        let pack = format!(
            "name='Packwiz fixture'\npack-format='packwiz:1.1.0'\n[index]\nfile='indexes/index.toml'\nhash-format='sha256'\nhash='{}'\n[versions]\nminecraft='1.20.1'\nfabric='0.16.9'\n",
            hash_bytes(index.as_bytes(), HashAlgorithm::Sha256)
        );
        std::fs::write(
            &path,
            zip(&[
                ("Package-main/pack.toml", pack.as_bytes()),
                ("Package-main/indexes/index.toml", index.as_bytes()),
                ("Package-main/config/original.txt", raw),
                ("Package-main/mods/required.pw.toml", required.as_bytes()),
                ("Package-main/mods/optional.pw.toml", optional.as_bytes()),
                ("Package-main/mods/server.pw.toml", server_only.as_bytes()),
                ("Package-main/README.md", b"not game content"),
            ]),
        )
        .unwrap();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        let imported = service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path,
                name: None,
                java: None,
            })
            .await
            .unwrap();
        let root = imported.instance.game_dir;
        assert_eq!(
            std::fs::read(root.join("config/[settings].cfg")).unwrap(),
            raw
        );
        assert_eq!(
            std::fs::read(root.join("mods/required.jar")).unwrap(),
            payload
        );
        assert_eq!(
            std::fs::read(root.join("mods/optional.jar.disabled")).unwrap(),
            payload
        );
        assert!(!root.join("mods/server.jar").exists());
        assert!(!root.join("pack.toml").exists());
        assert!(!root.join("README.md").exists());
        assert_eq!(imported.loader.unwrap().version, "0.16.9");
        server_task.await.unwrap();
    }

    #[tokio::test]
    async fn a_changed_packwiz_index_is_rejected_before_creating_an_instance() {
        let data = data_dir();
        let path = data.path().join("packwiz.zip");
        let pack = "name='Changed'\n[index]\nfile='index.toml'\nhash-format='sha256'\nhash='0000000000000000000000000000000000000000000000000000000000000000'\n[versions]\nminecraft='1.20.1'\n";
        std::fs::write(
            &path,
            zip(&[
                ("pack.toml", pack.as_bytes()),
                ("index.toml", b"hash-format='sha256'\n"),
            ]),
        )
        .unwrap();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        let error = service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path,
                name: None,
                java: None,
            })
            .await
            .unwrap_err();
        assert!(error.message.contains("校验失败"), "{error}");
        assert!(instances::list(data.path()).unwrap().instances.is_empty());
    }

    #[tokio::test]
    async fn mcbbs_embedded_files_are_checked_and_a_bad_hash_removes_the_failed_import() {
        for correct in [true, false] {
            let data = data_dir();
            let path = data.path().join("mcbbs.zip");
            let expected = ylmcl_storage::sha1_hex(b"expected config");
            let manifest = serde_json::json!({
                "manifestType":"minecraftModpack","manifestVersion":2,
                "name":"MCBBS fixture", "addons":[{"id":"game","version":"1.20.1"}],
                "files":[{"type":"addon","path":"config/test.txt","hash":expected}]
            })
            .to_string();
            let content = if correct {
                b"expected config".as_slice()
            } else {
                b"changed".as_slice()
            };
            std::fs::write(
                &path,
                zip(&[
                    ("mcbbs.packmeta", manifest.as_bytes()),
                    ("overrides/config/test.txt", content),
                ]),
            )
            .unwrap();
            let service = AppService::new(AppConfig {
                data_dir: Some(data.path().to_path_buf()),
                ..Default::default()
            })
            .unwrap();
            let result = service
                .import_modpack(ImportModpackRequest {
                    update_from: None,
                    keep_repair_materials: None,
                    path,
                    name: None,
                    java: None,
                })
                .await;
            if correct {
                let result = result.unwrap();
                assert_eq!(
                    std::fs::read(result.instance.game_dir.join("config/test.txt")).unwrap(),
                    content
                );
            } else {
                let error = result.unwrap_err();
                assert!(error.message.contains("校验失败"), "{error}");
                assert!(instances::list(data.path()).unwrap().instances.is_empty());
            }
        }
    }

    #[tokio::test]
    async fn mcbbs_remote_files_use_the_declared_root_and_escape_url_segments() {
        let data = data_dir();
        let path = data.path().join("mcbbs.zip");
        std::fs::write(&path, zip(&[])).unwrap();
        let archive = PackArchive::open(&path).unwrap();
        let manifest = serde_json::json!({
            "manifestType":"minecraftModpack","manifestVersion":1,
            "fileApi":"https://example.invalid/packs/one/",
            "addons":[{"id":"game","version":"1.20.1"}],
            "files":[{"type":"addon","path":"config/a b[1].txt","hash":"0123456789abcdef0123456789abcdef01234567"}]
        }).to_string();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        let pack = hmcl::mcbbs(&service, &archive, manifest.as_bytes())
            .await
            .unwrap();
        assert_eq!(pack.plan.files[0].path, "config/a b[1].txt");
        assert_eq!(
            pack.plan.files[0].downloads,
            ["https://example.invalid/packs/one/overrides/config/a%20b[1].txt"]
        );
        assert!(instances::list(data.path()).unwrap().instances.is_empty());
    }

    #[tokio::test]
    async fn a_packwiz_bootstrap_is_not_silently_imported_without_its_content() {
        for enabled in [true, false] {
            let data = data_dir();
            let path = data.path().join("prism-bootstrap.zip");
            let cfg = format!(
                "[General]\nname=Bootstrap fixture\nOverrideCommands={enabled}\nPreLaunchCommand=java -jar packwiz-installer-bootstrap.jar https://example.invalid/pack.toml\n"
            );
            std::fs::write(&path, zip(&[
                ("mmc-pack.json", br#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.20.1"}]}"#),
                ("instance.cfg", cfg.as_bytes()),
                (".minecraft/config/example.txt", b"fixture config"),
            ])).unwrap();
            let service = AppService::new(AppConfig {
                data_dir: Some(data.path().to_path_buf()),
                ..Default::default()
            })
            .unwrap();
            let imported = service
                .import_modpack(ImportModpackRequest {
                    update_from: None,
                    keep_repair_materials: None,
                    path,
                    name: None,
                    java: None,
                })
                .await;
            if enabled {
                let error = imported.unwrap_err();
                assert!(error.message.contains("packwiz 引导器"), "{error}");
                assert!(instances::list(data.path()).unwrap().instances.is_empty());
            } else {
                let imported = imported.unwrap();
                assert_eq!(imported.instance.name, "Bootstrap fixture");
                assert_eq!(
                    std::fs::read(imported.instance.game_dir.join("config/example.txt")).unwrap(),
                    b"fixture config"
                );
            }
        }
    }

    #[tokio::test]
    async fn a_flattened_client_can_repair_a_jar_without_the_original_json() {
        let data = data_dir();
        let path = data.path().join("flattened.zip");
        let client = b"fixture flattened client";
        let document = serde_json::json!({
            "id":"Pack", "clientVersion":"1.20.1", "jar":"base", "mainClass":"example.Main",
            "downloads":{"client":{"url":"https://example.invalid/client.jar",
                "sha1":ylmcl_storage::sha1_hex(client),"size":client.len()}}
        })
        .to_string();
        std::fs::write(
            &path,
            zip(&[
                ("versions/Pack/Pack.json", document.as_bytes()),
                ("versions/base/base.jar", client),
                ("versions/Pack/game/mods/example.jar", b"mod"),
            ]),
        )
        .unwrap();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        let imported = service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path,
                name: None,
                java: None,
            })
            .await
            .unwrap();
        let request = ylmcl_contract::StartInstallRequest::for_instance(&imported.instance.id);
        let job = service.start_install(request).unwrap();
        let outcome = service.wait(&job.job_id).await.unwrap();
        assert!(
            matches!(outcome, crate::JobOutcome::Succeeded { .. }),
            "{outcome:?}"
        );
        let registry = instances::find(data.path(), &imported.instance.id).unwrap();
        let installed = registry.find(&imported.instance.id).unwrap();
        assert_eq!(installed.game_version().unwrap(), "1.20.1");
        assert_eq!(
            installed.writable_game_dir("Pack", None),
            imported.instance.game_dir.join("versions/Pack/game")
        );
        assert!(!imported
            .instance
            .game_dir
            .join("versions/base/base.json")
            .exists());
    }

    #[tokio::test]
    async fn a_client_with_multiple_independent_versions_is_rejected_before_instance_creation() {
        let data = data_dir();
        let path = data.path().join("multiple.zip");
        std::fs::write(
            &path,
            zip(&[
                (
                    "versions/a/a.json",
                    br#"{"id":"a","mainClass":"example.Main"}"#,
                ),
                (
                    "versions/b/b.json",
                    br#"{"id":"b","mainClass":"example.Main"}"#,
                ),
            ]),
        )
        .unwrap();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        let error = service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path,
                name: None,
                java: None,
            })
            .await
            .unwrap_err();
        assert!(error.message.contains("多个独立版本"), "{error}");
        assert!(instances::list(data.path()).unwrap().instances.is_empty());
    }

    #[tokio::test]
    async fn a_prism_local_library_is_materialized_and_preserved_in_the_install_profile() {
        prism_library_and_artwork(None).await;
    }

    #[tokio::test]
    async fn prism_artwork_follows_the_actual_instance_after_storage_switch() {
        let external = tempfile::tempdir().unwrap();
        prism_library_and_artwork(Some(external.path())).await;
    }

    async fn prism_library_and_artwork(parent: Option<&std::path::Path>) {
        let data = data_dir();
        let path = data.path().join("prism.zip");
        let icon = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x44\x01\x00\x3b";
        let index = br#"{
            "formatVersion":1,
            "components":[{"uid":"net.minecraft","version":"1.20.1"},{"uid":"example.bootstrap"}]
        }"#;
        let patch = br#"{
            "formatVersion":1,"uid":"example.bootstrap","mainClass":"example.Main",
            "+jvmArgs":["-Dfixture=yes"],"libraries":[{"name":"example:bootstrap:1:client","MMC-hint":"local"}]
        }"#;
        std::fs::write(
            &path,
            zip(&[
                ("Example/mmc-pack.json", index),
                (
                    "Example/instance.cfg",
                    b"name=Prism Fixture\niconKey=pack-icon\nOverrideMemory=true\nMaxMemAlloc=6144\nOverrideJavaArgs=true\nJvmArgs=-Dprivate=must-stay-out\nOverrideJavaLocation=false\nJavaPath=ignored",
                ),
                ("Example/pack-icon.png", icon),
                ("Example/patches/example.bootstrap.json", patch),
                (
                    "Example/libraries/bootstrap-1-client.jar",
                    b"fixture jar payload",
                ),
            ]),
        )
        .unwrap();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        use crate::storage_center::Area::Instances;
        let root = parent.map(|p| service.set_future_storage(Instances, Some(p)).unwrap());
        let imported = service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path,
                name: None,
                java: None,
            })
            .await
            .unwrap();
        assert_eq!(imported.instance.name, "Prism Fixture");
        let note = imported.launch_notice.as_deref().unwrap();
        assert!(note.contains("内存、JVM 参数"));
        assert!(!note.contains("Java 路径"));
        assert!(!serde_json::to_string(&imported)
            .unwrap()
            .contains("must-stay-out"));
        let id = &imported.instance.id;
        if let Some(root) = root {
            assert!(imported.instance.game_dir.starts_with(&root));
            service.set_future_storage(Instances, None).unwrap();
            let other = root.join("pack-cover.png");
            std::fs::write(&other, icon).unwrap();
            assert!(service.read_version_cover(id, &other).is_err());
        }
        let cover = service.version_cover(id).unwrap();
        assert_eq!(
            service
                .read_version_cover(id, &cover.image_path.unwrap())
                .unwrap(),
            icon
        );
        // Earlier imports may retain only the pack author's KubeJS artwork.
        std::fs::remove_file(crate::version_pools::pack_cover(data.path(), id)).unwrap();
        let config = imported.instance.game_dir.join("kubejs/config");
        std::fs::create_dir_all(&config).unwrap();
        let kube_icon = config.join("packicon.png");
        std::fs::write(&kube_icon, icon).unwrap();
        assert_eq!(
            service.version_cover(id).unwrap().image_path.as_ref(),
            Some(&kube_icon)
        );
        assert_eq!(service.read_version_cover(id, &kube_icon).unwrap(), icon);
        assert_eq!(
            std::fs::read(
                imported
                    .instance
                    .game_dir
                    .join("libraries/example/bootstrap/1/bootstrap-1-client.jar")
            )
            .unwrap(),
            b"fixture jar payload"
        );
        let registry = instances::find(data.path(), &imported.instance.id).unwrap();
        let instance = registry.find(&imported.instance.id).unwrap();
        assert!(instance.document.pack_memory_mb.is_none());
        assert_eq!(
            pack_response(instance, 0, 0).launch_notice,
            imported.launch_notice
        );
        assert!(!serde_json::to_string(&instance.document)
            .unwrap()
            .contains("must-stay-out"));
        let mut resolved = crate::source::ResolvedSource {
            root_id: "1.20.1".into(),
            documents: vec![(
                "1.20.1".into(),
                serde_json::json!({"id":"1.20.1", "mainClass":"net.minecraft.client.main.Main"}),
            )],
            checksum_policy: ylmcl_core::ChecksumPolicy::RequireDeclared,
            loader: ylmcl_core::LoaderSelection::Auto,
            installer: None,
        };
        prism::load_patch(instance)
            .await
            .unwrap()
            .unwrap()
            .apply(&mut resolved)
            .unwrap();
        let profile = &resolved.documents[0].1;
        assert_eq!(profile["mainClass"], "example.Main");
        assert_eq!(
            profile["arguments"]["jvm"],
            serde_json::json!(["-Dfixture=yes"])
        );
        assert_eq!(
            profile["libraries"][0],
            serde_json::json!({"name":"example:bootstrap:1:client"})
        );
    }

    #[tokio::test]
    async fn an_empty_pack_creates_a_managed_instance_with_its_overrides() {
        let data = data_dir();
        let path = data.path().join("empty.mrpack");
        let index = r#"{"formatVersion":1,"game":"minecraft","dependencies":{"minecraft":"1.20.1","fabric-loader":"0.14.23"},"files":[]}"#;
        // Some real packs contain explicit config directory entries. They are
        // extracted, but never fingerprinted as repairable files.
        std::fs::write(
            &path,
            zip(&[
                (MODRINTH_INDEX_ENTRY, index.as_bytes()),
                ("overrides/config/example-dir/", b""),
                ("overrides/config/example.txt", b"user data"),
            ]),
        )
        .unwrap();
        let response = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        })
        .unwrap()
        .import_modpack(ImportModpackRequest {
            update_from: None,
            keep_repair_materials: None,
            path,
            name: Some("Imported pack".to_string()),
            java: None,
        })
        .await
        .unwrap();
        assert_eq!(response.instance.components.len(), 2);
        assert_eq!(response.instance.components[1].id, "fabric");
        assert_eq!(response.instance.components[1].version, "0.14.23");
        assert_eq!(response.instance.source.kind, InstanceSourceKind::Local);
        assert_eq!(
            response.instance.source.adapter.as_deref(),
            Some(MODRINTH_ADAPTER)
        );
        assert!(
            !response.instance.installed,
            "an import has no install marker"
        );
        assert_eq!(response.overrides, 1);
        assert_eq!(
            std::fs::read_to_string(response.instance.game_dir.join("config/example.txt")).unwrap(),
            "user data"
        );
    }

    #[tokio::test]
    async fn a_curseforge_pack_creates_a_named_instance_and_skips_optional_references() {
        let data = data_dir();
        let path = data.path().join("client.zip");
        let manifest = br#"{
            "manifestType":"minecraftModpack", "manifestVersion":1,
            "minecraft":{"version":"1.20.1","recommendedRam":8196,"modLoaders":[{"id":"forge-1.20.1-47.4.0","primary":true}]},
            "files":[{"projectID":42,"fileID":100,"required":false}],
            "overrides":"overrides"
        }"#;
        std::fs::write(
            &path,
            zip(&[
                ("manifest.json", manifest),
                ("overrides/config/example.txt", b"user data"),
            ]),
        )
        .unwrap();
        let config = AppConfig::default();
        let service = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..config
        })
        .unwrap();
        let response = service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path,
                name: Some("My CurseForge pack".into()),
                java: None,
            })
            .await
            .unwrap();
        assert_eq!(response.instance.name, "My CurseForge pack");
        assert_eq!(response.instance.memory_mb, None);
        assert!(service
            .version_memory_preview(&response.instance.id, None)
            .unwrap()
            .reason
            .contains("8196"));
        assert!(crate::source::source_supports_install(
            &response.instance.source
        ));
        let loader = response.loader.unwrap();
        assert_eq!(
            (loader.id.as_str(), loader.version.as_str()),
            ("forge", "47.4.0")
        );
        assert_eq!(response.managed_files, 0);
        assert_eq!(
            std::fs::read_to_string(response.instance.game_dir.join("config/example.txt")).unwrap(),
            "user data"
        );
    }

    #[tokio::test]
    async fn a_bad_pack_leaves_no_instance_behind() {
        let data = data_dir();
        let path = data.path().join("bad.mrpack");
        std::fs::write(&path, pack("not json", false)).unwrap();
        let error = AppService::new(AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        })
        .unwrap()
        .import_modpack(ImportModpackRequest {
            update_from: None,
            keep_repair_materials: None,
            path,
            name: None,
            java: None,
        })
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(
            instances::list(data.path()).unwrap().instances.is_empty(),
            "a rejected pack must not create an instance"
        );
    }

    #[test]
    fn the_overrides_prefix_may_not_escape_the_game_directory() {
        assert!(checked_overrides_prefix("../escape").is_err());
        assert!(checked_overrides_prefix("overrides").is_ok());
    }
}
