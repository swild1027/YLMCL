//! `ylmcl-cli mods ...` argument shapes.
//!
//! Row identity, file resolution and validation stay in `ylmcl-app`; this
//! module only parses which row and which file the player named.

use std::path::PathBuf;

use crate::CliError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModsAction {
    List,
    Enable,
    Disable,
    RemovePreview,
    Remove,
    Install,
    Updates,
    ApplyUpdate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModsArgs {
    pub action: ModsAction,
    pub data_dir: PathBuf,
    pub instance: String,
    /// Row actions: the opaque row id from `mods list`.
    pub row: Option<String>,
    pub confirmation: Option<String>,
    /// Install only: the local JAR to copy in.
    pub path: Option<PathBuf>,
    pub overwrite: bool,
    /// Apply only: the source/project/version/file identity shown by
    /// `mods updates`, plus its checksum and proposed file name.
    pub source: Option<String>,
    pub project: Option<String>,
    pub version: Option<String>,
    pub file: Option<String>,
    pub sha1: Option<String>,
    pub file_name: Option<String>,
    pub json: bool,
    pub help: bool,
}

pub fn mods_usage() -> &'static str {
    "ylmcl-cli mods list --data-dir <DIR> --instance <ID> [--json]\n       ylmcl-cli mods enable --data-dir <DIR> --instance <ID> --row <ROW_ID> [--json]\n       ylmcl-cli mods disable --data-dir <DIR> --instance <ID> --row <ROW_ID> [--json]\n       ylmcl-cli mods remove-preview --data-dir <DIR> --instance <ID> --row <ROW_ID> [--json]\n       ylmcl-cli mods remove --data-dir <DIR> --instance <ID> --row <ROW_ID> --confirm-token <TOKEN> [--json]\n       ylmcl-cli mods install --data-dir <DIR> --instance <ID> --path <FILE.jar> [--overwrite] [--json]\n       ylmcl-cli mods updates --data-dir <DIR> --instance <ID> [--json]\n       ylmcl-cli mods apply-update --data-dir <DIR> --instance <ID> --row <ROW_ID> --source <ID> --project <ID> --version <ID> --file <FILE_ID> --sha1 <40HEX> --file-name <NAME> [--json]"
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

pub fn parse_mods_args(args: &[String]) -> Result<ModsArgs, CliError> {
    let mut words: Vec<String> = Vec::new();
    let mut data_dir = None;
    let mut instance = None;
    let mut row = None;
    let mut confirmation = None;
    let mut path = None;
    let mut overwrite = false;
    let mut source = None;
    let mut project = None;
    let mut version = None;
    let mut file = None;
    let mut sha1 = None;
    let mut file_name = None;
    let mut json = false;
    let mut help = false;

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
            "--instance" => {
                instance = Some(take_value(args, index, "--instance")?);
                index += 2;
            }
            "--confirm-token" => {
                confirmation = Some(take_value(args, index, "--confirm-token")?);
                index += 2;
            }
            "--row" => {
                row = Some(take_value(args, index, "--row")?);
                index += 2;
            }
            "--path" => {
                path = Some(PathBuf::from(take_value(args, index, "--path")?));
                index += 2;
            }
            "--source" => {
                source = Some(take_value(args, index, "--source")?);
                index += 2;
            }
            "--project" => {
                project = Some(take_value(args, index, "--project")?);
                index += 2;
            }
            "--version" => {
                version = Some(take_value(args, index, "--version")?);
                index += 2;
            }
            "--file" => {
                file = Some(take_value(args, index, "--file")?);
                index += 2;
            }
            "--sha1" => {
                sha1 = Some(take_value(args, index, "--sha1")?);
                index += 2;
            }
            "--file-name" => {
                file_name = Some(take_value(args, index, "--file-name")?);
                index += 2;
            }
            "--overwrite" => {
                overwrite = true;
                index += 1;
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

    let action = match words.first().map(String::as_str) {
        Some("list") => ModsAction::List,
        Some("enable") => ModsAction::Enable,
        Some("disable") => ModsAction::Disable,
        Some("remove-preview") => ModsAction::RemovePreview,
        Some("remove") => ModsAction::Remove,
        Some("install") => ModsAction::Install,
        Some("updates") => ModsAction::Updates,
        Some("apply-update") => ModsAction::ApplyUpdate,
        Some(other) => {
            return Err(CliError::Args(format!(
                "unknown mods action: {other} (expected list, enable, disable, remove-preview, remove, install, updates or apply-update)"
            )))
        }
        None => {
            return Err(CliError::Args(
                "expected a mods action: list, enable, disable, remove-preview, remove, install, updates or apply-update"
                    .to_string(),
            ))
        }
    };
    let data_dir = data_dir.ok_or_else(|| CliError::Args("--data-dir is required".to_string()))?;
    let instance = instance.ok_or_else(|| CliError::Args("--instance is required".to_string()))?;
    match action {
        ModsAction::Enable
        | ModsAction::Disable
        | ModsAction::RemovePreview
        | ModsAction::Remove => {
            if row.is_none() {
                return Err(CliError::Args(
                    "--row is required for this action".to_string(),
                ));
            }
        }
        ModsAction::Install => {
            if path.is_none() {
                return Err(CliError::Args(
                    "--path is required for mods install".to_string(),
                ));
            }
        }
        ModsAction::ApplyUpdate => {
            for (value, flag) in [
                (&row, "--row"),
                (&source, "--source"),
                (&project, "--project"),
                (&version, "--version"),
                (&file, "--file"),
                (&sha1, "--sha1"),
                (&file_name, "--file-name"),
            ] {
                if value.is_none() {
                    return Err(CliError::Args(format!(
                        "{flag} is required for mods apply-update"
                    )));
                }
            }
        }
        ModsAction::List | ModsAction::Updates => {}
    }
    if action == ModsAction::Remove && confirmation.is_none() {
        return Err(CliError::Args(
            "--confirm-token is required for mods remove; use remove-preview first".into(),
        ));
    }
    Ok(ModsArgs {
        action,
        data_dir,
        instance,
        row,
        confirmation,
        path,
        overwrite,
        source,
        project,
        version,
        file,
        sha1,
        file_name,
        json,
        help,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn row_actions_require_a_row_and_install_requires_a_path() {
        assert!(parse_mods_args(&args(&[
            "enable",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1"
        ]))
        .unwrap_err()
        .to_string()
        .contains("--row"));
        assert!(parse_mods_args(&args(&[
            "install",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1"
        ]))
        .unwrap_err()
        .to_string()
        .contains("--path"));
        assert!(parse_mods_args(&args(&["list", "--data-dir", "C:/data"]))
            .unwrap_err()
            .to_string()
            .contains("--instance"));
    }

    #[test]
    fn remove_requires_confirmation_but_preview_does_not() {
        let preview = parse_mods_args(&args(&[
            "remove-preview",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--row",
            "row-1",
        ]))
        .unwrap();
        assert_eq!(preview.action, ModsAction::RemovePreview);
        let rejected = parse_mods_args(&args(&[
            "remove",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--row",
            "row-1",
        ]))
        .unwrap_err();
        assert!(rejected.to_string().contains("--confirm-token"));
    }

    #[test]
    fn install_parses_the_overwrite_flag() {
        let parsed = parse_mods_args(&args(&[
            "install",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--path",
            "C:/mods/x.jar",
            "--overwrite",
        ]))
        .unwrap();
        assert_eq!(parsed.action, ModsAction::Install);
        assert!(parsed.overwrite);
        assert_eq!(parsed.path.unwrap(), PathBuf::from("C:/mods/x.jar"));
    }

    #[test]
    fn apply_update_requires_every_identity_flag() {
        let error = parse_mods_args(&args(&[
            "apply-update",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--row",
            "row-1",
        ]))
        .unwrap_err();
        assert!(error.to_string().contains("--source"), "{error}");

        let sha1 = "a".repeat(40);
        let parsed = parse_mods_args(&args(&[
            "apply-update",
            "--data-dir",
            "C:/data",
            "--instance",
            "i-1",
            "--row",
            "row-1",
            "--source",
            "modrinth-v2",
            "--project",
            "p-1",
            "--version",
            "v-2",
            "--file",
            "f-2",
            "--sha1",
            sha1.as_str(),
            "--file-name",
            "example.jar",
        ]))
        .unwrap();
        assert_eq!(parsed.action, ModsAction::ApplyUpdate);
        assert_eq!(parsed.version.as_deref(), Some("v-2"));
        assert_eq!(parsed.sha1.as_deref(), Some(sha1.as_str()));
        assert_eq!(parsed.file_name.as_deref(), Some("example.jar"));
    }
}
