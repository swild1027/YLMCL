//! Command payloads for the shell/backend contract.
//!
//! Every type here is plain Rust + serde: no Tauri type appears in this crate,
//! so the future shell, the CLI, and the tests all share one wire shape.
//!
//! # DTOs are defined, not implemented
//!
//! Defining a request or a response type does not mean an application service
//! can execute it yet. There is deliberately no function here that fabricates a
//! job id, a status snapshot, or a fake success: the shell must not be able to
//! start a pretend install just because the shape exists. Wiring these DTOs to
//! a real job service is a separate step, and until then the types are only a
//! contract.
//!
//! # Versioning rules
//!
//! [`CONTRACT_VERSION`] covers both the event stream and these command shapes.
//!
//! * Adding an optional field is compatible: it must carry `#[serde(default)]`,
//!   and new peers must keep it `None` when talking to an old peer so no
//!   required data is invented. Unknown fields are ignored by serde, so an old
//!   peer also tolerates a new optional field it does not know about.
//! * Removing a field, renaming it, changing its type, or changing its meaning
//!   is breaking. Bump [`CONTRACT_VERSION`] and reject peers outside
//!   `MIN_CONTRACT_VERSION..=CONTRACT_VERSION` with [`check_peer_version`].
//! * Adding an enum variant is breaking too: an old peer cannot name it. Keep
//!   the wire strings stable and bump the version instead.
//! * A missing required field, a field of the wrong type, and an unknown enum
//!   string are all deserialization errors. Never `#[serde(default)]` a
//!   field that is part of the command's meaning.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CommandError, ErrorCode, JobStatus, VersionSummary, CONTRACT_VERSION};

/// Oldest contract version this build can still read.
pub const MIN_CONTRACT_VERSION: u32 = 1;

/// The optional field a future handshake may carry the peer version in.
pub const CONTRACT_VERSION_FIELD: &str = "contract_version";

/// Whether a peer's contract version can be served by this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compatibility {
    Compatible,
    PeerTooNew,
    PeerTooOld,
}

/// Classify a peer version against `MIN_CONTRACT_VERSION..=CONTRACT_VERSION`.
pub fn compatibility(peer: u32) -> Compatibility {
    if peer > CONTRACT_VERSION {
        Compatibility::PeerTooNew
    } else if peer < MIN_CONTRACT_VERSION {
        Compatibility::PeerTooOld
    } else {
        Compatibility::Compatible
    }
}

/// Reject a peer whose version this build cannot speak, before any command is
/// interpreted. A version mismatch is an argument error, not an install error:
/// nothing has been started and nothing needs cleanup.
pub fn check_peer_version(peer: u32) -> Result<(), CommandError> {
    match compatibility(peer) {
        Compatibility::Compatible => Ok(()),
        Compatibility::PeerTooNew => Err(CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "peer contract version {peer} is newer than this build's {CONTRACT_VERSION}; \
                 update the shell instead of guessing at the new shape"
            ),
        )),
        Compatibility::PeerTooOld => Err(CommandError::new(
            ErrorCode::InvalidArgument,
            format!(
                "peer contract version {peer} is older than the minimum supported version \
                 {MIN_CONTRACT_VERSION}"
            ),
        )),
    }
}

/// Where a download may come from. `None` on a request means "the config file
/// or the built-in auto default decides".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceMode {
    Auto,
    Official,
    Bmclapi,
}

impl std::fmt::Display for SourceMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Auto => "auto",
            Self::Official => "official",
            Self::Bmclapi => "bmclapi",
        };
        f.write_str(name)
    }
}

impl std::str::FromStr for SourceMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "official" => Ok(Self::Official),
            "bmclapi" => Ok(Self::Bmclapi),
            other => Err(format!(
                "download source must be auto, official, or bmclapi, not {other:?}"
            )),
        }
    }
}

/// An explicit concurrency guardrail request. `Guarded` starts at its ceiling
/// and may only go down; `Auto` may climb to its profile maximum.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConcurrencyLimit {
    Auto,
    /// The pre-M5 launcher default: a guardrail profile that starts high and
    /// only steps down on failures.
    #[default]
    Guarded,
    Fixed {
        level: usize,
    },
}

