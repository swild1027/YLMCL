//! Instance application use cases. Persistence stays in instances, process
//! ownership in runtime; this module composes them without transport knowledge.
use crate::{instances, runtime, AppService};
use ylmcl_contract::{
    CommandError, CreateInstanceRequest, ErrorCode, InstanceSummary, LauncherStateDto,
    ListInstancesResponse, RenameInstanceRequest, SelectInstanceRequest,
    SetInstanceIsolationRequest, SetLauncherIsolationRequest, SetLauncherSettingsRequest,
    StartInstallRequest, StartInstallResponse,
};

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
        let registry = instances::load_registry(data_dir, instances::RegistryWrite::ReadOnly)?;
        Ok(created.summary(registry.selected_instance_id.as_deref() == Some(created.id())))
    }

    /// Every readable instance plus an explicit list of documents that could
    /// not be read or migrated. An unreadable document is never dropped.
    pub fn list_instances(&self) -> Result<ListInstancesResponse, CommandError> {
        instances::list(self.require_data_dir()?)
    }

    /// One instance as persisted, with disk facts (installed) and selection.
    pub fn instance(&self, instance_id: &str) -> Result<InstanceSummary, CommandError> {
        let registry = instances::find_read_only(self.require_data_dir()?, instance_id)?;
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
        let registry = instances::find(data_dir, &request.instance_id)?;
        let instance = registry
            .find(&request.instance_id)
            .ok_or_else(|| {
                CommandError::invalid_argument("instance disappeared; refresh and retry")
            })?
            .clone();
        let scope = runtime::SessionScope::for_instance(&instance);
        let owner = runtime::BusyOwner::Config("rename".to_string());
        runtime::acquire_scope(&self.coordination, &scope, owner.clone())?;
        let result = instances::rename(data_dir, request);
        runtime::release_scope(&self.coordination, &scope, &owner);
        result
    }

    pub fn update_instance_config(
        &self,
        request: ylmcl_contract::UpdateInstanceConfigRequest,
    ) -> Result<InstanceSummary, CommandError> {
        let registry = instances::find(self.require_data_dir()?, &request.instance_id)?;
        let instance = registry
            .find(&request.instance_id)
            .ok_or_else(|| CommandError::invalid_argument("instance disappeared"))?;
        let scope = runtime::SessionScope::for_instance(instance);
        let owner = runtime::BusyOwner::Config("configuration".to_string());
        runtime::acquire_scope(&self.coordination, &scope, owner.clone())?;
        let result = instances::update_config(self.require_data_dir()?, request);
        runtime::release_scope(&self.coordination, &scope, &owner);
        result
    }

    pub fn instance_log_tail(&self, instance_id: &str) -> Result<String, CommandError> {
        use std::io::{Read, Seek, SeekFrom};
        let reports = self.list_instance_sessions(instance_id)?;
        let Some(latest) = reports.sessions.iter().max_by_key(|s| s.started_unix_ms) else {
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
        let mut file = std::fs::File::open(&log_path)
            .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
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
        Ok(runtime::redact_log_for_display(&bytes))
    }

    /// Persist which instance the launcher opens next.
    pub fn select_instance(
        &self,
        request: SelectInstanceRequest,
    ) -> Result<LauncherStateDto, CommandError> {
        instances::select(self.require_data_dir()?, request)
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
        instances::set_isolation(self.require_data_dir()?, request)
    }

    /// Change the launcher-level default. Existing instances keep the decision
    /// recorded by their last install; nothing is migrated implicitly.
    pub fn set_launcher_isolation_policy(
        &self,
        request: SetLauncherIsolationRequest,
    ) -> Result<LauncherStateDto, CommandError> {
        instances::set_launcher_isolation_policy(self.require_data_dir()?, request)
    }

    /// Freeze-side setter for the M5 grouped settings. It validates the values
    /// and persists them in `launcher.json`; no download or instance behaviour
    /// changes until M5-1 wires the consumers.
    pub fn set_launcher_settings(
        &self,
        request: SetLauncherSettingsRequest,
    ) -> Result<LauncherStateDto, CommandError> {
        instances::set_launcher_settings(self.require_data_dir()?, request)
    }

    /// The install request an instance's own document implies. A transport
    /// that needs to subscribe before starting the job can build the request
    /// here, subscribe, and then call `start_install`.
    pub fn instance_install_request(
        &self,
        instance_id: &str,
    ) -> Result<StartInstallRequest, CommandError> {
        let registry = instances::find(self.require_data_dir()?, instance_id)?;
        let instance = registry.find(instance_id).ok_or_else(|| {
            CommandError::invalid_argument("instance disappeared; refresh and retry")
        })?;
        instance.ensure_supported_install()?;
        Ok(StartInstallRequest {
            version: instance.game_version()?,
            game_dir: instance.game_dir(),
            cache: None,
            concurrency: None,
            source_mode: None,
            instance_id: Some(instance_id.to_string()),
            installer_java: None,
            installer_sha1: None,
        })
    }

    /// Install the instance's own base version into the instance's own game
    /// directory. The request carries the instance id so the same exclusion
    /// applies as for a launch.
    pub fn start_instance_install(
        &self,
        instance_id: &str,
    ) -> Result<StartInstallResponse, CommandError> {
        self.start_install(self.instance_install_request(instance_id)?)
    }
}
