//! One place that decides the effective download concurrency.
//!
//! The configuration file is the durable truth; the command line is a one-run
//! override. Origin adaptation is owned by the shared download runtime.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{CliError, DownloadSourceMode};

pub const DEFAULT_LEVEL: usize = 128;
pub const MIN_LEVEL: usize = 1;
pub const MAX_LEVEL: usize = 256;
pub const WORKING_SET_HINT: &str =
    "higher concurrency is not always faster; measure the complete workload";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcurrencyRequest {
    /// Per-origin adaptation within the guarded global ceiling.
    Guarded,
    /// Per-origin adaptation with a larger global ceiling.
    Auto,
    Fixed(usize),
}

impl ConcurrencyRequest {
    /// The level that is actually in force at the start of this run.
    pub fn starting_level(self) -> usize {
        match self {
            Self::Guarded => ylmcl_app::AdaptiveConfig::guarded().initial,
            Self::Auto => ylmcl_app::AdaptiveConfig::default().initial,
            Self::Fixed(level) => level,
        }
    }

    pub fn effective_label(self) -> String {
        match self {
            Self::Guarded => format!(
                "guarded (global ceiling {}; per-origin starts at {})",
                ylmcl_app::AdaptiveConfig::guarded().max,
                self.starting_level()
            ),
            Self::Auto => format!(
                "auto (global ceiling {}; per-origin starts at {})",
                ylmcl_app::AdaptiveConfig::default().max,
                self.starting_level()
            ),
            Self::Fixed(level) => format!("{level}"),
        }
    }
}

/// Parse the documented preset names and free-form integers.
pub fn parse_request(raw: &str) -> Result<ConcurrencyRequest, CliError> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("auto") {
        return Ok(ConcurrencyRequest::Auto);
    }
    let preset = match trimmed.to_ascii_lowercase().as_str() {
        "low" => Some(32),
        "balanced" => Some(64),
        "fast" => Some(DEFAULT_LEVEL),
        "max" => Some(MAX_LEVEL),
        _ => None,
    };
    if let Some(level) = preset {
        return Ok(ConcurrencyRequest::Fixed(level));
    }
    let level = trimmed.parse::<usize>().map_err(|_| {
        CliError::Args(format!(
            "concurrency expects 1..={MAX_LEVEL}, auto, or one of low/balanced/fast/max; got {raw}"
        ))
    })?;
    if !(MIN_LEVEL..=MAX_LEVEL).contains(&level) {
        return Err(CliError::Args(format!(
            "concurrency must be between {MIN_LEVEL} and {MAX_LEVEL}"
        )));
    }
    Ok(ConcurrencyRequest::Fixed(level))
}

#[derive(Debug)]
pub struct Config {
    pub concurrency: ConcurrencyRequest,
    pub download_source: DownloadSourceMode,
    pub path: Option<PathBuf>,
}

#[derive(Debug)]
pub struct ResolvedSource {
    pub mode: DownloadSourceMode,
    pub source: &'static str,
}

/// The explicit flag wins; otherwise the config file; otherwise auto, which
/// tries the official host first and the mirror only as a fallback.
pub fn resolve_source(flag: Option<DownloadSourceMode>, config: &Config) -> ResolvedSource {
    match flag {
        Some(mode) => ResolvedSource {
            mode,
            source: "command line",
        },
        None => ResolvedSource {
            mode: config.download_source,
            source: if config.path.is_some() {
                "configuration file"
            } else {
                "built-in default"
            },
        },
    }
}

#[derive(Debug)]
pub struct ResolvedConcurrency {
    pub request: ConcurrencyRequest,
    pub level: usize,
    pub source: &'static str,
}

/// The explicit flag wins; otherwise the config file; otherwise the default.
pub fn resolve(flag: Option<ConcurrencyRequest>, config: &Config) -> ResolvedConcurrency {
    match flag {
        Some(request) => ResolvedConcurrency {
            request,
            level: request.starting_level(),
            source: "command line",
        },
        None => ResolvedConcurrency {
            request: config.concurrency,
            level: config.concurrency.starting_level(),
            source: if config.path.is_some() {
                "configuration file"
            } else {
                "built-in default"
            },
        },
    }
}

