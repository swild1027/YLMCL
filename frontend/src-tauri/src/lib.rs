use std::path::{Path, PathBuf};

use tauri::{Emitter, Listener, Manager};
pub mod accounts;
mod appearance;
mod checklist;
mod instances;
mod launch_entry;
mod local_mods;
mod pack_repair;
mod player;
#[cfg(windows)]
mod window_memory;
mod workbench;
pub use launch_entry::launch_from_args;
mod downloads;
mod java;
mod service;
mod startup;
mod subscriptions;
mod suite;
mod suite_install;
mod versions;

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

fn resolve_shell_data_dir(args: impl IntoIterator<Item = String>) -> std::io::Result<PathBuf> {
    match args
        .into_iter()
        .find_map(|arg| arg.strip_prefix("--data-dir=").map(PathBuf::from))
    {
        Some(path) if path.is_absolute() => Ok(path),
        Some(_) => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "--data-dir must be absolute",
        )),
        None => Ok(shell_data_dir()),
    }
}

fn create_shell_service(data_dir: &Path) -> std::io::Result<ylmcl_app::AppService> {
    std::fs::create_dir_all(data_dir)?;
    ylmcl_app::AppService::new(ylmcl_app::AppConfig {
        cache: Some(data_dir.join("cache")),
        data_dir: Some(data_dir.to_path_buf()),
        ..Default::default()
    })
    .map_err(|error| std::io::Error::other(error.message))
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
    let data_dir = resolve_shell_data_dir(std::env::args())?;
    if let Err(e) = workbench::record_start(&data_dir) {
        eprintln!("记录桌面启动日志失败：{e}");
    }
    // An error returned from Tauri's setup hook panics in the event loop.
    // Preflight local settings here so main can display the startup error.
    let profile_argument = std::env::args().find_map(|argument| {
        argument
            .strip_prefix("--webview-data-dir=")
            .map(std::ffi::OsString::from)
    });
    let profile_dir = profile_argument
        .or_else(|| std::env::var_os("YLMCL_WEBVIEW_DATA_DIR"))
        .map(PathBuf::from);
    if profile_dir
        .as_deref()
        .is_some_and(|path| !path.is_absolute())
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "YLMCL_WEBVIEW_DATA_DIR must be an absolute path",
        )
        .into());
    }
    // Desktop IPC is mostly asynchronous I/O. Blocking operations have their own pool.
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()?;
    tauri::async_runtime::set(runtime.handle().clone());
    let service = create_shell_service(&data_dir)?;
    let mut download_changes = service.subscribe_download_changes();
    #[cfg(windows)]
    let minimized = std::sync::atomic::AtomicBool::new(false);
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.manage(window_memory::GameWindows::new(profile_dir.clone()));
    let app = builder
        .register_asynchronous_uri_scheme_protocol("versioncover", versions::serve_cover)
        .register_asynchronous_uri_scheme_protocol("raster", |ctx, request, responder| {
            let digest = request.uri().path().trim_start_matches('/').to_owned();
            let origin = request.headers().get("origin").and_then(|v| v.to_str().ok())
                .filter(|v| matches!(*v, "http://tauri.localhost" | "tauri://localhost" | "http://127.0.0.1:1420"))
                .unwrap_or("http://tauri.localhost").to_owned();
            let data = ctx.app_handle().state::<ShellPaths>().data_dir.clone();
            tauri::async_runtime::spawn_blocking(move || {
                use std::io::Read;
                let icon = (|| {
                    if digest.len() != 40 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {return None}
                    let mut bytes = Vec::new();
                    std::fs::File::open(data.join("cache/rasters").join(digest)).ok()?.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes).ok()?;
                    (bytes.len() <= 4 * 1024 * 1024 && bytes.starts_with(b"\x89PNG\r\n\x1a\n")).then_some(bytes)
                })();
                let status = if icon.is_some(){200}else{404};
                responder.respond(tauri::http::Response::builder().status(status).header("Content-Type","image/png")
                    .header("Access-Control-Allow-Origin", origin).header("Vary","Origin")
                    .header("Cache-Control", if status == 200 {"public,max-age=31536000,immutable"} else {"no-store"})
                    .body(icon.unwrap_or_default()).unwrap());
            });
        })
        .register_uri_scheme_protocol("suiteasset", |ctx, request| {
            let name=request.uri().path().trim_start_matches('/');
            let mime=match name {"index.html"=>"text/html; charset=utf-8","console.js"=>"text/javascript; charset=utf-8","console.css"=>"text/css; charset=utf-8","command_block.png"=>"image/png",_=>""};
            let data=&ctx.app_handle().state::<ShellPaths>().data_dir;
            let asset=if mime.is_empty(){None}else{suite_install::current(data).and_then(|dir|suite_install::asset(&dir,name)).ok()};
            tauri::http::Response::builder().status(if asset.is_some(){200}else{404})
                .header("Content-Type",mime).header("Cache-Control","no-store")
                .header("Content-Security-Policy","default-src 'none'; script-src http://suiteasset.localhost; style-src http://suiteasset.localhost; img-src http://suiteasset.localhost https://cdn.modrinth.com https://media.forgecdn.net data:; base-uri 'none'; form-action 'none'")
                .body(asset.unwrap_or_default()).unwrap()
        })
        .manage(std::sync::Arc::new(service))
        .manage(ShellPaths { data_dir })
        .manage(service::CatalogQueries::default())
        .manage(suite::CatalogTransfers::default())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_fs::init())
        .invoke_handler(tauri::generate_handler![
            suite::suite_info,
            suite::suite_deactivate,
            suite::suite_shortcut,
            suite::suite_pick,
            suite::suite_install_local,
            suite::suite_request,
            suite::suite_pack_files,
            suite::suite_pack_search,
            suite::suite_create_server,
            suite::suite_prepare_java,
            java::list_java,
            java::discover_java,
            java::scan_java,
            java::add_java,
            java::java_delete_preview,
            java::delete_java,
            java::open_java_folder,
            java::instance_java_statuses,
            java::set_instance_java,
            java::java_catalog,
            downloads::active_downloads,
            downloads::download_history,
            downloads::download_origin_activity,
            downloads::status_download,
            downloads::start_download,
            downloads::retry_download,
            downloads::dismiss_download,
            downloads::wait_download,
            downloads::choose_download_directory,
            downloads::open_download_source,
            service::list_versions,
            service::list_game_catalog,
            service::query_component_catalog,
            service::configure_curseforge,
            service::search_resources,
            service::list_resource_files,
            service::check_resource_file,
            service::list_installed_resources,
            service::list_resource_worlds,
            service::set_resource_enabled,
            service::remove_resource_file,
            instances::create_and_install,
            service::cancel,
            service::control_download,
            service::status,
            service::subscribe_job,
            service::unsubscribe_job,
            service::data_directory,
            accounts::start_auth,
            accounts::start_littleskin,
            accounts::select_littleskin_profile,
            accounts::auth_status,
            accounts::cancel_auth,
            accounts::list_accounts,
            accounts::select_account,
            accounts::create_offline_account,
            accounts::remove_account,
            accounts::clear_account_selection,
            accounts::copy_auth_code,
            accounts::open_auth_verification,
            instances::create_instance,
            instances::list_instances,
            instances::rename_instance,
            instances::select_instance,
            instances::set_instance_isolation,
            instances::set_launcher_isolation_policy,
            instances::launcher_state,
            instances::set_launcher_settings,
            instances::host_memory_capacity,
            workbench::resource_install_name,
            workbench::workspace_paths,
            workbench::portable_settings,
            workbench::restore_portable_settings,
            workbench::open_workspace_folder,
            workbench::read_workspace_feed,
            workbench::newer_launcher_version,
            workbench::save_preferences_file,
            instances::get_launch_defaults,
            instances::save_launch_defaults,
            instances::start_instance_install,
            instances::set_instance_loader,
            instances::update_instance_config,
            instances::launch_instance,
            instances::list_instance_sessions,
            instances::launch_attempts,
            instances::set_play_note,
            instances::resource_bookmarks,
            instances::set_resource_bookmark,
            pack_repair::pack_reserve_estimate,
            pack_repair::pack_update_preview,
            pack_repair::explain_material,
            pack_repair::platform_pack_origin,
            pack_repair::pack_repair_preview,
            pack_repair::repair_pack_members,
            player::player_tool,
            player::moment_image,
            checklist::play_checklist,
            checklist::compare_play_checklists,
            checklist::compare_extension_snapshots,
            checklist::save_play_checklist,
            checklist::save_environment_recipe,
            instances::instance_log_tail,
            appearance::get_appearance,
            appearance::get_account_skin,
            appearance::get_cached_account_skin,
            appearance::skin_history_retention,
            appearance::set_skin_history_retention,
            appearance::open_skin_history,
            window_memory::foreground_cursor,
            versions::list_version_pools,
            versions::version_scan_bootstrap,
            versions::local_version_delete_preview,
            versions::delete_local_version,
            versions::start_version_scan,
            versions::version_scan_status,
            versions::cancel_version_scan,
            versions::add_version_root,
            versions::set_version_discovery_exclusions,
            versions::choose_version_root,
            versions::choose_local_modpack,
            versions::choose_java_executable,
            versions::get_version_settings,
            versions::set_version_settings,
            versions::version_memory_preview,
            versions::get_version_cover,
            versions::choose_version_cover,
            versions::set_version_cover,
            local_mods::list_local_mods,
            local_mods::version_mods_shared,
            local_mods::reveal_local_mod,
            local_mods::set_local_mod_enabled,
            local_mods::remove_local_mod,
            local_mods::install_local_mod,
            local_mods::check_local_mod_updates,
            local_mods::export_version_zip,
            local_mods::choose_local_mod,
            local_mods::choose_version_zip,
            versions::open_version_directory,
            versions::choose_version_launch_script,
            versions::export_version_launch_script,
            appearance::update_appearance
        ])
        .manage(subscriptions::Subscriptions::default())
        .manage(Closing::default())
        .on_window_event(move |window, event| {
            #[cfg(windows)]
            if matches!(event, tauri::WindowEvent::Resized(_)) {
                window_memory::on_resize(window, &minimized);
            }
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
                            window
                                .state::<std::sync::Arc<ylmcl_app::AppService>>()
                                .shutdown()
                                .await;
                            window.state::<Closing>().0.store(2, Ordering::Release);
                            let _ = window.close();
                        });
                    }
                }
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                #[cfg(windows)]
                if window.state::<window_memory::GameWindows>().parked() {
                    window_memory::reclaim();
                }
                window
                    .state::<service::CatalogQueries>()
                    .close(window.label());
                window
                    .state::<subscriptions::Subscriptions>()
                    .remove_window(window.label());
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                while download_changes.changed().await.is_ok() {
                    tokio::time::sleep(std::time::Duration::from_millis(33)).await;
                    let revision = *download_changes.borrow_and_update();
                    let _ = handle.emit("download-tasks-changed", revision);
                }
            });
            let config = &app.config().app.windows[0];
            let mut window = tauri::WebviewWindowBuilder::from_config(app, config)?;
            if std::env::args_os().any(|arg|arg=="--server-console") {
                window=window.initialization_script("if (window === window.top) location.hash = 'server-console';");
            }
            if let Some(directory) = profile_dir {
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
        .build(tauri::generate_context!())?;
    app.run(|_handle, _event| {
        #[cfg(windows)]
        if let tauri::RunEvent::ExitRequested {
            code: None, api, ..
        } = _event
        {
            if _handle.state::<window_memory::GameWindows>().parked() {
                api.prevent_exit();
            }
        }
    });
    Ok(())
}
