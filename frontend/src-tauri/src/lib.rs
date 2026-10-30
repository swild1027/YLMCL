use std::path::{Path, PathBuf};

use tauri::Manager;
mod service;
mod subscriptions;

/// Where the desktop shell keeps its own state (download cache, logs).
///
/// Contract rule, unchanged from the CLI: a portable `data-rust` beside the
/// executable wins only when it already exists; otherwise the per-user
/// `%APPDATA%\YLMCL-rust` directory. Never the C# launcher's data directory.
pub fn shell_data_dir() -> PathBuf {
    let executable_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let choice = ylmcl_contract::select_data_dir(&executable_dir);
    ylmcl_contract::data_dir(&executable_dir, choice)
        .unwrap_or_else(|| ylmcl_contract::portable_data_dir(&executable_dir))
}

/// The resolved shell directories, managed so a command can report them.
pub struct ShellPaths {
    pub data_dir: PathBuf,
}

/// Desktop transport owns no installation or task-state logic.
pub fn run() -> tauri::Result<()> {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_fs::init())
        .invoke_handler(tauri::generate_handler![
            service::list_versions,
            service::start_install,
            service::cancel,
            service::status,
            service::subscribe_job,
            service::unsubscribe_job,
            service::data_directory
        ])
        .manage(subscriptions::Subscriptions::default())
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                window
                    .state::<subscriptions::Subscriptions>()
                    .remove_window(window.label());
            }
        })
        .setup(|app| {
            let data_dir = shell_data_dir();
            std::fs::create_dir_all(&data_dir)?;
            let mut config = ylmcl_app::AppConfig::default();
            // Jobs that do not name a cache use the shell's own data directory
            // instead of writing downloads beside the executable.
            config.cache = Some(data_dir.join("cache"));
            let service = ylmcl_app::AppService::new(config)
                .map_err(|error| std::io::Error::other(error.message))?;
            app.manage(service);
            app.manage(ShellPaths { data_dir });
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
