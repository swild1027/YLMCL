//! DOWNLOAD-PACK M2: managed install of one concrete community file.
//!
//! ARCH-BOUNDARY(app): this module owns exactly one file's install — it asks the
//! existing source adapter for the exact bytes, uses the shared download
//! manager for transport, writes a receipt and reports declared dependencies.
//! It does not add a second downloader, a source registry or an install state
//! machine, and it never treats a listing answer as a download authorization.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ylmcl_contract::{
    AcquisitionCategory, AcquisitionFailureReason, CommandError, DependencyKind, DependencyReport,
    DependencyState, ErrorCode, ResourceDependency, ResourceHandleRequest, ResourceInstallRequest,
    ResourceInstallResponse, ResourceInstallTarget, ResourceInstalledResponse, ResourceReceipt,
    ResourceSetEnabledRequest, ResourceSource, ResourceToggleOutcome,
};
use ylmcl_contract::{
    ImportModpackRequest, ImportModpackResponse, ModpackInstallRequest, PackImportUpdate,
};
use ylmcl_download::{DownloadOptions, DownloadSpec};
use ylmcl_storage::sha1_hex;

use crate::{modpack, resource_source, runtime, AppService};

use crate::game_files::GameDirs;
use ylmcl_contract::CommandProblem;
mod worlds;
pub use worlds::DataPackWorld;
use worlds::WorldWrite;

impl AppService {
    /// Names are for display only. Never send an error string to the OS.
    pub fn resource_conflict_name(error: &CommandError) -> Option<&str> {
        let CommandProblem::ResourceConflict { file_name, .. } = error.problem.as_deref()? else {
            return None;
        };
        (error.code == ErrorCode::InstallFailed)
            .then(|| resource_source::checked_file_name(file_name).ok())
            .flatten()
            .filter(|name| *name == file_name)
    }
}

/// Include both the observed physical directory and the chosen location.
/// A digest has no launch authority and avoids persisting an absolute path.
fn location(dir: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let id = ylmcl_storage::directory_identity(dir).ok()??;
    let bytes = serde_json::to_vec(&(dir, id)).ok()?;
    Some(format!("{:x}", Sha256::digest(bytes)))
}

pub(crate) fn conflict_folder(
    dirs: GameDirs,
    target: &ResourceInstallTarget,
    error: &CommandError,
) -> Result<PathBuf, CommandError> {
    let changed = || CommandError::invalid_argument("资源位置已变化，请回到这份游戏核对安装目录。");
    target.validate()?;
    dirs.require_isolation()?;
    let dir = dirs.checked_path(Path::new(&target.relative_dir()))?;
    let file = AppService::resource_conflict_name(error).ok_or_else(changed)?;
    let Some(CommandProblem::ResourceConflict {
        location: expected, ..
    }) = error.problem.as_deref()
    else {
        return Err(changed());
    };
    if location(&dir).as_ref() != Some(expected)
        || observe_resource_slot(&dir.join(file), &dir.join(format!("{file}.disabled")))?
            != Some(true)
    {
        return Err(changed());
    }
    Ok(dir)
}

/// A historical receipt can identify content. Its path alone is not permission
/// to edit the root, a different isolated version, a save, or a configuration.
pub(crate) fn check_slot(dirs: &GameDirs, receipt: &ResourceReceipt) -> Result<(), CommandError> {
    let changed = || CommandError::invalid_argument("资源位置与当前游戏不符，请重新读取游戏资料。");
    dirs.require_isolation()?;
    let prefix = dirs
        .writable
        .strip_prefix(&dirs.root)
        .map_err(|_| changed())?;
    let rel = Path::new(&receipt.relative_path)
        .strip_prefix(prefix)
        .map_err(|_| changed())?;
    let name = &receipt.file_name;
    if resource_source::checked_file_name(name)? != name || rel.file_name() != Some(name.as_ref()) {
        return Err(changed());
    }
    let directory = rel.parent().and_then(Path::to_str).ok_or_else(changed)?;
    let parts: Vec<_> = directory.split(['/', '\\']).collect();
    match parts.as_slice() {
        ["mods" | "resourcepacks" | "shaderpacks"] => (),
        ["saves", world, "datapacks"]
            if resource_source::checked_file_name(world).ok() == Some(*world) => {}
        _ => return Err(changed()),
    }
    dirs.checked_path(rel)?;
    dirs.checked_path(&rel.with_file_name(format!("{name}.disabled")))?;
    Ok(())
}

fn receipts_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("acquisition").join("receipts")
}

fn receipt_path(data_dir: &Path, id: &str) -> PathBuf {
    receipts_dir(data_dir).join(format!("{id}.json"))
}

fn write_receipt(data_dir: &Path, receipt: &ResourceReceipt) -> Result<(), CommandError> {
    write_receipt_record(data_dir, receipt, None)
}

/// The current receipt remains usable while the candidate is prepared. If the
/// process exits after the rename, the installed hash selects the new receipt.
#[derive(Deserialize, Serialize)]
struct ReceiptRecord<T> {
    #[serde(flatten)]
    current: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    pending_update: Option<T>,
}

#[derive(Deserialize)]
#[serde(untagged)]
#[expect(
    clippy::large_enum_variant,
    reason = "temporary serde input, not a resident collection; avoid an extra allocation per successful read"
)]
enum DiskReceipt {
    Existing(ReceiptRecord<ResourceReceipt>),
    PendingInstall { pending_install: ResourceReceipt },
}

/// Called only by the instance's writer after verifying the installed bytes.
/// Reading a list never rewrites the journal. A retry can settle its record
/// without downloading the artifact or keeping the pending hash check forever.
pub(crate) fn compact_recovered_receipt(data_dir: &Path, receipt: &ResourceReceipt) {
    let path = receipt_path(data_dir, &receipt.receipt_id);
    let Some(record) = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<DiskReceipt>(&bytes).ok())
    else {
        return;
    };
    let pending = match record {
        DiskReceipt::Existing(record) => record.pending_update,
        DiskReceipt::PendingInstall { pending_install } => Some(pending_install),
    };
    if pending.as_ref() == Some(receipt) {
        if let Err(error) = write_receipt(data_dir, receipt) {
            ylmcl_storage::diagnostic!(
                "resource receipt {} not compacted: {error}",
                receipt.receipt_id
            );
        }
    }
}

fn write_receipt_record(
    data_dir: &Path,
    current: &ResourceReceipt,
    pending_update: Option<&ResourceReceipt>,
) -> Result<(), CommandError> {
    persist_receipt(
        data_dir,
        &current.receipt_id,
        &ReceiptRecord {
            current,
            pending_update,
        },
    )
}

fn persist_receipt(data_dir: &Path, id: &str, record: &impl Serialize) -> Result<(), CommandError> {
    if !valid_receipt_key(id) {
        return Err(CommandError::invalid_argument("无效的资源收据编号。"));
    }
    let bytes = serde_json::to_vec(record).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode resource receipt: {error}"),
        )
    })?;
    ylmcl_storage::write_atomic_blocking(receipt_path(data_dir, id), &bytes).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot persist resource receipt: {error}"),
        )
    })
}

