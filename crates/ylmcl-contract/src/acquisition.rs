//! M5-2A: the minimal acquisition contract for the unified download center.
//!
//! Wire authority for catalogs, create/install and managed resource operations.
//! AppService owns behavior; shells forward these DTOs. Game-install task refs
//! always use the existing job id/status/events, never a parallel state machine.
//! Greenfield: evolve the current producer, consumers and samples together;
//! optional fields express current defaults, not an old-client obligation.
//!
//! **Open set, not a whitelist.** Component ids, groups, loaders, filter
//! dimensions, hash algorithms and source ids are strings supplied by the
//! source adapter. Fabric/Forge/NeoForge/OptiFine appear only as sample *data*
//! in `fixtures/m5/acquisition-samples.json`; discovering an id for one
//! Minecraft version means "in the catalog", never "supported by this
//! launcher". [`AcquisitionAvailability`] keeps "not released for this game
//! version", "not yet adapted", "source restricted" and "combination
//! conflict" as distinct states, plus "supported" and "compatibility unknown".
//!
//! Source capability, file availability and game full-flow evidence are separate.
//! A category having an acquisition path does not certify every version.

use std::collections::HashSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{CommandError, CreateInstanceRequest, ErrorCode, SourceMode};

fn require_text(value: &str, what: &str) -> Result<(), CommandError> {
    if value.trim().is_empty() {
        Err(CommandError::invalid_argument(format!(
            "{what} must not be empty"
        )))
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Categories and catalog capabilities
// ---------------------------------------------------------------------------

/// The six stable download-center navigation categories. These are UI
/// categories, not a source enumeration: version, loader and source are
/// filters *within* a category. "Resource pack" and "texture pack" share one
/// entry, and data packs are not mods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionCategory {
    Game,
    Mod,
    Modpack,
    ShaderPack,
    ResourcePack,
    DataPack,
}

impl AcquisitionCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::Mod => "mod",
            Self::Modpack => "modpack",
            Self::ShaderPack => "shader_pack",
            Self::ResourcePack => "resource_pack",
            Self::DataPack => "data_pack",
        }
    }
}

/// Whether a category's flow is frozen, still waiting for its delivery
/// package, or unavailable for a source-specific reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CategoryAvailability {
    /// Query, concrete file, target and task-reference shapes are frozen for
    /// this category (M5-2A: game and mod only).
    FirstSlice,
    /// The category is recognized, but its fields arrive in a named delivery
    /// package. The shape is not invented here.
    ExtensionPending,
    /// The source does not offer this category at all.
    UnsupportedBySource,
    /// The source offers it but access is restricted (terms, permission or
    /// credentials). The launcher must not work around that restriction.
    SourceRestricted,
}

/// What one category can actually do for the current source/version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryCapability {
    pub category: AcquisitionCategory,
    pub availability: CategoryAvailability,
    /// The delivery package that adds this category's fields, e.g. `M5-2F`.
    /// Absent for a frozen first slice or an unavailable category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
    /// Filter dimensions the source really exposes. Open strings on purpose:
    /// a data pack must not be forced through a loader filter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filter_dimensions: Vec<String>,
}

/// The availability of one discovered component or one concrete file for a
/// precise game version/combination. "Discovered" is not "installable".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionAvailability {
    /// Discovery, acquisition, installation, management and launch all have
    /// evidence for this version/combination.
    Supported,
    /// The component has no release for this Minecraft version. This is a
    /// catalogue fact, not an incompatibility or a launcher gap.
    NotReleasedForGameVersion,
    /// The component exists and is legally obtainable, but this launcher has
    /// not adapted its acquisition/install/launch mechanism yet.
    NotAdapted,
    /// The source will not serve the file (terms, permission, missing key or
    /// rate limit). The launcher must not bypass the condition.
    SourceRestricted,
    /// The selected components cannot coexist for this game version.
    CombinationConflict,
    /// The source does not say enough to decide. Distinct from "no result"
    /// and from every negative state above.
    CompatibilityUnknown,
}

impl AcquisitionAvailability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::NotReleasedForGameVersion => "not_released_for_game_version",
            Self::NotAdapted => "not_adapted",
            Self::SourceRestricted => "source_restricted",
            Self::CombinationConflict => "combination_conflict",
            Self::CompatibilityUnknown => "compatibility_unknown",
        }
    }

    /// Only a fully evidenced `Supported` entry may be offered as installable.
    /// A catalog entry being visible proves discovery, nothing more.
    pub fn is_installable(self) -> bool {
        matches!(self, Self::Supported)
    }
}

/// One startup component discovered **for one precise Minecraft version**.
/// `id`/`group` are source-owned strings: no enum here, so adding a loader,
/// compatibility bridge, performance or shader-engine component is a data
/// change in the source adapter, not a contract or registry change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentCatalogEntry {
    pub id: String,
    pub display_name: String,
    /// The exact Minecraft version this entry was discovered for. Changing
    /// the game version invalidates every entry whose value differs.
    pub game_version: String,
    /// Source-declared grouping (e.g. loader, performance, shader engine).
    #[serde(default)]
    pub group: String,
    /// Versions the source actually offers for that game version. Empty is a
    /// meaningful answer ("no release here"), not a missing field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<String>,
    /// Per-release facts from the source. Missing dates/channels stay unknown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub version_details: Vec<ComponentVersionInfo>,
    pub source_id: String,
    pub availability: AcquisitionAvailability,
    /// M5-2B-1 / DOWNLOAD-PACK M0 (additive): whether this launcher can
    /// *attempt* an install for the listed versions right now. This is not
    /// `availability`: discovery evidence and full-flow verification stay in
    /// that enum. `None` means the old wire, where only `Supported` implied an
    /// install path; a new `CompatibilityUnknown` entry must opt in with
    /// `Some(true)` before a consumer may offer it.
    ///
    /// The value applies to the whole `versions` set of this entry. A single
    /// verified version must not make the whole entry `Supported`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentVersionInfo {
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_channel: Option<String>,
}

impl ComponentCatalogEntry {
    /// The one business predicate both the catalog filter and every consumer
    /// must use. "Visible in the catalog" proves discovery only; a negative
    /// state is never a candidate, and an unknown state is conservative.
    pub fn can_try_install(&self) -> bool {
        match self.availability {
            // Old wire: a fully evidenced `supported` entry keeps its old
            // meaning when the additive flag is absent.
            AcquisitionAvailability::Supported => self.installable.unwrap_or(true),
            // New wire: compatibility unknown is opt-in. A missing flag never
            // silently becomes installable.
            AcquisitionAvailability::CompatibilityUnknown => self.installable.unwrap_or(false),
            AcquisitionAvailability::NotReleasedForGameVersion
            | AcquisitionAvailability::NotAdapted
            | AcquisitionAvailability::SourceRestricted
            | AcquisitionAvailability::CombinationConflict => false,
        }
    }

    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.id, "component id")?;
        require_text(&self.source_id, "component source_id")?;
        // A negative state claiming an install path is a contradictory shape:
        // refuse it here instead of making a consumer guess which field wins.
        if self.installable == Some(true)
            && matches!(
                self.availability,
                AcquisitionAvailability::NotReleasedForGameVersion
                    | AcquisitionAvailability::NotAdapted
                    | AcquisitionAvailability::SourceRestricted
                    | AcquisitionAvailability::CombinationConflict
            )
        {
            return Err(CommandError::invalid_argument(format!(
                "component {} is {} but claims installable=true; re-resolve the entry",
                self.id,
                self.availability.as_str()
            )));
        }
        // `Supported` claims full-flow evidence for a version/combination.
        // Without any concrete version there is no such combination, and one
        // verified version must not be generalized to the whole set.
        if self.availability == AcquisitionAvailability::Supported && self.versions.is_empty() {
            return Err(CommandError::invalid_argument(format!(
                "component {} claims full-flow support without any concrete version",
                self.id
            )));
        }
        Ok(())
    }
}

