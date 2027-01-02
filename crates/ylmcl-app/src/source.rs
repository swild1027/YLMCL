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
    CommandError, ErrorCode, InstanceComponent, InstanceSource, InstanceSourceKind,
    SourcePreference,
};
use ylmcl_core::{ChecksumPolicy, LoaderKind, LoaderSelection};
use ylmcl_download::{mirror::expand_sources, CancelToken, DownloadError, DownloadManager};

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
pub(crate) const CURSEFORGE_PACK_ADAPTER: &str = "curseforge-pack-v1";
pub(crate) const PRISM_PACK_ADAPTER: &str = "prism-pack-v1";
pub(crate) const HMCL_PACK_ADAPTER: &str = "hmcl-pack";
pub(crate) const MCBBS_PACK_ADAPTER: &str = "mcbbs-pack";
pub(crate) const CLIENT_PACK_ADAPTER: &str = "complete-client-zip";
pub(crate) const PACKWIZ_ADAPTER: &str = "packwiz-v1";
pub(crate) const FTB_PACK_ADAPTER: &str = "ftb-manifest";
pub(crate) const SOLDER_PACK_ADAPTER: &str = "solder-build";
pub(crate) const ATLAUNCHER_PACK_ADAPTER: &str = "atlauncher-configs";

/// Whether one persisted source record is the right origin for a loader id.
pub(crate) fn loader_matches_source(loader_id: &str, adapter: Option<&str>) -> bool {
    match adapter {
        Some(FABRIC_PROFILE_ADAPTER) => loader_id == FABRIC_COMPONENT,
        Some(FORGE_PROFILE_ADAPTER) => loader_id == FORGE_COMPONENT,
        Some(NEOFORGE_PROFILE_ADAPTER) => loader_id == NEOFORGE_COMPONENT,
        Some(
            MODRINTH_ADAPTER
            | CURSEFORGE_PACK_ADAPTER
            | PRISM_PACK_ADAPTER
            | HMCL_PACK_ADAPTER
            | MCBBS_PACK_ADAPTER
            | PACKWIZ_ADAPTER
            | FTB_PACK_ADAPTER
            | SOLDER_PACK_ADAPTER
            | ATLAUNCHER_PACK_ADAPTER,
        ) => matches!(
            loader_id,
            FABRIC_COMPONENT | FORGE_COMPONENT | NEOFORGE_COMPONENT
        ),
        _ => false,
    }
}

/// The verified installer jar and the documents it carries.
///
/// The source downloads to the per-instance installer cache through the job
/// manager and verifies the digest before reading its embedded documents.
/// The executor reuses that verified jar; it still owns installer execution.
pub(crate) struct InstallerMaterial {
    pub(crate) url: String,
    pub(crate) sha1: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) install_profile: Value,
    pub(crate) installer_java_major: Option<i32>,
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
async fn fetch_metadata(
    download: &DownloadManager,
    url: &str,
    max_bytes: usize,
    cancel: &CancelToken,
) -> Result<Vec<u8>, CommandError> {
    let result = download.fetch_bytes(url, max_bytes, cancel).await;
    // A short, interruptible retry for the small authority document.
    // Never substitute an unverified digest or retry an explicit server delay.
    let result = match result {
        Err(
            DownloadError::Http { .. }
            | DownloadError::NetworkTimeout { .. }
            | DownloadError::Status {
                status: 408 | 500 | 502 | 503 | 504,
                retry_after: None,
                ..
            },
        ) if url.ends_with(".sha1") => {
            tokio::select! {
                _ = cancel.wait() => return Err(cancellation_error("before retrying installer checksum")),
                _ = tokio::time::sleep(std::time::Duration::from_millis(350)) => {}
            }
            download.fetch_bytes(url, max_bytes, cancel).await
        }
        other => other,
    };
    let mut parked = ylmcl_download::RecoveryQueue::default();
    let mut result = result;
    while let Err(error) = &result {
        let Some(ticket) = download.recovery_ticket(cancel, error) else {
            break;
        };
        parked.park(0, ticket);
        let (_, probe) = parked
            .next(cancel)
            .await
            .ok_or_else(|| cancellation_error("waiting for installer checksum"))?;
        result = download.fetch_bytes(url, max_bytes, &probe).await;
    }
    result.map_err(|error| {
        if matches!(error, DownloadError::Cancelled { .. }) {
            cancellation_error("while fetching metadata")
        } else if url.ends_with(".sha1") {
            crate::download_problem::pack_file(std::path::Path::new("安装器校验文件"), &error)
        } else {
            CommandError::new(ErrorCode::NetworkFailed, error.to_string())
        }
    })
}

