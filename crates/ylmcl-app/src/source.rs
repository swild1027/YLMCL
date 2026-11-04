//! Version sources: the one place that turns a requested game/loader
//! combination into the documents the planner needs.
//!
//! `core` stays offline. This module fetches, decides which documents make the
//! root -> parent chain, and records which source produced them. Install and
//! launch only consume the resulting graph, so adding a source does not change
//! transactions, accounts or download retry rules.

use std::collections::HashSet;

use serde_json::Value;
use ylmcl_contract::{
    CommandError, ErrorCode, InstanceComponent, InstanceSource, InstanceSourceKind, SourceMode,
};
use ylmcl_core::{ChecksumPolicy, LoaderKind, LoaderSelection};
use ylmcl_download::{mirror::mirror_url, CancelToken};

use crate::AppConfig;

pub const DEFAULT_FABRIC_META_URL: &str = "https://meta.fabricmc.net/v2/versions/loader";
pub const DEFAULT_FORGE_MAVEN_URL: &str = "https://maven.minecraftforge.net";
pub const DEFAULT_NEOFORGE_MAVEN_URL: &str = "https://maven.neoforged.net/releases";
pub(crate) const FABRIC_COMPONENT: &str = "fabric";
pub(crate) const FORGE_COMPONENT: &str = "forge";
pub(crate) const NEOFORGE_COMPONENT: &str = "neoforge";
pub(crate) const FABRIC_SOURCE_ID: &str = "fabric-meta";
pub(crate) const FORGE_SOURCE_ID: &str = "forge-maven";
pub(crate) const NEOFORGE_SOURCE_ID: &str = "neoforge-maven";
pub(crate) const FABRIC_PROFILE_ADAPTER: &str = "fabric-loader-profile-v2";
pub(crate) const FORGE_PROFILE_ADAPTER: &str = "forge-installer-v1";
pub(crate) const NEOFORGE_PROFILE_ADAPTER: &str = "neoforge-installer-v1";
/// A local `.mrpack` import. Its loader component comes from the pack's
/// declared dependency, not from a network profile.
pub(crate) const MODRINTH_ADAPTER: &str = "modrinth-mrpack-v1";

/// Whether one persisted source record is the right origin for a loader id.
pub(crate) fn loader_matches_source(loader_id: &str, adapter: Option<&str>) -> bool {
    match adapter {
        Some(FABRIC_PROFILE_ADAPTER) => loader_id == FABRIC_COMPONENT,
        Some(FORGE_PROFILE_ADAPTER) => loader_id == FORGE_COMPONENT,
        Some(NEOFORGE_PROFILE_ADAPTER) => loader_id == NEOFORGE_COMPONENT,
        Some(MODRINTH_ADAPTER) => matches!(
            loader_id,
            FABRIC_COMPONENT | FORGE_COMPONENT | NEOFORGE_COMPONENT
        ),
        _ => false,
    }
}

/// The verified installer jar and the documents it carries.
///
/// The bytes stay in memory for this job only. The executor writes them to a
/// per-instance installer cache; nothing here touches an instance or a
/// download cache.
pub(crate) struct InstallerMaterial {
    pub(crate) url: String,
    pub(crate) sha1: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) install_profile: Value,
    pub(crate) base_version: String,
    /// The base game's own version document; the installer needs its client
    /// jar as `{MINECRAFT_JAR}`.
    pub(crate) base_document: Value,
}

/// The documents one resolved source contributes to the version graph.
pub(crate) struct ResolvedSource {
    /// The id the installed marker is written under; launch reads the same id.
    pub(crate) root_id: String,
    /// Root first, then every declared parent. The graph is built from these.
    pub(crate) documents: Vec<(String, Value)>,
    /// How the planner must treat checksums this source declares.
    pub(crate) checksum_policy: ChecksumPolicy,
    /// What the plan must expect to find; Auto would hide a source mismatch.
    pub(crate) loader: LoaderSelection,
    /// Present for installer-backed loaders (Forge/NeoForge). Vanilla and
    /// Fabric have none.
    pub(crate) installer: Option<InstallerMaterial>,
}

pub(crate) fn cancellation_error(stage: &str) -> CommandError {
    CommandError::new(
        ErrorCode::Cancelled,
        format!("the install was cancelled {stage}"),
    )
}