fn valid_receipt_key(id: &str) -> bool {
    id.len() == 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn read_receipt(path: &Path, instance_id: &str, game_dir: &Path) -> Option<ResourceReceipt> {
    let bytes = std::fs::read(path).ok()?;
    let belongs_here = |receipt: &ResourceReceipt| {
        receipt.instance_id == instance_id
            && path
                .file_stem()
                .is_some_and(|id| id == receipt.receipt_id.as_str())
            && receipt.validate().is_ok()
            && worlds::matches_world(game_dir, receipt)
    };
    match serde_json::from_slice(&bytes).ok()? {
        DiskReceipt::Existing(record) => {
            if !belongs_here(&record.current) {
                return None;
            }
            if let Some(next) = record.pending_update {
                if same_slot(&record.current, &next)
                    && belongs_here(&next)
                    && published_bytes_match(game_dir, &next)
                {
                    return Some(next);
                }
            }
            Some(record.current)
        }
        DiskReceipt::PendingInstall { pending_install } => (belongs_here(&pending_install)
            && published_bytes_match(game_dir, &pending_install))
        .then_some(pending_install),
    }
}

fn handle_of(receipt: &ResourceReceipt) -> ResourceHandleRequest {
    ResourceHandleRequest {
        instance_id: receipt.instance_id.clone(),
        receipt_id: receipt.receipt_id.clone(),
    }
}

// The slot ID survives upgrades. A row, project or completed download can
// still describe older bytes even when the new receipt is perfectly valid.
fn require_review(
    current: &ResourceReceipt,
    shown: Option<&ResourceReceipt>,
    writing: bool,
) -> Result<(), CommandError> {
    if let Some(old) = shown {
        if !same_slot(current, old)
            || old.source_id != current.source_id
            || old.project_id != current.project_id
            || old.version_id != current.version_id
            || old.file_id != current.file_id
            || old.sha1 != current.sha1
            || old.size_bytes != current.size_bytes
            || old.installed_unix_ms != current.installed_unix_ms
            || (writing && old.enabled != current.enabled)
        {
            return Err(CommandError::invalid_argument(
                "这份资源已更新或状态已变化。请重新读取已安装资源，核对当前版本。",
            ));
        }
    }
    Ok(())
}

fn same_slot(current: &ResourceReceipt, next: &ResourceReceipt) -> bool {
    current.receipt_id == next.receipt_id
        && current.instance_id == next.instance_id
        && current.relative_path == next.relative_path
        && current.file_name == next.file_name
}

fn placement_paths(game_dir: &Path, proposal: &ResourceReceipt) -> (PathBuf, PathBuf) {
    if proposal.enabled {
        (
            active_path(game_dir, proposal),
            disabled_path(game_dir, proposal),
        )
    } else {
        (
            disabled_path(game_dir, proposal),
            active_path(game_dir, proposal),
        )
    }
}

fn published_bytes_match(game_dir: &Path, proposal: &ResourceReceipt) -> bool {
    let (expected, alternate) = placement_paths(game_dir, proposal);
    if !matches!(std::fs::symlink_metadata(alternate), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return false;
    }
    let (Ok(root), Ok(path)) = (game_dir.canonicalize(), expected.canonicalize()) else {
        return false;
    };
    path.starts_with(root)
        && std::fs::metadata(&path).is_ok_and(|meta| {
            meta.is_file() && (proposal.size_bytes == 0 || meta.len() == proposal.size_bytes)
        })
        && file_sha1(&path).is_some_and(|sha1| sha1.eq_ignore_ascii_case(&proposal.sha1))
}

/// Every receipt of one instance. An unreadable receipt is skipped: it can only
/// make the launcher more conservative (a dependency looks missing), never
/// overwrite a file it does not understand.
pub(crate) fn instance_receipts(
    data_dir: &Path,
    instance_id: &str,
    game_dir: &Path,
) -> Vec<ResourceReceipt> {
    let Ok(entries) = std::fs::read_dir(receipts_dir(data_dir)) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "json")
        })
        .filter_map(|entry| read_receipt(&entry.path(), instance_id, game_dir))
        .collect()
}

pub(crate) fn resource_donor_hints(
    data: &Path,
    roots: &std::collections::BTreeMap<String, PathBuf>,
    wanted: &std::collections::BTreeSet<String>,
) -> std::collections::BTreeMap<String, Vec<(String, PathBuf)>> {
    use std::io::Read as _;
    let mut result = std::collections::BTreeMap::<String, Vec<_>>::new();
    let receipts = receipts_dir(data);
    let Ok(entries) = std::fs::read_dir(&receipts) else {
        return result;
    };
    for path in entries.take(512).flatten().map(|e| e.path()) {
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        let mut bytes = Vec::new();
        if file.take(32769).read_to_end(&mut bytes).is_err() || bytes.len() > 32768 {
            continue;
        }
        // Pending installs are not offered. If a replacement is in progress,
        // the old receipt is a hint only and will miss if the bytes changed.
        let Ok(DiskReceipt::Existing(row)) = serde_json::from_slice(&bytes) else {
            continue;
        };
        let row = row.current;
        if !wanted.contains(&row.sha1)
            || path
                .file_stem()
                .is_none_or(|key| key != row.receipt_id.as_str())
            || row.validate().is_err()
        {
            continue;
        }
        let Some(root) = roots.get(&row.instance_id) else {
            continue;
        };
        let (actual, _) = placement_paths(root, &row);
        if let Ok(relative) = actual.strip_prefix(root) {
            result
                .entry(row.instance_id)
                .or_default()
                .push((row.sha1, relative.to_owned()));
        }
    }
    result
}

#[derive(Clone, Copy)]
pub(crate) enum Placement<'a> {
    New {
        previous: Option<&'a ResourceReceipt>,
    },
    Replace(&'a ResourceReceipt),
}

fn write_pending_install(data_dir: &Path, receipt: &ResourceReceipt) -> Result<(), CommandError> {
    #[derive(Serialize)]
    struct PendingInstall<'a> {
        pending_install: &'a ResourceReceipt,
    }
    let path = receipt_path(data_dir, &receipt.receipt_id);
    match std::fs::read(&path) {
        Ok(bytes) => {
            // A retry can reuse its own abandoned intent, not a different
            // receipt or an unrecognized file with the same name.
            if !matches!(
                serde_json::from_slice::<DiskReceipt>(&bytes),
                Ok(DiskReceipt::PendingInstall { pending_install })
                    if same_slot(&pending_install, receipt)
            ) {
                return Err(CommandError::invalid_argument("资源收据已被其他记录占用。"));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!("无法检查待发布的资源收据：{error}"),
            ))
        }
    }
    persist_receipt(
        data_dir,
        &receipt.receipt_id,
        &PendingInstall {
            pending_install: receipt,
        },
    )
}

/// The caller owns the instance write scope and hands over a verified private
/// file. First record the intent; only the matching live file can settle it.
pub(crate) fn publish_resource(
    data_dir: &Path,
    dirs: &GameDirs,
    placement: Placement<'_>,
    next: &ResourceReceipt,
    staged: Option<tempfile::TempPath>,
) -> Result<(), CommandError> {
    next.validate()?;
    check_slot(dirs, next)?;
    let game_dir = &dirs.root;
    if !valid_receipt_key(&next.receipt_id) {
        return Err(CommandError::invalid_argument("无效的资源收据编号。"));
    }
    let (installed, alternate) = placement_paths(game_dir, next);
    match std::fs::symlink_metadata(&alternate) {
        Ok(_) => {
            return Err(CommandError::invalid_argument(format!(
                "{} 已存在，请先核对资源的启用状态。",
                alternate.display()
            )))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                error.to_string(),
            ))
        }
    }
    let unchanged = matches!(placement,Placement::Replace(previous) if previous.sha1.eq_ignore_ascii_case(&next.sha1));
    if staged.is_none() && !unchanged {
        return Err(CommandError::invalid_argument("缺少已验证的资源文件"));
    }
    let previous = match placement {
        Placement::New { previous } => previous,
        Placement::Replace(previous) => Some(previous),
    };
    if let Some(previous) = previous {
        if !same_slot(previous, next) {
            return Err(CommandError::invalid_argument(
                "资源更新不能改变安装位置或归属。",
            ));
        }
        // Some re-releases have identical bytes. There is no file change to
        // prove in that case; replacing the receipt alone is the commit.
        if matches!(placement, Placement::Replace(_))
            && previous.sha1.eq_ignore_ascii_case(&next.sha1)
        {
            return write_receipt(data_dir, next);
        }
        write_receipt_record(data_dir, previous, Some(next))?;
    } else {
        write_pending_install(data_dir, next)?;
    }
    let staged = staged.expect("new bytes require a stage");
    let put = match placement {
        Placement::New { .. } => ylmcl_storage::atomic::publish_new_path(staged, &installed)
            .map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!(
                        "无法安装 {}，不会覆盖现有文件：{}",
                        installed.display(),
                        error
                    ),
                )
            }),
        Placement::Replace(_) => ylmcl_storage::atomic::publish_staged_blocking(staged, &installed)
            .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string())),
    };
    let settled = match (&put, previous) {
        (Ok(()), _) => write_receipt(data_dir, next),
        (Err(_), Some(previous)) => write_receipt(data_dir, previous),
        (Err(_), None) => std::fs::remove_file(receipt_path(data_dir, &next.receipt_id))
            .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string())),
    };
    // Compaction is not the commit point; the intent plus the live file can
    // still prove the placement if this follow-up write fails.
    if let Err(error) = settled {
        ylmcl_storage::diagnostic!(
            "resource receipt {} not compacted: {error}",
            next.receipt_id
        );
    }
    put
}

