//! Instance application use cases. Persistence stays in instances, process
//! ownership in runtime; this module composes them without transport knowledge.
use std::path::{Path, PathBuf};

use crate::{instances, runtime, version_pools, AppService};
use ylmcl_contract::{
    CommandError, CreateInstanceRequest, ErrorCode, InstanceComponent, InstanceSummary,
    LauncherStateDto, ListInstancesResponse, RenameInstanceRequest, SelectInstanceRequest,
    SetInstanceIsolationRequest, SetLauncherIsolationRequest, SetLauncherSettingsRequest,
    StartInstallRequest, StartInstallResponse,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceDirectories {
    pub game_root: PathBuf,
    pub version_dir: PathBuf,
    pub writable_dir: PathBuf,
    /// An external pool shares this directory with other versions.
    pub shared_writable_dir: bool,
}

/// A display snapshot. Card failures are per row and never hide a game.
pub struct InstanceShelf {
    pub rows: Vec<(InstanceSummary, Result<crate::InstanceCard, CommandError>)>,
    pub issues: Vec<ylmcl_contract::InstanceIssue>,
    pub storage_attention: Option<crate::storage_center::Area>,
}

/// Registration has three consumers (one game, a selected root and discovery).
/// Keep identity checks and the per-instance metadata lease identical.
pub(crate) fn register_local(
    data_dir: &Path,
    coordination: &runtime::SharedCoordination,
    game_root: &Path,
    folder: &str,
    components: Vec<InstanceComponent>,
) -> Result<(instances::LoadedInstance, runtime::ScopeGuard), CommandError> {
    let (layout, id) = instances::local_layout(game_root, folder)?;
    let scope = runtime::SessionScope::for_local_metadata(data_dir, &id);
    let owner = runtime::BusyOwner::Config("register local version".to_string());
    let guard = runtime::ScopeGuard::acquire(coordination, scope, owner)?;
    Ok((
        instances::register_local_version(data_dir, layout, id, components)?,
        guard,
    ))
}

impl AppService {
    /// Create the first persisted instance document. The returned id is stable
    /// and unrelated to the display name and game version; its directory is
    /// derived from the id alone.
    pub fn create_instance(
        &self,
        request: CreateInstanceRequest,
    ) -> Result<InstanceSummary, CommandError> {
        let data_dir = self.require_data_dir()?;
        let created = instances::create(data_dir, request)?;
        let selection = instances::launcher_state(data_dir)
            .ok()
            .and_then(|state| state.selected_instance_id);
        Ok(created.summary(selection.as_deref() == Some(created.id())))
    }

    /// Register a discovered folder in place. Discovery supplies the observed
    /// components, or an empty list for an unreadable version.
    pub fn register_local_version(
        &self,
        game_root: &Path,
        folder: &str,
        components: Vec<InstanceComponent>,
    ) -> Result<InstanceSummary, CommandError> {
        let data_dir = self.require_data_dir()?;
        let (instance, _guard) =
            register_local(data_dir, &self.coordination, game_root, folder, components)?;
        let selection = instances::launcher_state(data_dir)?.selected_instance_id;
        Ok(instance.summary(selection.as_deref() == Some(instance.id())))
    }

    /// Preview the external version directory a delete confirmation will remove.
    pub fn local_version_delete_path(&self, instance_id: &str) -> Result<PathBuf, CommandError> {
        instances::local_delete_path(&instances::load(self.require_data_dir()?, instance_id)?)
    }

    /// Resolve the directories used for opening folders and addressing game data.
    pub fn instance_directories(
        &self,
        instance_id: &str,
    ) -> Result<InstanceDirectories, CommandError> {
        let instance = instances::load(self.require_data_dir()?, instance_id)?;
        let version = instance.runtime_version()?;
        let game_root = instance.game_dir();
        let writable_dir = instance.writable_game_dir(&version, instance.isolation_override()?);
        Ok(InstanceDirectories {
            version_dir: instance.version_dir(&version),
            shared_writable_dir: instance.is_local() && writable_dir == game_root,
            game_root,
            writable_dir,
        })
    }

    /// Every readable instance plus an explicit list of documents that could
    /// not be read. An unreadable document is never dropped.
    pub fn list_instances(&self) -> Result<ListInstancesResponse, CommandError> {
        let data = self.require_data_dir()?;
        Ok(
            version_pools::filter_visible_instances(data, instances::load_registry(data)?)
                .into_response(),
        )
    }

    /// Fold a committed game-root receipt back into a stale registry document on reopening.
    pub async fn open_instances(&self) -> Result<ListInstancesResponse, CommandError> {
        self.open_instances_with_storage()
            .await
            .map(|(list, _)| list)
    }

    /// Same scan and repair pass as open_instances. The optional area permits
    /// a direct remedy without a second disk traversal or changing the wire DTO.
    pub async fn open_instances_with_storage(
        &self,
    ) -> Result<(ListInstancesResponse, Option<crate::storage_center::Area>), CommandError> {
        self.open_registry(|registry| {
            let attention = registry.storage_attention;
            (registry.into_response(), attention)
        })
        .await
    }

    pub async fn open_instance_shelf(&self) -> Result<InstanceShelf, CommandError> {
        self.open_registry(|registry| {
            let mut dirs = version_pools::CoverDirectories::default();
            let rows = registry
                .instances
                .iter()
                .map(|instance| {
                    let selected = registry.selected_instance_id.as_deref() == Some(instance.id());
                    let mut marker = None;
                    let summary = instance
                        .summary_observing(selected, |path, json| marker = Some((path, json)));
                    (summary, Self::loaded_card(instance, &mut dirs, marker))
                })
                .collect();
            InstanceShelf {
                rows,
                issues: registry.issues,
                storage_attention: registry.storage_attention,
            }
        })
        .await
    }

    async fn open_registry<T: Send + 'static>(
        &self,
        project: fn(instances::Registry) -> T,
    ) -> Result<T, CommandError> {
        let base = self.require_data_dir()?.to_owned();
        let worker_error =
            |e: tokio::task::JoinError| CommandError::new(ErrorCode::InstallFailed, e.to_string());
        let (mut registry, pending) = tokio::task::spawn_blocking(move || {
            let mut registry =
                version_pools::filter_visible_instances(&base, instances::load_registry(&base)?);
            let mut pending = Vec::new();
            for (index, game) in registry.instances.iter().enumerate() {
                if game.preserves_existing_layout() {
                    continue;
                }
                match ylmcl_storage::revision::read_head(&game.game_dir(), game.id()) {
                    Ok(Some(head)) if game.last_publication() != Some(&head.publication) => {
                        pending.push(index)
                    }
                    Err(e) => registry.issues.push(ylmcl_contract::InstanceIssue {
                        path: game.instance_file(),
                        message: e.to_string(),
                    }),
                    _ => {}
                }
            }
            Ok::<_, CommandError>((registry, pending))
        })
        .await
        .map_err(worker_error)??;
        for i in pending {
            let instance = &mut registry.instances[i];
            if let Err(e) = instances::reconcile_install(instance).await {
                registry.issues.push(ylmcl_contract::InstanceIssue {
                    path: instance.instance_file(),
                    message: e.message,
                });
            }
        }
        tokio::task::spawn_blocking(move || project(registry))
            .await
            .map_err(worker_error)
    }

    /// Recheck one explicit selection using the library's visibility rules.
    /// A persisted server association does not override a later exclusion.
    pub fn visible_instance(&self, instance_id: &str) -> Result<InstanceSummary, CommandError> {
        let data = self.require_data_dir()?;
        let registry =
            version_pools::filter_visible_instances(data, instances::find(data, instance_id)?);
        let game = registry
            .find(instance_id)
            .ok_or_else(|| CommandError::invalid_argument("这个实例已隐藏，请回到实例库核对。"))?;
        Ok(game.summary(registry.selected_instance_id.as_deref() == Some(instance_id)))
    }

    /// One instance as persisted, with disk facts (installed) and selection.
    pub fn instance(&self, instance_id: &str) -> Result<InstanceSummary, CommandError> {
        let registry = instances::find(self.require_data_dir()?, instance_id)?;
        let instance = registry.find(instance_id).ok_or_else(|| {
            CommandError::invalid_argument("instance disappeared; refresh and retry")
        })?;
        Ok(instance.summary(registry.selected_instance_id.as_deref() == Some(instance_id)))
    }

    /// Change only the display label. The id, directory, version and identity
    /// stay exactly as they were.
    pub fn rename_instance(
        &self,
        request: RenameInstanceRequest,
    ) -> Result<InstanceSummary, CommandError> {
        let data_dir = self.require_data_dir()?;
        let instance = instances::load(data_dir, &request.instance_id)?;
        let scope = runtime::SessionScope::for_instance_metadata(&instance);
        let owner = runtime::BusyOwner::Config("rename".to_string());
        let _guard = runtime::ScopeGuard::acquire(&self.coordination, scope, owner)?;
        instances::rename(data_dir, request)
    }

    pub fn update_instance_config(
        &self,
        request: ylmcl_contract::UpdateInstanceConfigRequest,
    ) -> Result<InstanceSummary, CommandError> {
        let instance = instances::load(self.require_data_dir()?, &request.instance_id)?;
        let scope = runtime::SessionScope::for_instance_metadata(&instance);
        let owner = runtime::BusyOwner::Config("configuration".to_string());
        let _guard = runtime::ScopeGuard::acquire(&self.coordination, scope, owner)?;
        instances::update_config(self.require_data_dir()?, request)
    }

    pub async fn explain_material(
        &self,
        id: &str,
        relative: Option<&str>,
    ) -> Result<Option<ylmcl_contract::MaterialExplanation>, CommandError> {
        let mut game = instances::load(self.require_data_dir()?, id)?;
        let root = game.game_dir();
        if game.preserves_existing_layout() || !root.join(".ylmcl/revisions").is_dir() {
            return Ok(None);
        }
        instances::reconcile_install(&mut game).await?;
        let lease = ylmcl_orchestrator::lock_client_root(&root)
            .await
            .map_err(crate::install_events::install_error)?;
        let Some(manifest) = lease
            .manifest(id)
            .await
            .map_err(crate::install_events::install_error)?
        else {
            return Ok(None);
        };
        let key = relative
            .map(|r| ylmcl_core::SafeRelativePath::parse(r).map(|p| p.as_str().to_lowercase()))
            .transpose()
            .map_err(|e| CommandError::invalid_argument(e.to_string()))?;
        let material = key.as_ref().and_then(|k| manifest.materials.get(k));
        Ok(Some(ylmcl_contract::MaterialExplanation {
            publication: manifest.head.publication,
            number: manifest.head.number,
            isolated: manifest.head.isolated,
            documents: manifest.documents,
            total: manifest.materials.len(),
            examples: std::iter::once(manifest.head.marker.to_string_lossy().replace('\\', "/"))
                .chain(
                    manifest
                        .materials
                        .keys()
                        .filter(|k| k.starts_with("libraries/"))
                        .take(3)
                        .cloned(),
                )
                .collect(),
            path: key,
            sha1: material.map(|m| m.sha1.clone()),
            owned: material.map(|m| m.owned),
        }))
    }

    pub fn instance_log_tail(&self, instance_id: &str) -> Result<String, CommandError> {
        self.session_log_tail(instance_id, None)
    }

    pub fn session_log_tail(
        &self,
        instance_id: &str,
        session_id: Option<&str>,
    ) -> Result<String, CommandError> {
        self.read_log_tail(instance_id, session_id, false)
    }

    /// Explicit copy from an exit prompt. Never fall back to another session,
    /// another instance in the same game tree, or a log supplied by a receipt.
    pub fn failed_session_log(
        &self,
        instance_id: &str,
        session_id: &str,
    ) -> Result<String, CommandError> {
        self.read_log_tail(instance_id, Some(session_id), true)
    }

    fn read_log_tail(
        &self,
        instance_id: &str,
        session_id: Option<&str>,
        strict: bool,
    ) -> Result<String, CommandError> {
        use std::io::{Read, Seek, SeekFrom};
        let reports = self.list_instance_sessions(instance_id)?;
        let logs = reports
            .sessions
            .iter()
            .filter(|session| session_id.is_none_or(|id| session.session_id == id));
        let Some(latest) = logs.max_by_key(|s| s.started_unix_ms) else {
            if session_id.is_some() {
                return Err(CommandError::invalid_argument(
                    "这份游戏中找不到指定运行记录。",
                ));
            }
            return Ok(String::new());
        };
        let instance = self.instance(instance_id)?;
        let log_root = instance
            .game_dir
            .join(".ylmcl")
            .join("logs")
            .canonicalize()
            .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
        let log_path = latest
            .log_path
            .canonicalize()
            .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
        if !log_path.starts_with(&log_root) {
            return Err(CommandError::invalid_argument(
                "session log is outside this instance",
            ));
        }
        let mut file = if strict {
            let root = instance
                .game_dir
                .canonicalize()
                .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
            if latest.instance_id.as_deref() != Some(instance_id)
                || latest.state == ylmcl_contract::SessionState::Started
                || log_path
                    != root
                        .join(".ylmcl")
                        .join("logs")
                        .join(format!("{}.log", latest.session_id))
            {
                return Err(CommandError::invalid_argument("无法确认本次日志的来源。"));
            }
            let mut f = ylmcl_storage::deployment::open_independent_source(&log_path)
                .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
            let header = format!(
                "session: {}\ninstance: {}\n",
                latest.session_id, instance_id
            );
            let mut bytes = vec![0u8; header.len()];
            if f.read_exact(&mut bytes).is_err() || bytes != header.as_bytes() {
                return Err(CommandError::invalid_argument("日志与本次运行不匹配。"));
            }
            f
        } else {
            std::fs::File::open(&log_path)
                .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?
        };
        let len = file
            .metadata()
            .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?
            .len();
        file.seek(SeekFrom::Start(len.saturating_sub(32768)))
            .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
        let mut bytes = Vec::new();
        file.take(32768)
            .read_to_end(&mut bytes)
            .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
        // A partial leading line can start after a password flag. Start at
        // the next complete line so the redactor has its preceding context.
        let bytes = if len > 32768 {
            bytes
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(&[][..], |end| &bytes[end + 1..])
        } else {
            &bytes
        };
        Ok(crate::session_log::redact_for_display(bytes))
    }

    /// Called by the desktop window observer after it has matched the running
    /// game to its launch request. The common path does not rewrite settings
    /// when the player reopens the same instance.
    pub fn remember_game_window(&self, id: &str) -> Result<(), CommandError> {
        if self.launcher_state()?.selected_instance_id.as_deref() != Some(id) {
            self.select_instance(SelectInstanceRequest {
                instance_id: id.into(),
            })?;
        }
        Ok(())
    }

    /// Explicit selection remains available to existing API and CLI callers.
    pub fn select_instance(
        &self,
        request: SelectInstanceRequest,
    ) -> Result<LauncherStateDto, CommandError> {
        let data_dir = self.require_data_dir()?;
        let _guard =
            self.lock_local_metadata(data_dir, &request.instance_id, "select local version")?;
        instances::select(data_dir, request)
    }

    pub fn launcher_state(&self) -> Result<LauncherStateDto, CommandError> {
        instances::launcher_state(self.require_data_dir()?)
    }

    /// Set one instance's explicit isolation policy, or return it to the
    /// launcher default. An instance that already holds user files refuses a
    /// layout change instead of moving anything.
    pub fn set_instance_isolation(
        &self,
        request: SetInstanceIsolationRequest,
    ) -> Result<InstanceSummary, CommandError> {
        let data_dir = self.require_data_dir()?;
        let instance = self.change_version_settings(&request.instance_id, |settings| {
            settings.isolation_policy = request.policy;
        })?;
        let selected = instances::launcher_state(data_dir)?.selected_instance_id;
        Ok(instance.summary(selected.as_deref() == Some(instance.id())))
    }

    fn lock_local_metadata(
        &self,
        data_dir: &Path,
        instance_id: &str,
        operation: &str,
    ) -> Result<Option<runtime::ScopeGuard>, CommandError> {
        let instance = instances::load(data_dir, instance_id)?;
        if !instance.is_local() {
            return Ok(None);
        }
        let scope = runtime::SessionScope::for_instance_metadata(&instance);
        let owner = runtime::BusyOwner::Config(operation.to_string());
        runtime::ScopeGuard::acquire(&self.coordination, scope, owner).map(Some)
    }

    /// Change the launcher-level default. Existing instances keep the decision
    /// recorded by their last install; nothing is migrated implicitly.
    pub fn set_launcher_isolation_policy(
        &self,
        request: SetLauncherIsolationRequest,
    ) -> Result<LauncherStateDto, CommandError> {
        instances::set_launcher_isolation_policy(self.require_data_dir()?, request)
    }

    /// Save the isolation draft only if no other launcher changed this policy.
    pub fn save_isolation_policy(
        &self,
        policy: ylmcl_contract::IsolationPolicy,
        expected: ylmcl_contract::IsolationPolicy,
    ) -> Result<(), CommandError> {
        instances::save_isolation_policy(self.require_data_dir()?, policy, expected)
    }

    pub fn portable_settings(&self) -> Result<ylmcl_contract::PortableSettings, CommandError> {
        instances::portable(self.require_data_dir()?)
    }
    pub fn restore_portable_settings(
        &self,
        prefs: ylmcl_contract::PortableSettings,
        expected: ylmcl_contract::PortableSettings,
    ) -> Result<(), CommandError> {
        let _update = self.settings_update.lock().unwrap();
        let policy = crate::install::download_policy(&self.config, Some(&prefs.transfers));
        instances::restore_portable(self.require_data_dir()?, prefs, expected)?;
        self.download_runtime
            .configure(&policy)
            .map_err(|e| CommandError::new(ylmcl_contract::ErrorCode::InstallFailed, e.to_string()))
    }

    /// Single read for the two inherited settings shown together in the editor.
    pub fn launch_preferences(
        &self,
    ) -> Result<
        (
            ylmcl_contract::LaunchDefaults,
            ylmcl_contract::IsolationPolicy,
        ),
        CommandError,
    > {
        instances::launch_preferences(self.require_data_dir()?)
    }

    pub fn launch_defaults(&self) -> Result<ylmcl_contract::LaunchDefaults, CommandError> {
        instances::launch_defaults(self.require_data_dir()?)
    }
    pub fn save_launch_defaults(
        &self,
        defaults: ylmcl_contract::LaunchDefaults,
        expected: ylmcl_contract::LaunchDefaults,
    ) -> Result<(), CommandError> {
        instances::save_launch_defaults(self.require_data_dir()?, defaults, expected)
    }
    /// Save launcher preferences and apply the live shared transfer budget.
    pub fn set_launcher_settings(
        &self,
        request: SetLauncherSettingsRequest,
    ) -> Result<LauncherStateDto, CommandError> {
        self.set_launcher_settings_if_unchanged(request, None)
    }
    pub fn set_launcher_settings_if_unchanged(
        &self,
        request: SetLauncherSettingsRequest,
        expected: Option<&ylmcl_contract::LauncherSettings>,
    ) -> Result<LauncherStateDto, CommandError> {
        let _update = self.settings_update.lock().unwrap();
        let state = instances::set_launcher_settings(self.require_data_dir()?, request, expected)?;
        self.download_runtime
            .configure(&crate::install::download_policy(
                &self.config,
                Some(&state.settings),
            ))
            .map_err(|error| {
                CommandError::new(ylmcl_contract::ErrorCode::InstallFailed, error.to_string())
            })?;
        Ok(state)
    }

    /// Install the instance's own base version into the instance's own game
    /// directory. The request carries the instance id so the same exclusion
    /// applies as for a launch.
    pub fn start_instance_install(
        &self,
        instance_id: &str,
    ) -> Result<StartInstallResponse, CommandError> {
        self.start_install(StartInstallRequest::for_instance(instance_id))
    }
}
