//! Shared command transport for both desktop shells. The manager owns all JVMs
//! and durable actions; callers retain the install read lease across dispatch.
use crate::suite_install;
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

pub fn relay(data: &Path, mut request: Value) -> Result<Value, String> {
    let dir = suite_install::current(data)?;
    let mut bridge_stage = None;
    if request["op"] == "stagePermissionBridge" {
        let bytes = suite_install::asset(&dir, "YlmclPermissions.jar")?;
        let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let jar = temp.path().join("YlmclPermissions.jar");
        std::fs::write(&jar, bytes).map_err(|e| e.to_string())?;
        request = json!({"id":request["id"],"op":"stage","jar":jar});
        bridge_stage = Some(temp);
    }
    request["protocol"] = json!(1);
    #[cfg(windows)]
    let result = ylmcl_suite_ipc::request(
        &data.join("server-suite/data"),
        &dir.join("ylmcl-server-suite.exe"),
        &request,
        || suite_install::asset(&dir, "ylmcl-server-suite.exe").map(drop),
    )?;
    #[cfg(not(windows))]
    let result: Value = return Err("当前套件支持 Windows x64".into());
    drop(bridge_stage);
    decode_reply(result)
}