fn file_sha1(path: &Path) -> Option<String> {
    ylmcl_storage::sha1_file_blocking(path).ok()
}

fn download_error(error: ylmcl_download::DownloadError) -> CommandError {
    let text = error.to_string();
    let reason = match &error {
        ylmcl_download::DownloadError::Storage(
            ylmcl_storage::StorageError::ChecksumMismatch { .. }
            | ylmcl_storage::StorageError::SizeMismatch { .. },
        ) => AcquisitionFailureReason::ChecksumMismatch,
        ylmcl_download::DownloadError::Storage(_) => {
            return crate::download_problem::download(
                CommandError::new(ErrorCode::InstallFailed, text),
                &error,
            )
        }
        ylmcl_download::DownloadError::Cancelled { .. } => {
            return CommandError::new(ErrorCode::Cancelled, text)
        }
        ylmcl_download::DownloadError::Status {
            status: 403 | 429, ..
        } => AcquisitionFailureReason::SourceRestricted,
        _ => AcquisitionFailureReason::CatalogUnavailable,
    };
    crate::download_problem::download(
        ylmcl_contract::AcquisitionError::new(reason, text).to_command_error(),
        &error,
    )
}

impl AppService {
    /// Install one concrete file into one instance and record what was written.
    pub fn resource_install_name(
        original: &str,
        label: Option<&ylmcl_contract::ResourceFileLabel>,
        data_pack: bool,
    ) -> Result<String, CommandError> {
        let mut original = resource_source::safe_file_name(original)?;
        if data_pack && original.to_ascii_lowercase().ends_with(".jar") {
            original.truncate(original.len() - 4);
            original.push_str(".zip");
        }
        let Some(label) = label else {
            return Ok(original);
        };
        let room = 240usize.saturating_sub(original.len() + 3);
        let mut text = String::new();
        for c in label.title.trim().chars().take(48) {
            let c = if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                || c.is_control()
            {
                '·'
            } else {
                c
            };
            if text.len() + c.len_utf8() > room {
                break;
            }
            text.push(c);
        }
        if text.trim().is_empty() {
            return Ok(original);
        }
        let tagged = if label.suffix {
            let (stem, ext) = original.rsplit_once('.').unwrap_or((&original, ""));
            if ext.is_empty() {
                format!("{stem} [{text}]")
            } else {
                format!("{stem} [{text}].{ext}")
            }
        } else {
            format!("[{text}] {original}")
        };
        resource_source::safe_file_name(&tagged)
    }

    pub async fn install_resource(
        &self,
        request: ResourceInstallRequest,
    ) -> Result<ResourceInstallResponse, CommandError> {
        let task = self.start_download(ylmcl_contract::DownloadRecipe::Resource(request))?;
        self.download_result(&task.task_id).await
    }

    pub(crate) async fn run_resource_install(
        &self,
        job: &crate::job::Job,
        request: ResourceInstallRequest,
    ) -> Result<ResourceInstallResponse, CommandError> {
        request.validate()?;
        let data_dir = self.require_data_dir()?.to_path_buf();
        let instance = self.instance(&request.instance_id)?;
        // The successful game install owns the final loader/isolation path.
        // Writing earlier can strand files under a provisional version id.
        if !instance.installed {
            return Err(CommandError::invalid_argument(
                "complete this instance's game installation before adding resources",
            ));
        }
        if instance.game_version() != Some(request.game_version.as_str()) {
            return Err(CommandError::invalid_argument(
                "the instance version changed; refresh its resources",
            ));
        }
        if matches!(
            request.target,
            None | Some(ResourceInstallTarget::Mods { .. })
        ) {
            let loader =
                crate::source::loader_component(&instance.components)?.ok_or_else(|| {
                    CommandError::invalid_argument(
                        "install a mod loader in this instance before adding mods",
                    )
                })?;
            if request.loader.as_deref() != Some(loader.id.as_str()) {
                return Err(CommandError::invalid_argument(
                    "the selected file loader does not match this instance",
                ));
            }
        }
        let game_dir = instance.game_dir;
        // One writer per game directory: an install job or a running instance
        // must not race a resource write.
        let scope = runtime::SessionScope::for_game_dir(&game_dir);
        let owner = runtime::BusyOwner::Config("resource-install".to_string());
        let guard = runtime::GameWriteGuard::acquire(&self.coordination, scope, owner)?;
        self.install_resource_locked(job, &data_dir, &guard, request)
            .await
    }

    pub(crate) async fn resolve_resource_install_file(
        &self,
        request: &ResourceInstallRequest,
        category: AcquisitionCategory,
    ) -> Result<resource_source::ResolvedFile, CommandError> {
        let resolved = match request.source {
            ResourceSource::Modrinth => {
                let mut file = resource_source::resolve_file(
                    &self.client,
                    &self.config,
                    &request.project_id,
                    &request.game_version,
                    request.loader.as_deref(),
                    &request.file_id,
                )
                .await?;
                file.project_icon = resource_source::validate_project_category(
                    &self.client,
                    &self.config,
                    &request.project_id,
                    category,
                    &file.loaders,
                )
                .await?;
                file
            }
            ResourceSource::CurseForge => {
                self.curseforge()?
                    .resolve(
                        category,
                        &request.project_id,
                        &request.file_id,
                        Some((&request.game_version, request.loader.as_deref())),
                    )
                    .await?
            }
        };
        if let Some(expected) = &request.expected_sha1 {
            if !expected.eq_ignore_ascii_case(&resolved.sha1) {
                return Err(ylmcl_contract::AcquisitionError::new(
                    AcquisitionFailureReason::TargetChanged,
                    format!(
                        "the source now serves {} for file {}; re-resolve the file before installing",
                        resolved.sha1, request.file_id
                    ),
                )
                .to_command_error());
            }
        }
        Ok(resolved)
    }

