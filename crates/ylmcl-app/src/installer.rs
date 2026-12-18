//! Run one Forge/NeoForge installer for an instance.
//!
//! This module owns the installer's materials and staging, not the instance
//! transaction: it downloads the verified installer jar, its tools and the
//! base client jar, runs the processors inside a staging root, then publishes
//! the changed `libraries/` and `versions/` files. The normal install pipeline
//! commits the marker afterwards; until that commits, an old instance keeps
//! working.

pub(crate) mod owned;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;
use ylmcl_contract::{CommandError, ErrorCode};
use ylmcl_core::safe_name;
use ylmcl_download::{CancelToken, DownloadError, DownloadManager, DownloadOptions, DownloadSpec};
use ylmcl_orchestrator::installer::{InstallerProfile, InstallerSide};
use ylmcl_orchestrator::installer_java::{InstallerJava, InstallerJavaRequest};
use ylmcl_orchestrator::installer_run::{
    changed_artifacts, publish_artifacts, run_profile_observed, snapshot_artifacts,
    InstallerRunConfig, InstallerRunError, StepProgress,
};

use crate::source::{cancellation_error, InstallerMaterial};
use crate::AppConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InstallerOutcome {
    pub published: usize,
    pub steps: usize,
    pub verified_products: Option<ylmcl_orchestrator::installer_run::VerifiedProducts>,
}

/// One library the installer profile declares; its downloaded copy is also the
/// processor classpath entry.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ToolLibrary {
    path: String,
    url: Option<String>,
    sha1: Option<String>,
    size: Option<u64>,
}

/// One installer execution's fixed inputs.
pub(crate) struct InstallerJob<'a> {
    pub(crate) progress: Option<&'a crate::job::Job>,
    pub(crate) game_dir: &'a Path,
    /// Live root for durable logs and reuse of independently verified products.
    pub(crate) live_root: &'a Path,
    pub(crate) download_cache: &'a Path,
    pub(crate) job_id: &'a str,
    pub(crate) material: &'a InstallerMaterial,
    pub(crate) installer_java: Option<&'a Path>,
}

