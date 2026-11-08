//! AppService entry points for local version pools, the scan task and the
//! per-version settings document. Transports only pass DTOs in and render what
//! comes back; they never enumerate directories or write settings themselves.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use ylmcl_contract::{
    AddVersionRootRequest, CancelVersionScanRequest, CancelVersionScanResponse, CommandError,
    DeleteLocalVersionRequest, DeleteLocalVersionResponse, GetVersionSettingsRequest,
    InstanceComponent, ListVersionPoolsResponse, LocalVersionDeletePreview,
    LocalVersionDeletePreviewRequest, MemorySetting, SetVersionSettingsRequest,
    StartVersionScanRequest, StartVersionScanResponse, VersionCover, VersionCoverKind,
    VersionMemoryPreview, VersionPoolSnapshot, VersionScanBootstrapResponse, VersionScanStatus,
    VersionSettingsResponse,
};

use crate::{instances, runtime, version_pools, version_settings, AppService};

/// The scan's registration callback: the same layout/lock/registration sequence
/// as `register_local_version`, callable from the background enumerator.
fn local_version_registrar(
    data_dir: PathBuf,
    coordination: runtime::SharedCoordination,
) -> version_pools::RegisterFn {
    Arc::new(
        move |game_root: &Path, folder: &str, components: Vec<InstanceComponent>| {
            let (layout, id) = instances::local_layout(game_root, folder)?;
            let scope = runtime::SessionScope::for_game_dir(
                &instances::instances_root(&data_dir).join(&id),
            );
            let owner = runtime::BusyOwner::Config("register local version".to_string());
            let _guard = runtime::ScopeGuard::acquire(&coordination, scope, owner)?;
            let instance = instances::register_local_version(&data_dir, layout, id, components)?;
            Ok(instance.id().to_string())
        },
    )
}

static SCAN_COUNTER: AtomicU64 = AtomicU64::new(0);