pub(crate) fn check_cancel(cancel: &CancelToken, stage: &str) -> Result<(), CommandError> {
    if cancel.is_cancelled() {
        Err(cancellation_error(stage))
    } else {
        Ok(())
    }
}

/// One metadata request that stops as soon as the job is cancelled. Dropping
/// the request future aborts the in-flight HTTP exchange.
async fn fetch_json_cancellable(
    client: &reqwest::Client,
    url: &str,
    cancel: &CancelToken,
) -> Result<Value, CommandError> {
    check_cancel(cancel, "before a metadata request")?;
    tokio::select! {
        biased;
        _ = cancel.wait() => Err(cancellation_error("while fetching metadata")),
        result = crate::metadata::fetch_json(client, url) => result,
    }
}

/// The source record for a Fabric loader profile.
pub(crate) fn fabric_source() -> InstanceSource {
    InstanceSource {
        kind: InstanceSourceKind::ThirdParty,
        id: FABRIC_SOURCE_ID.to_string(),
        adapter: Some(FABRIC_PROFILE_ADAPTER.to_string()),
        note: None,
    }
}

/// The loader component a request names, if any. Only the implemented loaders
/// are accepted, each at one exact version; anything else is refused instead
/// of being installed as vanilla.
pub(crate) fn loader_component(
    components: &[InstanceComponent],
) -> Result<Option<&InstanceComponent>, CommandError> {
    let mut found: Option<&InstanceComponent> = None;
    for component in components {
        if component.id == "game" {
            continue;
        }
        if !matches!(
            component.id.as_str(),
            FABRIC_COMPONENT | FORGE_COMPONENT | NEOFORGE_COMPONENT
        ) {
            return Err(CommandError::invalid_argument(format!(
                "component {} {} is not supported by this build; only an exact fabric, forge, or neoforge loader can be installed",
                component.id, component.version
            )));
        }
        if component.version.trim().is_empty() {
            return Err(CommandError::invalid_argument(format!(
                "the {} component needs an exact loader version",
                component.id
            )));
        }
        if found.is_some() {
            return Err(CommandError::invalid_argument(
                "an instance may declare only one loader component; refusing to guess which loader wins",
            ));
        }
        found = Some(component);
    }
    Ok(found)
}

/// Resolve the requested game version (plus optional loader component) into
/// the root document and its parent chain.
pub(crate) async fn resolve(
    client: &reqwest::Client,
    config: &AppConfig,
    game_version: &str,
    components: &[InstanceComponent],
    installer_sha1: Option<&str>,
    source_mode: SourceMode,
    cancel: &CancelToken,
) -> Result<ResolvedSource, CommandError> {
    let game_version = game_version.trim();
    validate_segment(game_version, "game version")?;
    match loader_component(components)? {
        Some(component) if component.id == FABRIC_COMPONENT => {
            resolve_fabric(
                client,
                config,
                game_version,
                component.version.trim(),
                cancel,
            )
            .await
        }
        Some(component) => {
            resolve_installer(
                client,
                config,
                InstallerSourceRequest {
                    game_version,
                    loader_id: component.id.as_str(),
                    loader_version: component.version.trim(),
                    installer_sha1,
                    source_mode,
                },
                cancel,
            )
            .await
        }
        None => resolve_vanilla(client, config, game_version, cancel).await,
    }
}

async fn resolve_vanilla(
    client: &reqwest::Client,
    config: &AppConfig,
    game_version: &str,
    cancel: &CancelToken,
) -> Result<ResolvedSource, CommandError> {
    let manifest = fetch_json_cancellable(client, &config.manifest_url, cancel).await?;
    let root = crate::metadata::manifest_version(&manifest, game_version)?;
    check_cancel(cancel, "before fetching the version document")?;
    let root_json = tokio::select! {
        biased;
        _ = cancel.wait() => return Err(cancellation_error("while fetching version metadata")),
        result = crate::metadata::fetch_json_verified(client, root.url, root.sha1) => result?,
    };
    let documents =
        fetch_document_chain(client, &manifest, game_version, root_json, cancel).await?;
    Ok(ResolvedSource {
        root_id: game_version.to_string(),
        documents,
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        installer: None,
    })
}