/// Execute the installer for `material` and publish its generated files.
pub(crate) async fn run(
    service: &crate::AppService,
    download: &DownloadManager,
    job: InstallerJob<'_>,
    cancel: &CancelToken,
    observe: &mut (dyn FnMut(&StepProgress) + Send),
) -> Result<InstallerOutcome, CommandError> {
    let config = &service.config;
    let InstallerJob {
        progress,
        game_dir,
        live_root,
        download_cache,
        job_id,
        material,
        installer_java,
    } = job;
    let profile = InstallerProfile::parse(&material.install_profile).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("installer profile is unusable: {error}"),
        )
    })?;
    let libraries = game_dir.join("libraries");
    std::fs::create_dir_all(&libraries).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot create {}: {error}", libraries.display()),
        )
    })?;

    // Tool libraries are inputs; they live in the instance library tree so a
    // later repair reuses them instead of downloading them again.
    let tools = profile_libraries(&material.install_profile)?;
    let has_processors = !profile.steps_for(InstallerSide::Client).is_empty();
    let client = has_processors
        .then(|| base_client(&material.base_document))
        .transpose()?;
    let installed = if let Some((_, sha, _)) = &client {
        let hashes = tools
            .iter()
            .filter(|tool| tool.url.as_deref().is_some_and(|url| !url.is_empty()))
            .filter_map(|tool| tool.sha1.as_ref().map(ylmcl_storage::FileHash::sha1))
            .chain(std::iter::once(ylmcl_storage::FileHash::sha1(sha)));
        service
            .installed_artifact_sources(hashes, Some(download_cache), None, live_root)
            .await
    } else {
        Default::default()
    };
    let acquisition = InstallerAcquisition {
        download,
        cache: download_cache,
        config,
        installed,
    };
    let inputs = tools
        .iter()
        .filter(|t| has_processors || t.url.as_deref().is_none_or(str::is_empty))
        .count();
    let mut ready = 0;
    if let Some(j) = progress.filter(|_| inputs > 0) {
        j.stage_count("installer_inputs", 0, inputs as u64, "files");
    }
    for tool in &tools {
        let target = libraries.join(safe_relative(&tool.path)?);
        let url = tool.url.as_deref().filter(|url| !url.is_empty());
        if !has_processors && url.is_some() {
            continue;
        }
        let Some(sha1) = tool.sha1.as_deref() else {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!(
                    "installer tool library {} declares no SHA-1; refusing an unverified installer input",
                    tool.path
                ),
            ));
        };
        if let Some(url) = url {
            acquisition
                .ensure_downloaded(url, sha1, tool.size, &target, cancel)
                .await?;
        } else {
            let bytes = ylmcl_orchestrator::zip::read_zip_entry(
                &material.bytes,
                &format!("maven/{}", tool.path),
                128 * 1024 * 1024,
            )
            .map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!(
                        "cannot read embedded installer library {}: {error}",
                        tool.path
                    ),
                )
            })?;
            let expected = ylmcl_storage::ExpectedSha1::new(sha1, tool.size)
                .map_err(|error| CommandError::invalid_argument(error.to_string()))?;
            if ylmcl_storage::sha1_hex(&bytes) != expected.hex()
                || expected
                    .size()
                    .is_some_and(|size| size != bytes.len() as u64)
            {
                return Err(CommandError::new(
                    ErrorCode::InstallFailed,
                    format!(
                        "embedded installer library {} failed integrity verification",
                        tool.path
                    ),
                ));
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|error| {
                    CommandError::new(ErrorCode::InstallFailed, error.to_string())
                })?;
            }
            ylmcl_storage::write_atomic(&target, &bytes)
                .await
                .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))?;
        }
        ready += 1;
        if let Some(j) = progress {
            j.stage_count("installer_inputs", ready, inputs as u64, "files");
        }
    }
    if !has_processors {
        return Ok(InstallerOutcome {
            published: tools
                .iter()
                .filter(|tool| tool.url.as_deref().is_none_or(|url| url.is_empty()))
                .count(),
            steps: 0,
            verified_products: None,
        });
    }
    let selected = InstallerJava::resolve(&InstallerJavaRequest {
        explicit: installer_java.map(Path::to_path_buf),
        candidates: config.installer_java_candidates.clone(),
    });
    let java = match selected {
        Ok(java) => java.path().to_path_buf(),
        Err(ylmcl_orchestrator::installer_java::InstallerJavaError::Missing) => {
            let major = material.installer_java_major.ok_or_else(|| {
                CommandError::new(
                    ErrorCode::JavaNotFound,
                    "此加载器版本的安装器 Java 要求未知，请指定安装器 Java。",
                )
            })?;
            let config = config.clone();
            let selected = tokio::task::spawn_blocking(move || {
                crate::java::select_for(&config, None, major, &[], false)
            })
            .await
            .map_err(crate::java::error)?;
            match selected {
                Ok((path, ..)) => path,
                Err(error)
                    if error.code == ErrorCode::JavaNotFound
                        && service.config.data_dir.is_some()
                        && cfg!(all(windows, target_arch = "x86_64")) =>
                {
                    service.ensure_java(major, Some(cancel)).await?.path
                }
                Err(error) if error.code == ErrorCode::JavaNotFound => {
                    return Err(CommandError::new(ErrorCode::JavaNotFound, format!("加载器安装需要 Java {major}。请安装对应版本，或指定安装器 Java 后重试。")));
                }
                Err(error) => return Err(error),
            }
        }
        Err(error) => return Err(CommandError::invalid_argument(error.to_string())),
    };
    let _runtime_lease = crate::java::runtime_lease(config.data_dir.as_deref(), &java)?;

    // Validate the installer JVM independently of the game's runtime requirement.
    let probe_path = java.clone();
    let observed = tokio::task::spawn_blocking(move || crate::java_probe::probe(&probe_path))
        .await
        .map_err(crate::java::error)?
        .map_err(CommandError::invalid_argument)?;
    if observed.architecture != std::env::consts::ARCH {
        return Err(CommandError::invalid_argument(
            "安装器 Java 的架构与当前平台不符。",
        ));
    }

    // The installer reads the base client jar; it is also the client the
    // later install plan expects, so a verified copy is not downloaded twice.
    let base = safe_name(&material.base_version);
    let base_jar = game_dir
        .join("versions")
        .join(&base)
        .join(format!("{base}.jar"));
    let (client_url, client_sha1, client_size) =
        client.expect("only processors need the base client");
    acquisition
        .ensure_downloaded(&client_url, &client_sha1, client_size, &base_jar, cancel)
        .await?;

    let cache = live_root
        .join(".ylmcl")
        .join("installers")
        .join(format!("{}.jar", material.sha1));
    if !cache.is_file()
        || ylmcl_storage::sha1_file(&cache)
            .await
            .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?
            != material.sha1
    {
        if let Some(parent) = cache.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("cannot create {}: {error}", parent.display()),
                )
            })?;
        }
        ylmcl_storage::write_atomic(&cache, &material.bytes)
            .await
            .map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("cannot cache installer {}: {error}", material.url),
                )
            })?;
    }

    // Products of the previous successful run for this exact installer jar.
    // A corrupt or missing cache only means the steps run again; it never
    // weakens verification.
    let mut key = processor_key(&java, material, &profile, cancel).await?;
    let recorded_products = if let Some(digest) = &key {
        let _lease = ylmcl_orchestrator::lock_client_root(live_root)
            .await
            .map_err(crate::install_events::install_error)?;
        read_product_manifest(
            &live_root
                .join(".ylmcl/installers")
                .join(format!("{digest}.products.json")),
        )
    } else {
        BTreeMap::new()
    };

    let staging = game_dir
        .join(".ylmcl")
        .join("installer")
        .join(safe_name(job_id));
    // The job id is unique, so a leftover staging directory belongs to an
    // interrupted attempt of this job and can be discarded. A failure to
    // remove it is ignored: the new staging root is created below and the old
    // files are never read.
    let _ = std::fs::remove_dir_all(&staging);
    let staging_libraries = staging.join("libraries");
    std::fs::create_dir_all(&staging_libraries).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot create {}: {error}", staging_libraries.display()),
        )
    })?;
    for tool in &tools {
        let relative = safe_relative(&tool.path)?;
        let source = libraries.join(&relative);
        let target = staging_libraries.join(&relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("cannot create {}: {error}", parent.display()),
                )
            })?;
        }
        std::fs::copy(&source, &target).map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!(
                    "cannot copy installer input {} to its staging root: {error}",
                    source.display()
                ),
            )
        })?;
    }

    let inputs_root = staging.clone();
    let before = tokio::task::spawn_blocking(move || snapshot_artifacts(&inputs_root))
        .await
        .map_err(map_scan_join_error)?
        .map_err(map_run_error)?;
    let log_dir = live_root
        .join(".ylmcl")
        .join("logs")
        .join(format!("installer-{}", safe_name(job_id)));
    let fresh_logs =
        progress.filter(|j| j.is_new_install() && matches!(log_dir.try_exists(), Ok(false)));
    let new_parent = log_dir
        .parent()
        .is_some_and(|p| matches!(p.try_exists(), Ok(false)));
    let run_config = InstallerRunConfig {
        side: InstallerSide::Client,
        java: java.clone(),
        root: staging.clone(),
        installer_jar: cache,
        minecraft_jar: base_jar,
        libraries: staging_libraries,
        log_dir,
        timeout: config.installer_timeout,
        output_limit_bytes: config.installer_output_limit,
        previous_root: Some(live_root.to_path_buf()),
        recorded_products,
    };
    let report = run_profile_observed(&profile, &run_config, cancel, observe).await;
    if let Some(job) = fresh_logs {
        job.installer_files.lock().unwrap().logs(
            &run_config.log_dir,
            new_parent,
            &run_config.java,
            profile.steps_for(InstallerSide::Client).len(),
        );
    }
    let report = report.map_err(map_run_error)?;

    let outputs_root = staging.clone();
    let artifacts = tokio::task::spawn_blocking(move || changed_artifacts(&outputs_root, &before))
        .await
        .map_err(map_scan_join_error)?
        .map_err(map_run_error)?;
    let published = publish_artifacts(game_dir, &artifacts)
        .await
        .map_err(map_run_error)?;
    // No reusable outputs warrant a second pass over the Java image or
    // a durable cache entry. The ordinary publication remains unchanged.
    if report.products.is_empty()
        || (key.is_some()
            && report.steps.iter().any(|step| step.ran)
            && processor_key(&java, material, &profile, cancel).await? != key)
    {
        key = None;
    }
    let verified_products =
        key.map(
            |fingerprint| ylmcl_orchestrator::installer_run::VerifiedProducts {
                fingerprint,
                products: report.products,
            },
        );
    // A leftover staging tree is recoverable garbage, not an install result.
    let _ = std::fs::remove_dir_all(&staging);
    Ok(InstallerOutcome {
        published,
        steps: report.steps.len(),
        verified_products,
    })
}

