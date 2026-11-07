use std::path::{Path, PathBuf};

use tauri::{Listener, Manager};
pub mod accounts;
mod appearance;
mod instances;
mod service;
mod startup;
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

#[derive(Default)]
struct Closing(std::sync::atomic::AtomicU8);

/// Desktop transport owns no installation or task-state logic.
pub fn run() -> tauri::Result<()> {
    let probe = startup::StartupProbe::from_args(std::time::Instant::now())?;
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_fs::init())
        .invoke_handler(tauri::generate_handler![
            service::list_versions,
            service::list_game_catalog,
            service::query_component_catalog,
            service::configure_curseforge,
            service::search_resources,
            service::list_resource_files,
            service::install_resource_file,
            service::install_modpack,
            service::list_installed_resources,
            service::list_resource_worlds,
            service::set_resource_enabled,
            service::remove_resource_file,
            service::start_install,
            instances::create_and_install,
            service::cancel,
            service::status,
            service::subscribe_job,
            service::unsubscribe_job,
            service::data_directory,
            accounts::start_auth,
            accounts::auth_status,
            accounts::cancel_auth,
            accounts::list_accounts,
            accounts::select_account,
            accounts::remove_account,
            accounts::clear_account_selection,
            accounts::open_auth_verification,
            instances::create_instance,
            instances::list_instances,
            instances::rename_instance,
            instances::select_instance,
            instances::set_instance_isolation,
            instances::set_launcher_isolation_policy,
            instances::launcher_state,
            instances::set_launcher_settings,
            instances::start_instance_install,
            instances::set_instance_loader,
            instances::import_modpack,
            instances::update_instance_config,
            instances::launch_instance,
            instances::list_instance_sessions,
            instances::instance_log_tail,
            appearance::get_appearance,
            appearance::update_appearance
        ])
        .manage(subscriptions::Subscriptions::default())
        .manage(Closing::default())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                use std::sync::atomic::Ordering;
                let closing = window.state::<Closing>();
                if closing.0.load(Ordering::Acquire) != 2 {
                    api.prevent_close();
                    if closing
                        .0
                        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
                        .is_ok()
                    {
                        let window = window.clone();
                        tauri::async_runtime::spawn(async move {
                            window.state::<ylmcl_app::AppService>().shutdown().await;
                            window.state::<Closing>().0.store(2, Ordering::Release);
                            let _ = window.close();
                        });
                    }
                }
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                window
                    .state::<subscriptions::Subscriptions>()
                    .remove_window(window.label());
            }
        })
        .setup(move |app| {
            let data_dir = match std::env::args()
                .find_map(|a| a.strip_prefix("--data-dir=").map(PathBuf::from))
            {
                Some(path) if path.is_absolute() => path,
                Some(_) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "--data-dir must be absolute",
                    )
                    .into())
                }
                None => shell_data_dir(),
            };
            std::fs::create_dir_all(&data_dir)?;
            // Jobs that do not name a cache use the shell's own data directory
            // instead of writing downloads beside the executable.
            let config = ylmcl_app::AppConfig {
                cache: Some(data_dir.join("cache")),
                data_dir: Some(data_dir.clone()),
                ..Default::default()
            };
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
            if let Some(probe) = probe {
                app.listen(startup::READY_EVENT, move |_| {
                    if let Err(error) = probe.record() {
                        eprintln!("startup measurement failed: {error}");
                    }
                });
                window = window.initialization_script("window.__YLMCL_STARTUP_PROBE__ = true;");
            }
            window.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
}
