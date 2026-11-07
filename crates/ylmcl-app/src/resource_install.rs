//! DOWNLOAD-PACK M2: managed install of one concrete community file.
//!
//! ARCH-BOUNDARY(app): this module owns exactly one file's install — it asks the
//! existing source adapter for the exact bytes, uses the shared download
//! manager for transport, writes a receipt and reports declared dependencies.
//! It does not add a second downloader, a source registry or an install state
//! machine, and it never treats a listing answer as a download authorization.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ylmcl_contract::{
    AcquisitionFailureReason, CommandError, DependencyKind, DependencyReport, DependencyState,
    ErrorCode, ResourceDependency, ResourceHandleRequest, ResourceInstallRequest,
    ResourceInstallResponse, ResourceInstallTarget, ResourceInstalledResponse, ResourceReceipt,
    ResourceSetEnabledRequest, ResourceSource,
};
use ylmcl_contract::{ImportModpackRequest, ImportModpackResponse, ModpackInstallRequest};
use ylmcl_download::{DownloadManager, DownloadOptions, DownloadSpec};
use ylmcl_storage::sha1_hex;

use crate::{instances, modpack, resource_source, runtime, AppService};

/// Resolve the writable directory once, using the persisted installation's
/// isolation decision. Resource receipts stay relative to the root game tree.
fn resource_root(data_dir: &Path, instance_id: &str) -> Result<(PathBuf, PathBuf), CommandError> {
    let registry = instances::find(data_dir, instance_id)?;
    let instance = registry
        .find(instance_id)
        .ok_or_else(|| CommandError::invalid_argument("instance disappeared"))?;
    let root = instance.game_dir();
    let writable = ylmcl_core::isolation::writable_game_dir(
        &root,
        &instance.runtime_version()?,
        instance.effective_isolation() == Some(true),
    );
    Ok((root, writable))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn receipts_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("acquisition").join("receipts")
}

fn receipt_id(instance_id: &str, source_id: &str, file_id: &str, relative_dir: &str) -> String {
    sha1_hex(format!("{instance_id}:{relative_dir}:{source_id}:{file_id}").as_bytes())
}

fn receipt_path(data_dir: &Path, id: &str) -> PathBuf {
    receipts_dir(data_dir).join(format!("{id}.json"))
}

fn write_receipt(data_dir: &Path, receipt: &ResourceReceipt) -> Result<(), CommandError> {
    let bytes = serde_json::to_vec(receipt).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode resource receipt: {error}"),
        )
    })?;
    ylmcl_storage::write_atomic_blocking(receipt_path(data_dir, &receipt.receipt_id), &bytes)
        .map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot persist resource receipt: {error}"),
            )
        })
}

fn read_receipt(path: &Path) -> Option<ResourceReceipt> {
    let bytes = std::fs::read(path).ok()?;
    let receipt: ResourceReceipt = serde_json::from_slice(&bytes).ok()?;
    receipt.validate().ok()?;
    Some(receipt)
}

/// Every receipt of one instance. An unreadable receipt is skipped: it can only
/// make the launcher more conservative (a dependency looks missing), never
/// overwrite a file it does not understand.
fn instance_receipts(data_dir: &Path, instance_id: &str) -> Vec<ResourceReceipt> {
    let Ok(entries) = std::fs::read_dir(receipts_dir(data_dir)) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| read_receipt(&entry.path()))
        .filter(|receipt| receipt.instance_id == instance_id)
        .collect()
}

fn file_sha1(path: &Path) -> Option<String> {
    ylmcl_storage::sha1_file_blocking(path).ok()
}