async fn processor_key(
    java: &Path,
    material: &InstallerMaterial,
    profile: &InstallerProfile,
    cancel: &CancelToken,
) -> Result<Option<String>, CommandError> {
    let java = java.to_owned();
    let installer = material.sha1.clone();
    let base = material.base_document.clone();
    let profile = profile.clone();
    let token = cancel.clone();
    tokio::task::spawn_blocking(move || {
        crate::installer_fingerprint::key(&java, &installer, &base, &profile, &token)
    })
    .await
    .map_err(map_scan_join_error)
}

fn profile_libraries(profile: &Value) -> Result<Vec<ToolLibrary>, CommandError> {
    let Some(value) = profile.get("libraries") else {
        return Ok(Vec::new());
    };
    let array = value.as_array().ok_or_else(|| {
        CommandError::new(
            ErrorCode::InstallFailed,
            "installer profile libraries is not an array",
        )
    })?;
    let mut libraries = Vec::with_capacity(array.len());
    for entry in array {
        let path = entry
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .ok_or_else(|| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    "installer profile names a library without a name",
                )
            })?;
        // The artifact path is the file layout; the name is only identity.
        let artifact = entry
            .get("downloads")
            .and_then(|downloads| downloads.get("artifact"));
        let path = artifact
            .and_then(|artifact| artifact.get("path"))
            .and_then(Value::as_str)
            .unwrap_or(path);
        libraries.push(ToolLibrary {
            path: path.to_string(),
            url: artifact
                .and_then(|artifact| artifact.get("url"))
                .and_then(Value::as_str)
                .map(str::to_string),
            sha1: artifact
                .and_then(|artifact| artifact.get("sha1"))
                .and_then(Value::as_str)
                .map(str::to_string),
            size: artifact
                .and_then(|artifact| artifact.get("size"))
                .and_then(Value::as_u64),
        });
    }
    Ok(libraries)
}

