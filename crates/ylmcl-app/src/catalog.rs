//! M5-2B-1 / DOWNLOAD-PACK M0: the real game/component catalog.
//!
//! ARCH-BOUNDARY(app): this module is a catalog *reader*. It reuses the one
//! manifest fetch (`source::fetch_version_manifest`), the version-list source
//! preference, the configured Fabric meta host, and `LoaderRegistry` for the
//! coverage this build actually has. It owns no job, no download, no instance
//! and no second source registry. Discovery here is not installation.
//!
//! M0 honesty rules:
//! - A failed manifest fetch is returned as `CommandError`, never as an empty
//!   game catalog or an empty component list.
//! - `channel`/`limit` projection happens **once**, here through
//!   `GameCatalogSnapshot::projected`. CLI/React consume the projected list.
//! - Every allowed source candidate is probed. A mirror's 404/empty/429/bad
//!   answer never becomes the official verdict; only the official candidate
//!   can conclude "no release" or "restricted". All per-source diagnostics
//!   are kept in `CatalogSnapshot::failures`.
//! - `Supported` still means full-flow evidence. Real versions plus an
//!   existing install path are reported as `compatibility_unknown` with
//!   `installable = true` (an attempt, not a verified claim).
//! - Registry-derived entries never carry invented versions.
//! - Fabric's `intermediary.version` is a mapping coordinate, not a game
//!   identity. `0.0.0` is the official empty mapping for a non-obfuscated
//!   game: it is accepted only after the loader profile proves `inheritsFrom`,
//!   the loader coordinate and the absence of an intermediary library. A real
//!   mapping for another game, or a mixed answer, is refused — never turned
//!   into "no release".

use serde_json::Value;
use ylmcl_contract::{
    AcquisitionAvailability, AcquisitionCategory, AcquisitionError, AcquisitionFailureReason,
    CatalogSnapshot, CategoryAvailability, CategoryCapability, CommandError, ComponentCatalogEntry,
    ComponentCatalogRequest, GameCatalogRequest, GameCatalogSnapshot, GameReleaseChannel,
    GameVersionEntry, SourcePreference,
};
use ylmcl_core::{LoaderKind, LoaderRegistry};

use crate::{metadata, source, AppConfig};

/// The official version manifest source id. A mirror preference reorders the
/// fetch candidates but does not change which authority the ids come from.
pub const GAME_MANIFEST_SOURCE_ID: &str = "mojang-version-manifest-v2";
/// A local adapter registry is not a network source: entries derived from it
/// carry this id so a consumer can never mistake them for discovered releases.
pub(crate) const REGISTRY_SOURCE_ID: &str = "launcher-loader-registry";

// ---------------------------------------------------------------------------
// Official game version catalog
// ---------------------------------------------------------------------------

pub(crate) async fn game_catalog(
    client: &reqwest::Client,
    config: &AppConfig,
    preference: SourcePreference,
    request: GameCatalogRequest,
) -> Result<GameCatalogSnapshot, CommandError> {
    request.validate()?;
    // A network/parse failure propagates unchanged. There is deliberately no
    // fallback that would turn it into "no game versions available".
    let manifest = source::fetch_version_manifest(client, config, preference).await?;
    let complete = project_game_catalog(&manifest)?;
    // One projection for every shell. An empty result here is a legitimate
    // request/filter outcome and carries `empty_reason`.
    let snapshot = complete.projected(&request);
    snapshot.validate()?;
    Ok(snapshot)
}

/// The manifest's `type` string is source data. A new or missing value is
/// reported as `Unknown`, never folded into `Release`.
fn release_channel(kind: &str) -> GameReleaseChannel {
    match kind {
        "release" => GameReleaseChannel::Release,
        "snapshot" => GameReleaseChannel::Snapshot,
        "old_beta" | "old_alpha" => GameReleaseChannel::Historical,
        _ => GameReleaseChannel::Unknown,
    }
}

fn bad_manifest(message: impl Into<String>) -> CommandError {
    AcquisitionError::new(AcquisitionFailureReason::CatalogResponseInvalid, message)
        .to_command_error()
}