/// Browsing can use mirrors. Never use this list as an install authority.
pub(crate) fn metadata_candidates(url: &str, preference: SourcePreference) -> Vec<String> {
    expand_sources(
        &[url.to_string()],
        crate::install::download_source(preference.source_mode()),
        true,
    )
}

// Only a digest supplied by an upstream document can authorize a mirror.
// Root manifests, Fabric profiles and digestless parents stay on the configured source.
fn install_candidates(url: &str, preference: SourcePreference, sha1: Option<&str>) -> Vec<String> {
    if sha1.is_some_and(|s| s.len() == 40 && s.bytes().all(|c| c.is_ascii_hexdigit())) {
        metadata_candidates(url, preference)
    } else {
        vec![url.to_owned()]
    }
}

async fn fetch_json_preferred(
    download: &DownloadManager,
    url: &str,
    preference: SourcePreference,
    cancel: &CancelToken,
) -> Result<Value, CommandError> {
    fetch_json_verified_preferred(download, url, None, preference, cancel).await
}

/// The checksum-verified counterpart of [`fetch_json_preferred`]. A corrupt
/// mirror that fails its SHA-1 is not accepted, and the next candidate is
/// tried; the declared checksum is never disabled to make a mirror succeed.
async fn fetch_json_verified_preferred(
    download: &DownloadManager,
    url: &str,
    expected_sha1: Option<&str>,
    preference: SourcePreference,
    cancel: &CancelToken,
) -> Result<Value, CommandError> {
    check_cancel(cancel, "before fetching version metadata")?;
    let candidates = install_candidates(url, preference, expected_sha1);
    let mut last_error = None;
    let mut parked = ylmcl_download::RecoveryQueue::default();
    let mut indices: Vec<usize> = (0..candidates.len()).collect();
    let mut wave = cancel.clone();
    loop {
        for index in indices {
            let candidate = &candidates[index];
            let bytes = match download
                .fetch_bytes(candidate, crate::metadata::MAX_METADATA_BYTES, &wave)
                .await
            {
                Ok(bytes) => bytes,
                Err(DownloadError::Cancelled { .. }) => {
                    return Err(cancellation_error("while fetching metadata"))
                }
                Err(error) => {
                    if let Some(ticket) = download.recovery_ticket(&wave, &error) {
                        parked.park(index, ticket);
                    }
                    last_error = Some(CommandError::new(
                        ErrorCode::NetworkFailed,
                        error.to_string(),
                    ));
                    continue;
                }
            };
            match crate::metadata::parse_version_json(&bytes, candidate, expected_sha1) {
                Ok(value) => return Ok(value),
                Err(error) => last_error = Some(error),
            }
        }
        drop(wave);
        if parked.is_empty() {
            break;
        }
        (indices, wave) = parked
            .next(cancel)
            .await
            .ok_or_else(|| cancellation_error("waiting for version metadata"))?;
    }
    Err(last_error.unwrap_or_else(|| {
        CommandError::new(
            ErrorCode::NetworkFailed,
            format!("no source served version metadata {url}"),
        )
    }))
}

/// Catalog results are for display and selection only.
pub(crate) async fn fetch_version_manifest(
    client: &reqwest::Client,
    config: &AppConfig,
    preference: SourcePreference,
) -> Result<Value, CommandError> {
    let mut last_error = None;
    for candidate in metadata_candidates(&config.manifest_url, preference) {
        match crate::metadata::fetch_json(client, &candidate).await {
            Ok(value) => return Ok(value),
            Err(error) if error.code == ErrorCode::Cancelled => return Err(error),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        CommandError::new(
            ErrorCode::NetworkFailed,
            "no source served the version manifest",
        )
    }))
}

/// Resolve execution metadata independently of the browsing cache.
pub(crate) async fn trusted_version(
    download: &DownloadManager,
    config: &AppConfig,
    game_version: &str,
    version_source: SourcePreference,
    cancel: &CancelToken,
) -> Result<(Value, Value), CommandError> {
    trusted_version_observed(download, config, game_version, version_source, cancel, None).await
}
async fn trusted_version_observed(
    download: &DownloadManager,
    config: &AppConfig,
    game_version: &str,
    version_source: SourcePreference,
    cancel: &CancelToken,
    job: Option<&crate::job::Job>,
) -> Result<(Value, Value), CommandError> {
    let manifest =
        fetch_json_preferred(download, &config.manifest_url, version_source, cancel).await?;
    if let Some(job) = job {
        job.finish_stage("version_index");
        job.enter_stage("version_profile");
    }
    let root = crate::metadata::manifest_version(&manifest, game_version)?;
    check_cancel(cancel, "before fetching the version document")?;
    let root_json =
        fetch_json_verified_preferred(download, root.url, root.sha1, version_source, cancel)
            .await?;
    Ok((manifest, root_json))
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

/// One job's file transport/cache plus its independent metadata preference.
/// The manager already holds the file-source policy and task byte bucket; a
/// community choice must never reorder these or official authentication.
#[derive(Clone, Copy)]
pub(crate) struct SourceChoices<'a> {
    pub(crate) job: &'a crate::job::Job,
    pub(crate) download: &'a ylmcl_download::DownloadManager,
    pub(crate) installer_dir: &'a std::path::Path,
    pub(crate) cache: &'a std::path::Path,
    pub(crate) version: SourcePreference,
}

