//! One job's install pipeline: metadata, plan, asset index, orchestrator.
//!
//! Everything below happens inside the job, once. The CLI does not fetch the
//! manifest, parse the version document or download the asset index itself; it
//! hands a request to the service and prints the events and the outcome.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::{broadcast, mpsc};
use ylmcl_contract::{
    CommandError, ConcurrencyLimit, ErrorCode, InstanceComponent, SourceMode, SourcePreference,
    SpeedLimit, StartInstallRequest,
};
use ylmcl_core::install_plan::{resolve_install_version, resolve_local_repair_version};
use ylmcl_core::launch::local_version_dir;
use ylmcl_core::{
    ChecksumPolicy, InstallRequest, InstanceDocument, InstanceOverrides, IsolationFacts,
    IsolationPolicy, LaunchProfile, LoaderSelection, PlanPaths, RuleEnvironment, SafeRelativePath,
    VersionDocument, VersionGraph,
};
use ylmcl_download::{DownloadManager, DownloadSourceMode};
use ylmcl_orchestrator::installer_run::StepProgress;
use ylmcl_orchestrator::{
    AdaptiveConfig, HttpSidecarResolver, InstallEvent, InstallInput, InstallOptions,
    InstallOrchestrator, OrchestratorConfig, OrchestratorError,
};

use crate::install_events::{install_error, EventCoalescer, PushOutcome};
use crate::source::InstallerMaterial;

use crate::job::Job;
use crate::{AppConfig, AppService, JobEvent, JobOutcome};

/// The per-request values, with service defaults applied and invalid values
/// rejected once, at the boundary.
#[derive(Clone)]
pub(crate) struct Settings {
    pub(crate) root: PathBuf,
    /// The base game version the source resolves. A Fabric profile gets its
    /// own installed id, but it still inherits from this version.
    pub(crate) version: String,
    /// Components beyond the base game, taken from the persisted instance.
    pub(crate) components: Vec<InstanceComponent>,
    pub(crate) cache: Option<PathBuf>,
    pub(crate) concurrency: ConcurrencyLimit,
    pub(crate) source_mode: SourceMode,
    /// Where version-list metadata may come from. It is independent of the
    /// file-download policy and is never used for authentication.
    pub(crate) version_source: SourcePreference,
    /// Byte-rate policy selected when this job starts.
    pub(crate) speed_limit: SpeedLimit,
    /// The persisted instance this job installs for, when it is not an
    /// ad-hoc game directory.
    pub(crate) instance: Option<crate::instances::LoadedInstance>,
    /// The scope whose runtime lock this job owns until it terminates.
    pub(crate) scope: crate::runtime::SessionScope,
    /// An explicit Java for an installer-backed loader; never the game Java
    /// unless the caller named that same path as the installer Java.
    pub(crate) installer_java: Option<PathBuf>,
    /// An explicitly trusted installer SHA-1, used only when the source host
    /// cannot serve a sidecar. The bytes are still verified.
    pub(crate) installer_sha1: Option<String>,
    /// The instance's explicit policy (`None` inherits the launcher default).
    pub(crate) isolation_policy: Option<IsolationPolicy>,
    /// The launcher-level default applied when the instance has no override.
    pub(crate) launcher_isolation_policy: IsolationPolicy,
}

impl Settings {
    pub(crate) fn resolve(
        config: &AppConfig,
        request: &StartInstallRequest,
        instance: Option<crate::instances::LoadedInstance>,
    ) -> Result<Self, CommandError> {
        let (persisted, launcher_isolation_policy) = match config.data_dir.as_deref() {
            Some(data_dir) => {
                let (settings, isolation) = crate::instances::launcher_preferences(data_dir)?;
                (Some(settings), isolation)
            }
            None => (None, IsolationPolicy::default()),
        };
        let (root, version, scope) = match (&request.target, instance.as_ref()) {
            (ylmcl_contract::InstallDestination::Instance { .. }, Some(instance)) => {
                let version = if instance.preserves_existing_layout() {
                    instance.runtime_version()?
                } else {
                    instance.game_version()?
                };
                (
                    instance.game_dir(),
                    version,
                    crate::runtime::SessionScope::for_instance(instance),
                )
            }
            (ylmcl_contract::InstallDestination::Directory { version, game_dir }, None) => {
                let version = version.trim();
                if version.is_empty() {
                    return Err(CommandError::invalid_argument("version must not be empty"));
                }
                let root = if game_dir.as_os_str().is_empty() {
                    let target = persisted
                        .as_ref()
                        .and_then(|settings| settings.download.target_dir.as_deref())
                        .ok_or_else(|| {
                            CommandError::invalid_argument("game_dir must not be empty")
                        })?;
                    crate::storage_center::check_path(
                        config.data_dir.as_deref(),
                        crate::storage_center::Area::Target,
                        target,
                    )?;
                    prepare_setting_directory(target, "target_dir")?
                } else {
                    let root = std::path::absolute(game_dir)
                        .map_err(|e| CommandError::invalid_argument(e.to_string()))?;
                    // A durable retry has already frozen the resolved setting here.
                    crate::storage_center::check_path(
                        config.data_dir.as_deref(),
                        crate::storage_center::Area::Target,
                        &root,
                    )?;
                    root
                };
                let scope = crate::runtime::SessionScope::for_game_dir(&root);
                (root, version.to_owned(), scope)
            }
            _ => {
                return Err(CommandError::invalid_argument(
                    "install target could not be resolved",
                ))
            }
        };
        let concurrency = request
            .concurrency
            .or_else(|| {
                persisted
                    .as_ref()
                    .map(|settings| settings.download.concurrency)
            })
            .unwrap_or(config.default_concurrency);
        if let ConcurrencyLimit::Fixed { level } = concurrency {
            if !(1..=256).contains(&level) {
                return Err(CommandError::invalid_argument(format!(
                    "concurrency must be between 1 and 256, got {level}"
                )));
            }
        }
        let source_mode = request
            .source_mode
            .or_else(|| {
                persisted
                    .as_ref()
                    .map(|settings| settings.sources.file_downloads.source_mode())
            })
            .unwrap_or(config.default_source_mode);
        let version_source = persisted
            .as_ref()
            .map(|settings| settings.sources.version_list)
            .unwrap_or_default();
        let speed_limit = persisted
            .as_ref()
            .map(|settings| settings.download.speed_limit)
            .unwrap_or_default();
        // Cache precedence: request > persisted setting > legacy AppConfig.
        // Only the persisted directory is a new user-selected location, so it
        // is created and probed here; an existing cache is never moved or
        // deleted, and a running job keeps the path it started with.
        let cache = if let Some(cache) = request.cache.clone() {
            crate::storage_center::check_path(
                config.data_dir.as_deref(),
                crate::storage_center::Area::Cache,
                &cache,
            )?;
            Some(cache)
        } else if let Some(cache_dir) = persisted
            .as_ref()
            .and_then(|settings| settings.download.cache_dir.as_deref())
        {
            crate::storage_center::check_path(
                config.data_dir.as_deref(),
                crate::storage_center::Area::Cache,
                cache_dir,
            )?;
            Some(prepare_setting_directory(cache_dir, "cache_dir")?)
        } else {
            config.cache.clone()
        };
        Ok(Self {
            root,
            version,
            components: instance
                .as_ref()
                .map(|instance| instance.document.components.clone())
                .unwrap_or_default(),
            cache,
            concurrency,
            source_mode,
            version_source,
            speed_limit,
            isolation_policy: instance
                .as_ref()
                .and_then(|instance| instance.document.settings.isolation_policy),
            launcher_isolation_policy,
            instance,
            scope,
            installer_java: request.installer_java.clone(),
            installer_sha1: request.installer_sha1.clone(),
        })
    }
}

