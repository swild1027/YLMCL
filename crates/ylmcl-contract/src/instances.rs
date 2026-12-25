//! Instance and runtime-session payloads.
//!
//! These types are additive to contract version 1: no existing command, field
//! or wire string changed. They describe a persisted launcher instance (stable
//! identity, source, components, Java choice and offline identity) and an
//! owned game-process session. The shell and the CLI read the same shapes.
//!
//! Added in engineering round 21 (wire protocol version 1).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use ylmcl_core::IsolationPolicy;

use crate::settings::LauncherSettings;

/// The instance document schema this build writes and can read directly.
///
/// Greenfield: only this format is read; no launcher-history migration.
/// Unreadable documents are reported without modifying their files.
pub const INSTANCE_SCHEMA_VERSION: u32 = 1;

/// Where an instance's game files came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceSourceKind {
    #[default]
    Official,
    Local,
    ThirdParty,
}

impl std::fmt::Display for InstanceSourceKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Official => "official",
            Self::Local => "local",
            Self::ThirdParty => "third_party",
        })
    }
}

impl std::str::FromStr for InstanceSourceKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "official" => Ok(Self::Official),
            "local" => Ok(Self::Local),
            "third_party" | "third-party" => Ok(Self::ThirdParty),
            other => Err(format!(
                "instance source must be official, local, or third_party, not {other:?}"
            )),
        }
    }
}

/// A source record that survives restarts.
///
/// `id` names the concrete source (a manifest, a loader API, a local directory).
/// `adapter` names the resolver revision that produced it, so a future repair
/// can tell which interpretation was used without guessing from the version id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceSource {
    pub kind: InstanceSourceKind,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Default for InstanceSource {
    fn default() -> Self {
        Self {
            kind: InstanceSourceKind::Official,
            id: "mojang".to_string(),
            adapter: Some("mojang-version-manifest-v2".to_string()),
            note: None,
        }
    }
}

/// One installed component and the exact version that was resolved.
///
/// `game` is the base version; loaders and patches get their own ids instead of
/// overloading a global loader flag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceComponent {
    pub id: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// The user's Java choice. `major` is filled when it has been observed; a
/// missing major is an unknown, not an implicit match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceJava {
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major: Option<i32>,
}

/// An offline player identity: a display name plus the stable offline UUID the
/// game receives. It is not a Microsoft credential and never claims to be one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineIdentity {
    pub name: String,
    pub uuid: String,
}

/// Arguments of the `create_instance` use case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateInstanceRequest {
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<InstanceSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<i32>,
    /// Components beyond the base game, e.g. `fabric` at an exact loader
    /// version. The base `game` component is always derived from `version`;
    /// naming it here is rejected instead of being silently merged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<InstanceComponent>,
}

impl CreateInstanceRequest {
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
            source: None,
            java: None,
            player_name: None,
            memory_mb: None,
            components: Vec::new(),
        }
    }
}

/// One instance as recovered from its persisted document plus disk facts.
///
/// `id` is the stable identity; `name` is only a display label. The game
/// directory is derived from `id`, so renaming does not move files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_note: Option<String>,
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub game_dir: PathBuf,
    pub source: InstanceSource,
    pub components: Vec<InstanceComponent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<InstanceJava>,
    pub identity: OfflineIdentity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<i32>,
    /// The explicit isolation policy. `None` inherits the launcher default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation_policy: Option<IsolationPolicy>,
    /// The decision recorded by the last install, or an explicit policy
    /// resolved from available facts. `None` means the instance has not
    /// reached a decision yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_isolation: Option<bool>,
    #[serde(default)]
    pub install_revision: u64,
    /// True when the installed version marker exists on disk.
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub selected: bool,
    pub created_unix_ms: u64,
    pub updated_unix_ms: u64,
}

impl InstanceSummary {
    /// The base game version this instance resolves. Components use namespaced
    /// ids; the base game is always `game`.
    pub fn game_version(&self) -> Option<&str> {
        self.components
            .iter()
            .find(|component| component.id == "game")
            .map(|component| component.version.as_str())
    }
}

