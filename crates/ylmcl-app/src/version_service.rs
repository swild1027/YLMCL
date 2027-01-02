//! AppService entry points for local version pools, the scan task and the
//! per-version settings document. Transports only pass DTOs in and render what
//! comes back; they never enumerate directories or write settings themselves.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use ylmcl_contract::{
    AddVersionRootRequest, CancelVersionScanRequest, CancelVersionScanResponse, CommandError,
    DeleteLocalVersionRequest, DeleteLocalVersionResponse, GameSearchRequest, GameSearchStatus,
    GetVersionSettingsRequest, InstanceComponent, ListVersionPoolsResponse,
    LocalVersionDeletePreview, LocalVersionDeletePreviewRequest, MemorySetting,
    SetVersionSettingsRequest, StartVersionScanRequest, StartVersionScanResponse, VersionCategory,
    VersionCover, VersionCoverKind, VersionMemoryPreview, VersionPoolSnapshot,
    VersionScanBootstrapResponse, VersionScanStatus, VersionSettingsOverrides,
    VersionSettingsResponse,
};

use crate::{instances, runtime, version_pools, version_settings, AppService};

use crate::instances::removal::Inventory;
use ylmcl_storage::{deployment::Identity, directory_identity, hash_bytes, HashAlgorithm};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionRemovalProgress {
    Checking(usize),
    Removing { removed: usize, total: usize },
}

struct VersionDeletion {
    preview: LocalVersionDeletePreview,
    directory: Option<Identity>,
    manifest: String,
}

impl VersionDeletion {
    fn observe(instance: &instances::LoadedInstance) -> Result<Self, CommandError> {
        let managed = !instance.is_local();
        let version_dir = if managed {
            instance.dir.clone()
        } else {
            instances::local_delete_path(instance)?
        };
        if !managed {
            instances::removal::check_registration(instance)?;
        }
        let game_root = instance.game_dir();
        let inspect = |path: &Path| {
            directory_identity(path).map_err(|e| {
                CommandError::invalid_argument(format!(
                    "无法确认 {}，未删除目录：{e}",
                    path.display(),
                ))
            })
        };
        let registration = inspect(&instance.dir)?.ok_or_else(Self::changed)?;
        let directory = if managed {
            Some(registration)
        } else {
            inspect(&version_dir)?
        };
        let game = inspect(&game_root)?;
        if (managed || directory.is_some()) && game.is_none() {
            return Err(Self::changed());
        }
        if directory.is_some() {
            crate::storage_center::protect_removal(instance.data_dir(), &version_dir)?;
        }
        let version_id = instance.runtime_version()?;
        let manifest = ylmcl_storage::jar_index::file_stamp(&instance.instance_file())
            .ok_or_else(Self::changed)?;
        let subject = serde_json::to_vec(&(
            "version-removal-v2",
            &manifest,
            instance.id(),
            &version_id,
            &game_root,
            &version_dir,
            managed,
            registration,
            directory,
            game,
        ))
        .map_err(|e| CommandError::invalid_argument(e.to_string()))?;
        Ok(Self {
            directory,
            manifest,
            preview: LocalVersionDeletePreview {
                instance_id: instance.id().to_owned(),
                version_id,
                game_root,
                version_dir,
                version_dir_exists: directory.is_some(),
                managed,
                confirmation: hash_bytes(&subject, HashAlgorithm::Sha256),
            },
        })
    }

    fn changed() -> CommandError {
        CommandError::invalid_argument("删除对象或范围已变化，未删除目录。请重新检查。")
    }

    fn reviewed(
        mut self,
        progress: impl Fn(&LocalVersionDeletePreview, usize) -> bool,
    ) -> Result<LocalVersionDeletePreview, CommandError> {
        if self.directory.is_some() {
            // The progress view cannot itself be submitted for deletion.
            let subject = std::mem::take(&mut self.preview.confirmation);
            let files = Inventory::inspect_with(
                &self.preview.version_dir,
                self.preview.managed,
                false,
                &|seen| progress(&self.preview, seen),
            )?;
            self.preview.confirmation = subject;
            self.preview.confirmation.push('.');
            self.preview.confirmation.push_str(&files.digest);
        }
        Ok(self.preview)
    }