impl AppConfig {
    /// Compose the orchestrator settings for one job. A fixed concurrency drives
    /// both limiters and has no controller; a guardrail profile owns an
    /// adaptive controller. Each job builds its own orchestrator, so these
    /// settings (and the failure circuit inside it) are per job.
    fn orchestrator_config(&self, settings: &Settings) -> OrchestratorConfig {
        let mut config = OrchestratorConfig {
            verify_existing: self.verify_existing,
            keep_resumable_parts: self.keep_resumable_parts,
            lock_timeout: self.lock_timeout,
            download_cache: settings.cache.clone(),
            asset_base_url: self.assets_base_url.clone(),
            cache_gc: self.cache_gc.clone(),
            cache_lock_timeout: self.cache_lock_timeout,
            ..OrchestratorConfig::default()
        };
        config.download.source_mode = download_source(settings.source_mode);
        config.download.speed_limit = speed_limit_bytes(settings.speed_limit);
        config.download.verbose = self.verbose;
        let ceiling = download_ceiling(settings.concurrency);
        config.max_concurrency = ceiling;
        config.download.concurrency = ceiling;
        config.download.origin_concurrency = ceiling;
        config.download.adaptive = download_adaptation(settings.concurrency);
        config
    }
}

/// A persisted target/cache directory is created if needed and probed once at
/// job start. A file at that path, an un-creatable path or an unwritable path
/// is an argument error before any download or transaction starts; the old
/// directory is never touched.
fn prepare_setting_directory(path: &Path, what: &str) -> Result<PathBuf, CommandError> {
    if path.as_os_str().is_empty() {
        return Err(CommandError::invalid_argument(format!(
            "{what} must not be empty"
        )));
    }
    let absolute = std::path::absolute(path).map_err(|error| {
        CommandError::invalid_argument(format!("cannot resolve {what} {}: {error}", path.display()))
    })?;
    if let Ok(metadata) = std::fs::metadata(&absolute) {
        if !metadata.is_dir() {
            return Err(CommandError::invalid_argument(format!(
                "{what} {} is not a directory",
                absolute.display()
            )));
        }
    }
    std::fs::create_dir_all(&absolute).map_err(|error| {
        CommandError::invalid_argument(format!(
            "cannot create {what} {}: {error}",
            absolute.display()
        ))
    })?;
    static PROBE_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = PROBE_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let probe = absolute.join(format!(
        ".ylmcl-write-probe-{}-{stamp}-{sequence}",
        std::process::id()
    ));
    probe_directory_exclusive(&probe).map_err(|error| {
        CommandError::invalid_argument(format!(
            "{what} {} is not writable: {error}",
            absolute.display()
        ))
    })?;
    Ok(absolute)
}

/// Only remove a probe after this call exclusively created it. A collision
/// (including a user file or symlink) is an error and leaves the path intact.
fn probe_directory_exclusive(probe: &Path) -> std::io::Result<()> {
    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(probe)?;
    drop(file);
    std::fs::remove_file(probe)
}

/// Map the settings vocabulary onto the downloader's optional byte rate.
pub(crate) fn speed_limit_bytes(limit: SpeedLimit) -> Option<u64> {
    match limit {
        SpeedLimit::Unlimited => None,
        SpeedLimit::BytesPerSecond { bytes_per_second } => Some(bytes_per_second),
    }
}

pub(crate) fn download_source(mode: SourceMode) -> DownloadSourceMode {
    match mode {
        SourceMode::Auto => DownloadSourceMode::Auto,
        SourceMode::Official => DownloadSourceMode::Official,
        SourceMode::Bmclapi => DownloadSourceMode::Bmclapi,
    }
}