/// Arguments of the `start_install` command.
///
/// Added in engineering round 21 (wire protocol version 1) the request may name a persisted instance. When
/// `instance_id` is set, the instance's own directory and game version decide
/// where and what is installed; a conflicting `game_dir` or `version` is
/// rejected instead of being silently overridden.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartInstallRequest {
    pub version: String,
    pub game_dir: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<ConcurrencyLimit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_mode: Option<SourceMode>,
    /// Added in engineering round 21 (wire protocol version 1). Additive: older peers never see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    /// Added for installer-backed loaders (Forge/NeoForge). An explicit Java
    /// for the external installer. It is never derived from the game version;
    /// absent means the service's configured candidates are used, and their
    /// absence is an error rather than a guess.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installer_java: Option<PathBuf>,
    /// Added for installer-backed loaders. An explicitly trusted SHA-1 for
    /// this installer jar, used only when the source host cannot serve its
    /// `.sha1` sidecar. It still verifies the downloaded bytes; it never
    /// disables verification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installer_sha1: Option<String>,
}

impl StartInstallRequest {
    pub fn new(version: impl Into<String>, game_dir: impl Into<PathBuf>) -> Self {
        Self {
            version: version.into(),
            game_dir: game_dir.into(),
            cache: None,
            concurrency: None,
            source_mode: None,
            instance_id: None,
            installer_java: None,
            installer_sha1: None,
        }
    }
}

/// The one thing a successful `start_install` returns: the id of the job
/// whose events the shell will receive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartInstallResponse {
    pub job_id: String,
}

/// `cancel` acknowledges that the request reached a job. `cancelled` is false
/// when committing has started or the job has already ended; false alone does
/// not distinguish those cases. Query status; do not fabricate a terminal outcome;
/// no terminal event is fabricated in that case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelResponse {
    pub job_id: String,
    pub cancelled: bool,
}

/// A request to start an installed version once.
///
/// This is not an install job: the call returns after the process is spawned
/// (or, with `wait`, after it exits). A spawned process is only "started"; the
/// report never claims the game reached its title screen.
///
/// Added in engineering round 21 (wire protocol version 1) the request may name a persisted instance. The
/// instance supplies the game directory, base version, Java choice and offline
/// identity; a conflicting request field is rejected, not silently replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchRequest {
    pub version: String,
    pub game_dir: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<i32>,
    #[serde(default)]
    pub wait: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// Added in engineering round 21 (wire protocol version 1). Additive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    /// The selected Microsoft account to launch as. Since contract version 2.
    /// None keeps the legacy offline identity; an unknown or signed-out id is
    /// an error, never a silent fallback to offline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
}

impl LaunchRequest {
    pub fn new(version: impl Into<String>, game_dir: impl Into<PathBuf>) -> Self {
        Self {
            version: version.into(),
            game_dir: game_dir.into(),
            java: None,
            player_name: None,
            memory_mb: None,
            wait: false,
            timeout_ms: None,
            instance_id: None,
            account_id: None,
        }
    }

