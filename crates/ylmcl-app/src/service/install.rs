//! Game install admission and supervision. Each attempt holds one directory lease.
use crate::{install, install_request, instances, job, job::Job, AppService, JobEvent, JobOutcome};
use std::{path::PathBuf, sync::Arc};
use ylmcl_contract::{
    CommandError, ErrorCode, ImportModpackRequest, ImportModpackResponse, SetInstanceLoaderRequest,
    StartInstallRequest, StartInstallResponse,
};

pub(crate) enum InstallAdmission {
    Started(StartInstallResponse),
    Waiting(Arc<Job>),
}

impl AppService {
    /// Declare or clear an instance's loader component. The previous marker
    /// keeps launching until the next install commits.
    pub fn set_instance_loader(
        &self,
        request: SetInstanceLoaderRequest,
    ) -> Result<ylmcl_contract::InstanceSummary, CommandError> {
        instances::set_loader(self.require_data_dir()?, request)
    }

    /// Import a local client pack as a new instance. Managed
    /// files are verified and overrides copied; the instance still needs the
    /// normal install job before it can launch.
    pub async fn import_modpack(
        &self,
        request: ImportModpackRequest,
    ) -> Result<ImportModpackResponse, CommandError> {
        let task = self.start_download(ylmcl_contract::DownloadRecipe::PreparePack(request))?;
        self.download_result(&task.task_id).await
    }

    /// Accept one install job and return its id immediately. Call
    /// `subscribe` before this if the caller must not miss events.
    ///
    /// The job owns the instance/game-directory scope until it terminates. A
    /// launch on the same scope is rejected while it runs, and a previous
    /// session whose game process may still be alive is rejected instead of
    /// being overwritten.
    pub fn start_install(
        &self,
        request: StartInstallRequest,
    ) -> Result<StartInstallResponse, CommandError> {
        self.start_matching_install(request, None)
    }

    /// Continue the exact game produced by "create only". The id is never
    /// inferred from a name. Check the same document the installer consumes.
    pub fn install_created_game(
        &self,
        id: &str,
        expected: &ylmcl_contract::CreateInstanceRequest,
        installer_java: Option<PathBuf>,
    ) -> Result<StartInstallResponse, CommandError> {
        let mut request = StartInstallRequest::for_instance(id);
        request.installer_java = installer_java;
        self.start_matching_install(request, Some(install_request::Expected::Created(expected)))
    }

    /// Fill missing files using the reviewed version. This never changes the
    /// loader declaration. Installer credentials apply only to the current job.
    pub fn start_reviewed_game_install(
        &self,
        shown: &ylmcl_contract::InstanceSummary,
        installer_java: Option<PathBuf>,
        installer_sha1: Option<String>,
    ) -> Result<StartInstallResponse, CommandError> {
        if (installer_java.is_some() || installer_sha1.is_some())
            && !shown
                .components
                .iter()
                .any(|c| matches!(c.id.as_str(), "forge" | "neoforge"))
        {
            return Err(CommandError::invalid_argument(
                "当前版本不需要单独运行加载器安装器。",
            ));
        }
        if installer_sha1
            .as_ref()
            .is_some_and(|s| s.len() != 40 || !s.bytes().all(|v| v.is_ascii_hexdigit()))
        {
            return Err(CommandError::invalid_argument(
                "安装器 SHA-1 应为 40 位十六进制字符。",
            ));
        }
        let mut request = StartInstallRequest::for_instance(&shown.id);
        request.installer_java = installer_java;
        request.installer_sha1 = installer_sha1;
        self.start_matching_install(request, Some(install_request::Expected::Existing(shown)))
    }
    pub(crate) fn start_matching_install(
        &self,
        request: StartInstallRequest,
        expected: Option<install_request::Expected<'_>>,
    ) -> Result<StartInstallResponse, CommandError> {
        match self.start_install_job(request, None, expected)? {
            InstallAdmission::Started(response) => Ok(response),
            InstallAdmission::Waiting(job) => Err(CommandError::invalid_argument(format!(
                "an install job is already running: {}",
                job.id
            ))),
        }
    }