async fn resolve_fabric(
    client: &reqwest::Client,
    config: &AppConfig,
    game_version: &str,
    loader_version: &str,
    cancel: &CancelToken,
) -> Result<ResolvedSource, CommandError> {
    let profile_url = fabric_profile_url(&config.fabric_meta_url, game_version, loader_version)?;
    let profile = fetch_json_cancellable(client, &profile_url, cancel).await?;
    let root_id = fabric_root_id(&profile)?;
    fabric_requires_parent(&profile, game_version)?;
    let manifest = fetch_json_cancellable(client, &config.manifest_url, cancel).await?;
    let documents = fetch_document_chain(client, &manifest, &root_id, profile, cancel).await?;
    Ok(ResolvedSource {
        root_id,
        documents,
        // Fabric's loader profile declares no SHA-1 for its loader artifacts;
        // the Maven sidecar is the only declared checksum source for them.
        checksum_policy: ChecksumPolicy::AllowMavenSidecar,
        loader: LoaderSelection::Explicit(LoaderKind::Fabric),
        installer: None,
    })
}

/// Resolve one Forge/NeoForge combination from its installer jar.
///
/// The jar is the single source of truth: its `.sha1` sidecar verifies the
/// bytes, and `install_profile.json` plus `version.json` travel inside it.
/// That avoids fetching a profile and a version document that could disagree
/// with the installer that actually runs.
struct InstallerSourceRequest<'a> {
    game_version: &'a str,
    loader_id: &'a str,
    loader_version: &'a str,
    installer_sha1: Option<&'a str>,
    source_mode: SourceMode,
}

async fn resolve_installer(
    client: &reqwest::Client,
    config: &AppConfig,
    request: InstallerSourceRequest<'_>,
    cancel: &CancelToken,
) -> Result<ResolvedSource, CommandError> {
    let InstallerSourceRequest {
        game_version,
        loader_id,
        loader_version,
        installer_sha1,
        source_mode,
    } = request;
    let loader = match loader_id {
        FORGE_COMPONENT => LoaderKind::Forge,
        NEOFORGE_COMPONENT => LoaderKind::NeoForge,
        other => {
            return Err(CommandError::invalid_argument(format!(
                "loader {other} is not installer-backed in this build"
            )))
        }
    };
    let url = installer_jar_url(config, loader, game_version, loader_version)?;
    let sha1 = match installer_sha1 {
        Some(value) => validate_sha1(value)?,
        None => {
            check_cancel(cancel, "before fetching the installer")?;
            let sidecar_url = format!("{url}.sha1");
            let sidecar = tokio::select! {
                biased;
                _ = cancel.wait() => return Err(cancellation_error("while fetching installer metadata")),
                result = crate::metadata::fetch_text(client, &sidecar_url) => result?,
            };
            validate_sha1(&sidecar)?
        }
    };
    check_cancel(cancel, "before downloading the installer")?;
    // Some mirrors do not serve checksum sidecars, so an operator can name the
    // trusted digest explicitly. The download still verifies those bytes.
    let mut candidates = vec![url.clone()];
    if let Some(mirror) = mirror_url(&url) {
        candidates.push(mirror);
    }
    if source_mode == SourceMode::Bmclapi {
        candidates.reverse();
    }
    let mut bytes = None;
    let mut last_error = None;
    for candidate in candidates {
        check_cancel(cancel, "before downloading the installer")?;
        match tokio::select! {
            biased;
            _ = cancel.wait() => return Err(cancellation_error("while downloading the installer")),
            result = crate::metadata::fetch_bytes_verified(
                client,
                &candidate,
                &sha1,
                32 * 1024 * 1024,
                "installer jar",
            ) => result,
        } {
            Ok(value) => {
                bytes = Some(value);
                break;
            }
            Err(error) => {
                last_error = Some(CommandError::new(
                    error.code,
                    format!("{candidate}: {}", error.message),
                ))
            }
        }
    }
    let Some(bytes) = bytes else {
        return Err(last_error.unwrap_or_else(|| {
            CommandError::new(
                ErrorCode::NetworkFailed,
                format!("no source served the installer jar {url}"),
            )
        }));
    };
    let package =
        ylmcl_orchestrator::installer_package::read_installer_package(&bytes).map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot read installer {}: {error}", url),
            )
        })?;
    let profile = ylmcl_orchestrator::installer::InstallerProfile::parse(&package.install_profile)
        .map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("installer {} has an unusable profile: {error}", url),
            )
        })?;
    if profile.minecraft != game_version {
        return Err(CommandError::invalid_argument(format!(
            "the {} {} installer is for Minecraft {}, not {game_version}",
            loader_id, loader_version, profile.minecraft
        )));
    }
    let root_id = crate::metadata::inherited_parent(&package.version)
        .ok_or_else(|| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("installer {} version document has no inheritsFrom", url),
            )
        })
        .and_then(|_| {
            package
                .version
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .ok_or_else(|| {
                    CommandError::new(
                        ErrorCode::InstallFailed,
                        format!("installer {} version document has no id", url),
                    )
                })
        })?;
    validate_segment(&root_id, "installer version id")?;
    match crate::metadata::inherited_parent(&package.version) {
        Some(parent) if parent == game_version => {}
        Some(parent) => {
            return Err(CommandError::invalid_argument(format!(
                "the {} installer inherits from {parent}, not {game_version}",
                root_id
            )))
        }
        None => unreachable!("the parent was checked above"),
    }
    if let Some(declared) = profile.version.as_deref() {
        if declared != root_id.as_str() {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!(
                    "installer profile names version {declared}, but its version document is {root_id}"
                ),
            ));
        }
    }
    let manifest = fetch_json_cancellable(client, &config.manifest_url, cancel).await?;
    let documents =
        fetch_document_chain(client, &manifest, &root_id, package.version, cancel).await?;
    let base_document = documents
        .iter()
        .find(|(id, _)| id == game_version)
        .map(|(_, json)| json.clone())
        .ok_or_else(|| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("installer {url} did not resolve the base version {game_version}"),
            )
        })?;
    Ok(ResolvedSource {
        root_id,
        documents,
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Explicit(loader),
        installer: Some(InstallerMaterial {
            url,
            sha1,
            bytes,
            install_profile: package.install_profile,
            base_version: game_version.to_string(),
            base_document,
        }),
    })
}

