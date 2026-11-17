use std::fmt;
use std::path::{Path, PathBuf};

pub mod catalog;
pub mod config;
pub mod create_install;
pub mod instance;
pub mod mods;
pub mod resources;
pub mod update;
pub mod version;
pub mod versions;

pub use catalog::{catalog_usage, parse_catalog_args, CatalogAction, CatalogArgs};
pub use config::{ConcurrencyRequest, DEFAULT_LEVEL};
pub use create_install::{create_install_usage, parse_create_install_args, CreateInstallArgs};
pub use mods::{mods_usage, parse_mods_args, ModsAction, ModsArgs};
pub use resources::{parse_resources_args, resources_usage, ResourcesAction, ResourcesArgs};
use std::time::Duration;
pub use update::{FetchFailure, UpdateError, UpdateManifest, UpdateOutcome, Version};
pub use version::{PRODUCT, VERSION};
pub use versions::{
    merge_version_settings, parse_versions_args, versions_usage, VersionsAction, VersionsArgs,
};
/// The source mode and the install state come through the contract, so the
/// CLI never depends on the downloader or the orchestrator to render a line.
pub use ylmcl_app::install_events::InstallState;
pub use ylmcl_contract::SourceMode as DownloadSourceMode;

pub use ylmcl_app::install_events::{
    cancelled_line, classify, concurrency_decision_to_json, concurrency_report_to_json, done_line,
    event_to_json, failure_line, outcome_to_json, role_name, state_name, JobTerminal, TerminalGate,
    TerminalKind, TerminalOutcome,
};

pub const EXIT_OK: i32 = 0;
pub const EXIT_ARGS: i32 = 2;
pub const EXIT_INSTALL: i32 = 3;
pub const EXIT_CANCELLED: i32 = 130;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Install,
    Launch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub command: Command,
    pub version: String,
    pub game_dir: PathBuf,
    pub json: bool,
    pub assets_base: Option<String>,
    pub cache: Option<PathBuf>,
    pub lock_timeout: Duration,
    /// None means no flag was given; the config file (or the built-in fixed
    /// default of 128) decides. Some(Auto) is an explicit guardrail request.
    pub concurrency: Option<ConcurrencyRequest>,
    /// Explicit config file. None means the default beside the executable.
    pub config: Option<PathBuf>,
    /// None means no flag; the config file or the built-in auto decides.
    pub download_source: Option<DownloadSourceMode>,
    /// Print per-attempt download source lines to stderr. Off by default;
    /// this replaces the old YLMCL_TRACE_SOURCES environment variable.
    pub verbose: bool,
    /// Launch only: an explicit java.exe; None means discovery.
    pub java: Option<PathBuf>,
    /// Install only: an explicit Java for an external Forge/NeoForge installer.
    pub installer_java: Option<PathBuf>,
    /// Install only: an explicitly trusted installer SHA-1 when the source
    /// host serves no sidecar. The bytes are still verified.
    pub installer_sha1: Option<String>,
    /// Launch only: the player name passed to the game.
    pub player_name: Option<String>,
    /// Launch only: the heap size passed to the game.
    pub memory_mb: Option<i32>,
    /// Launch only: the stored Microsoft account to launch as. None keeps the
    /// legacy offline identity (or the stored selection, resolved by the
    /// service).
    pub account: Option<String>,
    /// Launch only: wait for the process to exit instead of returning at once.
    pub wait: bool,
    /// Launch only: how long --wait may block before the child is killed.
    pub timeout_ms: Option<u64>,
    pub help: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    Args(String),
    Install(String),
}

impl CliError {
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Args(_) => EXIT_ARGS,
            Self::Install(_) => EXIT_INSTALL,
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Args(message) => write!(f, "{message}"),
            Self::Install(message) => write!(f, "{message}"),
        }
    }
}