fn download_error(error: ylmcl_download::DownloadError) -> CommandError {
    let text = error.to_string();
    let reason = match error {
        ylmcl_download::DownloadError::Storage(
            ylmcl_storage::StorageError::ChecksumMismatch { .. }
            | ylmcl_storage::StorageError::SizeMismatch { .. },
        ) => AcquisitionFailureReason::ChecksumMismatch,
        ylmcl_download::DownloadError::Storage(_) => {
            return CommandError::new(ErrorCode::InstallFailed, text)
        }
        ylmcl_download::DownloadError::Cancelled { .. } => {
            return CommandError::new(ErrorCode::Cancelled, text)
        }
        ylmcl_download::DownloadError::Status {
            status: 403 | 429, ..
        } => AcquisitionFailureReason::SourceRestricted,
        _ => AcquisitionFailureReason::CatalogUnavailable,
    };
    ylmcl_contract::AcquisitionError::new(reason, text).to_command_error()
}

impl AppService {
    /// Install one concrete file into one instance and record what was written.
    pub async fn install_resource(
        &self,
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
        let _guard = runtime::ScopeGuard::acquire(&self.coordination, scope, owner)?;
        self.install_resource_locked(&data_dir, &game_dir, request)
            .await
    }

    async fn install_resource_locked(
        &self,
        data_dir: &Path,
        game_dir: &Path,
        request: ResourceInstallRequest,
    ) -> Result<ResourceInstallResponse, CommandError> {
        let target = request
            .target
            .unwrap_or_else(|| ResourceInstallTarget::Mods {
                instance_id: request.instance_id.clone(),
            });
        let resolved = match request.source {
            ResourceSource::Modrinth => {
                let file = resource_source::resolve_file(
                    &self.client,
                    &self.config,
                    &request.project_id,
                    &request.game_version,
                    request.loader.as_deref(),
                    &request.file_id,
                )
                .await?;
                resource_source::validate_project_category(
                    &self.client,
                    &self.config,
                    &request.project_id,
                    target.category(),
                    &file.loaders,
                )
                .await?;
                file
            }
            ResourceSource::CurseForge => {
                self.curseforge()?
                    .resolve(
                        target.category(),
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

        let mut file_name = resource_source::safe_file_name(&resolved.file_name)?;
        // Hybrid Modrinth artifacts may be .jar archives. Vanilla's PackDetector
        // only discovers .zip files in datapacks; preserve bytes/hash, adapt name.
        if matches!(target, ResourceInstallTarget::DataPacks { .. })
            && file_name.to_ascii_lowercase().ends_with(".jar")
        {
            file_name.truncate(file_name.len() - 4);
            file_name.push_str(".zip");
        }
        let (_, writable) = resource_root(data_dir, &request.instance_id)?;
        let relative_dir = writable
            .strip_prefix(game_dir)
            .expect("writable directory belongs to this instance")
            .join(target.relative_dir())
            .to_string_lossy()
            .replace('\\', "/");
        let dir = relative_dir
            .split('/')
            .fold(game_dir.to_path_buf(), |path, part| path.join(part));
        if matches!(target, ResourceInstallTarget::DataPacks { .. }) {
            let world = dir.parent().map(Path::to_path_buf).unwrap_or_default();
            if !world.is_dir() {
                return Err(CommandError::invalid_argument(format!(
                    "world {} does not exist in this instance; a data pack needs an existing world",
                    world.display()
                )));
            }
        }
        std::fs::create_dir_all(&dir).map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot prepare {}: {error}", dir.display()),
            )
        })?;
        let source_id = request.source.id();
        let id = receipt_id(
            &request.instance_id,
            source_id,
            &request.file_id,
            &relative_dir,
        );
        let existing = read_receipt(&receipt_path(data_dir, &id));
        if let Some(receipt) = &existing {
            file_name.clone_from(&receipt.file_name);
        }
        let relative_path = format!("{relative_dir}/{file_name}");
        let destination = dir.join(&file_name);
        let receipts = instance_receipts(data_dir, &request.instance_id);

        // Dependencies are reported before anything is written: a required one
        // that is missing blocks the install with an explicit list instead of
        // bundling something the player did not choose.
        let active_receipts: Vec<_> = receipts
            .iter()
            .filter(|receipt| receipt.enabled && active_path(game_dir, receipt).is_file())
            .cloned()
            .collect();
        let dependencies = dependency_report(&active_receipts, source_id, &resolved.dependencies);
        if matches!(target, ResourceInstallTarget::Mods { .. })
            && active_receipts.iter().any(|receipt| {
                receipt.source_id == source_id
                    && receipt.project_id == request.project_id
                    && receipt.file_id != request.file_id
                    && Path::new(&receipt.relative_path).parent()
                        == Path::new(&relative_path).parent()
            })
        {
            return Err(CommandError::invalid_argument("another version of this mod is active; remove or disable it before installing a different version"));
        }
        if let Some(missing) = dependencies.iter().find(|report| {
            report.kind == DependencyKind::Required && report.state == DependencyState::Missing
        }) {
            return Err(ylmcl_contract::AcquisitionError::new(
                AcquisitionFailureReason::DependencyMissing,
                format!(
                    "file {} requires project {}, which is not installed in this instance; install it first",
                    request.file_id, missing.project_id
                ),
            )
            .to_command_error());
        }
        if let Some(conflict) = dependencies.iter().find(|report| {
            report.kind == DependencyKind::Incompatible
                && report.state == DependencyState::Incompatible
        }) {
            return Err(ylmcl_contract::AcquisitionError::new(
                AcquisitionFailureReason::DependencyConflict,
                format!(
                    "file {} declares project {} incompatible, and it is installed in this instance",
                    request.file_id, conflict.project_id
                ),
            )
            .to_command_error());
        }

        // The same bytes already installed: report the receipt instead of
        // downloading again, but only when the file on disk is still those bytes.
        if let Some(receipt) = &existing {
            if receipt.enabled
                && receipt.sha1.eq_ignore_ascii_case(&resolved.sha1)
                && file_sha1(&destination)
                    .is_some_and(|sha1| sha1.eq_ignore_ascii_case(&resolved.sha1))
            {
                return Ok(ResourceInstallResponse {
                    instance_id: request.instance_id,
                    receipt: receipt.clone(),
                    reused: true,
                    dependencies,
                });
            }
        }
        if let Some(conflict) = active_receipts.iter().find(|receipt| {
            receipt.source_id == source_id
                && receipt.dependencies.iter().any(|dependency| {
                    dependency.kind == DependencyKind::Incompatible
                        && dependency.project_id == request.project_id
                })
        }) {
            return Err(ylmcl_contract::AcquisitionError::new(
                AcquisitionFailureReason::DependencyConflict,
                format!(
                    "installed project {} is incompatible with {}",
                    conflict.project_id, request.project_id
                ),
            )
            .to_command_error());
        }
        // Reinstalling a disabled file must not leave two copies with one receipt.
        if let Some(receipt) = &existing {
            if !receipt.enabled && disabled_path(game_dir, receipt).exists() {
                return Err(CommandError::invalid_argument(
                    "this file is disabled; enable it from installed content",
                ));
            }
        }
        if destination.exists() {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!(
                    "{} already exists and is not managed by this receipt or has changed; move it before installing this file",
                    destination.display()
                ),
            ));
        }

        let download = DownloadManager::new(crate::install::file_download_config(&self.config)?)
            .map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("cannot start the download manager: {error}"),
                )
            })?;
        let spec = DownloadSpec::new(
            [resolved.url.as_str()],
            resolved.sha1.clone(),
            if resolved.size > 0 {
                Some(resolved.size)
            } else {
                None
            },
        );
        download
            .download(&spec, &destination, DownloadOptions::default())
            .await
            .map_err(download_error)?;

        let receipt = ResourceReceipt {
            receipt_id: id,
            instance_id: request.instance_id.clone(),
            source_id: source_id.to_string(),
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
            installed_unix_ms: now_ms(),
        };
        receipt.validate()?;
        if let Err(error) = write_receipt(data_dir, &receipt) {
            // This call created the destination. A normal receipt-write failure
            // must not strand it as an unmanaged file that blocks every retry.
            std::fs::remove_file(&destination).map_err(|cleanup| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("{}; cannot remove the new file: {cleanup}", error.message),
                )
            })?;
            return Err(error);
        }
        Ok(ResourceInstallResponse {
            instance_id: receipt.instance_id.clone(),
            receipt,
            reused: false,
            dependencies,
        })
    }
}

