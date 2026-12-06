//! The two desktop shells share the non-interactive launch contract. A script
//! is an explicit request for one persisted instance, not a request to change
//! the launcher selection or build a second launch planner.

use ylmcl_app::AppService;
use ylmcl_contract::{CommandError, ErrorCode, LaunchRequest, LaunchState};

#[derive(Debug, PartialEq, Eq)]
pub struct ScriptExit {
    pub version: String,
    pub pid: u32,
    pub code: i32,
}

pub async fn launch_instance(
    service: &AppService,
    instance_id: String,
) -> Result<ScriptExit, CommandError> {
    // Validate the target before taking any action on the account or launch
    // path. Never reinterpret a missing ID as the selected/default instance.
    service.instance(&instance_id)?;
    let mut request = LaunchRequest::for_instance(instance_id);
    request.account_id = service.accounts()?.selected_account_id;
    request.wait = true;
    let report = service.launch(request).await?;
    let code = report
        .exit_code
        .filter(|_| report.state == LaunchState::Exited && !report.timed_out)
        .ok_or_else(|| CommandError::new(ErrorCode::InstallFailed, "未能取得游戏进程退出状态。"))?;
    Ok(ScriptExit {
        version: report.version,
        pid: report.pid,
        code,
    })
}