/// A record that needs attention. Listing leaves the source file unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceIssue {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListInstancesResponse {
    pub instances: Vec<InstanceSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<InstanceIssue>,
    /// The saved selection when its instance is present in this response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_instance_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameInstanceRequest {
    pub instance_id: String,
    pub name: String,
}

/// Replace the offline player identity associated with an instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateInstanceConfigRequest {
    pub instance_id: String,
    pub player_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectInstanceRequest {
    pub instance_id: String,
}

/// Declare (or clear) the one loader component of an instance.
///
/// This changes the desired composition and its source record; it does not
/// claim an install. The previous marker keeps launching until the new install
/// commits, so a failed upgrade leaves the old revision usable. `loader: None`
/// returns the instance to vanilla.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetInstanceLoaderRequest {
    pub instance_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<InstanceComponent>,
}

/// Import one local Modrinth `.mrpack` as a new managed instance.
///
/// The pack's declared loader and game version become the instance's
/// components; its managed files are downloaded and verified, and its
/// `overrides/` tree is copied as user-owned data. Import does not install the
/// game or write an install marker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportModpackRequest {
    pub path: PathBuf,
    /// Local import choice. A platform install can leave this unspecified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_repair_materials: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_from: Option<PackUpdateBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackRepairPreview {
    pub retained: bool,
    pub source_sha1: String,
    pub retained_bytes: u64,
    pub plan_token: String,
    pub missing: Vec<String>,
    pub unavailable: Vec<String>,
    pub changed: Vec<String>,
    pub same: usize,
    pub external_components: usize,
    pub reference_files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialExplanation {
    pub publication: String,
    pub number: u64,
    pub isolated: bool,
    pub documents: Vec<(String, String)>,
    pub total: usize,
    pub examples: Vec<String>,
    pub path: Option<String>,
    pub sha1: Option<String>,
    pub owned: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackUpdateBinding {
    /// Present only when the player confirmed carrying edits into the new copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addons: Option<PackAddonSelection>,
    pub instance_id: String,
    pub previous_source: String,
    pub candidate_sha1: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackUpdatePreview {
    pub merge_note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addon_offers: Vec<PackAddonOffer>,
    pub differences: Vec<ylmcl_core::environment::FileDifference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deferred: Vec<PackDeferredChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<PackMemberTransition>,
    pub merge_token: Option<String>,
    pub binding: PackUpdateBinding,
    pub previous_sha1: Option<String>,
    pub same_archive: bool,
    pub game: Option<String>,
    pub added: Vec<String>,
    pub absent: Vec<String>,
    pub same_path: usize,
    pub compared_paths: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackAddonSelection {
    pub offers: Vec<PackAddonOffer>,
    pub cover: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackAddonOffer {
    pub id: u64,
    pub name: String,
    pub witness: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackDeferredChange {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackMemberTransition {
    pub from: String,
    pub to: String,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformPackOrigin {
    pub source: crate::ResourceSource,
    pub project_id: String,
    pub version_id: String,
    pub file_id: String,
    pub archive_sha1: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackReserveEstimate {
    pub archive_bytes: u64,
    pub declared_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum PackImportUpdate {
    ResolvingSource,
    DownloadingArchive {
        name: String,
        downloaded: u64,
        total: Option<u64>,
    },
    ReadingManifest,
    ResolvingDependencies,
    FilesPlanned {
        extract_overrides: bool,
        files: usize,
        components: usize,
    },
    ExtractingOverrides,
    ProcessingFiles {
        completed: usize,
        total: usize,
    },
    DownloadingComponents {
        completed: usize,
        total: usize,
    },
    ExtractingComponents,
    InstallingResource,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadAction {
    Pause,
    Resume,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportModpackResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_notice: Option<String>,
    /// Only the categories of external settings that were deliberately left behind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_notice: Option<String>,
    pub instance: InstanceSummary,
    pub managed_files: usize,
    pub overrides: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<InstanceComponent>,
}

/// The durable launcher-level choice. Selection is separate from instance
/// documents so renaming or moving one instance cannot rewrite another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherStateDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_instance_id: Option<String>,
    /// The default isolation policy inherited by instances that do not name an
    /// explicit one. Changing it never rewrites or moves existing instances.
    #[serde(default)]
    pub isolation_policy: IsolationPolicy,
    /// M5 grouped settings. Additive: a document written before M5 has no
    /// `settings` key and reads as the pre-M5 defaults.
    #[serde(default)]
    pub settings: LauncherSettings,
}

/// Set one instance's explicit isolation policy, or `None` to inherit the
/// launcher default again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetInstanceIsolationRequest {
    pub instance_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<IsolationPolicy>,
}

/// Change the launcher-level default isolation policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetLauncherIsolationRequest {
    pub policy: IsolationPolicy,
}

/// The observable lifecycle of one game process.
///
/// `Lost` means this launcher no longer owns the session (for example after a
/// restart). It is not a claim that the process exited; `process_alive` carries
/// that separate observation when it could be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Started,
    Exited,
    Terminated,
    Lost,
}

impl SessionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Exited => "exited",
            Self::Terminated => "terminated",
            Self::Lost => "lost",
        }
    }
}

/// Why a session stopped. A natural exit is not a termination; a timeout is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionEndReason {
    NaturalExit,
    Timeout,
    LauncherLost,
}

impl SessionEndReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NaturalExit => "natural_exit",
            Self::Timeout => "timeout",
            Self::LauncherLost => "launcher_lost",
        }
    }
}