/// The exact installer jar location for one fixed combination.
pub(crate) fn installer_jar_url(
    config: &AppConfig,
    loader: LoaderKind,
    game_version: &str,
    loader_version: &str,
) -> Result<String, CommandError> {
    validate_segment(game_version, "game version")?;
    validate_segment(loader_version, "loader version")?;
    let (base, path) = match loader {
        LoaderKind::Forge => (
            config.forge_maven_url.trim().trim_end_matches('/'),
            format!(
                "net/minecraftforge/forge/{game_version}-{loader_version}/forge-{game_version}-{loader_version}-installer.jar"
            ),
        ),
        LoaderKind::NeoForge => (
            config.neoforge_maven_url.trim().trim_end_matches('/'),
            format!(
                "net/neoforged/neoforge/{loader_version}/neoforge-{loader_version}-installer.jar"
            ),
        ),
        LoaderKind::Standard | LoaderKind::Quilt | LoaderKind::Fabric => {
            return Err(CommandError::invalid_argument(
                "this loader is not resolved from an installer jar",
            ))
        }
    };
    if base.is_empty() {
        return Err(CommandError::invalid_argument(
            "the loader maven base url must not be empty",
        ));
    }
    Ok(format!("{base}/{path}"))
}

fn validate_sha1(value: &str) -> Result<String, CommandError> {
    let value = value.split_whitespace().next().unwrap_or_default().trim();
    if value.len() != 40 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            format!("the installer sha1 sidecar is not a 40-character hex digest: {value:?}"),
        ));
    }
    Ok(value.to_ascii_lowercase())
}

/// The persisted source record for one installer-backed loader.
pub(crate) fn installer_source(loader: LoaderKind) -> InstanceSource {
    match loader {
        LoaderKind::NeoForge => InstanceSource {
            kind: InstanceSourceKind::ThirdParty,
            id: NEOFORGE_SOURCE_ID.to_string(),
            adapter: Some(NEOFORGE_PROFILE_ADAPTER.to_string()),
            note: None,
        },
        _ => InstanceSource {
            kind: InstanceSourceKind::ThirdParty,
            id: FORGE_SOURCE_ID.to_string(),
            adapter: Some(FORGE_PROFILE_ADAPTER.to_string()),
            note: None,
        },
    }
}

/// Whether this build can install from one persisted source record.
pub(crate) fn source_supports_install(source: &InstanceSource) -> bool {
    match source.kind {
        InstanceSourceKind::Official => true,
        InstanceSourceKind::ThirdParty => matches!(
            source.adapter.as_deref(),
            Some(FABRIC_PROFILE_ADAPTER)
                | Some(FORGE_PROFILE_ADAPTER)
                | Some(NEOFORGE_PROFILE_ADAPTER)
        ),
        // Only the managed mrpack importer produces a Local instance; an
        // arbitrary local directory has no documents to install from.
        InstanceSourceKind::Local => source.adapter.as_deref() == Some(MODRINTH_ADAPTER),
    }
}