fn scan_id() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    format!(
        "scan-{}-{}-{}",
        std::process::id(),
        now,
        SCAN_COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

impl AppService {
    /// The first screen: already registered external roots plus this launcher's
    /// managed instance pools. Reading never starts a scan.
    pub fn list_version_pools(&self) -> Result<ListVersionPoolsResponse, CommandError> {
        let data_dir = self.require_data_dir()?;
        let active = self
            .version_scan
            .lock()
            .unwrap()
            .as_ref()
            .map(|task| task.status());
        let (pools, issues, active_scan) = version_pools::list_pools(data_dir, active)?;
        Ok(ListVersionPoolsResponse {
            pools,
            issues,
            active_scan,
        })
    }

    /// Start the known-root pass, optionally followed by the fixed-volume deep
    /// pass. A running scan is reused instead of spawning a second enumerator.
    pub fn start_version_scan(
        &self,
        request: StartVersionScanRequest,
    ) -> Result<StartVersionScanResponse, CommandError> {
        version_pools::validate_start_request(&request)?;
        let data_dir = self.require_data_dir()?.to_path_buf();
        let managed = version_pools::managed_roots(&data_dir)?;
        let mut guard = self.version_scan.lock().unwrap();
        if let Some(task) = guard.as_ref() {
            if task.is_running() {
                return Ok(StartVersionScanResponse {
                    scan_id: task.id.clone(),
                    reused: true,
                });
            }
        }
        let id = scan_id();
        let task = Arc::new(version_pools::ScanTask::new(
            id.clone(),
            request.include_fixed_volumes,
        ));
        *guard = Some(Arc::clone(&task));
        drop(guard);
        let register = local_version_registrar(data_dir.clone(), Arc::clone(&self.coordination));
        version_pools::spawn_scan(
            task,
            data_dir,
            managed,
            request.include_fixed_volumes,
            Arc::clone(&self.version_pool_lock),
            register,
        );
        Ok(StartVersionScanResponse {
            scan_id: id,
            reused: false,
        })
    }

    /// First-launch gate the shell asks before starting an automatic scan.
    /// Exactly one data directory sees `should_auto_scan = true`.
    pub fn version_scan_bootstrap(&self) -> Result<VersionScanBootstrapResponse, CommandError> {
        let should_auto_scan = version_pools::consume_auto_scan_marker(self.require_data_dir()?)?;
        let active_scan = self
            .version_scan
            .lock()
            .unwrap()
            .as_ref()
            .map(|task| task.status());
        Ok(VersionScanBootstrapResponse {
            should_auto_scan,
            active_scan,
        })
    }

    /// Incremental state for the current or most recently finished scan.
    pub fn version_scan_status(&self, scan_id: &str) -> Result<VersionScanStatus, CommandError> {
        let guard = self.version_scan.lock().unwrap();
        match guard.as_ref() {
            Some(task) if task.id == scan_id => Ok(task.status()),
            Some(task) => Err(CommandError::invalid_argument(format!(
                "scan id {scan_id} is not the current scan; status is available for {}",
                task.id
            ))),
            None => Err(CommandError::invalid_argument(format!(
                "no version scan has been started; {scan_id} is unknown"
            ))),
        }
    }

    /// Cancel the running scan. Already confirmed pools are kept.
    pub fn cancel_version_scan(
        &self,
        request: &CancelVersionScanRequest,
    ) -> Result<CancelVersionScanResponse, CommandError> {
        let guard = self.version_scan.lock().unwrap();
        let cancelled = match guard.as_ref() {
            Some(task) if task.id == request.scan_id => task.cancel(),
            Some(task) => {
                return Err(CommandError::invalid_argument(format!(
                    "scan id {} is not the current scan; cancel is available for {}",
                    request.scan_id, task.id
                )))
            }
            None => {
                return Err(CommandError::invalid_argument(format!(
                    "no version scan has been started; {} is unknown",
                    request.scan_id
                )))
            }
        };
        Ok(CancelVersionScanResponse {
            scan_id: request.scan_id.clone(),
            cancelled,
        })
    }

    /// Register (or refresh) one player-chosen game root. The path must show
    /// the same structure a scan requires.
    pub fn add_version_root(
        &self,
        request: AddVersionRootRequest,
    ) -> Result<VersionPoolSnapshot, CommandError> {
        let classified =
            version_pools::add_root(self.require_data_dir()?, &request, &self.version_pool_lock)?;
        let mut classified = version_pools::register_pool(classified, &|root: &Path,
                                                                        folder: &str,
                                                                        components: Vec<
            InstanceComponent,
        >| {
            self.register_local_version(root, folder, components)
                .map(|summary| summary.id)
        });
        for entry in &mut classified.snapshot.versions {
            version_pools::personalize(self.require_data_dir()?, entry);
        }
        Ok(classified.snapshot)
    }

    pub fn version_memory_preview(
        &self,
        instance_id: &str,
        memory: Option<MemorySetting>,
    ) -> Result<VersionMemoryPreview, CommandError> {
        let instance = self.instance(instance_id)?;
        crate::launch_settings::memory_preview(memory, instance.memory_mb)
    }

    pub fn version_cover(&self, instance_id: &str) -> Result<VersionCover, CommandError> {
        let registry = instances::find(self.require_data_dir()?, instance_id)?;
        version_pools::instance_cover(
            registry
                .find(instance_id)
                .expect("instance found in registry"),
        )
    }

    pub fn set_version_cover(
        &self,
        instance_id: &str,
        path: Option<&Path>,
    ) -> Result<(), CommandError> {
        let data_dir = self.require_data_dir()?;
        self.instance(instance_id)?;
        let _settings = version_settings::lock(data_dir, instance_id)?;
        version_settings::set_cover(data_dir, instance_id, path)
    }

    pub fn read_version_cover(
        &self,
        instance_id: &str,
        image_path: &Path,
    ) -> Result<Vec<u8>, CommandError> {
        use std::{fs::File, io::Read};

        const MAX_BYTES: u64 = 8 * 1024 * 1024;
        let invalid = || CommandError::invalid_argument("此版本封面不可读取或超出允许范围。");
        let data_dir = self.require_data_dir()?;
        let dirs = self.instance_directories(instance_id)?;
        let kind = if image_path == version_settings::cover_file(data_dir, instance_id) {
            VersionCoverKind::CustomImage
        } else {
            VersionCoverKind::PlayerImage
        };
        let root = if kind == VersionCoverKind::CustomImage {
            data_dir
        } else {
            dirs.version_dir.as_path()
        };
        let relative = image_path.strip_prefix(root).map_err(|_| invalid())?;
        if kind == VersionCoverKind::PlayerImage
            && !matches!(
                relative
                    .to_str()
                    .map(|name| name.replace('\\', "/"))
                    .as_deref(),
                Some(
                    "PCL/Logo.png"
                        | ".ylmcl/cover.png"
                        | ".ylmcl/cover.jpg"
                        | ".ylmcl/cover.jpeg"
                        | ".ylmcl/cover.webp"
                )
            )
        {
            return Err(invalid());
        }
        let root = root.canonicalize().map_err(|_| invalid())?;
        let image = image_path.canonicalize().map_err(|_| invalid())?;
        if image != root.join(relative) {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        File::open(image)
            .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|_| invalid())?;
        if bytes.len() as u64 > MAX_BYTES
            || !(bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                || bytes.starts_with(b"\xff\xd8\xff")
                || bytes.starts_with(b"GIF87a")
                || bytes.starts_with(b"GIF89a")
                || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")))
        {
            return Err(invalid());
        }
        Ok(bytes)
    }

    pub fn version_settings(
        &self,
        request: &GetVersionSettingsRequest,
    ) -> Result<VersionSettingsResponse, CommandError> {
        version_settings::get(self.require_data_dir()?, request)
    }

    /// Preview the exact external version directory a delete removes. The
    /// shell must show this path; deletion confirms it verbatim.
    pub fn local_version_delete_preview(
        &self,
        request: &LocalVersionDeletePreviewRequest,
    ) -> Result<LocalVersionDeletePreview, CommandError> {
        let registry = instances::find(self.require_data_dir()?, &request.instance_id)?;
        let instance = registry
            .find(&request.instance_id)
            .expect("instance found in registry");
        let managed = !instance.is_local();
        let version_dir = if managed {
            instance.dir.clone()
        } else {
            instances::local_delete_path(instance)?
        };
        let version_id = instance.runtime_version()?;
        Ok(LocalVersionDeletePreview {
            instance_id: request.instance_id.clone(),
            version_id,
            game_root: instance.game_dir(),
            version_dir_exists: version_dir.is_dir(),
            version_dir,
            managed,
        })
    }

    /// Delete the confirmed external version directory and its registration.
    /// A confirmed path that no longer matches the current target is refused.
    pub fn delete_local_version_confirmed(
        &self,
        request: DeleteLocalVersionRequest,
    ) -> Result<DeleteLocalVersionResponse, CommandError> {
        let registry = instances::find(self.require_data_dir()?, &request.instance_id)?;
        let instance = registry
            .find(&request.instance_id)
            .expect("instance found in registry");
        if instance.is_local() {
            self.delete_local_version(&request.instance_id, &request.confirmed_path)?;
        } else {
            if request.confirmed_path != instance.dir {
                return Err(CommandError::invalid_argument(
                    "the confirmed managed instance directory has changed",
                ));
            }
            let scope = runtime::SessionScope::for_instance(instance);
            let guard = runtime::ScopeGuard::acquire(
                &self.coordination,
                scope.clone(),
                runtime::BusyOwner::Config("delete managed version".into()),
            )?;
            runtime::ensure_previous_session_is_settled(&self.coordination, &scope)?;
            instances::remove_managed_version_contents(
                instance,
                &request.confirmed_path,
                &scope.lock_path,
            )?;
            drop(guard);
            instances::finish_managed_version_delete(&scope.lock_path, &instance.dir)?;
        }
        Ok(DeleteLocalVersionResponse {
            instance_id: request.instance_id,
            deleted_path: request.confirmed_path,
        })
    }

    /// Replace the whole override document for one version; absent fields
    /// become "inherit" again.
    pub fn set_version_settings(
        &self,
        request: SetVersionSettingsRequest,
    ) -> Result<VersionSettingsResponse, CommandError> {
        let data_dir = self.require_data_dir()?;
        let _settings = version_settings::lock(data_dir, &request.instance_id)?;
        let current = version_settings::overrides(data_dir, &request.instance_id)?;
        if current.isolation != request.settings.isolation {
            let registry = instances::find(data_dir, &request.instance_id)?;
            let instance = registry
                .find(&request.instance_id)
                .expect("instance found in registry");
            let scope = runtime::SessionScope::for_instance(instance);
            let owner = runtime::BusyOwner::Config("version isolation".into());
            let _game = runtime::ScopeGuard::acquire(&self.coordination, scope.clone(), owner)?;
            runtime::ensure_previous_session_is_settled(&self.coordination, &scope)?;
            instance
                .ensure_version_isolation_change(current.isolation, request.settings.isolation)?;
            return version_settings::set(data_dir, &request);
        }
        version_settings::set(data_dir, &request)
    }
}