/// Resolve the requested game version (plus optional loader component) into
/// the root document and its parent chain.
pub(crate) async fn resolve(
    config: &AppConfig,
    game_version: &str,
    components: &[InstanceComponent],
    installer_sha1: Option<&str>,
    choices: SourceChoices<'_>,
    cancel: &CancelToken,
) -> Result<ResolvedSource, CommandError> {
    let game_version = game_version.trim();
    validate_segment(game_version, "game version")?;
    match loader_component(components)? {
        Some(component) if component.id == FABRIC_COMPONENT => {
            resolve_fabric(
                choices.job,
                choices.download,
                config,
                game_version,
                component.version.trim(),
                choices.version,
                cancel,
            )
            .await
        }
        Some(component) => {
            resolve_installer(
                config,
                InstallerSourceRequest {
                    job: choices.job,
                    game_version,
                    loader_id: component.id.as_str(),
                    loader_version: component.version.trim(),
                    installer_sha1,
                    download: choices.download,
                    installer_dir: choices.installer_dir,
                    cache: choices.cache,
                    version_source: choices.version,
                },
                cancel,
            )
            .await
        }
        None => {
            resolve_vanilla(
                choices.job,
                choices.download,
                config,
                game_version,
                choices.version,
                cancel,
            )
            .await
        }
    }
}

async fn resolve_vanilla(
    job: &crate::job::Job,
    download: &DownloadManager,
    config: &AppConfig,
    game_version: &str,
    version_source: SourcePreference,
    cancel: &CancelToken,
) -> Result<ResolvedSource, CommandError> {
    job.enter_stage("version_index");
    let (manifest, root_json) = trusted_version_observed(
        download,
        config,
        game_version,
        version_source,
        cancel,
        Some(job),
    )
    .await?;
    let documents = fetch_document_chain(
        download,
        &manifest,
        game_version,
        root_json,
        version_source,
        cancel,
    )
    .await?;
    job.finish_stage("version_profile");
    Ok(ResolvedSource {
        root_id: game_version.to_string(),
        documents,
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        installer: None,
    })
}

async fn resolve_fabric(
    job: &crate::job::Job,
    download: &DownloadManager,
    config: &AppConfig,
    game_version: &str,
    loader_version: &str,
    version_source: SourcePreference,
    cancel: &CancelToken,
) -> Result<ResolvedSource, CommandError> {
    job.enter_stage("fabric_profile");
    let profile_url = fabric_profile_url(&config.fabric_meta_url, game_version, loader_version)?;
    let profile = fetch_json_preferred(download, &profile_url, version_source, cancel).await?;
    let root_id = fabric_root_id(&profile)?;
    fabric_requires_parent(&profile, game_version)?;
    fabric_declares_loader(&profile, loader_version)?;
    job.finish_stage("fabric_profile");
    job.enter_stage("version_index");
    let manifest =
        fetch_json_preferred(download, &config.manifest_url, version_source, cancel).await?;
    job.finish_stage("version_index");
    job.enter_stage("version_profile");
    let documents = fetch_document_chain(
        download,
        &manifest,
        &root_id,
        profile,
        version_source,
        cancel,
    )
    .await?;
    job.finish_stage("version_profile");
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
    job: &'a crate::job::Job,
    game_version: &'a str,
    loader_id: &'a str,
    loader_version: &'a str,
    installer_sha1: Option<&'a str>,
    download: &'a ylmcl_download::DownloadManager,
    installer_dir: &'a std::path::Path,
    cache: &'a std::path::Path,
    version_source: SourcePreference,
}

/// (version ID, version JSON, embedded universal JAR, JAR SHA-1).
type LegacyForgeDocument = (String, Value, Vec<u8>, String);