/// The official Fabric meta profile endpoint for one fixed combination.
pub(crate) fn fabric_profile_url(
    base: &str,
    game_version: &str,
    loader_version: &str,
) -> Result<String, CommandError> {
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(CommandError::invalid_argument(
            "the fabric meta base url must not be empty",
        ));
    }
    validate_segment(game_version, "game version")?;
    validate_segment(loader_version, "fabric loader version")?;
    Ok(format!(
        "{base}/{game_version}/{loader_version}/profile/json"
    ))
}

/// The profile's own id. It becomes the installed marker folder, so an absent
/// or unsafe id is refused rather than invented here.
pub(crate) fn fabric_root_id(profile: &Value) -> Result<String, CommandError> {
    let id = profile
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| {
            CommandError::new(
                ErrorCode::InstallFailed,
                "the fabric loader profile has no id; refusing to install it under a guessed name",
            )
        })?;
    validate_segment(id, "fabric profile id")?;
    Ok(id.to_string())
}

/// The fixed combination inherits from the game version the instance names.
/// A profile that points somewhere else is a different combination, not a
/// silent substitution.
pub(crate) fn fabric_requires_parent(
    profile: &Value,
    game_version: &str,
) -> Result<(), CommandError> {
    match crate::metadata::inherited_parent(profile) {
        Some(parent) if parent == game_version => Ok(()),
        Some(parent) => Err(CommandError::invalid_argument(format!(
            "the fabric loader profile inherits from {parent}, not {game_version}; this combination is not supported"
        ))),
        None => Err(CommandError::invalid_argument(format!(
            "the fabric loader profile does not inherit from {game_version}; refusing to install it as a standalone version"
        ))),
    }
}

/// Walk the declared parent chain, fetching each document from the official
/// manifest and bounding it with the same depth and cycle rules as the planner.
async fn fetch_document_chain(
    client: &reqwest::Client,
    manifest: &Value,
    root_id: &str,
    root_json: Value,
    cancel: &CancelToken,
) -> Result<Vec<(String, Value)>, CommandError> {
    let mut documents = Vec::new();
    let mut seen = HashSet::new();
    let mut loaded = 0usize;
    let mut current_id = root_id.to_string();
    let mut current_json = root_json;
    loop {
        let parent =
            crate::metadata::accept_chain_document(&current_id, &current_json, &mut seen, loaded)?;
        documents.push((current_id.clone(), current_json));
        loaded += 1;
        let Some(parent) = parent else {
            break;
        };
        check_cancel(cancel, "before fetching inherited version metadata")?;
        let entry = crate::metadata::manifest_version(manifest, &parent)?;
        current_json = tokio::select! {
            biased;
            _ = cancel.wait() => return Err(cancellation_error("while fetching inherited version metadata")),
            result = crate::metadata::fetch_json_verified(client, entry.url, entry.sha1) => result?,
        };
        current_id = parent;
    }
    Ok(documents)
}

