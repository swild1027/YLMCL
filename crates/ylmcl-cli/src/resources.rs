//! DOWNLOAD-PACK M2 CLI contact point. Parsing only; the source semantics
//! live in `AppService::search_resources` / `list_resource_files`.

use std::path::PathBuf;

use ylmcl_contract::{AcquisitionCategory, ResourceInstallTarget, ResourceSource};

use crate::{take_value, CliError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourcesAction {
    Search,
    Files,
    Install,
    Installed,
    Worlds,
    Remove,
    Enable,
    Disable,
    Pack,
    CurseForgeKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourcesArgs {
    pub action: ResourcesAction,
    pub source: ResourceSource,
    /// Navigation category. One central mapping from the shell's category to
    /// the wire enum; the source dimensions live in the app.
    pub category: AcquisitionCategory,
    pub search: String,
    pub project_id: Option<String>,
    pub game_version: Option<String>,
    pub loader: Option<String>,
    /// Install-only: the target instance, the exact file and the hash the
    /// player saw. A missing `file_id` is refused instead of guessing one.
    pub instance: Option<String>,
    pub file_id: Option<String>,
    pub sha1: Option<String>,
    /// Install writes into an instance, so it needs the real data directory.
    pub data_dir: Option<PathBuf>,
    /// Managed-file actions name the receipt they act on.
    pub receipt: Option<String>,
    /// Modpack instance name.
    pub name: Option<String>,
    /// Install destination: absent/mod means `mods`. Shader, resource and data
    /// packs have their own directories; a data pack also needs a world.
    pub target: Option<String>,
    pub world: Option<String>,
    pub offset: u32,
    pub limit: u32,
    /// Diagnostic source host override for controlled tests.
    pub modrinth_url: Option<String>,
    pub json: bool,
    pub help: bool,
}

pub fn resources_usage() -> &'static str {
    "ylmcl-cli resources search [--category <mod|modpack|shader_pack|resource_pack|data_pack>] [--search <TEXT>] [--game-version <V>] [--loader <L>] [--offset N] [--limit N] [--json]\n       ylmcl-cli resources files --project <ID> --game-version <V> [--loader <L>] [--offset N] [--limit N] [--json]\n       ylmcl-cli resources installed|worlds --data-dir <DIR> --instance <ID> [--json]\n       ylmcl-cli resources remove|enable|disable --data-dir <DIR> --instance <ID> --receipt <ID> [--json]\n       ylmcl-cli resources pack --data-dir <DIR> --project <ID> --file-id <ID> [--name <NAME>] [--sha1 <HEX>] [--json]\n       ylmcl-cli resources install --data-dir <DIR> --instance <ID> --project <ID> --game-version <V> --file-id <ID> [--loader <L>] [--sha1 <HEX>] [--target <mod|shader_pack|resource_pack|data_pack> [--world <ID>]] [--json]\n       search|files|pack|install: [--source <modrinth|curseforge>] (default: modrinth)\n       ylmcl-cli resources curseforge-key  (reads the key from a pipe on stdin)"
}

pub fn parse_resources_args(raw: &[String]) -> Result<ResourcesArgs, CliError> {
    let mut action = None;
    let mut source = ResourceSource::default();
    let mut category = AcquisitionCategory::Mod;
    let mut search = String::new();
    let mut project_id = None;
    let mut game_version = None;
    let mut loader = None;
    let mut instance = None;
    let mut file_id = None;
    let mut sha1 = None;
    let mut data_dir = None;
    let mut receipt = None;
    let mut name = None;
    let mut target = None;
    let mut world = None;
    let mut offset = 0_u32;
    let mut limit = 20_u32;
    let mut modrinth_url = None;
    let mut json = false;
    let mut help = false;

    let mut index = 0;
    while index < raw.len() {
        let flag = raw[index].as_str();
        match flag {
            "search" | "files" | "install" | "installed" | "remove" | "enable" | "disable"
            | "pack" | "worlds" | "curseforge-key" => {
                if action.is_some() {
                    return Err(CliError::Args(
                        "expected exactly one resources action: search, files or install"
                            .to_string(),
                    ));
                }
                action = Some(match flag {
                    "search" => ResourcesAction::Search,
                    "files" => ResourcesAction::Files,
                    "install" => ResourcesAction::Install,
                    "installed" => ResourcesAction::Installed,
                    "worlds" => ResourcesAction::Worlds,
                    "remove" => ResourcesAction::Remove,
                    "enable" => ResourcesAction::Enable,
                    "disable" => ResourcesAction::Disable,
                    "curseforge-key" => ResourcesAction::CurseForgeKey,
                    _ => ResourcesAction::Pack,
                });
                index += 1;
            }
            "--source" => {
                source = match take_value(raw, index, flag)?.as_str() {
                    "modrinth" => ResourceSource::Modrinth,
                    "curseforge" => ResourceSource::CurseForge,
                    _ => {
                        return Err(CliError::Args(
                            "--source must be modrinth or curseforge".into(),
                        ))
                    }
                };
                index += 2;
            }
            "--search" => {
                search = take_value(raw, index, flag)?;
                index += 2;
            }
            "--project" => {
                project_id = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--instance" => {
                instance = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--file-id" => {
                file_id = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--sha1" => {
                sha1 = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--category" => {
                let value = take_value(raw, index, flag)?;
                category = match value.as_str() {
                    "mod" => AcquisitionCategory::Mod,
                    "modpack" => AcquisitionCategory::Modpack,
                    "shader_pack" => AcquisitionCategory::ShaderPack,
                    "resource_pack" => AcquisitionCategory::ResourcePack,
                    "data_pack" => AcquisitionCategory::DataPack,
                    other => {
                        return Err(CliError::Args(format!(
                            "unknown resource category {other}; use mod, modpack, shader_pack, resource_pack or data_pack"
                        )))
                    }
                };
                index += 2;
            }
            "--target" => {
                let value = take_value(raw, index, flag)?;
                match value.as_str() {
                    "mod" | "shader_pack" | "resource_pack" | "data_pack" => {
                        target = Some(value);
                    }
                    other => {
                        return Err(CliError::Args(format!(
                            "unknown install target {other}; use mod, shader_pack, resource_pack or data_pack"
                        )))
                    }
                }
                index += 2;
            }
            "--world" => {
                world = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--name" => {
                name = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--receipt" => {
                receipt = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_value(raw, index, flag)?));
                index += 2;
            }
            "--game-version" => {
                game_version = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--loader" => {
                loader = Some(take_value(raw, index, flag)?);
                index += 2;
            }
            "--offset" | "--limit" => {
                let value = take_value(raw, index, flag)?;
                let parsed = value.parse::<u32>().map_err(|_| {
                    CliError::Args(format!("{flag} expects a whole number, got {value}"))
                })?;
                if flag == "--limit" && (parsed == 0 || parsed > 50) {
                    return Err(CliError::Args(
                        "--limit must be 1..=50 for the community source".to_string(),
                    ));
                }
                if flag == "--offset" {
                    offset = parsed;
                } else {
                    limit = parsed;
                }
                index += 2;
            }
            "--modrinth-url" => {
                modrinth_url = Some(take_value(raw, index, flag)?);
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
                    "unknown resources argument: {other}"
                )));
            }
        }
    }
    if help {
        return Ok(ResourcesArgs {
            action: action.unwrap_or(ResourcesAction::Search),
            source,
            category,
            search,
            project_id,
            game_version,
            loader,
            instance,
            file_id,
            sha1,
            data_dir,
            receipt,
            name,
            target,
            world,
            offset,
            limit,
            modrinth_url,
            json,
            help,
        });
    }
    let action = action.ok_or_else(|| {
        CliError::Args("expected a resources action: search, files or install".to_string())
    })?;
    if name.is_some() && action != ResourcesAction::Pack {
        return Err(CliError::Args(
            "--name is only used to name a modpack instance".into(),
        ));
    }
    if action == ResourcesAction::Files {
        if project_id.is_none() || game_version.is_none() {
            return Err(CliError::Args(
                "resources files requires --project and --game-version".to_string(),
            ));
        }
    } else if action == ResourcesAction::Install {
        if instance.is_none() || project_id.is_none() || game_version.is_none() || file_id.is_none()
        {
            return Err(CliError::Args(
                "resources install requires --instance, --project, --game-version and --file-id"
                    .to_string(),
            ));
        }
        if data_dir.is_none() {
            return Err(CliError::Args(
                "resources install requires --data-dir so the receipt and the instance are found"
                    .to_string(),
            ));
        }
        if let Some(sha1) = &sha1 {
            if sha1.len() != 40 || !sha1.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(CliError::Args(
                    "--sha1 expects the 40 hexadecimal characters the listing showed".to_string(),
                ));
            }
        }
        match target.as_deref() {
            Some("data_pack") if world.is_none() => {
                return Err(CliError::Args(
                    "a data pack needs --world: it is installed into one world".to_string(),
                ))
            }
            Some("data_pack") => {}
            Some(_) if world.is_some() => {
                return Err(CliError::Args(
                    "--world only applies to --target data_pack".to_string(),
                ))
            }
            _ => {}
        }
    } else if matches!(
        action,
        ResourcesAction::Installed
            | ResourcesAction::Worlds
            | ResourcesAction::Remove
            | ResourcesAction::Enable
            | ResourcesAction::Disable
    ) {
        if instance.is_none() || data_dir.is_none() {
            return Err(CliError::Args(
                "a managed-file action requires --instance and --data-dir".to_string(),
            ));
        }
        if !matches!(action, ResourcesAction::Installed | ResourcesAction::Worlds)
            && receipt.is_none()
        {
            return Err(CliError::Args(
                "remove/enable/disable require --receipt".to_string(),
            ));
        }
        if project_id.is_some() || game_version.is_some() || file_id.is_some() {
            return Err(CliError::Args(
                "a managed-file action takes --receipt, not --project/--game-version/--file-id"
                    .to_string(),
            ));
        }
    } else if action == ResourcesAction::Pack {
        if data_dir.is_none() || project_id.is_none() || file_id.is_none() {
            return Err(CliError::Args(
                "resources pack requires --data-dir, --project and --file-id".to_string(),
            ));
        }
        if game_version.is_some() || loader.is_some() || receipt.is_some() {
            return Err(CliError::Args(
                "resources pack takes the pack's own game/loader facts, not --game-version/--loader/--receipt"
                    .to_string(),
            ));
        }
    } else if project_id.is_some() {
        return Err(CliError::Args(
            "--project belongs to resources files or install, not search".to_string(),
        ));
    }
    Ok(ResourcesArgs {
        action,
        source,
        category,
        search,
        project_id,
        game_version,
        loader,
        instance,
        file_id,
        sha1,
        data_dir,
        receipt,
        name,
        target,
        world,
        offset,
        limit,
        modrinth_url,
        json,
        help,
    })
}

impl ResourcesArgs {
    /// Map the shell's target choice onto the one wire enum. `None` keeps the
    /// M2 behaviour (a mod), so old callers are unchanged.
    pub fn install_target(&self) -> Option<ResourceInstallTarget> {
        let instance_id = self.instance.clone()?;
        match self.target.as_deref() {
            None | Some("mod") => None,
            Some("shader_pack") => Some(ResourceInstallTarget::ShaderPacks { instance_id }),
            Some("resource_pack") => Some(ResourceInstallTarget::ResourcePacks { instance_id }),
            Some("data_pack") => {
                self.world
                    .clone()
                    .map(|world_id| ResourceInstallTarget::DataPacks {
                        instance_id,
                        world_id,
                    })
            }
            Some(_) => None,
        }
    }
}