    /// A launch request whose target is a persisted instance instead of a
    /// caller-supplied game directory.
    pub fn for_instance(instance_id: impl Into<String>) -> Self {
        Self {
            version: String::new(),
            game_dir: PathBuf::new(),
            java: None,
            player_name: None,
            memory_mb: None,
            wait: false,
            timeout_ms: None,
            instance_id: Some(instance_id.into()),
            account_id: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JavaCandidate {
    pub path: PathBuf,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major: Option<i32>,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchState {
    ProcessStarted,
    Exited,
}

impl LaunchState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProcessStarted => "process_started",
            Self::Exited => "exited",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchReport {
    pub version: String,
    pub game_dir: PathBuf,
    pub java: PathBuf,
    pub java_major: i32,
    pub java_source: String,
    pub main_class: String,
    pub classpath_entries: usize,
    pub pid: u32,
    pub state: LaunchState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub timed_out: bool,
    pub elapsed_ms: u64,
    pub candidates: Vec<JavaCandidate>,
    /// The owned runtime session that now tracks this process. Engineering round
    /// 21 addition; optional within wire protocol version 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The persisted instance this launch belongs to, when it was not an
    /// ad-hoc game directory. Added in engineering round 21 (wire protocol version 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    /// Where this session's stdout/stderr was written. Engineering round
    /// 21 addition; optional within wire protocol version 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_path: Option<PathBuf>,
}

/// Coarse progress for a status snapshot; detailed progress stays on the event
/// stream. Both counters are optional-safe: a total of `None` means unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobProgress {
    pub completed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

/// The work currently visible in an install job, independent of sampled events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallActivity {
    pub paused: bool,
    pub can_pause: bool,
    pub title: String,
    pub phase: String,
    pub reached_phases: Vec<String>,
    pub loader_progress: Option<JobProgress>,
    pub file_groups: Vec<InstallFileGroup>,
    pub files_in_progress: usize,
    pub current_files: Vec<InstallActivityFile>,
    pub network_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallFileGroup {
    pub role: String,
    pub total: usize,
    pub completed: usize,
    pub in_progress: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallActivityFile {
    pub name: String,
    pub role: String,
}

/// One file that failed inside a job, recorded by the terminating snapshot.
///
/// Since contract version 20, additive: it travels in the new
/// `failed_files` field of `JobStatusSnapshot`. The install may still have
/// committed the other files, so a file failure here is not by itself the
/// reason the job ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedFile {
    /// The absolute target the install tried to write, exactly as the event
    /// stream reported it.
    pub path: String,
    /// The orchestrator's message for this file, unedited.
    pub message: String,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// A pollable view of one job. The event stream remains the primary channel;
/// this snapshot exists so a reconnecting shell can recover state without
/// replaying every event.
///
/// Since contract version 20 the snapshot also answers the four facts a
/// reconnecting shell used to have to reconstruct from the stream: the
/// terminal `outcome` (the same object the last channel message carries),
/// the `failed_files` list, how many failures did not fit in it, and the
/// `reason` the job stopped for. All four are additive: no field or wire
/// string changed name, and every one is omitted while it is empty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobStatusSnapshot {
    pub job_id: String,
    pub state: JobStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<InstallActivity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<JobProgress>,
    /// Structured failure; absent while running and on a successful commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<CommandError>,
    /// The terminal outcome, the same object the last channel message carries.
    /// `None` while the job runs. Since contract version 20.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<JobOutcomeDto>,
    /// Every file failure this job recorded, oldest first, capped at 64. A job
    /// that committed can still have skipped a file, so the list is not by
    /// itself a failure verdict; `outcome` is. Since contract version 20.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed_files: Vec<FailedFile>,
    /// How many file failures did not fit into `failed_files`. Since contract
    /// version 20.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub failed_files_dropped: u64,
    /// Why the job stopped, when that is more specific than `state`: the
    /// cancelling request, or the orchestrator's failure message. Since
    /// contract version 20.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// One message on a desktop job channel.
///
/// Since contract version 20. This is an additive type: no existing command,
/// field, or wire string changed, and an older peer that never subscribes to a
/// job channel never sees it. The `event` payload of `Progress` is the same
/// object the CLI prints for `--json` (see `event_to_json`), so both transports
/// describe an install with one vocabulary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobEventDto {
    /// One install event for this job. Bounded sampling: a shell must not
    /// assume it sees every file.
    Progress { job_id: String, event: Value },
    /// How many progress events were dropped before the next `Progress` (or
    /// since the previous report). Coarse progress in `JobStatusSnapshot` is
    /// never dropped, so a shell can always fall back to it.
    ProgressDropped { job_id: String, dropped: u64 },
    /// Always the last message for a job.
    Finished {
        job_id: String,
        outcome: JobOutcomeDto,
    },
}

/// The terminal outcome of a job, as one tagged object.
///
/// Since contract version 20, additive: `succeeded` carries the same object
/// `outcome_to_json` builds for the CLI, `failed` carries the same
/// `CommandError` the other commands return.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum JobOutcomeDto {
    Succeeded { outcome: Value },
    Cancelled,
    Failed { error: CommandError },
}

/// The lifecycle states of one Microsoft device-code authorization attempt.
///
/// Since contract version 2. The attempt owns exactly one terminal state; a
/// late response from a cancelled or expired attempt cannot move it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthState {
    /// The user code is shown and the service is polling the token endpoint.
    WaitingForUser,
    /// The Microsoft token arrived; Xbox Live / XSTS / Minecraft are next.
    Verifying,
    Succeeded,
    /// The account or the user refused; nothing is retried automatically.
    Rejected,
    Failed,
    /// The device code died before the user finished.
    Expired,
    Cancelled,
}

impl AuthState {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Rejected | Self::Failed | Self::Expired | Self::Cancelled
        )
    }
}

