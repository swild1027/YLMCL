use tauri::Manager;
mod service;

/// Desktop transport owns no installation or task-state logic.
pub fn run() -> tauri::Result<()> {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_fs::init())
        .invoke_handler(tauri::generate_handler![
            service::list_versions,
            service::start_install,
            service::cancel,
            service::status
        ])
        .setup(|app| {
            let service = ylmcl_app::AppService::new(ylmcl_app::AppConfig::default())
                .map_err(|error| std::io::Error::other(error.message))?;
            app.manage(service);
            let config = &app.config().app.windows[0];
            let mut window = tauri::WebviewWindowBuilder::from_config(app, config)?;
            // Explicit profile location for restricted development environments.
            // Production keeps Tauri's per-user default; never silently changes it.
            let profile_argument = std::env::args().find_map(|argument| {
                argument
                    .strip_prefix("--webview-data-dir=")
                    .map(std::ffi::OsString::from)
            });
            if let Some(directory) =
                profile_argument.or_else(|| std::env::var_os("YLMCL_WEBVIEW_DATA_DIR"))
            {
                let directory = std::path::PathBuf::from(directory);
                if !directory.is_absolute() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "YLMCL_WEBVIEW_DATA_DIR must be an absolute path",
                    )
                    .into());
                }
                window = window.data_directory(directory);
            }
            window.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
}