pub fn default_config_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("YLMCL_CONFIG") {
        return Some(PathBuf::from(path));
    }
    std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name("ylmcl-cli.json"))
}

/// A file the user named explicitly must exist; silently ignoring a typo would
/// hide which level the run actually used.
pub fn load_explicit(path: &Path) -> Result<Config, CliError> {
    if !path.is_file() {
        return Err(CliError::Args(format!(
            "config {} does not exist",
            path.display()
        )));
    }
    load(Some(path))
}

pub fn load(path: Option<&Path>) -> Result<Config, CliError> {
    let Some(path) = path else {
        return Ok(Config {
            concurrency: ConcurrencyRequest::Guarded,
            download_source: DownloadSourceMode::Auto,
            path: None,
        });
    };
    if !path.is_file() {
        return Ok(Config {
            concurrency: ConcurrencyRequest::Guarded,
            download_source: DownloadSourceMode::Auto,
            path: None,
        });
    }
    let bytes = std::fs::read(path).map_err(|error| {
        CliError::Args(format!("cannot read config {}: {error}", path.display()))
    })?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|error| {
        CliError::Args(format!(
            "config {} is not valid json: {error}",
            path.display()
        ))
    })?;
    let object = value.as_object().ok_or_else(|| {
        CliError::Args(format!("config {} must be a json object", path.display()))
    })?;
    for key in object.keys() {
        if key != "concurrency" && key != "download_source" {
            return Err(CliError::Args(format!(
                "config {} has an unknown key {key:?}",
                path.display()
            )));
        }
    }
    let concurrency = match object.get("concurrency") {
        None => ConcurrencyRequest::Guarded,
        Some(Value::String(raw)) => parse_request(raw)?,
        Some(Value::Number(number)) => {
            let level = number
                .as_u64()
                .and_then(|value| usize::try_from(value).ok())
                .filter(|level| (MIN_LEVEL..=MAX_LEVEL).contains(level))
                .ok_or_else(|| {
                    CliError::Args(format!(
                        "config {} concurrency must be an integer between {MIN_LEVEL} and {MAX_LEVEL}",
                        path.display()
                    ))
                })?;
            ConcurrencyRequest::Fixed(level)
        }
        Some(_) => {
            return Err(CliError::Args(format!(
                "config {} concurrency must be a preset name, auto, or an integer",
                path.display()
            )))
        }
    };
    let download_source = match object.get("download_source") {
        None => DownloadSourceMode::Auto,
        Some(Value::String(raw)) => raw.parse::<DownloadSourceMode>().map_err(CliError::Args)?,
        Some(_) => {
            return Err(CliError::Args(format!(
                "config {} download_source must be auto, official, or bmclapi",
                path.display()
            )))
        }
    };
    Ok(Config {
        concurrency,
        download_source,
        path: Some(path.to_path_buf()),
    })
}

