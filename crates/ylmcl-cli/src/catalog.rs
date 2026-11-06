//! M5-2B-1 CLI catalog command. Parsing and validation only: the service
//! call stays in `main.rs`, which routes to the same `AppService` methods a
//! Tauri shell uses. URL overrides are diagnostics/controlled-test inputs,
//! not a second source policy.

use std::path::PathBuf;

use ylmcl_contract::{GameReleaseChannel, GAME_CATALOG_LIMIT_MAX};

use crate::{take_value, CliError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogAction {
    Games,
    Components,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogArgs {
    pub action: CatalogAction,
    pub game_version: Option<String>,
    pub channel: Option<GameReleaseChannel>,
    pub limit: Option<u32>,
    pub component_ids: Vec<String>,
    pub json: bool,
    pub help: bool,
    pub data_dir: Option<PathBuf>,
    /// Diagnostic override for the official manifest host.
    pub manifest_url: Option<String>,
    /// Diagnostic override for the Fabric meta base host.
    pub fabric_meta_url: Option<String>,
}

pub fn catalog_usage() -> &'static str {
    "ylmcl-cli catalog games [--channel <release|snapshot|historical|unknown>] [--limit <N>] [--json] [--data-dir <DIR>] [--manifest-url <URL>]\n       ylmcl-cli catalog components --game-version <VERSION> [--component-id <ID>]... [--json] [--data-dir <DIR>] [--manifest-url <URL>] [--fabric-meta-url <URL>]"
}

fn parse_channel(raw: &str) -> Result<GameReleaseChannel, CliError> {
    match raw {
        "release" => Ok(GameReleaseChannel::Release),
        "snapshot" => Ok(GameReleaseChannel::Snapshot),
        "historical" => Ok(GameReleaseChannel::Historical),
        "unknown" => Ok(GameReleaseChannel::Unknown),
        other => Err(CliError::Args(format!(
            "unknown catalog channel {other}; use release, snapshot, historical or unknown"
        ))),
    }
}

pub fn parse_catalog_args(raw: &[String]) -> Result<CatalogArgs, CliError> {
    let mut action: Option<CatalogAction> = None;
    let mut game_version = None;
    let mut channel = None;
    let mut limit = None;
    let mut component_ids = Vec::new();
    let mut json = false;
    let mut help = false;
    let mut data_dir = None;
    let mut manifest_url = None;
    let mut fabric_meta_url = None;

    let mut index = 0;
    while index < raw.len() {
        let flag = raw[index].as_str();
        match flag {
            "games" | "components" => {
                if action.is_some() {
                    return Err(CliError::Args(
                        "expected exactly one catalog action: games or components".to_string(),
                    ));
                }
                action = Some(if flag == "games" {
                    CatalogAction::Games
                } else {
                    CatalogAction::Components
                });
                index += 1;
            }
            "--game-version" => {
                game_version = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--channel" => {
                channel = Some(parse_channel(&take_value(raw, index, flag)?)?);
                index += 2;
            }
            "--limit" => {
                let value = take_value(raw, index, flag)?;
                let parsed = value.parse::<u32>().map_err(|_| {
                    CliError::Args(format!("--limit expects a whole number, got {value}"))
                })?;
                if parsed == 0 || parsed > GAME_CATALOG_LIMIT_MAX {
                    return Err(CliError::Args(format!(
                        "--limit must be 1..={GAME_CATALOG_LIMIT_MAX}, got {parsed}"
                    )));
                }
                limit = Some(parsed);
                index += 2;
            }
            "--component-id" => {
                component_ids.push(take_value(raw, index, flag)?);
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
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_value(raw, index, flag)?));
                index += 2;
            }
            "--manifest-url" => {
                manifest_url = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--fabric-meta-url" => {
                fabric_meta_url = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            other => {
                return Err(CliError::Args(format!("unknown catalog argument: {other}")));
            }
        }
    }

    if help {
        return Ok(CatalogArgs {
            action: action.unwrap_or(CatalogAction::Games),
            game_version,
            channel,
            limit,
            component_ids,
            json,
            help,
            data_dir,
            manifest_url,
            fabric_meta_url,
        });
    }
    let action = action.ok_or_else(|| {
        CliError::Args("expected a catalog action: games or components".to_string())
    })?;
    match action {
        CatalogAction::Games => {
            // Silently ignoring a version filter on the game catalog would
            // make the command line lie about what it queried.
            if game_version.is_some() || !component_ids.is_empty() {
                return Err(CliError::Args(
                    "--game-version and --component-id belong to catalog components, not games"
                        .to_string(),
                ));
            }
        }
        CatalogAction::Components => {
            if game_version.is_none() {
                return Err(CliError::Args(
                    "catalog components requires --game-version with one exact Minecraft version"
                        .to_string(),
                ));
            }
            if channel.is_some() || limit.is_some() {
                return Err(CliError::Args(
                    "--channel and --limit belong to catalog games, not components".to_string(),
                ));
            }
        }
    }
    Ok(CatalogArgs {
        action,
        game_version,
        channel,
        limit,
        component_ids,
        json,
        help,
        data_dir,
        manifest_url,
        fabric_meta_url,
    })
}
