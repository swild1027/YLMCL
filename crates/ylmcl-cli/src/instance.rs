//! `ylmcl-cli instance ...` and `ylmcl-cli sessions ...` argument shapes.
//!
//! Business behaviour stays in `ylmcl-app`; this module only parses flags and
//! states which values an action needs. An instance action always names the
//! data directory explicitly so the CLI cannot silently operate on a different
//! instance store than the one the user inspected.

use std::path::PathBuf;

use ylmcl_contract::{InstanceComponent, InstanceSourceKind};

use crate::config::ConcurrencyRequest;
use crate::{CliError, DownloadSourceMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceAction {
    Create,
    List,
    Show,
    Rename,
    Select,
    Import,
    Install,
    Launch,
    Loader,
    Sessions,
    Attempts,
    Checklist,
    RepairPreview,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceArgs {
    pub action: InstanceAction,
    pub data_dir: PathBuf,
    pub id: Option<String>,
    /// Import only: the local modpack archive path.
    pub file: Option<PathBuf>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub source: Option<InstanceSourceKind>,
    pub loader: Option<InstanceComponent>,
    /// Loader action only: return the instance to vanilla.
    pub clear_loader: bool,
    pub keep_repair_materials: bool,
    pub java: Option<PathBuf>,
    /// Launch only: the explicit stored account ID; None keeps the offline default.
    pub account: Option<String>,
    /// Install only: an explicit Java for an external Forge/NeoForge installer.
    pub installer_java: Option<PathBuf>,
    /// Install only: an explicitly trusted installer SHA-1.
    pub installer_sha1: Option<String>,
    pub player_name: Option<String>,
    pub memory_mb: Option<i32>,
    pub wait: bool,
    pub timeout_ms: Option<u64>,
    pub session: Option<String>,
    pub json: bool,
    pub config: Option<PathBuf>,
    pub cache: Option<PathBuf>,
    pub lock_timeout: std::time::Duration,
    pub concurrency: Option<ConcurrencyRequest>,
    pub download_source: Option<DownloadSourceMode>,
    pub verbose: bool,
    pub help: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionsArgs {
    pub game_dir: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub instance: Option<String>,
    pub session: Option<String>,
    pub json: bool,
    pub help: bool,
}

pub fn instance_usage() -> &'static str {
    "ylmcl-cli instance create --data-dir <DIR> --name <NAME> --version <VERSION> [--loader <KIND:VERSION>] [--source <official|local|third_party>] [--java <EXE>] [--player-name <NAME>] [--memory-mb <MB>] [--json]\n       ylmcl-cli instance list --data-dir <DIR> [--json]\n       ylmcl-cli instance show --data-dir <DIR> --id <ID> [--json]\n       ylmcl-cli instance rename --data-dir <DIR> --id <ID> --name <NAME> [--json]\n       ylmcl-cli instance select --data-dir <DIR> --id <ID> [--json]\n       ylmcl-cli instance import --data-dir <DIR> --file <PACK.mrpack|PACK.zip|MANIFEST.json> [--name <NAME>] [--java <EXE>] [--keep-repair-materials] [--json]\n       ylmcl-cli instance loader --data-dir <DIR> --id <ID> --loader <KIND:VERSION> | --clear-loader [--json]\n       ylmcl-cli instance install --data-dir <DIR> --id <ID> [--json] [--cache <DIR>] [--concurrency <N|auto|low|balanced|fast|max>] [--download-source <auto|official|bmclapi>] [--installer-java <EXE>] [--installer-sha1 <HEX>]\n       ylmcl-cli instance launch --data-dir <DIR> --id <ID> [--json] [--account <ID>] [--wait] [--timeout <MS>]\n       ylmcl-cli instance attempts|checklist|repair-preview --data-dir <DIR> --id <ID> [--json]\n       ylmcl-cli instance sessions --data-dir <DIR> --id <ID> [--session <ID>] [--json]\n       ylmcl-cli sessions --game-dir <DIR> [--session <ID>] [--json]\n       ylmcl-cli sessions --data-dir <DIR> --instance <ID> [--session <ID>] [--json]"
}

fn take_value(args: &[String], index: usize, flag: &str) -> Result<String, CliError> {
    let Some(value) = args.get(index + 1) else {
        return Err(CliError::Args(format!("{flag} requires a value")));
    };
    if value.is_empty() {
        return Err(CliError::Args(format!("{flag} requires a value")));
    }
    Ok(value.clone())
}

pub fn parse_instance_args(args: &[String]) -> Result<InstanceArgs, CliError> {
    let mut action = None;
    let mut data_dir = None;
    let mut id = None;
    let mut file = None;
    let mut name = None;
    let mut version = None;
    let mut source = None;
    let mut loader = None;
    let mut clear_loader = false;
    let mut keep_repair_materials = false;
    let mut java = None;
    let mut account = None;
    let mut installer_java = None;
    let mut installer_sha1 = None;
    let mut player_name = None;
    let mut memory_mb = None;
    let mut wait = false;
    let mut timeout_ms = None;
    let mut session = None;
    let mut json = false;
    let mut config = None;
    let mut cache = None;
    let mut lock_timeout = std::time::Duration::from_secs(30);
    let mut concurrency = None;
    let mut download_source = None;
    let mut verbose = false;
    let mut help = false;

    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "create" | "list" | "show" | "rename" | "select" | "import" | "install" | "launch"
            | "loader" | "sessions" | "attempts" | "checklist" | "repair-preview" => {
                if action.is_some() {
                    return Err(CliError::Args(
                        "expected exactly one instance action".to_string(),
                    ));
                }
                action = Some(match arg {
                    "create" => InstanceAction::Create,
                    "list" => InstanceAction::List,
                    "show" => InstanceAction::Show,
                    "rename" => InstanceAction::Rename,
                    "select" => InstanceAction::Select,
                    "import" => InstanceAction::Import,
                    "install" => InstanceAction::Install,
                    "launch" => InstanceAction::Launch,
                    "loader" => InstanceAction::Loader,
                    "attempts" => InstanceAction::Attempts,
                    "checklist" => InstanceAction::Checklist,
                    "repair-preview" => InstanceAction::RepairPreview,
                    _ => InstanceAction::Sessions,
                });
                index += 1;
            }
            "--help" | "-h" => {
                help = true;
                index += 1;
            }
            "--json" => {
                json = true;
                index += 1;
            }
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_value(args, index, "--data-dir")?));
                index += 2;
            }
            "--id" => {
                id = Some(take_value(args, index, "--id")?);
                index += 2;
            }
            "--file" => {
                file = Some(PathBuf::from(take_value(args, index, "--file")?));
                index += 2;
            }
            "--name" => {
                name = Some(take_value(args, index, "--name")?);
                index += 2;
            }
            "--version" => {
                version = Some(take_value(args, index, "--version")?);
                index += 2;
            }
            "--source" => {
                let raw = take_value(args, index, "--source")?;
                source = Some(raw.parse::<InstanceSourceKind>().map_err(CliError::Args)?);
                index += 2;
            }
            "--loader" => {
                let raw = take_value(args, index, "--loader")?;
                let (kind, version) = raw.split_once(':').ok_or_else(|| {
                    CliError::Args(format!("--loader expects <kind>:<version>, got {raw}"))
                })?;
                let kind = kind.trim();
                let version = version.trim();
                if kind.is_empty() || version.is_empty() {
                    return Err(CliError::Args(format!(
                        "--loader expects <kind>:<version>, got {raw}"
                    )));
                }
                loader = Some(InstanceComponent {
                    id: kind.to_string(),
                    version: version.to_string(),
                    source: None,
                });
                index += 2;
            }
            "--java" => {
                java = Some(PathBuf::from(take_value(args, index, "--java")?));
                index += 2;
            }
            "--account" => {
                account = Some(take_value(args, index, "--account")?);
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
            "--keep-repair-materials" => {
                keep_repair_materials = true;
                index += 1;
            }
            "--clear-loader" => {
                clear_loader = true;
                index += 1;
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
            "--session" => {
                session = Some(take_value(args, index, "--session")?);
                index += 2;
            }
            "--config" => {
                config = Some(PathBuf::from(take_value(args, index, "--config")?));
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
                lock_timeout = std::time::Duration::from_secs(seconds);
                index += 2;
            }
            "--concurrency" => {
                concurrency = Some(crate::config::parse_request(&take_value(
                    args,
                    index,
                    "--concurrency",
                )?)?);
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
            other => return Err(CliError::Args(format!("unknown argument: {other}"))),
        }
    }

    if help {
        return Ok(InstanceArgs {
            action: action.unwrap_or(InstanceAction::List),
            data_dir: data_dir.unwrap_or_default(),
            id,
            file,
            name,
            version,
            source,
            loader,
            clear_loader,
            keep_repair_materials,
            java,
            account,
            installer_java,
            installer_sha1,
            player_name,
            memory_mb,
            wait,
            timeout_ms,
            session,
            json,
            config,
            cache,
            lock_timeout,
            concurrency,
            download_source,
            verbose,
            help,
        });
    }
    let Some(action) = action else {
        return Err(CliError::Args(
            "expected an instance action: create, list, show, rename, select, install, launch, or sessions"
                .to_string(),
        ));
    };
    let data_dir = data_dir.ok_or_else(|| {
        CliError::Args("--data-dir is required for instance commands".to_string())
    })?;

    let needs_id = matches!(
        action,
        InstanceAction::Show
            | InstanceAction::Rename
            | InstanceAction::Select
            | InstanceAction::Install
            | InstanceAction::Launch
            | InstanceAction::Loader
            | InstanceAction::Sessions
            | InstanceAction::Attempts
            | InstanceAction::Checklist
            | InstanceAction::RepairPreview
    );
    if needs_id && id.as_deref().map(str::trim).unwrap_or_default().is_empty() {
        return Err(CliError::Args(
            "--id is required for this instance action".to_string(),
        ));
    }
    if action == InstanceAction::Create {
        if name
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
        {
            return Err(CliError::Args("--name is required for create".to_string()));
        }
        if version
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
        {
            return Err(CliError::Args(
                "--version is required for create".to_string(),
            ));
        }
    }
    if action == InstanceAction::Rename
        && name
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
    {
        return Err(CliError::Args("--name is required for rename".to_string()));
    }

    let configure_new_instance = matches!(action, InstanceAction::Create | InstanceAction::Import);
    if !configure_new_instance && java.is_some() {
        return Err(CliError::Args(
            "--java configures create or import".to_string(),
        ));
    }
    if action != InstanceAction::Create && (player_name.is_some() || memory_mb.is_some()) {
        return Err(CliError::Args(
            "--player-name and --memory-mb configure instance create".to_string(),
        ));
    }
    if action != InstanceAction::Create && (source.is_some() || loader.is_some()) {
        return Err(CliError::Args(
            "--source and --loader configure create and are not supported by this action"
                .to_string(),
        ));
    }
    if action == InstanceAction::Import && file.is_none() {
        return Err(CliError::Args(
            "import needs --file <PACK.mrpack|PACK.zip|MANIFEST.json>".to_string(),
        ));
    }
    if action != InstanceAction::Import && file.is_some() {
        return Err(CliError::Args(
            "--file is only supported by the import action".to_string(),
        ));
    }
    if action == InstanceAction::Loader && loader.is_some() && clear_loader {
        return Err(CliError::Args(
            "--loader and --clear-loader cannot be combined".to_string(),
        ));
    }
    if action == InstanceAction::Loader && loader.is_none() && !clear_loader {
        return Err(CliError::Args(
            "loader needs --loader <kind:version> or --clear-loader".to_string(),
        ));
    }
    if keep_repair_materials && action != InstanceAction::Import {
        return Err(CliError::Args(
            "--keep-repair-materials applies to instance import".into(),
        ));
    }
    if action != InstanceAction::Loader && clear_loader {
        return Err(CliError::Args(
            "--clear-loader is only supported by the loader action".to_string(),
        ));
    }
    if action != InstanceAction::Launch && (wait || timeout_ms.is_some() || account.is_some()) {
        return Err(CliError::Args(
            "--wait, --timeout and --account are launch-only".to_string(),
        ));
    }
    if action == InstanceAction::Launch && timeout_ms.is_some() && !wait {
        return Err(CliError::Args(
            "--timeout only applies together with --wait".to_string(),
        ));
    }
    if action != InstanceAction::Install
        && (cache.is_some()
            || concurrency.is_some()
            || download_source.is_some()
            || installer_java.is_some()
            || installer_sha1.is_some())
    {
        return Err(CliError::Args(
            "--cache, --concurrency, --download-source, --installer-java and --installer-sha1 configure install and are not supported by this action"
                .to_string(),
        ));
    }
    if action == InstanceAction::Sessions
        && (wait
            || timeout_ms.is_some()
            || cache.is_some()
            || concurrency.is_some()
            || download_source.is_some())
    {
        return Err(CliError::Args(
            "this instance action does not accept install or launch flags".to_string(),
        ));
    }
    if action != InstanceAction::Sessions && session.is_some() {
        return Err(CliError::Args(
            "--session is only supported by the sessions action".to_string(),
        ));
    }
    if action != InstanceAction::Create && version.is_some() {
        return Err(CliError::Args(
            "--version is only supported by create; the instance document decides the installed version"
                .to_string(),
        ));
    }

    Ok(InstanceArgs {
        action,
        data_dir,
        id,
        file,
        name,
        version,
        source,
        loader,
        clear_loader,
        keep_repair_materials,
        java,
        account,
        installer_java,
        installer_sha1,
        player_name,
        memory_mb,
        wait,
        timeout_ms,
        session,
        json,
        config,
        cache,
        lock_timeout,
        concurrency,
        download_source,
        verbose,
        help,
    })
}

