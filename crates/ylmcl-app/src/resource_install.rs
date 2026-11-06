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
    ResourceSetEnabledRequest,
};
use ylmcl_contract::{ImportModpackRequest, ImportModpackResponse, ModpackInstallRequest};
use ylmcl_download::{DownloadConfig, DownloadManager, DownloadOptions, DownloadSpec};
use ylmcl_storage::sha1_hex;

use crate::{resource_source, runtime, AppService};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn receipts_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("acquisition").join("receipts")
}

fn receipt_id(instance_id: &str, file_id: &str) -> String {
    sha1_hex(format!("{instance_id}:{file_id}").as_bytes())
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
    serde_json::from_slice(&bytes).ok()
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

/// A file name is taken from the source, so it is reduced to one plain segment
/// before it becomes part of an instance path.
fn safe_file_name(name: &str) -> Result<String, CommandError> {
    let name = name.trim();
    let plain = !name.is_empty()
        && name.len() <= 128
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && !name.contains("..");
    if !plain {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            format!("the source file name {name:?} is not a plain file name"),
        ));
    }
    Ok(name.to_string())
}

fn file_sha1(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(sha1_hex(&bytes))
}

fn download_error(error: ylmcl_download::DownloadError) -> CommandError {
    let text = error.to_string();
    let reason = if text.contains("checksum") || text.contains("sha1") {
        AcquisitionFailureReason::ChecksumMismatch
    } else {
        AcquisitionFailureReason::CatalogUnavailable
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
        let game_dir = instance.game_dir;
        // One writer per game directory: an install job or a running instance
        // must not race a resource write.
        let scope = runtime::SessionScope::for_game_dir(&game_dir);
        let owner = runtime::BusyOwner::Config("resource-install".to_string());
        runtime::acquire_scope(&self.coordination, &scope, owner.clone())?;
        let result = self
            .install_resource_locked(&data_dir, &game_dir, request)
            .await;
        runtime::release_scope(&self.coordination, &scope, &owner);
        result
    }

    async fn install_resource_locked(
        &self,
        data_dir: &Path,
        game_dir: &Path,
        request: ResourceInstallRequest,
    ) -> Result<ResourceInstallResponse, CommandError> {
        let resolved = resource_source::resolve_file(
            &self.client,
            &self.config,
            &request.project_id,
            &request.game_version,
            request.loader.as_deref(),
            &request.file_id,
        )
        .await?;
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

        let file_name = safe_file_name(&resolved.file_name)?;
        let target = request
            .target
            .clone()
            .unwrap_or(ResourceInstallTarget::Mods {
                instance_id: request.instance_id.clone(),
            });
        // The target decides the directory, so the source must agree with it:
        // a shader written into `mods/` would never load.
        let actual =
            resource_source::project_category(&self.client, &self.config, &request.project_id)
                .await?;
        let expected = target.category();
        if actual != expected {
            return Err(CommandError::invalid_argument(format!(
                "project {} is a {} project, but this target installs {}",
                request.project_id,
                actual.as_str(),
                expected.as_str()
            )));
        }
        let relative_dir = target.relative_dir();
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
        let relative_path = format!("{relative_dir}/{file_name}");
        let destination = dir.join(&file_name);
        let id = receipt_id(&request.instance_id, &request.file_id);
        let existing = read_receipt(&receipt_path(data_dir, &id));
        let receipts = instance_receipts(data_dir, &request.instance_id);

        // Dependencies are reported before anything is written: a required one
        // that is missing blocks the install with an explicit list instead of
        // bundling something the player did not choose.
        let dependencies = dependency_report(&receipts, &resolved.dependencies);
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
                && report.state == DependencyState::Installed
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
            if receipt.sha1.eq_ignore_ascii_case(&resolved.sha1)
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
        if destination.exists() && existing.is_none() {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!(
                    "{} already exists and is not managed by the launcher; move it before installing this file",
                    destination.display()
                ),
            ));
        }

        let download =
            DownloadManager::new(ylmcl_download::DownloadConfig::default()).map_err(|error| {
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
            source_id: crate::resource_source::MODRINTH_SOURCE_ID.to_string(),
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
            installed_unix_ms: now_ms(),
        };
        receipt.validate()?;
        write_receipt(data_dir, &receipt)?;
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
    dependencies: &[ResourceDependency],
) -> Vec<DependencyReport> {
    dependencies
        .iter()
        .map(|dependency| {
            let installed = receipts
                .iter()
                .any(|receipt| receipt.project_id == dependency.project_id);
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

impl AppService {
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
        runtime::acquire_scope(&self.coordination, &scope, owner.clone())?;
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
        runtime::release_scope(&self.coordination, &scope, &owner);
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
        runtime::acquire_scope(&self.coordination, &scope, owner.clone())?;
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
            write_receipt(&data_dir, &receipt)?;
            Ok(receipt)
        })();
        runtime::release_scope(&self.coordination, &scope, &owner);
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
        let resolved = resource_source::resolve_pack(
            &self.client,
            &self.config,
            &request.project_id,
            &request.file_id,
        )
        .await?;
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
        let path = downloads.join(format!("{}.mrpack", resolved.sha1));
        let cached = path.exists()
            && file_sha1(&path).is_some_and(|sha1| sha1.eq_ignore_ascii_case(&resolved.sha1));
        if !cached {
            let download = DownloadManager::new(DownloadConfig::default()).map_err(|error| {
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

        let imported = self
            .import_modpack(ImportModpackRequest {
                path: path.clone(),
                name: request.name,
                java: request.java,
            })
            .await;
        // The container is only a transport artifact once the import ran.
        let _ = std::fs::remove_file(&path);
        imported
    }
}
