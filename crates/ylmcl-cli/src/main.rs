mod cache;
mod java;
mod sharing;
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;
mod tasks;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use std::time::Duration;
use ylmcl_app::install_events::{launch_report_to_json, InstallEvent};
use ylmcl_app::{AppConfig, AppService, JobEvent, JobOutcome};
use ylmcl_cli::instance::{
    instance_usage, parse_instance_args, parse_sessions_args, InstanceAction, InstanceArgs,
};
use ylmcl_cli::{
    cancelled_line, catalog_usage, classify, config, create_install_usage, display_target,
    done_line, event_to_json, failure_line, format_size, human_state, merge_version_settings,
    mods_usage, parse_args, parse_catalog_args, parse_create_install_args, parse_mods_args,
    parse_resources_args, parse_versions_args, resources_usage, role_name, usage, version,
    versions_usage, Args, CatalogAction, Command, ConcurrencyRequest, DownloadSourceMode,
    JobTerminal, ModsAction, ResourcesAction, TerminalKind, TerminalOutcome, VersionsAction,
    EXIT_ARGS, EXIT_CANCELLED, EXIT_INSTALL, EXIT_OK,
};

use ylmcl_contract::{
    AccountTargetRequest, AccountsResponse, AddVersionRootRequest, AuthAttemptSnapshot,
    AuthAttemptTargetRequest, AuthState, CancelVersionScanRequest, CatalogSnapshot,
    CheckModUpdatesRequest, CheckModUpdatesResponse, CommandError, ComponentCatalogRequest,
    ConcurrencyLimit, CreateAndInstallRequest, CreateInstanceRequest, DeleteLocalVersionRequest,
    DeleteLocalVersionResponse, ErrorCode, ExportVersionZipRequest, ExportVersionZipResponse,
    GameCatalogRequest, GameCatalogSnapshot, GetVersionSettingsRequest, ImportModpackRequest,
    InstallLocalModRequest, InstanceSource, InstanceSummary, LaunchReport, LaunchRequest,
    LaunchState, ListLocalModsRequest, ListLocalModsResponse, ListSessionsResponse,
    ListVersionPoolsResponse, LocalModRow, LocalVersionDeletePreview,
    LocalVersionDeletePreviewRequest, LocalVersionEntry, ModUpdateApplyRequest,
    ModUpdateApplyResponse, ModpackInstallRequest, PageRequest, RemoveLocalModRequest,
    RenameInstanceRequest, ResourceFilesRequest, ResourceHandleRequest, ResourceInstallRequest,
    ResourceQuery, ResourceSetEnabledRequest, SelectInstanceRequest, SetInstanceLoaderRequest,
    SetLocalModEnabledRequest, SetVersionSettingsRequest, SourceMode, StartAuthRequest,
    StartInstallRequest, StartVersionScanRequest, StartVersionScanResponse, VersionPoolSnapshot,
    VersionScanBootstrapResponse, VersionScanStatus, VersionSettingsResponse,
};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args).await;
    std::process::exit(code);
}

async fn run_tasks(raw: &[String]) -> i32 {
    let args = match tasks::parse(raw) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}");
            return EXIT_ARGS;
        }
    };
    let service = match AppService::new(AppConfig {
        cache: Some(args.data_dir.join("cache")),
        data_dir: Some(args.data_dir),
        ..Default::default()
    }) {
        Ok(service) => service,
        Err(error) => {
            eprintln!("{}", error.message);
            return EXIT_INSTALL;
        }
    };
    let result: Result<serde_json::Value, CommandError> = async {
        match args.action.as_str() {
            "list" => Ok(serde_json::to_value(service.list_downloads()).expect("task DTO")),
            "show" => service
                .download_status(args.id.as_deref().unwrap())
                .map(|task| serde_json::to_value(task).expect("task DTO")),
            "discard" => {
                service.dismiss_download(args.id.as_deref().unwrap())?;
                Ok(serde_json::json!({"discarded":args.id}))
            }
            "save-url" | "continue" => {
                let task = if let Some(request) = args.link {
                    service.start_download(ylmcl_contract::DownloadRecipe::Url(request))?
                } else {
                    service.retry_download(args.id.as_deref().unwrap())?
                };
                let id = &task.task_id;
                if let Some(token) = service.cancel_handle(id) {
                    install_ctrl_c_handler(&token);
                }
                let result = service.wait_download(id).await?;
                Ok(serde_json::to_value(result).expect("task DTO"))
            }
            _ => unreachable!(),
        }
    }
    .await;
    match result {
        Ok(value) => {
            if args.json {
                write_json(&value);
            } else {
                println!("{}", serde_json::to_string_pretty(&value).unwrap());
            }
            match value.get("state").and_then(|state| state.as_str()) {
                Some("failed" | "requires_resume") => EXIT_INSTALL,
                Some("cancelled") => EXIT_CANCELLED,
                _ => EXIT_OK,
            }
        }
        Err(error) => {
            if args.json {
                write_json(&serde_json::json!({"error":error}));
            } else {
                eprintln!("{}", error.message);
            }
            EXIT_INSTALL
        }
    }
}