/// A version-scoped snapshot of the game/component catalog. `as_of` is an
/// opaque source freshness marker so the UI can show staleness; the launcher
/// never derives a support claim from the marker alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogSnapshot {
    pub game_version: String,
    pub source_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<String>,
    pub categories: Vec<CategoryCapability>,
    /// Dynamically discovered components, not a hardcoded whitelist.
    pub components: Vec<ComponentCatalogEntry>,
    /// M5-2B-1 (additive): machine-readable failures from individual catalog
    /// sources. A failed source is never turned into a missing component or
    /// into a silent empty list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<AcquisitionError>,
    /// Required when `components` and `failures` are both empty, so a network
    /// failure can never be presented as "no components available".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_reason: Option<String>,
}

impl CatalogSnapshot {
    /// Shape rules only. Solving compatibility is the app/2B job; this just
    /// refuses a catalog that silently mixes two game versions.
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.game_version, "catalog game_version")?;
        require_text(&self.source_id, "catalog source_id")?;
        let mut seen = HashSet::new();
        for capability in &self.categories {
            if !seen.insert(capability.category) {
                return Err(CommandError::invalid_argument(format!(
                    "duplicate category capability: {}",
                    capability.category.as_str()
                )));
            }
        }
        for entry in &self.components {
            // M0: the entry-level predicate owns the support/install shape,
            // so no consumer can bypass it with a local filter.
            entry.validate()?;
            if entry.game_version != self.game_version {
                return Err(CommandError::invalid_argument(format!(
                    "component {} was discovered for Minecraft {}, not {}; re-resolve the catalog and re-check the selection",
                    entry.id, entry.game_version, self.game_version
                )));
            }
        }
        // M5-2B-1: an unexplained empty catalog would let a swallowed network
        // error look like "this version has no components". Require an
        // explicit reason or the source failures themselves.
        if self.components.is_empty()
            && self.failures.is_empty()
            && self.empty_reason.as_deref().unwrap_or("").trim().is_empty()
        {
            return Err(CommandError::invalid_argument(
                "an empty component catalog must name an empty_reason or source failures; a failed fetch must be returned as an error",
            ));
        }
        Ok(())
    }

    /// Changing the selected Minecraft version invalidates the whole snapshot,
    /// including negative-state entries. The caller must re-query instead of
    /// keeping an old selection alive.
    pub fn selection_is_stale(&self, game_version: &str) -> bool {
        self.game_version != game_version
    }

    /// M0: one shared business predicate for every "can the player install
    /// this" filter. An old `Supported` entry keeps its old meaning; a new
    /// `CompatibilityUnknown` entry is only offered when it explicitly opts in.
    pub fn installable_components(&self) -> impl Iterator<Item = &ComponentCatalogEntry> {
        self.components
            .iter()
            .filter(|entry| entry.can_try_install())
    }
}

// ---------------------------------------------------------------------------
// M5-2B-1: real catalog requests, responses and command names (additive)
// ---------------------------------------------------------------------------

/// The two catalog commands both shells call. These strings are wire
/// authority: the Tauri shell registers exactly these invoke names and the CLI
/// routes to the same AppService methods, so no transport invents a second
/// command vocabulary.
pub const CATALOG_GAME_COMMAND: &str = "list_game_catalog";
pub const CATALOG_COMPONENT_COMMAND: &str = "query_component_catalog";

/// M2 community resources. The shells register exactly these invoke names, so
/// neither transport invents an alias for the same AppService method.
pub const RESOURCE_SEARCH_COMMAND: &str = "search_resources";
pub const RESOURCE_FILES_COMMAND: &str = "list_resource_files";
pub const RESOURCE_INSTALL_COMMAND: &str = "install_resource_file";
pub const RESOURCE_INSTALLED_COMMAND: &str = "list_installed_resources";
pub const RESOURCE_REMOVE_COMMAND: &str = "remove_resource_file";
pub const RESOURCE_ENABLED_COMMAND: &str = "set_resource_enabled";
pub const RESOURCE_WORLDS_COMMAND: &str = "list_resource_worlds";
/// M3: install an online modpack by downloading its `.mrpack` and importing it
/// through the existing local pipeline.
pub const MODPACK_INSTALL_COMMAND: &str = "install_modpack";

/// The official manifest's own release classification. `Unknown` keeps a new
/// source type visible instead of silently folding it into `Release`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameReleaseChannel {
    Release,
    Snapshot,
    Historical,
    Unknown,
}

impl GameReleaseChannel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Snapshot => "snapshot",
            Self::Historical => "historical",
            Self::Unknown => "unknown",
        }
    }
}

/// Bounds one response without turning the manifest into a version whitelist.
pub const GAME_CATALOG_LIMIT_MAX: u32 = 1000;

/// Request the official game version catalog. Absent `channel` means all
/// channels; absent `limit` means every version the source declares.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCatalogRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<GameReleaseChannel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

impl GameCatalogRequest {
    pub fn validate(&self) -> Result<(), CommandError> {
        if let Some(limit) = self.limit {
            if limit == 0 || limit > GAME_CATALOG_LIMIT_MAX {
                return Err(CommandError::invalid_argument(format!(
                    "game catalog limit must be 1..={GAME_CATALOG_LIMIT_MAX}, got {limit}"
                )));
            }
        }
        Ok(())
    }

    pub fn selects(&self, channel: GameReleaseChannel) -> bool {
        self.channel.map(|wanted| wanted == channel).unwrap_or(true)
    }
}

/// One official version. `released` is the source's own timestamp, so the UI
/// sorts by metadata rather than by the id string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameVersionEntry {
    pub id: String,
    pub channel: GameReleaseChannel,
    #[serde(default)]
    pub released: String,
}

/// The official version list. `versions` is the **already projected** result
/// for the request: sorting, `channel` and `limit` are applied once by the app
/// service, not again by CLI/React. A source failure is an error; a request
/// that legitimately selects nothing is a valid empty list with `empty_reason`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCatalogSnapshot {
    pub source_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_release: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_snapshot: Option<String>,
    pub versions: Vec<GameVersionEntry>,
    /// M0 (additive): present only when `versions` is empty because the
    /// request's filters matched nothing. Never set for a failed manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_reason: Option<String>,
}