fn prepare_game_dir(path: &std::path::Path) -> Result<PathBuf, CommandError> {
    std::fs::create_dir_all(path).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot create game directory {}: {error}", path.display()),
        )
    })?;
    Ok(std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// Everything one job prepared before the first file is staged.
struct PreparedInstall {
    orchestrator: InstallOrchestrator,
    input: InstallInput,
    /// Forge/NeoForge only: the verified installer and the downloader to
    /// fetch its inputs. Vanilla and Fabric have none.
    installer: Option<InstallerPhase>,
}

struct InstallerPhase {
    material: InstallerMaterial,
    download: DownloadManager,
}

/// Fetch metadata, resolve the plan and the asset index, and build the one
/// orchestrator this job uses.
async fn prepare(
    runtime: &ylmcl_download::DownloadRuntime,
    config: &AppConfig,
    settings: &Settings,
    job: &Job,
    preview_scratch: Option<&Path>,
) -> Result<PreparedInstall, CommandError> {
    let mut orchestrator_config = config.orchestrator_config(settings);
    let mut game_sources = vec![];
    let mut local_first = false;
    if let Some(data) = config.data_dir.clone() {
        let destination = settings.root.clone();
        let cache = settings.cache.clone();
        let (objects, roots, prefer) = tokio::task::spawn_blocking(move || {
            let mut roots = Vec::new();
            // Donors are optional. A damaged registry must not make a valid
            // installation impossible or hide an error in its own target.
            let mut dirs = crate::version_pools::registered_paths(&data).unwrap_or_else(|e| {
                ylmcl_storage::diagnostic!("cannot read external asset roots: {}", e.message);
                vec![]
            });
            match crate::instances::load_registry(&data) {
                Ok(mut registry) => {
                    registry
                        .instances
                        .sort_by_key(|i| std::cmp::Reverse(i.document.updated_unix_ms));
                    for i in registry.instances {
                        let path = i.game_dir();
                        if path == destination {
                            continue;
                        }
                        if roots.len() < 8
                            && !i.is_local()
                            && i.document.install_revision > 0
                            && i.dir.file_name() == Some(std::ffi::OsStr::new(i.id()))
                            && path == i.dir.join("game")
                        {
                            // Do not grant implicit donor status through a reparse point.
                            if let Some(real) = i
                                .dir
                                .parent()
                                .and_then(|r| r.canonicalize().ok())
                                .map(|root| root.join(i.id()).join("game"))
                                .filter(|p| path.canonicalize().ok().as_ref() == Some(p))
                            {
                                roots.push(real);
                            }
                        }
                        dirs.push(path);
                    }
                }
                Err(e) => {
                    ylmcl_storage::diagnostic!("cannot read instance asset roots: {}", e.message)
                }
            }
            let volume = |p: &Path| ylmcl_storage::directory_identity(p).ok().flatten();
            let mut prefer = false;
            if !roots.is_empty() {
                if let Some((target, cas)) =
                    volume(&destination).zip(cache.as_deref().and_then(volume))
                {
                    prefer = !target.same_volume(cas);
                    if prefer {
                        roots.sort_by_cached_key(|p| {
                            !volume(p).is_some_and(|v| v.same_volume(target))
                        });
                    }
                }
            }
            (
                ylmcl_download::materials::AssetObjectSources::from_game_dirs(dirs),
                roots,
                prefer,
            )
        })
        .await
        .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
        orchestrator_config.asset_object_sources = objects;
        game_sources = roots;
        local_first = prefer;
    }
    let download = runtime
        .manager(orchestrator_config.download.clone())
        .map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot start downloader: {error}"),
            )
        })?;
    job.track_download(&download);
    let cancel = &job.cancel;
    let sidecars = HttpSidecarResolver::with_download(
        download.clone(),
        cancel.clone(),
        config.sidecar_timeout,
    );
    if let Some(instance) = settings
        .instance
        .as_ref()
        .filter(|instance| instance.preserves_existing_layout())
    {
        let input = prepare_local_repair(settings, instance).await?;
        orchestrator_config.verify_existing = true;
        return Ok(PreparedInstall {
            orchestrator: InstallOrchestrator::new(
                download,
                Arc::new(sidecars),
                orchestrator_config,
            ),
            input,
            installer: None,
        });
    }
    let game_dir = if preview_scratch.is_some() {
        std::path::absolute(&settings.root)
            .map_err(|e| CommandError::invalid_argument(e.to_string()))?
    } else {
        prepare_game_dir(&settings.root)?
    };
    let work = preview_scratch.unwrap_or(&game_dir);
    let blob_cache = settings
        .cache
        .clone()
        .unwrap_or_else(|| work.join(".ylmcl-download-cache"));
    // The source owns which documents a combination needs: the official
    // manifest chain for vanilla, or a Fabric profile plus its inherited game
    // version. The planner stays offline and only sees the finished graph.
    let prism_patch = match settings.instance.as_ref() {
        Some(instance) => crate::modpack::prism::load_patch(instance).await?,
        None => None,
    };
    let components = if prism_patch
        .as_ref()
        .is_some_and(|patch| patch.replaces_profile())
    {
        &[]
    } else {
        settings.components.as_slice()
    };
    let mut resolved = crate::source::resolve(
        config,
        &settings.version,
        components,
        settings.installer_sha1.as_deref(),
        crate::source::SourceChoices {
            job,
            download: &download,
            cache: &blob_cache,
            installer_dir: &work.join(".ylmcl").join("installers"),
            version: settings.version_source,
        },
        cancel,
    )
    .await?;
    if let Some(patch) = prism_patch {
        patch.apply(&mut resolved)?;
    }
    let installer_material = resolved.installer;
    if let Some(instance) = &settings.instance {
        orchestrator_config.managed_instance = Some(instance.id().to_owned());
        orchestrator_config.registry_baseline = instance.last_publication().map(str::to_owned);
        orchestrator_config.registry_revision = instance.document.install_revision;
    }
    if let Some(material) = installer_material.as_ref() {
        orchestrator_config
            .document_digests
            .push(("loader-installer.jar".into(), material.sha1.clone()));
    }
    let mut graph = VersionGraph::new();
    let mut seen = std::collections::HashSet::new();
    for (loaded, (id, json)) in resolved.documents.into_iter().enumerate() {
        crate::metadata::accept_chain_document(&id, &json, &mut seen, loaded)?;
        if orchestrator_config.managed_instance.is_some() {
            let bytes = serde_json::to_vec(&json)
                .map_err(|e| CommandError::invalid_argument(e.to_string()))?;
            orchestrator_config
                .document_digests
                .push((id.clone(), ylmcl_storage::sha1_hex(&bytes)));
        }
        graph.insert(id.clone(), json).map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("invalid version {id}: {error}"),
            )
        })?;
    }
    let request = InstallRequest {
        root_id: resolved.root_id.clone(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(game_dir.clone(), game_dir.clone()),
        instance: InstanceOverrides::default(),
        checksum_policy: resolved.checksum_policy,
        loader: resolved.loader,
        launch: LaunchProfile::default(),
    };
    // Read the merged version type from the identity facts first: isolation
    // only changes where the writable directory lives, never the identity.
    let version = resolve_install_version(&graph, request).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot plan install: {error}"),
        )
    })?;
    let policy = settings
        .isolation_policy
        .unwrap_or(settings.launcher_isolation_policy);
    let isolation = if settings.instance.is_some() {
        let mod_capable = crate::source::loader_component(&settings.components)?.is_some();
        let facts = IsolationFacts {
            mod_capable,
            release: Some(version.version_type().eq_ignore_ascii_case("release")),
        };
        policy.resolve(facts).map_err(|error| {
            CommandError::new(
                ErrorCode::InvalidArgument,
                format!("cannot decide isolation policy {policy}: {error}"),
            )
        })?
    } else {
        false
    };
    if let Some(instance) = settings.instance.as_ref() {
        crate::instances::ensure_isolation_change(instance, isolation)?;
    }
    let (plan, instance) = version.finish(isolation).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot plan install: {error}"),
        )
    })?;

    let installer = installer_material.map(|material| InstallerPhase {
        material,
        download: download.clone(),
    });
    Ok(PreparedInstall {
        orchestrator: InstallOrchestrator::new(download, Arc::new(sidecars), orchestrator_config)
            .with_game_sources(game_sources, local_first),
        input: InstallInput { plan, instance },
        installer,
    })
}

async fn prepare_local_repair(
    settings: &Settings,
    instance: &crate::instances::LoadedInstance,
) -> Result<InstallInput, CommandError> {
    let root = &settings.root;
    let folder = &settings.version;
    let writable = instance.writable_game_dir(folder, instance.isolation_override()?);
    let error = |error: ylmcl_core::PlanError| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot plan local repair: {error}"),
        )
    };
    let mut graph = VersionGraph::new();
    let mut seen = HashSet::new();
    let mut current = Some(folder.clone());
    while let Some(id) = current {
        let document = read_local_document(root, id).await?;
        let loaded = seen.len();
        current = crate::metadata::accept_chain_document(
            &document.id,
            &document.json,
            &mut seen,
            loaded,
        )?;
        graph.insert_document(document);
    }
    let request = InstallRequest {
        root_id: folder.clone(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(root, root),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::AllowMavenSidecar,
        loader: LoaderSelection::Auto,
        launch: LaunchProfile::default(),
    };
    let resolved = resolve_local_repair_version(&graph, request).map_err(error)?;
    let jar_id = resolved.client_folder().to_owned();
    let jar_document = local_version_dir(root, &jar_id)
        .map_err(error)?
        .join(format!("{jar_id}.json"));
    let extra = if graph.get(&jar_id).is_none() && jar_document.is_file() {
        Some(read_local_document(root, jar_id.clone()).await?)
    } else {
        None
    };
    let plan = resolved
        .finish_repair(&writable, graph.get(&jar_id).or(extra.as_ref()))
        .map_err(error)?;
    let marker = if instance.document.source.adapter.as_deref()
        == Some(crate::source::CLIENT_PACK_ADAPTER)
    {
        let mut json = graph
            .get(folder)
            .expect("root document was loaded")
            .json
            .clone();
        json["jar"] = serde_json::Value::String(jar_id);
        InstanceDocument {
            relative: SafeRelativePath::parse(format!("versions/{folder}/{folder}.json"))
                .map_err(error)?,
            json,
        }
    } else {
        InstanceDocument {
            relative: SafeRelativePath::parse(format!(".ylmcl/repairs/{}.json", instance.id()))
                .map_err(error)?,
            json: serde_json::json!({ "version": folder }),
        }
    };
    Ok(InstallInput {
        plan,
        instance: marker,
    })
}