async fn run(raw: &[String]) -> i32 {
    if raw.first().is_some_and(|arg| arg == "player") {
        return run_player(&raw[1..]).await;
    }
    // One terminal gate is shared by the event writer, the final result
    // branch, the cancellation branch, and the panic hook, so a process
    // records exactly one terminal outcome and writes at most one line for it.
    let terminal = JobTerminal::default();
    install_panic_hook(
        terminal.clone(),
        raw.iter().any(|argument| argument == "--json"),
    );
    if std::env::var_os("YLMCL_TEST_PANIC").is_some() {
        panic!("injected panic for the terminal-line test");
    }
    // `install --version <MC>` keeps its meaning; the bare flag is the product
    // identity, fed by the same constant as the user agent.
    if matches!(raw, [flag] if flag == "--version" || flag == "-V") {
        println!("{}", version::version_line());
        return EXIT_OK;
    }
    if raw.first().map(String::as_str) == Some("tasks") {
        return run_tasks(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("cache") {
        return cache::run(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("sharing") {
        return sharing::run(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("java") {
        return java::run(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("instance") {
        return run_instance(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("sessions") {
        return run_sessions(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("auth") {
        return run_auth(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("catalog") {
        return run_catalog(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("create-install") {
        return run_create_install(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("resources") {
        return run_resources(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("versions") {
        return run_versions(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("mods") {
        return run_mods(&raw[1..]).await;
    }
    let args = match parse_args(raw) {
        Ok(args) => args,
        Err(error) => {
            if raw.iter().any(|arg| arg == "--json") && terminal.claim(TerminalOutcome::Failed) {
                write_json(&failure_line(&error.to_string()));
            }
            eprintln!("error: {error}");
            eprintln!("{}", usage());
            return error.exit_code();
        }
    };
    if args.help {
        println!("{}", usage());
        return EXIT_OK;
    }
    let loaded = match args.config.as_deref() {
        Some(path) => config::load_explicit(path),
        None => config::load(config::default_config_path().as_deref()),
    };
    let loaded = match loaded {
        Ok(loaded) => loaded,
        Err(error) => {
            if args.json && terminal.claim(TerminalOutcome::Failed) {
                write_json(&failure_line(&error.to_string()));
            }
            eprintln!("error: {error}");
            return error.exit_code();
        }
    };
    let resolved = config::resolve(args.concurrency, &loaded);
    config::hint_if_far_from_sweet_spot(&resolved);
    let resolved_source = config::resolve_source(args.download_source, &loaded);
    if !args.json {
        eprintln!(
            "concurrency: {} (from {})",
            resolved.request.effective_label(),
            resolved.source
        );
        eprintln!(
            "download source: {} (from {})",
            resolved_source.mode, resolved_source.source
        );
    }

    let game_dir = match ylmcl_cli::prepare_game_dir(&args.game_dir) {
        Ok(path) => path,
        Err(error) => return install_failure(&args, &terminal, error.to_string()),
    };

    // The service owns the metadata fetch, the plan, the asset index, the
    // downloader and the orchestrator. The CLI only chooses the per-request
    // values and renders what comes back.
    let app_config = AppConfig {
        data_dir: Some(game_dir.join(".ylmcl")),
        cache: args.cache.clone(),
        assets_base_url: args.assets_base.clone(),
        lock_timeout: args.lock_timeout,
        verbose: args.verbose,
        user_agent: Some(version::user_agent()),
        default_concurrency: concurrency_limit(resolved.request),
        default_source_mode: source_mode(resolved_source.mode),
        ..AppConfig::default()
    };
    let service = match AppService::new(app_config) {
        Ok(service) => service,
        Err(error) => return report_failure(args.json, error.to_string(), EXIT_INSTALL, &terminal),
    };
    if args.command == Command::Launch {
        return run_launch(&args, &service, &terminal).await;
    }

    let mut request = StartInstallRequest::new(&args.version, game_dir);
    request.concurrency = Some(concurrency_limit(resolved.request));
    request.source_mode = Some(source_mode(resolved_source.mode));
    request.installer_java = args.installer_java.clone();
    request.installer_sha1 = args.installer_sha1.clone();
    run_install_job(&service, request, args.json, terminal).await
}

/// Subscribe before starting, render the job, and report one terminal result.
/// Both the legacy `install` command and `instance install` share this path so
/// neither can invent a different terminal rule.
async fn run_install_job(
    service: &AppService,
    request: StartInstallRequest,
    json: bool,
    terminal: JobTerminal,
) -> i32 {
    let mut events = service.subscribe();
    let started = match service.start_install(request) {
        Ok(started) => started,
        Err(error) => {
            return report_failure(
                json,
                error.to_string(),
                command_error_exit_code(&error),
                &terminal,
            )
        }
    };
    if let Some(token) = service.cancel_handle(&started.job_id) {
        install_ctrl_c_handler(&token);
    }

    let job_id = started.job_id.clone();
    let filter_id = job_id.clone();
    let writer_game_dir = started.game_dir;
    let writer_assets_dir = writer_game_dir.join("assets");
    let writer_terminal = terminal.clone();
    let writer = tokio::spawn(async move {
        let mut writer =
            EventWriter::new(json, writer_game_dir, writer_assets_dir, writer_terminal);
        loop {
            match events.recv().await {
                Ok(JobEvent::Progress { job_id, event }) if job_id == filter_id => {
                    writer.handle(&event)
                }
                // The job coalesced intermediate progress away: say so instead
                // of pretending the stream was complete.
                Ok(JobEvent::ProgressDropped { job_id, dropped }) if job_id == filter_id => {
                    writer.handle_dropped(dropped)
                }
                // Only this job's terminal event ends the loop; another job's
                // event is never ours to render.
                Ok(JobEvent::Finished { job_id, .. }) if job_id == filter_id => break,
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(missed)) => {
                    writer.handle_lagged(missed)
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let outcome = match service.wait(&job_id).await {
        Ok(outcome) => outcome,
        Err(error) => {
            return report_failure(
                json,
                error.to_string(),
                command_error_exit_code(&error),
                &terminal,
            )
        }
    };
    // Every progress event is already queued ahead of the terminal one; wait
    // for the writer so stdout ordering matches the install order.
    let _ = writer.await;

    match outcome {
        JobOutcome::Completed(result) => {
            if json {
                write_json(result.as_ref());
            } else {
                println!("{result}");
            }
            EXIT_OK
        }
        JobOutcome::Succeeded(outcome) => {
            if json {
                if terminal.claim(TerminalOutcome::Done) {
                    write_json(&done_line(&outcome));
                }
            } else {
                println!(
                    "installed={} skipped={} bytes={} marker={}",
                    outcome.files_installed,
                    outcome.files_skipped,
                    outcome.bytes_downloaded,
                    outcome.marker.display()
                );
            }
            EXIT_OK
        }
        JobOutcome::Cancelled => {
            if json && terminal.claim(TerminalOutcome::Cancelled) {
                write_json(&cancelled_line());
            }
            eprintln!("error: cancelled");
            EXIT_CANCELLED
        }
        JobOutcome::Failed(error) => report_failure(
            json,
            error.to_string(),
            command_error_exit_code(&error),
            &terminal,
        ),
    }
}

fn load_cli_config(
    explicit: Option<&std::path::Path>,
) -> Result<config::Config, ylmcl_cli::CliError> {
    match explicit {
        Some(path) => config::load_explicit(path),
        None => config::load(config::default_config_path().as_deref()),
    }
}

fn instance_config(args: &InstanceArgs, loaded: &config::Config) -> AppConfig {
    let resolved = config::resolve(args.concurrency, loaded);
    let resolved_source = config::resolve_source(args.download_source, loaded);
    let data_dir = std::path::absolute(&args.data_dir).unwrap_or_else(|_| args.data_dir.clone());
    AppConfig {
        data_dir: Some(data_dir),
        cache: args.cache.clone(),
        lock_timeout: args.lock_timeout,
        verbose: args.verbose,
        user_agent: Some(version::user_agent()),
        default_concurrency: concurrency_limit(resolved.request),
        default_source_mode: source_mode(resolved_source.mode),
        ..AppConfig::default()
    }
}

fn print_instance(summary: &InstanceSummary) {
    println!("id: {}", summary.id);
    println!("name: {}", summary.name);
    println!("version: {}", summary.game_version().unwrap_or("-"));
    println!("game_dir: {}", summary.game_dir.display());
    println!("source: {} ({})", summary.source.kind, summary.source.id);
    match summary.java.as_ref() {
        Some(java) => println!(
            "java: {}{}",
            java.path.display(),
            java.major
                .map(|major| format!(" (Java {major})"))
                .unwrap_or_default()
        ),
        None => println!("java: -"),
    }
    println!(
        "identity: {} ({})",
        summary.identity.name, summary.identity.uuid
    );
    println!("installed: {}", summary.installed);
    println!("selected: {}", summary.selected);
    println!("install_revision: {}", summary.install_revision);
}

fn print_session(report: &ylmcl_contract::SessionReport) {
    println!(
        "session {} instance={} state={} pid={} exit={} reason={} alive={} owned={}",
        report.session_id,
        report.instance_id.as_deref().unwrap_or("-"),
        report.state.as_str(),
        report.pid,
        report
            .exit_code
            .map(|code| code.to_string())
            .unwrap_or_else(|| "-".to_string()),
        report.reason.map(|reason| reason.as_str()).unwrap_or("-"),
        report
            .process_alive
            .map(|alive| alive.to_string())
            .unwrap_or_else(|| "unknown".to_string()),
        report.owned_by_this_process
    );
    println!("  log: {}", report.log_path.display());
}

fn print_sessions(response: ListSessionsResponse, session_filter: Option<&str>, json: bool) -> i32 {
    let sessions: Vec<_> = response
        .sessions
        .into_iter()
        .filter(|session| {
            session_filter
                .map(|wanted| session.session_id == wanted)
                .unwrap_or(true)
        })
        .collect();
    if json {
        let filtered = ListSessionsResponse {
            sessions,
            issues: response.issues,
        };
        write_json(&serde_json::to_value(&filtered).expect("sessions serialize"));
        return EXIT_OK;
    }
    if sessions.is_empty() {
        match session_filter {
            Some(wanted) => println!("no session {wanted}"),
            None => println!("sessions: 0"),
        }
    } else {
        println!("sessions: {}", sessions.len());
        for session in &sessions {
            print_session(session);
        }
    }
    for issue in &response.issues {
        eprintln!(
            "warning: session record {}: {}",
            issue.path.display(),
            issue.message
        );
    }
    EXIT_OK
}

async fn run_instance(raw: &[String]) -> i32 {
    let terminal = JobTerminal::default();
    let args = match parse_instance_args(raw) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("error: {error}");
            eprintln!("{}", instance_usage());
            return error.exit_code();
        }
    };
    if args.help {
        println!("{}", instance_usage());
        return EXIT_OK;
    }
    let loaded = match load_cli_config(args.config.as_deref()) {
        Ok(loaded) => loaded,
        Err(error) => {
            return report_failure(args.json, error.to_string(), error.exit_code(), &terminal)
        }
    };
    let service = match AppService::new(instance_config(&args, &loaded)) {
        Ok(service) => service,
        Err(error) => return report_failure(args.json, error.to_string(), EXIT_INSTALL, &terminal),
    };
    let instance_id = args.id.as_deref().unwrap_or_default();
    let result: Result<i32, CommandError> = match args.action {
        InstanceAction::Create => {
            let source = args.source.map(|kind| InstanceSource {
                kind,
                id: kind.to_string(),
                adapter: Some("cli-instance-create".to_string()),
                note: None,
            });
            service
                .create_instance(CreateInstanceRequest {
                    name: args.name.clone().unwrap_or_default(),
                    version: args.version.clone().unwrap_or_default(),
                    source,
                    java: args.java.clone(),
                    player_name: args.player_name.clone(),
                    memory_mb: args.memory_mb,
                    components: args.loader.clone().into_iter().collect(),
                })
                .map(|summary| {
                    if args.json {
                        write_json(&serde_json::to_value(&summary).expect("instance serialize"));
                    } else {
                        print_instance(&summary);
                    }
                    EXIT_OK
                })
        }
        InstanceAction::List => service.open_instances().await.map(|response| {
            if args.json {
                write_json(&serde_json::to_value(&response).expect("instances serialize"));
            } else {
                println!(
                    "instances: {} selected={}",
                    response.instances.len(),
                    response.selected_instance_id.as_deref().unwrap_or("-")
                );
                for instance in &response.instances {
                    println!(
                        "{} name={:?} version={} installed={} selected={} dir={}",
                        instance.id,
                        instance.name,
                        instance.game_version().unwrap_or("-"),
                        instance.installed,
                        instance.selected,
                        instance.game_dir.display()
                    );
                }
                for issue in &response.issues {
                    eprintln!(
                        "warning: instance document {}: {}",
                        issue.path.display(),
                        issue.message
                    );
                }
            }
            EXIT_OK
        }),
        InstanceAction::Show => service.instance(instance_id).map(|summary| {
            if args.json {
                write_json(&serde_json::to_value(&summary).expect("instance serialize"));
            } else {
                print_instance(&summary);
            }
            EXIT_OK
        }),
        InstanceAction::Rename => service
            .rename_instance(RenameInstanceRequest {
                instance_id: instance_id.to_string(),
                name: args.name.clone().unwrap_or_default(),
            })
            .map(|summary| {
                if args.json {
                    write_json(&serde_json::to_value(&summary).expect("instance serialize"));
                } else {
                    print_instance(&summary);
                }
                EXIT_OK
            }),
        InstanceAction::Import => service
            .import_modpack(ImportModpackRequest {
                update_from: None,
                keep_repair_materials: Some(args.keep_repair_materials),
                path: args.file.clone().unwrap_or_default(),
                name: args.name.clone(),
                java: args.java.clone(),
            })
            .await
            .map(|response| {
                if args.json {
                    write_json(
                        &serde_json::to_value(&response).expect("import response serialize"),
                    );
                } else {
                    print_instance(&response.instance);
                    println!(
                        "imported: {} managed file(s), {} override(s){}",
                        response.managed_files,
                        response.overrides,
                        response
                            .loader
                            .as_ref()
                            .map(|loader| format!("; loader {}", loader.id))
                            .unwrap_or_default()
                    );
                }
                EXIT_OK
            }),
        InstanceAction::Loader => service
            .set_instance_loader(SetInstanceLoaderRequest {
                instance_id: instance_id.to_string(),
                loader: if args.clear_loader {
                    None
                } else {
                    args.loader.clone()
                },
            })
            .map(|summary| {
                if args.json {
                    write_json(&serde_json::to_value(&summary).expect("instance serialize"));
                } else {
                    print_instance(&summary);
                }
                EXIT_OK
            }),
        InstanceAction::Select => service
            .select_instance(SelectInstanceRequest {
                instance_id: instance_id.to_string(),
            })
            .map(|state| {
                if args.json {
                    write_json(&serde_json::to_value(&state).expect("launcher state serialize"));
                } else {
                    println!(
                        "selected: {}",
                        state.selected_instance_id.as_deref().unwrap_or("-")
                    );
                }
                EXIT_OK
            }),
        InstanceAction::Install => {
            let mut request = StartInstallRequest::for_instance(instance_id);
            request.cache = args.cache.clone();
            request.concurrency = args.concurrency.map(concurrency_limit);
            request.source_mode = args.download_source.map(source_mode);
            request.installer_java = args.installer_java.clone();
            request.installer_sha1 = args.installer_sha1.clone();
            return run_install_job(&service, request, args.json, terminal).await;
        }
        InstanceAction::Launch => {
            let mut request = LaunchRequest::for_instance(instance_id);
            request.account_id = args.account.clone();
            request.wait = args.wait;
            request.timeout_ms = args.timeout_ms;
            service.launch(request).await.map(|report| {
                if args.json {
                    write_json(&launch_report_to_json(&report));
                } else {
                    print_launch(&report);
                }
                launch_exit_code(&report)
            })
        }
        InstanceAction::Attempts => service.launch_attempts(instance_id).map(|items| {
            write_json(&serde_json::to_value(items).expect("serialize attempts"));
            EXIT_OK
        }),
        InstanceAction::Checklist => service.play_checklist(instance_id).map(|list| {
            write_json(&serde_json::to_value(list).expect("serialize checklist"));
            EXIT_OK
        }),
        InstanceAction::RepairPreview => {
            service
                .pack_repair_preview(instance_id)
                .await
                .map(|preview| {
                    write_json(&serde_json::to_value(preview).expect("serialize repair preview"));
                    EXIT_OK
                })
        }
        InstanceAction::Sessions => service
            .list_instance_sessions(instance_id)
            .map(|response| print_sessions(response, args.session.as_deref(), args.json)),
    };
    match result {
        Ok(code) => code,
        Err(error) => report_failure(
            args.json,
            error.to_string(),
            command_error_exit_code(&error),
            &terminal,
        ),
    }
}

async fn run_sessions(raw: &[String]) -> i32 {
    let terminal = JobTerminal::default();
    let args = match parse_sessions_args(raw) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("error: {error}");
            eprintln!("{}", instance_usage());
            return error.exit_code();
        }
    };
    if args.help {
        println!("{}", instance_usage());
        return EXIT_OK;
    }
    let result = if let Some(game_dir) = args.game_dir.as_deref() {
        let service = match AppService::new(AppConfig {
            user_agent: Some(version::user_agent()),
            ..AppConfig::default()
        }) {
            Ok(service) => service,
            Err(error) => {
                return report_failure(args.json, error.to_string(), EXIT_INSTALL, &terminal)
            }
        };
        service.list_game_sessions(game_dir)
    } else {
        let data_dir = args.data_dir.clone().unwrap_or_default();
        let service = match AppService::new(AppConfig {
            data_dir: Some(data_dir),
            user_agent: Some(version::user_agent()),
            ..AppConfig::default()
        }) {
            Ok(service) => service,
            Err(error) => {
                return report_failure(args.json, error.to_string(), EXIT_INSTALL, &terminal)
            }
        };
        service.list_instance_sessions(args.instance.as_deref().unwrap_or_default())
    };
    match result {
        Ok(response) => print_sessions(response, args.session.as_deref(), args.json),
        Err(error) => report_failure(
            args.json,
            error.to_string(),
            command_error_exit_code(&error),
            &terminal,
        ),
    }
}

fn auth_usage() -> &'static str {
    "ylmcl-cli auth login [--client-id <ID>] [--data-dir <DIR>] [--json]\n       ylmcl-cli auth status <ATTEMPT-ID> [--data-dir <DIR>] [--json]\n       ylmcl-cli auth list [--data-dir <DIR>] [--json]\n       ylmcl-cli auth select <ACCOUNT-ID> [--data-dir <DIR>] [--json]\n       ylmcl-cli auth remove <ACCOUNT-ID> [--data-dir <DIR>] [--json]"
}

async fn run_player(args: &[String]) -> i32 {
    const USAGE: &str = "ylmcl-cli player --data-dir <DIR> --request <request.json>";
    if args.len() == 1 && matches!(args[0].as_str(), "-h" | "--help") {
        println!("{USAGE}");
        return EXIT_OK;
    }
    if args.len() != 4 || args[0] != "--data-dir" || args[2] != "--request" {
        eprintln!("{USAGE}");
        return EXIT_ARGS;
    }
    let result = async {
        let data_dir = std::path::absolute(&args[1]).map_err(|e| e.to_string())?;
        let reader = std::fs::File::open(&args[3]).map_err(|e| e.to_string())?;
        let request =
            serde_json::from_reader(std::io::BufReader::new(reader)).map_err(|e| e.to_string())?;
        let loaded = load_cli_config(None).map_err(|e| e.to_string())?;
        let service = AppService::new(AppConfig {
            data_dir: Some(data_dir),
            user_agent: Some(version::user_agent()),
            default_concurrency: concurrency_limit(config::resolve(None, &loaded).request),
            default_source_mode: source_mode(config::resolve_source(None, &loaded).mode),
            ..Default::default()
        })
        .map_err(|e| e.message)?;
        service.player_tool(request).await.map_err(|e| e.message)
    }
    .await;
    match result {
        Ok(result) => {
            println!("{}", serde_json::to_string(&result).expect("wire result"));
            EXIT_OK
        }
        Err(message) => {
            eprintln!("{message}");
            3
        }
    }
}

fn default_auth_data_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("cannot locate this executable: {error}"))?;
    let exe_dir = exe
        .parent()
        .ok_or_else(|| "the executable has no parent directory".to_string())?;
    let choice = ylmcl_contract::select_data_dir(exe_dir);
    ylmcl_contract::data_dir(exe_dir, choice)
        .ok_or_else(|| "no per-user data directory is available; pass --data-dir".to_string())
}

fn auth_service(data_dir: PathBuf) -> Result<AppService, CommandError> {
    AppService::new(AppConfig {
        data_dir: Some(data_dir),
        user_agent: Some(version::user_agent()),
        ..AppConfig::default()
    })
}

fn print_accounts(accounts: &AccountsResponse, json: bool) {
    if json {
        write_json(&serde_json::to_value(accounts).unwrap_or_default());
        return;
    }
    if accounts.accounts.is_empty() {
        println!("no Microsoft accounts are stored");
        return;
    }
    for account in &accounts.accounts {
        println!(
            "{}{}  {}  {}{}",
            if accounts.selected_account_id.as_deref() == Some(account.account_id.as_str()) {
                "* "
            } else {
                "  "
            },
            account.account_id,
            account.player_name,
            account.player_uuid,
            if account.needs_reauth {
                "  (needs reauthorization)"
            } else {
                ""
            }
        );
    }
}

fn print_auth_snapshot(snapshot: &AuthAttemptSnapshot, json: bool) {
    if json {
        write_json(&serde_json::to_value(snapshot).unwrap_or_default());
        return;
    }
    match snapshot.state {
        AuthState::WaitingForUser | AuthState::Verifying => {
            println!("open {}", snapshot.verification_uri);
            println!(
                "enter code {} (expires in {}s)",
                snapshot.user_code, snapshot.expires_in_seconds
            );
            if snapshot.state == AuthState::Verifying {
                println!("the Microsoft account was confirmed; checking Xbox and Minecraft...");
            }
        }
        AuthState::Succeeded => {
            if let Some(account) = snapshot.account.as_ref() {
                println!(
                    "signed in as {} ({})",
                    account.player_name, account.account_id
                );
            }
        }
        AuthState::Rejected | AuthState::Failed | AuthState::Expired | AuthState::Cancelled => {
            if let Some(error) = snapshot.error.as_ref() {
                eprintln!("error: {}", error.message);
            }
        }
    }
}

async fn run_auth(raw: &[String]) -> i32 {
    let mut json = false;
    let mut data_dir: Option<PathBuf> = None;
    let mut client_id: Option<String> = None;
    let mut words: Vec<String> = Vec::new();
    let mut index = 0;
    while index < raw.len() {
        match raw[index].as_str() {
            "--json" => {
                json = true;
                index += 1;
            }
            "--data-dir" => {
                let Some(value) = raw.get(index + 1) else {
                    eprintln!("error: --data-dir requires a value");
                    return EXIT_ARGS;
                };
                data_dir = Some(PathBuf::from(value));
                index += 2;
            }
            "--client-id" => {
                let Some(value) = raw.get(index + 1) else {
                    eprintln!("error: --client-id requires a value");
                    return EXIT_ARGS;
                };
                client_id = Some(value.clone());
                index += 2;
            }
            "--help" | "-h" => {
                println!("{}", auth_usage());
                return EXIT_OK;
            }
            other => {
                words.push(other.to_string());
                index += 1;
            }
        }
    }
    let Some(action) = words.first().map(String::as_str) else {
        eprintln!("{}", auth_usage());
        return EXIT_ARGS;
    };
    let data_dir = match data_dir {
        Some(dir) => dir,
        None => match default_auth_data_dir() {
            Ok(dir) => dir,
            Err(error) => {
                eprintln!("error: {error}");
                return EXIT_ARGS;
            }
        },
    };
    let service = match auth_service(data_dir) {
        Ok(service) => service,
        Err(error) => {
            eprintln!("error: {error}");
            return EXIT_INSTALL;
        }
    };
    let terminal = JobTerminal::default();
    match action {
        "login" => {
            let snapshot = match service.start_auth(StartAuthRequest { client_id }).await {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    let code = command_error_exit_code(&error);
                    return report_failure(json, error.message, code, &terminal);
                }
            };
            print_auth_snapshot(&snapshot, json);
            if snapshot.state.is_terminal() {
                return auth_snapshot_exit(&snapshot);
            }
            let attempt_id = snapshot.attempt_id.clone();
            let cancel = Arc::new(AtomicBool::new(false));
            install_auth_cancel(Arc::clone(&cancel));
            let interval = Duration::from_secs(snapshot.interval_seconds.max(1));
            loop {
                // Poll the cancellation flag often enough that Ctrl+C does not
                // have to wait for a full device-code interval.
                let deadline = tokio::time::Instant::now() + interval;
                while tokio::time::Instant::now() < deadline {
                    if cancel.load(Ordering::SeqCst) {
                        let target = AuthAttemptTargetRequest {
                            attempt_id: attempt_id.clone(),
                        };
                        let snapshot = match service.cancel_auth(&target) {
                            Ok(snapshot) => snapshot,
                            Err(error) => {
                                let code = command_error_exit_code(&error);
                                return report_failure(json, error.message, code, &terminal);
                            }
                        };
                        print_auth_snapshot(&snapshot, json);
                        return auth_snapshot_exit(&snapshot);
                    }
                    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                    tokio::time::sleep(remaining.min(Duration::from_millis(100))).await;
                }
                let snapshot = match service.auth_status(&AuthAttemptTargetRequest {
                    attempt_id: attempt_id.clone(),
                }) {
                    Ok(snapshot) => snapshot,
                    Err(error) => {
                        let code = command_error_exit_code(&error);
                        return report_failure(json, error.message, code, &terminal);
                    }
                };
                if snapshot.state.is_terminal() {
                    print_auth_snapshot(&snapshot, json);
                    return auth_snapshot_exit(&snapshot);
                }
                if !json {
                    print!(".");
                    let _ = std::io::stdout().flush();
                }
            }
        }
        "status" => {
            let Some(attempt_id) = words.get(1) else {
                eprintln!("error: auth status needs an attempt id");
                return EXIT_ARGS;
            };
            match service.auth_status(&AuthAttemptTargetRequest {
                attempt_id: attempt_id.clone(),
            }) {
                Ok(snapshot) => {
                    print_auth_snapshot(&snapshot, json);
                    auth_snapshot_exit(&snapshot)
                }
                Err(error) => {
                    let code = command_error_exit_code(&error);
                    report_failure(json, error.message, code, &terminal)
                }
            }
        }
        "list" => match service.accounts() {
            Ok(accounts) => {
                print_accounts(&accounts, json);
                EXIT_OK
            }
            Err(error) => {
                let code = command_error_exit_code(&error);
                report_failure(json, error.message, code, &terminal)
            }
        },
        "select" | "remove" => {
            let Some(account_id) = words.get(1) else {
                eprintln!("error: auth {action} needs an account id (see auth list)");
                return EXIT_ARGS;
            };
            let request = AccountTargetRequest {
                account_id: account_id.clone(),
            };
            let result = if action == "select" {
                service.select_account(&request)
            } else {
                service.remove_account(&request)
            };
            match result {
                Ok(accounts) => {
                    print_accounts(&accounts, json);
                    EXIT_OK
                }
                Err(error) => {
                    let code = command_error_exit_code(&error);
                    report_failure(json, error.message, code, &terminal)
                }
            }
        }
        other => {
            eprintln!("error: unknown auth action: {other}");
            eprintln!("{}", auth_usage());
            EXIT_ARGS
        }
    }
}

fn auth_snapshot_exit(snapshot: &AuthAttemptSnapshot) -> i32 {
    match snapshot.state {
        AuthState::Succeeded => EXIT_OK,
        AuthState::Cancelled => EXIT_CANCELLED,
        AuthState::Expired | AuthState::Rejected | AuthState::Failed => {
            match snapshot.error.as_ref() {
                Some(error) => command_error_exit_code(error),
                None => EXIT_INSTALL,
            }
        }
        AuthState::WaitingForUser | AuthState::Verifying => EXIT_INSTALL,
    }
}
#[cfg(windows)]
mod console_ctrl {
    use std::sync::{Arc, Mutex};

    use ylmcl_app::CancelHandle;

    static CALLBACK: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);

    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
    }

    unsafe extern "system" fn handler(_ctrl_type: u32) -> i32 {
        if let Ok(guard) = CALLBACK.lock() {
            if let Some(callback) = guard.as_ref() {
                callback();
            }
        }
        1
    }

    pub fn install_callback(callback: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut guard) = CALLBACK.lock() {
            *guard = Some(callback);
        }
        unsafe {
            SetConsoleCtrlHandler(Some(handler), 1);
        }
    }

    pub fn install(token: &CancelHandle) {
        let token = token.clone();
        install_callback(Arc::new(move || token.cancel()));
    }
}

#[cfg(windows)]
fn install_ctrl_c_handler(token: &ylmcl_app::CancelHandle) {
    console_ctrl::install(token);
}

#[cfg(not(windows))]
fn install_ctrl_c_handler(_token: &ylmcl_app::CancelHandle) {}

#[cfg(windows)]
fn install_auth_cancel(cancel: Arc<AtomicBool>) {
    console_ctrl::install_callback(Arc::new(move || cancel.store(true, Ordering::SeqCst)));
}

#[cfg(not(windows))]
fn install_auth_cancel(_cancel: Arc<AtomicBool>) {}

/// Replace the default panic output with one bounded terminal NDJSON line.
/// The shared gate still wins only once, so a panic after `failed` or `done`
/// cannot add a second terminal line.
/// A launch reports what the process did: it started, or it exited. The CLI
/// never claims the game reached its main menu, because nothing here observes
/// that.
async fn run_launch(args: &Args, service: &AppService, terminal: &JobTerminal) -> i32 {
    let mut request = LaunchRequest::new(args.version.clone(), args.game_dir.clone());
    request.java = args.java.clone();
    request.player_name = args.player_name.clone();
    request.memory_mb = args.memory_mb;
    request.account_id = args.account.clone();
    request.wait = args.wait;
    request.timeout_ms = args.timeout_ms;
    match service.launch(request).await {
        Ok(report) => {
            if args.json {
                write_json(&launch_report_to_json(&report));
            } else {
                print_launch(&report);
            }
            launch_exit_code(&report)
        }
        Err(error) => {
            let code = command_error_exit_code(&error);
            report_failure(args.json, error.message, code, terminal)
        }
    }
}

/// `--wait` promises the child's exit code. A process that was killed by the
/// timeout, or one whose exit was never observed, has no code to forward; it
/// is a launch failure (3), not a successful launch.
fn launch_exit_code(report: &LaunchReport) -> i32 {
    match report.state {
        LaunchState::ProcessStarted => EXIT_OK,
        LaunchState::Exited => report.exit_code.unwrap_or(EXIT_INSTALL),
    }
}

fn print_launch(report: &LaunchReport) {
    println!(
        "java: {} (Java {}, {})",
        report.java.display(),
        report.java_major,
        report.java_source
    );
    println!(
        "main: {} ({} classpath entries)",
        report.main_class, report.classpath_entries
    );
    match report.state {
        LaunchState::Exited => match report.exit_code {
            Some(code) => println!("process {} exited with code {code}", report.pid),
            None if report.timed_out => println!(
                "process {} did not exit within {} ms and was terminated",
                report.pid, report.elapsed_ms
            ),
            None => println!(
                "process {} exited but its exit code was not observed",
                report.pid
            ),
        },
        LaunchState::ProcessStarted => match report.session_id.as_deref() {
            Some(session_id) => println!(
                "process {} started; session {session_id} owns it (pass --wait to see its exit code)",
                report.pid
            ),
            None => println!("process {} started", report.pid),
        },
    }
    if let Some(session_id) = report.session_id.as_deref() {
        println!("session: {session_id}");
    }
    if let Some(instance_id) = report.instance_id.as_deref() {
        println!("instance: {instance_id}");
    }
    if let Some(log) = report.log_path.as_deref() {
        println!("log: {}", log.display());
    }
}

fn install_panic_hook(terminal: JobTerminal, json: bool) {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if json && terminal.claim(TerminalOutcome::Panicked) {
            write_json(&failure_line(&format!("internal error: {info}")));
        }
        default_hook(info);
    }));
}

/// The CLI already resolved a concurrency request (flag or config file); the
/// service receives the same decision as a contract limit.
fn concurrency_limit(request: ConcurrencyRequest) -> ConcurrencyLimit {
    match request {
        ConcurrencyRequest::Guarded => ConcurrencyLimit::Guarded,
        ConcurrencyRequest::Auto => ConcurrencyLimit::Auto,
        ConcurrencyRequest::Fixed(level) => ConcurrencyLimit::Fixed { level },
    }
}

fn source_mode(mode: DownloadSourceMode) -> SourceMode {
    match mode {
        DownloadSourceMode::Auto => SourceMode::Auto,
        DownloadSourceMode::Official => SourceMode::Official,
        DownloadSourceMode::Bmclapi => SourceMode::Bmclapi,
    }
}

/// A rejected request keeps the historical exit code of an argument error;
/// everything else is an install failure. Cancellation never reaches here: it
/// is a terminal outcome of its own.
fn command_error_exit_code(error: &CommandError) -> i32 {
    match error.code {
        ErrorCode::InvalidArgument => EXIT_ARGS,
        _ => EXIT_INSTALL,
    }
}

fn install_failure(args: &Args, terminal: &JobTerminal, message: String) -> i32 {
    report_failure(args.json, message, EXIT_INSTALL, terminal)
}

fn report_failure(json: bool, message: String, exit_code: i32, terminal: &JobTerminal) -> i32 {
    if json && terminal.claim(TerminalOutcome::Failed) {
        write_json(&failure_line(&message));
    }
    eprintln!("error: {message}");
    exit_code
}

fn write_json(value: &serde_json::Value) {
    let text = serde_json::to_string(value).expect("json value is serializable");
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{text}");
    let _ = stdout.flush();
}

/// M5-2B-1: both catalog actions go through the shared AppService. The CLI
/// only chooses the request values and renders the source's answer; it never
/// reconstructs a catalog from local names.
async fn run_catalog(raw: &[String]) -> i32 {
    let terminal = JobTerminal::default();
    let args = match parse_catalog_args(raw) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("error: {error}");
            eprintln!("{}", catalog_usage());
            return error.exit_code();
        }
    };
    if args.help {
        println!("{}", catalog_usage());
        return EXIT_OK;
    }
    let mut app_config = AppConfig {
        user_agent: Some(version::user_agent()),
        data_dir: args.data_dir.clone(),
        ..AppConfig::default()
    };
    // Diagnostic host overrides: controlled tests and operators can point at
    // a local fixture without changing the persisted source settings.
    if let Some(url) = &args.manifest_url {
        app_config.manifest_url = url.clone();
    }
    if let Some(url) = &args.fabric_meta_url {
        app_config.fabric_meta_url = url.clone();
    }
    let service = match AppService::new(app_config) {
        Ok(service) => service,
        Err(error) => {
            return report_failure(args.json, error.message, EXIT_INSTALL, &terminal);
        }
    };
    let result: Result<i32, CommandError> = match args.action {
        CatalogAction::Games => {
            let request = GameCatalogRequest {
                channel: args.channel,
                limit: args.limit,
            };
            match service.game_catalog(request).await {
                Ok(snapshot) => {
                    print_catalog_games(&snapshot, args.json);
                    Ok(EXIT_OK)
                }
                Err(error) => Err(error),
            }
        }
        CatalogAction::Components => {
            let request = ComponentCatalogRequest {
                game_version: args.game_version.clone().unwrap_or_default(),
                component_ids: args.component_ids.clone(),
            };
            match service.component_catalog(request).await {
                Ok(snapshot) => {
                    print_catalog_components(&snapshot, args.json);
                    Ok(EXIT_OK)
                }
                Err(error) => Err(error),
            }
        }
    };
    match result {
        Ok(code) => code,
        Err(error) => {
            let code = command_error_exit_code(&error);
            report_failure(args.json, error.message, code, &terminal)
        }
    }
}

/// M2 first contact: real community search/files through the shared service.
/// The shell only chooses request values; it never parses source semantics.
async fn run_resources(raw: &[String]) -> i32 {
    let terminal = JobTerminal::default();
    let args = match parse_resources_args(raw) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("error: {error}");
            eprintln!("{}", resources_usage());
            return error.exit_code();
        }
    };
    if args.help {
        println!("{}", resources_usage());
        return EXIT_OK;
    }
    let mut app_config = AppConfig {
        user_agent: Some(version::user_agent()),
        data_dir: args.data_dir.clone(),
        ..AppConfig::default()
    };
    if let Some(url) = &args.modrinth_url {
        app_config.modrinth_api_url = url.clone();
    }
    let service = match AppService::new(app_config) {
        Ok(service) => service,
        Err(error) => return report_failure(args.json, error.message, EXIT_INSTALL, &terminal),
    };
    let page = PageRequest {
        offset: args.offset,
        limit: args.limit,
    };
    let result: Result<serde_json::Value, CommandError> = match args.action {
        ResourcesAction::Search => {
            let query = ResourceQuery {
                source: args.source,
                category: args.category,
                search: args.search.clone(),
                game_version: args.game_version.clone(),
                loader: args.loader.clone(),
                page,
            };
            service
                .search_resources(query)
                .await
                .map(|value| serde_json::to_value(&value).expect("query result serializes"))
        }
        ResourcesAction::Files => {
            let request = ResourceFilesRequest {
                source: args.source,
                project_id: args.project_id.clone().unwrap_or_default(),
                game_version: args.game_version.clone().unwrap_or_default(),
                loader: args.loader.clone(),
                page,
            };
            service
                .list_resource_files(request)
                .await
                .map(|value| serde_json::to_value(&value).expect("file result serializes"))
        }
        ResourcesAction::Install => {
            let request = ResourceInstallRequest {
                file_label: None,
                source: args.source,
                instance_id: args.instance.clone().unwrap_or_default(),
                project_id: args.project_id.clone().unwrap_or_default(),
                game_version: args.game_version.clone().unwrap_or_default(),
                loader: args.loader.clone(),
                file_id: args.file_id.clone().unwrap_or_default(),
                expected_sha1: args.sha1.clone(),
                target: args.install_target(),
            };
            service
                .install_resource(request)
                .await
                .map(|value| serde_json::to_value(&value).expect("install result serializes"))
        }
        ResourcesAction::Installed => service
            .list_installed_resources(args.instance.as_deref().unwrap_or_default())
            .map(|value| serde_json::to_value(&value).expect("installed result serializes")),
        ResourcesAction::Worlds => service
            .list_resource_worlds(args.instance.as_deref().unwrap_or_default())
            .map(|value| serde_json::to_value(&value).expect("world list serializes")),
        ResourcesAction::Remove => service
            .remove_resource(ResourceHandleRequest {
                instance_id: args.instance.clone().unwrap_or_default(),
                receipt_id: args.receipt.clone().unwrap_or_default(),
            })
            .map(|value| serde_json::to_value(&value).expect("installed result serializes")),
        ResourcesAction::Pack => {
            let request = ModpackInstallRequest {
                update_from: None,
                source: args.source,
                project_id: args.project_id.clone().unwrap_or_default(),
                file_id: args.file_id.clone().unwrap_or_default(),
                name: args.name.clone(),
                expected_sha1: args.sha1.clone(),
                java: None,
            };
            service
                .install_modpack(request)
                .await
                .map(|value| serde_json::to_value(&value).expect("import result serializes"))
        }
        ResourcesAction::CurseForgeKey => {
            let stdin = std::io::stdin();
            let mut key = String::new();
            if stdin.is_terminal() || stdin.read_line(&mut key).is_err() {
                Err(CommandError::invalid_argument(
                    "pipe the CurseForge API key into stdin; do not pass it as a command-line argument",
                ))
            } else {
                service
                    .configure_curseforge(&key)
                    .await
                    .map(|_| serde_json::json!({ "configured": true }))
            }
        }
        ResourcesAction::Enable | ResourcesAction::Disable => service
            .set_resource_enabled(ResourceSetEnabledRequest {
                instance_id: args.instance.clone().unwrap_or_default(),
                receipt_id: args.receipt.clone().unwrap_or_default(),
                enabled: matches!(args.action, ResourcesAction::Enable),
            })
            .map(|value| serde_json::to_value(&value).expect("receipt serializes")),
    };
    match result {
        Ok(value) => {
            if args.json {
                write_json(&value);
            } else {
                println!("{}", serde_json::to_string_pretty(&value).unwrap());
            }
            EXIT_OK
        }
        Err(error) => {
            let code = command_error_exit_code(&error);
            report_failure(args.json, error.message, code, &terminal)
        }
    }
}

/// M1: the CLI sends the same one-confirmation DTO that the GPUI shell uses.
/// It never builds instance creation, retry state or a second job tracker.
async fn run_create_install(raw: &[String]) -> i32 {
    let terminal = JobTerminal::default();
    let args = match parse_create_install_args(raw) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("error: {error}");
            eprintln!("{}", create_install_usage());
            return error.exit_code();
        }
    };
    if args.help {
        println!("{}", create_install_usage());
        return EXIT_OK;
    }
    let mut app_config = AppConfig {
        user_agent: Some(version::user_agent()),
        data_dir: args.data_dir.clone(),
        ..AppConfig::default()
    };
    if let Some(url) = &args.manifest_url {
        app_config.manifest_url = url.clone();
    }
    let service = match AppService::new(app_config) {
        Ok(service) => service,
        Err(error) => return report_failure(args.json, error.message, EXIT_INSTALL, &terminal),
    };
    let mut instance = CreateInstanceRequest::new(args.name.clone(), args.game_version.clone());
    instance.components = args.components.clone();
    let request = CreateAndInstallRequest {
        installer_java: args.installer_java,
        dedupe_key: args.dedupe_key.clone(),
        instance,
        source_mode: args.source_mode,
    };
    match service.create_and_install(request) {
        Ok(response) => {
            if let Some(token) = service.cancel_handle(&response.job_id) {
                install_ctrl_c_handler(&token);
            }
            let task = match service.wait_download(&response.job_id).await {
                Ok(task) => task,
                Err(error) => {
                    let code = command_error_exit_code(&error);
                    return report_failure(args.json, error.message, code, &terminal);
                }
            };
            if args.json {
                let mut output =
                    serde_json::to_value(&response).expect("create/install response serializes");
                output["state"] = serde_json::json!(task.state);
                output["error"] = serde_json::json!(task.error);
                write_json(&output);
            } else {
                println!(
                    "dedupe_key: {} instance: {} job: {} created_now: {} resumed: {}",
                    response.dedupe_key,
                    response.instance_id,
                    response.job_id,
                    response.created_now,
                    response.resumed
                );
                println!("state: {}", serde_json::to_value(task.state).unwrap());
                if let Some(error) = &task.error {
                    eprintln!("{}", error.message);
                }
                if let Some(data_dir) = &args.data_dir {
                    println!(
                        "view details with `tasks show --data-dir \"{}\" --id {}`",
                        data_dir.display(),
                        response.job_id
                    );
                }
            }
            match task.state {
                ylmcl_contract::DownloadTaskState::Succeeded => EXIT_OK,
                ylmcl_contract::DownloadTaskState::Cancelled => EXIT_CANCELLED,
                _ => EXIT_INSTALL,
            }
        }
        Err(error) => {
            let code = command_error_exit_code(&error);
            report_failure(args.json, error.message, code, &terminal)
        }
    }
}

/// Local version pools. The CLI only chooses request values and renders what
/// `AppService` returns; scanning, registration and settings persistence stay
/// in the app.
async fn run_versions(raw: &[String]) -> i32 {
    let terminal = JobTerminal::default();
    let args = match parse_versions_args(raw) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("error: {error}");
            eprintln!("{}", versions_usage());
            return error.exit_code();
        }
    };
    if args.help {
        println!("{}", versions_usage());
        return EXIT_OK;
    }
    let data_dir = std::path::absolute(&args.data_dir).unwrap_or_else(|_| args.data_dir.clone());
    let service = match AppService::new(AppConfig {
        data_dir: Some(data_dir),
        user_agent: Some(version::user_agent()),
        ..AppConfig::default()
    }) {
        Ok(service) => service,
        Err(error) => return report_failure(args.json, error.message, EXIT_INSTALL, &terminal),
    };
    let result: Result<i32, CommandError> = match args.action {
        VersionsAction::List => service.list_version_pools().map(|response| {
            print_version_pools(&response, args.json);
            EXIT_OK
        }),
        VersionsAction::Bootstrap => service.version_scan_bootstrap().map(|response| {
            print_version_bootstrap(&response, args.json);
            EXIT_OK
        }),
        VersionsAction::Add => service
            .add_version_root(AddVersionRootRequest {
                path: args.path.clone().unwrap_or_default(),
            })
            .map(|pool| {
                print_version_pool(&pool, args.json);
                EXIT_OK
            }),
        VersionsAction::DeletePreview => service
            .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
                instance_id: args.instance.clone().unwrap_or_default(),
            })
            .map(|preview| {
                print_delete_preview(&preview, args.json);
                EXIT_OK
            }),
        VersionsAction::Delete => service
            .delete_local_version_confirmed(DeleteLocalVersionRequest {
                instance_id: args.instance.clone().unwrap_or_default(),
                confirmed_path: args.confirm_path.clone().unwrap_or_default(),
                confirmation: args.confirmation.clone().unwrap_or_default(),
            })
            .map(|response| {
                print_delete_response(&response, args.json);
                EXIT_OK
            }),
        VersionsAction::Repair => {
            let instance_id = args.instance.clone().unwrap_or_default();
            let request = StartInstallRequest::for_instance(instance_id);
            return run_install_job(&service, request, args.json, terminal.clone()).await;
        }
        VersionsAction::Status => service
            .version_scan_status(args.scan_id.as_deref().unwrap_or_default())
            .map(|status| {
                print_version_scan(&status, args.json);
                EXIT_OK
            }),
        VersionsAction::Cancel => service
            .cancel_version_scan(&CancelVersionScanRequest {
                scan_id: args.scan_id.clone().unwrap_or_default(),
            })
            .map(|response| {
                if args.json {
                    write_json(&serde_json::to_value(&response).expect("cancel serializes"));
                } else {
                    println!("cancelled: {}", response.cancelled);
                }
                EXIT_OK
            }),
        VersionsAction::Export => service
            .export_version_zip(ExportVersionZipRequest {
                instance_id: args.instance.clone().unwrap_or_default(),
                target_path: args.target.clone().unwrap_or_default(),
                overwrite: args.overwrite,
            })
            .map(|response| {
                print_version_export(&response, args.json);
                EXIT_OK
            }),
        VersionsAction::SettingsGet => service
            .version_settings(&GetVersionSettingsRequest {
                instance_id: args.instance.clone().unwrap_or_default(),
            })
            .map(|response| {
                print_version_settings(&response, args.json);
                EXIT_OK
            }),
        VersionsAction::SettingsSet => {
            let instance_id = args.instance.clone().unwrap_or_default();
            let settings = if args.reset {
                args.settings.clone()
            } else {
                match service.version_settings(&GetVersionSettingsRequest {
                    instance_id: instance_id.clone(),
                }) {
                    Ok(current) => merge_version_settings(current.settings, args.settings.clone()),
                    Err(error) => {
                        let code = command_error_exit_code(&error);
                        return report_failure(args.json, error.message, code, &terminal);
                    }
                }
            };
            service
                .set_version_settings(SetVersionSettingsRequest {
                    instance_id,
                    settings,
                })
                .map(|response| {
                    print_version_settings(&response, args.json);
                    EXIT_OK
                })
        }
        VersionsAction::Scan => return run_version_scan(&service, &args).await,
    };
    match result {
        Ok(code) => code,
        Err(error) => {
            let code = command_error_exit_code(&error);
            report_failure(args.json, error.message, code, &terminal)
        }
    }
}

async fn run_version_scan(service: &AppService, args: &ylmcl_cli::VersionsArgs) -> i32 {
    let terminal = JobTerminal::default();
    let started = match service.start_version_scan(StartVersionScanRequest {
        include_fixed_volumes: args.include_fixed_volumes,
    }) {
        Ok(started) => started,
        Err(error) => {
            let code = command_error_exit_code(&error);
            return report_failure(args.json, error.message, code, &terminal);
        }
    };
    print_scan_start(&started, args.json);
    if !args.wait {
        return EXIT_OK;
    }
    let deadline = args
        .timeout_ms
        .map(|millis| tokio::time::Instant::now() + std::time::Duration::from_millis(millis));
    let mut last: Option<(u64, usize, &'static str)> = None;
    loop {
        let status = match service.version_scan_status(&started.scan_id) {
            Ok(status) => status,
            Err(error) => {
                let code = command_error_exit_code(&error);
                return report_failure(args.json, error.message, code, &terminal);
            }
        };
        if args.json {
            write_json(&serde_json::to_value(&status).expect("scan status serializes"));
        } else {
            let marker = (
                status.directories_visited,
                status.pools.len(),
                status.state.as_str(),
            );
            if last != Some(marker) {
                println!(
                    "scan {}: visited={} pools={} current={}",
                    status.state.as_str(),
                    status.directories_visited,
                    status.pools.len(),
                    status.current.as_deref().unwrap_or("-")
                );
                last = Some(marker);
            }
        }
        if status.state.is_terminal() {
            if !args.json {
                print_version_scan(&status, false);
            }
            return match status.state {
                ylmcl_contract::VersionScanState::Completed => EXIT_OK,
                ylmcl_contract::VersionScanState::Cancelled => EXIT_CANCELLED,
                _ => EXIT_INSTALL,
            };
        }
        if let Some(deadline) = deadline {
            if tokio::time::Instant::now() >= deadline {
                eprintln!(
                    "error: scan {} did not finish within {} ms; it keeps running (query with versions status --scan-id {})",
                    status.scan_id, args.timeout_ms.unwrap_or(0), status.scan_id
                );
                return EXIT_INSTALL;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

fn print_version_bootstrap(response: &VersionScanBootstrapResponse, json: bool) {
    if json {
        write_json(&serde_json::to_value(response).expect("bootstrap response serializes"));
        return;
    }
    println!("should_auto_scan: {}", response.should_auto_scan);
    if let Some(scan) = response.active_scan.as_ref() {
        println!(
            "scan {}: {} pools={}",
            scan.scan_id,
            scan.state.as_str(),
            scan.pools.len()
        );
    }
}

fn print_scan_start(started: &StartVersionScanResponse, json: bool) {
    if json {
        write_json(&serde_json::to_value(started).expect("scan start serializes"));
        return;
    }
    println!(
        "scan: {}{}",
        started.scan_id,
        if started.reused {
            " (attached to the running scan)"
        } else {
            ""
        }
    );
}

fn print_version_pools(response: &ListVersionPoolsResponse, json: bool) {
    if json {
        write_json(&serde_json::to_value(response).expect("version pools serialize"));
        return;
    }
    println!("pools: {}", response.pools.len());
    for pool in &response.pools {
        print_version_pool_body(pool);
    }
    if let Some(scan) = response.active_scan.as_ref() {
        print_version_scan(scan, false);
    }
    for issue in &response.issues {
        eprintln!("warning: {}: {}", issue.path.display(), issue.message);
    }
}

fn print_version_pool(pool: &VersionPoolSnapshot, json: bool) {
    if json {
        write_json(&serde_json::to_value(pool).expect("version pool serializes"));
        return;
    }
    print_version_pool_body(pool);
}

fn print_version_pool_body(pool: &VersionPoolSnapshot) {
    println!(
        "{} [{}] {} ({})",
        pool.pool.pool_id,
        pool.pool.kind.as_str(),
        pool.pool.root.display(),
        pool.pool.name
    );
    println!("  versions: {}", pool.pool.version_count);
    for entry in &pool.versions {
        print_version_entry(entry);
    }
}

fn print_version_entry(entry: &LocalVersionEntry) {
    println!(
        "  {} [{}] mc={} loader={} jar={} supported={}",
        entry.version_id,
        entry.category.as_str(),
        entry.minecraft_version.as_deref().unwrap_or("-"),
        entry.loader.as_deref().unwrap_or("-"),
        entry.client_jar_present,
        entry.supported
    );
    for issue in &entry.issues {
        println!("    issue {}: {}", issue.code.as_str(), issue.message);
    }
}

fn print_version_scan(status: &VersionScanStatus, json: bool) {
    if json {
        write_json(&serde_json::to_value(status).expect("scan status serializes"));
        return;
    }
    println!(
        "scan {}: {} scope={} visited={} pools={}",
        status.scan_id,
        status.state.as_str(),
        status.scope.as_str(),
        status.directories_visited,
        status.pools.len()
    );
    for pool in &status.pools {
        println!(
            "  {} [{}] {} versions={}",
            pool.pool.pool_id,
            pool.pool.kind.as_str(),
            pool.pool.root.display(),
            pool.pool.version_count
        );
    }
    for candidate in &status.candidates {
        println!("  candidate (not added): {}", candidate.display());
    }
    for issue in &status.issues {
        eprintln!("warning: {}: {}", issue.path.display(), issue.message);
    }
    if let Some(error) = status.error.as_deref() {
        eprintln!("error: {error}");
    }
}

fn print_version_settings(response: &VersionSettingsResponse, json: bool) {
    if json {
        write_json(&serde_json::to_value(response).expect("version settings serialize"));
        return;
    }
    println!("instance: {}", response.instance_id);
    println!("updated_unix_ms: {}", response.updated_unix_ms);
    println!(
        "settings: {}",
        serde_json::to_string_pretty(&response.settings)
            .unwrap_or_else(|_| "<unencodable>".to_string())
    );
}

fn print_delete_preview(preview: &LocalVersionDeletePreview, json: bool) {
    if json {
        write_json(&serde_json::to_value(preview).expect("delete preview serializes"));
        return;
    }
    println!("instance: {}", preview.instance_id);
    println!("version: {}", preview.version_id);
    println!("game_root: {}", preview.game_root.display());
    println!(
        "version_dir: {} (exists={})",
        preview.version_dir.display(),
        preview.version_dir_exists
    );
    let scope = if preview.version_dir_exists {
        "directory and registration"
    } else {
        "registration only"
    };
    println!("scope: {scope}");
    println!(
        "confirm with --confirm-path \"{}\" --confirm-token {}",
        preview.version_dir.display(),
        preview.confirmation
    );
}

fn print_delete_response(response: &DeleteLocalVersionResponse, json: bool) {
    if json {
        write_json(&serde_json::to_value(response).expect("delete response serializes"));
        return;
    }
    if response.directory_deleted {
        println!("directory deleted: {}", response.deleted_path.display());
    } else {
        println!(
            "registration removed; no directory was deleted: {}",
            response.deleted_path.display()
        );
    }
}

fn print_version_export(response: &ExportVersionZipResponse, json: bool) {
    if json {
        write_json(&serde_json::to_value(response).expect("export response serialize"));
        return;
    }
    println!("exported: {}", response.path.display());
    println!("entries: {} bytes: {}", response.entries, response.bytes);
    for skipped in &response.skipped {
        eprintln!("skipped: {skipped}");
    }
}

/// Local Mod rows. Row identity, metadata and file rules stay in `AppService`;
/// the CLI only renders them and sends the player's choice.
async fn run_mods(raw: &[String]) -> i32 {
    let terminal = JobTerminal::default();
    let args = match parse_mods_args(raw) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("error: {error}");
            eprintln!("{}", mods_usage());
            return error.exit_code();
        }
    };
    if args.help {
        println!("{}", mods_usage());
        return EXIT_OK;
    }
    let data_dir = std::path::absolute(&args.data_dir).unwrap_or_else(|_| args.data_dir.clone());
    let service = match AppService::new(AppConfig {
        data_dir: Some(data_dir),
        user_agent: Some(version::user_agent()),
        ..AppConfig::default()
    }) {
        Ok(service) => service,
        Err(error) => return report_failure(args.json, error.message, EXIT_INSTALL, &terminal),
    };
    let result: Result<serde_json::Value, CommandError> = match args.action {
        ModsAction::List => service
            .list_local_mods(ListLocalModsRequest {
                instance_id: args.instance.clone(),
            })
            .map(|response| {
                if args.json {
                    serde_json::to_value(&response).expect("mod list serializes")
                } else {
                    print_local_mods(&response);
                    serde_json::Value::Null
                }
            }),
        ModsAction::Enable | ModsAction::Disable => service
            .set_local_mod_enabled(SetLocalModEnabledRequest {
                instance_id: args.instance.clone(),
                row_id: args.row.clone().unwrap_or_default(),
                enabled: matches!(args.action, ModsAction::Enable),
            })
            .map(|row| {
                if args.json {
                    serde_json::to_value(&row).expect("mod row serializes")
                } else {
                    print_local_mod_row(&row);
                    serde_json::Value::Null
                }
            }),
        ModsAction::RemovePreview => service
            .local_mod_remove_preview(&args.instance, args.row.as_deref().unwrap_or_default())
            .map(|preview| {
                if args.json {
                    serde_json::to_value(&preview).expect("remove preview serializes")
                } else {
                    println!(
                        "remove file: {} ({} bytes)",
                        preview.disk_path.display(),
                        preview.size_bytes
                    );
                    println!("confirm with --confirm-token {}", preview.confirmation);
                    serde_json::Value::Null
                }
            }),
        ModsAction::Remove => service
            .remove_local_mod(RemoveLocalModRequest {
                instance_id: args.instance.clone(),
                row_id: args.row.clone().unwrap_or_default(),
                confirmation: args.confirmation.clone().unwrap_or_default(),
            })
            .map(|response| {
                if args.json {
                    serde_json::to_value(&response).expect("remove response serializes")
                } else {
                    println!("removed: {}", response.relative_path);
                    for warning in response.dependency_warnings {
                        println!("dependency unverified: {warning}");
                    }
                    serde_json::Value::Null
                }
            }),
        ModsAction::Install => service
            .install_local_mod(InstallLocalModRequest {
                instance_id: args.instance.clone(),
                path: args.path.clone().unwrap_or_default(),
                overwrite: args.overwrite,
            })
            .map(|row| {
                if args.json {
                    serde_json::to_value(&row).expect("mod row serializes")
                } else {
                    print_local_mod_row(&row);
                    serde_json::Value::Null
                }
            }),
        ModsAction::Updates => service
            .check_local_mod_updates(CheckModUpdatesRequest {
                instance_id: args.instance.clone(),
            })
            .await
            .map(|response| {
                if args.json {
                    serde_json::to_value(&response).expect("update response serializes")
                } else {
                    print_mod_updates(&response);
                    serde_json::Value::Null
                }
            }),
        ModsAction::ApplyUpdate => service
            .apply_local_mod_update(ModUpdateApplyRequest {
                confirmed_from: None,
                instance_id: args.instance.clone(),
                row_id: args.row.clone().unwrap_or_default(),
                source_id: args.source.clone().unwrap_or_default(),
                project_id: args.project.clone().unwrap_or_default(),
                version_id: args.version.clone().unwrap_or_default(),
                file_id: args.file.clone().unwrap_or_default(),
                expected_sha1: args.sha1.clone().unwrap_or_default(),
                file_name: args.file_name.clone().unwrap_or_default(),
            })
            .await
            .map(|response| {
                if args.json {
                    serde_json::to_value(&response).expect("apply response serializes")
                } else {
                    print_mod_update_apply(&response);
                    serde_json::Value::Null
                }
            }),
    };
    match result {
        Ok(value) => {
            if args.json && !value.is_null() {
                write_json(&value);
            }
            EXIT_OK
        }
        Err(error) => {
            let code = command_error_exit_code(&error);
            report_failure(args.json, error.message, code, &terminal)
        }
    }
}

fn print_local_mods(response: &ListLocalModsResponse) {
    println!(
        "instance: {} mods_dir: {} rows: {}",
        response.instance_id,
        response.mods_dir.display(),
        response.rows.len()
    );
    for row in &response.rows {
        print_local_mod_row(row);
    }
    for issue in &response.issues {
        eprintln!("warning: {}: {}", issue.path.display(), issue.message);
    }
}

fn print_local_mod_row(row: &LocalModRow) {
    println!(
        "{} [{}] {} version={} managed={} size={}",
        row.row_id,
        if row.enabled { "enabled" } else { "disabled" },
        row.metadata.name,
        row.metadata.version.as_deref().unwrap_or("-"),
        row.managed,
        row.size_bytes
    );
    for issue in &row.issues {
        println!("  issue {}: {}", issue.code.as_str(), issue.message);
    }
    for warning in &row.dependency_warnings {
        println!("  dependency unverified: {warning}");
    }
}

fn print_mod_update_apply(response: &ModUpdateApplyResponse) {
    println!(
        "updated {} previous_sha1={} new_sha1={}",
        response.row.file_name,
        response.previous_sha1.as_deref().unwrap_or("-"),
        response.row.sha1.as_deref().unwrap_or("-")
    );
    print_local_mod_row(&response.row);
}

fn print_mod_updates(response: &CheckModUpdatesResponse) {
    println!(
        "instance: {} checked: {} unverified: {}",
        response.instance_id,
        response.rows.len(),
        response.unverified_rows
    );
    for row in &response.rows {
        println!(
            "{} [{}] project={} file={}",
            row.row_id,
            row.state.as_str(),
            row.project_id.as_deref().unwrap_or("-"),
            row.current_file_id.as_deref().unwrap_or("-")
        );
        if let Some(candidate) = row.candidate.as_ref() {
            println!(
                "  available: {} ({}) file={}",
                candidate.version_number, candidate.file_name, candidate.file_id
            );
        }
        if let Some(message) = row.message.as_deref() {
            println!("  note: {message}");
        }
    }
}

fn print_catalog_games(snapshot: &GameCatalogSnapshot, json: bool) {
    if json {
        write_json(&serde_json::to_value(snapshot).expect("game catalog serializes"));
        return;
    }
    println!(
        "source: {} as_of: {} latest_release: {} latest_snapshot: {}",
        snapshot.source_id,
        snapshot.as_of.as_deref().unwrap_or("-"),
        snapshot.latest_release.as_deref().unwrap_or("-"),
        snapshot.latest_snapshot.as_deref().unwrap_or("-")
    );
    println!("versions: {}", snapshot.versions.len());
    // The service already projected channel/limit. The shell never applies a
    // second filter or reimplements the source's ordering.
    for version in &snapshot.versions {
        println!(
            "  {} [{}] {}",
            version.id,
            version.channel.as_str(),
            version.released
        );
    }
    if let Some(reason) = &snapshot.empty_reason {
        println!("empty_reason: {reason}");
    }
}

fn print_catalog_components(snapshot: &CatalogSnapshot, json: bool) {
    if json {
        write_json(&serde_json::to_value(snapshot).expect("component catalog serializes"));
        return;
    }
    println!(
        "game_version: {} source: {} as_of: {}",
        snapshot.game_version,
        snapshot.source_id,
        snapshot.as_of.as_deref().unwrap_or("-")
    );
    println!("components: {}", snapshot.components.len());
    for component in &snapshot.components {
        println!(
            "  {} [{}] {} versions={} source={} note={}",
            component.id,
            component.group,
            component.availability.as_str(),
            component.versions.len(),
            component.source_id,
            component.note.as_deref().unwrap_or("-")
        );
    }
    for failure in &snapshot.failures {
        eprintln!(
            "warning: {} ({}): {}",
            failure.reason.as_str(),
            failure.code.as_str(),
            failure.message
        );
    }
    if let Some(reason) = &snapshot.empty_reason {
        println!("empty_reason: {reason}");
    }
}

struct EventWriter {
    json: bool,
    game_dir: PathBuf,
    assets_dir: PathBuf,
    total: usize,
    terminal: JobTerminal,
}

impl EventWriter {
    fn new(json: bool, game_dir: PathBuf, assets_dir: PathBuf, terminal: JobTerminal) -> Self {
        Self {
            json,
            game_dir,
            assets_dir,
            total: 0,
            terminal,
        }
    }

    fn handle(&mut self, event: &InstallEvent) {
        if self.json {
            // The terminal event must reserve the single line here, not merely
            // observe it: a worker panic after a failed event must not append a
            // second terminal line.
            if classify(event) == TerminalKind::Terminal
                && !self.terminal.claim(TerminalOutcome::Failed)
            {
                return;
            }
            let value = event_to_json(event, &self.assets_dir);
            write_json(&value);
            return;
        }
        match event {
            InstallEvent::Planned { files, .. } => self.total = *files,
            InstallEvent::StateChanged(state) => {
                if let Some(name) = human_state(*state) {
                    println!("{name}");
                }
            }
            InstallEvent::FileStarted {
                id,
                role,
                target,
                total,
                ..
            } => {
                let path = display_target(target, &self.game_dir);
                let size = total.map(format_size).unwrap_or_else(|| "-".to_string());
                let role = role_name(*role);
                println!("[{:>4}/{:>4}] {} {} ({})", id, self.total, path, size, role);
            }
            InstallEvent::FileFailed { target, message } => {
                println!(
                    "failed {}: {}",
                    display_target(target, &self.game_dir),
                    message
                );
            }
            InstallEvent::CachePreparation {
                available,
                total,
                failed,
                ..
            } => {
                eprintln!("cache preparation: {available}/{total} available, {failed} deferred");
            }
            InstallEvent::Concurrency(decision) => {
                let throughput = decision.throughput_bps as f64 / (1024.0 * 1024.0);
                let retries = decision.retry_rate_ppm as f64 / 10_000.0;
                println!(
                    "concurrency {} -> {} ({}, {:.1} MiB/s, retries {:.1}%): {}",
                    decision.from,
                    decision.to,
                    decision.action.name(),
                    throughput,
                    retries,
                    decision.reason
                );
            }
            _ => {}
        }
    }

    /// A batch of intermediate progress was coalesced away before it reached
    /// this reader. Coarse progress in the final snapshot is still exact.
    fn handle_dropped(&mut self, dropped: u64) {
        if self.json {
            write_json(&serde_json::json!({
                "event": "progress_dropped",
                "dropped": dropped,
            }));
        } else {
            eprintln!(
                "note: {dropped} progress events were coalesced away; the final counts stay exact"
            );
        }
    }

    /// This reader fell behind the job's stream. Report it instead of dropping
    /// it silently: a shell that missed events must be able to tell.
    fn handle_lagged(&mut self, missed: u64) {
        if self.json {
            write_json(&serde_json::json!({
                "event": "progress_lagged",
                "missed": missed,
            }));
        } else {
            eprintln!("note: the event stream fell behind; {missed} events were not rendered");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circuit_breaker_failure_maps_to_a_structured_install_error() {
        let error = CommandError::new(ErrorCode::InstallFailed, "10 consecutive files failed");
        assert_eq!(command_error_exit_code(&error), EXIT_INSTALL);
    }

    #[test]
    fn a_rejected_request_keeps_the_argument_exit_code() {
        let error = CommandError::invalid_argument("version 9.9.9 is not in the manifest");
        assert_eq!(command_error_exit_code(&error), EXIT_ARGS);
    }

    #[test]
    fn cli_concurrency_requests_become_the_same_contract_limits() {
        assert_eq!(
            concurrency_limit(ConcurrencyRequest::Fixed(96)),
            ConcurrencyLimit::Fixed { level: 96 }
        );
        assert_eq!(
            concurrency_limit(ConcurrencyRequest::Guarded),
            ConcurrencyLimit::Guarded
        );
        assert_eq!(
            concurrency_limit(ConcurrencyRequest::Auto),
            ConcurrencyLimit::Auto
        );
    }

    #[test]
    fn cli_source_modes_become_the_same_contract_modes() {
        assert_eq!(source_mode(DownloadSourceMode::Auto), SourceMode::Auto);
        assert_eq!(
            source_mode(DownloadSourceMode::Official),
            SourceMode::Official
        );
        assert_eq!(
            source_mode(DownloadSourceMode::Bmclapi),
            SourceMode::Bmclapi
        );
    }

    fn launch_report(state: LaunchState, exit_code: Option<i32>, timed_out: bool) -> LaunchReport {
        LaunchReport {
            version: "1.20.1".to_string(),
            game_dir: PathBuf::from("C:/game"),
            java: PathBuf::from("C:/java/bin/java.exe"),
            java_major: 17,
            java_source: "explicit --java".to_string(),
            main_class: "net.minecraft.client.main.Main".to_string(),
            classpath_entries: 1,
            pid: 42,
            state,
            exit_code,
            timed_out,
            elapsed_ms: 1,
            candidates: Vec::new(),
            session_id: None,
            instance_id: None,
            log_path: None,
        }
    }

    #[test]
    fn a_waiting_launch_returns_the_child_exit_code() {
        assert_eq!(
            launch_exit_code(&launch_report(LaunchState::Exited, Some(0), false)),
            EXIT_OK
        );
        assert_eq!(
            launch_exit_code(&launch_report(LaunchState::Exited, Some(7), false)),
            7
        );
    }

    #[test]
    fn a_launch_without_an_observed_exit_is_a_failure() {
        assert_eq!(
            launch_exit_code(&launch_report(LaunchState::Exited, None, true)),
            EXIT_INSTALL
        );
        assert_eq!(
            launch_exit_code(&launch_report(LaunchState::ProcessStarted, None, false)),
            EXIT_OK
        );
    }
}