/// One runtime session, including its terminal facts after the process ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionReport {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    pub pid: u32,
    /// The launcher process that owned the session when it started.
    pub owner_pid: u32,
    pub state: SessionState,
    pub started_unix_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_unix_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<SessionEndReason>,
    /// A separate observation: is the game pid still alive? `None` means this
    /// build could not observe it, not that the process exited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_alive: Option<bool>,
    pub log_path: PathBuf,
    /// False for a session recovered from disk that this process does not own.
    #[serde(default)]
    pub owned_by_this_process: bool,
}

impl SessionReport {
    /// A lost supervisor is not proof of exit. An actual terminal receipt
    /// wins over a stale observation of the same numeric process id.
    pub fn observed_alive(&self) -> Option<bool> {
        match self.state {
            SessionState::Exited | SessionState::Terminated => Some(false),
            SessionState::Started | SessionState::Lost => self.process_alive,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListSessionsResponse {
    pub sessions: Vec<SessionReport>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<InstanceIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchObservation {
    pub stage: crate::LaunchStage,
    pub at_unix_ms: u64,
}

/// One launch intent. Its process, if created, keeps its own session report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchAttempt {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observations: Vec<LaunchObservation>,
    /// Local comparison keys only, never full command lines or credentials.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub environment: std::collections::BTreeMap<String, String>,
    pub id: String,
    pub instance_id: String,
    pub started_unix_ms: u64,
    pub finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_name: Option<String>,
    pub java_task_id: Option<String>,
    pub session_id: Option<String>,
    pub error: Option<crate::CommandError>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub memory_only: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_summary_round_trips_and_keeps_the_game_component() {
        let summary = InstanceSummary {
            play_note: None,
            schema_version: INSTANCE_SCHEMA_VERSION,
            id: "i-0123456789abcdef".to_string(),
            name: "My Build".to_string(),
            game_dir: PathBuf::from("C:/data/instances/i-0123456789abcdef/game"),
            source: InstanceSource::default(),
            components: vec![InstanceComponent {
                id: "game".to_string(),
                version: "1.20.1".to_string(),
                source: Some("official".to_string()),
            }],
            java: Some(InstanceJava {
                path: PathBuf::from("C:/jdk/bin/java.exe"),
                major: Some(17),
            }),
            identity: OfflineIdentity {
                name: "Alex".to_string(),
                uuid: "00000000-0000-3000-8000-000000000000".to_string(),
            },
            memory_mb: Some(4096),
            isolation_policy: None,
            effective_isolation: None,
            install_revision: 2,
            installed: true,
            selected: true,
            created_unix_ms: 1,
            updated_unix_ms: 2,
        };
        let text = serde_json::to_string(&summary).expect("serialize");
        let back: InstanceSummary = serde_json::from_str(&text).expect("round trip");
        assert_eq!(back, summary);
        assert_eq!(back.game_version(), Some("1.20.1"));
    }

    #[test]
    fn a_session_report_round_trips_every_terminal_fact() {
        let report = SessionReport {
            session_id: "s-1".to_string(),
            instance_id: Some("i-1".to_string()),
            pid: 4242,
            owner_pid: 100,
            state: SessionState::Terminated,
            started_unix_ms: 10,
            ended_unix_ms: Some(20),
            exit_code: None,
            reason: Some(SessionEndReason::Timeout),
            process_alive: Some(false),
            log_path: PathBuf::from("C:/data/instances/i-1/logs/s-1.log"),
            owned_by_this_process: true,
        };
        let text = serde_json::to_string(&report).expect("serialize");
        assert!(text.contains(r#""state":"terminated""#), "{text}");
        assert!(text.contains(r#""reason":"timeout""#), "{text}");
        let back: SessionReport = serde_json::from_str(&text).expect("round trip");
        assert_eq!(back, report);
    }

    #[test]
    fn a_minimal_session_report_omits_unknown_optional_facts() {
        let report = SessionReport {
            session_id: "s-1".to_string(),
            instance_id: None,
            pid: 1,
            owner_pid: 2,
            state: SessionState::Lost,
            started_unix_ms: 10,
            ended_unix_ms: None,
            exit_code: None,
            reason: Some(SessionEndReason::LauncherLost),
            process_alive: None,
            log_path: PathBuf::from("s.log"),
            owned_by_this_process: false,
        };
        let text = serde_json::to_string(&report).expect("serialize");
        for absent in ["instance_id", "ended_unix_ms", "exit_code", "process_alive"] {
            assert!(!text.contains(absent), "{absent} must be omitted: {text}");
        }
    }

    #[test]
    fn the_source_kind_has_one_text_form() {
        for (value, kind) in [
            ("official", InstanceSourceKind::Official),
            ("local", InstanceSourceKind::Local),
            ("third_party", InstanceSourceKind::ThirdParty),
        ] {
            assert_eq!(value.parse::<InstanceSourceKind>().unwrap(), kind);
            assert_eq!(kind.to_string(), value);
        }
        assert!("ftp".parse::<InstanceSourceKind>().is_err());
    }

    #[test]
    fn a_create_request_without_components_still_parses() {
        let old = serde_json::json!({ "name": "Vanilla", "version": "1.20.1" });
        let request: CreateInstanceRequest =
            serde_json::from_value(old).expect("the pre-component request must parse");
        assert!(request.components.is_empty());
        let text = serde_json::to_string(&CreateInstanceRequest::new("Vanilla", "1.20.1")).unwrap();
        assert!(!text.contains("components"), "{text}");
    }

    #[test]
    fn a_create_request_keeps_the_exact_loader_component() {
        let request = CreateInstanceRequest {
            name: "Fabric".to_string(),
            version: "1.20.1".to_string(),
            source: None,
            java: None,
            player_name: None,
            memory_mb: None,
            components: vec![InstanceComponent {
                id: "fabric".to_string(),
                version: "0.20.1".to_string(),
                source: Some("fabric-meta".to_string()),
            }],
        };
        let text = serde_json::to_string(&request).expect("serialize");
        let back: CreateInstanceRequest = serde_json::from_str(&text).expect("round trip");
        assert_eq!(back, request);
        assert_eq!(back.components[0].version, "0.20.1");
    }
}
