//! `ylmcl-cli versions ...` argument shapes.
//!
//! Business behaviour stays in `ylmcl-app`: this module only parses flags and
//! names the values an action needs. Every action names the data directory
//! explicitly so the CLI cannot operate on a different store than the one the
//! user inspected.

use std::path::PathBuf;

use ylmcl_contract::{
    GcSetting, IsolationPolicy, JavaSelection, MemorySetting, VersionLogin,
    VersionSettingsOverrides, MEMORY_MIN_MB,
};

use crate::CliError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionsAction {
    List,
    Bootstrap,
    Scan,
    Status,
    Cancel,
    Add,
    DeletePreview,
    Delete,
    Repair,
    SettingsGet,
    SettingsSet,
    Export,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionsArgs {
    pub action: VersionsAction,
    pub data_dir: PathBuf,
    /// `add` only: the chosen game root.
    pub path: Option<PathBuf>,
    /// `status`/`cancel` only: the scan task id.
    pub scan_id: Option<String>,
    /// Settings actions only: the stable version identity.
    pub instance: Option<String>,
    /// `scan` only: after the known-root pass, enumerate fixed volumes.
    pub include_fixed_volumes: bool,
    /// `scan` only: poll until the task reaches a terminal state.
    pub wait: bool,
    pub timeout_ms: Option<u64>,
    /// `settings set` only: absent fields mean "inherit".
    pub settings: VersionSettingsOverrides,
    /// `export` only: the chosen archive path.
    pub target: Option<PathBuf>,
    /// `export` only: replace an existing archive explicitly.
    pub overwrite: bool,
    /// `delete` only: the exact path shown by `delete-preview`.
    pub confirm_path: Option<PathBuf>,
    pub confirmation: Option<String>,
    /// `settings set` only: drop the previous overrides instead of merging flags
    /// into the saved document.
    pub reset: bool,
    pub json: bool,
    pub help: bool,
}

pub fn versions_usage() -> &'static str {
    "ylmcl-cli versions list --data-dir <DIR> [--json]\n       ylmcl-cli versions bootstrap --data-dir <DIR> [--json]\n       ylmcl-cli versions scan --data-dir <DIR> [--fixed-volumes] [--wait] [--timeout <MS>] [--json]\n       ylmcl-cli versions status --data-dir <DIR> --scan-id <ID> [--json]\n       ylmcl-cli versions cancel --data-dir <DIR> --scan-id <ID> [--json]\n       ylmcl-cli versions add --data-dir <DIR> --path <GAME_ROOT> [--json]\n       ylmcl-cli versions repair --data-dir <DIR> --instance <ID> [--json]\n       ylmcl-cli versions delete-preview --data-dir <DIR> --instance <ID> [--json]\n       ylmcl-cli versions delete --data-dir <DIR> --instance <ID> --confirm-path <VERSION_DIR> --confirm-token <TOKEN> [--json]\n       ylmcl-cli versions export --data-dir <DIR> --instance <ID> --target <FILE.zip> [--overwrite] [--json]\n       ylmcl-cli versions settings get --data-dir <DIR> --instance <ID> [--json]\n       ylmcl-cli versions settings set --data-dir <DIR> --instance <ID> [--json] [--isolation <true|false>] [--display-name <TEXT>] [--description <TEXT>] [--favorite <true|false>] [--window-title <TEXT>] [--custom-info <TEXT>] [--java <EXE>] [--memory <follow_global|auto|MB>] [--gc <follow_global|standard_g1|generational_zgc|unspecified>] [--jvm-arg <ARG>] [--game-arg <ARG>] [--pre-launch <COMMAND>] [--auto-join <SERVER>] [--login <inherit|offline|online>] [--login-account <ID>] [--disable-mod-updates <true|false>] [--java-warning <true|false>] [--file-check <true|false>] [--reset]"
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

fn parse_bool(raw: &str, flag: &str) -> Result<bool, CliError> {
    match raw {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(CliError::Args(format!(
            "{flag} expects true or false, got {other}"
        ))),
    }
}

fn parse_memory(raw: &str) -> Result<MemorySetting, CliError> {
    match raw {
        "follow_global" => Ok(MemorySetting::FollowGlobal),
        "auto" => Ok(MemorySetting::Auto),
        other => {
            let megabytes = other.parse::<i32>().map_err(|_| {
                CliError::Args(format!(
                    "--memory expects follow_global, auto or whole megabytes, got {other}"
                ))
            })?;
            if megabytes < MEMORY_MIN_MB {
                return Err(CliError::Args(format!(
                    "--memory must be at least {MEMORY_MIN_MB} MiB, got {megabytes}"
                )));
            }
            Ok(MemorySetting::Fixed { megabytes })
        }
    }
}

fn parse_gc(raw: &str) -> Result<GcSetting, CliError> {
    match raw {
        "follow_global" => Ok(GcSetting::FollowGlobal),
        "generational_zgc" => Ok(GcSetting::GenerationalZgc),
        "standard_g1" => Ok(GcSetting::StandardG1),
        "unspecified" => Ok(GcSetting::Unspecified),
        other => Err(CliError::Args(format!(
            "--gc expects follow_global, standard_g1, generational_zgc or unspecified, got {other}"
        ))),
    }
}

pub fn parse_versions_args(args: &[String]) -> Result<VersionsArgs, CliError> {
    let mut words: Vec<String> = Vec::new();
    let mut data_dir = None;
    let mut path = None;
    let mut scan_id = None;
    let mut instance = None;
    let mut include_fixed_volumes = false;
    let mut wait = false;
    let mut timeout_ms = None;
    let mut json = false;
    let mut help = false;
    let mut settings = VersionSettingsOverrides::default();
    let mut target = None;
    let mut overwrite = false;
    let mut confirm_path = None;
    let mut confirmation = None;
    let mut jvm_arguments: Vec<String> = Vec::new();
    let mut game_arguments: Vec<String> = Vec::new();
    let mut login_mode: Option<String> = None;
    let mut login_account: Option<String> = None;
    let mut reset = false;

    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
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
            "--path" => {
                path = Some(PathBuf::from(take_value(args, index, "--path")?));
                index += 2;
            }
            "--scan-id" => {
                scan_id = Some(take_value(args, index, "--scan-id")?);
                index += 2;
            }
            "--target" => {
                target = Some(PathBuf::from(take_value(args, index, "--target")?));
                index += 2;
            }
            "--confirm-token" => {
                confirmation = Some(take_value(args, index, "--confirm-token")?);
                index += 2;
            }
            "--confirm-path" => {
                confirm_path = Some(PathBuf::from(take_value(args, index, "--confirm-path")?));
                index += 2;
            }
            "--overwrite" => {
                overwrite = true;
                index += 1;
            }
            "--reset" => {
                reset = true;
                index += 1;
            }
            "--instance" => {
                instance = Some(take_value(args, index, "--instance")?);
                index += 2;
            }
            "--fixed-volumes" => {
                include_fixed_volumes = true;
                index += 1;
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
            "--isolation" => {
                settings.isolation_policy = Some(
                    if parse_bool(&take_value(args, index, "--isolation")?, "--isolation")? {
                        IsolationPolicy::All
                    } else {
                        IsolationPolicy::Off
                    },
                );
                index += 2;
            }
            "--display-name" => {
                settings.display_name = Some(take_value(args, index, "--display-name")?);
                index += 2;
            }
            "--description" => {
                settings.description = Some(take_value(args, index, "--description")?);
                index += 2;
            }
            "--favorite" => {
                settings.favorite = Some(parse_bool(
                    &take_value(args, index, "--favorite")?,
                    "--favorite",
                )?);
                index += 2;
            }
            "--window-title" => {
                settings.window_title = Some(take_value(args, index, "--window-title")?);
                index += 2;
            }
            "--custom-info" => {
                settings.custom_info = Some(take_value(args, index, "--custom-info")?);
                index += 2;
            }
            "--java" => {
                settings.java = JavaSelection::Path {
                    path: PathBuf::from(take_value(args, index, "--java")?),
                };
                index += 2;
            }
            "--memory" => {
                settings.memory = Some(parse_memory(&take_value(args, index, "--memory")?)?);
                index += 2;
            }
            "--gc" => {
                settings.gc = Some(parse_gc(&take_value(args, index, "--gc")?)?);
                index += 2;
            }
            "--jvm-arg" => {
                jvm_arguments.push(take_value(args, index, "--jvm-arg")?);
                index += 2;
            }
            "--game-arg" => {
                game_arguments.push(take_value(args, index, "--game-arg")?);
                index += 2;
            }
            "--pre-launch" => {
                settings.pre_launch_command = Some(take_value(args, index, "--pre-launch")?);
                index += 2;
            }
            "--auto-join" => {
                settings.auto_join_server = Some(take_value(args, index, "--auto-join")?);
                index += 2;
            }
            "--login" => {
                login_mode = Some(take_value(args, index, "--login")?);
                index += 2;
            }
            "--login-account" => {
                login_account = Some(take_value(args, index, "--login-account")?);
                index += 2;
            }
            "--disable-mod-updates" => {
                settings.disable_mod_updates = Some(parse_bool(
                    &take_value(args, index, "--disable-mod-updates")?,
                    "--disable-mod-updates",
                )?);
                index += 2;
            }
            "--java-warning" => {
                settings.java_compat_warning = Some(parse_bool(
                    &take_value(args, index, "--java-warning")?,
                    "--java-warning",
                )?);
                index += 2;
            }
            "--file-check" => {
                settings.pre_launch_file_check = Some(parse_bool(
                    &take_value(args, index, "--file-check")?,
                    "--file-check",
                )?);
                index += 2;
            }
            other if other.starts_with('-') => {
                return Err(CliError::Args(format!("unknown argument: {other}")))
            }
            other => {
                words.push(other.to_string());
                index += 1;
            }
        }
    }
    if !jvm_arguments.is_empty() {
        settings.jvm_arguments = Some(jvm_arguments);
    }
    if !game_arguments.is_empty() {
        settings.game_arguments = Some(game_arguments);
    }
    if let Some(account_id) = login_account {
        settings.login = Some(VersionLogin::Online {
            account_id: Some(account_id),
        });
    } else if let Some(mode) = login_mode {
        settings.login = Some(match mode.as_str() {
            "inherit" => VersionLogin::Inherit,
            "offline" => VersionLogin::Offline,
            "online" => VersionLogin::Online { account_id: None },
            other => {
                return Err(CliError::Args(format!(
                    "--login expects inherit, offline or online, got {other}"
                )))
            }
        });
    }

    let action = match words.first().map(String::as_str) {
        Some("list") => VersionsAction::List,
        Some("bootstrap") => VersionsAction::Bootstrap,
        Some("scan") => VersionsAction::Scan,
        Some("status") => VersionsAction::Status,
        Some("cancel") => VersionsAction::Cancel,
        Some("add") => VersionsAction::Add,
        Some("delete-preview") => VersionsAction::DeletePreview,
        Some("delete") => VersionsAction::Delete,
        Some("repair") => VersionsAction::Repair,
        Some("export") => VersionsAction::Export,
        Some("settings") => match words.get(1).map(String::as_str) {
            Some("get") => VersionsAction::SettingsGet,
            Some("set") => VersionsAction::SettingsSet,
            Some(other) => {
                return Err(CliError::Args(format!(
                    "unknown versions settings action: {other} (expected get or set)"
                )))
            }
            None => {
                return Err(CliError::Args(
                    "versions settings needs an action: get or set".to_string(),
                ))
            }
        },
        Some(other) => {
            return Err(CliError::Args(format!(
                "unknown versions action: {other} (expected list, scan, status, cancel, add or settings)"
            )))
        }
        None => {
            return Err(CliError::Args(
                "expected a versions action: list, scan, status, cancel, add or settings".to_string(),
            ))
        }
    };
    let data_dir = data_dir.ok_or_else(|| CliError::Args("--data-dir is required".to_string()))?;
    match action {
        VersionsAction::Add => {
            if path.is_none() {
                return Err(CliError::Args(
                    "--path is required for versions add".to_string(),
                ));
            }
        }
        VersionsAction::Status | VersionsAction::Cancel => {
            if scan_id.is_none() {
                return Err(CliError::Args(
                    "--scan-id is required for this action".to_string(),
                ));
            }
        }
        VersionsAction::SettingsGet
        | VersionsAction::SettingsSet
        | VersionsAction::Export
        | VersionsAction::DeletePreview
        | VersionsAction::Delete
        | VersionsAction::Repair => {
            if instance.is_none() {
                return Err(CliError::Args(
                    "--instance is required for versions settings, export, repair or delete"
                        .to_string(),
                ));
            }
            if action == VersionsAction::Export && target.is_none() {
                return Err(CliError::Args(
                    "--target is required for versions export".to_string(),
                ));
            }
            if action == VersionsAction::Delete
                && (confirm_path.is_none() || confirmation.is_none())
            {
                return Err(CliError::Args(
                    "--confirm-path and --confirm-token are required for versions delete; use delete-preview first"
                        .to_string(),
                ));
            }
        }
        VersionsAction::List | VersionsAction::Scan | VersionsAction::Bootstrap => {}
    }
    if timeout_ms.is_some() && !wait {
        return Err(CliError::Args(
            "--timeout only applies together with --wait".to_string(),
        ));
    }
    Ok(VersionsArgs {
        action,
        data_dir,
        path,
        scan_id,
        instance,
        include_fixed_volumes,
        wait,
        timeout_ms,
        settings,
        target,
        overwrite,
        confirm_path,
        confirmation,
        reset,
        json,
        help,
    })
}

