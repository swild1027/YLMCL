use std::io::Write;
use std::path::PathBuf;

use ylmcl_app::{AppConfig, AppService, JobEvent, JobOutcome};
use ylmcl_cli::{
    cancelled_line, classify, config, display_target, done_line, event_to_json, failure_line,
    format_size, human_state, parse_args, role_name, usage, version, Args, Command,
    ConcurrencyRequest, DownloadSourceMode, JobTerminal, TerminalKind, TerminalOutcome, EXIT_ARGS,
    EXIT_CANCELLED, EXIT_INSTALL, EXIT_OK,
};
use ylmcl_contract::{
    launch_report_to_json, CommandError, ConcurrencyLimit, ErrorCode, InstallEvent, LaunchReport,
    LaunchRequest, LaunchState, SourceMode, StartInstallRequest,
};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args).await;
    std::process::exit(code);
}

async fn run(raw: &[String]) -> i32 {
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
        Err(error) => return report_failure(&args, error.to_string(), EXIT_INSTALL, &terminal),
    };
    if args.command == Command::Launch {
        return run_launch(&args, &service, &terminal).await;
    }

    // Subscribe before starting: a job may finish before we get to `wait`.
    let mut events = service.subscribe();
    let request = StartInstallRequest {
        version: args.version.clone(),
        game_dir: game_dir.clone(),
        cache: None,
        concurrency: Some(concurrency_limit(resolved.request)),
        source_mode: Some(source_mode(resolved_source.mode)),
    };
    let started = match service.start_install(request) {
        Ok(started) => started,
        Err(error) => {
            return report_failure(
                &args,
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
    let writer_game_dir = game_dir.clone();
    let writer_assets_dir = game_dir.join("assets");
    let writer_json = args.json;
    let writer_terminal = terminal.clone();
    let writer = tokio::spawn(async move {
        let mut writer = EventWriter::new(
            writer_json,
            writer_game_dir,
            writer_assets_dir,
            writer_terminal,
        );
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
                &args,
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
        JobOutcome::Succeeded(outcome) => {
            if args.json {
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
            if args.json && terminal.claim(TerminalOutcome::Cancelled) {
                write_json(&cancelled_line());
            }
            eprintln!("error: cancelled");
            EXIT_CANCELLED
        }
        JobOutcome::Failed(error) => report_failure(
            &args,
            error.to_string(),
            command_error_exit_code(&error),
            &terminal,
        ),
    }
}

#[cfg(windows)]
mod console_ctrl {
    use std::sync::Mutex;

    use ylmcl_app::CancelHandle;

    static TOKEN: Mutex<Option<CancelHandle>> = Mutex::new(None);

    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
    }

    unsafe extern "system" fn handler(_ctrl_type: u32) -> i32 {
        if let Ok(guard) = TOKEN.lock() {
            if let Some(token) = guard.as_ref() {
                token.cancel();
            }
        }
        1
    }

    pub fn install(token: &CancelHandle) {
        if let Ok(mut guard) = TOKEN.lock() {
            *guard = Some(token.clone());
        }
        unsafe {
            SetConsoleCtrlHandler(Some(handler), 1);
        }
    }
}

#[cfg(windows)]
fn install_ctrl_c_handler(token: &ylmcl_app::CancelHandle) {
    console_ctrl::install(token);
}

#[cfg(not(windows))]
fn install_ctrl_c_handler(_token: &ylmcl_app::CancelHandle) {}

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
    request.wait = args.wait;
    request.timeout_ms = args.timeout_ms;
    match service.launch(request).await {
        Ok(report) => {
            if args.json {
                write_json(&launch_report_to_json(&report));
            } else {
                print_launch(&report);
            }
            EXIT_OK
        }
        Err(error) => {
            let code = command_error_exit_code(&error);
            report_failure(args, error.message, code, terminal)
        }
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
            None => println!(
                "process {} did not exit within {} ms and was terminated",
                report.pid, report.elapsed_ms
            ),
        },
        LaunchState::ProcessStarted => println!(
            "process {} started (not tracked any further; pass --wait to see its exit code)",
            report.pid
        ),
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
    report_failure(args, message, EXIT_INSTALL, terminal)
}

fn report_failure(args: &Args, message: String, exit_code: i32, terminal: &JobTerminal) -> i32 {
    if args.json && terminal.claim(TerminalOutcome::Failed) {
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
    use ylmcl_orchestrator::OrchestratorError;

    #[test]
    fn a_circuit_breaker_failure_maps_to_a_structured_install_error() {
        let error = OrchestratorError::FilesFailed {
            failures: Vec::new(),
            circuit_breaker: Some("10 consecutive files failed".to_string()),
        };
        let mapped = CommandError::from(error);
        assert_eq!(mapped.code, ErrorCode::InstallFailed);
        assert_eq!(command_error_exit_code(&mapped), EXIT_INSTALL);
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
}
