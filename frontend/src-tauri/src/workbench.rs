use crate::{instances::with_service, ShellPaths};
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use ylmcl_app::AppService;
use ylmcl_contract::{CommandError, ResourceFileLabel};

pub(crate) fn record_start(root: &Path) -> std::io::Result<()> {
    let dir = root.join("logs");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("launcher.log");
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > 524288) {
        std::fs::copy(&file, dir.join("launcher.previous.log"))?;
        std::fs::File::create(&file)?;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    writeln!(
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)?,
        "{now} desktop {} started; pid={}",
        env!("CARGO_PKG_VERSION"),
        std::process::id()
    )
}
#[tauri::command]
pub fn resource_install_name(
    original: String,
    label: Option<ResourceFileLabel>,
    data_pack: bool,
) -> Result<String, CommandError> {
    AppService::resource_install_name(&original, label.as_ref(), data_pack)
}
#[tauri::command]
pub async fn read_workspace_feed(
    service: State<'_, std::sync::Arc<AppService>>,
    address: String,
) -> Result<serde_json::Value, CommandError> {
    service.read_workspace_feed(&address).await
}
#[tauri::command]
pub async fn workspace_paths(
    app: AppHandle,
    check: Option<Vec<String>>,
) -> Result<serde_json::Value, CommandError> {
    let root = app.state::<ShellPaths>().data_dir.clone();
    with_service(app,move|s|{
        let dl=s.launcher_state()?.settings.download;
        let exists:Vec<_>=check.unwrap_or_default().iter().take(2).map(|s|Path::new(s).is_absolute() && Path::new(s).is_dir()).collect();
        Ok(serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"data":root,"cache":dl.cache_dir.unwrap_or_else(||root.join("cache")),"target":dl.target_dir,"instances":root.join("instances"),"logs":root.join("logs"),"exists":exists}))
    }).await
}
#[tauri::command]
pub async fn open_workspace_folder(app: AppHandle, kind: String) -> Result<(), CommandError> {
    let root = app.state::<ShellPaths>().data_dir.clone();
    let dir = with_service(app.clone(), move |s| {
        let dl = s.launcher_state()?.settings.download;
        let path = match kind.as_str() {
            "data" => root,
            "logs" => root.join("logs"),
            "cache" => dl.cache_dir.unwrap_or_else(|| root.join("cache")),
            "instances" => root.join("instances"),
            "target" => dl
                .target_dir
                .ok_or_else(|| CommandError::invalid_argument("尚未设置独立安装目录"))?,
            _ => return Err(CommandError::invalid_argument("未知目录")),
        };
        if !path.is_dir() {
            return Err(CommandError::invalid_argument("此目录尚不存在。"));
        }
        Ok(path)
    })
    .await?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| CommandError::invalid_argument(e.to_string()))
}
#[tauri::command]
pub async fn save_preferences_file(contents: String) -> Result<bool, CommandError> {
    if contents.len() > 262144 {
        return Err(CommandError::invalid_argument("设置文件过大"));
    }
    let file = rfd::AsyncFileDialog::new()
        .set_title("导出启动器偏好")
        .set_file_name("ylmcl-preferences.json")
        .add_filter("JSON", &["json"])
        .save_file()
        .await;
    let Some(file) = file else { return Ok(false) };
    let path: PathBuf = file.path().into();
    tauri::async_runtime::spawn_blocking(move || {
        ylmcl_storage::write_atomic_blocking(&path, contents.as_bytes())
            .map(|_| true)
            .map_err(|e| CommandError::invalid_argument(e.to_string()))
    })
    .await
    .map_err(|e| CommandError::invalid_argument(e.to_string()))?
}

#[tauri::command]
pub async fn portable_settings(
    app: AppHandle,
) -> Result<ylmcl_contract::PortableSettings, CommandError> {
    with_service(app, |s| s.portable_settings()).await
}
#[tauri::command]
pub async fn restore_portable_settings(
    app: AppHandle,
    prefs: ylmcl_contract::PortableSettings,
    expected: ylmcl_contract::PortableSettings,
) -> Result<(), CommandError> {
    with_service(app, move |s| s.restore_portable_settings(prefs, expected)).await
}

#[tauri::command]
pub fn newer_launcher_version(candidate: String, current: String) -> Result<bool, String> {
    use ylmcl_app::ProductVersion;
    Ok(ProductVersion::parse(&candidate)? > ProductVersion::parse(&current)?)
}