async fn read_local_document(root: &Path, id: String) -> Result<VersionDocument, CommandError> {
    let path = local_version_dir(root, &id)
        .map_err(|error| CommandError::invalid_argument(error.to_string()))?
        .join(format!("{id}.json"));
    let bytes = tokio::fs::read(&path).await.map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot read {}: {error}", path.display()),
        )
    })?;
    let json = serde_json::from_slice(&bytes).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot parse {}: {error}", path.display()),
        )
    })?;
    Ok(VersionDocument { id, json })
}

pub(crate) async fn quote_plan(
    service: &AppService,
    request: StartInstallRequest,
    components: Vec<InstanceComponent>,
) -> Result<
    (
        ylmcl_core::InstallPlan,
        PathBuf,
        bool,
        InstallOrchestrator,
        Job,
    ),
    CommandError,
> {
    let instance = match &request.target {
        ylmcl_contract::InstallDestination::Instance { instance_id } => Some(
            crate::instances::load(service.require_data_dir()?, instance_id)?,
        ),
        _ => None,
    };
    let mut settings = Settings::resolve(&service.config, &request, instance)?;
    if !components.is_empty() {
        crate::source::loader_component(&components)?;
        settings.components = components;
    }
    let scratch = tempfile::tempdir().map_err(|e| CommandError::invalid_argument(e.to_string()))?;
    let job = Job::new(
        "cost-preview".into(),
        settings.root.clone(),
        "安装估算".into(),
    );
    let ready = prepare(
        &service.download_runtime,
        &service.config,
        &settings,
        &job,
        Some(scratch.path()),
    )
    .await?;
    let cache = settings
        .cache
        .unwrap_or_else(|| settings.root.join(".ylmcl-download-cache"));
    Ok((
        ready.input.plan,
        cache,
        ready.installer.is_some(),
        ready.orchestrator,
        job,
    ))
}

/// Resolve the installer Java and run one verified installer to its staging
/// publish. Step events are sent immediately; the install transaction and its
/// coalesced file events start afterwards.
async fn run_installer_phase(
    job: &Arc<Job>,
    events: &broadcast::Sender<JobEvent>,
    service: &AppService,
    settings: &Settings,
    phase: InstallerPhase,
) -> Result<
    (
        tempfile::TempDir,
        Vec<ylmcl_orchestrator::installer_run::InstallerArtifact>,
        Option<ylmcl_orchestrator::installer_run::VerifiedProducts>,
    ),
    CommandError,
> {
    let parent = settings.root.join(if job.is_new_install() {
        ".ylmcl"
    } else {
        ".ylmcl/installer-work"
    });
    std::fs::create_dir_all(&parent)
        .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
    let scratch = tempfile::Builder::new()
        .prefix("prepared-")
        .tempdir_in(parent)
        .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
    let job_for_step = Arc::clone(job);
    let events_for_step = events.clone();
    let mut observe = move |step: &StepProgress| {
        let event = InstallEvent::InstallerStep {
            index: step.index,
            total: step.total,
            tool: step.tool.clone(),
            ran: step.ran,
            outputs: step.outputs,
            output_truncated: step.output_truncated,
        };
        job_for_step.record(&event);
        let _ = events_for_step.send(JobEvent::Progress {
            job_id: job_for_step.id.clone(),
            event,
        });
    };
    let run = crate::installer::run(
        service,
        &phase.download,
        crate::installer::InstallerJob {
            progress: Some(job),
            game_dir: scratch.path(),
            live_root: &settings.root,
            download_cache: &settings
                .cache
                .clone()
                .unwrap_or_else(|| settings.root.join(".ylmcl-download-cache")),
            job_id: &job.id,
            material: &phase.material,
            installer_java: settings.installer_java.as_deref(),
        },
        &job.cancel,
        &mut observe,
    )
    .await?;
    let from = scratch.path().to_owned();
    let artifacts = tokio::task::spawn_blocking(move || {
        ylmcl_orchestrator::installer_run::changed_artifacts(&from, &Default::default())
    })
    .await
    .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?
    .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
    Ok((scratch, artifacts, run.verified_products))
}

/// Delivery cadence for buffered progress. Long enough that a file storm is
/// one batch, short enough that a shell still feels live.
const COALESCE_INTERVAL: Duration = Duration::from_millis(20);
/// Hard bound on one job's pending batch. A fast install must not grow memory
/// with the file count: past this, the oldest intermediate progress is
/// coalesced away (and counted), while control and terminal events are kept.
const COALESCE_CAPACITY: usize = 256;

/// Record progress and fan one event out to every subscriber.
///
/// One `InstallEvent` per file is what the orchestrator emits; one line per
/// file is not what a subscriber should have to keep up with. Events go
/// through the contract's coalescer, are delivered every
/// [`COALESCE_INTERVAL`] (or immediately when control events are backed up),
/// and whatever was coalesced away is reported once per batch as
/// [`JobEvent::ProgressDropped`]. The terminal event always survives and is
/// last. Coarse progress is recorded per event, so `status` never depends on
/// the stream.
async fn forward_events(
    job: Arc<Job>,
    events: broadcast::Sender<JobEvent>,
    mut receiver: mpsc::Receiver<InstallEvent>,
    channel_dropped: Arc<std::sync::atomic::AtomicU64>,
) {
    let mut coalescer = EventCoalescer::new(COALESCE_INTERVAL, COALESCE_CAPACITY);
    let mut delivered_dropped = 0u64;
    let mut ticker = tokio::time::interval(COALESCE_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            queued = receiver.recv() => match queued {
                Some(event) => {

                    if !accept_event(
                        &mut coalescer,
                        event,
                        &job,
                        &events,
                        &mut delivered_dropped,
                        &channel_dropped,
                    ) {
                        // The terminal event was accepted; nothing may follow it.
                        break;
                    }
                }
                None => break,
            },
            _ = ticker.tick() => {
                flush_batch(
                    &mut coalescer,
                    &job,
                    &events,
                    &mut delivered_dropped,
                    &channel_dropped,
                );
            }
        }
    }
    // Flush the tail: the held terminal event and the final drop count.
    flush_batch(
        &mut coalescer,
        &job,
        &events,
        &mut delivered_dropped,
        &channel_dropped,
    );
}

