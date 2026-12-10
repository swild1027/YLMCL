use tauri::AppHandle;
use ylmcl_contract::{
    AddVersionRootRequest, CancelVersionScanRequest, CancelVersionScanResponse, CommandError,
    DeleteLocalVersionRequest, DeleteLocalVersionResponse, GetVersionSettingsRequest,
    ListVersionPoolsResponse, LocalVersionDeletePreview, LocalVersionDeletePreviewRequest,
    SetVersionSettingsRequest, StartVersionScanRequest, StartVersionScanResponse,
    VersionPoolSnapshot, VersionScanBootstrapResponse, VersionScanStatus, VersionSettingsResponse,
};

use crate::instances::with_service;

#[tauri::command]
pub async fn version_scan_bootstrap(
    app: AppHandle,
) -> Result<VersionScanBootstrapResponse, CommandError> {
    with_service(app, |service| service.version_scan_bootstrap()).await
}

#[tauri::command]
pub async fn list_version_pools(app: AppHandle) -> Result<ListVersionPoolsResponse, CommandError> {
    with_service(app, |service| service.list_version_pools()).await
}

#[tauri::command]
pub async fn start_version_scan(
    app: AppHandle,
    request: StartVersionScanRequest,
) -> Result<StartVersionScanResponse, CommandError> {
    with_service(app, move |service| service.start_version_scan(request)).await
}

#[tauri::command]
pub async fn version_scan_status(
    app: AppHandle,
    scan_id: String,
) -> Result<VersionScanStatus, CommandError> {
    with_service(app, move |service| service.version_scan_status(&scan_id)).await
}

#[tauri::command]
pub async fn cancel_version_scan(
    app: AppHandle,
    request: CancelVersionScanRequest,
) -> Result<CancelVersionScanResponse, CommandError> {
    with_service(app, move |service| service.cancel_version_scan(&request)).await
}

#[tauri::command]
pub async fn add_version_root(
    app: AppHandle,
    request: AddVersionRootRequest,
) -> Result<VersionPoolSnapshot, CommandError> {
    with_service(app, move |service| service.add_version_root(request)).await
}

#[tauri::command]
pub async fn set_version_discovery_exclusions(
    app: AppHandle,
    roots: Vec<std::path::PathBuf>,
) -> Result<(), CommandError> {
    with_service(app, move |service| {
        service.set_version_discovery_exclusions(roots)
    })
    .await
}

#[tauri::command]
pub async fn get_version_settings(
    app: AppHandle,
    request: GetVersionSettingsRequest,
) -> Result<VersionSettingsResponse, CommandError> {
    with_service(app, move |service| service.version_settings(&request)).await
}

#[tauri::command]
pub async fn set_version_settings(
    app: AppHandle,
    request: SetVersionSettingsRequest,
) -> Result<VersionSettingsResponse, CommandError> {
    with_service(app, move |service| service.set_version_settings(request)).await
}

#[tauri::command]
pub async fn version_memory_preview(
    app: AppHandle,
    instance_id: String,
    memory: Option<ylmcl_contract::MemorySetting>,
) -> Result<ylmcl_contract::VersionMemoryPreview, CommandError> {
    with_service(app, move |service| {
        service.version_memory_preview(&instance_id, memory)
    })
    .await
}

#[tauri::command]
pub async fn get_version_cover(
    app: AppHandle,
    instance_id: String,
) -> Result<ylmcl_contract::VersionCover, CommandError> {
    with_service(app, move |service| service.version_cover(&instance_id)).await
}