/// Ask the service to begin a device-code authorization. The client id is
/// normally resolved from configuration; an explicit value is for tests and
/// advanced overrides only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartAuthRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
}

/// A pollable view of one authorization attempt. It never carries the
/// device_code or any Xbox/Minecraft token: those stay in the backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthAttemptSnapshot {
    pub attempt_id: String,
    pub state: AuthState,
    /// The short code the user types on the Microsoft page.
    pub user_code: String,
    /// The Microsoft-hosted verification page for this attempt.
    pub verification_uri: String,
    pub expires_in_seconds: u64,
    pub interval_seconds: u64,
    /// Present once the attempt succeeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<AccountSummary>,
    /// Present on every terminal failure state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<CommandError>,
}

/// What the launcher may show about one stored online account. No token,
/// refresh credential or protected blob appears here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSummary {
    pub account_id: String,
    pub player_name: String,
    /// Dotted Java UUID, exactly as the profile service reported it.
    pub player_uuid: String,
    /// True when the stored credential can no longer refresh without a new
    /// interactive authorization.
    #[serde(default)]
    pub needs_reauth: bool,
}

/// Password is used for the current request and never returned.
#[derive(Deserialize)]
pub struct StartLittleSkinRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LittleSkinProfile {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LittleSkinLogin {
    Ready {
        accounts: AccountsResponse,
    },
    ChooseProfile {
        attempt_id: String,
        profiles: Vec<LittleSkinProfile>,
    },
}

#[derive(Deserialize)]
pub struct SelectLittleSkinProfileRequest {
    pub attempt_id: String,
    pub profile_id: String,
}

/// The stored accounts plus the explicit selection, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountsResponse {
    pub accounts: Vec<AccountSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_account_id: Option<String>,
}

/// Select or remove one account by id. The id is opaque and generated by the
/// backend; a display name is never a key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountTargetRequest {
    pub account_id: String,
}

