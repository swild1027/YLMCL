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

    /// The one mapping from the settings vocabulary to the download engine.
    pub fn download_source_mode(self) -> ylmcl_download::DownloadSourceMode {
        match self.source_mode() {
            crate::SourceMode::Auto => ylmcl_download::DownloadSourceMode::Auto,
            crate::SourceMode::Official => ylmcl_download::DownloadSourceMode::Official,
            crate::SourceMode::Bmclapi => ylmcl_download::DownloadSourceMode::Bmclapi,
        }
    }
}

/// Three independent source policies. A change to one family never applies to
/// the other two.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSettings {
    /// Game files, libraries, assets and installer artifacts.
    #[serde(default)]
    pub file_downloads: SourcePreference,
    /// Version manifest, loader profile and version documents used to plan.
    #[serde(default)]
    pub version_list: SourcePreference,
    /// Community resources (Modrinth/CurseForge queries and file downloads).
    #[serde(default)]
    pub community_resources: SourcePreference,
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
pub struct DownloadSettings {
    /// Fixed, guarded or adaptive task concurrency. The existing 1..=256 range
    /// is the backend contract; the UI no longer caps at 64.
    #[serde(default)]
    pub concurrency: ConcurrencyLimit,
    #[serde(default)]
    pub speed_limit: SpeedLimit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_dir: Option<PathBuf>,
}

/// Which name a Mod title shows. This is a display mapping only: it never
/// changes a resource id, file name, dependency or enabled state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModNameStyle {
    /// Title shows the translated name, details show the file name.
    TranslatedThenFile,
    /// Title shows the file name, details show the translated name. This is
    /// the pre-M5 display, where only the stored file name was known.
    #[default]
    FileThenTranslated,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplaySettings {
    #[serde(default)]
    pub mod_name_style: ModNameStyle,
    /// Hide Quilt Mods in the loader display only. Mods are never removed and
    /// their dependencies are never changed.
    #[serde(default)]
    pub hide_quilt_mods: bool,
}

/// Release and snapshot game-update prompts are independent switches. Off by
/// default: the pre-M5 build showed neither.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameUpdatePrompts {
    #[serde(default)]
    pub release: bool,
    #[serde(default)]
    pub snapshot: bool,
}

/// Update prompts only check and notify; nothing downloads or replaces the
/// launcher.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherUpdatePolicy {
    #[default]
    Off,
    Notify,
}

/// Announcement display policy. Reading an announcement records a local
/// read mark; no remote script or HTML is executed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnouncementPolicy {
    #[default]
    Off,
    UnreadOnly,
    All,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuxiliarySettings {
    #[serde(default)]
    pub game_update_prompts: GameUpdatePrompts,
    /// First configuration of a new instance may set Chinese; existing
    /// instances and worlds are never rewritten.
    #[serde(default)]
    pub chinese_for_new_instances: bool,
    #[serde(default)]
    pub launcher_update: LauncherUpdatePolicy,
    #[serde(default)]
    pub announcements: AnnouncementPolicy,
}

/// The grouped settings persisted in `launcher.json` and returned with
/// `LauncherStateDto`. Groups stay separate so a transport can render or
/// update one family without inventing a second business owner.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherSettings {
    #[serde(default)]
    pub sources: SourceSettings,
    #[serde(default)]
    pub download: DownloadSettings,
    #[serde(default)]
    pub display: DisplaySettings,
    #[serde(default)]
    pub auxiliary: AuxiliarySettings,
}

/// Same fixed-concurrency guard as `start_install`, plus a positive byte rate
/// and no empty directory. Unset options are valid and keep old behaviour.
pub const CONCURRENCY_MIN: usize = 1;
pub const CONCURRENCY_MAX: usize = 256;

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