/// Older Forge installers carry versionInfo and an embedded universal JAR instead
/// of a processor profile. The verified installer still supplies both the
/// version metadata and the authoritative checksum.
pub(crate) fn legacy_forge_document(
    installer: &[u8],
    installer_url: &str,
    game_version: &str,
) -> Result<Option<LegacyForgeDocument>, CommandError> {
    const INSTALL: &str = ylmcl_orchestrator::installer_package::INSTALL_PROFILE_ENTRY;
    let fail = |detail: &str| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("Forge 旧版安装器元数据无效：{detail}"),
        )
    };
    let profile = ylmcl_orchestrator::zip::read_zip_entry(installer, INSTALL, 16 * 1024 * 1024)
        .map_err(|e| fail(&e))?;
    let profile: Value = serde_json::from_slice(&profile).map_err(|e| fail(&e.to_string()))?;
    let Some(mut version) = profile.get("versionInfo").cloned() else {
        return Ok(None);
    };
    if profile.get("spec").is_some()
        || profile
            .pointer("/install/minecraft")
            .and_then(Value::as_str)
            != Some(game_version)
        || crate::metadata::inherited_parent(&version).as_deref() != Some(game_version)
    {
        return Err(fail("Minecraft 版本或安装器格式不匹配"));
    }
    let installer_name = installer_url
        .rsplit('/')
        .next()
        .ok_or_else(|| fail("无效安装器路径"))?;
    let coordinate_version = installer_name
        .strip_prefix("forge-")
        .and_then(|s| s.strip_suffix("-installer.jar"))
        .ok_or_else(|| fail("安装器文件名不匹配"))?;
    validate_segment(coordinate_version, "legacy Forge artifact version")?;
    let coordinate = format!("net.minecraftforge:forge:{coordinate_version}");
    let universal_entry = format!("forge-{coordinate_version}-universal.jar");
    if profile.pointer("/install/path").and_then(Value::as_str) != Some(&coordinate)
        || profile.pointer("/install/filePath").and_then(Value::as_str) != Some(&universal_entry)
    {
        return Err(fail("内嵌 Forge JAR 与所选坐标不匹配"));
    }
    let jar =
        ylmcl_orchestrator::zip::read_zip_entry(installer, &universal_entry, 64 * 1024 * 1024)
            .map_err(|e| fail(&e))?;
    let sha1 = ylmcl_storage::sha1_hex(&jar);
    let root_id = version
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| fail("版本文档没有 id"))?;
    validate_segment(&root_id, "legacy Forge version id")?;
    let path = ylmcl_core::maven_path(&coordinate).ok_or_else(|| fail("无效的 Forge 库坐标"))?;
    let url = format!(
        "{}{universal_entry}",
        installer_url
            .strip_suffix(installer_name)
            .ok_or_else(|| fail("无法确定官方发布路径"))?
    );
    let libraries = version
        .get_mut("libraries")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| fail("版本文档没有库列表"))?;
    let mut matching = libraries
        .iter_mut()
        .filter(|lib| lib.get("name").and_then(Value::as_str) == Some(&coordinate));
    let forge = matching
        .next()
        .ok_or_else(|| fail("版本文档没有内嵌 Forge 库的坐标"))?;
    if matching.next().is_some() {
        return Err(fail("版本文档重复声明 Forge 库"));
    }
    forge["downloads"] =
        serde_json::json!({"artifact":{"path":path,"url":url,"sha1":sha1,"size":jar.len()}});
    // In the old format checksums[0] covers the downloadable JAR, while later
    // entries can describe alternative encodings. Some of these JARs remain
    // published without a separate .sha1 response (e.g. scala-xml 1.0.2).
    // Use the verified profile's checksum and the original Maven coordinate.
    for library in libraries {
        if library.get("downloads").is_some()
            || library.get("url").and_then(Value::as_str)
                != Some("https://maven.minecraftforge.net/")
        {
            continue;
        }
        let Some(path) = library
            .get("name")
            .and_then(Value::as_str)
            .and_then(ylmcl_core::maven_path)
        else {
            continue;
        };
        let Some(sha1) = library.pointer("/checksums/0").and_then(Value::as_str) else {
            continue;
        };
        let sha1 = validate_sha1(sha1)?;
        library["downloads"] = serde_json::json!({
            "artifact": {"url": format!("https://maven.minecraftforge.net/{path}"), "path": path, "sha1": sha1}
        });
    }
    Ok(Some((root_id, version, jar, sha1)))
}

const MAX_INSTALLER_BYTES: u64 = 32 * 1024 * 1024;

pub(crate) struct InstallerDigest {
    url: String,
    finished: std::time::Instant,
    result: Result<String, CommandError>,
}

async fn installer_digest(
    download: &DownloadManager,
    url: &str,
    cancel: &CancelToken,
) -> Result<String, CommandError> {
    let sidecar = fetch_metadata(download, &format!("{url}.sha1"), 1024 * 1024, cancel).await?;
    let text = std::str::from_utf8(&sidecar)
        .map_err(|e| CommandError::new(ErrorCode::NetworkFailed, e.to_string()))?;
    validate_sha1(text)
}

