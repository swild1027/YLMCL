//! Backend operations for the next player UI. No UI route or OS window handle
//! participates in the identity of a world, trial, observation or download.
use crate::{DependencyReport, ResourceInstallRequest};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
pub use ylmcl_core::material_map::MaterialMap;

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlayerRequest {
    ListDonors,
    IndexDonor {
        root: PathBuf,
    },
    ForgetDonor {
        root: PathBuf,
    },
    MakeMap {
        file: PathBuf,
    },
    RememberMap {
        map: MaterialMap,
    },
    GameCost {
        version: String,
        game_dir: PathBuf,
        #[serde(default)]
        components: Vec<crate::InstanceComponent>,
    },
    InstallCost {
        instance_id: String,
    },
    PackCost {
        archive: PathBuf,
    },
    PlatformPackCost {
        request: crate::ModpackInstallRequest,
    },
    ResourceCost {
        request: ResourceInstallRequest,
    },
    CheckServerRequirements {
        local: String,
        requirements: Vec<ServerRule>,
    },
    CompareForServer {
        local: String,
        friend: String,
        requirements: Vec<ServerRule>,
    },
    EnvironmentRecipe {
        instance_id: String,
    },
    ExportEnvironmentRecipe {
        instance_id: String,
        token: String,
        target: PathBuf,
    },
    PlanModTrials {
        instance_id: String,
        #[serde(default)]
        candidates: Vec<String>,
    },
    SuggestTrials {
        instance_id: String,
        attempt_id: String,
    },
    CreateTrial {
        spec: TrialSpec,
    },
    ListTrials {
        instance_id: String,
    },
    RunTrial {
        trial_id: String,
        timeout_ms: u64,
    },
    TrialRuns {
        trial_id: String,
    },
    TrialReport {
        baseline_id: String,
        variant_id: String,
    },
    CaptureMetric {
        trial_id: String,
        run: String,
        scenario: String,
        warm: bool,
        metric: Metric,
        csv: Option<PathBuf>,
    },
    CompareMetrics {
        baseline_id: String,
        variant_id: String,
        scenario: String,
        warm: bool,
        metric: Metric,
    },
    SaveCard {
        instance_id: String,
        id: String,
        world: String,
        title: String,
        checks: Vec<WorldCheck>,
    },
    ListCards {
        instance_id: String,
    },
    CheckWorld {
        instance_id: String,
        card_id: String,
        trial_id: String,
    },
    ReviewWorld {
        trial_id: String,
        card_id: String,
        index: usize,
        passed: bool,
        note: String,
    },
    BeginEnvironmentEdit {
        instance_id: String,
        id: String,
        target: EnvironmentTarget,
    },
    SealEnvironmentEdit {
        instance_id: String,
        id: String,
    },
    UndoEnvironmentEdit {
        instance_id: String,
        id: String,
        apply: bool,
    },
    ListEnvironmentEdits {
        instance_id: String,
    },
    PinMoment {
        instance_id: String,
        id: String,
        note: String,
        screenshot: Option<PathBuf>,
    },
    ListMoments {
        instance_id: String,
    },
    MomentImage {
        instance_id: String,
        id: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum PlayerResult {
    Recipe(EnvironmentRecipe),
    ModTrialPlan(ModTrialPlan),
    Donors(Vec<PathBuf>),
    Indexed(usize),
    Map(MaterialMap),
    Done,
    Cost(InstallCost),
    Resource(ResourceCost),
    Multiplayer(MultiplayerReport),
    Diagnosis(DiagnosticPlan),
    Trials(Vec<TrialInfo>),
    Trial(TrialInfo),
    Runs(Vec<TrialRun>),
    Run(TrialRun),
    Experiment(ExperimentReport),
    Sample(MetricSample),
    Benchmark(BenchmarkReport),
    Cards(Vec<WorldCard>),
    Card(WorldCard),
    World(WorldReport),
    Edit(EnvironmentResult),
    Edits(Vec<String>),
    Moments(Vec<Moment>),
    Moment(Moment),
    Image(Vec<u8>),
}

#[derive(Debug, Default, Serialize)]
pub struct InstallCost {
    /// File-transfer bytes observed while preparing the estimate (e.g. an
    /// installer or index). Excludes metadata requests and protocol overhead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_network_bytes: Option<u64>,
    pub materials: usize,
    pub installed_bytes: u64,
    pub cache_bytes: u64,
    /// Indexed donor bytes, not an assertion that a removable disk is still attached.
    pub estimated_donor_bytes: u64,
    /// Object-store path and length only. Execution verifies the actual bytes.
    pub estimated_local_bytes: u64,
    pub estimated_network_bytes: u64,
    pub unknown_sizes: usize,
    pub unresolved: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct ResourceCost {
    pub file: String,
    pub cost: InstallCost,
    pub dependencies: Vec<DependencyReport>,
    pub conflicts: Vec<String>,
    pub unknown: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerRule {
    pub mod_id: String,
    pub version: Option<String>,
    pub sha1: Option<String>,
}

/// The portable part of a saved declaration, not an inventory or a server address.
#[derive(Debug, Serialize, Deserialize)]
pub struct ServerRequirementDeclaration {
    pub format: u16,
    pub source: String,
    pub requirements: Vec<ServerRule>,
}
impl ServerRequirementDeclaration {
    pub fn parse(text: &str) -> Result<Self, crate::CommandError> {
        if text.len() > 2 * 1024 * 1024 {
            return Err(crate::CommandError::invalid_argument(
                "入服声明超过 2 MiB。",
            ));
        }
        let record: Self = serde_json::from_str(text).map_err(|_| {
            crate::CommandError::invalid_argument("未读到完整的入服声明，请让服主重新复制。")
        })?;
        record.validate()?;
        Ok(record)
    }

    pub fn validate(&self) -> Result<(), crate::CommandError> {
        if self.format != 1 || self.source != "operator_declaration" {
            return Err(crate::CommandError::invalid_argument(
                "这不是可核对的服主入服声明。",
            ));
        }
        ServerRule::validate_all(&self.requirements)
    }
}
impl ServerRule {
    pub fn validate_all(rules: &[Self]) -> Result<(), crate::CommandError> {
        let token = |v: &str| {
            !v.is_empty()
                && v.len() <= 128
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
        };
        let mut seen = std::collections::BTreeSet::new();
        if rules.len() > 10000
            || rules.iter().any(|r| {
                !token(&r.mod_id)
                    || !seen.insert(&r.mod_id)
                    || r.version.as_deref().is_some_and(|v| !token(v))
                    || r.sha1
                        .as_deref()
                        .is_some_and(|s| s.len() != 40 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
            })
        {
            return Err(crate::CommandError::invalid_argument(
                "服务器声明重复或无效。",
            ));
        }
        Ok(())
    }
}
#[derive(Debug, Serialize)]
pub struct MultiplayerReport {
    pub evidence: Vec<ServerDecision>,
    /// Requirements come from the submitted server declaration, not the other player's directory.
    pub required_changes: Vec<String>,
    pub retained_client_only: Vec<String>,
    pub unknown: Vec<String>,
    pub declarations_satisfied: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct ServerDecision {
    pub mod_id: String,
    pub status: String,
    pub expected_version: Option<String>,
    pub expected_sha1: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct DiagnosticPlan {
    pub instance_id: String,
    pub attempt_id: String,
    pub session_id: Option<String>,
    pub stage: String,
    pub candidates: Vec<DiagnosticCandidate>,
}
#[derive(Debug, Serialize)]
pub struct DiagnosticCandidate {
    pub row_id: String,
    pub mod_id: String,
    pub version: Option<String>,
    pub error_lines: Vec<usize>,
}
#[derive(Debug, Serialize)]
pub struct EnvironmentRecipe {
    pub index: serde_json::Value,
    pub manual: Vec<serde_json::Value>,
    pub unreadable: usize,
    pub token: String,
}

#[derive(Debug, Serialize)]
pub struct ModTrialPlan {
    pub token: String,
    pub plan: ylmcl_core::environment::GroupPlan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum TrialChange {
    ModGroup {
        candidates: Vec<String>,
        token: String,
        group: Option<usize>,
    },
    Java {
        selection: crate::JavaSelection,
    },
    Memory {
        setting: crate::MemorySetting,
    },
    GarbageCollector {
        setting: crate::GcSetting,
    },
    EnableMod {
        row_id: String,
    },
    DisableMod {
        row_id: String,
    },
    ReplaceMod {
        row_id: String,
        file: PathBuf,
        sha1: String,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrialSpec {
    /// Extra top-level inputs required by this pack, relative to its writable game directory.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_inputs: Vec<String>,
    pub request_id: String,
    pub instance_id: String,
    pub environment_id: Option<String>,
    pub world: Option<String>,
    pub change: Option<TrialChange>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrialInfo {
    pub id: String,
    pub origin_instance_id: String,
    pub spec: TrialSpec,
    pub environment_digest: String,
    pub prepared_digest: String,
    pub world_digest: Option<String>,
    pub created_ms: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrialRun {
    pub trial_id: String,
    pub run_instance_id: String,
    pub attempt_id: String,
    pub session_id: Option<String>,
    pub observation: String,
    pub elapsed_ms: u64,
    pub exit_code: Option<i32>,
    pub pid: Option<u32>,
    pub inputs_digest: String,
    /// Resolved JVM and settings at launch. Older observations lack this evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_digest: Option<String>,
    pub error_code: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct ExperimentReport {
    pub baseline: Vec<TrialRun>,
    pub variant: Vec<TrialRun>,
    pub game: String,
    pub components: Vec<(String, String)>,
    pub baseline_digest: String,
    pub variant_digest: String,
    pub changed_condition: Option<String>,
    pub conclusion: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    FrameTime,
    ClientTick,
    ServerTick,
    LaunchToProcess,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Distribution {
    pub count: usize,
    pub median_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub worst_ms: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricSample {
    pub run: String,
    pub trial_id: String,
    pub scenario: String,
    pub warm: bool,
    pub metric: Metric,
    pub source_digest: String,
    pub measurement: String,
    pub stats: Distribution,
}
#[derive(Debug, Serialize)]
pub struct BenchmarkReport {
    pub baseline: Vec<MetricSample>,
    pub variant: Vec<MetricSample>,
    pub median_run_p99_delta_ms: Option<f64>,
}
pub use ylmcl_core::world::{ContainerContents, WorldPoint};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorldCheck {
    Container {
        point: WorldPoint,
    },
    Manual {
        point: WorldPoint,
        description: String,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldCard {
    pub id: String,
    pub instance_id: String,
    pub world: String,
    pub title: String,
    pub checks: Vec<WorldCheck>,
    pub expected: Vec<Option<ContainerContents>>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckResult {
    pub state: String,
    pub detail: String,
    pub observed: Option<ContainerContents>,
}
#[derive(Debug, Serialize)]
pub struct WorldReport {
    pub trial_id: String,
    pub card: WorldCard,
    pub results: Vec<CheckResult>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentTarget {
    RuntimeSettings,
    IrisSelection,
    OptifineSelection,
    ModEnabled { row_id: String },
}
#[derive(Debug, Serialize, Deserialize)]
pub struct EnvironmentResult {
    pub id: String,
    pub target: EnvironmentTarget,
    pub state: String,
    pub changed: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moment {
    pub id: String,
    pub instance_id: String,
    pub created_ms: u64,
    pub note: String,
    pub image_digest: Option<String>,
}