    pub(crate) async fn stage_resource_file(
        &self,
        job: &crate::job::Job,
        resolved: &resource_source::ResolvedFile,
        resume_for: &Path,
    ) -> Result<tempfile::TempPath, CommandError> {
        let spec = DownloadSpec::new(
            [resolved.url.as_str()],
            resolved.sha1.clone(),
            (resolved.size > 0).then_some(resolved.size),
        );
        job.checkpoint().await?;
        let parent = resume_for.parent().ok_or_else(|| {
            CommandError::invalid_argument("resource destination has no directory")
        })?;
        let staging = tempfile::Builder::new()
            .prefix(".ylmcl-resource-")
            .suffix(".staged")
            .tempfile_in(parent)
            .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))?
            .into_temp_path();
        let (sender, mut progress) = ylmcl_download::download_progress_channel();
        let name = resume_for
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut last_report = std::time::Instant::now() - std::time::Duration::from_secs(1);
        {
            let transfer = self.transfer_file(
                Some(job),
                &spec,
                staging.as_ref(),
                Some(resume_for),
                DownloadOptions {
                    cancel: Some(job.cancel.clone()),
                    progress_observer: Some(sender),
                    ..Default::default()
                },
            );
            tokio::pin!(transfer);
            loop {
                tokio::select! {
                    result = &mut transfer => { result?; break; }
                    Some(update) = progress.recv() => {
                        if last_report.elapsed().as_millis() >= 200 {
                            job.import_update(&ylmcl_contract::PackImportUpdate::DownloadingArchive { name: name.clone(), downloaded: update.downloaded, total: update.total });
                            last_report = std::time::Instant::now();
                        }
                    }
                }
            }
        }
        job.import_update(&PackImportUpdate::InstallingResource);
        Ok(staging)
    }

    pub(crate) async fn transfer_sha1_file(
        &self,
        job: Option<&crate::job::Job>,
        spec: &DownloadSpec,
        destination: &Path,
        options: DownloadOptions,
    ) -> Result<(), CommandError> {
        self.transfer_file(job, spec, destination, None, options)
            .await
    }

    async fn transfer_file(
        &self,
        job: Option<&crate::job::Job>,
        spec: &DownloadSpec,
        destination: &Path,
        resume_for: Option<&Path>,
        mut options: DownloadOptions,
    ) -> Result<(), CommandError> {
        let download = self.file_downloader(job)?;
        let cache = self.configured_file_cache(job)?;
        if spec.checksum.can_identify_installed_material() {
            options.installed_artifacts = self
                .installed_artifact_sources(
                    [spec.checksum.clone()],
                    cache.as_deref(),
                    None,
                    destination,
                )
                .await;
        }
        let result = if let Some(cache) = cache {
            download
                .copy_cached(
                    &cache,
                    spec,
                    destination,
                    options,
                    self.config.cache_lock_timeout,
                    self.config.keep_resumable_parts,
                )
                .await
        } else {
            match resume_for {
                Some(logical_target) => {
                    download
                        .download_to_stage(spec, destination, logical_target, options)
                        .await
                }
                None => download.download(spec, destination, options).await,
            }
            .map(|_| ())
        };
        result.map_err(download_error)
    }

    async fn install_resource_locked(
        &self,
        job: &crate::job::Job,
        data_dir: &Path,
        guard: &runtime::GameWriteGuard,
        mut request: ResourceInstallRequest,
    ) -> Result<ResourceInstallResponse, CommandError> {
        let target = request
            .target
            .take()
            .unwrap_or_else(|| ResourceInstallTarget::Mods {
                instance_id: request.instance_id.clone(),
            });
        let resolved = job
            .metadata(|| self.resolve_resource_install_file(&request, target.category()))
            .await?;

        let mut file_name = Self::resource_install_name(
            &resolved.file_name,
            request.file_label.as_ref(),
            matches!(target, ResourceInstallTarget::DataPacks { .. }),
        )?;
        let dirs = crate::game_files::GameDirs::for_write(data_dir, &request.instance_id, guard)?;
        let game_dir = dirs.root.as_path();
        let dir = dirs.checked_path(Path::new(&target.relative_dir()))?;
        let relative_dir = dir
            .strip_prefix(game_dir)
            .map_err(|_| CommandError::invalid_argument("游戏目录已变化。"))?
            .to_string_lossy()
            .replace('\\', "/");
        let world = if matches!(target, ResourceInstallTarget::DataPacks { .. }) {
            WorldWrite::begin(&dirs, &target, job.data_pack_world())?
        } else {
            None
        };
        std::fs::create_dir_all(&dir).map_err(|error| {
            crate::download_problem::io_error(
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("cannot prepare {}: {error}", dir.display()),
                ),
                &error,
            )
        })?;
        let before =
            location(&dir).ok_or_else(|| CommandError::invalid_argument("无法核对资源目录。"))?;
        let source_id = request.source.id();
        let receipts = instance_receipts(data_dir, &request.instance_id, game_dir);
        let existing = receipts.iter().find(|receipt| {
            receipt.source_id == source_id
                && receipt.file_id == request.file_id
                && Path::new(&receipt.relative_path).parent() == Some(Path::new(&relative_dir))
        });
        if let Some(receipt) = existing {
            check_slot(&dirs, receipt)?;
            file_name.clone_from(&receipt.file_name);
        }
        let relative_path = format!("{relative_dir}/{file_name}");
        let destination = dir.join(&file_name);

        let disabled_destination = game_dir.join(format!("{relative_path}.disabled"));
        let enabled = observe_resource_slot(&destination, &disabled_destination)?;
        let candidate = DependencySubject {
            source_id,
            project_id: &request.project_id,
            version_id: &resolved.version_id,
            file_id: &request.file_id,
            relative_path: &relative_path,
            dependencies: &resolved.dependencies,
        };
        let assessment = assess_dependency_transition(
            game_dir,
            &receipts,
            existing.filter(|_| enabled == Some(true)),
            Some(candidate),
        );
        if let Some(problem) = assessment.blocking {
            return Err(problem);
        }
        let dependencies = assessment.dependencies;

        // The same bytes already installed: report the receipt instead of
        // downloading again, but only when the file on disk is still those bytes.
        if let Some(receipt) = existing {
            if receipt.enabled
                && enabled == Some(true)
                && receipt.sha1.eq_ignore_ascii_case(&resolved.sha1)
                && file_sha1(&destination)
                    .is_some_and(|sha1| sha1.eq_ignore_ascii_case(&resolved.sha1))
            {
                compact_recovered_receipt(data_dir, receipt);
                return Ok(ResourceInstallResponse {
                    instance_id: request.instance_id,
                    receipt: receipt.clone(),
                    reused: true,
                    dependencies,
                });
            }
        }
        match enabled {
            Some(false) => {
                return Err(CommandError::invalid_argument(
                    "this file name is already present as a disabled file; enable or remove it from installed content",
                ).with_problem(CommandProblem::DisabledResource));
            }
            Some(true) => {
                return Err(CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("{file_name} already exists and is not managed by this receipt or has changed"),
                ).with_problem(CommandProblem::ResourceConflict { file_name, location: before }));
            }
            None => {}
        }

        let staging = self
            .stage_resource_file(job, &resolved, &destination)
            .await?;

        let previous = receipts
            .iter()
            .find(|receipt| receipt.relative_path == relative_path);
        let receipt = ResourceReceipt {
            receipt_id: previous
                .map(|receipt| receipt.receipt_id.clone())
                .or_else(|| {
                    world
                        .as_ref()
                        .map(|bound| bound.world().receipt_id(&relative_path))
                })
                .unwrap_or_else(|| {
                    sha1_hex(format!("{}:{relative_path}", request.instance_id).as_bytes())
                }),
            instance_id: request.instance_id.clone(),
            source_id: source_id.to_string(),
            project_icon_url: resolved.project_icon,
            project_id: request.project_id,
            version_id: request.file_id.clone(),
            file_id: request.file_id,
            file_name,
            relative_path,
            sha1: resolved.sha1,
            size_bytes: resolved.size,
            game_version: request.game_version,
            loader: request.loader,
            enabled: true,
            dependencies: resolved.dependencies,
            installed_unix_ms: crate::unix_ms(),
        };
        receipt.validate()?;
        job.admit_publication().await?;
        let current = GameDirs::for_write(data_dir, &request.instance_id, guard)?;
        if let Some(world) = &world {
            world.recheck(&current)?;
        }
        if current.writable != dirs.writable || location(&dir).as_ref() != Some(&before) {
            return Err(CommandError::invalid_argument(
                "下载期间资源目录已变化，未安装。",
            ));
        }
        publish_resource(
            data_dir,
            &current,
            Placement::New { previous },
            &receipt,
            Some(staging),
        )?;
        Ok(ResourceInstallResponse {
            instance_id: receipt.instance_id.clone(),
            receipt,
            reused: false,
            dependencies,
        })
    }
}

/// A platform declaration describes a source-specific project and, optionally,
/// an exact release identifier. It does not identify a loader Mod ID.
#[derive(Clone, Copy)]
pub(crate) struct DependencySubject<'a> {
    pub source_id: &'a str,
    pub project_id: &'a str,
    pub version_id: &'a str,
    pub file_id: &'a str,
    pub relative_path: &'a str,
    pub dependencies: &'a [ResourceDependency],
}

impl<'a> From<&'a ResourceReceipt> for DependencySubject<'a> {
    fn from(receipt: &'a ResourceReceipt) -> Self {
        Self {
            source_id: &receipt.source_id,
            project_id: &receipt.project_id,
            version_id: &receipt.version_id,
            file_id: &receipt.file_id,
            relative_path: &receipt.relative_path,
            dependencies: &receipt.dependencies,
        }
    }
}

impl<'a> DependencySubject<'a> {
    pub(crate) fn satisfies(&self, source: &str, rule: &ResourceDependency) -> bool {
        self.source_id == source
            && (rule.project_id.is_some() || rule.file_id.is_some())
            && rule
                .project_id
                .as_deref()
                .is_none_or(|project| self.project_id == project)
            && rule.file_id.as_deref().is_none_or(|id| self.pin_id() == id)
    }

    pub(crate) fn pin_id(&self) -> &'a str {
        // Modrinth's dependency field is version_id, not a JAR/loader id.
        // Providers with file-level pins refer to the concrete file id.
        if self.source_id == "modrinth-v2" {
            self.version_id
        } else {
            self.file_id
        }
    }

    fn parent(&self) -> Option<&Path> {
        Path::new(self.relative_path).parent()
    }

    fn is_mod(&self) -> bool {
        self.parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name.eq_ignore_ascii_case("mods"))
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct DependencyWarning {
    pub(crate) dependent_path: String,
    pub(crate) message: String,
}