pub fn hint_if_far_from_sweet_spot(resolved: &ResolvedConcurrency) {
    let level = match resolved.request {
        ConcurrencyRequest::Guarded | ConcurrencyRequest::Auto => return,
        ConcurrencyRequest::Fixed(level) => level,
    };
    if !(64..=192).contains(&level) {
        eprintln!(
            "note: concurrency {level} is far from the measured sweet spot; {WORKING_SET_HINT}. \
             This only affects the current run; change the config file to persist it."
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_and_free_form_values_share_one_range() {
        assert_eq!(
            parse_request("fast").unwrap(),
            ConcurrencyRequest::Fixed(128)
        );
        assert_eq!(parse_request("1").unwrap(), ConcurrencyRequest::Fixed(1));
        assert_eq!(
            parse_request("256").unwrap(),
            ConcurrencyRequest::Fixed(256)
        );
        assert!(parse_request("257").is_err());
        assert!(parse_request("0").is_err());
        assert!(parse_request("nothing").is_err());
    }

    #[test]
    fn the_default_displays_the_shared_guarded_origin_policy() {
        assert_eq!(ConcurrencyRequest::Guarded.starting_level(), 16);
        assert_eq!(
            ConcurrencyRequest::Guarded.effective_label(),
            "guarded (global ceiling 128; per-origin starts at 16)"
        );
        assert_eq!(load(None).unwrap().concurrency, ConcurrencyRequest::Guarded);
    }

    #[test]
    fn auto_starts_at_the_fixed_default_and_may_climb() {
        assert_eq!(ConcurrencyRequest::Auto.starting_level(), 16);
        assert_eq!(
            ConcurrencyRequest::Auto.effective_label(),
            "auto (global ceiling 256; per-origin starts at 16)"
        );
    }

    #[test]
    fn explicit_flag_beats_the_file_and_the_file_beats_the_default() {
        let file = Config {
            concurrency: ConcurrencyRequest::Fixed(64),
            download_source: DownloadSourceMode::Bmclapi,
            path: Some(PathBuf::from("config.json")),
        };
        let resolved = resolve(Some(ConcurrencyRequest::Fixed(256)), &file);
        assert_eq!(resolved.level, 256);
        assert_eq!(resolved.source, "command line");
        let resolved = resolve(None, &file);
        assert_eq!(resolved.level, 64);
        assert_eq!(resolved.source, "configuration file");
        let empty = Config {
            concurrency: ConcurrencyRequest::Guarded,
            download_source: DownloadSourceMode::Auto,
            path: None,
        };
        let resolved = resolve(None, &empty);
        assert_eq!(resolved.level, ylmcl_app::AdaptiveConfig::guarded().initial);
        assert_eq!(resolved.request, ConcurrencyRequest::Guarded);
        assert_eq!(resolved.source, "built-in default");
    }

    #[test]
    fn the_download_source_follows_the_flag_then_the_file_then_auto() {
        let file = Config {
            concurrency: ConcurrencyRequest::Guarded,
            download_source: DownloadSourceMode::Official,
            path: Some(PathBuf::from("config.json")),
        };
        let resolved = resolve_source(Some(DownloadSourceMode::Bmclapi), &file);
        assert_eq!(resolved.mode, DownloadSourceMode::Bmclapi);
        assert_eq!(resolved.source, "command line");
        let resolved = resolve_source(None, &file);
        assert_eq!(resolved.mode, DownloadSourceMode::Official);
        assert_eq!(resolved.source, "configuration file");
        let empty = Config {
            concurrency: ConcurrencyRequest::Guarded,
            download_source: DownloadSourceMode::Auto,
            path: None,
        };
        let resolved = resolve_source(None, &empty);
        assert_eq!(resolved.mode, DownloadSourceMode::Auto);
        assert_eq!(resolved.source, "built-in default");
    }

    #[test]
    fn a_present_config_is_read_strictly() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("test-tmp")
            .join(format!("config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create");
        let path = root.join("ylmcl-cli.json");
        std::fs::write(&path, br#"{"concurrency":"balanced"}"#).expect("write");
        assert_eq!(
            load(Some(&path)).unwrap().concurrency,
            ConcurrencyRequest::Fixed(64)
        );
        std::fs::write(&path, br#"{"concurrency":300}"#).expect("write");
        assert!(load(Some(&path)).is_err());
        std::fs::write(&path, br#"{"concurrency":128,"typo":1}"#).expect("write");
        assert!(load(Some(&path)).is_err());
        std::fs::write(&path, br#"{"download_source":"bmclapi"}"#).expect("write");
        assert_eq!(
            load(Some(&path)).unwrap().download_source,
            DownloadSourceMode::Bmclapi
        );
        std::fs::write(&path, br#"{"download_source":"mirror"}"#).expect("write");
        assert!(load(Some(&path)).is_err());
        assert!(load_explicit(&root.join("missing.json")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