fn base_client(document: &Value) -> Result<(String, String, Option<u64>), CommandError> {
    let client = document
        .get("downloads")
        .and_then(|downloads| downloads.get("client"))
        .ok_or_else(|| {
            CommandError::new(
                ErrorCode::InstallFailed,
                "the base version document declares no client download",
            )
        })?;
    let url = client
        .get("url")
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .ok_or_else(|| {
            CommandError::new(
                ErrorCode::InstallFailed,
                "the base client download has no url",
            )
        })?;
    let sha1 = client
        .get("sha1")
        .and_then(Value::as_str)
        .filter(|sha1| !sha1.is_empty())
        .ok_or_else(|| {
            CommandError::new(
                ErrorCode::InstallFailed,
                "the base client download has no SHA-1; refusing an unverified installer input",
            )
        })?;
    Ok((
        url.to_string(),
        sha1.to_string(),
        client.get("size").and_then(Value::as_u64),
    ))
}

struct InstallerAcquisition<'a> {
    download: &'a DownloadManager,
    cache: &'a Path,
    config: &'a AppConfig,
    installed: ylmcl_download::materials::InstalledArtifacts,
}
impl InstallerAcquisition<'_> {
    async fn ensure_downloaded(
        &self,
        url: &str,
        sha1: &str,
        size: Option<u64>,
        target: &Path,
        cancel: &CancelToken,
    ) -> Result<(), CommandError> {
        if target.is_file() {
            if let Ok(actual) = ylmcl_storage::sha1_file(target).await {
                if actual.eq_ignore_ascii_case(sha1) {
                    return Ok(());
                }
            }
        }
        let spec = DownloadSpec::new([url], sha1, size);
        self.download
            .copy_cached(
                self.cache,
                &spec,
                target,
                DownloadOptions {
                    cancel: Some(cancel.clone()),
                    installed_artifacts: self.installed.clone(),
                    ..DownloadOptions::default()
                },
                self.config.cache_lock_timeout,
                self.config.keep_resumable_parts,
            )
            .await
            .map_err(|error| match error {
                DownloadError::Cancelled { .. } => {
                    cancellation_error("while downloading installer input")
                }
                other => CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("cannot download installer input: {other}"),
                ),
            })?;
        Ok(())
    }
}