impl GameCatalogSnapshot {
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.source_id, "game catalog source_id")?;
        if self.versions.is_empty() && self.empty_reason.as_deref().unwrap_or("").trim().is_empty()
        {
            return Err(CommandError::invalid_argument(
                "an empty game catalog must name an empty_reason; a failed manifest fetch must be returned as an error",
            ));
        }
        let mut seen = HashSet::new();
        for entry in &self.versions {
            require_text(&entry.id, "game version id")?;
            if !seen.insert(entry.id.as_str()) {
                return Err(CommandError::invalid_argument(format!(
                    "duplicate game version {} in the catalog",
                    entry.id
                )));
            }
        }
        Ok(())
    }

    /// The single projection used by the app service. CLI/React consume the
    /// already-projected `versions` and must not re-implement filtering.
    pub fn selected(
        &self,
        request: &GameCatalogRequest,
    ) -> impl Iterator<Item = &GameVersionEntry> {
        // Copy the request's scalars so the returned iterator borrows only
        // the snapshot, not the short-lived request reference.
        let channel = request.channel;
        let limit = request.limit.unwrap_or(u32::MAX) as usize;
        self.versions
            .iter()
            .filter(move |entry| {
                channel
                    .map(|wanted| wanted == entry.channel)
                    .unwrap_or(true)
            })
            .take(limit)
    }

    /// Produce the service response for one request. Only the app service
    /// calls this: its source snapshot is complete and sorted, and the
    /// projected snapshot is what every shell receives. A legitimate empty
    /// selection is labelled so it can never be confused with a bad manifest.
    pub fn projected(&self, request: &GameCatalogRequest) -> GameCatalogSnapshot {
        let versions: Vec<GameVersionEntry> = self.selected(request).cloned().collect();
        let empty_reason = if versions.is_empty() {
            let channel = request
                .channel
                .map(|value| value.as_str().to_string())
                .unwrap_or_else(|| "all".to_string());
            Some(format!(
                "the official manifest has versions, but none match channel {channel} within the requested limit"
            ))
        } else {
            None
        };
        GameCatalogSnapshot {
            source_id: self.source_id.clone(),
            as_of: self.as_of.clone(),
            latest_release: self.latest_release.clone(),
            latest_snapshot: self.latest_snapshot.clone(),
            versions,
            empty_reason,
        }
    }
}

/// Query the component catalog for one **exact** Minecraft version. An empty
/// `component_ids` means every component the sources can discover; ids are
/// source-owned strings, never a hardcoded launcher whitelist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentCatalogRequest {
    pub game_version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub component_ids: Vec<String>,
}

impl ComponentCatalogRequest {
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.game_version, "component catalog game_version")?;
        if self.game_version.trim() != self.game_version {
            return Err(CommandError::invalid_argument(
                "component catalog game_version must be an exact id without surrounding whitespace",
            ));
        }
        let mut seen = HashSet::new();
        for id in &self.component_ids {
            require_text(id, "component filter id")?;
            if !seen.insert(id.as_str()) {
                return Err(CommandError::invalid_argument(format!(
                    "duplicate component filter id {id}"
                )));
            }
        }
        Ok(())
    }

    pub fn wants(&self, id: &str) -> bool {
        self.component_ids.is_empty() || self.component_ids.iter().any(|wanted| wanted == id)
    }
}

// ---------------------------------------------------------------------------
// Query and pagination
// ---------------------------------------------------------------------------

pub const PAGE_LIMIT_MAX: u32 = 50;
pub const PAGE_LIMIT_DEFAULT: u32 = 20;

fn default_page_limit() -> u32 {
    PAGE_LIMIT_DEFAULT
}

/// Bounded paging, shared by every category that has a query endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRequest {
    #[serde(default)]
    pub offset: u32,
    #[serde(default = "default_page_limit")]
    pub limit: u32,
}

impl Default for PageRequest {
    fn default() -> Self {
        Self {
            offset: 0,
            limit: PAGE_LIMIT_DEFAULT,
        }
    }
}

impl PageRequest {
    pub fn validate(&self) -> Result<(), CommandError> {
        if self.limit == 0 || self.limit > PAGE_LIMIT_MAX {
            return Err(CommandError::invalid_argument(format!(
                "page limit must be between 1 and {PAGE_LIMIT_MAX}, got {}",
                self.limit
            )));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageInfo {
    pub offset: u32,
    pub limit: u32,
    /// `None` means the source does not report a total; it is not zero hits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(default)]
    pub has_more: bool,
}

/// The community catalog selected for a request. Project and file IDs are
/// meaningful only within this source.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResourceSource {
    #[default]
    #[serde(rename = "modrinth-v2")]
    Modrinth,
    #[serde(rename = "curseforge-v1")]
    CurseForge,
}

impl ResourceSource {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Modrinth => "modrinth-v2",
            Self::CurseForge => "curseforge-v1",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::Modrinth
    }
}

/// A search/browsing request. A loader filter is an open string supplied by
/// the source's capability, never an enum of allowed loaders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceQuery {
    #[serde(default, skip_serializing_if = "ResourceSource::is_default")]
    pub source: ResourceSource,
    pub category: AcquisitionCategory,
    #[serde(default)]
    pub search: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
    #[serde(default)]
    pub page: PageRequest,
}

impl ResourceQuery {
    pub fn validate(&self) -> Result<(), CommandError> {
        self.page.validate()?;
        if let Some(version) = &self.game_version {
            require_text(version, "query game_version")?;
        }
        Ok(())
    }
}

/// A search hit. A hit is **not** proof that a matching concrete file exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceProject {
    pub source_id: String,
    pub project_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub localized_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcmod_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloads: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub game_versions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loaders: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
}

/// An empty result must explain the active filters. A network/source failure
/// travels as a [`CommandError`] instead, never as an empty `items` list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceQueryResult {
    pub category: AcquisitionCategory,
    pub page: PageInfo,
    pub items: Vec<ResourceProject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_reason: Option<String>,
}

// ---------------------------------------------------------------------------
// Concrete files and dependencies
// ---------------------------------------------------------------------------

/// The source declares the hash algorithm. Existing verification is never
/// disabled to accommodate a new algorithm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceChecksum {
    pub algorithm: String,
    pub value: String,
}

impl ResourceChecksum {
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.algorithm, "checksum algorithm")?;
        require_text(&self.value, "checksum value")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyKind {
    Required,
    Optional,
    Incompatible,
    Embedded,
}

/// A dependency names a source project, an exact release, or both. On
/// Modrinth the pinned identifier is a version; other sources may name a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceDependency {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    pub kind: DependencyKind,
}

/// One exact file that can be installed. Project/version/file ids stay
/// separate so a search hit can never be mistaken for a file choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceFile {
    pub source_id: String,
    pub project_id: String,
    pub version_id: String,
    pub file_id: String,
    pub file_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloads: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub game_versions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loaders: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_channel: Option<String>,
    /// A restricted or unverifiable release may still be shown in the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum: Option<ResourceChecksum>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<ResourceDependency>,
    pub availability: AcquisitionAvailability,
}