fn project_game_catalog(manifest: &Value) -> Result<GameCatalogSnapshot, CommandError> {
    let entries = manifest
        .get("versions")
        .and_then(Value::as_array)
        .ok_or_else(|| bad_manifest(
            "the official version manifest has no versions array; this is a source failure, not an empty catalog",
        ))?;
    let mut versions: Vec<GameVersionEntry> = entries
        .iter()
        .filter_map(|entry| {
            let id = entry.get("id").and_then(Value::as_str)?;
            if id.is_empty() {
                return None;
            }
            let kind = entry
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let released = entry
                .get("releaseTime")
                .or_else(|| entry.get("time"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            Some(GameVersionEntry {
                id: id.to_string(),
                channel: release_channel(kind),
                released,
            })
        })
        .collect();
    if versions.is_empty() {
        return Err(bad_manifest(
            "the official version manifest declares no usable versions; a failed fetch must be returned as an error",
        ));
    }
    // Sort by the source's own timestamp, not by an id string or a whitelist.
    // Rust's sort is stable, so equal timestamps keep the manifest's order.
    versions.sort_by(|left, right| right.released.cmp(&left.released));
    let as_of = versions
        .iter()
        .map(|entry| entry.released.as_str())
        .filter(|value| !value.is_empty())
        .max()
        .map(str::to_string);
    let latest = manifest.get("latest");
    let latest_release = latest
        .and_then(|value| value.get("release"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let latest_snapshot = latest
        .and_then(|value| value.get("snapshot"))
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(GameCatalogSnapshot {
        source_id: GAME_MANIFEST_SOURCE_ID.to_string(),
        as_of,
        latest_release,
        latest_snapshot,
        versions,
        empty_reason: None,
    })
}

// ---------------------------------------------------------------------------
// Real per-version component catalog and multi-source probing
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct FabricOutcome {
    entry: ComponentCatalogEntry,
    as_of: Option<String>,
    failures: Vec<AcquisitionError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CandidateState {
    /// Valid answer with at least one real loader version.
    Ok,
    /// 404 or an empty array: this candidate has no release to offer.
    NoRelease,
    /// 403/429: the candidate refuses to serve.
    Restricted,
    /// 2xx with an unusable or wrong-version document.
    Invalid,
    /// Transport failure or 5xx.
    Unavailable,
}

#[derive(Debug, Clone)]
struct CandidateProbe {
    url: String,
    is_official: bool,
    state: CandidateState,
    status: u16,
    versions: Vec<String>,
    as_of: Option<String>,
    /// This answer used the official empty (`0.0.0`) mapping coordinate, so
    /// its game identity came from the loader profile rather than the mapping.
    no_op: bool,
    detail: String,
}

fn fabric_entry(
    game_version: &str,
    versions: Vec<String>,
    availability: AcquisitionAvailability,
    installable: Option<bool>,
    note: String,
) -> ComponentCatalogEntry {
    ComponentCatalogEntry {
        id: source::FABRIC_COMPONENT.to_string(),
        display_name: "Fabric Loader".to_string(),
        game_version: game_version.to_string(),
        group: "loader".to_string(),
        versions,
        source_id: source::FABRIC_SOURCE_ID.to_string(),
        availability,
        installable,
        note: Some(note),
    }
}

fn no_release_entry(game_version: &str, note: String) -> ComponentCatalogEntry {
    fabric_entry(
        game_version,
        Vec::new(),
        AcquisitionAvailability::NotReleasedForGameVersion,
        Some(false),
        note,
    )
}

fn restricted_entry(game_version: &str, note: String) -> ComponentCatalogEntry {
    fabric_entry(
        game_version,
        Vec::new(),
        AcquisitionAvailability::SourceRestricted,
        Some(false),
        note,
    )
}

fn invalid_entry(game_version: &str, note: String) -> ComponentCatalogEntry {
    fabric_entry(
        game_version,
        Vec::new(),
        AcquisitionAvailability::CompatibilityUnknown,
        Some(false),
        note,
    )
}

/// One candidate's HTTP answer, classified without drawing a global verdict.
/// A candidate never short-circuits the loop: M0 requires every allowed
/// source to be consulted so a lagging mirror cannot hide the official answer.
async fn probe_candidate(
    client: &reqwest::Client,
    candidate: &str,
    is_official: bool,
    game_version: &str,
) -> CandidateProbe {
    let mut probe = CandidateProbe {
        url: candidate.to_string(),
        is_official,
        state: CandidateState::Unavailable,
        status: 0,
        versions: Vec::new(),
        as_of: None,
        no_op: false,
        detail: String::new(),
    };
    let document = match metadata::fetch_document(client, candidate).await {
        Ok(document) => document,
        Err(error) => {
            probe.detail = error.message;
            return probe;
        }
    };
    probe.status = document.status.as_u16();
    probe.as_of = metadata::document_as_of(&document);
    if !document.status.is_success() {
        match probe.status {
            404 => {
                probe.state = CandidateState::NoRelease;
                probe.detail = "http 404: this candidate has no release".to_string();
            }
            403 | 429 => {
                probe.state = CandidateState::Restricted;
                probe.detail = format!("http {} from this candidate", probe.status);
            }
            other => {
                probe.detail = format!("http {other} from this candidate");
            }
        }
        return probe;
    }
    let value: Value = match serde_json::from_slice(&document.bytes) {
        Ok(value) => value,
        Err(error) => {
            probe.state = CandidateState::Invalid;
            probe.detail = format!("invalid json: {error}");
            return probe;
        }
    };
    let Some(items) = value.as_array() else {
        probe.state = CandidateState::Invalid;
        probe.detail = "the response is not an array of loader versions".to_string();
        return probe;
    };
    let answer = classify_fabric_entries(items, game_version);
    probe.versions = answer.versions;
    probe.no_op = answer.no_op_versions > 0;

    // A real mapping for another game version is a mismatch, and a mixed
    // answer must not be explained away as "no release": the whole candidate
    // is refused instead of keeping the convenient subset.
    if answer.mismatched > 0 || answer.abnormal > 0 {
        probe.state = CandidateState::Invalid;
        probe.detail = format!(
            "{} entries declare another game version and {} entries carry no usable mapping coordinate; a mixed answer is not evidence for {game_version}",
            answer.mismatched, answer.abnormal
        );
        return probe;
    }
    if probe.versions.is_empty() {
        probe.state = CandidateState::NoRelease;
        probe.detail = "the candidate declares no loader versions".to_string();
        return probe;
    }

    // `intermediary.version = 0.0.0` is the official empty mapping for a
    // non-obfuscated game, not a missing release. It is accepted only after
    // the loader profile proves the game identity, the loader coordinate and
    // the absence of an intermediary library.
    if let Some(loader_version) = answer.first_no_op {
        if let Err((state, detail)) =
            verify_no_op_profile(client, candidate, game_version, &loader_version).await
        {
            probe.state = state;
            probe.detail = detail;
            return probe;
        }
    }
    probe.state = CandidateState::Ok;
    probe
}

/// The official Fabric mapping coordinate that means "no dedicated mapping".
/// It is a coordinate, never a game identity: see DOWNLOAD-INTERFACES.
const NO_OP_INTERMEDIARY: &str = "0.0.0";

#[derive(Debug, Default)]
struct FabricAnswer {
    versions: Vec<String>,
    /// Loader versions whose mapping coordinate is the official empty mapping.
    no_op_versions: usize,
    /// One such loader version, used to verify the profile once.
    first_no_op: Option<String>,
    /// Entries declaring a real mapping for a different game version.
    mismatched: usize,
    /// Entries without a loader version or without any mapping coordinate.
    abnormal: usize,
}

/// Split one Fabric meta answer into the two independent facts it carries:
/// the mapping coordinate and the loader version. The coordinate is compared
/// only after the game version is known, so `0.0.0` is never read as an
/// identity and never collapses into "no release".
fn classify_fabric_entries(items: &[Value], game_version: &str) -> FabricAnswer {
    let mut answer = FabricAnswer::default();
    for item in items {
        let Some(loader_version) = item
            .get("loader")
            .and_then(|value| value.get("version"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            answer.abnormal += 1;
            continue;
        };
        let coordinate = item
            .get("intermediary")
            .and_then(|value| value.get("version"))
            .and_then(Value::as_str)
            .map(str::trim);
        match coordinate {
            // An obfuscated game whose mapping is named after the game itself.
            Some(declared) if declared == game_version => {}
            // A non-obfuscated game: no dedicated mapping exists yet.
            Some(declared) if declared == NO_OP_INTERMEDIARY => {
                answer.no_op_versions += 1;
                if answer.first_no_op.is_none() {
                    answer.first_no_op = Some(loader_version.to_string());
                }
            }
            // A real mapping for another game must never be reused.
            Some(_) => {
                answer.mismatched += 1;
                continue;
            }
            // No coordinate at all is an abnormal answer, not a mapping fact.
            None => {
                answer.abnormal += 1;
                continue;
            }
        }
        if !answer.versions.iter().any(|known| known == loader_version) {
            answer.versions.push(loader_version.to_string());
        }
    }
    answer
}

/// Confirm the loader profile really is the requested combination before an
/// empty mapping is accepted. `inheritsFrom` is the game identity, the profile
/// must depend on the requested loader version, and a profile that still pulls
/// in an intermediary library is an obfuscated game pretending to be a no-op.
async fn verify_no_op_profile(
    client: &reqwest::Client,
    candidate: &str,
    game_version: &str,
    loader_version: &str,
) -> Result<(), (CandidateState, String)> {
    if let Err(error) = source::validate_segment(loader_version, "fabric loader version") {
        return Err((CandidateState::Invalid, error.message));
    }
    let url = format!("{candidate}/{loader_version}/profile/json");
    let document = metadata::fetch_document(client, &url)
        .await
        .map_err(|error| (CandidateState::Unavailable, error.message))?;
    if !document.status.is_success() {
        let state = match document.status.as_u16() {
            403 | 429 => CandidateState::Restricted,
            _ => CandidateState::Invalid,
        };
        return Err((
            state,
            format!(
                "the loader profile {url} returned http {}; an empty mapping cannot be accepted without it",
                document.status
            ),
        ));
    }
    let profile: Value = serde_json::from_slice(&document.bytes).map_err(|error| {
        (
            CandidateState::Invalid,
            format!("the loader profile {url} is not json: {error}"),
        )
    })?;
    if let Err(error) = source::fabric_requires_parent(&profile, game_version) {
        return Err((CandidateState::Invalid, error.message));
    }
    if let Err(error) = source::fabric_declares_loader(&profile, loader_version) {
        return Err((CandidateState::Invalid, error.message));
    }
    if source::fabric_adds_intermediary(&profile) {
        return Err((
            CandidateState::Invalid,
            format!(
                "the loader profile for {game_version} still installs an intermediary mapping; an empty 0.0.0 coordinate is not a no-op here"
            ),
        ));
    }
    Ok(())
}

async fn probe_candidates(
    client: &reqwest::Client,
    candidates: &[String],
    official_url: &str,
    game_version: &str,
) -> Vec<CandidateProbe> {
    let mut probes = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        probes.push(
            probe_candidate(client, candidate, candidate == official_url, game_version).await,
        );
    }
    probes
}

/// Machine-readable diagnostics for every candidate that did not produce the
/// adopted answer. A 404/empty array is a source *fact*, not an error, so it
/// is described in the entry note rather than raised as a failure.
fn candidate_failure(probe: &CandidateProbe) -> Option<AcquisitionError> {
    let reason = match probe.state {
        CandidateState::Restricted => AcquisitionFailureReason::SourceRestricted,
        CandidateState::Invalid => AcquisitionFailureReason::CatalogResponseInvalid,
        CandidateState::Unavailable => AcquisitionFailureReason::CatalogUnavailable,
        CandidateState::Ok | CandidateState::NoRelease => return None,
    };
    Some(AcquisitionError::new(
        reason,
        format!("{}: {}", probe.url, probe.detail),
    ))
}

fn diagnostics_note(probes: &[CandidateProbe]) -> String {
    probes
        .iter()
        .map(|probe| {
            format!(
                "{}{} -> {:?} ({})",
                probe.url,
                if probe.is_official { " [official]" } else { "" },
                probe.state,
                probe.detail
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn install_path_exists() -> bool {
    LoaderRegistry::new().kinds().contains(&LoaderKind::Fabric)
        && source::source_supports_install(&source::fabric_source())
}

/// Decide once, after **all** candidates answered. The official candidate is
/// the authority for negative conclusions; a mirror cannot fabricate one.
fn decide(
    probes: &[CandidateProbe],
    game_version: &str,
    official_url: &str,
) -> Result<FabricOutcome, CommandError> {
    let failures: Vec<AcquisitionError> = probes.iter().filter_map(candidate_failure).collect();
    let official = probes.iter().find(|probe| probe.is_official);

    // An official 403 is a permission boundary: no mirror answer may bypass
    // it. 429 (rate limiting) stays a normal candidate failure that the
    // allowed multi-source strategy may work around.
    if let Some(probe) =
        official.filter(|probe| probe.state == CandidateState::Restricted && probe.status == 403)
    {
        return Ok(FabricOutcome {
            entry: restricted_entry(
                game_version,
                format!(
                    "the official source returned http {}; the launcher does not bypass it. {}",
                    probe.status,
                    diagnostics_note(probes)
                ),
            ),
            as_of: None,
            failures,
        });
    }

    if let Some(winner) = probes
        .iter()
        .find(|probe| probe.state == CandidateState::Ok && !probe.versions.is_empty())
    {
        let count = winner.versions.len();
        let install_path = install_path_exists();
        // M0: discovery + an existing install path is NOT full-flow evidence.
        // Report an honest "attemptable but unverified" entry.
        let (availability, installable) = if install_path {
            (AcquisitionAvailability::CompatibilityUnknown, Some(true))
        } else {
            (AcquisitionAvailability::NotAdapted, Some(false))
        };
        let skipped = diagnostics_note(
            &probes
                .iter()
                .filter(|probe| probe.url != winner.url)
                .cloned()
                .collect::<Vec<_>>(),
        );
        return Ok(FabricOutcome {
            entry: fabric_entry(
                game_version,
                winner.versions.clone(),
                availability,
                installable,
                format!(
                    "{count} real loader versions from {} for Minecraft {game_version}; install path exists={install_path};{} per-version full-flow evidence is not claimed. Other candidates: {}",
                    winner.url,
                    if winner.no_op {
                        " this game version uses the official empty 0.0.0 mapping, verified against the loader profile;"
                    } else {
                        ""
                    },
                    if skipped.is_empty() { "none" } else { &skipped }
                ),
            ),
            as_of: winner.as_of.clone(),
            // Only diagnostics from candidates that did not supply the answer.
            failures: probes
                .iter()
                .filter(|probe| probe.url != winner.url)
                .filter_map(candidate_failure)
                .collect(),
        });
    }

    // No candidate supplied versions: the official verdict decides.
    match official {
        Some(probe) if probe.state == CandidateState::NoRelease => Ok(FabricOutcome {
            entry: no_release_entry(
                game_version,
                format!(
                    "the official source reports no loader release for Minecraft {game_version}. {}",
                    diagnostics_note(probes)
                ),
            ),
            as_of: None,
            failures,
        }),
        Some(probe) if probe.state == CandidateState::Restricted => Ok(FabricOutcome {
            entry: restricted_entry(
                game_version,
                format!(
                    "the official source returned http {}; no versions can be listed without bypassing its conditions. {}",
                    probe.status,
                    diagnostics_note(probes)
                ),
            ),
            as_of: None,
            failures,
        }),
        Some(probe) if probe.state == CandidateState::Invalid => Ok(FabricOutcome {
            entry: invalid_entry(
                game_version,
                format!(
                    "the official answer could not be interpreted; compatibility stays unknown. {}",
                    diagnostics_note(probes)
                ),
            ),
            as_of: None,
            failures,
        }),
        _ => Err(AcquisitionError::new(
            AcquisitionFailureReason::CatalogUnavailable,
            format!(
                "no component catalog source served {official_url}: {}; an empty result is not a substitute",
                diagnostics_note(probes)
            ),
        )
        .to_command_error()),
    }
}

async fn fabric_component(
    client: &reqwest::Client,
    config: &AppConfig,
    preference: SourcePreference,
    game_version: &str,
) -> Result<FabricOutcome, CommandError> {
    let official_url = source::fabric_loader_versions_url(&config.fabric_meta_url, game_version)?;
    let candidates = source::metadata_candidates(&official_url, preference);
    let probes = probe_candidates(client, &candidates, &official_url, game_version).await;
    decide(&probes, game_version, &official_url)
}

/// Coverage known from the existing adapter registry, not from hardcoded
/// component names. No versions are invented: a registry entry proves the
/// launcher can *detect* a loader, not that a source published a version.
fn registry_components(request: &ComponentCatalogRequest) -> Vec<ComponentCatalogEntry> {
    LoaderRegistry::new()
        .kinds()
        .into_iter()
        .filter(|kind| *kind != LoaderKind::Fabric)
        .filter_map(|kind| {
            let id = kind.to_string();
            if !request.wants(&id) {
                return None;
            }
            let (availability, note) = match kind {
                LoaderKind::Quilt => (
                    AcquisitionAvailability::NotAdapted,
                    "a detection adapter exists, but this build has no acquisition/install path for this component (M5-2D)",
                ),
                _ => (
                    AcquisitionAvailability::CompatibilityUnknown,
                    "this build has an install path but no version catalog source for this component yet; its versions are not listed (M5-2D)",
                ),
            };
            Some(ComponentCatalogEntry {
                display_name: id.clone(),
                id,
                game_version: request.game_version.clone(),
                group: "loader".to_string(),
                versions: Vec::new(),
                source_id: REGISTRY_SOURCE_ID.to_string(),
                availability,
                installable: Some(false),
                note: Some(note.to_string()),
            })
        })
        .collect()
}

fn categories() -> Vec<CategoryCapability> {
    use AcquisitionCategory::*;
    use CategoryAvailability::*;
    vec![
        CategoryCapability {
            category: Game,
            availability: FirstSlice,
            extension: None,
            filter_dimensions: vec!["game_version".into(), "release_channel".into()],
        },
        CategoryCapability {
            category: Mod,
            availability: FirstSlice,
            extension: None,
            filter_dimensions: vec!["game_version".into(), "loader".into()],
        },
        CategoryCapability {
            category: Modpack,
            availability: ExtensionPending,
            extension: Some("M5-2E".into()),
            filter_dimensions: Vec::new(),
        },
        CategoryCapability {
            category: ShaderPack,
            availability: ExtensionPending,
            extension: Some("M5-2F".into()),
            filter_dimensions: Vec::new(),
        },
        CategoryCapability {
            category: ResourcePack,
            availability: ExtensionPending,
            extension: Some("M5-2F".into()),
            filter_dimensions: Vec::new(),
        },
        CategoryCapability {
            category: DataPack,
            availability: ExtensionPending,
            extension: Some("M5-2F".into()),
            filter_dimensions: Vec::new(),
        },
    ]
}

pub(crate) async fn component_catalog(
    client: &reqwest::Client,
    config: &AppConfig,
    preference: SourcePreference,
    request: ComponentCatalogRequest,
) -> Result<CatalogSnapshot, CommandError> {
    request.validate()?;
    source::validate_segment(&request.game_version, "game version")?;

    // The official manifest is the authority for "this exact version exists".
    // Its failure is a network error, not a catalog with no components.
    let manifest = source::fetch_version_manifest(client, config, preference).await?;
    metadata::manifest_version(&manifest, &request.game_version)?;

    let game_version = request.game_version.clone();
    let mut components = Vec::new();
    let mut failures = Vec::new();
    let mut as_of = None;
    let queries_fabric = request.wants(source::FABRIC_COMPONENT);
    if queries_fabric {
        let outcome = fabric_component(client, config, preference, &game_version).await?;
        failures.extend(outcome.failures);
        as_of = outcome.as_of;
        components.push(outcome.entry);
    }
    components.extend(registry_components(&request));
    let empty_reason = if components.is_empty() {
        Some(format!(
            "no component id matched the request for Minecraft {game_version}; widen component_ids or query without a filter"
        ))
    } else {
        None
    };
    let snapshot = CatalogSnapshot {
        game_version,
        source_id: if queries_fabric {
            source::FABRIC_SOURCE_ID.to_string()
        } else {
            REGISTRY_SOURCE_ID.to_string()
        },
        as_of,
        categories: categories(),
        components,
        failures,
        empty_reason,
    };
    snapshot.validate()?;
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use ylmcl_contract::ErrorCode;

    fn manifest() -> Value {
        json!({
            "latest": {"release": "1.20.1", "snapshot": "26w01a"},
            "versions": [
                {"id": "1.20.1", "type": "release", "url": "https://example.test/1.20.1.json",
                 "releaseTime": "2023-06-12T08:59:15+00:00"},
                {"id": "26w01a", "type": "snapshot", "url": "https://example.test/26w01a.json",
                 "releaseTime": "2026-01-07T12:00:00+00:00"},
                {"id": "b1.7.3", "type": "old_beta", "url": "https://example.test/b1.7.3.json",
                 "time": "2011-07-08T00:00:00+00:00"},
                {"id": "weird-1", "type": "future_type", "url": "https://example.test/weird.json",
                 "releaseTime": "2027-01-01T00:00:00+00:00"}
            ]
        })
    }

    fn probe(
        url: &str,
        official: bool,
        state: CandidateState,
        versions: &[&str],
    ) -> CandidateProbe {
        CandidateProbe {
            url: url.to_string(),
            is_official: official,
            state,
            status: match state {
                CandidateState::NoRelease => 404,
                CandidateState::Restricted => 429,
                CandidateState::Unavailable => 500,
                _ => 200,
            },
            versions: versions.iter().map(|value| value.to_string()).collect(),
            as_of: None,
            no_op: false,
            detail: format!("{state:?} from {url}"),
        }
    }

    #[test]
    fn manifest_types_map_to_four_distinct_channels() {
        assert_eq!(release_channel("release"), GameReleaseChannel::Release);
        assert_eq!(release_channel("snapshot"), GameReleaseChannel::Snapshot);
        assert_eq!(release_channel("old_beta"), GameReleaseChannel::Historical);
        assert_eq!(release_channel("old_alpha"), GameReleaseChannel::Historical);
        assert_eq!(release_channel("future_type"), GameReleaseChannel::Unknown);
        assert_eq!(release_channel(""), GameReleaseChannel::Unknown);
    }

    #[test]
    fn the_game_catalog_uses_source_timestamps_and_declares_freshness() {
        let complete = project_game_catalog(&manifest()).unwrap();
        complete.validate().unwrap();
        assert_eq!(complete.source_id, GAME_MANIFEST_SOURCE_ID);
        assert_eq!(complete.latest_release.as_deref(), Some("1.20.1"));
        assert_eq!(complete.latest_snapshot.as_deref(), Some("26w01a"));
        assert_eq!(complete.as_of.as_deref(), Some("2027-01-01T00:00:00+00:00"));
        assert_eq!(complete.versions[0].id, "weird-1", "sorted by released");
        assert_eq!(complete.versions[0].channel, GameReleaseChannel::Unknown);
        assert_eq!(complete.versions.last().unwrap().id, "b1.7.3");
        let projected = complete.projected(&GameCatalogRequest {
            channel: Some(GameReleaseChannel::Release),
            limit: Some(1),
        });
        assert_eq!(projected.versions.len(), 1);
        assert_eq!(projected.versions[0].id, "1.20.1");
        projected.validate().unwrap();
    }

    #[test]
    fn a_manifest_without_usable_versions_is_a_source_failure() {
        for value in [
            json!({}),
            json!({"versions": []}),
            json!({"versions": [{"type": "release"}]}),
        ] {
            let error = project_game_catalog(&value).unwrap_err();
            assert_eq!(error.code, ErrorCode::NetworkFailed);
            assert!(
                error.message.contains("source failure") || error.message.contains("failed fetch"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_lagging_mirror_404_does_not_hide_the_official_release() {
        let probes = vec![
            probe(
                "https://mirror.test/1.20.1",
                false,
                CandidateState::NoRelease,
                &[],
            ),
            probe(
                "https://official.test/1.20.1",
                true,
                CandidateState::Ok,
                &["0.20.1", "0.20.0"],
            ),
        ];
        let outcome = decide(&probes, "1.20.1", "https://official.test/1.20.1").unwrap();
        assert_eq!(outcome.entry.versions, vec!["0.20.1", "0.20.0"]);
        assert_eq!(
            outcome.entry.availability,
            AcquisitionAvailability::CompatibilityUnknown
        );
        assert_eq!(
            outcome.entry.installable,
            Some(true),
            "attemptable, not verified"
        );
        assert!(outcome.entry.can_try_install());
        assert!(
            outcome.failures.is_empty(),
            "a mirror 404 is a fact, not an error"
        );
        assert!(outcome
            .entry
            .note
            .as_deref()
            .unwrap()
            .contains("mirror.test"));
    }

    #[test]
    fn a_mirror_rate_limit_or_bad_answer_keeps_the_official_release_and_diagnostics() {
        for state in [
            CandidateState::Restricted,
            CandidateState::Invalid,
            CandidateState::Unavailable,
        ] {
            let probes = vec![
                probe("https://mirror.test/1.20.1", false, state, &[]),
                probe(
                    "https://official.test/1.20.1",
                    true,
                    CandidateState::Ok,
                    &["0.20.1"],
                ),
            ];
            let outcome = decide(&probes, "1.20.1", "https://official.test/1.20.1").unwrap();
            assert_eq!(outcome.entry.versions, vec!["0.20.1"]);
            assert_eq!(outcome.failures.len(), 1, "{state:?} diagnostics are kept");
        }
    }

    #[test]
    fn only_the_official_candidate_can_conclude_no_release_or_restriction() {
        let no_release = vec![
            probe(
                "https://official.test/1.0",
                true,
                CandidateState::NoRelease,
                &[],
            ),
            probe("https://mirror.test/1.0", false, CandidateState::Ok, &[]),
        ];
        let outcome = decide(&no_release, "1.0", "https://official.test/1.0").unwrap();
        assert_eq!(
            outcome.entry.availability,
            AcquisitionAvailability::NotReleasedForGameVersion
        );
        let restricted = vec![probe(
            "https://official.test/1.20.1",
            true,
            CandidateState::Restricted,
            &[],
        )];
        let outcome = decide(&restricted, "1.20.1", "https://official.test/1.20.1").unwrap();
        assert_eq!(
            outcome.entry.availability,
            AcquisitionAvailability::SourceRestricted
        );
    }

    #[test]
    fn an_official_403_is_not_bypassed_by_a_mirror_answer() {
        let mut forbidden = probe(
            "https://official.test/1.20.1",
            true,
            CandidateState::Restricted,
            &[],
        );
        forbidden.status = 403;
        let probes = vec![
            probe(
                "https://mirror.test/1.20.1",
                false,
                CandidateState::Ok,
                &["0.20.1"],
            ),
            forbidden,
        ];
        let outcome = decide(&probes, "1.20.1", "https://official.test/1.20.1").unwrap();
        assert_eq!(
            outcome.entry.availability,
            AcquisitionAvailability::SourceRestricted
        );
        assert!(outcome.entry.versions.is_empty());
        assert!(!outcome.failures.is_empty());
    }

    #[test]
    fn all_candidates_failing_is_a_top_level_error_not_an_empty_catalog() {
        let probes = vec![
            probe(
                "https://mirror.test/1.20.1",
                false,
                CandidateState::Unavailable,
                &[],
            ),
            probe(
                "https://official.test/1.20.1",
                true,
                CandidateState::Unavailable,
                &[],
            ),
        ];
        let error = decide(&probes, "1.20.1", "https://official.test/1.20.1").unwrap_err();
        assert_eq!(error.code, ErrorCode::NetworkFailed);
        assert!(
            error.message.contains("empty result is not a substitute"),
            "{error}"
        );
    }

    #[test]
    fn registry_coverage_is_reported_without_inventing_versions() {
        let request = ComponentCatalogRequest {
            game_version: "1.20.1".into(),
            component_ids: Vec::new(),
        };
        let entries = registry_components(&request);
        let ids: Vec<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
        assert!(ids.contains(&"forge"));
        assert!(ids.contains(&"neoforge"));
        assert!(ids.contains(&"quilt"));
        assert!(
            !ids.contains(&"fabric"),
            "fabric comes from the real source"
        );
        assert!(entries.iter().all(|entry| entry.versions.is_empty()));
        assert!(entries.iter().all(|entry| entry.installable == Some(false)));
        assert!(entries.iter().all(|entry| !entry.can_try_install()));
        assert!(entries
            .iter()
            .all(|entry| entry.source_id == REGISTRY_SOURCE_ID));
        assert!(entries.iter().all(|entry| entry.game_version == "1.20.1"));
        let quilt = entries.iter().find(|entry| entry.id == "quilt").unwrap();
        assert_eq!(quilt.availability, AcquisitionAvailability::NotAdapted);
        let forge = entries.iter().find(|entry| entry.id == "forge").unwrap();
        assert_eq!(
            forge.availability,
            AcquisitionAvailability::CompatibilityUnknown
        );
        let filtered = ComponentCatalogRequest {
            game_version: "1.20.1".into(),
            component_ids: vec!["quilt".into()],
        };
        assert_eq!(registry_components(&filtered).len(), 1);
    }

    #[test]
    fn a_version_change_invalidates_a_real_snapshot_shape() {
        let snapshot = CatalogSnapshot {
            game_version: "1.20.1".into(),
            source_id: source::FABRIC_SOURCE_ID.into(),
            as_of: None,
            categories: categories(),
            components: vec![no_release_entry("1.20.1", "no release".into())],
            failures: Vec::new(),
            empty_reason: None,
        };
        snapshot.validate().unwrap();
        assert!(!snapshot.selection_is_stale("1.20.1"));
        assert!(snapshot.selection_is_stale("1.20.2"));
    }

    /// Real HTTP traversal, not only a pure-decision test: a lagging mirror
    /// answering 404 must be followed by the official candidate.
    #[tokio::test]
    async fn a_lagging_mirror_is_really_retried_before_the_official_answer() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buffer = [0_u8; 1024];
                    let read = socket.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]);
                    let path = request
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let (status, body) = if path == "/mirror" {
                        ("404 Not Found", "not found")
                    } else {
                        (
                            "200 OK",
                            r#"[{"loader":{"version":"0.20.1"},"intermediary":{"version":"1.20.1"}}]"#,
                        )
                    };
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                });
            }
        });
        let candidates = vec![format!("{base}/mirror"), format!("{base}/official")];
        let official_url = candidates[1].clone();
        let client = reqwest::Client::new();
        let probes = probe_candidates(&client, &candidates, &official_url, "1.20.1").await;
        assert_eq!(probes.len(), 2, "every allowed candidate is probed");
        assert_eq!(probes[0].state, CandidateState::NoRelease);
        assert_eq!(probes[1].state, CandidateState::Ok);
        let outcome = decide(&probes, "1.20.1", &official_url).unwrap();
        assert_eq!(outcome.entry.versions, vec!["0.20.1"]);
        assert_eq!(
            outcome.entry.availability,
            AcquisitionAvailability::CompatibilityUnknown
        );
        assert_eq!(outcome.entry.installable, Some(true));
        assert!(outcome.failures.is_empty());
        task.abort();
    }
}
