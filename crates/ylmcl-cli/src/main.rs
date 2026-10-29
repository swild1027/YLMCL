use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use ylmcl_cli::{
    cancelled_line, classify, config, display_target, done_line, event_to_json, failure_line,
    format_size, human_state, parse_args, role_name, usage, version, Args, ConcurrencyRequest,
    JobTerminal, TerminalKind, TerminalOutcome, EXIT_CANCELLED, EXIT_INSTALL, EXIT_OK,
};
use ylmcl_core::{
    apply_asset_index, resolve_install_plan, resolve_instance_document, ChecksumPolicy,
    InstallRequest, InstanceOverrides, LaunchProfile, LoaderSelection, PlanPaths, RuleEnvironment,
    VersionGraph,
};
use ylmcl_download::{CancelToken, DownloadManager};
use ylmcl_orchestrator::{
    AdaptiveConfig, HttpSidecarResolver, InstallEvent, InstallOptions, InstallOrchestrator,
    OrchestratorConfig, OrchestratorError,
};

const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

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

    let client = match reqwest::Client::builder()
        .use_rustls_tls()
        .user_agent(version::user_agent())
        .timeout(Duration::from_secs(60))
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            return install_failure(
                &args,
                &terminal,
                format!("cannot build http client: {error}"),
            )
        }
    };

    let manifest = match fetch_json(&client, MANIFEST_URL).await {
        Ok(value) => value,
        Err(message) => return install_failure(&args, &terminal, message),
    };
    let version_url = match ylmcl_cli::resolve_version_url(&manifest, &args.version) {
        Ok(url) => url,
        Err(error) => {
            return report_failure(&args, error.to_string(), error.exit_code(), &terminal);
        }
    };
    let version_json = match fetch_json(&client, &version_url).await {
        Ok(value) => value,
        Err(message) => return install_failure(&args, &terminal, message),
    };

    let mut graph = VersionGraph::new();
    if let Err(error) = graph.insert(args.version.clone(), version_json) {
        return install_failure(
            &args,
            &terminal,
            format!("invalid version {}: {error}", args.version),
        );
    }
    let request = InstallRequest {
        root_id: args.version.clone(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(game_dir.clone(), game_dir.clone()),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: LaunchProfile::default(),
    };

    let mut plan = match resolve_install_plan(&graph, &request) {
        Ok(plan) => plan,
        Err(error) => {
            return install_failure(&args, &terminal, format!("cannot plan install: {error}"))
        }
    };
    if let Some(index) = plan.asset_index.clone() {
        let Some(source) = index.file.sources.first() else {
            return install_failure(
                &args,
                &terminal,
                format!("asset index {} has no download url", index.id),
            );
        };
        let index_json = match fetch_json(&client, &source.url).await {
            Ok(value) => value,
            Err(message) => return install_failure(&args, &terminal, message),
        };
        if let Err(error) = apply_asset_index(&mut plan, &index_json) {
            return install_failure(
                &args,
                &terminal,
                format!("cannot read asset index: {error}"),
            );
        }
    }
    let instance = match resolve_instance_document(&graph, &request) {
        Ok(instance) => instance,
        Err(error) => {
            return install_failure(&args, &terminal, format!("cannot build instance: {error}"))
        }
    };

    let assets_dir = plan.layout.assets_dir.clone();
    let mut config = OrchestratorConfig {
        verify_existing: true,
        keep_resumable_parts: true,
        lock_timeout: args.lock_timeout,
        download_cache: args.cache.clone(),
        asset_base_url: args.assets_base.clone(),
        ..OrchestratorConfig::default()
    };
    config.download.source_mode = resolved_source.mode;
    config.download.verbose = args.verbose;
    // A fixed number decides both limiters. The default is a guardrail whose
    // ceiling equals its start (only down); explicit `auto` is the experimental
    // profile that may climb to 256.
    match resolved.request {
        ConcurrencyRequest::Fixed(level) => {
            config.max_concurrency = level;
            config.download.concurrency = level;
        }
        ConcurrencyRequest::Guarded | ConcurrencyRequest::Auto => {
            let adaptive = adaptive_profile(&resolved.request).expect("a guarded profile");
            config.download.concurrency = adaptive.max;
            config.max_concurrency = adaptive.max;
            config.adaptive = Some(adaptive);
        }
    }
    let download = match DownloadManager::new(config.download.clone()) {
        Ok(download) => download,
        Err(error) => {
            return install_failure(
                &args,
                &terminal,
                format!("cannot start downloader: {error}"),
            )
        }
    };
    let sidecars = match HttpSidecarResolver::new(Duration::from_secs(30)) {
        Ok(resolver) => Arc::new(resolver),
        Err(error) => {
            return install_failure(
                &args,
                &terminal,
                format!("cannot start sidecar resolver: {error}"),
            )
        }
    };
    let orchestrator = InstallOrchestrator::new(download, sidecars, config);

    let cancel = CancelToken::default();
    install_ctrl_c_handler(&cancel);

    let (progress, mut events) = tokio::sync::mpsc::unbounded_channel();
    let writer_game_dir = game_dir.clone();
    let writer_assets_dir = assets_dir.clone();
    let writer_json = args.json;
    let writer_terminal = terminal.clone();
    let writer = tokio::spawn(async move {
        let mut writer = EventWriter::new(
            writer_json,
            writer_game_dir,
            writer_assets_dir,
            writer_terminal,
        );
        while let Some(event) = events.recv().await {
            writer.handle(&event);
        }
    });

    let options = InstallOptions {
        cancel,
        progress: Some(progress),
        cooldown_wait_limit: None,
        retry_skip: Default::default(),
    };
    let result = orchestrator
        .install_with_retry(ylmcl_orchestrator::InstallInput { plan, instance }, options)
        .await;
    let _ = writer.await;

    match result {
        Ok(outcome) => {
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
        Err(error) if is_cancelled(&error) => {
            if args.json && terminal.claim(TerminalOutcome::Cancelled) {
                write_json(&cancelled_line());
            }
            eprintln!("error: cancelled");
            EXIT_CANCELLED
        }
        Err(error) => report_failure(
            &args,
            error.to_string(),
            install_error_exit_code(&error),
            &terminal,
        ),
    }
}

#[cfg(windows)]
mod console_ctrl {
    use std::sync::Mutex;

    use ylmcl_download::CancelToken;

    static TOKEN: Mutex<Option<CancelToken>> = Mutex::new(None);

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

    pub fn install(token: &CancelToken) {
        if let Ok(mut guard) = TOKEN.lock() {
            *guard = Some(token.clone());
        }
        unsafe {
            SetConsoleCtrlHandler(Some(handler), 1);
        }
    }
}

#[cfg(windows)]
fn install_ctrl_c_handler(token: &CancelToken) {
    console_ctrl::install(token);
}

#[cfg(not(windows))]
fn install_ctrl_c_handler(_token: &CancelToken) {}

/// Replace the default panic output with one bounded terminal NDJSON line.
/// The shared gate still wins only once, so a panic after `failed` or `done`
/// cannot add a second terminal line.
fn install_panic_hook(terminal: JobTerminal, json: bool) {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if json && terminal.claim(TerminalOutcome::Panicked) {
            write_json(&failure_line(&format!("internal error: {info}")));
        }
        default_hook(info);
    }));
}