#[derive(Default)]
pub(crate) struct DependencyAssessment {
    pub dependencies: Vec<DependencyReport>,
    pub blocking: Option<CommandError>,
    pub unverified: bool,
    pub warnings: Vec<DependencyWarning>,
}

/// Evaluate only constraints affected by a single placement transition.
/// Existing unrelated missing dependencies do not veto an otherwise safe
/// operation. The same pinned predicate is used in both directions.
pub(crate) fn assess_dependency_transition(
    game_dir: &Path,
    receipts: &[ResourceReceipt],
    before: Option<&ResourceReceipt>,
    after: Option<DependencySubject<'_>>,
) -> DependencyAssessment {
    assess_observed_transition(receipts.iter(), before, after, |receipt| {
        dependency_artifact_present(game_dir, receipt)
    })
}

/// Uses the same platform rules with a caller's operation-scoped evidence.
/// The observer returns a verified active body, an unverified body, or absent.
pub(crate) fn assess_observed_transition<'a>(
    receipts: impl IntoIterator<Item = &'a ResourceReceipt>,
    before: Option<&ResourceReceipt>,
    after: Option<DependencySubject<'_>>,
    mut observe_active: impl FnMut(&ResourceReceipt) -> Option<bool>,
) -> DependencyAssessment {
    let prior = before.map(DependencySubject::from);
    let owner = after
        .or(prior)
        .expect("a dependency transition has a changed file");
    let mut unverified = Vec::new();
    let mut peers = Vec::new();
    let relevant = receipts
        .into_iter()
        .filter(|r| {
            before.is_none_or(|old| old.receipt_id != r.receipt_id)
                && after.is_none_or(|new| !r.relative_path.eq_ignore_ascii_case(new.relative_path))
                && r.source_id == owner.source_id
                && (!owner.is_mod() || DependencySubject::from(*r).parent() == owner.parent())
        })
        .filter(|r| {
            let peer = DependencySubject::from(*r);
            peer.project_id == owner.project_id
                || after.is_some_and(|new| {
                    new.dependencies.iter().any(|rule| {
                        rule.kind != DependencyKind::Embedded && peer.satisfies(new.source_id, rule)
                    })
                })
                || peer.dependencies.iter().any(|rule| match rule.kind {
                    DependencyKind::Required => {
                        prior.is_some_and(|old| old.satisfies(peer.source_id, rule))
                    }
                    DependencyKind::Incompatible => {
                        after.is_some_and(|new| new.satisfies(peer.source_id, rule))
                    }
                    _ => false,
                })
        });
    // A receipt is a source claim, not proof that today's file still has the
    // same bytes. A replacement must not become compatibility evidence.
    for receipt in relevant {
        match observe_active(receipt) {
            Some(true) => peers.push(DependencySubject::from(receipt)),
            Some(false) => unverified.push(DependencySubject::from(receipt)),
            None => {}
        }
    }
    peers.sort_unstable_by_key(|p| (p.project_id, p.file_id, p.relative_path));

    let mut assessment = DependencyAssessment {
        unverified: !unverified.is_empty(),
        ..DependencyAssessment::default()
    };
    let mut block = |reason, message: String| {
        assessment.blocking.get_or_insert_with(|| {
            ylmcl_contract::AcquisitionError::new(reason, message).to_command_error()
        });
    };
    let target_label = |rule: &ResourceDependency| match (&rule.project_id, &rule.file_id) {
        (Some(project), Some(pin)) => format!("{project}（发行版 {pin}）"),
        (None, Some(pin)) => format!("发行版 {pin}"),
        (Some(project), None) => project.clone(),
        (None, None) => "未识别的发行文件".into(),
    };
    if let Some(new) = after {
        for rule in new.dependencies {
            let found = peers.iter().any(|peer| peer.satisfies(new.source_id, rule));
            let state = match (rule.kind, found) {
                (DependencyKind::Embedded, _) => DependencyState::Installed,
                (DependencyKind::Incompatible, true) => {
                    block(
                        AcquisitionFailureReason::DependencyConflict,
                        format!(
                            "{} declares {} incompatible; disable the conflicting release first",
                            new.project_id,
                            target_label(rule)
                        ),
                    );
                    DependencyState::Incompatible
                }
                (DependencyKind::Required, false) => {
                    block(
                        AcquisitionFailureReason::DependencyMissing,
                        if unverified
                            .iter()
                            .any(|peer| peer.satisfies(new.source_id, rule))
                        {
                            format!("{} requires {}; a local candidate exists but no matching source receipt could be verified",
                                new.project_id, target_label(rule))
                        } else {
                            format!("{} requires {}; no enabled file with a matching source receipt was verified",
                                new.project_id, target_label(rule))
                        },
                    );
                    DependencyState::Missing
                }
                (_, true) => DependencyState::Installed,
                (_, false) => DependencyState::Missing,
            };
            let state = if state == DependencyState::Missing
                && unverified
                    .iter()
                    .any(|peer| peer.satisfies(new.source_id, rule))
            {
                DependencyState::Unverified
            } else {
                state
            };
            assessment.dependencies.push(DependencyReport {
                project_id: rule.project_id.clone(),
                file_id: rule.file_id.clone(),
                kind: rule.kind,
                state,
            });
        }
        for peer in &peers {
            if new.is_mod() && peer.project_id == new.project_id && peer.file_id != new.file_id {
                block(
                    AcquisitionFailureReason::DependencyConflict,
                    format!("{} already has a different active release ({}); disable it before selecting {}",
                        new.project_id, peer.file_id, new.file_id),
                );
            }
            for rule in peer
                .dependencies
                .iter()
                .filter(|r| r.kind == DependencyKind::Incompatible)
            {
                if new.satisfies(peer.source_id, rule) {
                    block(
                        AcquisitionFailureReason::DependencyConflict,
                        format!("{} ({}) declares {} incompatible; disable the conflicting release first",
                            peer.project_id, peer.file_id, target_label(rule)),
                    );
                }
            }
        }
    }
    if let Some(old) = prior {
        let mut verified_old = None;
        for dependent in &peers {
            for rule in dependent
                .dependencies
                .iter()
                .filter(|r| r.kind == DependencyKind::Required)
            {
                if old.satisfies(dependent.source_id, rule)
                    && !after.is_some_and(|new| new.satisfies(dependent.source_id, rule))
                    && !peers.iter().any(|r| r.satisfies(dependent.source_id, rule))
                {
                    if *verified_old.get_or_insert_with(|| {
                        before.is_some_and(|receipt| observe_active(receipt) == Some(true))
                    }) {
                        block(
                            AcquisitionFailureReason::DependencyMissing,
                            format!("{} is required by {} ({}); disable the dependent or provide a matching release first",
                                target_label(rule), dependent.project_id, dependent.pin_id()),
                        );
                    } else {
                        assessment.unverified = true;
                    }
                }
            }
        }
        for dependent in &unverified {
            for rule in dependent
                .dependencies
                .iter()
                .filter(|r| r.kind == DependencyKind::Required)
            {
                if old.satisfies(dependent.source_id, rule)
                    && !after.is_some_and(|new| new.satisfies(dependent.source_id, rule))
                    && !peers.iter().any(|r| r.satisfies(dependent.source_id, rule))
                    && *verified_old.get_or_insert_with(|| {
                        before.is_some_and(|r| observe_active(r) == Some(true))
                    })
                {
                    assessment.warnings.push(DependencyWarning {
                        dependent_path: dependent.relative_path.into(),
                        message: format!(
                            "「{}」的原发行版声明需要 {}，但其本地文件已修改或无法用来源收据核验，不能确认该依赖是否仍然成立。",
                            dependent.relative_path, target_label(rule)
                        ),
                    });
                }
            }
        }
        assessment.warnings.sort();
        assessment.warnings.dedup();
    }
    assessment
}

/// A disabled/absent path is not active; a present path with unverifiable
/// bytes must not be confused with a different confirmed project or release.
fn dependency_artifact_present(game_dir: &Path, receipt: &ResourceReceipt) -> Option<bool> {
    verify_receipted_artifact(&active_path(game_dir, receipt), receipt)
}

