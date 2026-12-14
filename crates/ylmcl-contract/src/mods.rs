//! Local Mod files, their metadata and the basic version export.
//!
//! A row is one JAR in the instance's writable `mods/` directory.
//! Managed rows carry their receipt; player-dropped
//! files stay local rows. Listing never claims a source it cannot prove, and an
//! update check only matches source-confirmed receipts.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{CommandError, ResourceChecksum, VersionPoolIssue};

pub const MODS_LIST_COMMAND: &str = "list_local_mods";
pub const MODS_SET_ENABLED_COMMAND: &str = "set_local_mod_enabled";
pub const MODS_REMOVE_COMMAND: &str = "remove_local_mod";
pub const MODS_INSTALL_FILE_COMMAND: &str = "install_local_mod";
pub const MODS_CHECK_UPDATES_COMMAND: &str = "check_local_mod_updates";
pub const MODS_APPLY_UPDATE_COMMAND: &str = "apply_local_mod_update";
pub const VERSION_EXPORT_ZIP_COMMAND: &str = "export_version_zip";
pub const VERSION_EXPORT_LAUNCH_SCRIPT_COMMAND: &str = "export_version_launch_script";

/// Where the row's name/version came from. `FileName` means no readable
/// metadata was found; it is not an error by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModMetadataSource {
    FabricModJson,
    QuiltModJson,
    ModsToml,
    McmodInfo,
    FileName,
}

impl ModMetadataSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FabricModJson => "fabric_mod_json",
            Self::QuiltModJson => "quilt_mod_json",
            Self::ModsToml => "mods_toml",
            Self::McmodInfo => "mcmod_info",
            Self::FileName => "file_name",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModIssueCode {
    /// The JAR could not be read as a ZIP container.
    UnreadableJar,
    /// A metadata entry exists but could not be parsed.
    MetadataUnreadable,
    /// A receipt refers to a file that is no longer on disk.
    ReceiptFileMissing,
}