    fn confirmed(
        instance: &instances::LoadedInstance,
        request: &DeleteLocalVersionRequest,
    ) -> Result<Self, CommandError> {
        let observed = Self::observe(instance)?;
        if request.confirmed_path != observed.preview.version_dir
            || request.confirmation.split('.').next()
                != Some(observed.preview.confirmation.as_str())
        {
            return Err(Self::changed());
        }
        Ok(observed)
    }
}

/// Artwork and organization for one registered instance; independent of the
/// presence of an installed version directory.
#[derive(Debug, PartialEq, Eq)]
pub struct InstanceCard {
    pub cover: VersionCover,
    pub automatic_category: VersionCategory,
    pub category_override: Option<VersionCategory>,
    pub favorite: bool,
    pub description: Option<String>,
}

/// The scan's registration callback: the same layout/lock/registration sequence
/// as `register_local_version`, callable from the background enumerator.
fn local_version_registrar(
    data_dir: PathBuf,
    coordination: runtime::SharedCoordination,
) -> version_pools::RegisterFn {
    Arc::new(
        move |game_root: &Path, folder: &str, components: Vec<InstanceComponent>| {
            let (instance, _guard) = crate::instance_service::register_local(
                &data_dir,
                &coordination,
                game_root,
                folder,
                components,
            )?;
            Ok(instance.document.id)
        },
    )
}

static SCAN_COUNTER: AtomicU64 = AtomicU64::new(0);