// While the pack owns the foreground, only prime the shared cache. No
// processor, instance write, version change or new trust root is allowed.
pub(crate) async fn prime_installer(
    config: &AppConfig,
    job: &crate::job::Job,
    download: &DownloadManager,
    plan: &ylmcl_core::modrinth::ModpackPlan,
    cache: &std::path::Path,
    cancel: &CancelToken,
) -> Option<()> {
    let component = plan.loader.as_ref()?;
    let kind = match component.id.as_str() {
        FORGE_COMPONENT => LoaderKind::Forge,
        NEOFORGE_COMPONENT => LoaderKind::NeoForge,
        _ => return None,
    };
    let url = installer_jar_url(config, kind, &plan.minecraft, &component.version).ok()?;
    let result = installer_digest(download, &url, cancel).await;
    if cancel.is_cancelled() {
        return None;
    }
    *job.installer_digest.lock().unwrap() = Some(InstallerDigest {
        url: url.clone(),
        finished: std::time::Instant::now(),
        result: result.clone(),
    });
    let digest = result.ok()?;
    let cache = ylmcl_download::hold_cache_use(cache, cancel).await.ok()?;
    let spec = ylmcl_download::DownloadSpec::new([url], digest, None);
    let options = ylmcl_download::DownloadOptions {
        cancel: Some(cancel.clone()),
        max_bytes: Some(MAX_INSTALLER_BYTES),
        cooldown_wait_limit: Some(std::time::Duration::ZERO),
        ..Default::default()
    };
    download
        .cache_artifact(
            &cache,
            &spec,
            options,
            config.cache_lock_timeout,
            config.keep_resumable_parts,
        )
        .await
        .ok()?;
    Some(())
}

async fn resolve_installer(
    config: &AppConfig,
    request: InstallerSourceRequest<'_>,
    cancel: &CancelToken,
) -> Result<ResolvedSource, CommandError> {
    let InstallerSourceRequest {
        job,
        game_version,
        loader_id,
        loader_version,
        installer_sha1,
        download,
        installer_dir,
        cache,
        version_source,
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
    let (check, archive, profile_stage) = if loader == LoaderKind::Forge {
        ("forge_checksum", "forge_installer", "forge_profile")
    } else {
        (
            "neoforge_checksum",
            "neoforge_installer",
            "neoforge_profile",
        )
    };
    job.enter_stage(check);
    let sha1 = match installer_sha1 {
        Some(value) => validate_sha1(value)?,
        None => {
            check_cancel(cancel, "before fetching the installer")?;
            let early = job.installer_digest.lock().unwrap().take();
            match early {
                // A transient error near the handoff has already had its retry.
                // Recheck an older failure in case the origin has recovered.
                Some(early)
                    if early.url == url
                        && (early.result.is_ok()
                            || (!cancel.recovery_enabled()
                                && early.finished.elapsed()
                                    < std::time::Duration::from_secs(2))) =>
                {
                    early.result?
                }
                _ => installer_digest(download, &url, cancel).await?,
            }
        }
    };
    job.finish_stage(check);
    job.enter_stage(archive);
    check_cancel(cancel, "before downloading the installer")?;
    // Metadata sidecars remain small requests; the jar uses this task's file
    // transport, source ordering, retries, cancellation and shared byte bucket.
    let fresh_dir = job.is_new_install() && matches!(installer_dir.try_exists(), Ok(false));
    let destination = installer_dir.join(format!("{sha1}.jar"));
    let bytes = fetch_installer_artifact(
        download,
        &destination,
        &url,
        &sha1,
        cancel,
        cache,
        config,
        Some((job, archive)),
    )
    .await;
    if fresh_dir {
        job.installer_files
            .lock()
            .unwrap()
            .archive(installer_dir, &sha1);
    }
    let bytes = bytes?;
    job.finish_stage(archive);
    job.enter_stage(profile_stage);
    if loader == LoaderKind::Forge {
        if let Some((root_id, version, universal, sha1)) =
            legacy_forge_document(&bytes, &url, game_version)?
        {
            let fail = |e: String| CommandError::new(ErrorCode::InstallFailed, e);
            let scratch = tempfile::tempdir_in(installer_dir).map_err(|e| fail(e.to_string()))?;
            let jar = scratch.path().join("forge-universal.jar");
            tokio::fs::write(&jar, &universal)
                .await
                .map_err(|e| fail(e.to_string()))?;
            download
                .admit_local_fingerprint(
                    cache,
                    &jar,
                    &sha1,
                    universal.len() as u64,
                    cancel,
                    config.cache_lock_timeout,
                )
                .await
                .map_err(|e| fail(e.to_string()))?;
            job.finish_stage(profile_stage);
            job.enter_stage("version_index");
            let manifest =
                fetch_json_preferred(download, &config.manifest_url, version_source, cancel)
                    .await?;
            job.finish_stage("version_index");
            job.enter_stage("version_profile");
            let documents = fetch_document_chain(
                download,
                &manifest,
                &root_id,
                version,
                version_source,
                cancel,
            )
            .await?;
            job.finish_stage("version_profile");
            return Ok(ResolvedSource {
                root_id,
                documents,
                checksum_policy: ChecksumPolicy::AllowMavenSidecar,
                loader: LoaderSelection::Explicit(loader),
                installer: None,
            });
        }
    }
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
    job.finish_stage(profile_stage);
    job.enter_stage("version_index");
    let manifest =
        fetch_json_preferred(download, &config.manifest_url, version_source, cancel).await?;
    job.finish_stage("version_index");
    job.enter_stage("version_profile");
    let documents = fetch_document_chain(
        download,
        &manifest,
        &root_id,
        package.version,
        version_source,
        cancel,
    )
    .await?;
    job.finish_stage("version_profile");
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
            installer_java_major: loader.installer_java_major(loader_version),
            base_version: game_version.to_string(),
            base_document,
        }),
    })
}