/// The adaptive profile for a request. A fixed level deliberately has none:
/// without a controller there is nothing that could lower or raise it.
fn adaptive_profile(request: &ConcurrencyRequest) -> Option<AdaptiveConfig> {
    match request {
        ConcurrencyRequest::Fixed(_) => None,
        ConcurrencyRequest::Guarded => Some(AdaptiveConfig::guarded()),
        ConcurrencyRequest::Auto => Some(AdaptiveConfig::default()),
    }
}

fn is_cancelled(error: &OrchestratorError) -> bool {
    matches!(error, OrchestratorError::Cancelled)
}

fn install_error_exit_code(error: &OrchestratorError) -> i32 {
    if is_cancelled(error) {
        EXIT_CANCELLED
    } else {
        EXIT_INSTALL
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

fn write_json(value: &Value) {
    let text = serde_json::to_string(value).expect("json value is serializable");
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{text}");
    let _ = stdout.flush();
}

async fn fetch_json(client: &reqwest::Client, url: &str) -> Result<Value, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("GET {url} failed: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("GET {url} returned http {status}"));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| format!("GET {url} failed while reading the body: {error}"))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("GET {url} returned invalid json: {error}"))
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circuit_breaker_failure_is_an_install_failure_not_a_cancellation() {
        let error = OrchestratorError::FilesFailed {
            failures: Vec::new(),
            circuit_breaker: Some("10 consecutive files failed".to_string()),
        };
        assert!(!is_cancelled(&error));
        assert_eq!(install_error_exit_code(&error), EXIT_INSTALL);
    }

    #[test]
    fn a_fixed_level_never_enters_an_adaptive_profile() {
        assert!(adaptive_profile(&ConcurrencyRequest::Fixed(96)).is_none());
        let guarded = adaptive_profile(&ConcurrencyRequest::Guarded).expect("guarded profile");
        assert_eq!((guarded.initial, guarded.max), (128, 128));
        let experimental = adaptive_profile(&ConcurrencyRequest::Auto).expect("auto profile");
        assert_eq!((experimental.initial, experimental.max), (128, 256));
    }

    #[test]
    fn cancellation_keeps_its_own_exit_code() {
        let error = OrchestratorError::Cancelled;
        assert!(is_cancelled(&error));
        assert_eq!(install_error_exit_code(&error), EXIT_CANCELLED);
    }
}