/// Hand the checked image directly to the browser decoder. The per-instance
/// cover rules, canonical path and size limit are enforced by AppService.
pub(crate) fn serve_cover(
    context: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    use tauri::http::{header, Method, Response, StatusCode};
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|h| h.to_str().ok());
    let trusted = matches!(
        origin,
        Some("http://tauri.localhost" | "https://tauri.localhost" | "tauri://localhost")
    ) || (cfg!(debug_assertions) && origin == Some("http://127.0.0.1:1420"));
    if !trusted || context.webview_label() != "main" || request.method() != Method::GET {
        responder.respond(
            Response::builder()
                .status(StatusCode::FORBIDDEN)
                .body(Vec::new())
                .unwrap(),
        );
        return;
    }
    let app = context.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let image = (|| {
            let url = tauri::Url::parse(&request.uri().to_string()).ok()?;
            let id = percent_encoding::percent_decode_str(url.path().strip_prefix('/')?)
                .decode_utf8()
                .ok()?;
            let (_, path) = url.query_pairs().find(|(key, _)| key == "path")?;
            let service = app.state::<std::sync::Arc<ylmcl_app::AppService>>();
            let bytes = service
                .read_version_cover(&id, std::path::Path::new(path.as_ref()))
                .ok()?;
            Some((ylmcl_app::cover_media_type(&bytes)?, bytes))
        })();
        let response = Response::builder()
            .header(
                header::ACCESS_CONTROL_ALLOW_ORIGIN,
                request.headers()[header::ORIGIN].clone(),
            )
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
        responder.respond(match image {
            Some((mime, bytes)) => response
                .header(header::CONTENT_TYPE, mime)
                .body(bytes)
                .unwrap(),
            None => response
                .status(StatusCode::NOT_FOUND)
                .body(Vec::new())
                .unwrap(),
        });
    });
}

#[tauri::command]
pub async fn choose_version_cover(
    window: tauri::WebviewWindow,
) -> Result<Option<std::path::PathBuf>, CommandError> {
    choose_path(window, PickPath::CoverImage).await
}

#[tauri::command]
pub async fn set_version_cover(
    app: AppHandle,
    instance_id: String,
    path: Option<std::path::PathBuf>,
) -> Result<(), CommandError> {
    with_service(app, move |service| {
        service.set_version_cover(&instance_id, path.as_deref())
    })
    .await
}

/// The picker owns only the OS interaction; AppService validates and registers the chosen path.
#[tauri::command]
pub async fn choose_version_root(
    window: tauri::WebviewWindow,
) -> Result<Option<std::path::PathBuf>, CommandError> {
    choose_path(window, PickPath::Folder).await
}

#[tauri::command]
pub async fn choose_local_modpack(
    window: tauri::WebviewWindow,
) -> Result<Option<std::path::PathBuf>, CommandError> {
    choose_path(window, PickPath::Modpack).await
}

#[tauri::command]
pub async fn choose_java_executable(
    window: tauri::WebviewWindow,
) -> Result<Option<std::path::PathBuf>, CommandError> {
    choose_path(window, PickPath::Java).await
}

pub(crate) enum PickPath {
    Folder,
    ModJar,
    Modpack,
    Java,
    ExportZip,
    LaunchScript,
    CoverImage,
}

pub(crate) async fn choose_path(
    window: tauri::WebviewWindow,
    kind: PickPath,
) -> Result<Option<std::path::PathBuf>, CommandError> {
    #[cfg(windows)]
    {
        let (send, receive) = tokio::sync::oneshot::channel();
        let owner = window.clone();
        window
            .run_on_main_thread(move || {
                let result = owner
                    .hwnd()
                    .map_err(picker_error)
                    .and_then(|hwnd| choose_windows_path(hwnd, kind).map_err(picker_error));
                let _ = send.send(result);
            })
            .map_err(picker_error)?;
        receive.await.map_err(picker_error)?
    }
    #[cfg(not(windows))]
    {
        let _ = (window, kind);
        Err(picker_error("此平台尚未接入系统路径选择器。"))
    }
}

fn picker_error(error: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        ylmcl_contract::ErrorCode::InstallFailed,
        format!("选择路径失败：{error}"),
    )
}