// Installer artifacts are files, even though their embedded JSON is needed
// during source resolution. The caller supplies the job's shared manager.
#[allow(clippy::too_many_arguments)]
async fn fetch_installer_artifact(
    download: &ylmcl_download::DownloadManager,
    destination: &std::path::Path,
    url: &str,
    sha1: &str,
    cancel: &CancelToken,
    cache: &std::path::Path,
    config: &AppConfig,
    meter: Option<(&crate::job::Job, &str)>,
) -> Result<Vec<u8>, CommandError> {
    let parent = destination
        .parent()
        .expect("installer destination has a parent");
    let failure = |error: String| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot download installer jar: {error}"),
        )
    };
    // Reuse the existing cache lease protocol; two jobs resolving the same
    // digest must not race on the manager's resumable part files.
    let _lease = loop {
        check_cancel(cancel, "while waiting for installer cache")?;
        match ylmcl_download::lock::BlobLock::try_acquire(parent, &format!("installer-{sha1}"))
            .map_err(|error| failure(error.to_string()))?
        {
            Some(lease) => break lease,
            None => tokio::select! {
                biased;
                _ = cancel.wait() => return Err(cancellation_error("while waiting for installer cache")),
                _ = tokio::time::sleep(std::time::Duration::from_millis(25)) => {},
            },
        }
    };
    let cached = match tokio::fs::metadata(destination).await {
        Ok(meta) if meta.len() <= MAX_INSTALLER_BYTES => ylmcl_storage::sha1_file(destination)
            .await
            .map(|actual| actual.eq_ignore_ascii_case(sha1))
            .unwrap_or(false),
        _ => false,
    };
    if !cached {
        let spec = ylmcl_download::DownloadSpec::new([url], sha1, None);
        let (sender, mut progress) = ylmcl_download::download_progress_channel();
        let options = ylmcl_download::DownloadOptions {
            progress_observer: Some(sender),
            cancel: Some(cancel.clone()),
            max_bytes: Some(MAX_INSTALLER_BYTES),
            ..Default::default()
        };
        let transferred = download.copy_cached(
            cache,
            &spec,
            destination,
            options,
            config.cache_lock_timeout,
            config.keep_resumable_parts,
        );
        tokio::pin!(transferred);
        let transferred = loop {
            tokio::select! {
                biased;
                result=&mut transferred=> break result,
                Some(update)=progress.recv()=>if let Some((job,id))=meter{
                    job.byte_progress(id,update.downloaded,update.total);
                }
            }
        };
        transferred.map_err(|error| match error {
            ylmcl_download::DownloadError::Cancelled { .. } => {
                cancellation_error("while downloading installer jar")
            }
            other => crate::download_problem::download(failure(other.to_string()), &other),
        })?;
    }
    check_cancel(cancel, "before reading installer jar")?;
    let bytes = tokio::fs::read(destination)
        .await
        .map_err(|error| failure(error.to_string()))?;
    if bytes.len() as u64 > MAX_INSTALLER_BYTES
        || !ylmcl_storage::sha1_hex(&bytes).eq_ignore_ascii_case(sha1)
    {
        return Err(failure(
            "installer content changed before consumption".into(),
        ));
    }
    if let Some((job, id)) = meter {
        job.byte_progress(id, bytes.len() as u64, Some(bytes.len() as u64));
    }
    Ok(bytes)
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
        // Only a managed pack importer can install a Local instance; an
        // arbitrary local directory has no documents to install from.
        InstanceSourceKind::Local => matches!(
            source.adapter.as_deref(),
            Some(
                MODRINTH_ADAPTER
                    | CURSEFORGE_PACK_ADAPTER
                    | PRISM_PACK_ADAPTER
                    | HMCL_PACK_ADAPTER
                    | MCBBS_PACK_ADAPTER
                    | CLIENT_PACK_ADAPTER
                    | PACKWIZ_ADAPTER
                    | FTB_PACK_ADAPTER
                    | SOLDER_PACK_ADAPTER
                    | ATLAUNCHER_PACK_ADAPTER
            )
        ),
    }
}