/// Offer one event to the coalescer, flushing first only when it reports
/// backpressure (a control event with no progress left to displace). Returns
/// false once the stream is closed to further business events.
fn accept_event(
    coalescer: &mut EventCoalescer,
    event: InstallEvent,
    job: &Job,
    events: &broadcast::Sender<JobEvent>,
    delivered_dropped: &mut u64,
    channel_dropped: &std::sync::atomic::AtomicU64,
) -> bool {
    loop {
        match coalescer.try_push(event.clone(), Instant::now()) {
            PushOutcome::Closed => return false,
            PushOutcome::Backpressure => {
                flush_batch(coalescer, job, events, delivered_dropped, channel_dropped);
            }
            _ => return true,
        }
    }
}

/// Deliver everything queued (the coalescer puts a held terminal event last)
/// followed by the number of progress events coalesced away since the previous
/// flush.
fn flush_batch(
    coalescer: &mut EventCoalescer,
    job: &Job,
    events: &broadcast::Sender<JobEvent>,
    delivered_dropped: &mut u64,
    channel_dropped: &std::sync::atomic::AtomicU64,
) {
    for event in coalescer.take() {
        job.deliver_progress(
            events,
            JobEvent::Progress {
                job_id: job.id.clone(),
                event,
            },
        );
    }
    // Two loss sources, one report: events the orchestrator could not enqueue
    // (queue full) and events the coalescer displaced. A subscriber that adds
    // delivered + dropped gets the number of events the install produced.
    let dropped = coalescer.dropped() + channel_dropped.load(std::sync::atomic::Ordering::Relaxed);
    if dropped > *delivered_dropped {
        job.deliver_progress(
            events,
            JobEvent::ProgressDropped {
                job_id: job.id.clone(),
                dropped: dropped - *delivered_dropped,
            },
        );
        *delivered_dropped = dropped;
    }
}

/// Run one job to its terminal outcome. Never panics for an install failure:
/// metadata errors, orchestrator errors and cancellation all become outcomes.
pub(crate) async fn run(
    job: Arc<Job>,
    service: AppService,
    settings: Settings,
    events: broadcast::Sender<JobEvent>,
) -> JobOutcome {
    let config = &service.config;
    if let Some(message) = config.test_panic.as_deref() {
        panic!("{message}");
    }
    if job.cancel.is_cancelled() {
        return JobOutcome::Cancelled;
    }
    let PreparedInstall {
        mut orchestrator,
        input,
        installer,
    } = match prepare(&service.download_runtime, config, &settings, &job, None).await {
        Ok(prepared) => prepared,
        // A cancelled job reports Cancelled even when the request that lost the
        // race failed first: the user asked to stop, not to fail.
        Err(error) => {
            return if job.cancel.is_cancelled() {
                JobOutcome::Cancelled
            } else {
                JobOutcome::Failed(error)
            }
        }
    };

    // Keep the private workspace alive across transfer retries. The game tree receives
    // processor products in the same transaction as every other material and the version marker.
    let mut early = None;
    let processor_workspace = if let Some(phase) = installer {
        let supplied = crate::installer::supplied_inputs(&phase.material);
        let observed = Arc::clone(&job);
        early = match orchestrator
            .prepare_loader_observed(&input.plan, &job.cancel, &supplied, move |update| {
                observed.record_loader_cache(update);
            })
            .await
        {
            Ok(early) => early,
            Err(_) if job.cancel.is_cancelled() => return JobOutcome::Cancelled,
            Err(error) => return JobOutcome::Failed(install_error(error)),
        };
        job.set_phase("preparing_loader");
        match run_installer_phase(&job, &events, &service, &settings, phase).await {
            Ok((scratch, files, products)) => {
                if let Err(error) =
                    orchestrator.use_installer_artifacts(files, &input.instance.relative, products)
                {
                    if let Some(work) = early.take() {
                        work.settle().await;
                    }
                    return JobOutcome::Failed(install_error(error));
                }
                Some(scratch)
            }
            Err(error) => {
                if let Some(work) = early.take() {
                    work.settle().await;
                }
                return if job.cancel.is_cancelled() {
                    JobOutcome::Cancelled
                } else {
                    JobOutcome::Failed(error)
                };
            }
        }
    } else {
        None
    };

    // A bounded queue: the orchestrator drops (and counts) events instead of
    // blocking, so a consumer that stalls cannot grow this install's memory
    // with the number of files. Both drop sources are reported through the same
    // `ProgressDropped` event, so a subscriber can compute the real sample rate.
    let (progress_sender, progress_receiver) = mpsc::channel(config.progress_capacity.max(1));
    let channel_dropped = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let forwarder = tokio::spawn(forward_events(
        Arc::clone(&job),
        events,
        progress_receiver,
        Arc::clone(&channel_dropped),
    ));
    let fact_job = Arc::clone(&job);
    let options = InstallOptions {
        facts: Some(ylmcl_orchestrator::FactSink::new(move |event| {
            fact_job.record(event)
        })),
        cancel: job.cancel.clone(),
        progress: Some(progress_sender),
        progress_dropped: Some(Arc::clone(&channel_dropped)),
        cooldown_wait_limit: None,
        retry_skip: Default::default(),
    };
    let isolated = input.plan.layout.game_dir != input.plan.layout.root_game_dir;
    let publishing_job = Arc::clone(&job);
    orchestrator.before_managed_publication(move |head| {
        publishing_job
            .checkpoint_publication(head)
            .map_err(|e| e.message)
    });
    let publication_job = Arc::clone(&job);
    orchestrator.before_commit(move || {
        let job = Arc::clone(&publication_job);
        async move {
            job.admit_publication()
                .await
                .map_err(|_| OrchestratorError::Cancelled)
        }
    });
    let result = orchestrator.install_prepared(input, options, early).await;
    if let Some(scratch) = processor_workspace {
        let _ = tokio::task::spawn_blocking(move || drop(scratch)).await;
    }
    // Drain the event channel before reporting the outcome, so a subscriber
    // that sees `Finished` has already seen every progress event.
    let _ = forwarder.await;
    match result {
        Ok(outcome) => {
            job.settle_failed_files(&[]);
            if let Some(instance) = settings.instance.as_ref() {
                if let Err(error) =
                    crate::instances::record_install(instance, &outcome, isolated).await
                {
                    ylmcl_storage::diagnostic!(
                        "instance {} installed, but its record could not be updated: {error}",
                        instance.id()
                    );
                } else if instance.document.sharing_ticket.is_some()
                    && instance.last_publication().is_none()
                {
                    service
                        .auto_after_publication(&job, instance.id().to_owned())
                        .await;
                }
            }
            JobOutcome::Succeeded(Box::new(outcome))
        }
        Err(OrchestratorError::Cancelled) => JobOutcome::Cancelled,
        Err(error) => {
            job.settle_failed_files(error.failed_files());
            JobOutcome::Failed(install_error(error))
        }
    }
}

fn download_ceiling(concurrency: ConcurrencyLimit) -> usize {
    match concurrency {
        ConcurrencyLimit::Fixed { level } => level,
        ConcurrencyLimit::Guarded => AdaptiveConfig::guarded().max,
        ConcurrencyLimit::Auto => AdaptiveConfig::default().max,
    }
}

fn download_adaptation(concurrency: ConcurrencyLimit) -> Option<AdaptiveConfig> {
    match concurrency {
        ConcurrencyLimit::Fixed { .. } => None,
        ConcurrencyLimit::Guarded => Some(AdaptiveConfig::guarded()),
        ConcurrencyLimit::Auto => Some(AdaptiveConfig::default()),
    }
}