fn validate_segment(value: &str, what: &str) -> Result<(), CommandError> {
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+'))
    {
        return Err(CommandError::invalid_argument(format!(
            "{what} {value:?} is not a plain version segment"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn component(id: &str, version: &str) -> InstanceComponent {
        InstanceComponent {
            id: id.to_string(),
            version: version.to_string(),
            source: None,
        }
    }

    #[test]
    fn the_fabric_profile_url_is_one_plain_path() {
        assert_eq!(
            fabric_profile_url(
                "https://meta.fabricmc.net/v2/versions/loader/",
                "1.20.1",
                "0.20.1"
            )
            .unwrap(),
            "https://meta.fabricmc.net/v2/versions/loader/1.20.1/0.20.1/profile/json"
        );
        assert!(fabric_profile_url("https://example.test/base", "1.20.1", "../loader").is_err());
        assert!(fabric_profile_url("https://example.test/base", "1.20.1", "").is_err());
    }

    #[test]
    fn one_exact_fabric_component_is_accepted() {
        let components = vec![component("game", "1.20.1"), component("fabric", "0.20.1")];
        let loader = loader_component(&components).unwrap().unwrap();
        assert_eq!(loader.id, "fabric");
        assert_eq!(loader.version, "0.20.1");
        assert!(loader_component(&[component("game", "1.20.1")])
            .unwrap()
            .is_none());
    }

    #[test]
    fn unknown_or_duplicate_components_are_refused() {
        let unknown = loader_component(&[component("optifine", "H9")]).unwrap_err();
        assert_eq!(unknown.code, ErrorCode::InvalidArgument);
        assert!(
            unknown.message.contains("not supported"),
            "{}",
            unknown.message
        );

        let duplicate =
            loader_component(&[component("fabric", "0.20.1"), component("fabric", "0.19.2")])
                .unwrap_err();
        assert!(
            duplicate.message.contains("only one"),
            "{}",
            duplicate.message
        );

        let empty = loader_component(&[component("fabric", " ")]).unwrap_err();
        assert!(empty.message.contains("exact loader version"));
    }

    #[test]
    fn the_profile_id_must_be_present_and_safe() {
        let profile = serde_json::json!({
            "id": "fabric-loader-0.20.1-1.20.1",
            "inheritsFrom": "1.20.1"
        });
        assert_eq!(
            fabric_root_id(&profile).unwrap(),
            "fabric-loader-0.20.1-1.20.1"
        );
        assert!(fabric_root_id(&serde_json::json!({})).is_err());
        assert!(fabric_root_id(&serde_json::json!({ "id": "../escape" })).is_err());
    }

    #[test]
    fn the_fabric_profile_must_inherit_from_the_named_game() {
        let profile = serde_json::json!({ "id": "fabric", "inheritsFrom": "1.20.1" });
        assert!(fabric_requires_parent(&profile, "1.20.1").is_ok());
        let wrong = fabric_requires_parent(&profile, "1.21.1").unwrap_err();
        assert!(wrong.message.contains("not 1.21.1"), "{}", wrong.message);
        let standalone =
            fabric_requires_parent(&serde_json::json!({ "id": "fabric" }), "1.20.1").unwrap_err();
        assert!(standalone.message.contains("does not inherit"));
    }

    #[test]
    fn installer_urls_name_one_exact_combination() {
        let config = AppConfig::default();
        assert_eq!(
            installer_jar_url(&config, LoaderKind::Forge, "1.20.1", "47.2.0").unwrap(),
            "https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.2.0/forge-1.20.1-47.2.0-installer.jar"
        );
        assert_eq!(
            installer_jar_url(&config, LoaderKind::NeoForge, "1.21.1", "21.1.265").unwrap(),
            "https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.265/neoforge-21.1.265-installer.jar"
        );
        let unsafe_version =
            installer_jar_url(&config, LoaderKind::Forge, "1.20.1", "../47.2.0").unwrap_err();
        assert_eq!(unsafe_version.code, ErrorCode::InvalidArgument);
        let fabric =
            installer_jar_url(&config, LoaderKind::Fabric, "1.20.1", "0.20.1").unwrap_err();
        assert!(fabric.message.contains("installer"), "{}", fabric.message);
    }

    #[test]
    fn only_the_implemented_adapters_are_installable() {
        for adapter in [
            FABRIC_PROFILE_ADAPTER,
            FORGE_PROFILE_ADAPTER,
            NEOFORGE_PROFILE_ADAPTER,
        ] {
            let source = InstanceSource {
                kind: InstanceSourceKind::ThirdParty,
                id: "source".to_string(),
                adapter: Some(adapter.to_string()),
                note: None,
            };
            assert!(source_supports_install(&source));
        }
        assert!(source_supports_install(&InstanceSource::default()));
        let local = InstanceSource {
            kind: InstanceSourceKind::Local,
            id: "C:/pack".to_string(),
            adapter: None,
            note: None,
        };
        assert!(!source_supports_install(&local));
    }

    #[test]
    fn the_frozen_fabric_sample_is_the_supported_combination() {
        let profile: Value = serde_json::from_str(include_str!(
            "../../../fixtures/m3/fabric-1.20.1-loader-0.20.1.json"
        ))
        .expect("frozen fabric profile");
        assert_eq!(
            fabric_root_id(&profile).unwrap(),
            "fabric-loader-0.20.1-1.20.1"
        );
        assert!(fabric_requires_parent(&profile, "1.20.1").is_ok());
    }
}