/// The Fabric meta endpoint that lists loader versions for one **exact**
/// Minecraft version. The base is the same configured host used by
/// `fabric_profile_url`; the game version is a validated plain segment so a
/// request cannot inject a path or query into the URL.
pub(crate) fn fabric_loader_versions_url(
    base: &str,
    game_version: &str,
) -> Result<String, CommandError> {
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(CommandError::invalid_argument(
            "the fabric meta base url must not be empty",
        ));
    }
    validate_segment(game_version, "game version")?;
    Ok(format!("{base}/{game_version}"))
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

/// The profile must declare the loader version it is asked to install: a URL
/// that names a combination is not proof that the document is that
/// combination. This is the loader coordinate, separate from the game
/// identity checked by `fabric_requires_parent`.
pub(crate) fn fabric_declares_loader(
    profile: &Value,
    loader_version: &str,
) -> Result<(), CommandError> {
    let expected = format!("net.fabricmc:fabric-loader:{loader_version}");
    let declared = profile
        .get("libraries")
        .and_then(Value::as_array)
        .map(|libraries| {
            libraries.iter().any(|library| {
                library.get("name").and_then(Value::as_str) == Some(expected.as_str())
            })
        })
        .unwrap_or(false);
    if !declared {
        return Err(CommandError::invalid_argument(format!(
            "the fabric loader profile does not depend on {expected}; refusing a combination the profile does not declare"
        )));
    }
    Ok(())
}

/// Walk the declared parent chain, fetching each document from the official
/// manifest and bounding it with the same depth and cycle rules as the planner.
async fn fetch_document_chain(
    download: &DownloadManager,
    manifest: &Value,
    root_id: &str,
    root_json: Value,
    version_source: SourcePreference,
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
        current_json =
            fetch_json_verified_preferred(download, entry.url, entry.sha1, version_source, cancel)
                .await?;
        current_id = parent;
    }
    Ok(documents)
}