/// The current launcher-wide file transfer policy.
pub(crate) fn file_download_config(
    config: &AppConfig,
) -> Result<ylmcl_download::DownloadConfig, CommandError> {
    let settings = config
        .data_dir
        .as_deref()
        .map(crate::instances::launcher_settings)
        .transpose()?;
    Ok(download_policy(config, settings.as_ref()))
}

pub(crate) fn download_policy(
    config: &AppConfig,
    settings: Option<&ylmcl_contract::LauncherSettings>,
) -> ylmcl_download::DownloadConfig {
    let concurrency = settings
        .as_ref()
        .map_or(config.default_concurrency, |settings| {
            settings.download.concurrency
        });
    let mut policy = ylmcl_download::DownloadConfig {
        concurrency: download_ceiling(concurrency),
        origin_concurrency: download_ceiling(concurrency),
        adaptive: download_adaptation(concurrency),
        source_mode: settings.as_ref().map_or_else(
            || download_source(config.default_source_mode),
            |settings| download_source(settings.sources.file_downloads.source_mode()),
        ),
        speed_limit: settings
            .as_ref()
            .and_then(|settings| speed_limit_bytes(settings.download.speed_limit)),
        verbose: config.verbose,
        ..Default::default()
    };
    if let Some(agent) = &config.user_agent {
        policy.user_agent.clone_from(agent);
    }
    policy
}

impl crate::AppService {
    /// Bounded reads for signed product metadata. Trust decisions live in the native host.
    pub async fn distribution_document(&self, url: &str) -> Result<Vec<u8>, String> {
        self.file_downloader(None)
            .map_err(|e| e.message)?
            .fetch_bytes(url, 128 * 1024, &ylmcl_download::CancelToken::default())
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn distribution_file(
        &self,
        url: &str,
        digest: &str,
        size: u64,
        path: &Path,
    ) -> Result<(), String> {
        let spec = ylmcl_download::DownloadSpec::with_checksum(
            [url],
            ylmcl_storage::FileHash::new("sha256", digest).map_err(|e| e.to_string())?,
            Some(size),
        );
        self.file_downloader(None)
            .map_err(|e| e.message)?
            .download(
                &spec,
                path,
                ylmcl_download::DownloadOptions {
                    max_bytes: Some(size),
                    require_file_response: true,
                    ..Default::default()
                },
            )
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(crate) fn file_downloader(
        &self,
        job: Option<&Job>,
    ) -> Result<DownloadManager, CommandError> {
        let manager = self
            .download_runtime
            .manager(file_download_config(&self.config)?)
            .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))?;
        if let Some(job) = job {
            job.track_download(&manager);
        }
        Ok(manager)
    }

