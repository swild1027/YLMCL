//! Launcher settings frozen for M5 (download, community and auxiliary display).
//!
//! These DTOs are additive to contract version 2: every field carries
//! `#[serde(default)]`, so an old document without them reads as the pre-M5
//! behaviour, and an old peer ignores the unknown groups. Nothing here changes
//! an existing command or field meaning; persistence belongs to `app`
//! (`launcher.json`), and the shell only mirrors the shapes.
//!
//! Scope is deliberate: no single "apply everything" switch and no setting
//! without a named consumer. File downloads, version-list metadata and
//! community resources each own an independent source preference, so changing
//! one never silently reorders the other two. Behavioural wiring (actually
//! choosing a mirror, enforcing a speed limit, switching directories) is the
//! M5-1/M5-2 step; this module only freezes the wire shape and old defaults.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{CommandError, ConcurrencyLimit};

/// A source preference for one independent resource family.
///
/// The wire strings are not the Mojang-only `auto/official/bmclapi` values:
/// community resources have their own mirror set, so the shared vocabulary
/// names the ordering instead of one concrete host. `app` maps file downloads
/// onto [`ylmcl_download::DownloadSourceMode`] in one place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourcePreference {
    /// Official first; a mirror is used only when the official path is slow or
    /// fails to produce valid bytes.
    #[default]
    OfficialFirst,
    /// Mirror first; the official host remains the fallback.
    MirrorFirst,
    /// Official hosts only; the mirror is never used.
    OfficialOnly,
}

impl SourcePreference {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OfficialFirst => "official_first",
            Self::MirrorFirst => "mirror_first",
            Self::OfficialOnly => "official_only",
        }
    }

    /// The legacy request vocabulary for this preference. The old CLI flag and
    /// `StartInstallRequest.source_mode` keep their names; this is the one
    /// place the frozen settings map onto them.
    pub fn source_mode(self) -> crate::SourceMode {
        match self {
            Self::OfficialFirst => crate::SourceMode::Auto,
            Self::MirrorFirst => crate::SourceMode::Bmclapi,
            Self::OfficialOnly => crate::SourceMode::Official,
        }
    }
}

/// Three independent source policies. A change to one family never applies to
/// the other two.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSettings {
    /// Game files, libraries, assets and installer artifacts.
    pub file_downloads: SourcePreference,
    /// Version manifest, loader profile and version documents used to plan.
    pub version_list: SourcePreference,
}

/// A task-level total byte rate. Off by default: the pre-M5 build had no
/// limiter, so an old document keeps its throughput.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeedLimit {
    #[default]
    Unlimited,
    BytesPerSecond {
        bytes_per_second: u64,
    },
}

/// Download control settings. `target_dir` and `cache_dir` are absent until the
/// user picks one; absent must keep the existing per-instance/cache behaviour.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadSettings {
    /// Fixed, guarded or adaptive task concurrency. The existing 1..=256 range
    /// is the backend contract; the UI no longer caps at 64.
    pub concurrency: ConcurrencyLimit,
    pub speed_limit: SpeedLimit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_dir: Option<PathBuf>,
}

/// The grouped settings persisted in `launcher.json` and returned with
/// `LauncherStateDto`. Groups stay separate so a transport can render or
/// update one family without inventing a second business owner.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LauncherSettings {
    pub sources: SourceSettings,
    pub download: DownloadSettings,
}

/// Same fixed-concurrency guard as `start_install`, plus a positive byte rate
/// and no empty directory. Unset options are valid and keep old behaviour.
pub const CONCURRENCY_MIN: usize = 1;
pub const CONCURRENCY_MAX: usize = 256;