/// CLI partial update: flags overlay the saved overrides so an unrelated
/// field is not silently cleared. `--reset` opts back into replace semantics.
pub fn merge_version_settings(
    base: VersionSettingsOverrides,
    patch: VersionSettingsOverrides,
) -> VersionSettingsOverrides {
    VersionSettingsOverrides {
        display_name: patch.display_name.or(base.display_name),
        description: patch.description.or(base.description),
        play_note: patch.play_note.or(base.play_note),
        favorite: patch.favorite.or(base.favorite),
        category: patch.category.or(base.category),
        isolation_policy: patch.isolation_policy.or(base.isolation_policy),
        window: patch.window.or(base.window),
        pre_launch_wait: patch.pre_launch_wait.or(base.pre_launch_wait),
        window_title: patch.window_title.or(base.window_title),
        custom_info: patch.custom_info.or(base.custom_info),
        java: if patch.java.is_auto() {
            base.java
        } else {
            patch.java
        },
        memory: patch.memory.or(base.memory),
        smart_tuning: patch.smart_tuning.or(base.smart_tuning),
        process_priority: patch.process_priority.or(base.process_priority),
        gc: patch.gc.or(base.gc),
        jvm_arguments: patch.jvm_arguments.or(base.jvm_arguments),
        game_arguments: patch.game_arguments.or(base.game_arguments),
        pre_launch_command: patch.pre_launch_command.or(base.pre_launch_command),
        disable_mod_updates: patch.disable_mod_updates.or(base.disable_mod_updates),
        java_compat_warning: patch.java_compat_warning.or(base.java_compat_warning),
        pre_launch_file_check: patch.pre_launch_file_check.or(base.pre_launch_file_check),
        auto_join_server: patch.auto_join_server.or(base.auto_join_server),
        login: patch.login.or(base.login),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn a_scan_parses_the_deep_pass_and_wait_flags() {
        let parsed = parse_versions_args(&args(&[
            "scan",
            "--data-dir",
            "C:/data",
            "--fixed-volumes",
            "--wait",
            "--timeout",
            "5000",
        ]))
        .unwrap();
        assert_eq!(parsed.action, VersionsAction::Scan);
        assert!(parsed.include_fixed_volumes);
        assert!(parsed.wait);
        assert_eq!(parsed.timeout_ms, Some(5000));
    }

    #[test]
    fn settings_flags_become_the_same_override_shape_as_the_wire() {
        let parsed = parse_versions_args(&args(&[
            "settings",
            "set",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-test",
            "--memory",
            "2048",
            "--gc",
            "standard_g1",
            "--isolation",
            "true",
            "--jvm-arg",
            "-XX:+UseG1GC",
            "--auto-join",
            "example.invalid",
        ]))
        .unwrap();
        assert_eq!(parsed.action, VersionsAction::SettingsSet);
        assert_eq!(parsed.instance.as_deref(), Some("i-test"));
        assert_eq!(
            parsed.settings.memory,
            Some(MemorySetting::Fixed { megabytes: 2048 })
        );
        assert_eq!(parsed.settings.gc, Some(GcSetting::StandardG1));
        assert_eq!(parsed.settings.isolation_policy, Some(IsolationPolicy::All));
        assert_eq!(
            parsed.settings.jvm_arguments,
            Some(vec!["-XX:+UseG1GC".to_string()])
        );
        assert_eq!(
            parsed.settings.auto_join_server.as_deref(),
            Some("example.invalid")
        );
    }

    #[test]
    fn missing_data_dir_or_action_is_rejected() {
        assert!(parse_versions_args(&args(&["list"]))
            .unwrap_err()
            .to_string()
            .contains("--data-dir"));
        assert!(parse_versions_args(&args(&["--data-dir", "C:/data"]))
            .unwrap_err()
            .to_string()
            .contains("action"));
        assert!(
            parse_versions_args(&args(&["add", "--data-dir", "C:/data"]))
                .unwrap_err()
                .to_string()
                .contains("--path")
        );
    }

    #[test]
    fn partial_settings_flags_keep_saved_fields_unless_reset() {
        let base = VersionSettingsOverrides {
            display_name: Some("Shown".into()),
            window_title: Some("Title".into()),
            favorite: Some(true),
            ..Default::default()
        };
        let patch = VersionSettingsOverrides {
            memory: Some(MemorySetting::Fixed { megabytes: 1024 }),
            ..Default::default()
        };
        let merged = merge_version_settings(base.clone(), patch);
        assert_eq!(merged.display_name, base.display_name);
        assert_eq!(merged.window_title, base.window_title);
        assert_eq!(merged.favorite, base.favorite);
        assert_eq!(
            merged.memory,
            Some(MemorySetting::Fixed { megabytes: 1024 })
        );

        let parsed = parse_versions_args(&args(&[
            "settings",
            "set",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--reset",
            "--memory",
            "1024",
        ]))
        .unwrap();
        assert!(parsed.reset, "explicit reset opts into replace semantics");
        assert_eq!(parsed.settings.display_name, None);
    }

    #[test]
    fn login_flags_map_to_the_frozen_login_variants() {
        let offline = parse_versions_args(&args(&[
            "settings",
            "set",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--login",
            "offline",
        ]))
        .unwrap();
        assert_eq!(offline.settings.login, Some(VersionLogin::Offline));

        let inherit = parse_versions_args(&args(&[
            "settings",
            "set",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--login",
            "inherit",
        ]))
        .unwrap();
        assert_eq!(inherit.settings.login, Some(VersionLogin::Inherit));

        let online = parse_versions_args(&args(&[
            "settings",
            "set",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--login",
            "online",
        ]))
        .unwrap();
        assert_eq!(
            online.settings.login,
            Some(VersionLogin::Online { account_id: None })
        );

        let account = parse_versions_args(&args(&[
            "settings",
            "set",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--login-account",
            "acct-1",
        ]))
        .unwrap();
        assert_eq!(
            account.settings.login,
            Some(VersionLogin::Online {
                account_id: Some("acct-1".to_string())
            })
        );

        let error = parse_versions_args(&args(&[
            "settings",
            "set",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--login",
            "password",
        ]))
        .unwrap_err();
        assert!(error.to_string().contains("inherit"), "{error}");
    }

    #[test]
    fn delete_requires_the_previewed_confirm_path() {
        let error = parse_versions_args(&args(&[
            "delete",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
        ]))
        .unwrap_err();
        assert!(error.to_string().contains("--confirm-path"), "{error}");
        let parsed = parse_versions_args(&args(&[
            "delete",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--confirm-path",
            "C:/game/versions/1.20.1",
            "--confirm-token",
            "preview-token",
        ]))
        .unwrap();
        assert_eq!(parsed.action, VersionsAction::Delete);
        assert_eq!(
            parsed.confirm_path.unwrap(),
            PathBuf::from("C:/game/versions/1.20.1")
        );
    }

    #[test]
    fn repair_only_needs_an_instance() {
        let parsed = parse_versions_args(&args(&[
            "repair",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
        ]))
        .unwrap();
        assert_eq!(parsed.action, VersionsAction::Repair);
    }

    #[test]
    fn an_invalid_memory_value_is_rejected_before_any_call() {
        let error = parse_versions_args(&args(&[
            "settings",
            "set",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-test",
            "--memory",
            "128",
        ]))
        .unwrap_err();
        assert!(error.to_string().contains("at least 256"), "{error}");
    }
}