impl ResourceFile {
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.source_id, "file source_id")?;
        require_text(&self.project_id, "file project_id")?;
        require_text(&self.version_id, "file version_id")?;
        require_text(&self.file_id, "file file_id")?;
        require_text(&self.file_name, "file file_name")?;
        if let Some(checksum) = &self.checksum {
            checksum.validate()?;
        }
        for dependency in &self.dependencies {
            if let Some(project) = &dependency.project_id {
                require_text(project, "dependency project_id")?;
            }
            if let Some(pin) = &dependency.file_id {
                require_text(pin, "dependency release id")?;
            }
            if dependency.project_id.is_none() && dependency.file_id.is_none() {
                return Err(CommandError::invalid_argument(
                    "dependency has no identifiable project or release",
                ));
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// DOWNLOAD-PACK M1: one-confirmation create + install (additive)
// ---------------------------------------------------------------------------

/// The one request a shell sends for "download and install this game".
/// The app owns the stable dedupe key and its persisted record; a shell never
/// rebuilds instance creation, retry state or a second install state machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateAndInstallRequest {
    /// Stable id of one player confirmation. Repeating the **same** request
    /// with this key is idempotent; a different request must use a new key.
    pub dedupe_key: String,
    pub instance: CreateInstanceRequest,
    /// Optional executable for loader installation only; never persisted as game Java.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installer_java: Option<PathBuf>,
    /// Optional install source policy; the persisted settings remain the
    /// default when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_mode: Option<SourceMode>,
}

impl CreateAndInstallRequest {
    pub fn validate(&self) -> Result<(), CommandError> {
        if self
            .installer_java
            .as_ref()
            .is_some_and(|p| p.as_os_str().is_empty())
        {
            return Err(CommandError::invalid_argument(
                "installer_java must not be empty",
            ));
        }
        let key = self.dedupe_key.trim();
        if key.is_empty() || key.len() > 128 {
            return Err(CommandError::invalid_argument(
                "create/install dedupe_key must be 1..=128 characters",
            ));
        }
        if !key.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b':' | b';')
        }) {
            return Err(CommandError::invalid_argument(
                "create/install dedupe_key must be a plain id without path separators",
            ));
        }
        require_text(&self.instance.name, "create/install instance name")?;
        require_text(&self.instance.version, "create/install game version")?;
        if self
            .instance
            .components
            .iter()
            .any(|component| component.id == "game")
        {
            return Err(CommandError::invalid_argument(
                "the base game comes from `version`; do not name a `game` component",
            ));
        }
        Ok(())
    }
}

/// The immediate result of one confirmation. Terminal truth still comes from
/// `status(job_id)` / `JobStatusSnapshot` and the job event channel; this
/// response never claims the install finished.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateAndInstallResponse {
    pub dedupe_key: String,
    pub instance_id: String,
    pub job_id: String,
    /// False when an earlier identical request already created the instance.
    pub created_now: bool,
    /// True when creation already happened and only the install job was
    /// (re)started after a failure or a restart.
    pub resumed: bool,
    /// Fingerprint of the exact request, so a different request cannot reuse
    /// this key without an explicit error.
    pub request_fingerprint: String,
}

// ---------------------------------------------------------------------------
// DOWNLOAD-PACK M2: real community source queries (additive)
// ---------------------------------------------------------------------------

/// List concrete files for one project on one **exact** game version. A
/// search hit is not a file choice; this request resolves the real versions,
/// loader compatibility, declared hash and dependencies from the source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceFilesRequest {
    #[serde(default, skip_serializing_if = "ResourceSource::is_default")]
    pub source: ResourceSource,
    pub project_id: String,
    pub game_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
    #[serde(default)]
    pub page: PageRequest,
}

impl ResourceFilesRequest {
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.project_id, "resource files project_id")?;
        require_text(&self.game_version, "resource files game_version")?;
        self.page.validate()?;
        if let Some(loader) = &self.loader {
            require_text(loader, "resource files loader")?;
        }
        Ok(())
    }
}

/// Concrete files from one real source. `empty_reason` explains a genuine
/// "no compatible file" result; a failed source request is a network error
/// instead of an empty list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceFilesResponse {
    pub source_id: String,
    pub project_id: String,
    pub game_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
    /// Loaders from all files for the selected Minecraft version, before filtering or paging.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_loaders: Vec<String>,
    pub page: PageInfo,
    pub files: Vec<ResourceFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<AcquisitionError>,
}

impl ResourceFilesResponse {
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.source_id, "resource files source_id")?;
        require_text(&self.project_id, "resource files project_id")?;
        for file in &self.files {
            file.validate()?;
            if !file.game_versions.iter().any(|v| v == &self.game_version) {
                return Err(CommandError::invalid_argument(format!(
                    "file {} was resolved for {:?}, not {}; re-resolve the selection",
                    file.file_id, file.game_versions, self.game_version
                )));
            }
            if let Some(loader) = &self.loader {
                if !file.loaders.iter().any(|value| value == loader) {
                    return Err(CommandError::invalid_argument(format!(
                        "file {} does not match loader {loader}",
                        file.file_id
                    )));
                }
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// DOWNLOAD-PACK M2: managed install of one concrete file (additive)
// ---------------------------------------------------------------------------

/// Where one file is installed. Categories are not interchangeable: each has
/// its own directory, a data pack belongs to one world, and the launcher must
/// never write into a world that is currently running.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResourceInstallTarget {
    Mods {
        instance_id: String,
    },
    ShaderPacks {
        instance_id: String,
    },
    ResourcePacks {
        instance_id: String,
    },
    DataPacks {
        instance_id: String,
        world_id: String,
    },
}

impl ResourceInstallTarget {
    pub fn instance_id(&self) -> &str {
        match self {
            Self::Mods { instance_id }
            | Self::ShaderPacks { instance_id }
            | Self::ResourcePacks { instance_id }
            | Self::DataPacks { instance_id, .. } => instance_id,
        }
    }

    pub fn validate(&self) -> Result<(), CommandError> {
        match self {
            Self::Mods { instance_id }
            | Self::ShaderPacks { instance_id }
            | Self::ResourcePacks { instance_id } => {
                require_text(instance_id, "target instance_id")
            }
            Self::DataPacks {
                instance_id,
                world_id,
            } => {
                require_text(instance_id, "target instance_id")?;
                require_text(world_id, "target world_id")?;
                if world_id.contains(['/', '\\', ':'])
                    || matches!(world_id.as_str(), "." | "..")
                    || world_id.trim() != world_id
                {
                    return Err(CommandError::invalid_argument(
                        "target world_id must be one plain world directory name",
                    ));
                }
                Ok(())
            }
        }
    }

    /// The one mapping from a target to the category the source must report.
    pub fn category(&self) -> AcquisitionCategory {
        match self {
            Self::Mods { .. } => AcquisitionCategory::Mod,
            Self::ShaderPacks { .. } => AcquisitionCategory::ShaderPack,
            Self::ResourcePacks { .. } => AcquisitionCategory::ResourcePack,
            Self::DataPacks { .. } => AcquisitionCategory::DataPack,
        }
    }

    /// Directory inside the instance's game directory.
    pub fn relative_dir(&self) -> String {
        match self {
            Self::Mods { .. } => "mods".to_string(),
            Self::ShaderPacks { .. } => "shaderpacks".to_string(),
            Self::ResourcePacks { .. } => "resourcepacks".to_string(),
            Self::DataPacks { world_id, .. } => format!("saves/{world_id}/datapacks"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceFileLabel {
    pub title: String,
    pub suffix: bool,
}

/// Install one concrete file that a previous `list_resource_files` answer
/// returned. The source is asked again for the exact bytes, so a listing is
/// never treated as a download authorization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceInstallRequest {
    /// Optional display label applied only to new files. File identity stays source/file_id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_label: Option<ResourceFileLabel>,
    #[serde(default, skip_serializing_if = "ResourceSource::is_default")]
    pub source: ResourceSource,
    pub instance_id: String,
    pub project_id: String,
    pub game_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
    /// The `file_id` of the exact version/file the player chose.
    pub file_id: String,
    /// The `sha1` the player saw. The install refuses when the source now
    /// reports different bytes instead of silently installing them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_sha1: Option<String>,
    /// Omit for the usual mod target; other categories name their target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ResourceInstallTarget>,
}

impl ResourceInstallRequest {
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.instance_id, "install instance_id")?;
        if let Some(target) = &self.target {
            target.validate()?;
            if target.instance_id() != self.instance_id {
                return Err(CommandError::invalid_argument(
                    "the install target names a different instance than the request",
                ));
            }
        }
        require_text(&self.project_id, "install project_id")?;
        require_text(&self.game_version, "install game_version")?;
        require_text(&self.file_id, "install file_id")?;
        if let Some(loader) = &self.loader {
            require_text(loader, "install loader")?;
        }
        if let Some(sha1) = &self.expected_sha1 {
            if sha1.len() != 40 || !sha1.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(CommandError::invalid_argument(
                    "install expected_sha1 must be 40 hexadecimal characters",
                ));
            }
        }
        Ok(())
    }
}

/// What one declared dependency means for this instance right now. A required
/// dependency that is not installed blocks the install; the player resolves it
/// explicitly rather than the launcher bundling something they did not choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyState {
    Installed,
    Missing,
    /// A related source receipt exists but its current file cannot be verified.
    Unverified,
    Incompatible,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyReport {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    pub kind: DependencyKind,
    pub state: DependencyState,
}

fn default_true() -> bool {
    true
}

/// The managed receipt for one installed file. It names the exact bytes and
/// the exact relative path, so enable/disable/remove act on evidence instead
/// of guessing from file names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceReceipt {
    pub receipt_id: String,
    pub instance_id: String,
    pub source_id: String,
    pub project_id: String,
    /// Display-only project icon from the provider; older receipts have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_icon_url: Option<String>,
    pub version_id: String,
    pub file_id: String,
    pub file_name: String,
    /// Relative to the instance's game directory, e.g. `mods/example.jar`.
    pub relative_path: String,
    pub sha1: String,
    pub size_bytes: u64,
    pub game_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
    /// False when the file is kept on disk but renamed out of the active set.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Source-declared dependencies used by install and managed enable/remove.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<ResourceDependency>,
    pub installed_unix_ms: u64,
}