fn dependency_report(
    receipts: &[ResourceReceipt],
    source_id: &str,
    dependencies: &[ResourceDependency],
) -> Vec<DependencyReport> {
    dependencies
        .iter()
        .map(|dependency| {
            let installed = receipts.iter().any(|receipt| {
                receipt.source_id == source_id
                    && receipt.project_id == dependency.project_id
                    && dependency
                        .file_id
                        .as_ref()
                        .is_none_or(|file_id| receipt.file_id == *file_id)
            });
            let state = match dependency.kind {
                DependencyKind::Required | DependencyKind::Optional => {
                    if installed {
                        DependencyState::Installed
                    } else {
                        DependencyState::Missing
                    }
                }
                // An incompatible project that is present is a conflict; when
                // it is absent there is nothing to report as missing.
                DependencyKind::Incompatible => {
                    if installed {
                        DependencyState::Incompatible
                    } else {
                        DependencyState::Missing
                    }
                }
                DependencyKind::Embedded => DependencyState::Installed,
            };
            DependencyReport {
                project_id: dependency.project_id.clone(),
                kind: dependency.kind,
                state,
            }
        })
        .collect()
}

/// Where a receipt's file lives. The receipt only stores a relative path that
/// `ResourceReceipt::validate` already refuses to let escape the instance.
fn active_path(game_dir: &Path, receipt: &ResourceReceipt) -> PathBuf {
    game_dir.join(&receipt.relative_path)
}

