//! DOWNLOAD-PACK M1 CLI contact point. Parsing only: the business use case
//! lives in `AppService::create_and_install`, shared with Tauri.

use std::path::PathBuf;

use ylmcl_contract::{InstanceComponent, SourceMode};

use crate::{take_value, CliError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateInstallArgs {
    pub dedupe_key: String,
    pub name: String,
    pub game_version: String,
    pub components: Vec<InstanceComponent>,
    pub source_mode: Option<SourceMode>,
    pub installer_java: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    /// Diagnostic host override for controlled tests; never a business rule.
    pub manifest_url: Option<String>,
    pub json: bool,
    pub help: bool,
}

pub fn create_install_usage() -> &'static str {
    "ylmcl-cli create-install --dedupe-key <KEY> --name <NAME> --game-version <VERSION> --data-dir <DIR> [--component <ID>@<VERSION>]... [--source-mode <auto|official|bmclapi>] [--installer-java <JAVA>] [--json] [--manifest-url <URL>]"
}

pub fn parse_create_install_args(raw: &[String]) -> Result<CreateInstallArgs, CliError> {
    let mut dedupe_key = None;
    let mut name = None;
    let mut game_version = None;
    let mut components = Vec::new();
    let mut source_mode = None;
    let mut installer_java = None;
    let mut data_dir = None;
    let mut manifest_url = None;
    let mut json = false;
    let mut help = false;

    let mut index = 0;
    while index < raw.len() {
        let flag = raw[index].as_str();
        match flag {
            "--dedupe-key" => {
                dedupe_key = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--name" => {
                name = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--game-version" => {
                game_version = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--component" => {
                let value = take_value(raw, index, flag)?;
                let Some((id, version)) = value.split_once('@') else {
                    return Err(CliError::Args(format!(
                        "--component expects <ID>@<VERSION>, got {value}"
                    )));
                };
                if id.trim().is_empty() || version.trim().is_empty() {
                    return Err(CliError::Args(format!(
                        "--component needs both id and version, got {value}"
                    )));
                }
                components.push(InstanceComponent {
                    id: id.to_string(),
                    version: version.to_string(),
                    source: None,
                });
                index += 2;
            }
            "--source-mode" => {
                let value = take_value(raw, index, flag)?;
                source_mode = Some(value.parse::<SourceMode>().map_err(CliError::Args)?);
                index += 2;
            }
            "--installer-java" => {
                installer_java = Some(PathBuf::from(take_value(raw, index, flag)?));
                index += 2;
            }
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_value(raw, index, flag)?));
                index += 2;
            }
            "--manifest-url" => {
                manifest_url = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--json" => {
                json = true;
                index += 1;
            }
            "--help" | "-h" => {
                help = true;
                index += 1;
            }
            other => {
                return Err(CliError::Args(format!(
                    "unknown create-install argument: {other}"
                )));
            }
        }
    }
    if help {
        return Ok(CreateInstallArgs {
            dedupe_key: dedupe_key.unwrap_or_default(),
            name: name.unwrap_or_default(),
            game_version: game_version.unwrap_or_default(),
            components,
            source_mode,
            installer_java,
            data_dir,
            manifest_url,
            json,
            help,
        });
    }
    let dedupe_key = dedupe_key
        .ok_or_else(|| CliError::Args("create-install requires --dedupe-key".to_string()))?;
    let name = name.ok_or_else(|| CliError::Args("create-install requires --name".to_string()))?;
    let game_version = game_version
        .ok_or_else(|| CliError::Args("create-install requires --game-version".to_string()))?;
    if data_dir.is_none() {
        return Err(CliError::Args(
            "create-install requires --data-dir; the app owns the persisted request record"
                .to_string(),
        ));
    }
    Ok(CreateInstallArgs {
        dedupe_key,
        name,
        game_version,
        components,
        source_mode,
        installer_java,
        data_dir,
        manifest_url,
        json,
        help,
    })
}