pub fn parse_sessions_args(args: &[String]) -> Result<SessionsArgs, CliError> {
    let mut game_dir = None;
    let mut data_dir = None;
    let mut instance = None;
    let mut session = None;
    let mut json = false;
    let mut help = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--help" | "-h" => {
                help = true;
                index += 1;
            }
            "--json" => {
                json = true;
                index += 1;
            }
            "--game-dir" => {
                game_dir = Some(PathBuf::from(take_value(args, index, "--game-dir")?));
                index += 2;
            }
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_value(args, index, "--data-dir")?));
                index += 2;
            }
            "--instance" => {
                instance = Some(take_value(args, index, "--instance")?);
                index += 2;
            }
            "--session" => {
                session = Some(take_value(args, index, "--session")?);
                index += 2;
            }
            other => return Err(CliError::Args(format!("unknown argument: {other}"))),
        }
    }
    if help {
        return Ok(SessionsArgs {
            game_dir,
            data_dir,
            instance,
            session,
            json,
            help,
        });
    }
    let instance_target = data_dir.is_some() || instance.is_some();
    if game_dir.is_some() == instance_target {
        return Err(CliError::Args(
            "sessions needs exactly one target: --game-dir, or --data-dir with --instance"
                .to_string(),
        ));
    }
    if instance_target && (data_dir.is_none() || instance.is_none()) {
        return Err(CliError::Args(
            "--data-dir and --instance must be supplied together".to_string(),
        ));
    }
    Ok(SessionsArgs {
        game_dir,
        data_dir,
        instance,
        session,
        json,
        help,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn create_requires_a_data_dir_name_and_version() {
        let error = parse_instance_args(&argv(&["create", "--name", "a", "--version", "1.20.1"]))
            .unwrap_err();
        assert!(error.to_string().contains("--data-dir"), "{error}");
        let error = parse_instance_args(&argv(&[
            "create",
            "--data-dir",
            "C:/data",
            "--version",
            "1.20.1",
        ]))
        .unwrap_err();
        assert!(error.to_string().contains("--name"), "{error}");
        let error = parse_instance_args(&argv(&["create", "--data-dir", "C:/data", "--name", "a"]))
            .unwrap_err();
        assert!(error.to_string().contains("--version"), "{error}");
    }

    #[test]
    fn an_instance_launch_does_not_accept_create_or_install_flags() {
        let error = parse_instance_args(&argv(&[
            "launch",
            "--data-dir",
            "C:/data",
            "--id",
            "i-1",
            "--java",
            "C:/jdk/bin/java.exe",
        ]))
        .unwrap_err();
        assert!(error.to_string().contains("create"), "{error}");
        let error = parse_instance_args(&argv(&[
            "launch",
            "--data-dir",
            "C:/data",
            "--id",
            "i-1",
            "--cache",
            "C:/cache",
        ]))
        .unwrap_err();
        assert!(error.to_string().contains("install"), "{error}");
    }

    #[test]
    fn the_install_and_launch_shapes_parse() {
        let install = parse_instance_args(&argv(&[
            "install",
            "--data-dir",
            "C:/data",
            "--id",
            "i-1",
            "--json",
        ]))
        .unwrap();
        assert_eq!(install.action, InstanceAction::Install);
        assert_eq!(install.data_dir, PathBuf::from("C:/data"));
        assert_eq!(install.id.as_deref(), Some("i-1"));
        assert!(install.json);

        let launch = parse_instance_args(&argv(&[
            "launch",
            "--data-dir",
            "C:/data",
            "--id",
            "i-1",
            "--account",
            "msa-explicit",
            "--wait",
            "--timeout",
            "5000",
        ]))
        .unwrap();
        assert_eq!(launch.action, InstanceAction::Launch);
        assert_eq!(launch.account.as_deref(), Some("msa-explicit"));
        assert!(launch.wait);
        assert_eq!(launch.timeout_ms, Some(5000));

        let error = parse_instance_args(&argv(&[
            "list",
            "--data-dir",
            "C:/data",
            "--account",
            "msa-explicit",
        ]))
        .unwrap_err();
        assert!(error.to_string().contains("launch-only"), "{error}");
    }

    #[test]
    fn a_create_loader_flag_is_one_kind_and_one_exact_version() {
        let args = parse_instance_args(&argv(&[
            "create",
            "--data-dir",
            "C:/data",
            "--name",
            "fabric",
            "--version",
            "1.20.1",
            "--loader",
            "fabric:0.20.1",
        ]))
        .unwrap();
        let loader = args.loader.expect("the loader component is parsed");
        assert_eq!(loader.id, "fabric");
        assert_eq!(loader.version, "0.20.1");
        assert!(loader.source.is_none());

        for raw in ["fabric", "fabric:", ":0.20.1", " : "] {
            let error = parse_instance_args(&argv(&[
                "create",
                "--data-dir",
                "C:/data",
                "--name",
                "fabric",
                "--version",
                "1.20.1",
                "--loader",
                raw,
            ]))
            .unwrap_err();
            assert!(error.to_string().contains("--loader"), "{raw}: {error}");
        }
        let error = parse_instance_args(&argv(&[
            "install",
            "--data-dir",
            "C:/data",
            "--id",
            "i-1",
            "--loader",
            "fabric:0.20.1",
        ]))
        .unwrap_err();
        assert!(error.to_string().contains("create"), "{error}");
    }

    #[test]
    fn an_instance_timeout_without_wait_is_rejected() {
        let error = parse_instance_args(&argv(&[
            "launch",
            "--data-dir",
            "C:/data",
            "--id",
            "i-1",
            "--timeout",
            "5000",
        ]))
        .unwrap_err();
        assert!(error.to_string().contains("--wait"), "{error}");
    }

    #[test]
    fn sessions_needs_exactly_one_target() {
        assert!(parse_sessions_args(&argv(&[])).is_err());
        assert!(parse_sessions_args(&argv(&["--game-dir", "C:/game"])).is_ok());
        assert!(
            parse_sessions_args(&argv(&["--data-dir", "C:/data", "--instance", "i-1"])).is_ok()
        );
        assert!(parse_sessions_args(&argv(&[
            "--game-dir",
            "C:/game",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1"
        ]))
        .is_err());
    }
}