fn verify_receipted_artifact(path: &Path, receipt: &ResourceReceipt) -> Option<bool> {
    match path.symlink_metadata() {
        Ok(meta) => Some(
            meta.is_file()
                && (receipt.size_bytes == 0 || meta.len() == receipt.size_bytes)
                && file_sha1(path).is_some_and(|sha| sha.eq_ignore_ascii_case(&receipt.sha1)),
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some(false),
    }
}

/// The receipt only stores a relative path whose validity is checked when read.
fn active_path(game_dir: &Path, receipt: &ResourceReceipt) -> PathBuf {
    game_dir.join(&receipt.relative_path)
}

fn disabled_path(game_dir: &Path, receipt: &ResourceReceipt) -> PathBuf {
    game_dir.join(format!("{}.disabled", receipt.relative_path))
}

/// The only legal file placements: an ordinary active file, an ordinary
/// disabled file, or neither. An ambiguous or unreadable path is not a no-op.
pub(crate) fn observe_resource_slot(
    active: &Path,
    disabled: &Path,
) -> Result<Option<bool>, CommandError> {
    let present = |path: &Path| match path.symlink_metadata() {
        Ok(meta) if meta.is_file() && !crate::player::is_link(&meta) => Ok(true),
        Ok(_) => Err(CommandError::invalid_argument(format!(
            "{} 不是普通文件，未修改资源。",
            path.display()
        ))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(CommandError::new(
            ErrorCode::InstallFailed,
            format!("无法核对 {}：{e}", path.display()),
        )),
    };
    match (present(active)?, present(disabled)?) {
        (true, true) => Err(CommandError::invalid_argument(format!(
            "{} 同时存在启用和停用副本。未修改文件；请先核对并移走不需要的副本。",
            active.file_name().unwrap_or_default().to_string_lossy(),
        ))),
        (true, false) => Ok(Some(true)),
        (false, true) => Ok(Some(false)),
        (false, false) => Ok(None),
    }
}

pub(crate) fn set_resource_slot(
    active: &Path,
    disabled: &Path,
    observed: bool,
    enabled: bool,
) -> Result<(), CommandError> {
    if observed != enabled {
        let (from, to) = if enabled {
            (disabled, active)
        } else {
            (active, disabled)
        };
        ylmcl_storage::atomic::rename_noclobber_blocking(from, to).map_err(|e| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("无法移动 {} 到 {}：{e}", from.display(), to.display()),
            )
        })?;
    }
    if observe_resource_slot(active, disabled)? != Some(enabled) {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            "文件位置已变化，未确认启用状态。请刷新后检查。",
        ));
    }
    Ok(())
}

/// Change the directory entry and its receipt using the existing reversible
/// write protocol. Dependency authorization is supplied before this step.
pub(crate) fn apply_receipted_slot(
    data_dir: &Path,
    active: &Path,
    disabled: &Path,
    observed: bool,
    enabled: bool,
    receipt: &mut ResourceReceipt,
) -> Result<(), CommandError> {
    set_resource_slot(active, disabled, observed, enabled)?;
    if receipt.enabled != enabled {
        let mut next = receipt.clone();
        next.enabled = enabled;
        if let Err(error) = write_receipt(data_dir, &next) {
            if observed != enabled {
                let (from, to) = if observed {
                    (disabled, active)
                } else {
                    (active, disabled)
                };
                ylmcl_storage::atomic::rename_noclobber_blocking(from, to).map_err(|rollback| {
                    CommandError::new(
                        ErrorCode::InstallFailed,
                        format!("{}; cannot restore file name: {rollback}", error.message),
                    )
                })?;
            }
            return Err(error);
        }
        *receipt = next;
    }
    Ok(())
}

fn ensure_not_required(
    data_dir: &Path,
    game_dir: &Path,
    receipt: &ResourceReceipt,
) -> Result<Vec<String>, CommandError> {
    if !active_path(game_dir, receipt)
        .symlink_metadata()
        .is_ok_and(|m| m.is_file())
    {
        return Ok(Vec::new());
    }
    let receipts = instance_receipts(data_dir, &receipt.instance_id, game_dir);
    let assessment = assess_dependency_transition(game_dir, &receipts, Some(receipt), None);
    assessment.blocking.map_or_else(
        || Ok(assessment.warnings.into_iter().map(|w| w.message).collect()),
        Err,
    )
}

impl AppService {
    /// Directory ids from this instance's actual saves folder, ready for the UI.
    pub fn list_resource_worlds(&self, instance_id: &str) -> Result<Vec<String>, CommandError> {
        Ok(self
            .review_resource_worlds(instance_id)?
            .into_iter()
            .map(|w| w.folder().to_owned())
            .collect())
    }

