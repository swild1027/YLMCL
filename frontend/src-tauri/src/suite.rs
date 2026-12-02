#[path = "suite_creation.rs"]
mod creation;
#[path = "suite_resources.rs"]
mod resources;
use super::{suite_install, ShellPaths};
pub(crate) use resources::CatalogTransfers;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use ylmcl_app::AppService;
use ylmcl_contract::{
    ResourceFilesRequest, ResourceFilesResponse, ResourceQuery, ResourceQueryResult,
    ServerPackChoice,
};
use ylmcl_storage::FileLease;

#[tauri::command]
pub async fn suite_pack_search(
    service: tauri::State<'_, Arc<AppService>>,
    request: ResourceQuery,
) -> Result<ResourceQueryResult, String> {
    service
        .search_server_packs(request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn suite_pack_files(
    service: tauri::State<'_, Arc<AppService>>,
    request: ResourceFilesRequest,
) -> Result<ResourceFilesResponse, String> {
    service
        .server_pack_files(request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn suite_prepare_java(
    service: tauri::State<'_, Arc<AppService>>,
    version: String,
) -> Result<PathBuf, String> {
    service
        .server_java(&version)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn suite_create_server(
    paths: tauri::State<'_, ShellPaths>,
    service: tauri::State<'_, Arc<AppService>>,
    request: Value,
) -> Result<Value, String> {
    let data = paths.data_dir.clone();
    let lease = FileLease::try_acquire_async(&suite_install::lease_path(&data), true)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("正在切换套件，请稍后重试。")?;
    suite_install::current(&data)?;
    let accept = request["acceptEula"] == true;
    let request_id = request["requestId"]
        .as_str()
        .filter(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("创建任务编号无效")?;
    let mut next = if let Some(pack) = request.get("pack") {
        let choice: ServerPackChoice =
            serde_json::from_value(pack.clone()).map_err(|e| e.to_string())?;
        let pack = service
            .server_pack_download(choice)
            .await
            .map_err(|e| e.to_string())?;
        json!({"op":"createPack", "pack":pack, "version":pack.version})
    } else {
        let kind = request["kind"]
            .as_str()
            .filter(|v| matches!(*v, "Vanilla" | "Paper"))
            .ok_or("请选择服务端核心")?;
        json!({"op":"createManaged", "kind":kind, "version":request["version"]})
    };
    let version = next["version"].as_str().ok_or("请选择 Minecraft 版本")?;
    let java = service
        .server_java(version)
        .await
        .map_err(|e| e.to_string())?;
    next["java"] = json!(java);
    next["acceptEula"] = json!(accept);
    next["requestId"] = json!(request_id);
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        relay(&data, next)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn suite_info(paths: tauri::State<'_, ShellPaths>) -> Result<Value, String> {
    let data = &paths.data_dir;
    if !data.join("server-suite/program/current").exists() {
        return Ok(json!({"installed":false}));
    }
    suite_install::current(data)?;
    Ok(json!({"installed":true}))
}
#[tauri::command]
pub async fn suite_install_local(
    paths: tauri::State<'_, ShellPaths>,
    path: PathBuf,
) -> Result<String, String> {
    let data = paths.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || suite_install::install(&data, &path))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn suite_pick(kind: String) -> Result<Option<PathBuf>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dialog = rfd::FileDialog::new();
        match kind.as_str() {
            "package" => Ok(dialog.add_filter("YLMCL 服务端套件", &["zip"]).pick_file()),
            "folder" => Ok(dialog.pick_folder()),
            "file" => Ok(dialog.pick_file()),
            "java" => Ok(dialog.add_filter("Java", &["exe"]).pick_file()),
            "jar" => Ok(dialog.add_filter("JAR", &["jar"]).pick_file()),
            _ => Err("未知选择类型".into()),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn suite_request(
    transfers: tauri::State<'_, CatalogTransfers>,
    service: tauri::State<'_, Arc<AppService>>,
    paths: tauri::State<'_, ShellPaths>,
    request: Value,
) -> Result<Value, String> {
    let data = paths.data_dir.clone();
    if matches!(
        request["op"].as_str(),
        Some("creationStart" | "creationRetry" | "creationList" | "creationControl")
    ) {
        return creation::handle(service.inner().clone(), data, request).await;
    }
    if matches!(
        request["op"].as_str(),
        Some(
            "extensionLabels"
                | "extensionSearch"
                | "extensionFiles"
                | "extensionLibrary"
                | "extensionActivity"
                | "extensionAcquire"
                | "extensionControl"
                | "extensionRemove"
                | "extensionStage"
                | "extensionReveal"
        )
    ) {
        return resources::handle(&service, &transfers, data, request).await;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = FileLease::try_acquire(&suite_install::lease_path(&data), true)
            .map_err(|e| e.to_string())?
            .ok_or("正在切换套件，请稍后重试。")?;
        relay(&data, request)
    })
    .await
    .map_err(|e| e.to_string())?
}
fn relay(data: &Path, mut request: Value) -> Result<Value, String> {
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
    match result.get("error") {
        Some(e) => Err(e.as_str().unwrap_or("管理请求失败").to_owned()),
        None => result.get("value").cloned().ok_or("无效管理回执".into()),
    }
}

#[tauri::command]
pub async fn suite_deactivate(paths: tauri::State<'_, ShellPaths>) -> Result<(), String> {
    let data = paths.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || suite_install::deactivate(&data))
        .await
        .map_err(|e| e.to_string())?
}
#[cfg(windows)]
#[tauri::command]
pub async fn suite_shortcut(paths: tauri::State<'_, ShellPaths>) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let data = paths.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move||{
        let script=r#"$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); $shell=New-Object -ComObject WScript.Shell; $file=Join-Path ($shell.SpecialFolders.Item('Desktop')) 'YLMCL 服主控制台.lnk'; if(Test-Path -LiteralPath $file){throw '桌面上已有同名快捷方式'}; $link=$shell.CreateShortcut($file); $link.TargetPath=$env:YLMCL_SHORTCUT_EXE; $link.Arguments='--server-console "--data-dir='+$env:YLMCL_SHORTCUT_DATA.TrimEnd('\')+'"'; $link.WorkingDirectory=[IO.Path]::GetDirectoryName($env:YLMCL_SHORTCUT_EXE); $link.Save(); Write-Output $file"#;
        let out=std::process::Command::new("powershell.exe").creation_flags(0x08000000).args(["-NoProfile","-NonInteractive","-Command",script]).env("YLMCL_SHORTCUT_EXE",exe).env("YLMCL_SHORTCUT_DATA",data).output().map_err(|e|e.to_string())?;
        if out.status.success(){Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())}else{Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())}
    }).await.map_err(|e|e.to_string())?
}
#[cfg(not(windows))]
#[tauri::command]
pub fn suite_shortcut() -> Result<String, String> {
    Err("当前套件支持 Windows".into())
}