/// Replace the whole grouped settings document. Fields absent from the request
/// read as the old defaults, matching the additive wire rules.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetLauncherSettingsRequest {
    #[serde(default)]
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
                community_resources: SourcePreference::OfficialFirst,
            },
            download: DownloadSettings {
                concurrency: ConcurrencyLimit::Fixed { level: 64 },
                speed_limit: SpeedLimit::BytesPerSecond {
                    bytes_per_second: 8 * 1024 * 1024,
                },
                target_dir: Some(PathBuf::from("<workspace>/downloads")),
                cache_dir: Some(PathBuf::from("<workspace>/cache")),
            },
            display: DisplaySettings {
                mod_name_style: ModNameStyle::TranslatedThenFile,
                hide_quilt_mods: true,
            },
            auxiliary: AuxiliarySettings {
                game_update_prompts: GameUpdatePrompts {
                    release: true,
                    snapshot: false,
                },
                chinese_for_new_instances: true,
                launcher_update: LauncherUpdatePolicy::Notify,
                announcements: AnnouncementPolicy::UnreadOnly,
            },
        }
    }

    #[test]
    fn an_empty_document_keeps_the_pre_m5_defaults() {
        let settings: LauncherSettings = serde_json::from_value(json!({})).unwrap();
        assert_eq!(settings, LauncherSettings::default());
        assert_eq!(
            settings.sources.file_downloads,
            SourcePreference::OfficialFirst
        );
        assert_eq!(settings.download.concurrency, ConcurrencyLimit::Guarded);
        assert_eq!(settings.download.speed_limit, SpeedLimit::Unlimited);
        assert_eq!(settings.download.target_dir, None);
        assert_eq!(
            settings.display.mod_name_style,
            ModNameStyle::FileThenTranslated
        );
        assert!(!settings.display.hide_quilt_mods);
        assert!(!settings.auxiliary.game_update_prompts.release);
        assert!(!settings.auxiliary.game_update_prompts.snapshot);
        assert!(!settings.auxiliary.chinese_for_new_instances);
        assert_eq!(
            settings.auxiliary.launcher_update,
            LauncherUpdatePolicy::Off
        );
        assert_eq!(settings.auxiliary.announcements, AnnouncementPolicy::Off);
    }

    #[test]
    fn every_source_family_is_independent_on_the_wire() {
        let value = serde_json::to_value(sample_settings()).unwrap();
        assert_eq!(value["sources"]["file_downloads"], "mirror_first");
        assert_eq!(value["sources"]["version_list"], "official_only");
        assert_eq!(value["sources"]["community_resources"], "official_first");
    }

    #[test]
    fn the_grouped_settings_round_trip_through_serde() {
        let settings = sample_settings();
        let value = serde_json::to_value(&settings).unwrap();
        let reread: LauncherSettings = serde_json::from_value(value).unwrap();
        assert_eq!(reread, settings);
    }

    #[test]
    fn a_missing_group_reads_as_its_default_without_inventing_a_value() {
        let partial: LauncherSettings = serde_json::from_value(json!({
            "sources": {"file_downloads": "official_only"},
            "download": {"concurrency": {"fixed": {"level": 128}}}
        }))
        .unwrap();
        assert_eq!(
            partial.sources.file_downloads,
            SourcePreference::OfficialOnly
        );
        assert_eq!(
            partial.sources.version_list,
            SourcePreference::OfficialFirst
        );
        assert_eq!(
            partial.sources.community_resources,
            SourcePreference::OfficialFirst
        );
        assert_eq!(
            partial.download.concurrency,
            ConcurrencyLimit::Fixed { level: 128 }
        );
        assert_eq!(partial.auxiliary, AuxiliarySettings::default());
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
        assert_eq!(
            SourcePreference::OfficialFirst.download_source_mode(),
            ylmcl_download::DownloadSourceMode::Auto
        );
        assert_eq!(
            SourcePreference::MirrorFirst.download_source_mode(),
            ylmcl_download::DownloadSourceMode::Bmclapi
        );
        assert_eq!(
            SourcePreference::OfficialOnly.download_source_mode(),
            ylmcl_download::DownloadSourceMode::Official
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

    #[test]
    fn the_pre_m5_launcher_fixture_carries_no_settings_group() {
        let value = fixture("launcher-pre-m5.json");
        assert!(value.get("settings").is_none());
        let settings: LauncherSettings =
            serde_json::from_value(value.get("settings").cloned().unwrap_or_else(|| json!({})))
                .unwrap();
        assert_eq!(settings, LauncherSettings::default());
    }
}