impl ModIssueCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnreadableJar => "unreadable_jar",
            Self::MetadataUnreadable => "metadata_unreadable",
            Self::ReceiptFileMissing => "receipt_file_missing",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModIssue {
    pub code: ModIssueCode,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalModMetadata {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mod_ids: Vec<String>,
    /// Every Mod id the JAR declares, including nested Fabric jars or multiple
    /// Forge/NeoForge `[[mods]]` blocks. `mod_ids` keeps the row's primary ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contained_mods: Vec<String>,
    pub source: ModMetadataSource,
    /// The primary Fabric manifest explicitly declares environment = client.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub client_only: bool,
}

impl LocalModMetadata {
    pub fn from_file_name(file_name: &str) -> Self {
        let name = file_name
            .strip_suffix(".jar")
            .unwrap_or(file_name)
            .to_string();
        Self {
            name,
            version: None,
            description: None,
            icon_digest: None,
            authors: Vec::new(),
            mod_ids: Vec::new(),
            contained_mods: Vec::new(),
            source: ModMetadataSource::FileName,
            client_only: false,
        }
    }
}

/// One actionable row. `row_id` is an opaque key the shell returns verbatim;
/// the backend resolves the real file again instead of trusting a path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalModRow {
    pub row_id: String,
    /// The active file name, without a trailing `.disabled`.
    pub file_name: String,
    /// Relative to the instance game root, e.g. `mods/example.jar`. This is the
    /// normalized active identity, not necessarily the on-disk name.
    pub relative_path: String,
    /// The actual file on disk (with `.disabled` when the row is disabled), so
    /// a shell can open/locate the exact file without reconstructing paths.
    pub disk_path: PathBuf,
    pub enabled: bool,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
    pub metadata: LocalModMetadata,
    /// True when this launcher wrote the file and can prove its source.
    pub managed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_icon_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<ModIssue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependency_warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListLocalModsRequest {
    pub instance_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListLocalModsResponse {
    pub instance_id: String,
    /// The real writable `mods/` directory this build read.
    pub mods_dir: PathBuf,
    pub rows: Vec<LocalModRow>,
    /// Unreadable receipts or directories, kept instead of dropped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<VersionPoolIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetLocalModEnabledRequest {
    pub instance_id: String,
    pub row_id: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalModRemovePreview {
    #[serde(default)]
    pub dependency_warnings: Vec<String>,
    pub disk_path: PathBuf,
    pub size_bytes: u64,
    pub confirmation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveLocalModRequest {
    pub instance_id: String,
    pub row_id: String,
    #[serde(default)]
    pub confirmation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveLocalModResponse {
    pub instance_id: String,
    pub row_id: String,
    pub relative_path: String,
    /// True only when this call actually removed the file. A file whose bytes
    /// no longer match its receipt is kept and reported as an error instead.
    pub removed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependency_warnings: Vec<String>,
}

/// Copy one local JAR into the instance's writable `mods/` directory. This does
/// not create a managed receipt: the source is the player's own file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallLocalModRequest {
    pub instance_id: String,
    pub path: PathBuf,
    /// Replace a same-named file only when the caller explicitly asks.
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModUpdateState {
    UpToDate,
    UpdateAvailable,
    /// The source has no file for this exact game version and loader.
    NoCompatibleRelease,
    /// The row has no source-confirmed receipt; local management only.
    SourceUnknown,
    CheckFailed,
}

impl ModUpdateState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UpToDate => "up_to_date",
            Self::UpdateAvailable => "update_available",
            Self::NoCompatibleRelease => "no_compatible_release",
            Self::SourceUnknown => "source_unknown",
            Self::CheckFailed => "check_failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModUpdateCandidate {
    pub file_id: String,
    /// The source release/version identity for this file; the apply request
    /// must carry it instead of the currently installed row's version id.
    pub version_id: String,
    pub version_number: String,
    pub file_name: String,
    pub downloads: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum: Option<ResourceChecksum>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModUpdateRow {
    pub row_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_file_id: Option<String>,
    pub state: ModUpdateState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<ModUpdateCandidate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckModUpdatesRequest {
    pub instance_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckModUpdatesResponse {
    pub instance_id: String,
    pub rows: Vec<ModUpdateRow>,
    /// Rows without a verified source; they stay local-only and are not errors.
    pub unverified_rows: usize,
}

/// Basic version export. The archive never contains worlds, saves, logs or the
/// launcher's own state; it carries the version manifest, enabled Mods and the
/// `config/` tree the plan lists as necessary configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportVersionZipRequest {
    pub instance_id: String,
    pub target_path: PathBuf,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportVersionZipResponse {
    pub instance_id: String,
    pub path: PathBuf,
    pub entries: usize,
    pub bytes: u64,
    /// Entries deliberately left out, with the reason (for the player's view).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
}

pub const EXPORT_MANIFEST_ENTRY: &str = "ylmcl-export.json";
pub const EXPORT_TOTAL_LIMIT_BYTES: u64 = 512 * 1024 * 1024;
pub const EXPORT_ENTRY_LIMIT: usize = 4096;

/// Windows launch script for one installed version. The script calls the
/// installed native launcher with the instance id and the launcher's data
/// directory; the backend derives both, so the shell only chooses where to
/// save the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportVersionLaunchScriptRequest {
    pub instance_id: String,
    pub target_path: PathBuf,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportVersionLaunchScriptResponse {
    pub target_path: PathBuf,
}

/// Apply one confirmed update to an existing row. The wire freezes what the
/// shell selected; the backend re-resolves the exact file and verifies its
/// declared sha1 before touching the installed copy. The replacement
/// transaction itself belongs to the target-owner slice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModUpdateApplyRequest {
    /// Installed file ID and SHA-1 at confirmation. Absent on legacy task records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmed_from: Option<(String, String)>,
    pub instance_id: String,
    pub row_id: String,
    pub source_id: String,
    pub project_id: String,
    pub version_id: String,
    pub file_id: String,
    /// The candidate checksum shown by the update check; a source that now
    /// serves different bytes is refused before any replacement.
    pub expected_sha1: String,
    pub file_name: String,
}

impl ModUpdateApplyRequest {
    pub fn validate(&self) -> Result<(), CommandError> {
        for (name, value) in [
            ("instance_id", self.instance_id.as_str()),
            ("row_id", self.row_id.as_str()),
            ("source_id", self.source_id.as_str()),
            ("project_id", self.project_id.as_str()),
            ("version_id", self.version_id.as_str()),
            ("file_id", self.file_id.as_str()),
            ("file_name", self.file_name.as_str()),
        ] {
            if value.trim().is_empty() {
                return Err(CommandError::invalid_argument(format!(
                    "{name} must not be empty"
                )));
            }
        }
        let sha1 = self.expected_sha1.trim();
        if sha1.len() != 40 || !sha1.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(CommandError::invalid_argument(
                "expected_sha1 must be 40 hexadecimal characters",
            ));
        }
        if self.file_name.contains(['/', '\\', ':'])
            || matches!(self.file_name.as_str(), "." | "..")
        {
            return Err(CommandError::invalid_argument(
                "file_name must be one plain file name",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModUpdateApplyResponse {
    pub instance_id: String,
    /// The row as it exists after the replacement.
    pub row: LocalModRow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_sha1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_file_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_apply_request_binds_the_row_source_file_and_checksum() {
        let mut request = ModUpdateApplyRequest {
            confirmed_from: None,
            instance_id: "i-1".into(),
            row_id: "row-1".into(),
            source_id: "modrinth-v2".into(),
            project_id: "p".into(),
            version_id: "v".into(),
            file_id: "f".into(),
            expected_sha1: "0".repeat(40),
            file_name: "example.jar".into(),
        };
        request.validate().unwrap();
        request.expected_sha1 = "xyz".into();
        assert!(request.validate().is_err());
        request.expected_sha1 = "0".repeat(40);
        request.file_name = "../escape.jar".into();
        assert!(request.validate().is_err());
        request.file_name = "example.jar".into();
        request.row_id.clear();
        assert!(request.validate().is_err());
    }

    #[test]
    fn a_row_round_trips_and_keeps_unknown_fields_strict() {
        let row = LocalModRow {
            row_id: "row-1".to_string(),
            file_name: "example.jar".to_string(),
            relative_path: "mods/example.jar".to_string(),
            disk_path: PathBuf::from("C:/game/mods/example.jar"),
            enabled: true,
            size_bytes: 1024,
            sha1: None,
            metadata: LocalModMetadata::from_file_name("example.jar"),
            managed: false,
            project_icon_url: None,
            receipt_id: None,
            source_id: None,
            project_id: None,
            version_id: None,
            file_id: None,
            issues: Vec::new(),
            dependency_warnings: Vec::new(),
        };
        let value = serde_json::to_value(&row).unwrap();
        assert_eq!(value["metadata"]["source"], "file_name");
        let reread: LocalModRow = serde_json::from_value(value).unwrap();
        assert_eq!(reread, row);

        let error = serde_json::from_value::<ModUpdateState>(json!("unknown")).unwrap_err();
        assert!(error.is_data(), "{error}");
    }

    #[test]
    fn a_file_name_metadata_fallback_never_invents_a_version() {
        let metadata = LocalModMetadata::from_file_name("example-mod-1.2.3.jar");
        assert_eq!(metadata.name, "example-mod-1.2.3");
        assert_eq!(metadata.version, None);
        assert_eq!(metadata.source, ModMetadataSource::FileName);
    }

    #[test]
    fn the_launch_script_wire_round_trips_with_missing_overwrite_defaulted() {
        assert_eq!(
            VERSION_EXPORT_LAUNCH_SCRIPT_COMMAND,
            "export_version_launch_script"
        );
        let request = ExportVersionLaunchScriptRequest {
            instance_id: "i-1".to_string(),
            target_path: PathBuf::from("C:/scripts/launch me.cmd"),
            overwrite: true,
        };
        let value = serde_json::to_value(&request).unwrap();
        assert_eq!(value["instance_id"], "i-1");
        assert_eq!(value["target_path"], "C:/scripts/launch me.cmd");
        assert_eq!(value["overwrite"], true);
        let reread: ExportVersionLaunchScriptRequest = serde_json::from_value(value).unwrap();
        assert_eq!(reread, request);

        let minimal: ExportVersionLaunchScriptRequest = serde_json::from_value(json!({
            "instance_id": "i-1",
            "target_path": "C:/scripts/launch.cmd"
        }))
        .unwrap();
        assert!(!minimal.overwrite, "a missing overwrite keeps the file");

        let response = ExportVersionLaunchScriptResponse {
            target_path: PathBuf::from("C:/scripts/launch.cmd"),
        };
        let value = serde_json::to_value(&response).unwrap();
        assert_eq!(value["target_path"], "C:/scripts/launch.cmd");
        let reread: ExportVersionLaunchScriptResponse = serde_json::from_value(value).unwrap();
        assert_eq!(reread, response);
    }
}