    pub fn review_resource_worlds(
        &self,
        instance_id: &str,
    ) -> Result<Vec<DataPackWorld>, CommandError> {
        let dirs = GameDirs::load(self.require_data_dir()?, instance_id)?;
        let saves = dirs.checked_path(Path::new("saves"))?;
        let entries = match std::fs::read_dir(saves) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("cannot list worlds: {error}"),
                ))
            }
        };
        let mut worlds = Vec::new();
        for entry in entries {
            let entry = entry
                .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if let Ok(world) = DataPackWorld::observe(&dirs, instance_id, &name) {
                if world.has_level() {
                    worlds.push(world);
                }
            }
        }
        worlds.sort_unstable_by(|a, b| a.folder().cmp(b.folder()));
        Ok(worlds)
    }

    /// Every file this launcher installed into one instance.
    pub fn list_installed_resources(
        &self,
        instance_id: &str,
    ) -> Result<ResourceInstalledResponse, CommandError> {
        let data_dir = self.require_data_dir()?;
        let instance = self.instance(instance_id)?;
        let mut receipts = instance_receipts(data_dir, instance_id, &instance.game_dir);
        receipts.sort_by(|left, right| {
            left.project_id
                .cmp(&right.project_id)
                .then(left.file_name.cmp(&right.file_name))
        });
        Ok(ResourceInstalledResponse {
            instance_id: instance_id.to_string(),
            receipts,
            dependency_warnings: Vec::new(),
        })
    }

    pub fn check_resource_file(
        &self,
        request: ResourceHandleRequest,
    ) -> Result<ylmcl_contract::ResourceFileCheck, CommandError> {
        self.check_resource_at(request, None)
    }

    pub fn check_reviewed_resource(
        &self,
        shown: &ResourceReceipt,
    ) -> Result<ylmcl_contract::ResourceFileCheck, CommandError> {
        self.check_resource_at(handle_of(shown), Some(shown))
    }

    fn check_resource_at(
        &self,
        request: ResourceHandleRequest,
        shown: Option<&ResourceReceipt>,
    ) -> Result<ylmcl_contract::ResourceFileCheck, CommandError> {
        use ylmcl_contract::ResourceFileCheck as Check;
        request.validate()?;
        let data = self.require_data_dir()?;
        let instance = self.instance(&request.instance_id)?;
        let receipt = read_receipt(
            &receipt_path(data, &request.receipt_id),
            &request.instance_id,
            &instance.game_dir,
        )
        .filter(|r| r.receipt_id == request.receipt_id)
        .ok_or_else(|| CommandError::invalid_argument("在目标实例中找不到可读取的安装收据。"))?;
        require_review(&receipt, shown, false)?;
        let active = active_path(&instance.game_dir, &receipt);
        let disabled = disabled_path(&instance.game_dir, &receipt);
        let (expected, alternate) = if receipt.enabled {
            (active, disabled)
        } else {
            (disabled, active)
        };
        let io = |e: std::io::Error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("无法核对本地资源文件：{e}"),
            )
        };
        if alternate.try_exists().map_err(io)? {
            return Ok(Check::PlacementMismatch);
        }
        let resolved = match expected.canonicalize() {
            Ok(p) => p,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Check::Missing),
            Err(e) => return Err(io(e)),
        };
        if !resolved.starts_with(instance.game_dir.canonicalize().map_err(io)?) {
            return Err(CommandError::invalid_argument(
                "资源文件位于实例目录之外，未读取。",
            ));
        }
        let meta = std::fs::metadata(&resolved).map_err(io)?;
        if !meta.is_file() || meta.len() != receipt.size_bytes {
            return Ok(Check::Modified);
        }
        let sha = ylmcl_storage::sha1_file_blocking(&resolved).map_err(|e| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("无法读取资源以核对摘要：{e}"),
            )
        })?;
        Ok(if sha.eq_ignore_ascii_case(&receipt.sha1) {
            Check::Verified
        } else {
            Check::Modified
        })
    }

    /// Remove one managed file and its receipt. A file whose bytes no longer
    /// match the receipt is left in place: it is the player's file now.
    pub fn remove_resource(
        &self,
        request: ResourceHandleRequest,
    ) -> Result<ResourceInstalledResponse, CommandError> {
        let warnings = self.remove_resource_at(&request, None)?;
        let mut result = self.list_installed_resources(&request.instance_id)?;
        result.dependency_warnings = warnings;
        Ok(result)
    }

    /// The UI reloads its own list. Do not turn a failed second read into
    /// a claim that deletion failed after the file was already removed.
    pub fn remove_reviewed_resource(
        &self,
        shown: &ResourceReceipt,
    ) -> Result<Vec<String>, CommandError> {
        self.remove_resource_at(&handle_of(shown), Some(shown))
    }

    fn remove_resource_at(
        &self,
        request: &ResourceHandleRequest,
        shown: Option<&ResourceReceipt>,
    ) -> Result<Vec<String>, CommandError> {
        request.validate()?;
        let instance = self.instance(&request.instance_id)?;
        let scope = runtime::SessionScope::for_game_dir(&instance.game_dir);
        let owner = runtime::BusyOwner::Config("resource-remove".to_string());
        let guard = runtime::GameWriteGuard::acquire(&self.coordination, scope, owner)?;
        self.remove_resource_locked(request, &guard, None, shown)
    }

    pub(crate) fn remove_resource_locked(
        &self,
        request: &ResourceHandleRequest,
        guard: &runtime::GameWriteGuard,
        confirmed: Option<(&Path, ylmcl_storage::deployment::Identity, &str)>,
        shown: Option<&ResourceReceipt>,
    ) -> Result<Vec<String>, CommandError> {
        request.validate()?;
        let data_dir = self.require_data_dir()?;
        let dirs = crate::game_files::GameDirs::for_write(data_dir, &request.instance_id, guard)?;
        let path = receipt_path(data_dir, &request.receipt_id);
        let receipt = read_receipt(&path, &request.instance_id, &dirs.root).ok_or_else(|| {
            CommandError::invalid_argument(format!(
                "no managed resource with receipt {} in this data directory",
                request.receipt_id
            ))
        })?;
        check_slot(&dirs, &receipt)?;
        require_review(&receipt, shown, true)?;
        let world = worlds::guard_receipt(&dirs, &receipt)?;
        let warnings = ensure_not_required(data_dir, &dirs.root, &receipt)?;

        let storage = |path: &Path, action: &str, error: std::io::Error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot {action} {}: {error}", path.display()),
            )
        };
        let root = dirs
            .root
            .canonicalize()
            .map_err(|e| storage(&dirs.root, "resolve", e))?;
        let mut removable = Vec::with_capacity(2);
        // A conflicting second location must not cause the first file to be
        // removed before this operation has even proved which bytes are ours.
        for candidate in [
            active_path(&dirs.root, &receipt),
            disabled_path(&dirs.root, &receipt),
        ] {
            let meta = match std::fs::symlink_metadata(&candidate) {
                Ok(meta) => meta,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(storage(&candidate, "inspect", error)),
            };
            let matches_receipt = || {
                if let Some((path, _, sha1)) = confirmed {
                    candidate == path && sha1.eq_ignore_ascii_case(&receipt.sha1)
                } else {
                    file_sha1(&candidate)
                        .is_some_and(|sha1| sha1.eq_ignore_ascii_case(&receipt.sha1))
                }
            };
            // Do not open an untrusted path to hash it before checking its
            // type and confinement, even on the unconfirmed receipt route.
            if !meta.is_file()
                || !candidate
                    .canonicalize()
                    .is_ok_and(|path| path.starts_with(&root))
                || !matches_receipt()
            {
                return Err(CommandError::new(
                    ErrorCode::InstallFailed,
                    format!(
                        "{} no longer matches the receipt; leaving it in place",
                        candidate.display()
                    ),
                ));
            }
            removable.push(candidate);
        }
        if removable.len() > 1 {
            return Err(CommandError::invalid_argument(
                "此资源同时存在启用和停用副本；未删除。请先核对并移走不需要的副本。",
            ));
        }
        if let Some((path, id, _)) = confirmed {
            if removable.len() != 1 {
                return Err(CommandError::invalid_argument(
                    "Mod 文件位置已变化，未删除。请重新检查。",
                ));
            }
            crate::mods::require_mod_removal_identity(path, id)?;
        }
        if let Some(guard) = &world {
            guard.recheck(&dirs)?;
        }
        for candidate in removable {
            std::fs::remove_file(&candidate).map_err(|e| storage(&candidate, "remove", e))?;
        }
        std::fs::remove_file(&path).map_err(|e| storage(&path, "remove receipt", e))?;
        Ok(warnings)
    }

    /// Keep a file on disk but take it out of (or back into) the active set.
    pub fn set_resource_enabled(
        &self,
        request: ResourceSetEnabledRequest,
    ) -> Result<ResourceToggleOutcome, CommandError> {
        self.set_resource_at(request, None)
    }

    pub fn toggle_reviewed_resource(
        &self,
        shown: &ResourceReceipt,
    ) -> Result<ResourceToggleOutcome, CommandError> {
        self.set_resource_at(
            ResourceSetEnabledRequest {
                instance_id: shown.instance_id.clone(),
                receipt_id: shown.receipt_id.clone(),
                enabled: !shown.enabled,
            },
            Some(shown),
        )
    }

    fn set_resource_at(
        &self,
        request: ResourceSetEnabledRequest,
        shown: Option<&ResourceReceipt>,
    ) -> Result<ResourceToggleOutcome, CommandError> {
        request.validate()?;
        let instance = self.instance(&request.instance_id)?;
        let scope = runtime::SessionScope::for_game_dir(&instance.game_dir);
        let owner = runtime::BusyOwner::Config("resource-toggle".to_string());
        let _guard = runtime::GameWriteGuard::acquire(&self.coordination, scope, owner)?;
        self.set_resource_enabled_locked(request, &_guard, shown)
    }
    pub(crate) fn set_resource_enabled_locked(
        &self,
        request: ResourceSetEnabledRequest,
        guard: &runtime::GameWriteGuard,
        shown: Option<&ResourceReceipt>,
    ) -> Result<ResourceToggleOutcome, CommandError> {
        request.validate()?;
        let data_dir = self.require_data_dir()?.to_path_buf();
        let dirs = crate::game_files::GameDirs::for_write(&data_dir, &request.instance_id, guard)?;
        let game_dir = &dirs.root;
        let result = (|| -> Result<ResourceToggleOutcome, CommandError> {
            let path = receipt_path(&data_dir, &request.receipt_id);
            let mut receipt =
                read_receipt(&path, &request.instance_id, game_dir).ok_or_else(|| {
                    CommandError::invalid_argument(format!(
                        "no managed resource with receipt {} in this data directory",
                        request.receipt_id
                    ))
                })?;
            require_review(&receipt, shown, true)?;
            check_slot(&dirs, &receipt)?;
            let world = worlds::guard_receipt(&dirs, &receipt)?;
            let active = active_path(game_dir, &receipt);
            let disabled = disabled_path(game_dir, &receipt);
            let observed = observe_resource_slot(&active, &disabled)?.ok_or_else(|| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("{} 已缺失；请先修复文件。", receipt.file_name),
                )
            })?;
            let mut dependency_warnings = Vec::new();
            if observed != request.enabled {
                let receipts = instance_receipts(&data_dir, &request.instance_id, game_dir);
                let assessment = assess_dependency_transition(
                    game_dir,
                    &receipts,
                    observed.then_some(&receipt),
                    request.enabled.then(|| DependencySubject::from(&receipt)),
                );
                dependency_warnings = assessment.warnings.into_iter().map(|w| w.message).collect();
                if let Some(problem) = assessment.blocking {
                    // The local copy can have been edited while disabled.
                    // Its platform rules are not evidence about those new
                    // bytes. Confirm the receipt *only* when it would veto
                    // the player's action.
                    if !request.enabled
                        || verify_receipted_artifact(&disabled, &receipt) == Some(true)
                    {
                        return Err(problem);
                    }
                }
            }
            if let Some(guard) = &world {
                guard.recheck(&dirs)?;
            }
            apply_receipted_slot(
                &data_dir,
                &active,
                &disabled,
                observed,
                request.enabled,
                &mut receipt,
            )?;
            Ok(ResourceToggleOutcome {
                receipt,
                dependency_warnings,
            })
        })();
        result
    }
}