impl ResourceReceipt {
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.receipt_id, "receipt receipt_id")?;
        require_text(&self.instance_id, "receipt instance_id")?;
        require_text(&self.source_id, "receipt source_id")?;
        require_text(&self.project_id, "receipt project_id")?;
        require_text(&self.file_id, "receipt file_id")?;
        require_text(&self.file_name, "receipt file_name")?;
        require_text(&self.relative_path, "receipt relative_path")?;
        if self.sha1.len() != 40 {
            return Err(CommandError::invalid_argument(
                "receipt sha1 must be 40 hexadecimal characters",
            ));
        }
        if self.relative_path.starts_with(['/', '\\'])
            || self.relative_path.contains(':')
            || self
                .relative_path
                .split(['/', '\\'])
                .any(|part| matches!(part, "." | ".."))
        {
            return Err(CommandError::invalid_argument(
                "receipt relative_path must stay inside the instance",
            ));
        }
        Ok(())
    }
}

/// Install one online modpack. The pack document owns the game and loader
/// facts, so no game version or loader is supplied here: the request names the
/// exact source file and the import pipeline does the rest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModpackInstallRequest {
    #[serde(default, skip_serializing_if = "ResourceSource::is_default")]
    pub source: ResourceSource,
    pub project_id: String,
    pub file_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The `sha1` the caller saw; a changed source hash is refused before the
    /// pack is downloaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_sha1: Option<String>,
    /// Confirmation for a named predecessor, bound to the reviewed archive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_from: Option<crate::PackUpdateBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<PathBuf>,
}

impl ModpackInstallRequest {
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.project_id, "modpack project_id")?;
        require_text(&self.file_id, "modpack file_id")?;
        if let Some(name) = &self.name {
            require_text(name, "modpack name")?;
        }
        if let Some(sha1) = &self.expected_sha1 {
            if sha1.len() != 40 || !sha1.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(CommandError::invalid_argument(
                    "modpack expected_sha1 must be 40 hexadecimal characters",
                ));
            }
        }
        Ok(())
    }
}

/// Name one managed file by its receipt. Removing or toggling acts on the
/// receipt, never on a guess from a file name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceHandleRequest {
    pub instance_id: String,
    pub receipt_id: String,
}

/// Warnings belong to the operation, never to a persistent source receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceToggleOutcome {
    #[serde(flatten)]
    pub receipt: ResourceReceipt,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependency_warnings: Vec<String>,
}

impl std::ops::Deref for ResourceToggleOutcome {
    type Target = ResourceReceipt;
    fn deref(&self) -> &Self::Target {
        &self.receipt
    }
}

/// Read-only comparison of one receipt and its expected active/disabled file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceFileCheck {
    Verified,
    Modified,
    Missing,
    PlacementMismatch,
}

impl ResourceHandleRequest {
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.instance_id, "resource instance_id")?;
        validate_receipt_id(&self.receipt_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceSetEnabledRequest {
    pub instance_id: String,
    pub receipt_id: String,
    pub enabled: bool,
}

impl ResourceSetEnabledRequest {
    pub fn validate(&self) -> Result<(), CommandError> {
        require_text(&self.instance_id, "resource instance_id")?;
        validate_receipt_id(&self.receipt_id)
    }
}

// CLI/invoke input becomes a receipt filename: accept the actual generated id,
// never an arbitrary path. Disk receipt contents are validated once on read.
fn validate_receipt_id(id: &str) -> Result<(), CommandError> {
    if id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(CommandError::invalid_argument(
            "resource receipt_id must be the 40-character receipt id",
        ))
    }
}

/// Every managed file of one instance. Unmanaged files are not listed: the
/// launcher reports what it wrote, not what it guessed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceInstalledResponse {
    pub instance_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub receipts: Vec<ResourceReceipt>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependency_warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceInstallResponse {
    pub instance_id: String,
    pub receipt: ResourceReceipt,
    /// True when the same bytes were already installed, so no download ran.
    pub reused: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<DependencyReport>,
}

// ---------------------------------------------------------------------------
// Task references and structured failures
// ---------------------------------------------------------------------------