fn safe_relative(value: &str) -> Result<PathBuf, CommandError> {
    let path = Path::new(value);
    let mut safe = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => safe.push(part),
            Component::CurDir => {}
            _ => {
                return Err(CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("installer library path {value:?} escapes the library tree"),
                ))
            }
        }
    }
    if safe.as_os_str().is_empty() {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            "installer library path is empty",
        ));
    }
    Ok(safe)
}

/// Read one installer's recorded product hashes. Anything malformed, unsafe or
/// outside `libraries/` is dropped: the manifest only accelerates a repair and
/// never becomes an input the installer trusts by itself.
fn read_product_manifest(path: &Path) -> BTreeMap<PathBuf, String> {
    let Ok(bytes) = std::fs::read(path) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return BTreeMap::new();
    };
    let Some(products) = value.get("products").and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    products
        .iter()
        .filter_map(|(relative, sha1)| {
            let relative = library_relative(relative)?;
            let sha1 = sha1.as_str()?;
            is_sha1(sha1).then(|| (relative, sha1.to_ascii_lowercase()))
        })
        .collect()
}

fn library_relative(value: &str) -> Option<PathBuf> {
    let mut safe = PathBuf::new();
    for component in Path::new(value).components() {
        match component {
            Component::Normal(part) => safe.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    matches!(
        safe.components().next(),
        Some(Component::Normal(first)) if first == "libraries"
    )
    .then_some(safe)
}

fn is_sha1(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn map_run_error(error: InstallerRunError) -> CommandError {
    let (code, message) = match &error {
        InstallerRunError::Cancelled { .. } => (ErrorCode::Cancelled, error.to_string()),
        _ => (ErrorCode::InstallFailed, error.to_string()),
    };
    CommandError::new(code, message)
}

fn map_scan_join_error(error: tokio::task::JoinError) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!("installer artifact scan failed: {error}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn a_processor_free_spec_zero_installer_seeds_verified_embedded_libraries_without_java() {
        use std::io::{Cursor, Write};
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("game");
        let payload = b"verified embedded forge payload";
        let relative = "net/example/forge/1/forge-1.jar";
        let profile = serde_json::json!({"spec":0,"minecraft":"1.12.2","version":"fixture-forge","data":{},"processors":[],"libraries":[
            {"name":"net.example:forge:1","downloads":{"artifact":{"path":relative,"url":"","sha1":ylmcl_storage::sha1_hex(payload),"size":payload.len()}}},
            {"name":"net.example:unused:1","downloads":{"artifact":{"path":"net/example/unused.jar","url":"https://example.invalid/not-needed","sha1":"0000000000000000000000000000000000000000"}}}
        ]});
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(
            format!("maven/{relative}"),
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(payload).unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let material = InstallerMaterial {
            url: "https://example.invalid/installer.jar".into(),
            sha1: ylmcl_storage::sha1_hex(&bytes),
            bytes,
            install_profile: profile,
            installer_java_major: Some(8),
            base_version: "1.12.2".into(),
            base_document: serde_json::json!({}),
        };
        let downloader = DownloadManager::new(Default::default()).unwrap();
        let service = crate::AppService::new(AppConfig::default()).unwrap();
        let outcome = run(
            &service,
            &downloader,
            InstallerJob {
                progress: None,
                game_dir: &root,
                live_root: &root,
                download_cache: &root.join("cache"),
                job_id: "fixture",
                material: &material,
                installer_java: None,
            },
            &CancelToken::default(),
            &mut |_| {},
        )
        .await
        .unwrap();
        assert_eq!(outcome.steps, 0);
        assert_eq!(outcome.published, 1);
        assert_eq!(
            std::fs::read(root.join("libraries").join(relative)).unwrap(),
            payload
        );
        assert!(!root.join("libraries/net/example/unused.jar").exists());
    }
    use serde_json::json;

    #[test]
    fn profile_libraries_keep_the_artifact_path_and_checksum() {
        let profile = json!({
            "libraries": [{
                "name": "net.minecraftforge:installertools:1.3.0",
                "downloads": { "artifact": {
                    "path": "net/minecraftforge/installertools/1.3.0/installertools-1.3.0.jar",
                    "url": "https://example.test/tool.jar",
                    "sha1": "0123456789abcdef0123456789abcdef01234567",
                    "size": 10
                }}
            }]
        });
        let tools = profile_libraries(&profile).unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(
            tools[0].path,
            "net/minecraftforge/installertools/1.3.0/installertools-1.3.0.jar"
        );
        assert_eq!(tools[0].size, Some(10));
    }

    #[test]
    fn a_product_manifest_keeps_only_safe_library_hashes() {
        let data = tempfile::tempdir().unwrap();
        let path = data.path().join("products.json");
        std::fs::write(
            &path,
            serde_json::to_vec(&json!({
                "products": {
                    "libraries/net/example/lib.jar": "0123456789ABCDEF0123456789ABCDEF01234567",
                    "libraries/../escape.jar": "0123456789abcdef0123456789abcdef01234567",
                    "versions/custom.jar": "0123456789abcdef0123456789abcdef01234567",
                    "libraries/bad-sha.jar": "not-a-sha1"
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let products = read_product_manifest(&path);
        assert_eq!(
            products.get(&PathBuf::from("libraries/net/example/lib.jar")),
            Some(&"0123456789abcdef0123456789abcdef01234567".to_string()),
            "only a safe libraries/ path with a full SHA-1 is accepted"
        );
        assert_eq!(products.len(), 1);
    }

    #[test]
    fn a_missing_or_corrupt_product_manifest_reads_as_empty() {
        let data = tempfile::tempdir().unwrap();
        assert!(read_product_manifest(&data.path().join("missing.json")).is_empty());
        let path = data.path().join("corrupt.json");
        std::fs::write(&path, b"{not json").unwrap();
        assert!(read_product_manifest(&path).is_empty());
    }

    #[test]
    fn a_library_path_may_not_escape_the_library_tree() {
        assert!(safe_relative("../escape.jar").is_err());
        assert!(safe_relative("C:/absolute.jar").is_err());
        assert!(safe_relative("").is_err());
        assert_eq!(
            safe_relative("net/example/lib.jar").unwrap(),
            PathBuf::from("net/example/lib.jar")
        );
    }

    #[test]
    fn the_base_client_needs_a_declared_checksum() {
        let document = json!({
            "downloads": { "client": { "url": "https://example.test/client.jar", "sha1": "abc" } }
        });
        assert_eq!(
            base_client(&document).unwrap().0,
            "https://example.test/client.jar"
        );
        let no_checksum = json!({
            "downloads": { "client": { "url": "https://example.test/client.jar" } }
        });
        assert!(base_client(&no_checksum).is_err());
    }
}