pub fn usage() -> &'static str {
    "ylmcl-cli install --version <VERSION> --game-dir <DIR> [--json] [--assets-base <URL>] [--cache <DIR>] [--lock-timeout <SECS>] [--concurrency <N|auto|low|balanced|fast|max>] [--config <FILE>] [--download-source <auto|official|bmclapi>] [--installer-java <EXE>] [--installer-sha1 <HEX>] [--verbose]\n       ylmcl-cli launch --version <VERSION> --game-dir <DIR> [--json] [--java <EXE>] [--player-name <NAME>] [--memory-mb <MB>] [--account <ID>] [--wait] [--timeout <MS>] [--config <FILE>] [--verbose]\n       ylmcl-cli tasks save-url --url <URL> --directory <DIR> --data-dir <DIR> [--sha1 <DIGEST>] [--json]\n       ylmcl-cli java list|scan|add|forget|catalog|install|remove --data-dir <DIR> [--json]\n       ylmcl-cli --version"
}

pub(crate) fn take_value(args: &[String], index: usize, flag: &str) -> Result<String, CliError> {
    let Some(value) = args.get(index + 1) else {
        return Err(CliError::Args(format!("{flag} requires a value")));
    };
    if value.is_empty() {
        return Err(CliError::Args(format!("{flag} requires a value")));
    }
    Ok(value.clone())
}

pub fn parse_args(args: &[String]) -> Result<Args, CliError> {
    let mut version: Option<String> = None;
    let mut game_dir: Option<PathBuf> = None;
    let mut json_output = false;
    let mut assets_base = None;
    let mut cache = None;
    let mut lock_timeout = Duration::from_secs(30);
    let mut concurrency = None;
    let mut config = None;
    let mut download_source = None;
    let mut verbose = false;
    let mut help = false;
    let mut command: Option<Command> = None;
    let mut java = None;
    let mut installer_java = None;
    let mut installer_sha1 = None;
    let mut player_name = None;
    let mut memory_mb = None;
    let mut wait = false;
    let mut timeout_ms = None;
    let mut account = None;

    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "install" | "launch" => {
                if command.is_some() {
                    return Err(CliError::Args(
                        "expected exactly one command: install or launch".to_string(),
                    ));
                }
                command = Some(if arg == "install" {
                    Command::Install
                } else {
                    Command::Launch
                });
                index += 1;
            }
            "--help" | "-h" => {
                help = true;
                index += 1;
            }
            "--json" => {
                json_output = true;
                index += 1;
            }
            "--version" => {
                version = Some(take_value(args, index, "--version")?);
                index += 2;
            }
            "--game-dir" => {
                game_dir = Some(PathBuf::from(take_value(args, index, "--game-dir")?));
                index += 2;
            }
            "--assets-base" => {
                assets_base = Some(take_value(args, index, "--assets-base")?);
                index += 2;
            }
            "--cache" => {
                cache = Some(PathBuf::from(take_value(args, index, "--cache")?));
                index += 2;
            }
            "--lock-timeout" => {
                let raw = take_value(args, index, "--lock-timeout")?;
                let seconds = raw.parse::<u64>().map_err(|_| {
                    CliError::Args(format!("--lock-timeout expects whole seconds, got {raw}"))
                })?;
                lock_timeout = Duration::from_secs(seconds);
                index += 2;
            }
            "--concurrency" => {
                concurrency = Some(config::parse_request(&take_value(
                    args,
                    index,
                    "--concurrency",
                )?)?);
                index += 2;
            }
            "--config" => {
                config = Some(PathBuf::from(take_value(args, index, "--config")?));
                index += 2;
            }
            "--download-source" => {
                let raw = take_value(args, index, "--download-source")?;
                download_source = Some(raw.parse::<DownloadSourceMode>().map_err(CliError::Args)?);
                index += 2;
            }
            "--verbose" => {
                verbose = true;
                index += 1;
            }
            "--java" => {
                java = Some(PathBuf::from(take_value(args, index, "--java")?));
                index += 2;
            }
            "--installer-java" => {
                installer_java = Some(PathBuf::from(take_value(args, index, "--installer-java")?));
                index += 2;
            }
            "--installer-sha1" => {
                installer_sha1 = Some(take_value(args, index, "--installer-sha1")?);
                index += 2;
            }
            "--player-name" => {
                player_name = Some(take_value(args, index, "--player-name")?);
                index += 2;
            }
            "--memory-mb" => {
                let raw = take_value(args, index, "--memory-mb")?;
                let value = raw.parse::<i32>().map_err(|_| {
                    CliError::Args(format!("--memory-mb expects whole megabytes, got {raw}"))
                })?;
                if value < 256 {
                    return Err(CliError::Args(format!(
                        "--memory-mb must be at least 256, got {value}"
                    )));
                }
                memory_mb = Some(value);
                index += 2;
            }
            "--account" => {
                account = Some(take_value(args, index, "--account")?);
                index += 2;
            }
            "--wait" => {
                wait = true;
                index += 1;
            }
            "--timeout" => {
                let raw = take_value(args, index, "--timeout")?;
                timeout_ms = Some(raw.parse::<u64>().map_err(|_| {
                    CliError::Args(format!("--timeout expects whole milliseconds, got {raw}"))
                })?);
                index += 2;
            }
            other => return Err(CliError::Args(format!("unknown argument: {other}"))),
        }
    }

    if help {
        return Ok(Args {
            command: command.unwrap_or(Command::Install),
            version: version.unwrap_or_default(),
            game_dir: game_dir.unwrap_or_default(),
            json: json_output,
            assets_base,
            cache,
            lock_timeout,
            concurrency,
            config,
            download_source,
            verbose,
            java,
            installer_java,
            installer_sha1,
            player_name,
            memory_mb,
            account,
            wait,
            timeout_ms,
            help,
        });
    }
    let Some(command) = command else {
        return Err(CliError::Args(
            "expected a command: install or launch".to_string(),
        ));
    };
    let version = version.ok_or_else(|| CliError::Args("--version is required".to_string()))?;
    let game_dir = game_dir.ok_or_else(|| CliError::Args("--game-dir is required".to_string()))?;
    if command == Command::Launch {
        // These flags configure an install; silently ignoring them on a launch
        // would make the command line lie about what it did.
        if let Some((flag, _)) = [
            ("--assets-base", assets_base.is_some()),
            ("--cache", cache.is_some()),
            ("--concurrency", concurrency.is_some()),
            ("--download-source", download_source.is_some()),
            ("--installer-java", installer_java.is_some()),
            ("--installer-sha1", installer_sha1.is_some()),
        ]
        .into_iter()
        .find(|(_, present)| *present)
        {
            return Err(CliError::Args(format!(
                "{flag} configures an install and is not supported by launch"
            )));
        }
    } else if java.is_some()
        || player_name.is_some()
        || memory_mb.is_some()
        || account.is_some()
        || wait
        || timeout_ms.is_some()
    {
        return Err(CliError::Args(
            "--java, --player-name, --memory-mb, --wait and --timeout are launch-only".to_string(),
        ));
    }
    if timeout_ms.is_some() && !wait {
        return Err(CliError::Args(
            "--timeout only applies together with --wait".to_string(),
        ));
    }
    Ok(Args {
        command,
        version,
        game_dir,
        json: json_output,
        assets_base,
        cache,
        lock_timeout,
        concurrency,
        config,
        download_source,
        verbose,
        java,
        installer_java,
        installer_sha1,
        player_name,
        memory_mb,
        account,
        wait,
        timeout_ms,
        help,
    })
}