/// Structured reason for an acquisition failure. The four component states
/// (`NotReleasedForGameVersion`, `NotAdapted`, `SourceRestricted`,
/// `CombinationConflict`) stay distinct here too, alongside the failure
/// specific to a submission. Real network/cancellation/credential errors keep
/// using the existing [`CommandError`] codes directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionFailureReason {
    NoTargetSelected,
    TargetChanged,
    NoCompatibleFile,
    NotReleasedForGameVersion,
    NotAdapted,
    SourceRestricted,
    CombinationConflict,
    CompatibilityUnknown,
    DependencyMissing,
    DependencyConflict,
    ChecksumMismatch,
    /// One install job at a time; keep the draft and do not fake a queue.
    InstallBusy,
    DuplicateSubmission,
    /// Creation succeeded but installation failed: keep the resumable record,
    /// do not create a new instance and do not mark anything installed.
    CreateSucceededInstallFailed,
    /// The category is recognized but its fields arrive in a later package.
    CategoryExtensionPending,
    /// M5-2B-1: a catalog source could not be reached, timed out or failed
    /// every configured candidate. The caller gets an error; it must never be
    /// turned into an empty catalog or a "no components" result.
    CatalogUnavailable,
    /// M5-2B-1: a catalog source answered with an unparseable or wrong-shaped
    /// document. Distinct from a transport failure and from "no release".
    CatalogResponseInvalid,
}

impl AcquisitionFailureReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoTargetSelected => "no_target_selected",
            Self::TargetChanged => "target_changed",
            Self::NoCompatibleFile => "no_compatible_file",
            Self::NotReleasedForGameVersion => "not_released_for_game_version",
            Self::NotAdapted => "not_adapted",
            Self::SourceRestricted => "source_restricted",
            Self::CombinationConflict => "combination_conflict",
            Self::CompatibilityUnknown => "compatibility_unknown",
            Self::DependencyMissing => "dependency_missing",
            Self::DependencyConflict => "dependency_conflict",
            Self::ChecksumMismatch => "checksum_mismatch",
            Self::InstallBusy => "install_busy",
            Self::DuplicateSubmission => "duplicate_submission",
            Self::CreateSucceededInstallFailed => "create_succeeded_install_failed",
            Self::CategoryExtensionPending => "category_extension_pending",
            Self::CatalogUnavailable => "catalog_unavailable",
            Self::CatalogResponseInvalid => "catalog_response_invalid",
        }
    }

    /// The one mapping onto the existing wire error vocabulary. No new
    /// `ErrorCode` variant is needed, so old peers keep their code strings.
    pub fn error_code(self) -> ErrorCode {
        match self {
            Self::NoTargetSelected
            | Self::TargetChanged
            | Self::DuplicateSubmission
            | Self::CategoryExtensionPending => ErrorCode::InvalidArgument,
            // Source/transport failures keep the existing network code: they
            // are not install outcomes and must not be rendered as empty data.
            Self::CatalogUnavailable | Self::CatalogResponseInvalid => ErrorCode::NetworkFailed,
            _ => ErrorCode::InstallFailed,
        }
    }

    /// A resumable/re-submittable failure. Source restrictions are never
    /// retryable by bypassing the source's conditions.
    pub fn retryable(self) -> bool {
        matches!(
            self,
            Self::InstallBusy
                | Self::DependencyMissing
                | Self::CreateSucceededInstallFailed
                // A transient catalog fetch may be retried; a malformed
                // answer will not improve by repeating the same request.
                | Self::CatalogUnavailable
        )
    }
}

/// A structured acquisition failure. `code`/`message` are the same wire
/// fields as [`CommandError`], with machine-readable reason and retryability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcquisitionError {
    pub code: ErrorCode,
    pub reason: AcquisitionFailureReason,
    pub message: String,
    pub retryable: bool,
}

impl AcquisitionError {
    pub fn new(reason: AcquisitionFailureReason, message: impl Into<String>) -> Self {
        Self {
            code: reason.error_code(),
            retryable: reason.retryable(),
            reason,
            message: message.into(),
        }
    }

    /// The existing shell/IPC error shape stays authoritative.
    pub fn to_command_error(&self) -> CommandError {
        CommandError::new(self.code, self.message.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::{json, Value};
    use std::fmt::Debug;

    fn samples() -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/m5/acquisition-samples.json");
        serde_json::from_slice(&std::fs::read(&path).unwrap_or_else(|error| {
            panic!("read fixture {}: {error}", path.display());
        }))
        .unwrap()
    }

    fn section(name: &str) -> Value {
        samples()
            .get(name)
            .cloned()
            .unwrap_or_else(|| panic!("missing sample section {name}"))
    }

    /// A frozen sample must deserialize, re-serialize to the exact same wire
    /// object, and survive a second read. This is the guard a TS/Tauri mirror
    /// consumes; a field change here requires a new frozen sample.
    fn frozen<T>(name: &str) -> T
    where
        T: DeserializeOwned + Serialize + PartialEq + Debug,
    {
        let value = section(name);
        let parsed: T = serde_json::from_value(value.clone()).unwrap();
        let encoded = serde_json::to_value(&parsed).unwrap();
        assert_eq!(encoded, value, "frozen wire shape changed for `{name}`");
        let reread: T = serde_json::from_value(encoded).unwrap();
        assert_eq!(reread, parsed);
        parsed
    }

    #[test]
    fn all_sections_round_trip_without_inventing_fields() {
        let _catalog: CatalogSnapshot = frozen("catalog");
        let _query: ResourceQuery = frozen("query");
        let _result: ResourceQueryResult = frozen("query_result");
        let _empty: ResourceQueryResult = frozen("empty_result");
        let _file: ResourceFile = frozen("file");
        let mut wire_errors = section("errors");
        let array = wire_errors.as_array_mut().unwrap();
        let preview_error = array
            .iter_mut()
            .find(|error| error["reason"] == "create_succeeded_install_failed")
            .unwrap();
        // The preview fixture still carries its example task for the TS parser.
        assert!(preview_error
            .as_object_mut()
            .unwrap()
            .remove("task")
            .is_some());
        let errors: Vec<AcquisitionError> = serde_json::from_value(wire_errors.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&errors).unwrap(),
            wire_errors,
            "frozen error samples changed wire shape"
        );
        assert!(errors.len() >= 10);
    }