    pub(crate) fn start_install_job(
        &self,
        mut request: StartInstallRequest,
        provided: Option<Arc<Job>>,
        expected: Option<install_request::Expected<'_>>,
    ) -> Result<InstallAdmission, CommandError> {
        let instance = match request.instance_id() {
            Some(instance_id) => {
                let data = self.require_data_dir()?;
                let instance = instances::load(data, instance_id)?;
                if let Some(guard) = &expected {
                    guard.check(&instance)?;
                }
                if let Some(job) = provided.as_ref() {
                    job.check_prepared_target(data, &instance)?;
                }
                instance.ensure_supported_install()?;
                Some(instance)
            }
            None => None,
        };
        let mut settings = install::Settings::resolve(&self.config, &request, instance)?;
        let cache = std::path::absolute(
            settings
                .cache
                .clone()
                .or_else(|| match expected.as_ref() {
                    Some(install_request::Expected::Fresh(_)) => {
                        self.config.data_dir.as_ref().map(|p| p.join("cache"))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| settings.root.join(".ylmcl-download-cache")),
        )
        .map_err(|error| {
            CommandError::invalid_argument(format!("cannot resolve cache: {error}"))
        })?;
        settings.cache = Some(cache.clone());
        request.cache = Some(cache.clone());
        if let ylmcl_contract::InstallDestination::Directory { version, game_dir } =
            &mut request.target
        {
            game_dir.clone_from(&settings.root);
            version.clone_from(&settings.version);
        }
        request.concurrency = Some(settings.concurrency);
        request.source_mode = Some(settings.source_mode);
        let job_id = provided
            .as_ref()
            .map_or_else(job::next_id, |job| job.id.clone());
        let job = {
            let mut state = self.lifecycle.admit()?;
            if let Some(running) = state.busy_install() {
                return Ok(InstallAdmission::Waiting(running));
            }
            let title = settings
                .instance
                .as_ref()
                .map(|instance| instance.document.name.clone())
                .unwrap_or_else(|| format!("Minecraft {}", settings.version));
            let job = provided.unwrap_or_else(|| {
                Arc::new(Job::new(
                    job_id,
                    settings.root.join("assets"),
                    title.clone(),
                ))
            });
            job.reserve_scope(&self.coordination, settings.scope.clone())?;
            if let Err(error) = self.tasks.register(
                &job,
                ylmcl_contract::DownloadRecipe::Install(request.clone()),
                self.config.data_dir.as_deref(),
                Some(cache),
            ) {
                job.scope_guard.lock().unwrap().take();
                return Err(error);
            }
            if let (Some(install_request::Expected::Fresh(req)), Some(item)) =
                (expected, settings.instance.as_ref())
            {
                job.note_creation(install_request::Creation::capture(req, item));
            }
            if let Err(error) = job.bind_install(request, &title) {
                job.finish(JobOutcome::Failed(error.clone()));
                return Err(error);
            }
            job.set_phase("preparing");
            state.track_install(&job);
            job
        };

        let service = self.clone();
        let events = self.events.clone();
        let coordination = Arc::clone(&self.coordination);
        let job_for_task = Arc::clone(&job);
        let job_id = job.id.clone();
        let cleanup_config = self.config.clone();
        let game_dir = settings.root.clone();
        tokio::spawn(async move {
            // The pipeline runs in its own task so that a panic inside it is
            // observable: a task that panics never returns a value, and a job
            // stuck in `Running` would make `wait` hang forever. The JoinError
            // is turned into a terminal outcome here, which is the only place
            // that knows a job exists at all.
            let pipeline_job = Arc::clone(&job_for_task);
            let pipeline_events = events.clone();
            let pipeline = tokio::spawn(async move {
                install::run(pipeline_job, service, settings, pipeline_events).await
            });
            let mut outcome = match pipeline.await {
                Ok(outcome) => outcome,
                Err(join_error) => {
                    let message = if join_error.is_panic() {
                        format!("internal error: the install pipeline panicked: {join_error}")
                    } else {
                        format!("internal error: the install pipeline was aborted: {join_error}")
                    };
                    JobOutcome::Failed(CommandError::new(ErrorCode::InstallFailed, message))
                }
            };
            if matches!(outcome, JobOutcome::Cancelled) && !job_for_task.preserve_for_exit() {
                if let Err(error) =
                    job_for_task.cleanup_owned_instance(&cleanup_config, &coordination)
                {
                    outcome = JobOutcome::Failed(error);
                }
            }
            job_for_task.finish(outcome.clone());
            // `install::run` awaited its event forwarder, so every progress
            // event is already queued ahead of this terminal notification.
            let _ = events.send(JobEvent::Finished {
                job_id: job_id.clone(),
                outcome,
            });
        });

        Ok(InstallAdmission::Started(StartInstallResponse {
            job_id: job.id.clone(),
            game_dir,
        }))
    }
}