#[cfg(windows)]
fn choose_windows_path(
    owner: windows::Win32::Foundation::HWND,
    kind: PickPath,
) -> windows::core::Result<Option<std::path::PathBuf>> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileOpenDialog, FileSaveDialog, IFileDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
        FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // Balances this call's successful CoInitializeEx, including S_FALSE.
            unsafe { CoUninitialize() };
        }
    }

    // The Tauri window thread owns the HWND and this temporary COM dialog.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let class = match kind {
            PickPath::ExportZip | PickPath::LaunchScript => &FileSaveDialog,
            _ => &FileOpenDialog,
        };
        let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
        match kind {
            PickPath::Folder => dialog.SetOptions(options | FOS_PICKFOLDERS)?,
            PickPath::ExportZip | PickPath::LaunchScript => {
                dialog.SetOptions(options)?;
                dialog.SetDefaultExtension(match kind {
                    PickPath::ExportZip => windows::core::w!("zip"),
                    _ => windows::core::w!("cmd"),
                })?;
            }
            file => {
                let (label, pattern) = match file {
                    PickPath::Modpack => (
                        windows::core::w!("整合包或分发清单"),
                        windows::core::w!("*.mrpack;*.zip;*.json"),
                    ),
                    PickPath::Java => (
                        windows::core::w!("Java 可执行文件"),
                        windows::core::w!("java.exe;javaw.exe"),
                    ),
                    PickPath::ModJar => (windows::core::w!("Mod 文件"), windows::core::w!("*.jar")),
                    _ => (
                        windows::core::w!("封面图片"),
                        windows::core::w!("*.png;*.jpg;*.jpeg;*.gif;*.webp"),
                    ),
                };
                dialog.SetOptions(options | FOS_FILEMUSTEXIST)?;
                dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: label,
                    pszSpec: pattern,
                }])?;
            }
        }
        if let Err(error) = dialog.Show(Some(owner)) {
            if error.code() == windows::Win32::Foundation::ERROR_CANCELLED.to_hresult() {
                return Ok(None);
            }
            return Err(error);
        }
        let value = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = std::ffi::OsString::from_wide(value.as_wide());
        CoTaskMemFree(Some(value.0.cast()));
        Ok(Some(path.into()))
    }
}

#[tauri::command]
pub async fn local_version_delete_preview(
    app: AppHandle,
    request: LocalVersionDeletePreviewRequest,
) -> Result<LocalVersionDeletePreview, CommandError> {
    with_service(app, move |service| {
        service.local_version_delete_preview(&request)
    })
    .await
}

#[tauri::command]
pub async fn delete_local_version(
    app: AppHandle,
    request: DeleteLocalVersionRequest,
) -> Result<DeleteLocalVersionResponse, CommandError> {
    with_service(app, move |service| {
        service.delete_local_version_confirmed(request)
    })
    .await
}

#[tauri::command]
pub async fn open_version_directory(
    app: AppHandle,
    instance_id: String,
    directory: String,
) -> Result<(), CommandError> {
    use tauri_plugin_opener::OpenerExt;
    let path = with_service(app.clone(), move |service| {
        let dirs = service.instance_directories(&instance_id)?;
        let path = match directory.as_str() {
            "version" => dirs.version_dir,
            "saves" => dirs.writable_dir.join("saves"),
            "mods" => dirs.writable_dir.join("mods"),
            _ => return Err(CommandError::invalid_argument("未知的版本目录类型")),
        };
        if !path.is_dir() {
            return Err(CommandError::invalid_argument(format!(
                "目录不存在或不可访问：{}",
                path.display()
            )));
        }
        Ok(path)
    })
    .await?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|error| {
            CommandError::new(
                ylmcl_contract::ErrorCode::InstallFailed,
                format!("无法打开版本目录：{error}"),
            )
        })
}

#[tauri::command]
pub async fn choose_version_launch_script(
    window: tauri::WebviewWindow,
) -> Result<Option<std::path::PathBuf>, CommandError> {
    choose_path(window, PickPath::LaunchScript).await
}

#[tauri::command]
pub async fn export_version_launch_script(
    app: AppHandle,
    request: ylmcl_contract::ExportVersionLaunchScriptRequest,
) -> Result<ylmcl_contract::ExportVersionLaunchScriptResponse, CommandError> {
    with_service(app, move |service| {
        service.export_version_launch_script(request)
    })
    .await
}