pub fn prepare_game_dir(path: &Path) -> Result<PathBuf, CliError> {
    std::fs::create_dir_all(path).map_err(|error| {
        CliError::Install(format!(
            "cannot create game directory {}: {error}",
            path.display()
        ))
    })?;
    Ok(std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

pub fn human_state(state: InstallState) -> Option<&'static str> {
    match state {
        InstallState::Recovering => Some("Recovering"),
        InstallState::Staging => Some("Staging"),
        InstallState::HydratingAssets => Some("Applying assets"),
        InstallState::ExtractingNatives => Some("Applying natives"),
        InstallState::StagingMarker => Some("Applying marker"),
        InstallState::Committing => Some("Committing"),
        InstallState::Succeeded => Some("Committed"),
        InstallState::Failed => Some("Failed"),
        _ => None,
    }
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub fn display_target(target: &Path, game_dir: &Path) -> String {
    target
        .strip_prefix(game_dir)
        .map(path_string)
        .unwrap_or_else(|_| path_string(target))
        .replace('\\', "/")
}

pub fn human_target(target: &Path, game_dir: &Path) -> String {
    display_target(target, game_dir)
}

pub fn format_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= MIB {
        format!("{:.1} MiB", value / MIB)
    } else if value >= KIB {
        format!("{:.1} KiB", value / KIB)
    } else {
        format!("{bytes} B")
    }
}