// Forms own different fields of the same document. Detect conflicts only in
// fields the form actually edited, inside the caller's existing write lease.
macro_rules! merge_settings_fields {
    ($current:ident, $expected:ident, $draft:ident; $($key:ident => $label:literal),+ $(,)?) => {$(
        if $draft.$key != $expected.$key {
            if $current.$key != $expected.$key && $current.$key != $draft.$key {
                return Err(CommandError::invalid_argument(concat!(
                    $label, "已在别处修改。请重新读取实例设置后再保存。"
                )));
            }
            $current.$key.clone_from(&$draft.$key);
        }
    )+};
}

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
        let (pools, issues, active_scan, excluded_roots) =
            version_pools::list_pools(data_dir, active)?;
        Ok(ListVersionPoolsResponse {
            pools,
            excluded_roots,
            issues,
            active_scan,
        })
    }

    /// Hide external roots without editing instance records or game files.
    pub fn set_version_discovery_exclusions(
        &self,
        roots: Vec<PathBuf>,
    ) -> Result<(), CommandError> {
        let scan = self.version_scan.lock().unwrap();
        if scan.as_ref().is_some_and(|task| task.is_running()) {
            return Err(CommandError::invalid_argument(
                "请先取消扫描或等扫描完成，再修改排除目录。",
            ));
        }
        version_pools::set_excluded_roots(self.require_data_dir()?, roots)
    }

    /// Start the known-root pass, optionally followed by the fixed-volume deep
    /// pass. A running scan is reused instead of spawning a second enumerator.
    pub fn start_version_scan(
        &self,
        request: StartVersionScanRequest,
    ) -> Result<StartVersionScanResponse, CommandError> {
        version_pools::validate_start_request(&request)?;
        self.begin_version_scan(request.include_fixed_volumes, None, 8)
    }

    /// Fixed, local volumes only. The UI only submits letters the caller selected.
    pub fn game_search_disks(&self) -> Vec<PathBuf> {
        version_pools::fixed_drives()
    }

    /// Discovery itself never registers an instance, even for common locations.
    pub fn start_game_search(
        &self,
        request: GameSearchRequest,
    ) -> Result<StartVersionScanResponse, CommandError> {
        self.start_game_search_with_limit(request, 8)
    }

    /// The resource policy is a ceiling, not a request for a resident pool.
    pub fn start_game_search_with_limit(
        &self,
        request: GameSearchRequest,
        worker_limit: usize,
    ) -> Result<StartVersionScanResponse, CommandError> {
        let request = version_pools::discovery::validate(request)?;
        self.begin_version_scan(
            matches!(request, GameSearchRequest::Disks { .. }),
            Some(request),
            worker_limit,
        )
    }

    fn begin_version_scan(
        &self,
        deep: bool,
        search: Option<GameSearchRequest>,
        worker_limit: usize,
    ) -> Result<StartVersionScanResponse, CommandError> {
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
        let mut task = version_pools::ScanTask::new(id.clone(), deep);
        task.worker_limit = worker_limit.clamp(1, 12);
        let task = Arc::new(task);
        task.set_request(search.clone());
        *guard = Some(Arc::clone(&task));
        drop(guard);
        let register = local_version_registrar(data_dir.clone(), Arc::clone(&self.coordination));
        version_pools::spawn_scan(task, data_dir, managed, deep, search, register);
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
        Ok(self.version_scan_task(scan_id)?.status())
    }

    /// A stale result cannot be used to register another installation at
    /// the same path. Ordinary manual selection still has its own entry.
    pub fn accept_game_search_result(
        &self,
        scan_id: &str,
        root: PathBuf,
    ) -> Result<VersionPoolSnapshot, CommandError> {
        self.version_scan_task(scan_id)?
            .check_location(&root, ylmcl_contract::GameLayout::Versions)?;
        self.add_version_root(AddVersionRootRequest { path: root })
    }

    /// Preview a discovered desktop instance without staging files or adding a task.
    pub fn preview_prism_copy(
        &self,
        scan_id: &str,
        root: &Path,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<ylmcl_contract::PrismCopyPreview, CommandError> {
        self.version_scan_task(scan_id)?
            .check_location(root, ylmcl_contract::GameLayout::Prism)?;
        crate::modpack::independent::preview(self.require_data_dir()?, root, cancelled)
    }

    /// Both projections come from the same lock and scan generation.
    pub fn game_search_status(&self, scan_id: &str) -> Result<GameSearchStatus, CommandError> {
        Ok(self.version_scan_task(scan_id)?.game_status())
    }

    /// Native progress feed. Pass the number of locations already received for
    /// this scan ID. Only report.locations is incremental. scan.candidates is
    /// omitted because it would repeat the paths of the Versions locations.
    pub fn game_search_update(
        &self,
        scan_id: &str,
        received: usize,
    ) -> Result<GameSearchStatus, CommandError> {
        self.version_scan_task(scan_id)?.update_since(received)
    }

    /// Coalesced wakeups for native observers. Subscribe before reading the
    /// initial status; the signal carries no cloned pools or file paths.
    pub fn subscribe_version_scan(
        &self,
        scan_id: &str,
    ) -> Result<tokio::sync::watch::Receiver<()>, CommandError> {
        Ok(self.version_scan_task(scan_id)?.changes())
    }

    fn version_scan_task(
        &self,
        scan_id: &str,
    ) -> Result<Arc<version_pools::ScanTask>, CommandError> {
        let guard = self.version_scan.lock().unwrap();
        match guard.as_ref() {
            Some(task) if task.id == scan_id => Ok(Arc::clone(task)),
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
        let data_dir = self.require_data_dir()?;
        let mut classified = version_pools::add_root(data_dir, &request)?;
        if classified.snapshot.pool.kind == ylmcl_contract::VersionPoolKind::Managed {
            let id = &classified.snapshot.pool.pool_id;
            let instance = instances::load(data_dir, id)?;
            version_pools::attach_managed_version(&instance, &mut classified.snapshot);
            return Ok(classified.snapshot);
        }
        // A root registration does not project a selected game per row.
        // Keep the launcher-document error path, but validate it once here.
        let mut validated = false;
        Ok(version_pools::register_pool(
            classified,
            |root, entry, parts| {
                let (instance, _guard) = crate::instance_service::register_local(
                    data_dir,
                    &self.coordination,
                    root,
                    &entry.version_id,
                    parts,
                )?;
                if !validated {
                    instances::launcher_state(data_dir)?;
                    validated = true;
                }
                if instances::pack_candidate::visible(&instance).unwrap_or(false) {
                    version_pools::personalize(&instance, entry);
                }
                Ok(instance.document.id)
            },
        ))
    }

    pub fn host_memory_capacity(&self) -> Result<ylmcl_contract::HostMemoryCapacity, CommandError> {
        crate::launch_settings::host_capacity()
    }

    pub fn version_memory_preview(
        &self,
        instance_id: &str,
        memory: Option<MemorySetting>,
    ) -> Result<VersionMemoryPreview, CommandError> {
        let instance = instances::load(self.require_data_dir()?, instance_id)?;
        let mut draft = instance.document.settings.clone();
        if memory.is_some() {
            draft.memory = memory;
        }
        let effective = self.launch_defaults()?.effective(&draft);
        crate::launch_settings::memory_preview(&effective, &instance)
    }

    pub fn draft_memory_preview(
        &self,
        instance_id: &str,
        draft: &VersionSettingsOverrides,
    ) -> Result<VersionMemoryPreview, CommandError> {
        let instance = instances::load(self.require_data_dir()?, instance_id)?;
        let effective = self.launch_defaults()?.effective(draft);
        crate::launch_settings::memory_preview(&effective, &instance)
    }

    pub fn version_cover(&self, instance_id: &str) -> Result<VersionCover, CommandError> {
        let instance = instances::load(self.require_data_dir()?, instance_id)?;
        version_pools::instance_cover(&instance, &mut Default::default(), None)
            .map(|(cover, _)| cover)
    }

    /// Resolve a registered row's cover, automatic classification, explicit
    /// classification, and favorite from the same record, even before install.
    pub fn instance_card(&self, id: &str) -> Result<InstanceCard, CommandError> {
        let instance = instances::load(self.require_data_dir()?, id)?;
        Self::loaded_card(&instance, &mut Default::default(), None)
    }

    pub(crate) fn loaded_card(
        instance: &instances::LoadedInstance,
        dirs: &mut version_pools::CoverDirectories,
        marker: Option<(PathBuf, serde_json::Value)>,
    ) -> Result<InstanceCard, CommandError> {
        let (cover, automatic_category) = version_pools::instance_cover(instance, dirs, marker)?;
        let settings = &instance.document.settings;
        Ok(InstanceCard {
            cover,
            automatic_category,
            category_override: settings.category,
            favorite: settings.favorite.unwrap_or(false),
            description: settings.description.clone(),
        })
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
        let instance = instances::load(data_dir, instance_id)?;
        let version_dir = instance.version_dir(&instance.runtime_version()?);
        let kind = if image_path == version_settings::cover_file(data_dir, instance_id) {
            VersionCoverKind::CustomImage
        } else {
            VersionCoverKind::PlayerImage
        };
        let stored_pack = image_path == instance.dir.join("pack-cover.png");
        let managed_game = instance.dir.join("game");
        let managed_art = image_path
            .strip_prefix(&managed_game)
            .ok()
            .is_some_and(|relative| {
                version_pools::COVER_PATHS
                    .iter()
                    .any(|name| relative == Path::new(name))
                    || version_pools::local_cover_file(&managed_game).as_deref() == Some(image_path)
            });
        let root = if kind == VersionCoverKind::CustomImage {
            data_dir
        } else if stored_pack || managed_art {
            // Bind to the resolved registration, including prior storage roots.
            // Keep the instance directory itself inside the canonical path check.
            if instance.dir.starts_with(data_dir) {
                data_dir
            } else {
                instance.dir.parent().ok_or_else(invalid)?
            }
        } else {
            version_dir.as_path()
        };
        let relative = image_path.strip_prefix(root).map_err(|_| invalid())?;
        if kind == VersionCoverKind::PlayerImage
            && !stored_pack
            && !managed_art
            && !version_pools::COVER_PATHS
                .iter()
                .any(|name| relative == Path::new(name))
            && version_pools::local_cover_file(&version_dir).as_deref() != Some(image_path)
        {
            return Err(invalid());
        }
        let root = root.canonicalize().map_err(|_| invalid())?;
        let image = image_path.canonicalize().map_err(|_| invalid())?;
        if image != root.join(relative) {
            return Err(invalid());
        }
        let file = File::open(image).map_err(|_| invalid())?;
        let len = file.metadata().map_err(|_| invalid())?.len();
        if len > MAX_BYTES {
            return Err(invalid());
        }
        let mut bytes = Vec::with_capacity(len as usize);
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| invalid())?;
        if bytes.len() as u64 > MAX_BYTES || !version_pools::is_cover_image(&bytes) {
            return Err(invalid());
        }
        Ok(bytes)
    }

    pub fn version_settings(
        &self,
        request: &GetVersionSettingsRequest,
    ) -> Result<VersionSettingsResponse, CommandError> {
        let instance = instances::load(self.require_data_dir()?, &request.instance_id)?;
        Ok(version_settings::response(&instance))
    }

    /// Read the overview form and its effective title from a single record.
    pub fn instance_presentation(
        &self,
        id: &str,
    ) -> Result<(VersionSettingsResponse, String), CommandError> {
        let instance = instances::load(self.require_data_dir()?, id)?;
        Ok((
            version_settings::response(&instance),
            instance.display_name().into(),
        ))
    }

    /// Show the actual deletion scope using a witness that can cross CLI
    /// process boundaries. Only this operation inventories the removal scope.
    pub fn local_version_delete_preview(
        &self,
        request: &LocalVersionDeletePreviewRequest,
    ) -> Result<LocalVersionDeletePreview, CommandError> {
        self.review_local_version_delete(request, |_, _| true)
    }

    /// Report the resolved scope and entries examined without issuing a token.
    /// Returning false abandons the read-only walk and releases its locks.
    pub fn review_local_version_delete(
        &self,
        request: &LocalVersionDeletePreviewRequest,
        progress: impl Fn(&LocalVersionDeletePreview, usize) -> bool,
    ) -> Result<LocalVersionDeletePreview, CommandError> {
        let instance = instances::load(self.require_data_dir()?, &request.instance_id)?;
        VersionDeletion::observe(&instance)?.reviewed(progress)
    }

    pub fn delete_local_version_confirmed(
        &self,
        request: DeleteLocalVersionRequest,
    ) -> Result<DeleteLocalVersionResponse, CommandError> {
        self.delete_local_version_with_progress(request, |_| {})
    }

    pub fn delete_local_version_with_progress(
        &self,
        request: DeleteLocalVersionRequest,
        report: impl Fn(VersionRemovalProgress),
    ) -> Result<DeleteLocalVersionResponse, CommandError> {
        let data_dir = self.require_data_dir()?;
        let instance = instances::load(data_dir, &request.instance_id)?;
        // Do not create a lock inside a missing or redirected game directory.
        let before = VersionDeletion::confirmed(&instance, &request)?;
        let owner = runtime::BusyOwner::Config("delete version".into());
        let scope = runtime::SessionScope::for_instance(&instance);
        let _metadata = if instance.is_local() {
            Some(runtime::ScopeGuard::acquire(
                &self.coordination,
                runtime::SessionScope::for_instance_metadata(&instance),
                owner.clone(),
            )?)
        } else {
            None
        };
        let guard = if before.directory.is_some() {
            Some(runtime::GameWriteGuard::acquire(
                &self.coordination,
                scope.clone(),
                owner,
            )?)
        } else {
            None
        };
        let instance = instances::load(data_dir, &request.instance_id)?;
        let confirmed = VersionDeletion::confirmed(&instance, &request)?;
        let contents = confirmed
            .directory
            .map(|_| {
                Inventory::inspect_with(
                    &confirmed.preview.version_dir,
                    confirmed.preview.managed,
                    true,
                    &|seen| {
                        report(VersionRemovalProgress::Checking(seen));
                        true
                    },
                )
            })
            .transpose()?;
        let progress = |removed, total| report(VersionRemovalProgress::Removing { removed, total });
        if request
            .confirmation
            .split_once('.')
            .map(|(_, digest)| digest)
            != contents.as_ref().map(|files| files.digest.as_str())
        {
            return Err(VersionDeletion::changed());
        }
        if instance.is_local() {
            instances::delete_local_version(
                &instance,
                &confirmed.manifest,
                &request.confirmed_path,
                confirmed.directory.zip(contents.as_ref()),
                &progress,
            )?;
        } else {
            instances::remove_managed_version_contents(
                &instance,
                &request.confirmed_path,
                &scope.lock_path,
                contents.as_ref().ok_or_else(VersionDeletion::changed)?,
                &progress,
            )?;
            drop(guard);
            instances::finish_managed_version_delete(&scope.lock_path, &instance.dir)?;
        }
        Ok(DeleteLocalVersionResponse {
            instance_id: request.instance_id,
            deleted_path: request.confirmed_path,
            directory_deleted: confirmed.directory.is_some(),
        })
    }

    /// Replace the whole override document for one version; absent fields
    /// become "inherit" again.
    pub fn set_version_settings(
        &self,
        request: SetVersionSettingsRequest,
    ) -> Result<VersionSettingsResponse, CommandError> {
        let instance = self.change_version_settings(&request.instance_id, |settings| {
            *settings = request.settings;
        })?;
        Ok(version_settings::response(&instance))
    }

    /// Merge changes from the launch-options form into the current instance.
    /// Unchanged fields and fields owned by separate editors are not written.
    /// If an edited field changed since the form loaded, keep the whole
    /// transaction unchanged so the player can reread it before deciding.
    pub fn save_instance_launch_options(
        &self,
        id: &str,
        expected: &VersionSettingsOverrides,
        draft: &VersionSettingsOverrides,
    ) -> Result<VersionSettingsResponse, CommandError> {
        let instance = self.try_change_version_settings(id, |current| {
            merge_settings_fields! { current, expected, draft;
                memory => "内存分配",
                window => "游戏窗口模式",
                window_title => "游戏窗口标题",
                smart_tuning => "YLMCL 智能调优参数",
                process_priority => "游戏进程优先级",
                gc => "垃圾收集策略",
                jvm_arguments => "Java 虚拟机参数",
                game_arguments => "游戏参数",
                pre_launch_command => "实例启动前命令",
                pre_launch_wait => "执行顺序",
                isolation_policy => "实例目录隔离",
                auto_join_server => "自动进入服务器",
                disable_mod_updates => "Mod 更新",
                pre_launch_file_check => "启动前文件复核",
            }
            Ok(())
        })?;
        Ok(version_settings::response(&instance))
    }

    /// Merge the overview editor's fields while retaining the launch, login,
    /// Java, and note fields owned by their respective editors. Return the
    /// effective name from this same transaction (including a reset to auto).
    pub fn save_instance_presentation(
        &self,
        id: &str,
        expected: &VersionSettingsOverrides,
        draft: &VersionSettingsOverrides,
    ) -> Result<(VersionSettingsResponse, String), CommandError> {
        let instance = self.try_change_version_settings(id, |current| {
            merge_settings_fields! { current, expected, draft;
                display_name => "实例名称",
                description => "实例简介",
                favorite => "收藏状态",
                category => "实例分类",
                custom_info => "游戏内版本信息",
            }
            Ok(())
        })?;
        Ok((
            version_settings::response(&instance),
            instance.display_name().into(),
        ))
    }

    /// Read the login policy and the fallback name from one version document.
    pub fn game_login(&self, id: &str) -> Result<GameLogin, CommandError> {
        let item = instances::load(self.require_data_dir()?, id)?;
        Ok(GameLogin::from_item(&item))
    }

    /// Save just the login override; never replace a concurrently edited version document.
    pub fn save_instance_login_policy(
        &self,
        id: &str,
        expected: Option<ylmcl_contract::VersionLogin>,
        next: Option<ylmcl_contract::VersionLogin>,
    ) -> Result<Option<ylmcl_contract::VersionLogin>, CommandError> {
        self.save_game_login(id, expected, next, None)
            .map(|info| info.policy)
    }

    /// A single compare-and-set for the chosen policy and its displayed
    /// offline identity. Account selection is never changed by this edit.
    pub fn save_game_login(
        &self,
        id: &str,
        expected: Option<ylmcl_contract::VersionLogin>,
        next: Option<ylmcl_contract::VersionLogin>,
        name: Option<(ylmcl_contract::OfflineIdentity, String)>,
    ) -> Result<GameLogin, CommandError> {
        if name.is_some() && next != Some(ylmcl_contract::VersionLogin::Offline) {
            return Err(CommandError::invalid_argument(
                "只有选择离线登录时可以更改离线玩家名。",
            ));
        }
        if let Some(ylmcl_contract::VersionLogin::Online {
            account_id: Some(key),
        }) = &next
        {
            let accounts = self.accounts()?;
            if key.starts_with("offline-")
                || !accounts.accounts.iter().any(|a| &a.account_id == key)
            {
                return Err(CommandError::invalid_argument(
                    "请选择仍保存在本机的在线账号。",
                ));
            }
        }
        let changed = self.try_change_login_and_settings(id, name, |s| {
            if s.login != expected {
                return Err(CommandError::invalid_argument(
                    "登录方式已在别处更改，请重新读取。",
                ));
            }
            s.login = next;
            Ok(())
        })?;
        Ok(GameLogin::from_item(&changed))
    }

    pub fn set_play_note(
        &self,
        id: &str,
        previous: Option<String>,
        next: Option<String>,
    ) -> Result<VersionSettingsResponse, CommandError> {
        let game = self.try_change_version_settings(id, move |settings| {
            if settings.play_note != previous {
                return Err(CommandError::invalid_argument(
                    "这张便签已在别处修改，请重新打开核对。",
                ));
            }
            settings.play_note = next.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            Ok(())
        })?;
        Ok(version_settings::response(&game))
    }

    pub(crate) fn change_version_settings(
        &self,
        instance_id: &str,
        update: impl FnOnce(&mut VersionSettingsOverrides),
    ) -> Result<instances::LoadedInstance, CommandError> {
        self.try_change_version_settings(instance_id, |s| {
            update(s);
            Ok(())
        })
    }
    pub(crate) fn try_change_version_settings(
        &self,
        instance_id: &str,
        update: impl FnOnce(&mut VersionSettingsOverrides) -> Result<(), CommandError>,
    ) -> Result<instances::LoadedInstance, CommandError> {
        self.try_change_login_and_settings(instance_id, None, update)
    }

    fn try_change_login_and_settings(
        &self,
        instance_id: &str,
        name: Option<(ylmcl_contract::OfflineIdentity, String)>,
        update: impl FnOnce(&mut VersionSettingsOverrides) -> Result<(), CommandError>,
    ) -> Result<instances::LoadedInstance, CommandError> {
        let data_dir = self.require_data_dir()?;
        let _document = version_settings::lock(data_dir, instance_id)?;
        let mut instance = instances::load(data_dir, instance_id)?;
        let mut identity_guard = None;
        if let Some((before, name)) = name {
            if instance.preserves_existing_layout() || before != instance.document.identity {
                return Err(CommandError::invalid_argument(
                    "离线身份或游戏位置已变化，请重新读取后再试。",
                ));
            }
            if name.trim() != before.name {
                identity_guard = Some(runtime::ScopeGuard::acquire(
                    &self.coordination,
                    runtime::SessionScope::for_instance_metadata(&instance),
                    runtime::BusyOwner::Config("offline identity".into()),
                )?);
                instance.document.identity = instances::edited_identity(&name)?;
            }
        }
        let mut settings = instance.document.settings.clone();
        update(&mut settings)?;
        settings.validate()?;
        if settings.memory != instance.document.settings.memory {
            crate::launch_settings::validate_fixed_setting(settings.memory)?;
        }
        if let ylmcl_contract::JavaSelection::Path { path } = &mut settings.java {
            *path = std::path::absolute(&*path).unwrap_or_else(|_| path.clone());
        }
        let _layout_guard =
            if instance.document.settings.isolation_policy != settings.isolation_policy {
                let scope = runtime::SessionScope::for_instance(&instance);
                let owner = runtime::BusyOwner::Config("version isolation".into());
                let game = runtime::GameWriteGuard::acquire(&self.coordination, scope, owner)?;
                let decision = match settings.isolation_policy {
                    Some(policy) => instance.resolve_isolation(policy)?,
                    None if instance.preserves_existing_layout() => {
                        instance.detected_version_isolation()?
                    }
                    None => instance
                        .resolve_isolation(instances::launcher_isolation_policy(data_dir)?)?,
                };
                if instance.preserves_existing_layout() {
                    instance.ensure_version_isolation_change(
                        instance.effective_isolation(),
                        Some(decision),
                    )?;
                } else {
                    instances::ensure_isolation_change(&instance, decision)?;
                }
                if !instance.is_local() {
                    instance.document.resolved_isolation =
                        instance.is_installed().then_some(decision);
                }
                Some(game)
            } else {
                None
            };
        if identity_guard.is_some() || instance.document.settings != settings {
            instance.document.settings = settings;
            instances::write_document(&mut instance)?;
        }
        Ok(instance)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct GameLogin {
    pub policy: Option<ylmcl_contract::VersionLogin>,
    pub editable: Option<ylmcl_contract::OfflineIdentity>,
}
impl GameLogin {
    fn from_item(item: &instances::LoadedInstance) -> Self {
        Self {
            policy: item.document.settings.login.clone(),
            editable: (!item.preserves_existing_layout()).then(|| item.document.identity.clone()),
        }
    }
}

#[cfg(test)]
mod login_tests {
    use super::*;
    use ylmcl_contract::{CreateInstanceRequest, VersionLogin};
    #[test]
    fn changing_offline_name_is_atomic_and_rejects_concurrent_identity_and_policy_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let service = AppService::new(crate::AppConfig {
            data_dir: Some(tmp.path().into()),
            ..Default::default()
        })
        .unwrap();
        let item = service
            .create_instance(CreateInstanceRequest::new("山谷", "1.21.1"))
            .unwrap();
        let id = &item.id;
        let initial = service.game_login(id).unwrap();
        let offline = Some(VersionLogin::Offline);
        let before = initial.editable.clone().unwrap();
        let change = |name: &str| {
            service.save_game_login(
                id,
                None,
                offline.clone(),
                Some((before.clone(), name.into())),
            )
        };
        assert!(change(" ").is_err());
        assert_eq!(service.game_login(id).unwrap(), initial);
        let saved = change("Moss").unwrap();
        assert_ne!(saved.editable.as_ref().unwrap().uuid, before.uuid);
        assert_eq!(saved.editable.as_ref().unwrap().name, "Moss");
        assert_eq!(saved.policy, offline);
        assert!(change("NewName").is_err());
        assert!(service
            .save_game_login(
                id,
                None,
                offline.clone(),
                Some((saved.editable.clone().unwrap(), "stale".into()))
            )
            .is_err());
        assert_eq!(service.game_login(id).unwrap(), saved);
        assert_eq!(service.instance(id).unwrap().components, item.components);
    }
}