    pub(crate) fn configured_file_cache(
        &self,
        job: Option<&Job>,
    ) -> Result<Option<PathBuf>, CommandError> {
        if let Some(cache) = job.and_then(Job::pinned_cache) {
            if let Some(path) = &cache {
                crate::storage_center::check_path(
                    self.config.data_dir.as_deref(),
                    crate::storage_center::Area::Cache,
                    path,
                )?;
            }
            return Ok(cache);
        }
        let resolved = self
            .config
            .data_dir
            .as_deref()
            .map(crate::instances::launcher_settings)
            .transpose()?
            .and_then(|settings| settings.download.cache_dir)
            .or_else(|| self.config.cache.clone())
            .map(std::path::absolute)
            .transpose()
            .map_err(|error| {
                CommandError::invalid_argument(format!("invalid cache directory: {error}"))
            })?;
        if let Some(path) = &resolved {
            crate::storage_center::check_path(
                self.config.data_dir.as_deref(),
                crate::storage_center::Area::Cache,
                path,
            )?;
        }
        Ok(resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use tokio::sync::{broadcast, mpsc};
    use ylmcl_contract::JobProgress;
    use ylmcl_orchestrator::InstallEvent;

    fn staged(id: usize) -> InstallEvent {
        InstallEvent::FileStaged {
            id,
            target: PathBuf::from(format!("libraries/{id}.jar")),
        }
    }

    #[tokio::test]
    async fn a_late_forwarder_cannot_publish_after_the_job_terminal() {
        let job = Arc::new(Job::new(
            "panic-tail".into(),
            PathBuf::from("assets"),
            "Test instance".into(),
        ));
        let (sender, receiver) = mpsc::channel(4);
        let (events, mut observer) = broadcast::channel(16);
        sender.send(staged(1)).await.unwrap();
        drop(sender);
        job.finish(JobOutcome::Cancelled);
        assert!(
            !job.request_cancel(),
            "terminal jobs cannot acknowledge another cancel"
        );
        events
            .send(JobEvent::Finished {
                job_id: job.id.clone(),
                outcome: JobOutcome::Cancelled,
            })
            .unwrap();
        forward_events(
            job,
            events,
            receiver,
            Arc::new(std::sync::atomic::AtomicU64::new(0)),
        )
        .await;
        assert!(matches!(
            observer.recv().await.unwrap(),
            JobEvent::Finished { .. }
        ));
        assert!(
            observer.try_recv().is_err(),
            "the terminal event must remain last"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_file_storm_is_coalesced_into_a_bounded_batch_and_reported() {
        let (sender, receiver) = mpsc::channel(65_536);
        let (events, mut subscriber) = broadcast::channel(4096);
        let job = Arc::new(Job::new(
            "job-storm".to_string(),
            PathBuf::from("assets"),
            "Test instance".into(),
        ));
        let dropped = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let forwarder = tokio::spawn(forward_events(
            Arc::clone(&job),
            events.clone(),
            receiver,
            Arc::clone(&dropped),
        ));

        let total = 5000usize;
        job.record(&InstallEvent::Planned {
            files: total,
            bytes: 0,
            asset_objects: 0,
        });
        sender
            .send(InstallEvent::Planned {
                files: total,
                bytes: 0,
                asset_objects: 0,
            })
            .await
            .unwrap();
        for id in 0..total {
            job.record(&staged(id));
            sender.send(staged(id)).await.unwrap();
        }
        sender
            .send(InstallEvent::Failed {
                message: "storm".to_string(),
                failures: total,
                circuit_breaker: None,
            })
            .await
            .unwrap();
        drop(sender);
        forwarder.await.expect("the forwarder does not panic");
        drop(events);

        let mut delivered = 0usize;
        let mut dropped = 0u64;
        let mut terminal = 0usize;
        while let Ok(event) = subscriber.recv().await {
            match event {
                JobEvent::Progress {
                    event: InstallEvent::FileStaged { .. },
                    ..
                } => delivered += 1,
                JobEvent::Progress {
                    event: InstallEvent::Failed { .. },
                    ..
                } => terminal += 1,
                JobEvent::ProgressDropped { dropped: count, .. } => dropped += count,
                JobEvent::Progress { .. } => {}
                JobEvent::Finished { .. } => panic!("forward_events never finishes a job"),
            }
        }

        assert_eq!(terminal, 1, "the terminal event is never coalesced away");
        assert!(
            delivered < total,
            "the stream is coalesced, delivered {delivered} of {total}"
        );
        assert!(dropped > 0, "the batch bound was exceeded with no report");
        assert_eq!(
            delivered + dropped as usize,
            total,
            "every file event is either delivered or counted"
        );
        // Coarse progress never depends on the stream: it counted every event.
        assert_eq!(
            job.progress(),
            Some(JobProgress {
                completed: total as u64,
                total: Some(total as u64),
            })
        );
    }

    /// The queue between the orchestrator and the coalescer has a fixed
    /// capacity: when the consumer stops, the producer never blocks and never
    /// grows memory past that capacity. It reports what it dropped instead.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_stalled_consumer_leaves_a_bounded_queue_and_a_drop_count() {
        let capacity = 8usize;
        let (sender, mut receiver) = mpsc::channel(capacity);
        let dropped = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let total = 500usize;
        let mut accepted = 0usize;
        for id in 0..total {
            if ylmcl_orchestrator::offer_progress(&sender, Some(&dropped), staged(id)) {
                accepted += 1;
            }
        }
        assert_eq!(
            receiver.len(),
            capacity,
            "the stalled consumer holds exactly the queue capacity"
        );
        assert_eq!(
            accepted, capacity,
            "the producer keeps running and returns instead of blocking"
        );
        assert_eq!(
            dropped.load(std::sync::atomic::Ordering::Relaxed) as usize,
            total - capacity,
            "every event the queue could not take is counted"
        );
        drop(sender);
        assert!(receiver.recv().await.is_some());
    }

    fn request() -> StartInstallRequest {
        StartInstallRequest::new("1.20.1", "C:/game")
    }

    fn persist_settings(dir: &Path, settings: &ylmcl_contract::LauncherSettings) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join("launcher.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "schema_version": 1,
                "settings": settings
            }))
            .unwrap(),
        )
        .unwrap();
    }

    fn settings_with(
        file: SourcePreference,
        version: SourcePreference,
        concurrency: ConcurrencyLimit,
    ) -> ylmcl_contract::LauncherSettings {
        ylmcl_contract::LauncherSettings {
            sources: ylmcl_contract::SourceSettings {
                file_downloads: file,
                version_list: version,
            },
            download: ylmcl_contract::DownloadSettings {
                concurrency,
                ..Default::default()
            },
        }
    }

    #[test]
    fn first_use_has_the_same_settings_as_the_launcher_read() {
        let data = tempfile::tempdir().unwrap();
        let path = data.path().join("new-data");
        let config = AppConfig {
            data_dir: Some(path.clone()),
            ..AppConfig::default()
        };
        let resolved = Settings::resolve(&config, &request(), None).unwrap();
        let state = crate::instances::launcher_state(&path).unwrap();
        assert_eq!(resolved.concurrency, state.settings.download.concurrency);
        assert_eq!(
            resolved.source_mode,
            state.settings.sources.file_downloads.source_mode()
        );
        assert!(!path.exists());
    }

    #[test]
    fn explicitly_saved_default_settings_override_custom_config() {
        let data = tempfile::tempdir().unwrap();
        crate::instances::set_launcher_settings(
            data.path(),
            ylmcl_contract::SetLauncherSettingsRequest {
                settings: Default::default(),
            },
            None,
        )
        .unwrap();
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            default_concurrency: ConcurrencyLimit::Fixed { level: 4 },
            default_source_mode: SourceMode::Official,
            ..AppConfig::default()
        };
        let settings = Settings::resolve(&config, &request(), None).unwrap();
        assert_eq!(settings.concurrency, ConcurrencyLimit::Guarded);
        assert_eq!(settings.source_mode, SourceMode::Auto);
    }

    #[test]
    fn a_job_snapshots_the_persisted_sources_and_fixed_concurrency() {
        let data = tempfile::tempdir().unwrap();
        persist_settings(
            data.path(),
            &settings_with(
                SourcePreference::MirrorFirst,
                SourcePreference::OfficialOnly,
                ConcurrencyLimit::Fixed { level: 64 },
            ),
        );
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };

        let settings = Settings::resolve(&config, &request(), None).unwrap();
        assert_eq!(settings.concurrency, ConcurrencyLimit::Fixed { level: 64 });
        assert_eq!(settings.source_mode, SourceMode::Bmclapi);
        assert_eq!(settings.version_source, SourcePreference::OfficialOnly);
    }

    #[test]
    fn the_task_speed_limit_is_snapshotted_from_the_persisted_settings() {
        let data = tempfile::tempdir().unwrap();
        let mut settings = settings_with(
            SourcePreference::OfficialFirst,
            SourcePreference::OfficialFirst,
            ConcurrencyLimit::Guarded,
        );
        settings.download.speed_limit = SpeedLimit::BytesPerSecond {
            bytes_per_second: 4 * 1024 * 1024,
        };
        persist_settings(data.path(), &settings);
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };

        let resolved = Settings::resolve(&config, &request(), None).unwrap();
        assert_eq!(
            resolved.speed_limit,
            SpeedLimit::BytesPerSecond {
                bytes_per_second: 4 * 1024 * 1024
            }
        );
        assert_eq!(
            speed_limit_bytes(resolved.speed_limit),
            Some(4 * 1024 * 1024),
            "the download engine receives the same task-wide rate"
        );
    }

    #[test]
    fn an_unlimited_setting_leaves_the_download_engine_unbounded() {
        assert_eq!(speed_limit_bytes(SpeedLimit::Unlimited), None);
    }

    #[test]
    fn a_request_override_beats_the_persisted_values() {
        let data = tempfile::tempdir().unwrap();
        persist_settings(
            data.path(),
            &settings_with(
                SourcePreference::MirrorFirst,
                SourcePreference::OfficialOnly,
                ConcurrencyLimit::Fixed { level: 64 },
            ),
        );
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };
        let mut request = request();
        request.concurrency = Some(ConcurrencyLimit::Fixed { level: 8 });
        request.source_mode = Some(SourceMode::Official);

        let settings = Settings::resolve(&config, &request, None).unwrap();
        assert_eq!(settings.concurrency, ConcurrencyLimit::Fixed { level: 8 });
        assert_eq!(settings.source_mode, SourceMode::Official);
        assert_eq!(
            settings.version_source,
            SourcePreference::OfficialOnly,
            "the version-list policy has no per-request override"
        );
    }

    #[test]
    fn the_file_policy_never_reorders_version_listing() {
        let data = tempfile::tempdir().unwrap();
        persist_settings(
            data.path(),
            &settings_with(
                SourcePreference::OfficialOnly,
                SourcePreference::OfficialFirst,
                ConcurrencyLimit::Guarded,
            ),
        );
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };

        let settings = Settings::resolve(&config, &request(), None).unwrap();
        assert_eq!(settings.source_mode, SourceMode::Official);
        assert_eq!(settings.version_source, SourcePreference::OfficialFirst);
    }

    #[test]
    fn without_a_data_dir_the_legacy_config_defaults_still_apply() {
        let config = AppConfig {
            default_concurrency: ConcurrencyLimit::Fixed { level: 4 },
            default_source_mode: SourceMode::Bmclapi,
            ..AppConfig::default()
        };

        let settings = Settings::resolve(&config, &request(), None).unwrap();
        assert_eq!(settings.concurrency, ConcurrencyLimit::Fixed { level: 4 });
        assert_eq!(settings.source_mode, SourceMode::Bmclapi);
        assert_eq!(settings.version_source, SourcePreference::OfficialFirst);
    }

    #[test]
    fn a_later_settings_edit_does_not_change_a_running_jobs_snapshot() {
        let data = tempfile::tempdir().unwrap();
        let original = settings_with(
            SourcePreference::OfficialOnly,
            SourcePreference::OfficialOnly,
            ConcurrencyLimit::Fixed { level: 32 },
        );
        persist_settings(data.path(), &original);
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };
        let snapshot = Settings::resolve(&config, &request(), None).unwrap();

        persist_settings(
            data.path(),
            &settings_with(
                SourcePreference::MirrorFirst,
                SourcePreference::MirrorFirst,
                ConcurrencyLimit::Fixed { level: 128 },
            ),
        );
        assert_eq!(snapshot.concurrency, ConcurrencyLimit::Fixed { level: 32 });
        assert_eq!(snapshot.source_mode, SourceMode::Official);
        assert_eq!(snapshot.version_source, SourcePreference::OfficialOnly);
    }

    #[test]
    fn a_persisted_out_of_range_concurrency_is_rejected_at_job_start() {
        let data = tempfile::tempdir().unwrap();
        persist_settings(
            data.path(),
            &settings_with(
                SourcePreference::OfficialFirst,
                SourcePreference::OfficialFirst,
                ConcurrencyLimit::Fixed { level: 300 },
            ),
        );
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };
        let Err(error) = Settings::resolve(&config, &request(), None) else {
            panic!("an out-of-range persisted concurrency must be rejected");
        };
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("between 1 and 256"), "{error}");
    }

    fn ad_hoc_request(game_dir: impl Into<PathBuf>) -> StartInstallRequest {
        StartInstallRequest::new("1.20.1", game_dir)
    }

    #[test]
    fn an_ad_hoc_install_falls_back_to_the_persisted_target_directory() {
        let data = tempfile::tempdir().unwrap();
        let target = data.path().join("downloads/new-game");
        let mut settings = settings_with(
            SourcePreference::OfficialFirst,
            SourcePreference::OfficialFirst,
            ConcurrencyLimit::Guarded,
        );
        settings.download.target_dir = Some(target.clone());
        persist_settings(data.path(), &settings);
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };

        let resolved = Settings::resolve(&config, &ad_hoc_request(PathBuf::new()), None).unwrap();
        assert_eq!(resolved.root, std::path::absolute(&target).unwrap());
        assert!(target.is_dir(), "the new target directory is prepared");
    }

    #[test]
    fn an_explicit_game_dir_beats_the_persisted_target_directory() {
        let data = tempfile::tempdir().unwrap();
        let persisted_target = data.path().join("downloads/persisted-game");
        let mut settings = settings_with(
            SourcePreference::OfficialFirst,
            SourcePreference::OfficialFirst,
            ConcurrencyLimit::Guarded,
        );
        settings.download.target_dir = Some(persisted_target.clone());
        persist_settings(data.path(), &settings);
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };

        let resolved =
            Settings::resolve(&config, &ad_hoc_request(PathBuf::from("C:/game")), None).unwrap();
        assert_eq!(resolved.root, std::path::absolute("C:/game").unwrap());
        assert!(
            !persisted_target.exists(),
            "an unused persisted target must not be created"
        );
    }

    #[test]
    fn a_persisted_cache_directory_is_prepared_and_snapshotted() {
        let data = tempfile::tempdir().unwrap();
        let cache = data.path().join("cache/new-location");
        let mut settings = settings_with(
            SourcePreference::OfficialFirst,
            SourcePreference::OfficialFirst,
            ConcurrencyLimit::Guarded,
        );
        settings.download.cache_dir = Some(cache.clone());
        persist_settings(data.path(), &settings);
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };

        let snapshot =
            Settings::resolve(&config, &ad_hoc_request(PathBuf::from("C:/game")), None).unwrap();
        assert_eq!(snapshot.cache, Some(std::path::absolute(&cache).unwrap()));
        assert!(cache.is_dir());

        let other = data.path().join("cache/other-location");
        settings.download.cache_dir = Some(other.clone());
        persist_settings(data.path(), &settings);
        assert_eq!(
            snapshot.cache,
            Some(std::path::absolute(&cache).unwrap()),
            "a later edit must not rewrite the running job's cache path"
        );
        assert!(!other.exists());
    }

    #[test]
    fn a_request_cache_beats_the_persisted_cache_directory() {
        let data = tempfile::tempdir().unwrap();
        let persisted_cache = data.path().join("cache/persisted");
        let request_cache = data.path().join("cache/request");
        let mut settings = settings_with(
            SourcePreference::OfficialFirst,
            SourcePreference::OfficialFirst,
            ConcurrencyLimit::Guarded,
        );
        settings.download.cache_dir = Some(persisted_cache.clone());
        persist_settings(data.path(), &settings);
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };
        let mut request = ad_hoc_request(PathBuf::from("C:/game"));
        request.cache = Some(request_cache.clone());

        let resolved = Settings::resolve(&config, &request, None).unwrap();
        assert_eq!(resolved.cache, Some(request_cache));
        assert!(
            !persisted_cache.exists(),
            "an unused persisted cache must not be created"
        );
    }

    #[test]
    fn a_persisted_directory_that_is_a_file_is_refused_before_the_job() {
        let data = tempfile::tempdir().unwrap();
        let not_a_directory = data.path().join("cache-file");
        std::fs::write(&not_a_directory, b"not a directory").unwrap();
        let mut settings = settings_with(
            SourcePreference::OfficialFirst,
            SourcePreference::OfficialFirst,
            ConcurrencyLimit::Guarded,
        );
        settings.download.cache_dir = Some(not_a_directory);
        persist_settings(data.path(), &settings);
        let config = AppConfig {
            data_dir: Some(data.path().to_path_buf()),
            ..AppConfig::default()
        };

        let Err(error) =
            Settings::resolve(&config, &ad_hoc_request(PathBuf::from("C:/game")), None)
        else {
            panic!("a file at the cache path must be rejected");
        };
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("not a directory"), "{error}");
    }
    #[test]
    fn directory_probe_preserves_preexisting_user_file() {
        let dir = tempfile::tempdir().unwrap();
        let probe = dir
            .path()
            .join(format!(".ylmcl-write-probe-{}", std::process::id()));
        std::fs::write(&probe, b"user content").unwrap();
        prepare_setting_directory(dir.path(), "cache_dir").unwrap();
        assert_eq!(std::fs::read(&probe).unwrap(), b"user content");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn directory_probe_cleans_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        prepare_setting_directory(dir.path(), "target_dir").unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn directory_probe_collision_does_not_delete_or_truncate() {
        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join(".ylmcl-write-probe-collision");
        std::fs::write(&probe, b"user content").unwrap();
        assert_eq!(
            probe_directory_exclusive(&probe).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(std::fs::read(&probe).unwrap(), b"user content");
    }
}
