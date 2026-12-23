//! All launch surfaces converge here before the runtime owns the game process.
use crate::{
    instances, java_settings, launch_attempt, runtime, AppService, BeforeGameSpawn,
    DesktopSessionControl,
};
use std::path::{Path, PathBuf};
use ylmcl_contract::{CommandError, ErrorCode, LaunchReport, LaunchRequest, ListSessionsResponse};

impl AppService {
    /// Start one installed version. Returns after the child is spawned, or
    /// after it exits when the request asked to wait. Every launch creates an
    /// owned runtime session, whether it names an instance or an ad-hoc game
    /// directory.
    pub async fn launch(&self, request: LaunchRequest) -> Result<LaunchReport, CommandError> {
        self.launch_recorded(
            request,
            java_settings::LaunchJavaMode::Download,
            None,
            None,
            &|_| {},
        )
        .await
    }

    pub async fn launch_desktop(
        &self,
        request: LaunchRequest,
        download_java: bool,
        force_java: Option<PathBuf>,
    ) -> Result<LaunchReport, CommandError> {
        self.launch_desktop_observed(request, download_java, force_java, None, &|_| {})
            .await
    }

    pub async fn launch_desktop_observed(
        &self,
        request: LaunchRequest,
        download_java: bool,
        force_java: Option<PathBuf>,
        settled: Option<tokio::sync::oneshot::Sender<()>>,
        observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
    ) -> Result<LaunchReport, CommandError> {
        let mode = if force_java.is_some() {
            java_settings::LaunchJavaMode::Force
        } else if download_java {
            java_settings::LaunchJavaMode::ReplaceMissing
        } else {
            java_settings::LaunchJavaMode::Check
        };
        self.launch_recorded(
            request,
            mode,
            force_java,
            settled.map(DesktopSessionControl::observe).map(Into::into),
            observe,
        )
        .await
    }

    pub async fn launch_desktop_session(
        &self,
        request: LaunchRequest,
        download_java: bool,
        force_java: Option<PathBuf>,
        control: DesktopSessionControl,
        observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
    ) -> Result<LaunchReport, CommandError> {
        self.launch_desktop_session_checked(
            request,
            download_java,
            force_java,
            control,
            None,
            observe,
        )
        .await
    }

    pub async fn launch_desktop_session_checked(
        &self,
        request: LaunchRequest,
        download_java: bool,
        force_java: Option<PathBuf>,
        control: DesktopSessionControl,
        before_spawn: Option<BeforeGameSpawn>,
        observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
    ) -> Result<LaunchReport, CommandError> {
        let mode = if force_java.is_some() {
            java_settings::LaunchJavaMode::Force
        } else if download_java {
            java_settings::LaunchJavaMode::ReplaceMissing
        } else {
            java_settings::LaunchJavaMode::Check
        };
        self.launch_recorded(
            request,
            mode,
            force_java,
            Some(runtime::DesktopStart {
                control,
                before_spawn,
            }),
            observe,
        )
        .await
    }

    async fn launch_recorded(
        &self,
        mut request: LaunchRequest,
        mode: java_settings::LaunchJavaMode,
        force_java: Option<PathBuf>,
        settled: Option<runtime::DesktopStart>,
        observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
    ) -> Result<LaunchReport, CommandError> {
        let resume = request.resume_missing_java;
        if resume
            && (request.attempt_id.is_none()
                || !matches!(
                    mode,
                    java_settings::LaunchJavaMode::Force
                        | java_settings::LaunchJavaMode::ReplaceMissing
                ))
        {
            return Err(CommandError::invalid_argument(
                "续接启动需要原启动编号和本次 Java 选择。",
            ));
        }
        let mut attempt = launch_attempt::Attempt::begin(self, &request, resume).await?;
        let result = async {
            if let Some(path) = force_java {
                observe(ylmcl_contract::LaunchStage::SelectingJava);
                if let Some(a) = &mut attempt {
                    a.observe(ylmcl_contract::LaunchStage::SelectingJava);
                }
                request.java = Some(self.java_executable(path).await?);
            }
            self.launch_with_java(request, mode, settled, observe, attempt.as_mut())
                .await
        }
        .await;
        if let Some(attempt) = attempt {
            attempt.finish(&result).await;
        }
        result
    }

    async fn launch_with_java(
        &self,
        request: LaunchRequest,
        java_mode: java_settings::LaunchJavaMode,
        settled: Option<runtime::DesktopStart>,
        observe: &(dyn Fn(ylmcl_contract::LaunchStage) + Send + Sync),
        mut attempt: Option<&mut launch_attempt::Attempt>,
    ) -> Result<LaunchReport, CommandError> {
        if let Some(a) = attempt.as_deref_mut() {
            a.observe(ylmcl_contract::LaunchStage::CheckingIdentity);
        }
        observe(ylmcl_contract::LaunchStage::CheckingIdentity);
        if self.lifecycle.is_closing() {
            return Err(CommandError::invalid_argument("launcher is shutting down"));
        }
        let instance = request
            .instance_id
            .as_deref()
            .map(|id| instances::load(self.require_data_dir()?, id))
            .transpose()?;
        let saved_login = instance
            .as_ref()
            .and_then(|instance| instance.document.settings.login.as_ref());
        let identity = match self.auth.as_ref() {
            Some(auth) => {
                auth.launch_identity(request.account_id.as_deref(), saved_login)
                    .await?
            }
            None => {
                if request.account_id.is_some() {
                    return Err(CommandError::new(
                        ErrorCode::InvalidArgument,
                        "this service has no data directory; account launches need one",
                    ));
                }
                None
            }
        };
        runtime::launch(
            self,
            &self.coordination,
            request,
            identity.as_ref(),
            instance,
            java_mode,
            settled,
            observe,
            attempt,
        )
        .await
    }

    /// Runtime sessions of one persisted instance, including terminal records
    /// written by earlier launcher processes.
    pub fn list_instance_sessions(
        &self,
        instance_id: &str,
    ) -> Result<ListSessionsResponse, CommandError> {
        runtime::list_instance_sessions(&self.config, &self.coordination, instance_id)
    }

    /// Runtime sessions of an ad-hoc game directory.
    pub fn list_game_sessions(
        &self,
        game_dir: &Path,
    ) -> Result<ListSessionsResponse, CommandError> {
        runtime::list_game_sessions(&self.coordination, game_dir)
    }
}