pub(crate) fn validate_segment(value: &str, what: &str) -> Result<(), CommandError> {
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
    fn version_metadata_follows_its_own_source_preference() {
        let official = "https://meta.fabricmc.net/v2/versions/loader/1.20.1/0.20.1/profile/json";
        let official_first = metadata_candidates(official, SourcePreference::OfficialFirst);
        assert_eq!(official_first[0], official);
        assert_eq!(official_first.len(), 2, "{official_first:?}");
        assert!(official_first[1].starts_with("https://bmclapi2.bangbang93.com"));

        let mirror_first = metadata_candidates(official, SourcePreference::MirrorFirst);
        assert!(mirror_first[0].starts_with("https://bmclapi2.bangbang93.com"));
        assert_eq!(mirror_first[1], official);

        assert_eq!(
            metadata_candidates(official, SourcePreference::OfficialOnly),
            vec![official.to_string()]
        );
    }

    #[test]
    fn only_pinned_install_documents_can_use_mirrors() {
        for url in [
            crate::metadata::DEFAULT_MANIFEST_URL,
            "https://meta.fabricmc.net/v2/profile/json",
            "https://piston-meta.mojang.com/parent.json",
        ] {
            for preference in [
                SourcePreference::MirrorFirst,
                SourcePreference::OfficialFirst,
            ] {
                for digest in [None, Some(""), Some("bad")] {
                    assert_eq!(install_candidates(url, preference, digest), [url]);
                }
                let digest = "a".repeat(40);
                assert_eq!(
                    install_candidates(url, preference, Some(&digest)),
                    metadata_candidates(url, preference)
                );
            }
        }
    }

    #[test]
    fn an_unknown_metadata_host_has_no_invented_mirror() {
        let unknown = "https://example.test/manifest.json";
        for preference in [
            SourcePreference::OfficialFirst,
            SourcePreference::MirrorFirst,
            SourcePreference::OfficialOnly,
        ] {
            assert_eq!(
                metadata_candidates(unknown, preference),
                vec![unknown.to_string()],
                "{preference:?}"
            );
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
    fn the_fabric_profile_must_declare_the_loader_version_it_installs() {
        let profile = serde_json::json!({
            "id": "fabric-loader-0.20.1-26.3",
            "inheritsFrom": "26.3",
            "libraries": [
                {"name": "org.ow2.asm:asm:9.10.1"},
                {"name": "net.fabricmc:fabric-loader:0.20.1"}
            ]
        });
        // A non-obfuscated game: inherits from itself and installs no mapping.
        assert!(fabric_requires_parent(&profile, "26.3").is_ok());
        assert!(fabric_declares_loader(&profile, "0.20.1").is_ok());

        let wrong_loader = fabric_declares_loader(&profile, "0.20.0").unwrap_err();
        assert_eq!(wrong_loader.code, ErrorCode::InvalidArgument);
        assert!(
            wrong_loader.message.contains("fabric-loader:0.20.0"),
            "{}",
            wrong_loader.message
        );
        assert!(
            fabric_declares_loader(&serde_json::json!({ "id": "fabric" }), "0.20.1").is_err(),
            "a profile without libraries proves no loader coordinate"
        );

        // An obfuscated game keeps its intermediary library.
        let obfuscated = serde_json::json!({
            "id": "fabric-loader-0.20.1-1.20.1",
            "inheritsFrom": "1.20.1",
            "libraries": [
                {"name": "net.fabricmc:intermediary:1.20.1"},
                {"name": "net.fabricmc:fabric-loader:0.20.1"}
            ]
        });
        assert!(fabric_declares_loader(&obfuscated, "0.20.1").is_ok());
        assert!(fabric_requires_parent(&obfuscated, "1.20.1").is_ok());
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
    async fn artifact_server(body: Vec<u8>) -> (String, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/installer.jar", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let body = body.clone();
                tokio::spawn(async move {
                    let mut request = [0; 4096];
                    let _ = socket.read(&mut request).await;
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                });
            }
        });
        (url, task)
    }

    #[tokio::test]
    async fn installer_artifact_and_later_files_share_the_task_byte_budget() {
        let body = vec![b'x'; 16 * 1024];
        let sha1 = ylmcl_storage::sha1_hex(&body);
        let (url, server) = artifact_server(body.clone()).await;
        let download = ylmcl_download::DownloadManager::new(ylmcl_download::DownloadConfig {
            speed_limit: Some(32 * 1024),
            ..Default::default()
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let started = std::time::Instant::now();
        let bytes = fetch_installer_artifact(
            &download,
            &dir.path().join("installer.jar"),
            &url,
            &sha1,
            &CancelToken::default(),
            &dir.path().join("cache"),
            &AppConfig::default(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(bytes, body);
        download
            .download(
                &ylmcl_download::DownloadSpec::new([url], sha1, Some(body.len() as u64)),
                dir.path().join("client.jar"),
                Default::default(),
            )
            .await
            .unwrap();
        assert!(
            started.elapsed() >= std::time::Duration::from_millis(900),
            "installer and client must share 32 KiB/s, elapsed {:?}",
            started.elapsed()
        );
        server.abort();
    }
    #[tokio::test]
    async fn installer_artifact_rejects_a_bad_sha1_and_preserves_existing_file() {
        let (url, server) = artifact_server(b"corrupt jar".to_vec()).await;
        let download = ylmcl_download::DownloadManager::new(Default::default()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("installer.jar");
        std::fs::write(&target, b"previous file").unwrap();
        let error = fetch_installer_artifact(
            &download,
            &target,
            &url,
            &ylmcl_storage::sha1_hex(b"trusted jar"),
            &CancelToken::default(),
            &dir.path().join("cache"),
            &AppConfig::default(),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::InstallFailed);
        assert!(error.message.contains("checksum"), "{error}");
        assert_eq!(std::fs::read(&target).unwrap(), b"previous file");
        server.abort();
    }

    #[tokio::test]
    async fn installer_artifact_cancels_during_low_rate_wait() {
        let body = vec![b'x'; 16 * 1024];
        let sha1 = ylmcl_storage::sha1_hex(&body);
        let (url, server) = artifact_server(body).await;
        let download = ylmcl_download::DownloadManager::new(ylmcl_download::DownloadConfig {
            speed_limit: Some(1),
            ..Default::default()
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("installer.jar");
        let cancel = CancelToken::default();
        let task_cancel = cancel.clone();
        let bytes_received = download.network_counter();
        let task_target = target.clone();
        let task = tokio::spawn(async move {
            fetch_installer_artifact(
                &download,
                &task_target,
                &url,
                &sha1,
                &task_cancel,
                &task_target.parent().unwrap().join("cache"),
                &AppConfig::default(),
                None,
            )
            .await
        });
        // Observe the first body read, not an assumed delay for cache setup
        // and loopback. At 1 B/s the body cannot have finished by then.
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while bytes_received.load(std::sync::atomic::Ordering::Relaxed) == 0 {
                assert!(
                    !task.is_finished(),
                    "installer exited before the first body read"
                );
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("installer never reached the rate-limited body");
        cancel.cancel();
        let error = tokio::time::timeout(std::time::Duration::from_secs(1), task)
            .await
            .expect("the rate-limited installer did not stop within one second")
            .unwrap()
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Cancelled);
        assert!(!target.exists());
        server.abort();
    }
}