impl AppService {
    /// Download one online modpack and hand it to the existing local import.
    /// The pack document owns the game and loader facts; this method only
    /// fetches and verifies the container, and never runs pack scripts.
    pub async fn install_modpack(
        &self,
        request: ModpackInstallRequest,
    ) -> Result<ImportModpackResponse, CommandError> {
        let task =
            self.start_download(ylmcl_contract::DownloadRecipe::PrepareOnlinePack(request))?;
        self.download_result(&task.task_id).await
    }

    pub(crate) async fn resolve_pack_release(
        &self,
        job: &crate::job::Job,
        request: &ModpackInstallRequest,
    ) -> Result<
        (
            resource_source::ResolvedFile,
            &'static str,
            Option<crate::curseforge::Api<'_>>,
        ),
        CommandError,
    > {
        request.validate()?;
        let curseforge = match request.source {
            ResourceSource::Modrinth => None,
            ResourceSource::CurseForge => Some(self.curseforge()?),
        };
        let (resolved, extension) = match &curseforge {
            Some(api) => {
                let file = job
                    .metadata(|| {
                        api.resolve(
                            ylmcl_contract::AcquisitionCategory::Modpack,
                            &request.project_id,
                            &request.file_id,
                            None,
                        )
                    })
                    .await?;
                if !file.file_name.to_ascii_lowercase().ends_with(".zip") {
                    return Err(CommandError::invalid_argument(
                        "此 CurseForge 文件不是可导入的客户端 .zip 整合包。",
                    ));
                }
                (file, "zip")
            }
            None => (
                job.metadata(|| {
                    resource_source::resolve_pack(
                        &self.client,
                        &self.config,
                        &request.project_id,
                        &request.file_id,
                    )
                })
                .await?,
                "mrpack",
            ),
        };
        if let Some(expected) = &request.expected_sha1 {
            if !expected.eq_ignore_ascii_case(&resolved.sha1) {
                return Err(ylmcl_contract::AcquisitionError::new(
                    AcquisitionFailureReason::TargetChanged,
                    format!(
                        "the source now serves {} for modpack file {}; re-resolve it before installing",
                        resolved.sha1, request.file_id
                    ),
                )
                .to_command_error());
            }
        }

        Ok((resolved, extension, curseforge))
    }

    /// Preview and install hold the same file lock and consume the same verified archive.
    pub(crate) async fn stage_pack_archive(
        &self,
        job: &crate::job::Job,
        resolved: &resource_source::ResolvedFile,
        extension: &str,
    ) -> Result<(PathBuf, ylmcl_download::lock::BlobLock), CommandError> {
        let data_dir = self.require_data_dir()?;
        let downloads =
            crate::storage_center::active(data_dir, crate::storage_center::Area::Transport)?;
        std::fs::create_dir_all(&downloads).map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot prepare {}: {error}", downloads.display()),
            )
        })?;
        let path = downloads.join(format!("{}.{extension}", resolved.sha1));
        // The cache lock protects the blob. This lock protects the staged
        // container through parsing and removal.
        let token = job.cancel.clone();
        let key = format!("transport-{}", resolved.sha1);
        let container_lock = tokio::select! {
            biased;
            _ = token.wait() => return Err(crate::source::cancellation_error("while waiting for the pack container")),
            result = ylmcl_download::lock::BlobLock::acquire_async(
                &downloads, &key, self.config.cache_lock_timeout,
            ) => result.map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))?,
        };
        let cached = path.exists()
            && file_sha1(&path).is_some_and(|sha1| sha1.eq_ignore_ascii_case(&resolved.sha1));
        if !cached {
            let total = (resolved.size > 0).then_some(resolved.size);
            job.import_update(&PackImportUpdate::DownloadingArchive {
                name: resolved.file_name.clone(),
                downloaded: 0,
                total,
            });
            let spec = DownloadSpec::new([resolved.url.as_str()], resolved.sha1.clone(), total);
            let (sender, mut progress) = ylmcl_download::download_progress_channel();
            let transfer = self.transfer_sha1_file(
                Some(job),
                &spec,
                &path,
                DownloadOptions {
                    progress_observer: Some(sender),
                    cancel: Some(job.cancel.clone()),
                    ..Default::default()
                },
            );
            tokio::pin!(transfer);
            let mut last_report = std::time::Instant::now();
            loop {
                tokio::select! {
                    result = &mut transfer => {
                        result?;
                        break;
                    }
                    Some(update) = progress.recv() => {
                        if last_report.elapsed().as_millis() >= 200 {
                            job.import_update(&PackImportUpdate::DownloadingArchive {
                                name: resolved.file_name.clone(),
                                downloaded: update.downloaded,
                                total: update.total,
                            });
                            last_report = std::time::Instant::now();
                        }
                    }
                }
            }
        }

        Ok((path, container_lock))
    }

    pub(crate) async fn run_online_pack_import(
        &self,
        job: &crate::job::Job,
        request: ModpackInstallRequest,
    ) -> Result<ImportModpackResponse, CommandError> {
        request.validate()?;
        if let Some(binding) = &request.update_from {
            self.require_pack_predecessor(&binding.instance_id, &request)?;
        }
        job.import_update(&PackImportUpdate::ResolvingSource);
        let data_dir = self.require_data_dir()?.to_path_buf();
        let (resolved, extension, curseforge) = self.resolve_pack_release(job, &request).await?;
        let (path, _container_lock) = self.stage_pack_archive(job, &resolved, extension).await?;
        let origin = ylmcl_contract::PlatformPackOrigin {
            source: request.source,
            project_id: request.project_id.clone(),
            version_id: resolved.version_id.clone(),
            file_id: request.file_id.clone(),
            archive_sha1: resolved.sha1.clone(),
        };
        let request = ImportModpackRequest {
            update_from: request.update_from,
            keep_repair_materials: Some(false),
            path: path.clone(),
            name: request.name.or_else(|| {
                Path::new(&resolved.file_name)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(str::to_owned)
            }),
            java: request.java,
        };
        let imported = match curseforge {
            Some(api) => {
                modpack::import_curseforge(self, job, &data_dir, request, api, origin).await
            }
            None => modpack::import(self, job, &data_dir, request, origin).await,
        };
        // The container is only a transport artifact once the import ran.
        let _ = std::fs::remove_file(&path);
        if let (Ok(pack), Some(icon)) = (&imported, resolved.project_icon.as_deref()) {
            let cover = crate::version_pools::pack_cover(&data_dir, &pack.instance.id);
            if let Some(bytes) = download_project_cover(icon).await {
                let _ = ylmcl_storage::write_atomic_blocking(&cover, &bytes);
            }
        }
        imported
    }

    fn require_pack_predecessor(
        &self,
        id: &str,
        request: &ModpackInstallRequest,
    ) -> Result<(), CommandError> {
        if !self.platform_pack_origin(id)?.is_some_and(|origin| {
            origin.source == request.source && origin.project_id == request.project_id
        }) {
            return Err(CommandError::invalid_argument(
                "该发行文件不属于所选实例已登记的平台项目。",
            ));
        }
        Ok(())
    }

    pub async fn preview_online_pack_update(
        &self,
        id: &str,
        request: ModpackInstallRequest,
    ) -> Result<ylmcl_contract::PackUpdatePreview, CommandError> {
        self.require_pack_predecessor(id, &request)?;
        let job = crate::job::Job::new(
            format!("pack-review-{}", ylmcl_storage::sha1_hex(id.as_bytes())),
            PathBuf::new(),
            "平台整合包预览".into(),
        );
        let (resolved, extension, _) = self.resolve_pack_release(&job, &request).await?;
        let (path, _claim) = self.stage_pack_archive(&job, &resolved, extension).await?;
        let report = self.pack_update_preview(id, path.clone()).await;
        // This is a transport file, protected by the same claim as import.
        let _ = std::fs::remove_file(&path);
        report
    }
}

pub(crate) async fn download_project_cover(raw: &str) -> Option<Vec<u8>> {
    let url = reqwest::Url::parse(raw).ok()?;
    let host = url.host_str()?;
    if url.scheme() != "https" || !(host == "cdn.modrinth.com" || host.ends_with(".forgecdn.net")) {
        return None;
    }
    let client = crate::service::transport::http_builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .ok()?;
    let mut response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    crate::version_pools::is_cover_image(&bytes).then_some(bytes)
}