fn disabled_path(game_dir: &Path, receipt: &ResourceReceipt) -> PathBuf {
    game_dir.join(format!("{}.disabled", receipt.relative_path))
}

fn ensure_not_required(
    data_dir: &Path,
    game_dir: &Path,
    receipt: &ResourceReceipt,
) -> Result<(), CommandError> {
    if let Some(dependent) = instance_receipts(data_dir, &receipt.instance_id)
        .iter()
        .find(|other| {
            other.receipt_id != receipt.receipt_id
                && other.source_id == receipt.source_id
                && other.enabled
                && active_path(game_dir, other).is_file()
                && other.dependencies.iter().any(|dependency| {
                    dependency.kind == DependencyKind::Required
                        && dependency.project_id == receipt.project_id
                        && dependency
                            .file_id
                            .as_ref()
                            .is_none_or(|file| file == &receipt.file_id)
                })
        })
    {
        return Err(ylmcl_contract::AcquisitionError::new(
            AcquisitionFailureReason::DependencyMissing,
            format!(
                "{} is required by {}; disable or remove the dependent first",
                receipt.project_id, dependent.project_id
            ),
        )
        .to_command_error());
    }
    Ok(())
}

impl AppService {
    /// Directory ids from this instance's actual saves folder, ready for the UI.
    pub fn list_resource_worlds(&self, instance_id: &str) -> Result<Vec<String>, CommandError> {
        let (_, writable) = resource_root(self.require_data_dir()?, instance_id)?;
        let entries = match std::fs::read_dir(writable.join("saves")) {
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
            if entry.path().join("level.dat").is_file() {
                worlds.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        worlds.sort();
        Ok(worlds)
    }

    /// Every file this launcher installed into one instance.
    pub fn list_installed_resources(
        &self,
        instance_id: &str,
    ) -> Result<ResourceInstalledResponse, CommandError> {
        let data_dir = self.require_data_dir()?;
        self.instance(instance_id)?;
        let mut receipts = instance_receipts(data_dir, instance_id);
        receipts.sort_by(|left, right| {
            left.project_id
                .cmp(&right.project_id)
                .then(left.file_name.cmp(&right.file_name))
        });
        Ok(ResourceInstalledResponse {
            instance_id: instance_id.to_string(),
            receipts,
        })
    }

    /// Remove one managed file and its receipt. A file whose bytes no longer
    /// match the receipt is left in place: it is the player's file now.
    pub fn remove_resource(
        &self,
        request: ResourceHandleRequest,
    ) -> Result<ResourceInstalledResponse, CommandError> {
        request.validate()?;
        let data_dir = self.require_data_dir()?.to_path_buf();
        let instance = self.instance(&request.instance_id)?;
        let scope = runtime::SessionScope::for_game_dir(&instance.game_dir);
        let owner = runtime::BusyOwner::Config("resource-remove".to_string());
        let _guard = runtime::ScopeGuard::acquire(&self.coordination, scope, owner)?;
        let result = (|| -> Result<(), CommandError> {
            let path = receipt_path(&data_dir, &request.receipt_id);
            let receipt = read_receipt(&path).ok_or_else(|| {
                CommandError::invalid_argument(format!(
                    "no managed resource with receipt {} in this data directory",
                    request.receipt_id
                ))
            })?;
            if receipt.instance_id != request.instance_id {
                return Err(CommandError::invalid_argument(format!(
                    "receipt {} belongs to instance {}, not {}",
                    request.receipt_id, receipt.instance_id, request.instance_id
                )));
            }
            ensure_not_required(&data_dir, &instance.game_dir, &receipt)?;
            let active = active_path(&instance.game_dir, &receipt);
            let disabled = disabled_path(&instance.game_dir, &receipt);
            for candidate in [&active, &disabled] {
                if !candidate.exists() {
                    continue;
                }
                match file_sha1(candidate) {
                    Some(sha1) if sha1.eq_ignore_ascii_case(&receipt.sha1) => {
                        std::fs::remove_file(candidate).map_err(|error| {
                            CommandError::new(
                                ErrorCode::InstallFailed,
                                format!("cannot remove {}: {error}", candidate.display()),
                            )
                        })?;
                    }
                    _ => {
                        return Err(CommandError::new(
                            ErrorCode::InstallFailed,
                            format!(
                                "{} no longer matches the receipt; leaving it in place",
                                candidate.display()
                            ),
                        ))
                    }
                }
            }
            std::fs::remove_file(&path).map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("cannot remove receipt {}: {error}", path.display()),
                )
            })?;
            Ok(())
        })();
        result?;
        self.list_installed_resources(&request.instance_id)
    }

    /// Keep a file on disk but take it out of (or back into) the active set.
    pub fn set_resource_enabled(
        &self,
        request: ResourceSetEnabledRequest,
    ) -> Result<ResourceReceipt, CommandError> {
        request.validate()?;
        let data_dir = self.require_data_dir()?.to_path_buf();
        let instance = self.instance(&request.instance_id)?;
        let scope = runtime::SessionScope::for_game_dir(&instance.game_dir);
        let owner = runtime::BusyOwner::Config("resource-toggle".to_string());
        let _guard = runtime::ScopeGuard::acquire(&self.coordination, scope, owner)?;
        let result = (|| -> Result<ResourceReceipt, CommandError> {
            let path = receipt_path(&data_dir, &request.receipt_id);
            let mut receipt = read_receipt(&path).ok_or_else(|| {
                CommandError::invalid_argument(format!(
                    "no managed resource with receipt {} in this data directory",
                    request.receipt_id
                ))
            })?;
            if receipt.instance_id != request.instance_id {
                return Err(CommandError::invalid_argument(format!(
                    "receipt {} belongs to instance {}, not {}",
                    request.receipt_id, receipt.instance_id, request.instance_id
                )));
            }
            if receipt.enabled == request.enabled {
                return Ok(receipt);
            }
            if !request.enabled {
                ensure_not_required(&data_dir, &instance.game_dir, &receipt)?;
            } else {
                let active: Vec<_> = instance_receipts(&data_dir, &request.instance_id)
                    .into_iter()
                    .filter(|other| {
                        other.enabled && active_path(&instance.game_dir, other).is_file()
                    })
                    .collect();
                if dependency_report(&active, &receipt.source_id, &receipt.dependencies)
                    .iter()
                    .any(|report| {
                        report.kind == DependencyKind::Required
                            && report.state != DependencyState::Installed
                            || report.state == DependencyState::Incompatible
                    })
                {
                    return Err(CommandError::invalid_argument("resolve this file's missing or incompatible dependencies before enabling it"));
                }
                if active.iter().any(|other| {
                    other.source_id == receipt.source_id
                        && (other.dependencies.iter().any(|dependency| {
                            dependency.kind == DependencyKind::Incompatible
                                && dependency.project_id == receipt.project_id
                        }) || other.project_id == receipt.project_id
                            && other.file_id != receipt.file_id
                            && Path::new(&other.relative_path).parent()
                                == Path::new(&receipt.relative_path).parent())
                }) {
                    return Err(CommandError::invalid_argument(
                        "another active resource conflicts with this file",
                    ));
                }
            }
            let active = active_path(&instance.game_dir, &receipt);
            let disabled = disabled_path(&instance.game_dir, &receipt);
            let (from, to) = if request.enabled {
                (&disabled, &active)
            } else {
                (&active, &disabled)
            };
            if !from.exists() {
                return Err(CommandError::new(
                    ErrorCode::InstallFailed,
                    format!(
                        "{} is missing; reinstall the file before toggling it",
                        from.display()
                    ),
                ));
            }
            if to.exists() {
                return Err(CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("{} already exists and would be overwritten", to.display()),
                ));
            }
            std::fs::rename(from, to).map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!(
                        "cannot move {} to {}: {error}",
                        from.display(),
                        to.display()
                    ),
                )
            })?;
            receipt.enabled = request.enabled;
            if let Err(error) = write_receipt(&data_dir, &receipt) {
                std::fs::rename(to, from).map_err(|rollback| {
                    CommandError::new(
                        ErrorCode::InstallFailed,
                        format!("{}; cannot restore file name: {rollback}", error.message),
                    )
                })?;
                return Err(error);
            }
            Ok(receipt)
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
        request.validate()?;
        let data_dir = self.require_data_dir()?.to_path_buf();
        let curseforge = match request.source {
            ResourceSource::Modrinth => None,
            ResourceSource::CurseForge => Some(self.curseforge()?),
        };
        let (resolved, extension) = match &curseforge {
            Some(api) => {
                let file = api
                    .resolve(
                        ylmcl_contract::AcquisitionCategory::Modpack,
                        &request.project_id,
                        &request.file_id,
                        None,
                    )
                    .await?;
                if !file.file_name.to_ascii_lowercase().ends_with(".zip") {
                    return Err(CommandError::invalid_argument(
                        "此 CurseForge 文件不是可导入的客户端 .zip 整合包。",
                    ));
                }
                (file, "zip")
            }
            None => (
                resource_source::resolve_pack(
                    &self.client,
                    &self.config,
                    &request.project_id,
                    &request.file_id,
                )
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

        let downloads = data_dir.join("acquisition").join("downloads");
        std::fs::create_dir_all(&downloads).map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot prepare {}: {error}", downloads.display()),
            )
        })?;
        let path = downloads.join(format!("{}.{extension}", resolved.sha1));
        let cached = path.exists()
            && file_sha1(&path).is_some_and(|sha1| sha1.eq_ignore_ascii_case(&resolved.sha1));
        if !cached {
            let download = DownloadManager::new(crate::install::file_download_config(
                &self.config,
            )?)
            .map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("cannot start the download manager: {error}"),
                )
            })?;
            let spec = DownloadSpec::new(
                [resolved.url.as_str()],
                resolved.sha1.clone(),
                if resolved.size > 0 {
                    Some(resolved.size)
                } else {
                    None
                },
            );
            download
                .download(&spec, &path, DownloadOptions::default())
                .await
                .map_err(download_error)?;
        }

        let request = ImportModpackRequest {
            path: path.clone(),
            name: request.name.or_else(|| {
                Path::new(&resolved.file_name)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(str::to_owned)
            }),
            java: request.java,
        };
        let imported = match &curseforge {
            Some(api) => modpack::import_curseforge(&self.config, &data_dir, request, api).await,
            None => modpack::import(&self.config, &data_dir, request).await,
        };
        // The container is only a transport artifact once the import ran.
        let _ = std::fs::remove_file(&path);
        imported
    }
}