/// Transferable machine preferences; deliberately excludes accounts, keys, executable paths and commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortableSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jvm_policy: Option<crate::JvmPolicy>,
    pub transfers: LauncherSettings,
    pub isolation: crate::IsolationPolicy,
    pub memory: Option<crate::MemorySetting>,
    pub window: crate::GameWindow,
    pub window_title: Option<String>,
    pub gc: Option<crate::GcSetting>,
}
impl Default for PortableSettings {
    fn default() -> Self {
        Self {
            jvm_policy: Some(Default::default()),
            transfers: Default::default(),
            isolation: Default::default(),
            memory: None,
            window: Default::default(),
            window_title: None,
            gc: None,
        }
    }
}
impl LauncherSettings {
    pub fn validate(&self) -> Result<(), CommandError> {
        if let ConcurrencyLimit::Fixed { level } = self.download.concurrency {
            if !(CONCURRENCY_MIN..=CONCURRENCY_MAX).contains(&level) {
                return Err(CommandError::invalid_argument(format!(
                    "concurrency must be between {CONCURRENCY_MIN} and {CONCURRENCY_MAX}, got {level}"
                )));
            }
        }
        if let SpeedLimit::BytesPerSecond { bytes_per_second } = self.download.speed_limit {
            if bytes_per_second == 0 {
                return Err(CommandError::invalid_argument(
                    "speed limit must be a positive byte rate; use unlimited instead of 0",
                ));
            }
        }
        for (name, path) in [
            ("target_dir", self.download.target_dir.as_ref()),
            ("cache_dir", self.download.cache_dir.as_ref()),
        ] {
            if let Some(path) = path {
                if path.as_os_str().is_empty() {
                    return Err(CommandError::invalid_argument(format!(
                        "{name} must not be empty"
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Replace the complete active launcher preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetLauncherSettingsRequest {
    pub settings: LauncherSettings,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;
    use serde_json::json;

    fn fixture(name: &str) -> serde_json::Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/m5")
            .join(name);
        serde_json::from_slice(&std::fs::read(&path).unwrap_or_else(|error| {
            panic!("read fixture {}: {error}", path.display());
        }))
        .unwrap()
    }

    fn sample_settings() -> LauncherSettings {
        LauncherSettings {
            sources: SourceSettings {
                file_downloads: SourcePreference::MirrorFirst,
                version_list: SourcePreference::OfficialOnly,
            },
            download: DownloadSettings {
                concurrency: ConcurrencyLimit::Fixed { level: 64 },
                speed_limit: SpeedLimit::BytesPerSecond {
                    bytes_per_second: 8 * 1024 * 1024,
                },
                target_dir: Some(PathBuf::from("<workspace>/downloads")),
                cache_dir: Some(PathBuf::from("<workspace>/cache")),
            },
        }
    }

    #[test]
    fn replacement_requires_the_complete_settings_payload() {
        for value in [json!({}), json!({"settings": {}})] {
            assert!(serde_json::from_value::<SetLauncherSettingsRequest>(value).is_err());
        }
    }

    #[test]
    fn every_source_family_is_independent_on_the_wire() {
        let value = serde_json::to_value(sample_settings()).unwrap();
        assert_eq!(value["sources"]["file_downloads"], "mirror_first");
        assert_eq!(value["sources"]["version_list"], "official_only");
    }

    #[test]
    fn the_grouped_settings_round_trip_through_serde() {
        let settings = sample_settings();
        let value = serde_json::to_value(&settings).unwrap();
        let reread: LauncherSettings = serde_json::from_value(value).unwrap();
        assert_eq!(reread, settings);
    }

    #[test]
    fn an_unknown_enum_string_is_rejected_instead_of_guessed() {
        let error = serde_json::from_value::<LauncherSettings>(json!({
            "sources": {"file_downloads": "fastest"}
        }))
        .unwrap_err();
        assert!(error.is_data(), "{error}");
    }

    #[test]
    fn the_old_source_mode_mapping_is_one_way_and_explicit() {
        assert_eq!(
            SourcePreference::OfficialFirst.source_mode(),
            crate::SourceMode::Auto
        );
        assert_eq!(
            SourcePreference::MirrorFirst.source_mode(),
            crate::SourceMode::Bmclapi
        );
        assert_eq!(
            SourcePreference::OfficialOnly.source_mode(),
            crate::SourceMode::Official
        );
    }

    #[test]
    fn invalid_values_are_rejected_with_a_stable_argument_code() {
        let mut settings = LauncherSettings::default();
        settings.download.concurrency = ConcurrencyLimit::Fixed { level: 0 };
        let error = settings.validate().unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("between 1 and 256"), "{error}");

        settings.download.concurrency = ConcurrencyLimit::Guarded;
        settings.download.speed_limit = SpeedLimit::BytesPerSecond {
            bytes_per_second: 0,
        };
        let error = settings.validate().unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("positive byte rate"), "{error}");

        settings.download.speed_limit = SpeedLimit::Unlimited;
        settings.download.target_dir = Some(PathBuf::new());
        let error = settings.validate().unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("target_dir"), "{error}");
    }

    #[test]
    fn the_frozen_fixtures_match_the_rust_defaults_and_full_sample() {
        assert_eq!(
            serde_json::to_value(LauncherSettings::default()).unwrap(),
            fixture("settings-defaults.json"),
            "the old-default fixture must stay in sync with the Rust defaults"
        );
        assert_eq!(
            serde_json::to_value(sample_settings()).unwrap(),
            fixture("settings-full.json"),
            "the full fixture must stay in sync with the frozen wire shape"
        );
    }
}