/// Target one authorization attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthAttemptTargetRequest {
    pub attempt_id: String,
}
/// The result of the `list_versions` command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListVersionsResponse {
    pub versions: Vec<VersionSummary>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_fields_are_omitted_and_default_to_none() {
        let minimal = StartInstallRequest::new("1.8.9", "C:/game");
        let value = serde_json::to_value(&minimal).expect("serialize");
        assert_eq!(value["version"], "1.8.9");
        assert_eq!(value["game_dir"], "C:/game");
        assert!(value.get("cache").is_none());
        assert!(value.get("concurrency").is_none());
        assert!(value.get("source_mode").is_none());

        let back: StartInstallRequest =
            serde_json::from_str(r#"{"version":"1.8.9","game_dir":"C:/game"}"#)
                .expect("minimal request parses");
        assert_eq!(back, minimal);
    }

    #[test]
    fn a_full_request_round_trips_every_optional_field() {
        let request = StartInstallRequest {
            version: "1.8.9".to_string(),
            game_dir: PathBuf::from("C:/game"),
            cache: Some(PathBuf::from("C:/cache")),
            concurrency: Some(ConcurrencyLimit::Fixed { level: 64 }),
            source_mode: Some(SourceMode::Bmclapi),
            instance_id: Some("i-1".to_string()),
            installer_java: Some(PathBuf::from("C:/jdk/bin/java.exe")),
            installer_sha1: Some("0123456789abcdef0123456789abcdef01234567".to_string()),
        };
        let text = serde_json::to_string(&request).expect("serialize");
        let back: StartInstallRequest = serde_json::from_str(&text).expect("round trip");
        assert_eq!(back, request);
    }

    #[test]
    fn job_channel_messages_use_stable_tags_and_round_trip() {
        let progress = JobEventDto::Progress {
            job_id: "job-1".to_string(),
            event: serde_json::json!({"event": "file_staged", "id": 3}),
        };
        let value = serde_json::to_value(&progress).expect("serialize");
        assert_eq!(value["kind"], "progress");
        assert_eq!(value["job_id"], "job-1");
        assert_eq!(value["event"]["event"], "file_staged");

        let dropped = JobEventDto::ProgressDropped {
            job_id: "job-1".to_string(),
            dropped: 12,
        };
        let value = serde_json::to_value(&dropped).expect("serialize");
        assert_eq!(value["kind"], "progress_dropped");
        assert_eq!(value["dropped"], 12);

        let finished = JobEventDto::Finished {
            job_id: "job-1".to_string(),
            outcome: JobOutcomeDto::Cancelled,
        };
        let text = serde_json::to_string(&finished).expect("serialize");
        let back: JobEventDto = serde_json::from_str(&text).expect("round trip");
        assert_eq!(back, finished);
        assert!(text.contains(r#""kind":"finished""#), "{text}");
        assert!(text.contains(r#""state":"cancelled""#), "{text}");

        let failed = JobEventDto::Finished {
            job_id: "job-1".to_string(),
            outcome: JobOutcomeDto::Failed {
                error: CommandError::invalid_argument("nope"),
            },
        };
        let value = serde_json::to_value(&failed).expect("serialize");
        assert_eq!(value["outcome"]["state"], "failed");
        assert_eq!(value["outcome"]["error"]["code"], "invalid_argument");
    }

    #[test]
    fn a_succeeded_outcome_keeps_the_install_outcome_shape() {
        // The DTO does not invent a second outcome vocabulary: a shell reads
        // the same keys the CLI prints (transaction_id, files_installed, ...).
        let dto = JobOutcomeDto::Succeeded {
            outcome: serde_json::json!({
                "transaction_id": "tx-1",
                "files_installed": 3,
                "files_skipped": 1,
            }),
        };
        let value = serde_json::to_value(&dto).expect("serialize");
        assert_eq!(value["state"], "succeeded");
        assert_eq!(value["outcome"]["transaction_id"], "tx-1");
        assert_eq!(value["outcome"]["files_installed"], 3);
    }

    #[test]
    fn unknown_fields_are_tolerated_for_forward_compatibility() {
        // A newer peer may add optional fields; an old peer ignores them
        // instead of rejecting the whole command.
        let request: StartInstallRequest = serde_json::from_str(
            r#"{"version":"1.8.9","game_dir":"C:/game","future_optional_field":true}"#,
        )
        .expect("unknown fields are ignored");
        assert_eq!(request.version, "1.8.9");
        assert!(request.cache.is_none());
    }

    #[test]
    fn missing_required_fields_are_rejected() {
        assert!(serde_json::from_str::<StartInstallRequest>(r#"{"game_dir":"C:/game"}"#).is_err());
        assert!(serde_json::from_str::<StartInstallRequest>(r#"{"version":"1.8.9"}"#).is_err());
    }

    #[test]
    fn wrong_types_and_unknown_enum_strings_are_rejected() {
        assert!(
            serde_json::from_str::<StartInstallRequest>(r#"{"version":"1.8.9","game_dir":7}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<StartInstallRequest>(
            r#"{"version":"1.8.9","game_dir":"C:/game","source_mode":"ftp"}"#
        )
        .is_err());
    }

    #[test]
    fn the_peer_version_range_is_enforced() {
        assert_eq!(compatibility(CONTRACT_VERSION), Compatibility::Compatible);
        assert_eq!(
            compatibility(CONTRACT_VERSION + 1),
            Compatibility::PeerTooNew
        );
        assert_eq!(compatibility(0), Compatibility::PeerTooOld);

        assert!(check_peer_version(CONTRACT_VERSION).is_ok());
        let newer = check_peer_version(CONTRACT_VERSION + 1).expect_err("too new");
        assert_eq!(newer.code, ErrorCode::InvalidArgument);
        assert!(newer.message.contains("newer"));
        let older = check_peer_version(0).expect_err("too old");
        assert_eq!(older.code, ErrorCode::InvalidArgument);
        assert!(older.message.contains("older"));
    }

    #[test]
    fn response_dtos_round_trip() {
        let start = StartInstallResponse {
            job_id: "job-1".to_string(),
        };
        assert_eq!(
            serde_json::from_str::<StartInstallResponse>(
                &serde_json::to_string(&start).expect("serialize")
            )
            .expect("round trip"),
            start
        );

        let cancel = CancelResponse {
            job_id: "job-1".to_string(),
            cancelled: true,
        };
        assert_eq!(
            serde_json::from_str::<CancelResponse>(
                &serde_json::to_string(&cancel).expect("serialize")
            )
            .expect("round trip"),
            cancel
        );

        let snapshot = JobStatusSnapshot {
            job_id: "job-1".to_string(),
            state: JobStatus::Failed,
            activity: None,
            progress: Some(JobProgress {
                completed: 3,
                total: Some(10),
            }),
            error: Some(CommandError::new(ErrorCode::InstallFailed, "boom")),
            outcome: Some(JobOutcomeDto::Failed {
                error: CommandError::new(ErrorCode::InstallFailed, "boom"),
            }),
            failed_files: vec![FailedFile {
                path: "C:/game/libraries/bad.jar".to_string(),
                message: "checksum mismatch".to_string(),
            }],
            failed_files_dropped: 2,
            reason: Some("install failed".to_string()),
        };
        assert_eq!(
            serde_json::from_str::<JobStatusSnapshot>(
                &serde_json::to_string(&snapshot).expect("serialize")
            )
            .expect("round trip"),
            snapshot
        );

        let versions = ListVersionsResponse {
            versions: vec![VersionSummary {
                id: "1.8.9".to_string(),
                kind: "release".to_string(),
                released: "2015-12-09".to_string(),
            }],
        };
        assert_eq!(
            serde_json::from_str::<ListVersionsResponse>(
                &serde_json::to_string(&versions).expect("serialize")
            )
            .expect("round trip"),
            versions
        );
    }
    /// The snapshot every peer already parsed must keep working: the four
    /// facts a shell needs after a disconnect are additive and absent when
    /// they carry nothing.
    #[test]
    fn a_minimal_snapshot_omits_the_reconnect_facts_and_still_parses() {
        let snapshot = JobStatusSnapshot {
            job_id: "job-1".to_string(),
            state: JobStatus::Running,
            activity: None,
            progress: None,
            error: None,
            outcome: None,
            failed_files: Vec::new(),
            failed_files_dropped: 0,
            reason: None,
        };
        let encoded = serde_json::to_string(&snapshot).expect("serialize");
        for absent in [
            "outcome",
            "failed_files",
            "failed_files_dropped",
            "reason",
            "progress",
            "error",
        ] {
            assert!(
                !encoded.contains(absent),
                "an empty {absent} must not be serialized: {encoded}"
            );
        }

        // The pre-round-20 shape: no reconnect facts at all.
        let old = r#"{"job_id":"job-1","state":"committed"}"#;
        let parsed: JobStatusSnapshot = serde_json::from_str(old).expect("an old snapshot parses");
        assert_eq!(parsed.state, JobStatus::Committed);
        assert!(parsed.outcome.is_none());
        assert!(parsed.failed_files.is_empty());
        assert!(parsed.reason.is_none());
    }

    #[test]
    fn launch_dtos_round_trip_and_keep_the_optional_fields_absent() {
        let request = LaunchRequest::new("1.8.9".to_string(), PathBuf::from("C:/game"));
        let encoded = serde_json::to_string(&request).expect("serialize");
        assert!(
            !encoded.contains("player_name"),
            "absent optional fields must not be serialized: {encoded}"
        );
        assert_eq!(
            serde_json::from_str::<LaunchRequest>(&encoded).expect("round trip"),
            request
        );

        let report = LaunchReport {
            version: "1.8.9".to_string(),
            game_dir: PathBuf::from("C:/game"),
            java: PathBuf::from("C:/jdk/bin/java.exe"),
            java_major: 8,
            java_source: "explicit --java".to_string(),
            main_class: "net.minecraft.client.main.Main".to_string(),
            classpath_entries: 42,
            pid: 4242,
            state: LaunchState::Exited,
            exit_code: Some(0),
            timed_out: false,
            elapsed_ms: 1234,
            candidates: vec![JavaCandidate {
                path: PathBuf::from("C:/jdk/bin/java.exe"),
                source: "explicit --java".to_string(),
                major: Some(8),
                note: "1.8.0_402".to_string(),
            }],
            session_id: Some("s-1".to_string()),
            instance_id: Some("i-1".to_string()),
            log_path: Some(PathBuf::from("C:/data/logs/s-1.log")),
        };
        assert_eq!(
            serde_json::from_str::<LaunchReport>(
                &serde_json::to_string(&report).expect("serialize")
            )
            .expect("round trip"),
            report
        );

        let old = r#"{
            "version":"1.8.9","game_dir":"C:/game","java":"C:/jdk/bin/java.exe",
            "java_major":8,"java_source":"explicit --java",
            "main_class":"net.minecraft.client.main.Main","classpath_entries":42,
            "pid":4242,"state":"exited","exit_code":0,"timed_out":false,
            "elapsed_ms":1234,"candidates":[]
        }"#;
        let parsed: LaunchReport = serde_json::from_str(old).expect("old report parses");
        assert!(parsed.session_id.is_none());
        assert!(parsed.instance_id.is_none());
        assert!(parsed.log_path.is_none());
    }

    #[test]
    fn instance_targeting_is_additive_on_the_existing_requests() {
        let text = r#"{"version":"1.8.9","game_dir":"C:/game"}"#;
        let install: StartInstallRequest = serde_json::from_str(text).expect("old install parses");
        assert!(install.instance_id.is_none());
        let launch: LaunchRequest = serde_json::from_str(text).expect("old launch parses");
        assert!(launch.instance_id.is_none());

        let instance_launch = LaunchRequest::for_instance("i-1");
        let encoded = serde_json::to_string(&instance_launch).expect("serialize");
        assert!(encoded.contains("\"instance_id\":\"i-1\""), "{encoded}");
        assert!(encoded.contains("\"version\":\"\""), "{encoded}");
    }

    #[test]
    fn an_account_reference_is_additive_on_the_existing_launch_request() {
        let old = r#"{"version":"1.8.9","game_dir":"C:/game"}"#;
        let launch: LaunchRequest = serde_json::from_str(old).expect("old launch parses");
        assert!(launch.account_id.is_none());

        let mut online = launch.clone();
        online.account_id = Some("msa-1".to_string());
        let encoded = serde_json::to_string(&online).expect("serialize");
        assert!(encoded.contains("\"account_id\":\"msa-1\""), "{encoded}");
        assert_eq!(
            serde_json::from_str::<LaunchRequest>(&encoded).expect("round trip"),
            online
        );
    }

    #[test]
    fn auth_attempts_have_a_stable_tag_and_omit_absent_facts() {
        let started = StartAuthRequest::default();
        assert_eq!(serde_json::to_string(&started).unwrap(), "{}");

        let snapshot = AuthAttemptSnapshot {
            attempt_id: "auth-1".to_string(),
            state: AuthState::Succeeded,
            user_code: "ABCD-EFGH".to_string(),
            verification_uri: "https://microsoft.com/devicelogin".to_string(),
            expires_in_seconds: 900,
            interval_seconds: 5,
            account: Some(AccountSummary {
                account_id: "msa-1".to_string(),
                player_name: "Player".to_string(),
                player_uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5".to_string(),
                needs_reauth: false,
            }),
            error: None,
        };
        let encoded = serde_json::to_string(&snapshot).expect("serialize");
        assert!(encoded.contains("\"state\":\"succeeded\""), "{encoded}");
        assert!(
            !encoded.contains("\"error\""),
            "an absent error stays absent"
        );
        assert_eq!(
            serde_json::from_str::<AuthAttemptSnapshot>(&encoded).expect("round trip"),
            snapshot
        );

        assert!(!AuthState::WaitingForUser.is_terminal());
        assert!(AuthState::Cancelled.is_terminal());
        assert!(AuthState::Expired.is_terminal());
    }

    #[test]
    fn accounts_and_targets_round_trip() {
        let response = AccountsResponse {
            accounts: vec![AccountSummary {
                account_id: "msa-1".to_string(),
                player_name: "Player".to_string(),
                player_uuid: "uuid".to_string(),
                needs_reauth: true,
            }],
            selected_account_id: Some("msa-1".to_string()),
        };
        let encoded = serde_json::to_string(&response).expect("serialize");
        assert!(encoded.contains("\"needs_reauth\":true"), "{encoded}");
        assert_eq!(
            serde_json::from_str::<AccountsResponse>(&encoded).expect("round trip"),
            response
        );
        let target = AccountTargetRequest {
            account_id: "msa-1".to_string(),
        };
        assert_eq!(
            serde_json::from_str::<AccountTargetRequest>(&serde_json::to_string(&target).unwrap())
                .unwrap(),
            target
        );
    }
}
