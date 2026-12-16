//! Shared command transport for both desktop shells. The manager owns all JVMs
//! and durable actions; callers retain the install read lease across dispatch.
use crate::suite_install;
mod permission_setup;
use serde_json::{json, Value};
use std::path::Path;
use ylmcl_storage::FileLease;

pub fn request(data: &Path, message: Value) -> Result<Value, String> {
    let _lease = FileLease::try_acquire(&suite_install::lease_path(data), true)
        .map_err(|e| e.to_string())?
        .ok_or("正在切换套件，请稍后重试。")?;
    relay(data, message)
}

/// Read status only from a manager already running for this profile.
#[cfg(windows)]
pub fn request_existing(
    data: &Path,
    mut message: Value,
    deadline: std::time::Instant,
) -> Result<Option<Value>, String> {
    if !data
        .join("server-suite/program/current")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    let _lease = FileLease::try_acquire(&suite_install::lease_path(data), true)
        .map_err(|e| e.to_string())?
        .ok_or("正在切换套件，请稍后重试。")?;
    let dir = suite_install::current(data)?;
    message["protocol"] = json!(1);
    ylmcl_suite_ipc::request_existing(
        &data.join("server-suite/data"),
        &dir.join("ylmcl-server-suite.exe"),
        &message,
        deadline,
    )?
    .map(decode_reply)
    .transpose()
}

fn decode_reply(mut result: Value) -> Result<Value, String> {
    match result.get("error") {
        Some(e) => Err(e.as_str().unwrap_or("管理请求失败").to_owned()),
        None => result
            .get_mut("value")
            .map(Value::take)
            .ok_or("无效管理回执".into()),
    }
}

pub fn relay(data: &Path, request: Value) -> Result<Value, String> {
    let dir = suite_install::current(data)?;
    if matches!(
        request["op"].as_str(),
        Some("permissionSetup" | "stagePermissionBridge")
    ) {
        let id = request["id"].as_str().ok_or("请选择本机服务器")?;
        let bytes = suite_install::asset(&dir, "YlmclPermissions.jar")?;
        let report = permission_setup::read(data, &dir, id, &bytes)?;
        if request["op"] == "permissionSetup" {
            return Ok(report);
        }
        if report["canStage"] != true {
            return Err(report["reason"]
                .as_str()
                .unwrap_or("当前服务器不适用")
                .to_owned());
        }
        if request.get("review").is_some_and(|r| r != &report) {
            return Err("服务器、依赖或维护草稿已变化，请重新核对。".into());
        }
        let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let jar = temp.path().join("YlmclPermissions.jar");
        std::fs::write(&jar, bytes).map_err(|e| e.to_string())?;
        return manager(
            data,
            &dir,
            json!({"id":id,"op":"stage","jar":jar,"bridgeReview":report}),
        );
    }
    manager(data, &dir, request)
}

fn manager(data: &Path, dir: &Path, mut request: Value) -> Result<Value, String> {
    request["protocol"] = json!(1);
    #[cfg(windows)]
    let result = ylmcl_suite_ipc::request(
        &data.join("server-suite/data"),
        &dir.join("ylmcl-server-suite.exe"),
        &request,
        || suite_install::asset(dir, "ylmcl-server-suite.exe").map(drop),
    )?;
    #[cfg(not(windows))]
    let result: Value = return Err("当前套件支持 Windows x64".into());
    decode_reply(result)
}