    #[test]
    fn the_catalog_is_version_scoped_and_discovers_components_dynamically() {
        let catalog: CatalogSnapshot = frozen("catalog");
        catalog.validate().unwrap();
        assert_eq!(catalog.game_version, "1.20.1");
        // Sample ids are data, not a whitelist: no enum in the contract.
        assert!(catalog.components.len() >= 5);
        assert!(catalog
            .components
            .iter()
            .all(|e| e.game_version == catalog.game_version));
        assert_eq!(
            catalog.installable_components().count(),
            1,
            "visible in the catalog is not the same as installable"
        );

        let mut stale = catalog.clone();
        stale.game_version = "1.21.1".to_string();
        let error = stale.validate().unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("re-resolve"), "{error}");
    }

    #[test]
    fn the_four_negative_states_are_distinct_from_supported_and_unknown() {
        let states = [
            AcquisitionAvailability::Supported,
            AcquisitionAvailability::NotReleasedForGameVersion,
            AcquisitionAvailability::NotAdapted,
            AcquisitionAvailability::SourceRestricted,
            AcquisitionAvailability::CombinationConflict,
            AcquisitionAvailability::CompatibilityUnknown,
        ];
        let strings: Vec<&str> = states.iter().map(|state| state.as_str()).collect();
        assert_eq!(strings.len(), 6);
        let unique: HashSet<&str> = strings.iter().copied().collect();
        assert_eq!(unique.len(), 6);
        for state in states {
            assert_eq!(
                state.is_installable(),
                state == AcquisitionAvailability::Supported
            );
        }
        let catalog: CatalogSnapshot = frozen("catalog");
        let present: HashSet<AcquisitionAvailability> =
            catalog.components.iter().map(|e| e.availability).collect();
        for expected in [
            AcquisitionAvailability::NotReleasedForGameVersion,
            AcquisitionAvailability::NotAdapted,
            AcquisitionAvailability::SourceRestricted,
            AcquisitionAvailability::CombinationConflict,
        ] {
            assert!(present.contains(&expected), "missing state {expected:?}");
        }
    }

    #[test]
    fn the_other_four_categories_name_their_extension_point() {
        let catalog: CatalogSnapshot = frozen("catalog");
        assert_eq!(catalog.categories.len(), 6);
        for capability in &catalog.categories {
            match capability.category {
                AcquisitionCategory::Game | AcquisitionCategory::Mod => {
                    assert_eq!(capability.availability, CategoryAvailability::FirstSlice);
                    assert!(capability.extension.is_none());
                }
                other => {
                    assert_eq!(
                        capability.availability,
                        CategoryAvailability::ExtensionPending,
                        "{other:?} must point at a later package"
                    );
                    assert!(capability
                        .extension
                        .as_deref()
                        .unwrap_or("")
                        .starts_with("M5-2"));
                }
            }
        }
        // A data pack must not inherit a meaningless loader filter.
        let data_pack = catalog
            .categories
            .iter()
            .find(|c| c.category == AcquisitionCategory::DataPack)
            .unwrap();
        assert!(!data_pack.filter_dimensions.iter().any(|d| d == "loader"));
    }

    #[test]
    fn unknown_enum_strings_are_rejected_instead_of_guessed() {
        let bad_category = serde_json::from_value::<ResourceQuery>(json!({
            "category": "texture_pack", "page": {"offset": 0, "limit": 20}
        }))
        .unwrap_err();
        assert!(bad_category.is_data(), "{bad_category}");
        let bad_state = serde_json::from_value::<ResourceFile>(json!({
            "source_id": "s", "project_id": "p", "version_id": "v", "file_id": "f",
            "file_name": "f.jar", "checksum": {"algorithm": "sha1", "value": "a"},
            "availability": "not_supported"
        }))
        .unwrap_err();
        assert!(bad_state.is_data(), "{bad_state}");
    }

    #[test]
    fn paging_has_a_bounded_default_and_rejects_zero_or_oversized_limits() {
        assert_eq!(PageRequest::default().limit, PAGE_LIMIT_DEFAULT);
        assert!(PageRequest::default().validate().is_ok());
        for limit in [0, PAGE_LIMIT_MAX + 1] {
            let error = PageRequest { offset: 0, limit }.validate().unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidArgument);
        }
        let query: ResourceQuery = frozen("query");
        query.validate().unwrap();
        assert_eq!(query.page.limit, 20);
    }

    #[test]
    fn an_empty_result_explains_filters_and_is_not_a_network_failure() {
        let empty: ResourceQueryResult = frozen("empty_result");
        assert!(empty.items.is_empty());
        assert_eq!(empty.page.total, Some(0));
        assert!(empty
            .empty_reason
            .as_deref()
            .unwrap_or("")
            .contains("1.20.1"));
    }

    #[test]
    fn a_concrete_file_keeps_ids_hash_and_dependencies() {
        let file: ResourceFile = frozen("file");
        file.validate().unwrap();
        assert_eq!(file.checksum.as_ref().unwrap().algorithm, "sha1");
        assert_eq!(file.availability, AcquisitionAvailability::Supported);
        assert!(file
            .dependencies
            .iter()
            .any(|d| d.kind == DependencyKind::Required));
        assert!(file
            .dependencies
            .iter()
            .any(|d| d.kind == DependencyKind::Incompatible));
    }

    #[test]
    fn error_samples_cover_target_busy_dedupe_and_the_four_availability_reasons() {
        let errors: Vec<AcquisitionError> = serde_json::from_value(section("errors")).unwrap();
        let reasons: HashSet<AcquisitionFailureReason> = errors.iter().map(|e| e.reason).collect();
        for expected in [
            AcquisitionFailureReason::NoTargetSelected,
            AcquisitionFailureReason::TargetChanged,
            AcquisitionFailureReason::NoCompatibleFile,
            AcquisitionFailureReason::InstallBusy,
            AcquisitionFailureReason::DuplicateSubmission,
            AcquisitionFailureReason::CreateSucceededInstallFailed,
            AcquisitionFailureReason::NotReleasedForGameVersion,
            AcquisitionFailureReason::NotAdapted,
            AcquisitionFailureReason::SourceRestricted,
            AcquisitionFailureReason::CombinationConflict,
            AcquisitionFailureReason::CategoryExtensionPending,
        ] {
            assert!(
                reasons.contains(&expected),
                "missing error sample {expected:?}"
            );
        }
        for error in &errors {
            assert_eq!(error.code, error.reason.error_code());
            assert_eq!(error.retryable, error.reason.retryable());
            assert!(!error.message.is_empty());
        }
    }

    #[test]
    fn old_requests_keep_their_existing_defaults() {
        // The frozen shapes are additive: an old install request has none of
        // the new fields and still reads exactly as before.
        let old_create: crate::CreateInstanceRequest = serde_json::from_value(json!({
            "name": "demo", "version": "1.20.1"
        }))
        .unwrap();
        assert!(old_create.components.is_empty());
        assert!(old_create.source.is_none());
    }

    #[test]
    fn the_2b1_catalog_samples_round_trip_and_validate() {
        let game_request: GameCatalogRequest = frozen("game_catalog_request");
        game_request.validate().unwrap();
        let game: GameCatalogSnapshot = frozen("game_catalog");
        game.validate().unwrap();
        assert!(game
            .versions
            .iter()
            .any(|version| version.channel == GameReleaseChannel::Release));
        assert!(game
            .versions
            .iter()
            .any(|version| version.channel == GameReleaseChannel::Snapshot));
        let component_request: ComponentCatalogRequest = frozen("component_catalog_request");
        component_request.validate().unwrap();
        assert_eq!(component_request.game_version, "1.20.1");
        let components: CatalogSnapshot = frozen("component_catalog");
        components.validate().unwrap();
        assert!(!components.failures.is_empty());
        assert_eq!(CATALOG_GAME_COMMAND, "list_game_catalog");
        assert_eq!(CATALOG_COMPONENT_COMMAND, "query_component_catalog");
    }

    #[test]
    fn an_unexplained_empty_component_catalog_is_refused() {
        let mut snapshot: CatalogSnapshot = frozen("component_catalog");
        snapshot.components.clear();
        snapshot.failures.clear();
        snapshot.empty_reason = None;
        let error = snapshot.validate().unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("empty_reason"), "{error}");
        snapshot.empty_reason = Some("no component source is configured for this version".into());
        assert!(snapshot.validate().is_ok());
        snapshot.empty_reason = None;
        snapshot.failures.push(AcquisitionError::new(
            AcquisitionFailureReason::CatalogUnavailable,
            "source timed out",
        ));
        assert!(
            snapshot.validate().is_ok(),
            "an explicit source failure explains the empty list"
        );
    }

    #[test]
    fn a_version_change_invalidates_the_whole_selection() {
        let snapshot: CatalogSnapshot = frozen("catalog");
        assert!(!snapshot.selection_is_stale("1.20.1"));
        assert!(snapshot.selection_is_stale("1.20.2"));
        assert!(snapshot.selection_is_stale("1.21.1"));
    }

    #[test]
    fn catalog_failures_are_distinct_from_no_result_and_install_errors() {
        let unavailable = AcquisitionError::new(
            AcquisitionFailureReason::CatalogUnavailable,
            "GET https://example.test/catalog timed out; no catalog was returned",
        );
        assert_eq!(unavailable.code, ErrorCode::NetworkFailed);
        assert_eq!(unavailable.reason.as_str(), "catalog_unavailable");
        assert!(unavailable.retryable);
        let invalid = AcquisitionError::new(
            AcquisitionFailureReason::CatalogResponseInvalid,
            "the catalog source returned invalid json",
        );
        assert_eq!(invalid.code, ErrorCode::NetworkFailed);
        assert!(!invalid.retryable);
        assert!(!AcquisitionFailureReason::NotReleasedForGameVersion.retryable());
        let errors: Vec<AcquisitionError> = serde_json::from_value(section("errors")).unwrap();
        let reasons: HashSet<&str> = errors.iter().map(|error| error.reason.as_str()).collect();
        assert!(reasons.contains("catalog_unavailable"));
        assert!(reasons.contains("catalog_response_invalid"));
        for error in &errors {
            assert_eq!(error.code, error.reason.error_code());
            assert_eq!(error.retryable, error.reason.retryable());
        }
    }

    #[test]
    fn catalog_requests_reject_loose_versions_and_unbounded_limits() {
        assert!(ComponentCatalogRequest {
            game_version: "1.20.1".into(),
            component_ids: Vec::new(),
        }
        .validate()
        .is_ok());
        for game_version in [" 1.20.1", "1.20.1 ", " "] {
            let padded = ComponentCatalogRequest {
                game_version: game_version.into(),
                component_ids: Vec::new(),
            };
            assert_eq!(
                padded.validate().unwrap_err().code,
                ErrorCode::InvalidArgument,
                "{game_version:?} must not be accepted as an exact version"
            );
        }
        let duplicate = ComponentCatalogRequest {
            game_version: "1.20.1".into(),
            component_ids: vec!["example-loader-a".into(), "example-loader-a".into()],
        };
        assert_eq!(
            duplicate.validate().unwrap_err().code,
            ErrorCode::InvalidArgument
        );
        for limit in [Some(0), Some(GAME_CATALOG_LIMIT_MAX + 1)] {
            assert_eq!(
                GameCatalogRequest {
                    channel: None,
                    limit
                }
                .validate()
                .unwrap_err()
                .code,
                ErrorCode::InvalidArgument
            );
        }
        assert!(GameCatalogRequest {
            channel: None,
            limit: Some(1),
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn unknown_catalog_channel_strings_are_rejected() {
        let bad = serde_json::from_value::<GameCatalogRequest>(json!({"channel": "preview"}))
            .unwrap_err();
        assert!(bad.is_data(), "{bad}");
        let game: GameCatalogSnapshot = frozen("game_catalog");
        let releases: Vec<_> = game
            .selected(&GameCatalogRequest {
                channel: Some(GameReleaseChannel::Release),
                limit: None,
            })
            .collect();
        assert!(!releases.is_empty());
        assert!(releases
            .iter()
            .all(|version| version.channel == GameReleaseChannel::Release));
        assert_eq!(
            game.selected(&GameCatalogRequest {
                channel: None,
                limit: Some(2),
            })
            .count(),
            2
        );
    }

    #[test]
    fn m0_installable_is_a_separate_predicate_with_conservative_defaults() {
        let snapshot: CatalogSnapshot = frozen("component_catalog");
        snapshot.validate().unwrap();
        let supported = snapshot
            .components
            .iter()
            .find(|entry| entry.id == "example-loader-a")
            .unwrap();
        assert_eq!(supported.installable, Some(true));
        assert!(supported.can_try_install());

        let tryable = snapshot
            .components
            .iter()
            .find(|entry| entry.id == "example-tryable")
            .unwrap();
        assert_eq!(
            tryable.availability,
            AcquisitionAvailability::CompatibilityUnknown
        );
        assert_eq!(tryable.installable, Some(true));
        assert!(tryable.can_try_install(), "explicit opt-in");
        assert!(
            !tryable.availability.is_installable(),
            "compat unknown is never full-flow verified support"
        );

        let unknown = snapshot
            .components
            .iter()
            .find(|entry| entry.id == "example-unknown")
            .unwrap();
        assert_eq!(unknown.installable, None);
        assert!(
            !unknown.can_try_install(),
            "an old-wire unknown entry must not become installable"
        );
        for negative in ["example-loader-b", "example-bridge", "example-restricted"] {
            let entry = snapshot
                .components
                .iter()
                .find(|entry| entry.id == negative)
                .unwrap();
            assert!(!entry.can_try_install(), "{negative}");
        }
        let offered: Vec<&str> = snapshot
            .installable_components()
            .map(|entry| entry.id.as_str())
            .collect();
        assert_eq!(offered, vec!["example-loader-a", "example-tryable"]);
    }

    #[test]
    fn m0_contradictory_or_unbacked_entries_are_refused() {
        let mut negative: ComponentCatalogEntry = frozen::<CatalogSnapshot>("component_catalog")
            .components
            .into_iter()
            .find(|entry| entry.id == "example-loader-b")
            .unwrap();
        negative.installable = Some(true);
        let error = negative.validate().unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("installable=true"), "{error}");
        let mut snapshot: CatalogSnapshot = frozen("component_catalog");
        snapshot.components.push(negative);
        assert!(
            snapshot.validate().is_err(),
            "the catalog filter must not carry a contradictory entry"
        );

        let mut supported: ComponentCatalogEntry = frozen::<CatalogSnapshot>("component_catalog")
            .components
            .into_iter()
            .find(|entry| entry.id == "example-loader-a")
            .unwrap();
        supported.versions.clear();
        let error = supported.validate().unwrap_err();
        assert!(
            error.message.contains("without any concrete version"),
            "{error}"
        );
    }

    #[test]
    fn m0_a_projected_empty_game_catalog_is_labelled_not_a_source_failure() {
        let full: GameCatalogSnapshot = frozen("game_catalog");
        let empty = full.projected(&GameCatalogRequest {
            channel: Some(GameReleaseChannel::Unknown),
            limit: Some(2),
        });
        assert!(empty.versions.is_empty());
        assert!(empty.empty_reason.is_some());
        empty.validate().unwrap();
        let mut unexplained = empty.clone();
        unexplained.empty_reason = None;
        assert!(
            unexplained.validate().is_err(),
            "an unexplained empty list is still a source failure"
        );

        let partial = full.projected(&GameCatalogRequest {
            channel: Some(GameReleaseChannel::Release),
            limit: Some(1),
        });
        assert_eq!(partial.versions.len(), 1);
        assert!(partial.empty_reason.is_none());
        partial.validate().unwrap();
    }
}
