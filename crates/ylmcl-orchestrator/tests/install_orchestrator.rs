use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use serde_json::Value;
use ylmcl_core::{
    resolve_install_plan, resolve_instance_document, AssetIndexPlan, AssetLayout, AssetObject,
    AssetPlan, ChecksumPolicy, ChecksumRef, DownloadSource, FileRole, InstallPlan, InstallRequest,
    InstallTarget, InstanceDocument, JavaRequirement, LaunchProfile, LoaderKind, LoaderSelection,
    NativePlan, PlanIdentity, PlanLayout, PlanPaths, PlannedFile, RuleEnvironment,
    SafeRelativePath, TargetRoot, VersionGraph,
};
use ylmcl_download::{
    part_path, CacheGcPolicy, CancelToken, DownloadConfig, DownloadManager, SourceHealthConfig,
    PART_SUFFIX,
};
use ylmcl_orchestrator::{
    AdaptiveConfig, InstallEvent, InstallInput, InstallOptions, InstallOrchestrator, InstallState,
    OrchestratorConfig, OrchestratorError, Sha1Hex, SidecarResolver, RETRY_COOLDOWN_WAIT_LIMIT,
};
use ylmcl_storage::install::{transaction_dirs, MANIFEST_FILE_NAME, TRANSACTION_PREFIX};
use ylmcl_storage::{sha1_hex, ExpectedSha1, InstallTransaction, Integrity};

// ---------------------------------------------------------------------------
// Mock HTTP server
// ---------------------------------------------------------------------------

struct MockServer {
    base: String,
    state: Arc<State>,
    task: JoinHandle<()>,
}

struct State {
    arrivals: Mutex<HashMap<String, Instant>>,
    first: std::sync::OnceLock<Instant>,
    hits: Mutex<HashMap<String, usize>>,
    last_range: Mutex<Option<String>>,
    bodies: Mutex<HashMap<String, Vec<u8>>>,
    gates: Mutex<HashMap<String, Arc<tokio::sync::Notify>>>,
}

impl MockServer {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(State {
            arrivals: Default::default(),
            first: Default::default(),
            hits: Mutex::new(HashMap::new()),
            last_range: Mutex::new(None),
            bodies: Mutex::new(HashMap::new()),
            gates: Mutex::new(HashMap::new()),
        });
        let task_state = Arc::clone(&state);
        let task = tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                let state = Arc::clone(&task_state);
                tokio::spawn(async move {
                    let _ = handle(socket, state).await;
                });
            }
        });
        Self {
            base: format!("http://{addr}"),
            state,
            task,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    fn gate(&self, path: &str) -> Arc<tokio::sync::Notify> {
        let gate = Arc::new(tokio::sync::Notify::new());
        self.state
            .gates
            .lock()
            .unwrap()
            .insert(path.into(), Arc::clone(&gate));
        gate
    }

    fn set_body(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.state
            .bodies
            .lock()
            .unwrap()
            .insert(path.to_string(), body.into());
    }

    fn hits(&self, path: &str) -> usize {
        self.state
            .hits
            .lock()
            .unwrap()
            .get(path)
            .copied()
            .unwrap_or(0)
    }

    fn last_range(&self) -> Option<String> {
        self.state.last_range.lock().unwrap().clone()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle(mut socket: TcpStream, state: Arc<State>) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        let read = socket.read(&mut chunk).await?;
        if read == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.windows(4).any(|window| window == b"\r\n\r\n") || buffer.len() > 16 * 1024 {
            break;
        }
    }

    let request = String::from_utf8_lossy(&buffer);
    let mut lines = request.lines();
    let request_line = lines.next().unwrap_or_default();
    let path = request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            headers.insert(key.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    let _ = state.first.set(Instant::now());
    state
        .arrivals
        .lock()
        .unwrap()
        .entry(path.clone())
        .or_insert_with(Instant::now);
    let count = {
        let mut hits = state.hits.lock().unwrap();
        let count = hits.entry(path.clone()).or_insert(0);
        *count += 1;
        *count
    };

    let mut status = 200_u16;
    let mut body = state
        .bodies
        .lock()
        .unwrap()
        .get(&path)
        .cloned()
        .unwrap_or_else(|| match path.as_str() {
            "/client" => b"client".to_vec(),
            "/lib" => b"lib".to_vec(),
            "/same" => b"same".to_vec(),
            "/one" => b"one".to_vec(),
            "/two" => b"two".to_vec(),
            _ => b"unknown".to_vec(),
        });
    let mut extra_headers = Vec::new();
    let mut prefix = None;
    let mut delay = None;

    match path.as_str() {
        _ if path.starts_with("/execution-slow/") => {
            delay = Some(Duration::from_millis(400));
        }
        _ if path.starts_with("/benchmark/") => {
            delay = Some(Duration::from_millis(150));
        }
        "/fail" => {
            status = 500;
            body = b"server error".to_vec();
        }
        "/flaky" => {
            if count == 1 {
                status = 500;
                body = b"server error".to_vec();
            } else {
                body = b"flaky".to_vec();
            }
        }
        "/stall" => {
            // Never answer; the client must give up through the circuit even
            // though its first-byte budget is ten seconds.
            tokio::time::sleep(Duration::from_secs(30)).await;
            return Ok(());
        }
        _ if path.starts_with("/gated-error/") => {
            let gate = state
                .gates
                .lock()
                .unwrap()
                .remove(&path)
                .expect("controlled error has a header gate");
            gate.notified().await;
            status = 500;
            body = b"server error".to_vec();
        }
        "/slow" => {
            delay = Some(Duration::from_secs(3));
        }
        _ if path.starts_with("/delay-lib-") => {
            delay = Some(Duration::from_millis(40));
        }
        "/fail-late" => {
            // Stall, then drop the connection before the status line. A caller
            // that cancels meanwhile sees a transport error, not a 500.
            tokio::time::sleep(Duration::from_millis(300)).await;
            return Ok(());
        }
        "/resume" => {
            *state.last_range.lock().unwrap() = headers.get("range").cloned();
            let range = headers.get("range").cloned();
            if let Some(value) = range {
                if let Some(start) = value
                    .strip_prefix("bytes=")
                    .and_then(|rest| rest.trim_end_matches('-').parse::<usize>().ok())
                {
                    if start >= body.len() {
                        status = 416;
                        extra_headers.push((
                            "Content-Range".to_string(),
                            format!("bytes */{}", body.len()),
                        ));
                        body = Vec::new();
                    } else {
                        status = 206;
                        extra_headers.push((
                            "Content-Range".to_string(),
                            format!("bytes {}-{}/{}", start, body.len() - 1, body.len()),
                        ));
                        body = body[start..].to_vec();
                    }
                }
            } else if count == 1 {
                prefix = Some(1024);
                delay = Some(Duration::from_secs(2));
            }
        }
        _ => {}
    }

    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n",
        reason(status),
        body.len(),
        extra_headers
            .iter()
            .map(|(key, value)| format!("{key}: {value}\r\n"))
            .collect::<String>(),
    );
    socket.write_all(head.as_bytes()).await?;
    let gate = state.gates.lock().unwrap().get(&path).cloned();
    if let Some(gate) = gate {
        gate.notified().await;
    }

    if let Some(cut) = prefix {
        let cut = cut.min(body.len());
        socket.write_all(&body[..cut]).await?;
        socket.flush().await?;
        if let Some(duration) = delay {
            tokio::time::sleep(duration).await;
        }
        socket.write_all(&body[cut..]).await?;
    } else {
        if let Some(duration) = delay {
            tokio::time::sleep(duration).await;
        }
        socket.write_all(&body).await?;
    }
    socket.flush().await?;
    Ok(())
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        404 => "Not Found",
        416 => "Range Not Satisfiable",
        500 => "Internal Server Error",
        _ => "Error",
    }
}

const RANGE_LEN: usize = 64 * 1024;

fn range_body() -> Vec<u8> {
    (0..RANGE_LEN).map(|index| (index % 251) as u8).collect()
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

struct FakeSidecars {
    sha: Option<Sha1Hex>,
    calls: Arc<AtomicUsize>,
}

impl FakeSidecars {
    fn failing() -> Arc<Self> {
        Arc::new(Self {
            sha: None,
            calls: Arc::new(AtomicUsize::new(0)),
        })
    }
}

impl SidecarResolver for FakeSidecars {
    fn resolve_sha1<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Sha1Hex, OrchestratorError>> + Send + 'a>> {
        let sha = self.sha.clone();
        let calls = Arc::clone(&self.calls);
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            match sha {
                Some(sha) => Ok(sha),
                None => Err(OrchestratorError::InvalidSidecar {
                    url: url.to_string(),
                    value: "bad".to_string(),
                }),
            }
        })
    }
}

fn planned(
    role: FileRole,
    root: TargetRoot,
    relative: &str,
    url: &str,
    bytes: &[u8],
) -> PlannedFile {
    planned_with_sources(role, root, relative, &[url], bytes)
}

fn planned_with_sources(
    role: FileRole,
    root: TargetRoot,
    relative: &str,
    urls: &[&str],
    bytes: &[u8],
) -> PlannedFile {
    PlannedFile {
        role,
        target: InstallTarget::new(root, relative).unwrap(),
        sources: urls
            .iter()
            .map(|url| DownloadSource {
                url: (*url).to_string(),
            })
            .collect(),
        checksum: ChecksumRef::Sha1 {
            hex: sha1_hex(bytes),
        },
        size: Some(bytes.len() as u64),
    }
}

fn instance() -> InstanceDocument {
    InstanceDocument {
        relative: SafeRelativePath::parse("versions/test/test.json").unwrap(),
        json: serde_json::json!({"id": "test", "mainClass": "net.minecraft.client.main.Main"}),
    }
}

fn layout(root: &Path, home: &Path) -> PlanLayout {
    PlanLayout {
        game_dir: root.to_path_buf(),
        root_game_dir: root.to_path_buf(),
        instance_dir: root.join("versions/test"),
        libraries_dir: root.join("libraries"),
        assets_dir: root.join("assets"),
        cache_dir: home.join("cache"),
        natives_dir: home.join("cache/natives/test"),
    }
}

fn base_plan(root: &Path, home: &Path, client: PlannedFile) -> InstallPlan {
    InstallPlan {
        identity: PlanIdentity {
            id: "test".to_string(),
            folder: "test".to_string(),
            main_class: "net.minecraft.client.main.Main".to_string(),
            version_type: "release".to_string(),
            jar_id: "test".to_string(),
            assets_index: String::new(),
            loader: LoaderKind::Standard,
        },
        java: JavaRequirement { major: 17 },
        layout: layout(root, home),
        client,
        libraries: Vec::new(),
        natives: Vec::new(),
        asset_index: None,
        assets: AssetPlan {
            layout: AssetLayout::Objects,
            objects: Vec::new(),
        },
        logging: None,
        classpath: Vec::new(),
        jvm_args: Vec::new(),
        game_args: Vec::new(),
        warnings: Vec::new(),
    }
}

#[tokio::test]
async fn managed_revision_keeps_an_observed_library_unowned_and_warm_bytes_untouched() {
    let temp = TempDir::new().unwrap();
    let root = temp.path().join("game");
    let home = temp.path().join("home");
    let server = MockServer::start().await;
    server.set_body("/client", b"client".to_vec());
    server.set_body("/lib", b"player".to_vec());
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "local.jar",
        &server.url("/lib"),
        b"player",
    ));
    std::fs::create_dir_all(root.join("libraries")).unwrap();
    let file = root.join("libraries/local.jar");
    std::fs::write(&file, b"player").unwrap();
    let original_time = std::fs::metadata(&file).unwrap().modified().unwrap();
    let input = InstallInput {
        plan,
        instance: instance(),
    };
    let engine = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            managed_instance: Some("first".into()),
            ..Default::default()
        },
    );
    let first = engine
        .install(input.clone(), InstallOptions::default())
        .await
        .unwrap();
    let second = engine
        .install(input.clone(), InstallOptions::default())
        .await
        .unwrap();
    assert_ne!(first.transaction_id, second.transaction_id);
    assert_eq!(second.files_installed, 0);
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        original_time
    );
    let record = ylmcl_storage::revision::read_head(&root, "first")
        .unwrap()
        .unwrap();
    assert_eq!(
        record.previous.as_deref(),
        Some(first.transaction_id.as_str())
    );
    let manifest: ylmcl_storage::revision::Revision =
        serde_json::from_slice(
            &std::fs::read(root.join(
                ylmcl_storage::revision::manifest_path("first", &record.publication).unwrap(),
            ))
            .unwrap(),
        )
        .unwrap();
    assert!(!manifest.materials["libraries/local.jar"].owned);
    assert!(manifest.materials["client.jar"].owned);
    let peer = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            managed_instance: Some("second".into()),
            ..Default::default()
        },
    );
    let mut peer_input = input.clone();
    peer_input.instance.relative = SafeRelativePath::parse("versions/second/second.json").unwrap();
    peer.install(peer_input, InstallOptions::default())
        .await
        .unwrap();
    let mut change = input.clone();
    server.set_body("/new", b"next client".to_vec());
    change.plan.client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/new"),
        b"next client",
    );
    assert!(engine
        .install(change, InstallOptions::default())
        .await
        .is_err());
    assert_eq!(std::fs::read(root.join("client.jar")).unwrap(), b"client");
    std::fs::write(&file, b"edited").unwrap();
    assert!(engine
        .install(input, InstallOptions::default())
        .await
        .is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"edited");
    assert_eq!(
        ylmcl_storage::revision::read_head(&root, "first")
            .unwrap()
            .unwrap(),
        record
    );
}

#[tokio::test]
async fn managed_repair_refuses_an_edited_owned_file_even_when_target_matches_the_last_release() {
    let temp = TempDir::new().unwrap();
    let root = temp.path().join("game");
    let server = MockServer::start().await;
    server.set_body("/current", b"installed A".to_vec());
    server.set_body("/upgrade", b"candidate C".to_vec());
    let plan = base_plan(
        &root,
        &temp.path().join("home"),
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/current"),
            b"installed A",
        ),
    );
    let input = InstallInput {
        plan,
        instance: instance(),
    };
    let engine = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            managed_instance: Some("owned".into()),
            ..Default::default()
        },
    );
    engine
        .install(input.clone(), InstallOptions::default())
        .await
        .unwrap();
    let read_head = || {
        ylmcl_storage::revision::read_head(&root, "owned")
            .unwrap()
            .unwrap()
    };
    let baseline = read_head();
    let client = root.join("client.jar");
    std::fs::write(&client, b"player replacement B").unwrap();
    let repair = engine
        .install(input.clone(), InstallOptions::default())
        .await;
    assert!(
        matches!(
            &repair,
            Err(OrchestratorError::LayoutNotTransactable { path, .. }) if path.canonicalize().ok() == client.canonicalize().ok()
        ),
        "a same-version repair must not revert a local edit: {repair:?}"
    );
    let mut next = input.clone();
    next.plan.client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/upgrade"),
        b"candidate C",
    );
    assert!(matches!(
        engine.install(next.clone(), InstallOptions::default()).await,
        Err(OrchestratorError::LayoutNotTransactable { path, .. }) if path.canonicalize().ok() == client.canonicalize().ok()
    ));
    assert_eq!(std::fs::read(&client).unwrap(), b"player replacement B");
    assert_eq!(read_head(), baseline);
    assert_eq!(
        server.hits("/upgrade"),
        0,
        "do not fetch an already blocked replacement"
    );
    std::fs::remove_file(&client).unwrap();
    engine
        .install(input, InstallOptions::default())
        .await
        .unwrap();
    assert_eq!(std::fs::read(&client).unwrap(), b"installed A");
    engine
        .install(next, InstallOptions::default())
        .await
        .unwrap();
    assert_eq!(std::fs::read(&client).unwrap(), b"candidate C");
}

fn manager() -> DownloadManager {
    DownloadManager::new(DownloadConfig {
        max_attempts: 1,
        base_backoff: Duration::from_millis(10),
        max_backoff: Duration::from_millis(50),
        ..DownloadConfig::default()
    })
    .unwrap()
}

/// Keep the request, graph and bytes fixed. Vary only the published root,
/// cache availability, or whether the transaction may cross publication.
#[tokio::test]
async fn controlled_instance_materialization_convergence_matrix() {
    let temp = TempDir::new().unwrap();
    let cache = temp.path().join("single-shared-cas");
    let home = temp.path().join("home");
    let server = MockServer::start().await;
    let client = vec![31; 192 * 1024];
    let lib = vec![63; 320 * 1024];
    let other = vec![95; 128 * 1024];
    for (route, body) in [
        ("/matrix-client", &client),
        ("/matrix-lib", &lib),
        ("/matrix-other", &other),
    ] {
        server.set_body(route, body.clone());
    }
    let root = |name: &str| temp.path().join(name);
    let request = |dir: &Path| {
        let mut plan = base_plan(
            dir,
            &home,
            planned(
                FileRole::ClientJar,
                TargetRoot::GameDir,
                "client.jar",
                &server.url("/matrix-client"),
                &client,
            ),
        );
        for name in ["first.jar", "second.jar"] {
            plan.libraries.push(planned(
                FileRole::Library,
                TargetRoot::LibrariesDir,
                name,
                &server.url("/matrix-lib"),
                &lib,
            ));
        }
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            "other.jar",
            &server.url("/matrix-other"),
            &other,
        ));
        InstallInput {
            plan,
            instance: instance(),
        }
    };
    let engine = || {
        InstallOrchestrator::new(
            manager(),
            FakeSidecars::failing(),
            OrchestratorConfig {
                download_cache: Some(cache.clone()),
                managed_instance: Some("matrix".into()),
                verify_existing: true,
                ..Default::default()
            },
        )
    };
    let paths = [
        "client.jar",
        "libraries/first.jar",
        "libraries/second.jar",
        "libraries/other.jar",
        "versions/test/test.json",
    ];
    let witness = |dir: &Path| {
        paths
            .iter()
            .map(|rel| sha1_hex(&std::fs::read(dir.join(rel)).unwrap()))
            .collect::<Vec<_>>()
    };
    let hits = || {
        [
            server.hits("/matrix-client"),
            server.hits("/matrix-lib"),
            server.hits("/matrix-other"),
        ]
    };
    let metrics = |o: &ylmcl_orchestrator::InstallOutcome| {
        serde_json::json!({
            "network_bytes": o.bytes_downloaded, "files_published": o.files_installed,
            "matching_live_targets": o.skipped_by_reason.already_valid,
        })
    };

    let cold = root("cold");
    let install = engine();
    let cold_report = install
        .install(request(&cold), Default::default())
        .await
        .unwrap();
    assert_eq!(
        hits(),
        [1, 1, 1],
        "two library targets reference the same acquired object"
    );
    assert_eq!(
        cold_report.bytes_downloaded,
        (client.len() + lib.len() + other.len()) as u64
    );
    let canonical = witness(&cold);
    let existing = install
        .install(request(&cold), Default::default())
        .await
        .unwrap();
    assert_eq!(existing.bytes_downloaded, 0);
    assert_eq!(existing.files_installed, 0);
    assert_eq!(witness(&cold), canonical);

    let warm = root("warm-new-target");
    let warm_report = install
        .install(request(&warm), Default::default())
        .await
        .unwrap();
    assert_eq!(warm_report.bytes_downloaded, 0);
    assert_eq!(hits(), [1, 1, 1]);
    assert_eq!(witness(&warm), canonical);

    let blob = |data: &[u8]| cache.join(format!("{}.blob", sha1_hex(data)));
    // Prove independent writability against both another copy with the same
    // bytes and the CAS, not just a different visible directory.
    std::fs::write(warm.join("libraries/first.jar"), b"user edit only in warm").unwrap();
    assert_eq!(
        std::fs::read(warm.join("libraries/second.jar")).unwrap(),
        lib
    );
    assert_eq!(
        std::fs::read(cold.join("libraries/first.jar")).unwrap(),
        lib
    );
    assert_eq!(std::fs::read(blob(&lib)).unwrap(), lib);

    std::fs::remove_file(blob(&other)).unwrap();
    let missing = root("one-cas-leaf-missing");
    let missing_report = install
        .install(request(&missing), Default::default())
        .await
        .unwrap();
    assert_eq!(hits(), [1, 1, 2]);
    assert_eq!(missing_report.bytes_downloaded, other.len() as u64);
    assert_eq!(witness(&missing), canonical);

    let interrupted = root("interrupted-before-publication");
    let mut denied = engine();
    denied.before_managed_publication(|_| Err("matrix: stop before publishing".into()));
    assert!(matches!(
        denied
            .install(request(&interrupted), Default::default())
            .await,
        Err(OrchestratorError::PublicationCheckpoint(_))
    ));
    assert!(paths.iter().all(|p| !interrupted.join(p).exists()));
    assert!(ylmcl_storage::revision::read_head(&interrupted, "matrix")
        .unwrap()
        .is_none());
    assert_no_transaction_leftovers(&interrupted);
    let retried = engine()
        .install(request(&interrupted), Default::default())
        .await
        .unwrap();
    assert_eq!(retried.bytes_downloaded, 0);
    assert_eq!(witness(&interrupted), canonical);
    assert_eq!(hits(), [1, 1, 2]);
    // Cached payloads are expendable, independent copies of installed payloads
    // are not. A cache cleaner must never invalidate these installations.
    let swept = ylmcl_download::gc_download_cache(
        &cache,
        &CacheGcPolicy {
            max_idle: Duration::ZERO,
            max_bytes: 0,
        },
        &HashSet::new(),
        SystemTime::now(),
    )
    .await
    .unwrap();
    assert_eq!(
        swept.bytes_freed,
        (client.len() + lib.len() + other.len()) as u64
    );
    let after_purge = engine()
        .install(request(&cold), Default::default())
        .await
        .unwrap();
    assert_eq!(after_purge.bytes_downloaded, 0);
    assert_eq!(witness(&cold), canonical);
    assert_eq!(hits(), [1, 1, 2]);
    println!(
        "{}",
        serde_json::json!({
            "cold": metrics(&cold_report), "warm_existing": metrics(&existing),
            "warm_new_root": metrics(&warm_report), "missing_one_leaf": metrics(&missing_report),
            "retry_after_unpublished_attempt": metrics(&retried),
            "mutable_copies_are_independent": true, "comparable_files": paths.len(),
            "http_requests_by_object": hits(),
            "unique_cas_payload_bytes_before_purge": swept.bytes_freed,
            "published_payload_bytes_per_root": client.len() + 2 * lib.len() + other.len(),
            "existing_target_after_full_cache_purge": metrics(&after_purge),
        })
    );
}

async fn wait_until(mut ready: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("controlled transfer did not reach its gate");
}

fn indexed_plan(root: &Path, home: &Path, server: &MockServer, index: &[u8]) -> InstallPlan {
    let mut plan = base_plan(
        root,
        home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "prepared.jar",
        &server.url("/lib"),
        b"lib",
    ));
    plan.asset_index = Some(AssetIndexPlan {
        id: "prefetch".into(),
        file: planned(
            FileRole::AssetIndex,
            TargetRoot::AssetsDir,
            "indexes/prefetch.json",
            &server.url("/index"),
            index,
        ),
    });
    plan
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn loader_window_fetches_independent_assets_before_commit_and_hands_off_the_same_results() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let object = b"sound while loader works";
    let hash = sha1_hex(object);
    let object_path = format!("/{}/{hash}", &hash[..2]);
    let index = serde_json::to_vec(
        &serde_json::json!({"objects":{"sample/sound":{"hash":hash,"size":object.len()}}}),
    )
    .unwrap();
    server.set_body("/index", index.clone());
    server.set_body("/client", b"client".to_vec());
    server.set_body("/lib", b"lib".to_vec());
    server.set_body(&object_path, object.to_vec());
    let plan = indexed_plan(&root, &home, &server, &index);
    let orch = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            asset_base_url: Some(server.base.clone()),
            ..Default::default()
        },
    );
    let early = orch
        .prepare_during_loader(&plan, &Default::default())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while server.hits(&object_path) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(
        !root.join("assets/indexes/prefetch.json").exists(),
        "no game file is published in the loader window"
    );
    let outcome = orch
        .install_prepared(
            InstallInput {
                plan,
                instance: instance(),
            },
            Default::default(),
            early,
        )
        .await
        .unwrap();
    assert_eq!(server.hits("/index"), 1);
    assert_eq!(server.hits(&object_path), 1);
    assert_eq!(
        outcome.bytes_downloaded,
        (index.len() + object.len() + b"client".len() + b"lib".len()) as u64
    );
    assert_eq!(
        std::fs::read(root.join(format!("assets/objects/{}/{hash}", &hash[..2]))).unwrap(),
        object
    );
}

/// Opt-in timing comparison with an isolated per-origin limit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn controlled_origin_budget_self_check() {
    // Isolate origin admission from global and preparation limits. The older
    // five-level sweep varies all three and cannot identify the origin effect.
    let mut samples = Vec::new();
    for round in 0..20 {
        for origin in if round % 2 == 0 { [16, 128] } else { [128, 16] } {
            let (_dir, root, home) = temp_root();
            let server = MockServer::start().await;
            let body = vec![255_u8; 32 * 1024];
            server.set_body("/delay-lib-client", body.clone());
            let mut plan = base_plan(
                &root,
                &home,
                planned(
                    FileRole::ClientJar,
                    TargetRoot::GameDir,
                    "client.jar",
                    &server.url("/delay-lib-client"),
                    &body,
                ),
            );
            for i in 0..64 {
                let body = vec![i as u8; 32 * 1024];
                let route = format!("/delay-lib-{i}");
                server.set_body(&route, body.clone());
                plan.libraries.push(planned(
                    FileRole::Library,
                    TargetRoot::LibrariesDir,
                    &format!("lib-{i}.jar"),
                    &server.url(&route),
                    &body,
                ));
            }
            let policy = DownloadConfig {
                concurrency: 256,
                origin_concurrency: origin,
                max_attempts: 1,
                ..Default::default()
            };
            let download = DownloadManager::new(policy.clone()).unwrap();
            let counter = download.network_counter();
            let config = OrchestratorConfig {
                download: policy,
                max_concurrency: 256,
                prefetch_concurrency: 0,
                ..Default::default()
            };
            let began = Instant::now();
            let outcome = InstallOrchestrator::new(download, FakeSidecars::failing(), config)
                .install(
                    InstallInput {
                        plan,
                        instance: instance(),
                    },
                    InstallOptions::default(),
                )
                .await
                .unwrap();
            assert_eq!(counter.load(Ordering::Relaxed), 65 * 32 * 1024);
            assert!(outcome.marker.is_file());
            assert_no_transaction_leftovers(&root);
            samples.push(serde_json::json!({"round":round,"origin":origin,"global":256,"preparation":256,"prefetch":0,"elapsed_ms":began.elapsed().as_secs_f64()*1000.0,"network_bytes":counter.load(Ordering::Relaxed),"verified":true}));
        }
    }
    let summary: Vec<_> = [16,128].into_iter().map(|origin| {
        let mut times: Vec<_> = samples.iter().filter(|s| s["origin"] == origin).map(|s| s["elapsed_ms"].as_f64().unwrap()).collect();
        times.sort_by(f64::total_cmp);
        serde_json::json!({"origin":origin,"global":256,"preparation":256,"runs":times.len(),"p50_ms":times[9],"p95_ms":times[18]})
    }).collect();
    let evidence = serde_json::json!({"fixture":"loopback; 40ms body delay; 65 unique 32KiB artifacts; global and preparation fixed at 256; only origin cap varies; no adaptation/prefetch; alternating order; empty artifact cache per run","summary":summary,"samples":samples});
    if let Some(path) = std::env::var_os("YLMCL_ORIGIN_EVIDENCE") {
        std::fs::write(path, serde_json::to_vec_pretty(&evidence).unwrap()).unwrap();
    }
    println!("{}", serde_json::to_string(&evidence["summary"]).unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn controlled_request_budget_comparison() {
    let mut samples = Vec::new();
    for round in 0..20 {
        let levels = if round % 2 == 0 {
            [8, 16, 32, 64, 128]
        } else {
            [128, 64, 32, 16, 8]
        };
        for level in levels {
            let (_dir, root, home) = temp_root();
            let server = MockServer::start().await;
            let body = vec![255_u8; 32 * 1024];
            server.set_body("/delay-lib-client", body.clone());
            let mut plan = base_plan(
                &root,
                &home,
                planned(
                    FileRole::ClientJar,
                    TargetRoot::GameDir,
                    "client.jar",
                    &server.url("/delay-lib-client"),
                    &body,
                ),
            );
            for i in 0..64 {
                let body = vec![i as u8; 32 * 1024];
                let route = format!("/delay-lib-{i}");
                server.set_body(&route, body.clone());
                plan.libraries.push(planned(
                    FileRole::Library,
                    TargetRoot::LibrariesDir,
                    &format!("lib-{i}.jar"),
                    &server.url(&route),
                    &body,
                ));
            }
            let download_config = DownloadConfig {
                concurrency: level,
                origin_concurrency: level,
                max_attempts: 1,
                ..Default::default()
            };
            let download = DownloadManager::new(download_config.clone()).unwrap();
            let counter = download.network_counter();
            let config = OrchestratorConfig {
                download: download_config,
                max_concurrency: level,
                prefetch_concurrency: 0,
                ..Default::default()
            };
            let began = Instant::now();
            let outcome = InstallOrchestrator::new(download, FakeSidecars::failing(), config)
                .install(
                    InstallInput {
                        plan,
                        instance: instance(),
                    },
                    InstallOptions::default(),
                )
                .await
                .unwrap();
            let elapsed_ms = began.elapsed().as_secs_f64() * 1000.0;
            let bytes = counter.load(Ordering::Relaxed);
            assert_eq!(bytes, 65 * 32 * 1024);
            assert!(outcome.marker.is_file());
            assert_no_transaction_leftovers(&root);
            samples.push(serde_json::json!({"round":round,"level":level,"elapsed_ms":elapsed_ms,"network_bytes":bytes,"verified":true}));
        }
    }
    let summary: Vec<_> = [8,16,32,64,128].into_iter().map(|level| {
        let mut times: Vec<_> = samples.iter().filter(|s| s["level"] == level).map(|s| s["elapsed_ms"].as_f64().unwrap()).collect();
        times.sort_by(f64::total_cmp);
        serde_json::json!({"level":level,"runs":times.len(),"p50_ms":times[9],"p95_ms":times[18]})
    }).collect();
    let evidence = serde_json::json!({"fixture":"loopback; 40ms body delay; 65 unique 32KiB artifacts; no prefetch or adaptation; cold isolated cache per run; alternating budget order","summary":summary,"samples":samples});
    if let Some(path) = std::env::var_os("YLMCL_BUDGET_EVIDENCE") {
        std::fs::write(path, serde_json::to_vec_pretty(&evidence).unwrap()).unwrap();
    }
    println!("{}", serde_json::to_string(&evidence["summary"]).unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn controlled_prefetch_cold_cache_comparison() {
    let mut samples = Vec::new();
    for round in 0..20 {
        for enabled in if round % 2 == 0 {
            [false, true]
        } else {
            [true, false]
        } {
            let (_dir, root, home) = temp_root();
            let server = MockServer::start().await;
            let body = vec![7_u8; 32 * 1024];
            let index = br#"{"objects":{}}"#;
            server.set_body("/benchmark/client", body.clone());
            server.set_body("/benchmark/index", index.to_vec());
            let mut plan = base_plan(
                &root,
                &home,
                planned(
                    FileRole::ClientJar,
                    TargetRoot::GameDir,
                    "client.jar",
                    &server.url("/benchmark/client"),
                    &body,
                ),
            );
            for i in 0..5 {
                let content = vec![i as u8; 32 * 1024];
                let route = format!("/benchmark/lib-{i}");
                server.set_body(&route, content.clone());
                plan.libraries.push(planned(
                    FileRole::Library,
                    TargetRoot::LibrariesDir,
                    &format!("lib-{i}.jar"),
                    &server.url(&route),
                    &content,
                ));
            }
            plan.asset_index = Some(AssetIndexPlan {
                id: "benchmark".into(),
                file: planned(
                    FileRole::AssetIndex,
                    TargetRoot::AssetsDir,
                    "indexes/benchmark.json",
                    &server.url("/benchmark/index"),
                    index,
                ),
            });
            let config = OrchestratorConfig {
                prefetch_concurrency: if enabled { 8 } else { 0 },
                ..Default::default()
            };
            let download = manager();
            let counter = download.network_counter();
            let began = Instant::now();
            let outcome = InstallOrchestrator::new(download, FakeSidecars::failing(), config)
                .install(
                    InstallInput {
                        plan,
                        instance: instance(),
                    },
                    InstallOptions::default(),
                )
                .await
                .unwrap();
            let elapsed_ms = began.elapsed().as_secs_f64() * 1000.0;
            let bytes = counter.load(Ordering::Relaxed);
            assert_eq!(bytes, (6 * body.len() + index.len()) as u64);
            assert_eq!(server.hits("/benchmark/client"), 1);
            assert_eq!(server.hits("/benchmark/index"), 1);
            for i in 0..5 {
                assert_eq!(server.hits(&format!("/benchmark/lib-{i}")), 1);
            }
            assert_eq!(std::fs::read(root.join("client.jar")).unwrap(), body);
            assert!(outcome.marker.is_file());
            assert_no_transaction_leftovers(&root);
            samples.push(serde_json::json!({"round":round,"prefetch":enabled,"elapsed_ms":elapsed_ms,"network_bytes":bytes,"requests":7,"verified":true}));
        }
    }
    let summary: Vec<_> = [false, true].into_iter().map(|enabled| {
        let mut times: Vec<_> = samples.iter().filter(|s| s["prefetch"] == enabled).map(|s| s["elapsed_ms"].as_f64().unwrap()).collect();
        times.sort_by(f64::total_cmp);
        serde_json::json!({"prefetch":enabled,"runs":times.len(),"p50_ms":times[9],"p95_ms":times[18]})
    }).collect();
    let evidence = serde_json::json!({"fixture":"loopback; 150ms body delay on index and six 32KiB artifacts; cold isolated cache every run; alternating order","summary":summary,"samples":samples});
    if let Some(path) = std::env::var_os("YLMCL_PREFETCH_EVIDENCE") {
        std::fs::write(path, serde_json::to_vec_pretty(&evidence).unwrap()).unwrap();
    }
    println!("{}", serde_json::to_string(&evidence["summary"]).unwrap());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "local staging benchmark; run alone in release mode"]
async fn audit_verified_stage_copy() {
    const ROUNDS: usize = 20;
    let (dir, root, _) = temp_root();
    let mut samples = Vec::new();
    let mut summary = Vec::new();
    for size in [32 * 1024, 16 * 1024 * 1024] {
        let body: Vec<_> = (0..size).map(|i| (i % 251) as u8).collect();
        let blob = dir.path().join("cached.blob");
        std::fs::write(&blob, &body).unwrap();
        assert_eq!(std::fs::read(&blob).unwrap(), body);
        let sha = sha1_hex(&body);
        let mut times = [Vec::new(), Vec::new()];
        for round in 0..ROUNDS {
            for arm in [round % 2, (round + 1) % 2] {
                let mut tx = InstallTransaction::begin(&root).await.unwrap();
                let integrity = Integrity::sha1(&sha, Some(size as u64)).unwrap();
                let start = Instant::now();
                let method = if arm == 0 {
                    let scratch = tx.scratch_dir();
                    tokio::fs::create_dir_all(&scratch).await.unwrap();
                    let incoming = scratch.join("copy.blob");
                    tokio::fs::copy(&blob, &incoming).await.unwrap();
                    tx.stage_part_verified("artifact.bin", incoming, integrity)
                        .await
                        .unwrap();
                    "os-copy-then-hash"
                } else {
                    let mut input = tokio::fs::File::open(&blob).await.unwrap();
                    tx.stage_file("artifact.bin", &mut input, integrity)
                        .await
                        .unwrap();
                    "stream-copy-and-hash"
                };
                let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
                times[arm].push(elapsed_ms);
                samples.push(serde_json::json!({
                    "bytes": size, "method": method, "round": round, "elapsed_ms": elapsed_ms
                }));
                if round == 0 {
                    tx.stage_json("receipt.json", &size).await.unwrap();
                    tx.commit_retained().await.unwrap().cleanup().await.unwrap();
                    assert_eq!(std::fs::read(root.join("artifact.bin")).unwrap(), body);
                    std::fs::remove_file(root.join("artifact.bin")).unwrap();
                    std::fs::remove_file(root.join("receipt.json")).unwrap();
                } else {
                    tx.abort().await.unwrap();
                }
            }
        }
        for (method, elapsed) in ["os-copy-then-hash", "stream-copy-and-hash"]
            .into_iter()
            .zip(&mut times)
        {
            elapsed.sort_by(f64::total_cmp);
            summary.push(serde_json::json!({
                "bytes": size, "method": method, "runs": elapsed.len(),
                "p50_ms": elapsed[9], "p95_ms": elapsed[18]
            }));
        }
    }
    let evidence = serde_json::json!({
        "fixture": "same-volume synthetic warm blob; alternating order; staging only",
        "os": std::env::consts::OS,
        "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "summary": summary,
        "samples": samples
    });
    if let Some(path) = std::env::var_os("YLMCL_STAGE_COPY_EVIDENCE") {
        std::fs::write(path, serde_json::to_vec_pretty(&evidence).unwrap()).unwrap();
    }
    println!("{}", serde_json::to_string(&evidence["summary"]).unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn known_files_fetch_while_the_index_waits_and_publish_once() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let index = br#"{"objects":{}}"#;
    server.set_body("/index", index.to_vec());
    let gate = server.gate("/index");
    let cache = root.join(".ylmcl-download-cache");
    let plan = indexed_plan(&root, &home, &server, index);
    let root_check = root.clone();
    let install = tokio::spawn(async move {
        orchestrator(FakeSidecars::failing())
            .install(
                InstallInput {
                    plan,
                    instance: instance(),
                },
                InstallOptions::default(),
            )
            .await
    });
    wait_until(|| {
        server.hits("/index") == 1
            && cache
                .join(format!("{}.blob", sha1_hex(b"client")))
                .is_file()
    })
    .await;
    assert!(
        !root_check.join("client.jar").exists(),
        "prefetch writes only the cache"
    );
    assert!(
        !root_check.join("versions/test/test.json").exists(),
        "the marker waits for the dependency"
    );
    gate.notify_one();
    let outcome = install.await.unwrap().unwrap();
    assert_eq!(server.hits("/client"), 1);
    assert_eq!(server.hits("/lib"), 1);
    assert_eq!(
        std::fs::read(root_check.join("client.jar")).unwrap(),
        b"client"
    );
    assert!(outcome.marker.is_file());
    assert_no_transaction_leftovers(&root_check);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_prepared_file_does_not_block_hydrated_assets() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let object = b"independent asset";
    let hash = sha1_hex(object);
    let object_route = format!("/{}/{}", &hash[..2], hash);
    let index = serde_json::to_vec(
        &serde_json::json!({"objects":{"independent":{"hash":hash,"size":object.len()}}}),
    )
    .unwrap();
    server.set_body("/index", index.clone());
    server.set_body(&object_route, object.to_vec());
    let gate = server.gate("/client");
    let plan = indexed_plan(&root, &home, &server, &index);
    let config = OrchestratorConfig {
        asset_base_url: Some(server.base.clone()),
        ..Default::default()
    };
    let download = manager();
    let check_download = download.clone();
    let install = tokio::spawn(async move {
        InstallOrchestrator::new(download, FakeSidecars::failing(), config)
            .install(
                InstallInput {
                    plan,
                    instance: instance(),
                },
                InstallOptions::default(),
            )
            .await
    });
    wait_until(|| server.hits("/client") == 1 && server.hits(&object_route) == 1).await;
    assert!(!root.join("versions/test/test.json").exists());
    gate.notify_one();
    install.await.unwrap().unwrap();
    assert_eq!(server.hits("/client"), 1);
    assert_eq!(check_download.available_permits(), 128);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_index_stops_and_joins_preparation_without_harming_source_health() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let index_gate = server.gate("/index");
    let client_gate = server.gate("/client");
    let index = b"invalid JSON";
    server.set_body("/index", index.to_vec());
    let plan = indexed_plan(&root, &home, &server, index);
    let download = manager();
    let observer = download.clone();
    let install = tokio::spawn(async move {
        InstallOrchestrator::new(
            download,
            FakeSidecars::failing(),
            OrchestratorConfig::default(),
        )
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
    });
    wait_until(|| server.hits("/client") == 1 && server.hits("/index") == 1).await;
    index_gate.notify_one();
    let result = tokio::time::timeout(Duration::from_secs(2), install)
        .await
        .expect("failed dependency must stop the waiting body")
        .unwrap();
    assert!(matches!(result, Err(OrchestratorError::AssetIndex { .. })));
    assert_eq!(observer.available_permits(), 128);
    assert_eq!(
        observer
            .health()
            .rank(&[server.url("/client")], Instant::now())[0]
            .failures,
        0
    );
    assert!(!root.join("client.jar").exists());
    assert!(!root.join("versions/test/test.json").exists());
    assert_no_transaction_leftovers(&root);
    client_gate.notify_one();
}

fn manager_with_health(health: SourceHealthConfig) -> DownloadManager {
    DownloadManager::with_health(
        DownloadConfig {
            max_attempts: 1,
            base_backoff: Duration::from_millis(10),
            max_backoff: Duration::from_millis(50),
            ..DownloadConfig::default()
        },
        health,
    )
    .unwrap()
}

fn orchestrator(sidecars: Arc<dyn SidecarResolver>) -> InstallOrchestrator {
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(50);
    config.lock_timeout = Duration::from_millis(800);
    InstallOrchestrator::new(manager(), sidecars, config)
}

fn temp_root() -> (TempDir, PathBuf, PathBuf) {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
    std::fs::create_dir_all(&base).unwrap();
    let dir = tempfile::tempdir_in(&base).unwrap();
    let root = dir.path().join("game");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    (dir, root, home)
}

fn assert_no_transaction_leftovers(root: &Path) {
    let state_dir = root.join(".ylmcl");
    let leftovers = transaction_dirs(&state_dir);
    assert!(
        leftovers.is_empty(),
        "leftover transaction directories: {leftovers:?}"
    );
}

fn assert_no_parent_transactions(parent: &Path) {
    for entry in std::fs::read_dir(parent).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().to_string();
        assert!(
            !name.starts_with(TRANSACTION_PREFIX),
            "transaction beside the target root: {name}"
        );
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
#[ignore = "local 1024-asset filesystem and network measurement"]
async fn cold_small_asset_inventory() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("game");
    let home = dir.path().join("home");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&home).unwrap();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    let mut objects = serde_json::Map::new();
    let mut routes = Vec::new();
    for index in 0u32..1024 {
        let mut body = vec![0u8; 4096];
        body[..4].copy_from_slice(&index.to_le_bytes());
        let digest = sha1_hex(&body);
        let route = format!("/{}/{}", &digest[..2], digest);
        objects.insert(
            format!("fixture/{index}"),
            serde_json::json!({"hash":digest, "size":body.len()}),
        );
        server.set_body(&route, body);
        routes.push(route);
    }
    let index = serde_json::to_vec(&serde_json::json!({"objects":objects})).unwrap();
    plan.identity.assets_index = "fixture".into();
    plan.asset_index = Some(AssetIndexPlan {
        id: "fixture".into(),
        file: planned(
            FileRole::AssetIndex,
            TargetRoot::AssetsDir,
            "indexes/fixture.json",
            &server.url("/index"),
            &index,
        ),
    });
    server.set_body("/index", index);
    let engine = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            asset_base_url: Some(server.url("")),
            ..Default::default()
        },
    );
    let start = Instant::now();
    let outcome = engine
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    assert!(outcome.marker.is_file());
    assert_eq!(outcome.asset_objects, 1024);
    assert_eq!(outcome.files_installed, 1026);
    for route in routes {
        assert_eq!(server.hits(&route), 1);
    }
    assert_no_transaction_leftovers(&root);
    eprintln!(
        "1024 distinct 4 KiB local assets plus client, cold verified install: {:?}",
        start.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn virtual_path_escape_is_rejected_before_any_download() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    plan.assets = AssetPlan {
        layout: AssetLayout::Virtual {
            assets_id: "5".to_string(),
        },
        objects: vec![AssetObject {
            sha1: [0xaa; 20],
            size: Some(3),
            virtual_path: "../outside.txt".to_string(),
        }],
    };
    let error = orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        OrchestratorError::UnsafeVirtualPath { .. } | OrchestratorError::PathEscape { .. }
    ));
    assert_eq!(server.hits("/obj"), 0);
    assert_eq!(server.hits("/client"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn sidecar_failure_happens_before_downloads() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    plan.libraries.push(PlannedFile {
        role: FileRole::Library,
        target: InstallTarget::new(TargetRoot::LibrariesDir, "libs/a.jar").unwrap(),
        sources: vec![DownloadSource {
            url: server.url("/lib"),
        }],
        checksum: ChecksumRef::MavenSidecarSha1 {
            sidecar_url: server.url("/sidecar/a.jar.sha1"),
        },
        size: None,
    });
    let error = orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, OrchestratorError::InvalidSidecar { .. }));
    assert_eq!(server.hits("/client"), 0);
    assert_eq!(server.hits("/lib"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_sidecar_never_falls_back_to_unverified_download() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    plan.libraries.push(PlannedFile {
        role: FileRole::Library,
        target: InstallTarget::new(TargetRoot::LibrariesDir, "libs/b.jar").unwrap(),
        sources: vec![DownloadSource {
            url: server.url("/lib"),
        }],
        checksum: ChecksumRef::MavenSidecarSha1 {
            sidecar_url: server.url("/sidecar/b.jar.sha1"),
        },
        size: None,
    });
    let error = orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, OrchestratorError::InvalidSidecar { .. }));
    assert_eq!(server.hits("/lib"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn same_url_is_downloaded_once_for_multiple_targets() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let body = b"same";
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    for relative in ["libs/a.jar", "libs/b.jar"] {
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            relative,
            &server.url("/same"),
            body,
        ));
    }
    orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(server.hits("/same"), 1);
    assert_eq!(
        std::fs::read(root.join("libraries/libs/a.jar")).unwrap(),
        body
    );
    assert_eq!(
        std::fs::read(root.join("libraries/libs/b.jar")).unwrap(),
        body
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_launchers_sharing_a_cache_download_a_blob_once() {
    let (dir, root_a, home) = temp_root();
    let root_b = dir.path().join("game-b");
    std::fs::create_dir_all(&root_b).unwrap();
    let server = MockServer::start().await;
    server.set_body("/shared-client", b"shared-client");
    let plan_a = base_plan(
        &root_a,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/shared-client"),
            b"shared-client",
        ),
    );
    let plan_b = base_plan(
        &root_b,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/shared-client"),
            b"shared-client",
        ),
    );
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(50);
    config.download_cache = Some(home.join("cache"));
    config.lock_timeout = Duration::from_secs(5);
    config.cache_lock_timeout = Duration::from_secs(10);
    let first = Arc::new(InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        config.clone(),
    ));
    let second = Arc::new(InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        config,
    ));
    let (left, right) = tokio::join!(
        first.install(
            InstallInput {
                plan: plan_a,
                instance: instance(),
            },
            InstallOptions::default(),
        ),
        second.install(
            InstallInput {
                plan: plan_b,
                instance: instance(),
            },
            InstallOptions::default(),
        )
    );
    left.unwrap();
    right.unwrap();
    assert_eq!(
        server.hits("/shared-client"),
        1,
        "the shared cache must serve the second launcher"
    );
    assert_eq!(
        std::fs::read(root_a.join("client.jar")).unwrap(),
        b"shared-client"
    );
    assert_eq!(
        std::fs::read(root_b.join("client.jar")).unwrap(),
        b"shared-client"
    );
    let locks = home.join("cache/.ylmcl/locks");
    assert!(
        !locks.exists()
            || std::fs::read_dir(&locks).unwrap().all(|entry| {
                let path = entry.unwrap().path();
                assert_ne!(
                    path.extension().and_then(|s| s.to_str()),
                    Some("lock"),
                    "diagnostic owner must be removed"
                );
                ylmcl_storage::FileLease::try_acquire(&path, false)
                    .unwrap()
                    .is_some()
            }),
        "cache locks must not leak after an install"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_corrupt_native_archive_leaves_the_previous_natives_in_place() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    server.set_body("/broken-native", b"not a zip");
    let natives_dir = home.join("cache/natives/test");
    std::fs::create_dir_all(&natives_dir).unwrap();
    std::fs::write(natives_dir.join("keep.dll"), b"keep").unwrap();
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    plan.natives.push(NativePlan {
        archive: planned(
            FileRole::NativeArchive,
            TargetRoot::LibrariesDir,
            "org/example/native.jar",
            &server.url("/broken-native"),
            b"not a zip",
        ),
        extract_to: natives_dir.clone(),
        excludes: Vec::new(),
    });
    let orchestrator = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig::default(),
    );
    let error = orchestrator
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(error, OrchestratorError::Natives { .. }),
        "expected a natives extraction error, got {error:?}"
    );
    assert_eq!(
        std::fs::read(natives_dir.join("keep.dll")).unwrap(),
        b"keep",
        "a failed extraction must not touch the previous natives directory"
    );
    let leftovers: Vec<String> = std::fs::read_dir(home.join("cache/natives"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name != "test")
        .collect();
    assert!(
        leftovers.is_empty(),
        "the natives scratch directory must be removed, saw {leftovers:?}"
    );
}

async fn run_native_case(
    engine: &InstallOrchestrator,
    input: &InstallInput,
) -> (ylmcl_orchestrator::InstallOutcome, Vec<InstallEvent>) {
    let (events, mut received) = tokio::sync::mpsc::channel(256);
    let outcome = engine
        .install(
            input.clone(),
            InstallOptions {
                progress: Some(events),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let mut recorded = Vec::new();
    while let Ok(event) = received.try_recv() {
        recorded.push(event);
    }
    (outcome, recorded)
}

fn extracted(events: &[InstallEvent]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, InstallEvent::NativesExtracted { .. }))
        .count()
}

#[tokio::test]
async fn changed_native_archive_cuts_off_publication_when_the_verified_winning_tree_is_equal() {
    let (_dir, root, _) = temp_root();
    let home = root.clone(); // desktop install layout: both targets share a transaction root
    let server = MockServer::start().await;
    server.set_body("/client", b"client");
    let upstream = stored_zip("shared.dll", b"old loser");
    let changed = stored_zip("shared.dll", b"new loser");
    let later = stored_zip("shared.dll", b"winner");
    server.set_body("/old-loser", upstream.clone());
    server.set_body("/new-loser", changed.clone());
    server.set_body("/winner", later.clone());
    let destination = home.join("cache/natives/test");
    let receipt = destination.join(".ylmcl-native-tree.json");
    let payload = destination.join("shared.dll");
    let native = |name, route, bytes: &[u8]| NativePlan {
        archive: planned(
            FileRole::NativeArchive,
            TargetRoot::LibrariesDir,
            name,
            &server.url(route),
            bytes,
        ),
        extract_to: destination.clone(),
        excludes: Vec::new(),
    };
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    plan.natives = vec![
        native("first.jar", "/old-loser", &upstream),
        native("last.jar", "/winner", &later),
    ];
    let engine = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            verify_existing: true,
            ..Default::default()
        },
    );
    let mut input = InstallInput {
        plan,
        instance: instance(),
    };
    let (_, cold) = run_native_case(&engine, &input).await;
    assert_eq!(extracted(&cold), 2);
    let prior = std::fs::read(&receipt).unwrap();
    let old_mtime = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_234_567_000);
    std::fs::File::options()
        .write(true)
        .open(&payload)
        .unwrap()
        .set_modified(old_mtime)
        .unwrap();
    input.plan.natives[0] = native("first.jar", "/new-loser", &changed);
    let (_, changed_events) = run_native_case(&engine, &input).await;
    assert_eq!(
        extracted(&changed_events),
        2,
        "the changed producer must execute"
    );
    assert_eq!(std::fs::read(&payload).unwrap(), b"winner");
    assert_eq!(
        std::fs::metadata(&payload).unwrap().modified().unwrap(),
        old_mtime,
        "the downstream directory swap must not replace the existing payload"
    );
    assert_ne!(
        std::fs::read(&receipt).unwrap(),
        prior,
        "the refreshed receipt names the new input"
    );
    let (_, after) = run_native_case(&engine, &input).await;
    assert_eq!(
        extracted(&after),
        0,
        "the new input has a committed receipt"
    );

    // An equal memoized result is not permission to leave a damaged target.
    std::fs::write(&payload, b"broken").unwrap();
    input.plan.natives[0] = native("first.jar", "/old-loser", &upstream);
    let (_, repair) = run_native_case(&engine, &input).await;
    assert_eq!(extracted(&repair), 2);
    assert_eq!(std::fs::read(&payload).unwrap(), b"winner");
}

#[tokio::test]
async fn native_tree_reuse_proves_outputs_and_preserves_ordered_input_semantics() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    server.set_body("/client", b"client");
    let left = stored_zip("shared.dll", b"AAA");
    let right = stored_zip("shared.dll", b"BBB");
    let arm = stored_zip("arm64.dll", b"ARM");
    server.set_body("/left", left.clone());
    server.set_body("/right", right.clone());
    server.set_body("/arm", arm.clone());
    let native_dir = home.join("cache/natives/test");
    let dll = native_dir.join("shared.dll");
    let receipt = native_dir.join(".ylmcl-native-tree.json");
    let cache = root.join(".ylmcl-download-cache");
    let native = |name, route, bytes| NativePlan {
        archive: planned(
            FileRole::NativeArchive,
            TargetRoot::LibrariesDir,
            name,
            &server.url(route),
            bytes,
        ),
        extract_to: native_dir.clone(),
        excludes: Vec::new(),
    };
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    plan.natives = vec![
        native("left.jar", "/left", &left),
        native("right.jar", "/right", &right),
    ];
    plan.natives[0].excludes = vec!["META-INF".into(), "ignored/".into()];
    let engine = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            verify_existing: true,
            ..Default::default()
        },
    );
    let mut input = InstallInput {
        plan,
        instance: instance(),
    };
    let (_, cold) = run_native_case(&engine, &input).await;
    assert_eq!(extracted(&cold), 2);
    assert_eq!(std::fs::read(&dll).unwrap(), b"BBB");
    let published = std::fs::read(&receipt).unwrap();
    let mtime = std::fs::metadata(&dll).unwrap().modified().unwrap();

    input.plan.natives[0].excludes.reverse();
    input.plan.natives[0].excludes.push("META-INF".into());
    input.plan.natives[0].archive.sources[0].url = server.url("/another-source");
    let (warm, events) = run_native_case(&engine, &input).await;
    assert_eq!(warm.bytes_downloaded, 0);
    assert_eq!(extracted(&events), 0);
    assert!(events
        .iter()
        .any(|e| matches!(e, InstallEvent::NativesReused { files: 1, bytes: 3 })));
    assert_eq!(std::fs::metadata(&dll).unwrap().modified().unwrap(), mtime);
    assert_eq!(std::fs::read(&receipt).unwrap(), published);

    // Neither a timestamp nor a same-length substitute proves the bytes.
    std::fs::write(&dll, b"CCC").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&dll)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    let (_, repaired) = run_native_case(&engine, &input).await;
    assert_eq!(extracted(&repaired), 2);
    assert_eq!(std::fs::read(&dll).unwrap(), b"BBB");

    for blob in [&left, &right] {
        std::fs::remove_file(cache.join(format!("{}.blob", sha1_hex(blob)))).unwrap();
    }
    std::fs::remove_file(&dll).unwrap();
    let (result, repaired) = run_native_case(&engine, &input).await;
    assert_eq!(extracted(&repaired), 2);
    assert_eq!(
        result.bytes_downloaded, 0,
        "use verified installed archives, not the missing CAS leaves"
    );
    assert_eq!(std::fs::read(&dll).unwrap(), b"BBB");
    assert_eq!(server.hits("/left"), 1);
    assert_eq!(server.hits("/right"), 1);

    std::fs::remove_file(root.join("libraries/right.jar")).unwrap();
    let (result, repaired) = run_native_case(&engine, &input).await;
    assert_eq!(result.bytes_downloaded, right.len() as u64);
    assert_eq!(
        extracted(&repaired),
        0,
        "repairing an archive does not invalidate the intact derived output"
    );
    assert_eq!(std::fs::read(&dll).unwrap(), b"BBB");

    std::fs::write(native_dir.join("unexpected.dll"), b"other").unwrap();
    let (_, repaired) = run_native_case(&engine, &input).await;
    assert_eq!(extracted(&repaired), 2);
    assert!(!native_dir.join("unexpected.dll").exists());
    std::fs::write(&receipt, b"not a receipt").unwrap();
    let (_, repaired) = run_native_case(&engine, &input).await;
    assert_eq!(extracted(&repaired), 2);
    assert_eq!(std::fs::read(&receipt).unwrap(), published);

    input.plan.natives.swap(0, 1);
    let (_, changed) = run_native_case(&engine, &input).await;
    assert_eq!(extracted(&changed), 2);
    assert_eq!(std::fs::read(&dll).unwrap(), b"AAA", "last archive wins");
    input.plan.natives[1].excludes.push("shared.dll".into());
    let (_, filtered) = run_native_case(&engine, &input).await;
    assert_eq!(extracted(&filtered), 2);
    assert_eq!(std::fs::read(&dll).unwrap(), b"BBB");

    input.plan.natives = vec![native("arm.jar", "/arm", &arm)];
    let (_, new_target) = run_native_case(&engine, &input).await;
    assert_eq!(extracted(&new_target), 1);
    assert_eq!(std::fs::read(native_dir.join("arm64.dll")).unwrap(), b"ARM");
    assert!(
        !dll.exists(),
        "a different resolved native set drops obsolete outputs"
    );

    input.plan.natives.clear();
    let (_, empty) = run_native_case(&engine, &input).await;
    assert_eq!(extracted(&empty), 0);
    assert!(
        !native_dir.join("arm64.dll").exists(),
        "a tracked tree can become empty"
    );
}

#[tokio::test]
async fn native_receipt_and_payload_roll_back_together_after_a_failed_commit() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    server.set_body("/client", b"client");
    let old = stored_zip("old.dll", b"old");
    let next = stored_zip("new.dll", b"next");
    server.set_body("/old", old.clone());
    server.set_body("/next", next.clone());
    let destination = home.join("cache/natives/test");
    let receipt = destination.join(".ylmcl-native-tree.json");
    let native = |route, bytes| NativePlan {
        archive: planned(
            FileRole::NativeArchive,
            TargetRoot::LibrariesDir,
            "engine.jar",
            &server.url(route),
            bytes,
        ),
        extract_to: destination.clone(),
        excludes: vec![],
    };
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    plan.natives = vec![native("/old", &old)];
    let installed = InstallInput {
        plan,
        instance: instance(),
    };
    let engine = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            verify_existing: true,
            ..Default::default()
        },
    );
    let (_, cold) = run_native_case(&engine, &installed).await;
    assert_eq!(extracted(&cold), 1);
    let old_receipt = std::fs::read(&receipt).unwrap();
    let mut upgrade = installed.clone();
    upgrade.plan.natives = vec![native("/next", &next)];
    let marker = root.join("versions/test/test.json");
    let old_marker = std::fs::read(&marker).unwrap();
    std::fs::remove_file(&marker).unwrap();
    std::fs::create_dir(&marker).unwrap();
    let failed = engine.install(upgrade.clone(), Default::default()).await;
    assert!(
        matches!(failed, Err(OrchestratorError::Storage(_))),
        "{failed:?}"
    );
    assert_eq!(std::fs::read(&receipt).unwrap(), old_receipt);
    assert_eq!(std::fs::read(destination.join("old.dll")).unwrap(), b"old");
    assert!(!destination.join("new.dll").exists());
    assert!(!home.join("cache/natives/.test.staged").exists());
    assert!(!home.join("cache/natives/.test.previous").exists());
    assert!(!root.join(".ylmcl/natives-pending.json").exists());

    std::fs::remove_dir(&marker).unwrap();
    std::fs::write(&marker, old_marker).unwrap();
    let (_, after_rollback) = run_native_case(&engine, &installed).await;
    assert!(after_rollback
        .iter()
        .any(|event| matches!(event, InstallEvent::NativesReused { .. })));
    let (_, retry) = run_native_case(&engine, &upgrade).await;
    assert_eq!(extracted(&retry), 1);
    assert_eq!(std::fs::read(destination.join("new.dll")).unwrap(), b"next");
    assert!(!destination.join("old.dll").exists());
    assert_ne!(std::fs::read(&receipt).unwrap(), old_receipt);
}

#[tokio::test(flavor = "multi_thread")]
async fn same_target_with_different_sha1_is_a_conflict_before_download() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "libs/x.jar",
        &server.url("/one"),
        b"one",
    ));
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "libs/x.jar",
        &server.url("/two"),
        b"two",
    ));
    let error = orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, OrchestratorError::TargetConflict { .. }));
    assert_eq!(server.hits("/client"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_asset_index_with_objects_is_an_error() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    plan.assets = AssetPlan {
        layout: AssetLayout::Objects,
        objects: vec![AssetObject {
            sha1: [0xaa; 20],
            size: Some(3),
            virtual_path: "minecraft/lang/en_us.lang".to_string(),
        }],
    };
    let error = orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, OrchestratorError::MissingAssetIndex { .. }));
    assert_eq!(server.hits("/client"), 0);
    assert_eq!(server.hits("/obj"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn asset_index_is_hydrated_before_asset_objects() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let object = b"object";
    let hash = sha1_hex(object);
    let prefix = &hash[..2];
    let index = serde_json::json!({
        "objects": {
            "minecraft/lang/en_us.lang": { "hash": hash, "size": object.len() }
        }
    });
    let index_bytes = serde_json::to_vec(&index).unwrap();
    server.set_body("/index", index_bytes.clone());
    server.set_body(&format!("/{prefix}/{hash}"), object);

    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    plan.asset_index = Some(AssetIndexPlan {
        id: "5".to_string(),
        file: planned(
            FileRole::AssetIndex,
            TargetRoot::AssetsDir,
            "indexes/5.json",
            &server.url("/index"),
            &index_bytes,
        ),
    });
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.asset_base_url = Some(server.base.clone());
    let orch = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config);
    let outcome = orch
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(
        outcome.asset_objects, 1,
        "the hydrated index contributes exactly one asset object"
    );
    let index_path = root.join("assets/indexes/5.json");
    assert!(index_path.exists());
    let object_path = root.join(format!("assets/objects/{prefix}/{hash}"));
    assert!(object_path.exists());
    assert_eq!(std::fs::read(&object_path).unwrap(), object);
}

#[tokio::test(flavor = "multi_thread")]
async fn duplicate_asset_objects_are_staged_once() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let object = b"object";
    let hash = sha1_hex(object);
    let prefix = &hash[..2];
    // 1.8-style indexes map several virtual paths onto the same content hash.
    let index = serde_json::json!({
        "objects": {
            "minecraft/icons/icon_16x16.png": { "hash": hash, "size": object.len() },
            "icons/icon_16x16.png": { "hash": hash, "size": object.len() }
        }
    });
    let index_bytes = serde_json::to_vec(&index).unwrap();
    server.set_body("/index", index_bytes.clone());
    server.set_body(&format!("/{prefix}/{hash}"), object);

    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    plan.asset_index = Some(AssetIndexPlan {
        id: "1.8".to_string(),
        file: planned(
            FileRole::AssetIndex,
            TargetRoot::AssetsDir,
            "indexes/1.8.json",
            &server.url("/index"),
            &index_bytes,
        ),
    });
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.asset_base_url = Some(server.base.clone());
    let orch = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config);
    let outcome = orch
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(outcome.asset_objects, 2);
    assert_eq!(
        outcome.files_installed, 3,
        "client, index and one shared object"
    );
    assert_eq!(server.hits(&format!("/{prefix}/{hash}")), 1);
    let object_path = root.join(format!("assets/objects/{prefix}/{hash}"));
    assert!(object_path.exists());
    assert_eq!(std::fs::read(&object_path).unwrap(), object);
}

#[tokio::test(flavor = "multi_thread")]
async fn planned_accounting_covers_installed_and_every_skip() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let object = b"object";
    let hash = sha1_hex(object);
    let prefix = &hash[..2];
    let index = serde_json::json!({
        "objects": {
            "minecraft/icons/icon_16x16.png": { "hash": hash, "size": object.len() },
            "icons/icon_16x16.png": { "hash": hash, "size": object.len() }
        }
    });
    let index_bytes = serde_json::to_vec(&index).unwrap();
    server.set_body("/index", index_bytes.clone());
    server.set_body(&format!("/{prefix}/{hash}"), object);

    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    plan.asset_index = Some(AssetIndexPlan {
        id: "1.8".to_string(),
        file: planned(
            FileRole::AssetIndex,
            TargetRoot::AssetsDir,
            "indexes/1.8.json",
            &server.url("/index"),
            &index_bytes,
        ),
    });
    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.asset_base_url = Some(server.base.clone());
    let outcome = InstallOrchestrator::new(
        DownloadManager::new(config.download.clone()).unwrap(),
        FakeSidecars::failing(),
        config,
    )
    .install(
        InstallInput {
            plan,
            instance: instance(),
        },
        InstallOptions {
            progress: Some(events_tx),
            ..InstallOptions::default()
        },
    )
    .await
    .unwrap();

    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    let planned = events
        .iter()
        .find_map(|event| match event {
            InstallEvent::Planned {
                files,
                asset_objects,
                ..
            } => Some((*files, *asset_objects)),
            _ => None,
        })
        .expect("planned must be emitted");
    assert_eq!(planned, (4, 2));
    assert_eq!(outcome.files_installed + outcome.files_skipped, planned.0);
    assert_eq!(outcome.files_installed, 3);
    assert_eq!(outcome.files_skipped, 1);
    assert_eq!(outcome.skipped_by_reason.duplicate_target, 1);
    assert_eq!(outcome.skipped_by_reason.total(), outcome.files_skipped);

    let started: Vec<usize> = events
        .iter()
        .filter_map(|event| match event {
            InstallEvent::FileStarted { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(started.len(), 3);
    assert!(
        started.iter().all(|id| *id <= planned.0),
        "started ids must fit inside planned files: {started:?}"
    );
    let unique: HashSet<usize> = started.iter().copied().collect();
    assert_eq!(unique.len(), started.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn second_install_skips_existing_asset_targets() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let object = b"object";
    let hash = sha1_hex(object);
    let prefix = &hash[..2];
    let index = serde_json::json!({
        "objects": {
            "lang/en_us.lang": { "hash": hash, "size": object.len() }
        }
    });
    let index_bytes = serde_json::to_vec(&index).unwrap();
    server.set_body("/index", index_bytes.clone());
    server.set_body(&format!("/{prefix}/{hash}"), object);

    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    plan.asset_index = Some(AssetIndexPlan {
        id: "1.8".to_string(),
        file: planned(
            FileRole::AssetIndex,
            TargetRoot::AssetsDir,
            "indexes/1.8.json",
            &server.url("/index"),
            &index_bytes,
        ),
    });
    let second_plan = plan.clone();
    let config = OrchestratorConfig {
        verify_existing: true,
        download: DownloadConfig {
            max_attempts: 1,
            ..DownloadConfig::default()
        },
        asset_base_url: Some(server.base.clone()),
        ..OrchestratorConfig::default()
    };
    let orch = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config);

    let first = orch
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(first.files_installed, 3);
    assert_eq!(first.files_skipped, 0);

    let second = orch
        .install(
            InstallInput {
                plan: second_plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(second.files_installed, 0, "everything already exists");
    assert_eq!(second.files_skipped, 3, "client, index and asset object");
    assert_eq!(second.bytes_downloaded, 0);
    assert_eq!(server.hits(&format!("/{prefix}/{hash}")), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mirror_success_is_reported_as_a_file_source_event() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let bytes = b"lib";
    let plan = base_plan(
        &root,
        &home,
        planned_with_sources(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &[&server.url("/missing"), &server.url("/lib")],
            bytes,
        ),
    );
    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.max_concurrency = 1;

    InstallOrchestrator::new(manager(), FakeSidecars::failing(), config)
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions {
                progress: Some(events_tx),
                ..InstallOptions::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(
        tokio::fs::read(root.join("client.jar")).await.unwrap(),
        bytes
    );
    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    let fallback = events
        .iter()
        .find_map(|event| match event {
            InstallEvent::FileSource {
                target,
                source_index,
                url,
                ..
            } => Some((target.clone(), *source_index, url.clone())),
            _ => None,
        })
        .expect("a successful fallback must be reported");
    assert_eq!(fallback.0.file_name().unwrap(), "client.jar");
    assert_eq!(fallback.1, 1);
    assert_eq!(fallback.2, server.url("/lib"));
}

#[tokio::test(flavor = "multi_thread")]
async fn map_to_resources_materializes_virtual_assets() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let object = b"lang";
    let hash = sha1_hex(object);
    let prefix = &hash[..2];
    let index = serde_json::json!({
        "objects": {
            "lang/en_us.lang": { "hash": hash, "size": object.len() }
        },
        "map_to_resources": true
    });
    let index_bytes = serde_json::to_vec(&index).unwrap();
    server.set_body("/index", index_bytes.clone());
    server.set_body(&format!("/{prefix}/{hash}"), object);

    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    plan.asset_index = Some(AssetIndexPlan {
        id: "legacy".to_string(),
        file: planned(
            FileRole::AssetIndex,
            TargetRoot::AssetsDir,
            "indexes/legacy.json",
            &server.url("/index"),
            &index_bytes,
        ),
    });
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.asset_base_url = Some(server.base.clone());
    let orch = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config);
    orch.install(
        InstallInput {
            plan,
            instance: instance(),
        },
        InstallOptions::default(),
    )
    .await
    .unwrap();
    assert!(root.join("resources/lang/en_us.lang").exists());
    assert!(root
        .join(format!("assets/objects/{prefix}/{hash}"))
        .exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn ready_paths_stage_before_a_slow_body_and_repair_from_a_verified_installed_object() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let fast = sha1_hex(b"fast");
    let slow = sha1_hex(b"slow");
    let fast_route = format!("/{}/{fast}", &fast[..2]);
    let slow_route = format!("/{}/{slow}", &slow[..2]);
    let gate = server.gate(&slow_route);
    let index = serde_json::to_vec(&serde_json::json!({
        "map_to_resources": true,
        "objects": {
            "fast-a": {"hash": fast, "size": 4},
            "fast-b": {"hash": fast, "size": 4},
            "slow": {"hash": slow, "size": 4}
        }
    }))
    .unwrap();
    server.set_body("/index", index.clone());
    server.set_body("/client", b"client");
    server.set_body("/lib", b"lib");
    server.set_body(&fast_route, b"fast");
    server.set_body(&slow_route, b"slow");
    let input = InstallInput {
        plan: indexed_plan(&root, &home, &server, &index),
        instance: instance(),
    };
    let cache = input.plan.layout.cache_dir.clone();
    let config = OrchestratorConfig {
        asset_base_url: Some(server.base.clone()),
        verify_existing: true,
        download_cache: Some(cache.clone()),
        ..Default::default()
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    let job = tokio::spawn({
        let input = input.clone();
        let config = config.clone();
        async move {
            InstallOrchestrator::new(manager(), FakeSidecars::failing(), config)
                .install(
                    input,
                    InstallOptions {
                        progress: Some(tx),
                        ..Default::default()
                    },
                )
                .await
        }
    });
    let expected_root = root.canonicalize().unwrap();
    let mut staged = HashSet::new();
    let mut mapping_total = 0;
    tokio::time::timeout(Duration::from_secs(5), async {
        while staged.len() != 2 {
            match rx
                .recv()
                .await
                .expect("install stopped before the gate opened")
            {
                InstallEvent::FileGroupsPlanned(groups) => {
                    assert_eq!(
                        groups
                            .iter()
                            .find(|g| g.role == FileRole::AssetObject)
                            .unwrap()
                            .total,
                        2
                    );
                    mapping_total = groups
                        .iter()
                        .find(|g| g.role == FileRole::AssetMapping)
                        .unwrap()
                        .total;
                }
                InstallEvent::FileStaged { target, .. }
                    if target.starts_with(expected_root.join("resources")) =>
                {
                    staged.insert(target);
                }
                _ => {}
            }
        }
    })
    .await
    .expect("independent aliases waited for an unrelated HTTP body");
    assert_eq!(mapping_total, 3);
    assert!(staged.contains(&expected_root.join("resources/fast-a")));
    assert!(staged.contains(&expected_root.join("resources/fast-b")));
    assert!(
        !root.join("resources/fast-a").exists(),
        "staged is not published"
    );
    wait_until(|| server.hits(&slow_route) == 1).await;
    gate.notify_one();
    let result = job.await.unwrap().unwrap();
    assert_eq!(server.hits(&fast_route), 1);
    assert_eq!(result.files_installed + result.files_skipped, 9);
    assert_eq!(result.tail_transfers.first().unwrap().name, "slow");
    assert_eq!(
        result
            .tail_transfers
            .iter()
            .filter(|t| t.name.starts_with("fast-"))
            .count(),
        1
    );
    for name in ["fast-a", "fast-b"] {
        assert_eq!(
            std::fs::read(root.join("resources").join(name)).unwrap(),
            b"fast"
        );
        std::fs::remove_file(root.join("resources").join(name)).unwrap();
    }
    std::fs::remove_file(cache.join(format!("{fast}.blob"))).unwrap();
    let repaired = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config)
        .install(input, InstallOptions::default())
        .await
        .unwrap();
    assert_eq!(repaired.bytes_downloaded, 0);
    assert_eq!(server.hits(&fast_route), 1);
    for name in ["fast-a", "fast-b"] {
        assert_eq!(
            std::fs::read(root.join("resources").join(name)).unwrap(),
            b"fast"
        );
    }
}

// Replay an existing map_to_resources index against its own objects on loopback.
// Originals are read-only; downloads, transaction and game root are isolated.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "set YLMCL_REPLAY_ASSET_INDEX to an installed legacy asset index"]
async fn replay_local_legacy_assets_while_one_object_is_held() {
    let file =
        PathBuf::from(std::env::var_os("YLMCL_REPLAY_ASSET_INDEX").expect("missing local index"));
    let objects_dir = file.parent().unwrap().parent().unwrap().join("objects");
    let index = std::fs::read(&file).unwrap();
    let doc: serde_json::Value = serde_json::from_slice(&index).unwrap();
    assert_eq!(doc["map_to_resources"], true);
    let objects = doc["objects"].as_object().unwrap();
    let mut routes = HashSet::new();
    let mut held = ("", 0);
    let server = MockServer::start().await;
    for entry in objects.values() {
        let hash = entry["hash"].as_str().unwrap();
        assert!(hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
        let route = format!("/{}/{hash}", &hash[..2]);
        if !routes.insert(route.clone()) {
            continue;
        }
        let bytes = std::fs::read(objects_dir.join(&route[1..])).unwrap();
        assert_eq!(sha1_hex(&bytes), hash);
        if bytes.len() > held.1 {
            held = (hash, bytes.len());
        }
        server.set_body(&route, bytes);
    }
    assert!(routes.len() > 1);
    let gate = server.gate(&format!("/{}/{}", &held.0[..2], held.0));
    let expected_before = objects.values().filter(|v| v["hash"] != held.0).count();
    server.set_body("/index", index.clone());
    server.set_body("/client", b"client");
    server.set_body("/lib", b"lib");
    let (_dir, root, home) = temp_root();
    let base = root.canonicalize().unwrap();
    let plan = indexed_plan(&root, &home, &server, &index);
    let config = OrchestratorConfig {
        asset_base_url: Some(server.base.clone()),
        ..Default::default()
    };
    let download = DownloadManager::new(DownloadConfig {
        first_byte_timeout: Duration::from_secs(90),
        ..Default::default()
    })
    .unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel(objects.len() * 8 + 64);
    let job = tokio::spawn(async move {
        InstallOrchestrator::new(download, FakeSidecars::failing(), config)
            .install(
                InstallInput {
                    plan,
                    instance: instance(),
                },
                InstallOptions {
                    progress: Some(tx),
                    ..Default::default()
                },
            )
            .await
    });
    let mut before = 0;
    tokio::time::timeout(Duration::from_secs(60), async {
        while before < expected_before {
            if let InstallEvent::FileStaged { target, .. } =
                rx.recv().await.expect("closed before slow object")
            {
                if target.starts_with(base.join("resources")) {
                    before += 1;
                }
            }
        }
    })
    .await
    .expect("unrelated paths must not wait for held object");
    assert!(!root.join("resources").exists());
    gate.notify_one();
    let result = job.await.unwrap().unwrap();
    assert_eq!(result.tail_transfers.len(), routes.len().min(8));
    assert!(routes.iter().all(|r| server.hits(r) == 1));
    for (name, value) in objects {
        let safe = SafeRelativePath::parse(name).unwrap();
        assert_eq!(
            sha1_hex(&std::fs::read(root.join("resources").join(safe.as_str())).unwrap()),
            value["hash"]
        );
    }
    println!("{} unique HTTP objects; {} paths staged before releasing the final object; all {} paths verified", routes.len(), before, objects.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn download_error_aborts_transaction_and_leaves_no_marker() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/fail"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let error = orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap_err();
    let OrchestratorError::FilesFailed { failures, .. } = error else {
        panic!("expected FilesFailed, got {error:?}");
    };
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].target.ends_with("client.jar"), "{failures:?}");
    assert!(!root.join("versions/test/test.json").exists());
    assert_no_transaction_leftovers(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupted_download_resumes_from_partial_blob() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    // Exercise crash recovery for a streamed file above the 64 KiB buffer limit.
    let body = range_body().repeat(2);
    server.set_body("/resume", body.clone());
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/resume"),
        &body,
    );
    let plan = base_plan(&root, &home, client);
    let input = InstallInput {
        plan,
        instance: instance(),
    };

    let first = Arc::new(InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig::default(),
    ));
    let task = {
        let first = Arc::clone(&first);
        let input = input.clone();
        tokio::spawn(async move { first.install(input, InstallOptions::default()).await })
    };

    let cache = root.join(".ylmcl-download-cache");
    let mut waited = 0;
    loop {
        if let Ok(entries) = std::fs::read_dir(&cache) {
            if entries.flatten().any(|entry| {
                entry.file_name().to_string_lossy().ends_with(PART_SUFFIX)
                    && entry.metadata().map(|meta| meta.len() > 0).unwrap_or(false)
            }) {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        waited += 1;
        assert!(waited < 400, "download never produced a partial blob");
    }
    task.abort();
    let _ = task.await;

    let second = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig::default(),
    );
    second
        .install(input, InstallOptions::default())
        .await
        .unwrap();
    let range = server.last_range().expect("expected a Range request");
    assert!(range.starts_with("bytes=1024-"), "range was {range}");
    assert_eq!(std::fs::read(root.join("client.jar")).unwrap(), body);
}

#[tokio::test(flavor = "multi_thread")]
async fn leftover_transaction_is_recovered_before_begin() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    std::fs::create_dir_all(root.join(".ylmcl/.ylmcl-txn-garbage")).unwrap();
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    assert_no_transaction_leftovers(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn recovery_does_not_mutate_the_parent_of_its_target_root() {
    let (dir, root, home) = temp_root();
    let broken = dir.path().join(".ylmcl-txn-broken");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join(MANIFEST_FILE_NAME), b"{not json").unwrap();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let outcome = orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(outcome.files_installed, 1);
    assert_eq!(
        std::fs::read(broken.join(MANIFEST_FILE_NAME)).unwrap(),
        b"{not json"
    );
    assert!(outcome.quarantined.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unsafe_transaction_is_quarantined_instead_of_blocking_recovery() {
    let (dir, root, home) = temp_root();
    let staging = root.join(".ylmcl").join(".ylmcl-txn-traversal");
    std::fs::create_dir_all(&staging).unwrap();
    let manifest = serde_json::json!({
        "version": 1,
        "id": "traversal",
        "target_root": root,
        "marker": null,
        "entries": [
            {"relative": "../../unsafe-escape.txt", "sha1": sha1_hex(b"evil"), "size": 4, "is_marker": false}
        ],
        "state": "Applying"
    });
    std::fs::write(
        staging.join(MANIFEST_FILE_NAME),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let outcome = orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(outcome.files_installed, 1);
    assert!(
        !root.join("../../unsafe-escape.txt").exists(),
        "an unsafe manifest entry must never be executed"
    );
    assert_eq!(outcome.quarantined.len(), 1);
    assert!(
        root.join(".ylmcl")
            .join("quarantine")
            .join(".ylmcl-txn-traversal")
            .is_dir(),
        "the unusable transaction must be moved aside"
    );
    assert_no_transaction_leftovers(&root);
    assert_no_parent_transactions(dir.path());
}

#[tokio::test(flavor = "multi_thread")]
async fn install_schedules_cache_gc_and_its_owner_can_settle_it() {
    let (_dir, root, home) = temp_root();
    let cache = root.join(".ylmcl-download-cache");
    std::fs::create_dir_all(&cache).unwrap();
    let stale = cache.join(format!("{}.blob", "a".repeat(40)));
    std::fs::write(&stale, vec![0u8; 64]).unwrap();
    let stale_part = part_path(&cache.join(format!("{}.blob", "b".repeat(40))));
    std::fs::write(&stale_part, vec![0u8; 32]).unwrap();
    let fresh_part = part_path(&cache.join(format!("{}.blob", "c".repeat(40))));
    std::fs::write(&fresh_part, vec![0u8; 16]).unwrap();
    let old = SystemTime::now() - Duration::from_secs(120);
    for path in [&stale, &stale_part] {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(old).unwrap();
    }

    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(50);
    config.lock_timeout = Duration::from_millis(800);
    config.cache_gc = CacheGcPolicy {
        max_idle: Duration::from_secs(30),
        max_bytes: u64::MAX,
    };
    let download = manager();
    let orchestrator = InstallOrchestrator::new(download.clone(), FakeSidecars::failing(), config);
    let _outcome = orchestrator
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    let gc = download
        .finish_cache_maintenance()
        .await
        .expect("the cache sweep was scheduled");
    for stale_entry in [&stale, &stale_part] {
        assert!(
            gc.deleted
                .iter()
                .any(|path| path.file_name() == stale_entry.file_name()),
            "stale cache entry missing from gc report: {gc:?}"
        );
        assert!(!stale_entry.exists());
    }
    assert!(
        fresh_part.exists(),
        "an active .part file must survive the sweep: {gc:?}"
    );
    assert!(gc.bytes_freed >= 96);
}

#[tokio::test(flavor = "multi_thread")]
async fn install_state_lives_inside_the_root() {
    let (dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();

    assert!(root.join(".ylmcl/install.lock").is_file());
    assert_no_parent_transactions(dir.path());
    assert_no_transaction_leftovers(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unfinished_transaction_inside_state_dir_is_recovered() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut tx = InstallTransaction::begin(&root).await.unwrap();
    let payload = b"partial";
    let mut reader = &payload[..];
    tx.stage_file(
        "partial.bin",
        &mut reader,
        Integrity::Sha1(ExpectedSha1::new(sha1_hex(payload), Some(payload.len() as u64)).unwrap()),
    )
    .await
    .unwrap();
    drop(tx);

    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let outcome = orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    assert!(outcome.recovery.cleaned >= 1);
    assert_no_transaction_leftovers(&root);
    assert!(!root.join("partial.bin").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn two_roots_in_the_same_parent_install_concurrently() {
    let (dir, root, home) = temp_root();
    let root2 = dir.path().join("game2");
    std::fs::create_dir_all(&root2).unwrap();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client.clone());
    let plan2 = base_plan(&root2, &home, client);
    let orchestrator = orchestrator(FakeSidecars::failing());
    let first = orchestrator.install(
        InstallInput {
            plan,
            instance: instance(),
        },
        InstallOptions::default(),
    );
    let second = orchestrator.install(
        InstallInput {
            plan: plan2,
            instance: instance(),
        },
        InstallOptions::default(),
    );
    let (first, second) = tokio::join!(first, second);
    first.unwrap();
    second.unwrap();
    assert!(root.join(".ylmcl/install.lock").is_file());
    assert!(root2.join(".ylmcl/install.lock").is_file());
}

#[test]
fn a_drive_root_state_dir_does_not_depend_on_its_parent() {
    let root = Path::new("C:\\");
    let state_dir = ylmcl_storage::state_dir_for(root);
    assert_eq!(state_dir, Path::new("C:\\.ylmcl"));
    assert_eq!(state_dir.parent(), Some(root));
}

#[tokio::test(flavor = "multi_thread")]
async fn second_orchestrator_times_out_on_lock() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/slow"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let input = InstallInput {
        plan,
        instance: instance(),
    };

    let mut first_config = OrchestratorConfig::default();
    first_config.download.max_attempts = 1;
    let first = Arc::new(InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        first_config,
    ));
    let task = {
        let first = Arc::clone(&first);
        let input = input.clone();
        tokio::spawn(async move { first.install(input, InstallOptions::default()).await })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;

    let mut second_config = OrchestratorConfig::default();
    second_config.download.max_attempts = 1;
    second_config.lock_timeout = Duration::from_millis(100);
    let second = InstallOrchestrator::new(manager(), FakeSidecars::failing(), second_config);
    let error = second
        .install(input, InstallOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(error, OrchestratorError::LockTimeout { .. }));
    task.abort();
    let _ = task.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn install_lock_is_held_through_commit() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let input = InstallInput {
        plan,
        instance: instance(),
    };

    let mut first_config = OrchestratorConfig::default();
    first_config.download.max_attempts = 1;
    first_config.lock_timeout = Duration::from_secs(2);
    first_config.commit_delay = Some(Duration::from_millis(200));
    let first = InstallOrchestrator::new(manager(), FakeSidecars::failing(), first_config);

    let (events, mut received) = tokio::sync::mpsc::channel(65_536);
    let first_options = InstallOptions {
        progress: Some(events),
        ..InstallOptions::default()
    };
    let first_task = {
        let input = input.clone();
        tokio::spawn(async move { first.install(input, first_options).await })
    };

    loop {
        let event = tokio::time::timeout(Duration::from_secs(2), received.recv())
            .await
            .expect("first installer never reached commit")
            .expect("event stream closed");
        if matches!(event, InstallEvent::StateChanged(InstallState::Committing)) {
            break;
        }
    }

    let mut second_config = OrchestratorConfig::default();
    second_config.download.max_attempts = 1;
    second_config.lock_timeout = Duration::from_millis(100);
    let second = InstallOrchestrator::new(manager(), FakeSidecars::failing(), second_config);
    let error = second
        .install(input, InstallOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(error, OrchestratorError::LockTimeout { .. }));
    first_task.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn commit_failure_ends_with_a_failed_event() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let input = InstallInput {
        plan,
        instance: instance(),
    };

    // A directory where the commit wants to publish the instance marker makes
    // the atomic replace fail after staging has succeeded.
    std::fs::create_dir_all(root.join("versions/test/test.json")).unwrap();

    let (events, mut received) = tokio::sync::mpsc::channel(65_536);
    let options = InstallOptions {
        progress: Some(events),
        ..InstallOptions::default()
    };
    let error = orchestrator(FakeSidecars::failing())
        .install(input, options)
        .await
        .unwrap_err();
    assert!(matches!(error, OrchestratorError::Storage(_)));

    let mut events = Vec::new();
    while let Ok(event) = received.try_recv() {
        events.push(event);
    }
    let Some(InstallEvent::Failed { message, .. }) = events.last() else {
        panic!("last event must be Failed, got {events:?}");
    };
    assert!(
        message.contains("test.json"),
        "unexpected failure message: {message}"
    );
}

#[tokio::test]
async fn a_pause_at_the_end_of_staging_waits_before_publishing_the_marker() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let mut plan = base_plan(&root, &home, client);
    let native = stored_zip("next.dll", b"new contents");
    server.set_body("/native", native.clone());
    let natives_dir = plan.layout.natives_dir.clone();
    std::fs::create_dir_all(&natives_dir).unwrap();
    std::fs::write(natives_dir.join("keep.dll"), b"keep").unwrap();
    plan.natives.push(NativePlan {
        archive: planned(
            FileRole::NativeArchive,
            TargetRoot::LibrariesDir,
            "org/example/native.jar",
            &server.url("/native"),
            &native,
        ),
        extract_to: natives_dir.clone(),
        excludes: Vec::new(),
    });
    let input = InstallInput {
        plan,
        instance: instance(),
    };
    let token = CancelToken::default();
    let staged = Arc::new(tokio::sync::Notify::new());
    let options = InstallOptions {
        facts: Some(ylmcl_orchestrator::FactSink::new({
            let token = token.clone();
            let staged = staged.clone();
            move |event| {
                if matches!(
                    event,
                    InstallEvent::StateChanged(InstallState::StagingMarker)
                ) {
                    token.set_paused(true);
                    staged.notify_one();
                }
            }
        })),
        cancel: token.clone(),
        ..Default::default()
    };
    let mut install = tokio::spawn(async move {
        InstallOrchestrator::new(
            manager(),
            FakeSidecars::failing(),
            OrchestratorConfig::default(),
        )
        .install(input, options)
        .await
    });
    tokio::time::timeout(Duration::from_secs(5), staged.notified())
        .await
        .unwrap();
    let early = tokio::time::timeout(Duration::from_millis(400), &mut install).await;
    let marker = root.join("versions/test/test.json");
    let published_while_paused = marker.exists();
    let previous_natives_while_paused =
        std::fs::read(natives_dir.join("keep.dll")).ok().as_deref() == Some(&b"keep"[..]);
    token.set_paused(false);
    let outcome = match early {
        Ok(result) => result,
        Err(_) => tokio::time::timeout(Duration::from_secs(5), install)
            .await
            .unwrap(),
    };
    outcome.unwrap().unwrap();
    assert!(marker.is_file());
    assert!(
        !published_while_paused,
        "publication bypassed a pending pause"
    );
    assert!(
        previous_natives_while_paused,
        "live natives were swapped during the pause"
    );
    assert_eq!(
        std::fs::read(natives_dir.join("next.dll")).unwrap(),
        b"new contents"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn cancellation_between_files_returns_cancelled() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let library = planned(
        FileRole::Library,
        TargetRoot::GameDir,
        "libraries/lib.jar",
        &server.url("/lib"),
        b"lib",
    );
    let mut plan = base_plan(&root, &home, client);
    plan.libraries.push(library);
    let input = InstallInput {
        plan,
        instance: instance(),
    };

    let cancel = CancelToken::default();
    let (events, mut received) = tokio::sync::mpsc::channel(65_536);
    let options = InstallOptions {
        facts: None,
        cancel: cancel.clone(),
        progress: Some(events),
        progress_dropped: None,
        cooldown_wait_limit: None,
        retry_skip: Default::default(),
    };
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(50);
    config.lock_timeout = Duration::from_millis(800);
    config.between_files_delay = Some(Duration::from_millis(150));
    let orchestrator = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config);
    let task = tokio::spawn(async move { orchestrator.install(input, options).await });

    let mut first_staged = false;
    let mut library_started = false;
    let mut failed_emitted = false;
    while let Some(event) = received.recv().await {
        if matches!(event, InstallEvent::Failed { .. }) {
            failed_emitted = true;
        }
        match &event {
            InstallEvent::FileStaged { target, .. }
                if target.ends_with(Path::new("client.jar")) =>
            {
                first_staged = true;
                cancel.cancel();
            }
            InstallEvent::FileStarted { role, .. }
                if first_staged && *role == FileRole::Library =>
            {
                library_started = true;
            }
            _ => {}
        }
    }

    let error = task.await.unwrap().unwrap_err();
    assert!(matches!(error, OrchestratorError::Cancelled));
    assert!(!library_started, "second file started after cancellation");
    assert!(
        !failed_emitted,
        "cancellation must not emit a failed event; the CLI writes cancelled"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn cancellation_during_a_failing_request_wins_over_the_transport_error() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/fail-late"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let input = InstallInput {
        plan,
        instance: instance(),
    };

    let cancel = CancelToken::default();
    let (events, mut received) = tokio::sync::mpsc::channel(65_536);
    let options = InstallOptions {
        facts: None,
        cancel: cancel.clone(),
        progress: Some(events),
        progress_dropped: None,
        cooldown_wait_limit: None,
        retry_skip: Default::default(),
    };
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(50);
    config.lock_timeout = Duration::from_millis(800);
    let orchestrator = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config);
    let task = tokio::spawn(async move { orchestrator.install(input, options).await });

    while server.hits("/fail-late") == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    cancel.cancel();

    let error = task.await.unwrap().unwrap_err();
    assert!(
        matches!(error, OrchestratorError::Cancelled),
        "cancellation must win over the transport error, got {error:?}"
    );

    let mut events = Vec::new();
    while let Ok(event) = received.try_recv() {
        events.push(event);
    }
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, InstallEvent::Failed { .. })),
        "cancellation must not emit a failed event: {events:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pre_transaction_failure_does_not_emit_aborted() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let input = InstallInput {
        plan,
        instance: instance(),
    };

    // Make the root impossible to create, so install_inner fails before it
    // opens a transaction.
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::write(&root, b"not a directory").unwrap();

    let (events, mut received) = tokio::sync::mpsc::channel(65_536);
    let options = InstallOptions {
        progress: Some(events),
        ..InstallOptions::default()
    };
    let error = orchestrator(FakeSidecars::failing())
        .install(input, options)
        .await
        .unwrap_err();
    assert!(matches!(error, OrchestratorError::Storage(_)));

    let mut events = Vec::new();
    while let Ok(event) = received.try_recv() {
        events.push(event);
    }
    assert!(
        !events.iter().any(|event| matches!(
            event,
            InstallEvent::StateChanged(InstallState::Aborting | InstallState::Aborted)
        )),
        "a pre-transaction failure must not emit Aborted: {events:?}"
    );
    assert!(matches!(events.last(), Some(InstallEvent::Failed { .. })));
}

#[tokio::test(flavor = "multi_thread")]
async fn file_event_ids_are_unique_and_staged_matches_started() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    server.set_body("/a", b"library-a".to_vec());
    server.set_body("/b", b"library-b".to_vec());
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::GameDir,
        "libraries/a.jar",
        &server.url("/a"),
        b"library-a",
    ));
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::GameDir,
        "libraries/b.jar",
        &server.url("/b"),
        b"library-b",
    ));

    let (events, mut received) = tokio::sync::mpsc::channel(65_536);
    let options = InstallOptions {
        progress: Some(events),
        ..InstallOptions::default()
    };
    orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            options,
        )
        .await
        .unwrap();

    let mut events = Vec::new();
    while let Ok(event) = received.try_recv() {
        events.push(event);
    }
    let started: HashMap<usize, PathBuf> = events
        .iter()
        .filter_map(|event| match event {
            InstallEvent::FileStarted { id, target, .. } => Some((*id, target.clone())),
            _ => None,
        })
        .collect();
    let staged: Vec<(usize, PathBuf)> = events
        .iter()
        .filter_map(|event| match event {
            InstallEvent::FileStaged { id, target } => Some((*id, target.clone())),
            _ => None,
        })
        .collect();

    assert_eq!(started.len(), 3, "each file must start once: {events:?}");
    let mut unique = HashSet::new();
    for id in started.keys() {
        assert!(unique.insert(*id), "duplicate FileStarted id {id}");
    }
    assert_eq!(staged.len(), 3);
    for (id, target) in &staged {
        assert_eq!(
            started.get(id),
            Some(target),
            "FileStaged id {id} does not match its FileStarted"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_corrupt_cached_blob_is_rehashed_and_replaced() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let input = InstallInput {
        plan,
        instance: instance(),
    };

    let cache = root.join(".ylmcl-download-cache");
    std::fs::create_dir_all(&cache).unwrap();
    let sha = sha1_hex(b"client");
    let blob = cache.join(format!("{sha}.blob"));
    std::fs::write(&blob, b"xxxxxx").unwrap();

    orchestrator(FakeSidecars::failing())
        .install(input, InstallOptions::default())
        .await
        .unwrap();

    assert_eq!(std::fs::read(root.join("client.jar")).unwrap(), b"client");
    assert_eq!(std::fs::read(&blob).unwrap(), b"client");
}

#[tokio::test(flavor = "multi_thread")]
async fn verify_existing_replaces_a_corrupt_target() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/client"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let input = InstallInput {
        plan,
        instance: instance(),
    };
    std::fs::write(root.join("client.jar"), b"broken").unwrap();

    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(50);
    config.lock_timeout = Duration::from_millis(800);
    config.verify_existing = true;
    let orchestrator = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config);
    let outcome = orchestrator
        .install(input, InstallOptions::default())
        .await
        .unwrap();

    assert_eq!(std::fs::read(root.join("client.jar")).unwrap(), b"client");
    assert_eq!(outcome.files_installed, 1);
    assert!(outcome.bytes_downloaded > 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn keep_resumable_parts_false_discards_a_failed_part() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let client = planned(
        FileRole::ClientJar,
        TargetRoot::GameDir,
        "client.jar",
        &server.url("/fail"),
        b"client",
    );
    let plan = base_plan(&root, &home, client);
    let input = InstallInput {
        plan,
        instance: instance(),
    };

    let cache = root.join(".ylmcl-download-cache");
    std::fs::create_dir_all(&cache).unwrap();
    let blob = cache.join(format!("{}.blob", sha1_hex(b"client")));
    let part = part_path(&blob);
    std::fs::write(&part, b"cli").unwrap();

    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(50);
    config.lock_timeout = Duration::from_millis(800);
    config.keep_resumable_parts = false;
    let orchestrator = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config);
    let error = orchestrator
        .install(input, InstallOptions::default())
        .await
        .unwrap_err();

    let OrchestratorError::FilesFailed { failures, .. } = error else {
        panic!("expected FilesFailed, got {error:?}");
    };
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].target.ends_with("client.jar"), "{failures:?}");
    assert!(
        !part.exists(),
        "a failed part must be dropped when keep_resumable_parts is false"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_install_stages_every_planned_file() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    let mut urls = vec![server.url("/client")];
    for index in 0..8 {
        let body = format!("library-{index}").into_bytes();
        let path = format!("/lib-{index}");
        server.set_body(&path, body.clone());
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("lib-{index}.jar"),
            &server.url(&path),
            &body,
        ));
        urls.push(server.url(&path));
    }

    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(50);
    config.lock_timeout = Duration::from_millis(800);
    config.max_concurrency = 4;
    let outcome = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config)
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions {
                progress: Some(events_tx),
                ..InstallOptions::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(outcome.files_installed + outcome.files_skipped, 9);
    assert_eq!(outcome.files_installed, 9);
    assert_eq!(outcome.files_skipped, 0);
    assert!(root.join("client.jar").is_file());
    for index in 0..8 {
        assert!(
            root.join(format!("libraries/lib-{index}.jar")).is_file(),
            "library {index} missing"
        );
    }
    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, InstallEvent::FileStarted { .. }))
            .count(),
        9
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, InstallEvent::FileStaged { .. }))
            .count(),
        9
    );
    for url in urls {
        let path = url.strip_prefix(&server.base).unwrap();
        assert_eq!(server.hits(path), 1, "{path} was fetched more than once");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_guardrail_starts_at_128_and_never_announces_a_settlement() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    for index in 0..12_u8 {
        let mut body = vec![index; 200_000];
        body[1] = index.wrapping_add(1);
        let path = format!("/delay-lib-{index}");
        server.set_body(&path, body.clone());
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("delay-lib-{index}.jar"),
            &server.url(&path),
            &body,
        ));
    }

    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(50);
    config.lock_timeout = Duration::from_millis(800);
    config.download.adaptive = Some(AdaptiveConfig::default());
    let outcome = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config)
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions {
                progress: Some(events_tx),
                ..InstallOptions::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(outcome.files_installed, 13);
    assert_eq!(outcome.files_skipped, 0);
    assert_eq!(outcome.concurrency.initial, 128);
    assert_eq!(
        outcome.concurrency.final_level, 128,
        "the install was too short for a guardrail window: {}",
        outcome.concurrency.note
    );
    assert!(
        outcome.concurrency.note.contains("stayed at 128"),
        "unexpected note: {}",
        outcome.concurrency.note
    );
    assert!(outcome.concurrency.windows.is_empty());
    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, InstallEvent::Concurrency(_))),
        "the guardrail has no probe and no settlement to announce"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_ordered_test_hook_turns_adaptive_concurrency_off_explicitly() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    for index in 0..3 {
        let body = format!("serial-{index}").into_bytes();
        let path = format!("/serial-{index}");
        server.set_body(&path, body.clone());
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("serial-{index}.jar"),
            &server.url(&path),
            &body,
        ));
    }

    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.lock_timeout = Duration::from_millis(800);
    config.download.adaptive = Some(AdaptiveConfig::default());
    config.between_files_delay = Some(Duration::from_millis(5));
    let outcome = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config)
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions {
                progress: Some(events_tx),
                ..InstallOptions::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(outcome.files_installed, 4);
    assert_eq!(outcome.concurrency.initial, 1);
    assert_eq!(outcome.concurrency.final_level, 1);
    assert!(outcome.concurrency.note.contains("between_files_delay"));
    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, InstallEvent::Concurrency(_))),
        "the serial test hook must not emit adaptive decisions"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn one_failed_file_does_not_stop_the_rest_and_is_reported() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "good-lib.jar",
        &server.url("/lib"),
        b"lib",
    ));
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "bad-lib.jar",
        &server.url("/fail"),
        b"bad",
    ));

    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(10);
    config.lock_timeout = Duration::from_millis(800);
    let error = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config)
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions {
                progress: Some(events_tx),
                ..InstallOptions::default()
            },
        )
        .await
        .unwrap_err();

    let OrchestratorError::FilesFailed { failures, .. } = error else {
        panic!("expected FilesFailed, got {error:?}");
    };
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(
        failures[0].target.ends_with("bad-lib.jar"),
        "unexpected target: {:?}",
        failures[0].target
    );
    assert_eq!(
        server.hits("/lib"),
        1,
        "the good library must still be fetched after the failure"
    );

    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    let file_failed: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            InstallEvent::FileFailed { target, .. } => Some(target.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(file_failed.len(), 1, "{file_failed:?}");
    assert!(file_failed[0].ends_with("bad-lib.jar"), "{file_failed:?}");
    let Some(InstallEvent::Failed {
        message,
        failures,
        circuit_breaker,
    }) = events.last()
    else {
        panic!("last event must be Failed, got {events:?}");
    };
    assert_eq!(*failures, 1);
    assert!(circuit_breaker.is_none(), "{circuit_breaker:?}");
    assert!(message.contains("1 file(s) failed"), "{message}");
    assert!(!message.contains("bad-lib.jar"), "{message}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_round_is_retried_once_from_the_cache_and_succeeds() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "flaky.jar",
        &server.url("/flaky"),
        b"flaky",
    ));

    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let outcome = InstallOrchestrator::new(manager(), FakeSidecars::failing(), {
        let mut config = OrchestratorConfig::default();
        config.download.max_attempts = 1;
        config.download.base_backoff = Duration::from_millis(10);
        config.lock_timeout = Duration::from_millis(800);
        config
    })
    .install_with_retry(
        InstallInput {
            plan,
            instance: instance(),
        },
        InstallOptions {
            progress: Some(events_tx),
            ..InstallOptions::default()
        },
    )
    .await
    .expect("the second round succeeds");

    assert_eq!(server.hits("/flaky"), 2, "one attempt per round");
    assert_eq!(outcome.files_installed, 2);
    let staged = std::fs::read(root.join("libraries/flaky.jar")).expect("flaky jar");
    assert_eq!(staged, b"flaky");

    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    let retries: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            InstallEvent::RetryStarted { files } => Some(*files),
            _ => None,
        })
        .collect();
    assert_eq!(retries, vec![1]);
    let first_failure = events
        .iter()
        .position(|event| matches!(event, InstallEvent::FileFailed { target, .. } if target.ends_with("flaky.jar")));
    let retry_started = events
        .iter()
        .position(|event| matches!(event, InstallEvent::RetryStarted { .. }));
    assert!(
        first_failure < retry_started,
        "the first round must report the file failure before the retry starts"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, InstallEvent::Failed { .. })),
        "a successful retry must not emit a terminal failure"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn two_failed_rounds_report_retry_failed_and_never_cancel() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "bad-lib.jar",
        &server.url("/fail"),
        b"bad",
    ));

    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let error = InstallOrchestrator::new(manager(), FakeSidecars::failing(), {
        let mut config = OrchestratorConfig::default();
        config.download.max_attempts = 1;
        config.download.base_backoff = Duration::from_millis(10);
        config.lock_timeout = Duration::from_millis(800);
        config
    })
    .install_with_retry(
        InstallInput {
            plan,
            instance: instance(),
        },
        InstallOptions {
            progress: Some(events_tx),
            ..InstallOptions::default()
        },
    )
    .await
    .unwrap_err();

    let OrchestratorError::RetryFailed { failures, .. } = error else {
        panic!("expected RetryFailed, got {error:?}");
    };
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(server.hits("/fail"), 2, "both rounds must be attempted");

    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, InstallEvent::RetryStarted { .. }))
            .count(),
        1
    );
    let Some(InstallEvent::Failed { message, .. }) = events.last() else {
        panic!("the second round must end with Failed, got {events:?}");
    };
    assert!(message.contains("1 file(s) still failed"), "{message}");
    assert!(message.contains("after one automatic retry"), "{message}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retry_round_skips_files_still_waiting_for_a_long_cooldown() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    for index in 0..6 {
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("cold-{index}.jar"),
            &server.url("/fail"),
            format!("cold-{index}").as_bytes(),
        ));
    }

    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.lock_timeout = Duration::from_millis(800);
    config.max_concurrency = 1;
    let health = SourceHealthConfig {
        failure_threshold: 4,
        cooldown_base: Duration::from_secs(300),
        cooldown_spread: Duration::ZERO,
        ..SourceHealthConfig::default()
    };
    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let error =
        InstallOrchestrator::new(manager_with_health(health), FakeSidecars::failing(), config)
            .install_with_retry(
                InstallInput {
                    plan,
                    instance: instance(),
                },
                InstallOptions {
                    progress: Some(events_tx),
                    ..InstallOptions::default()
                },
            )
            .await
            .unwrap_err();

    let OrchestratorError::RetryFailed { failures, .. } = error else {
        panic!("expected RetryFailed, got {error:?}");
    };
    assert_eq!(failures.len(), 6, "{failures:?}");
    assert_eq!(
        server.hits("/fail"),
        4,
        "the retry must not request a host that is still cooling down"
    );
    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    let skipped: Vec<_> = events
        .iter()
        .filter(|event| matches!(event, InstallEvent::RetrySkipped { .. }))
        .collect();
    assert_eq!(skipped.len(), 2, "two files were cooling in round one");
    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                InstallEvent::RetryStarted { files } => Some(*files),
                _ => None,
            })
            .collect::<Vec<_>>(),
        vec![4],
        "the four real failures are retried"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn one_long_deadline_does_not_suppress_a_short_retry() {
    for mixed in [false, true] {
        let (_dir, root, home) = temp_root();
        let slow = MockServer::start().await;
        let quick = MockServer::start().await;
        let mut plan = base_plan(
            &root,
            &home,
            planned(
                FileRole::ClientJar,
                TargetRoot::GameDir,
                "client.jar",
                &quick.url("/one"),
                b"one",
            ),
        );
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            "two.jar",
            &slow.url("/two"),
            b"two",
        ));
        let mut config = OrchestratorConfig::default();
        config.download.max_attempts = 1;
        config.download.cooldown_wait_limit = Duration::from_millis(50);
        config.retry_cooldown_limit = Duration::from_secs(3);
        config.max_concurrency = 2;
        let health = SourceHealthConfig {
            failure_threshold: 1,
            cooldown_base: Duration::from_secs(6),
            cooldown_spread: Duration::ZERO,
            ..Default::default()
        };
        let manager = DownloadManager::with_health(config.download.clone(), health).unwrap();
        let now = Instant::now();
        manager
            .health()
            .record_failure(&quick.url("/one"), now - Duration::from_secs(5));
        manager.health().record_failure(
            &slow.url("/two"),
            if mixed {
                now
            } else {
                now - Duration::from_secs(5)
            },
        );
        let (tx, mut rx) = tokio::sync::mpsc::channel(4096);
        let outcome = InstallOrchestrator::new(manager, FakeSidecars::failing(), config)
            .install_with_retry(
                InstallInput {
                    plan,
                    instance: instance(),
                },
                InstallOptions {
                    progress: Some(tx),
                    ..InstallOptions::default()
                },
            )
            .await;
        let mut skips = 0;
        while let Ok(e) = rx.try_recv() {
            if matches!(e, InstallEvent::RetrySkipped { .. }) {
                skips += 1
            }
        }
        assert_eq!(skips, usize::from(mixed));
        assert_eq!(quick.hits("/one"), 1);
        assert_eq!(outcome.is_ok(), !mixed);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retry_round_waits_out_a_short_cooldown_and_saves_the_files() {
    // The first round keeps its 60s budget, so a cooldown longer than that is
    // the replay round's job. This test seeds a one second cooldown and shrinks
    // the first-round budget, so only the replay can recover the files.
    assert_eq!(
        RETRY_COOLDOWN_WAIT_LIMIT,
        Duration::from_secs(240),
        "the replay window must cover a normal 2-5 minute host cooldown"
    );
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/one"),
            b"one",
        ),
    );
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "two.jar",
        &server.url("/two"),
        b"two",
    ));

    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.cooldown_wait_limit = Duration::from_millis(50);
    config.lock_timeout = Duration::from_millis(800);
    config.max_concurrency = 1;
    let health = SourceHealthConfig {
        failure_threshold: 4,
        cooldown_base: Duration::from_secs(1),
        cooldown_spread: Duration::ZERO,
        ..SourceHealthConfig::default()
    };
    let manager = DownloadManager::with_health(config.download.clone(), health).unwrap();
    for _ in 0..4 {
        manager
            .health()
            .record_failure(&server.url("/one"), Instant::now());
    }

    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let started = Instant::now();
    let outcome = InstallOrchestrator::new(manager, FakeSidecars::failing(), config)
        .install_with_retry(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions {
                progress: Some(events_tx),
                ..InstallOptions::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(
        outcome.files_installed, 2,
        "both files were saved by the replay"
    );
    assert!(
        started.elapsed() >= Duration::from_millis(900),
        "the replay waited for the cooldown, not merely replayed an instant failure"
    );
    assert_eq!(server.hits("/one"), 1);
    assert_eq!(server.hits("/two"), 1);

    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                InstallEvent::RetryStarted { files } => Some(*files),
                _ => None,
            })
            .collect::<Vec<_>>(),
        vec![2],
        "both cooling files are replayed after the wait"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, InstallEvent::Failed { .. })),
        "a recovered replay must not announce a failure"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn ten_consecutive_failures_stop_the_install_early_without_cancelling() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    // Enough successful files first that the 30% failure-rate rule cannot fire
    // before the ten-consecutive-failure rule does.
    for index in 0..25 {
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("good-{index}.jar"),
            &server.url("/lib"),
            b"lib",
        ));
    }
    for index in 0..20 {
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("bad-{index}.jar"),
            &server.url("/fail"),
            format!("bad-{index}").as_bytes(),
        ));
    }

    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(10);
    config.lock_timeout = Duration::from_millis(800);
    config.max_concurrency = 1;
    // Keep the shared mock host out of cooldown so this test measures the
    // ten-consecutive-failure rule itself; a cooling host is a separate case.
    let health = SourceHealthConfig {
        failure_threshold: 1_000,
        ..SourceHealthConfig::default()
    };
    let error =
        InstallOrchestrator::new(manager_with_health(health), FakeSidecars::failing(), config)
            .install(
                InstallInput {
                    plan,
                    instance: instance(),
                },
                InstallOptions {
                    progress: Some(events_tx),
                    ..InstallOptions::default()
                },
            )
            .await
            .unwrap_err();

    let OrchestratorError::FilesFailed {
        failures,
        circuit_breaker,
    } = error
    else {
        panic!("a circuit breaker must stay a FilesFailed error, got {error:?}");
    };
    assert_eq!(failures.len(), 10, "{failures:?}");
    let reason = circuit_breaker.expect("the circuit breaker reason must be reported");
    assert!(reason.contains("10 consecutive"), "{reason}");
    // No cooldown is involved here, so all ten processed failures are real
    // requests and no eleventh file is scheduled.
    assert_eq!(
        server.hits("/fail"),
        10,
        "the 11th file must not be scheduled after the circuit opens"
    );
    assert!(
        failures
            .iter()
            .all(|failure| failure.target.to_string_lossy().contains("bad-")),
        "{failures:?}"
    );

    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    let file_failed = events
        .iter()
        .filter(|event| matches!(event, InstallEvent::FileFailed { .. }))
        .count();
    assert_eq!(file_failed, 10, "one event per failed file");
    let Some(InstallEvent::Failed {
        message,
        failures,
        circuit_breaker,
    }) = events.last()
    else {
        panic!("last event must be Failed, got {events:?}");
    };
    assert!(message.contains("circuit breaker"), "{message}");
    assert_eq!(*failures, 10);
    assert_eq!(circuit_breaker.as_deref(), Some(reason.as_str()));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, InstallEvent::StateChanged(InstallState::Succeeded))),
        "a circuit breaker never commits"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cooling_source_does_not_trip_the_failure_circuit() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    // The host starts cooling down after four failures. The remaining files
    // see AllSourcesCooling, which is recoverable and must not be counted as
    // ten consecutive broken files.
    for index in 0..12 {
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("cold-{index}.jar"),
            &server.url("/fail"),
            format!("cold-{index}").as_bytes(),
        ));
    }

    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(10);
    config.lock_timeout = Duration::from_millis(800);
    config.max_concurrency = 1;
    let error = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config)
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap_err();

    let OrchestratorError::FilesFailed {
        failures,
        circuit_breaker,
    } = error
    else {
        panic!("cooling failures are still plain failed files, got {error:?}");
    };
    assert_eq!(circuit_breaker, None, "cooling must not open the circuit");
    assert_eq!(failures.len(), 12, "{failures:?}");
    assert_eq!(
        server.hits("/fail"),
        4,
        "only the four real failures may hit the host"
    );
    assert!(
        failures.iter().any(|failure| failure.cooling),
        "cooling failures stay visible in the report"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_circuit_breaker_aborts_in_flight_requests() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let failing = MockServer::start().await;
    let mut gates = Vec::new();
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    // Successful files first keep the 30% failure-rate rule from firing before
    // the ten-consecutive rule does.
    for index in 0..25 {
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("good-{index}.jar"),
            &server.url("/lib"),
            b"lib",
        ));
    }
    // Forty requests that never receive headers, plus ten that fail at once.
    // Without the abort signal the stalled ones would each wait out the ten
    // second first-byte budget.
    for index in 0..40 {
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("stall-{index}.jar"),
            &server.url("/stall"),
            format!("stall-{index}").as_bytes(),
        ));
    }
    for index in 0..10 {
        let route = format!("/gated-error/{index}");
        gates.push(failing.gate(&route));
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("bad-{index}.jar"),
            &failing.url(&route),
            format!("bad-{index}").as_bytes(),
        ));
    }

    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(10);
    config.lock_timeout = Duration::from_millis(800);
    config.max_concurrency = 96;
    config.prefetch_concurrency = 0;
    config.download.concurrency = 96;
    config.download.origin_concurrency = 64;
    config.download.adaptive = None;
    let manager = DownloadManager::new(config.download.clone()).unwrap();
    let engine = InstallOrchestrator::new(manager, FakeSidecars::failing(), config);
    let install = engine.install(
        InstallInput {
            plan,
            instance: instance(),
        },
        InstallOptions {
            progress: Some(events_tx),
            ..InstallOptions::default()
        },
    );
    // Request order does not determine completion order. Release errors only once all
    // successes settled and both origins actually have their test requests in flight.
    let release = async {
        tokio::time::timeout(Duration::from_secs(8), async {
            let mut successes = 0;
            while successes < 26 {
                if matches!(
                    events_rx
                        .recv()
                        .await
                        .expect("install ended before the controlled errors"),
                    InstallEvent::FileStaged { .. }
                ) {
                    successes += 1;
                }
            }
            wait_until(|| {
                server.hits("/stall") >= 10
                    && (0..10).all(|i| failing.hits(&format!("/gated-error/{i}")) == 1)
            })
            .await;
        })
        .await
        .expect("preconditions for circuit abort");
        let opened = Instant::now();
        for gate in gates {
            gate.notify_one();
        }
        opened
    };
    let (result, opened) = tokio::join!(install, release);
    let error = result.unwrap_err();
    let elapsed = opened.elapsed();

    let OrchestratorError::FilesFailed {
        failures,
        circuit_breaker,
    } = error
    else {
        panic!("a circuit breaker must stay a FilesFailed error, got {error:?}");
    };
    assert_eq!(failures.len(), 10, "{failures:?}");
    let reason = circuit_breaker.expect("the circuit breaker reason must be reported");
    assert!(reason.contains("10 consecutive"), "{reason}");
    eprintln!(
        "circuit abort: {elapsed:?} for {} stalled request(s)",
        server.hits("/stall")
    );
    let stalled = server.hits("/stall");
    assert!(
        stalled >= 10,
        "at least ten requests must have been in flight, saw {stalled}"
    );
    assert!(
        elapses_far_below_the_stalled_timeout(elapsed, stalled),
        "the in-flight requests must end immediately, took {elapsed:?} with {stalled} stalled"
    );
}

/// Chosen criterion: total wall time, not the per-request error text. Ten
/// stalled requests waiting out a ten second first-byte budget would take at
/// least ten seconds regardless of which error variant surfaces, so a bound
/// well under that proves the abort actually reached the requests.
fn elapses_far_below_the_stalled_timeout(elapsed: Duration, stalled: usize) -> bool {
    stalled > 0 && elapsed < Duration::from_secs(5)
}

#[tokio::test(flavor = "multi_thread")]
async fn shared_acquisition_failure_reports_each_target_without_another_request() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let url = server.url("/fail");
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &url,
            b"same",
        ),
    );
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "copy.jar",
        &url,
        b"same",
    ));
    let orch = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            prefetch_concurrency: 0,
            ..Default::default()
        },
    );
    let err = orch
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            Default::default(),
        )
        .await
        .unwrap_err();
    let OrchestratorError::FilesFailed {
        failures,
        circuit_breaker,
    } = err
    else {
        panic!("{err:?}")
    };
    assert!(circuit_breaker.is_none());
    assert_eq!(failures.len(), 2);
    assert!(failures.iter().any(|f| f.target.ends_with("client.jar")));
    assert!(failures
        .iter()
        .any(|f| f.target.ends_with("libraries/copy.jar")));
    assert_eq!(server.hits("/fail"), 1);
    assert!(!root.join("versions/test/test.json").exists());
    assert_no_transaction_leftovers(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn duplicate_content_is_downloaded_once_but_every_file_announces() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/same"),
            b"same",
        ),
    );
    for index in 0..3 {
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("same-{index}.jar"),
            &server.url("/same"),
            b"same",
        ));
    }

    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(50);
    config.lock_timeout = Duration::from_millis(800);
    config.max_concurrency = 4;
    let outcome = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config)
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions {
                progress: Some(events_tx),
                ..InstallOptions::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(server.hits("/same"), 1);
    assert_eq!(outcome.files_installed, 4);
    assert_eq!(outcome.files_skipped, 0);
    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, InstallEvent::FileStarted { .. }))
            .count(),
        4,
        "every logical file must announce its own start: {events:?}"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, InstallEvent::FileStaged { .. }))
            .count(),
        4
    );
    for index in 0..3 {
        assert_eq!(
            std::fs::read(root.join(format!("libraries/same-{index}.jar"))).unwrap(),
            b"same"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_download_failure_emits_one_failed_and_keeps_part() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "ok.jar",
        &server.url("/lib"),
        b"lib",
    ));
    plan.libraries.push(planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "boom.jar",
        &server.url("/fail"),
        b"boom",
    ));

    let cache = root.join(".ylmcl-download-cache");
    std::fs::create_dir_all(&cache).unwrap();
    let boom_sha = sha1_hex(b"boom");
    let part = part_path(&cache.join(&boom_sha));
    std::fs::write(&part, b"bo").unwrap();

    let (events_tx, mut events_rx) = tokio::sync::mpsc::channel(65_536);
    let mut config = OrchestratorConfig::default();
    config.download.max_attempts = 1;
    config.download.base_backoff = Duration::from_millis(10);
    config.download.max_backoff = Duration::from_millis(50);
    config.lock_timeout = Duration::from_millis(800);
    config.max_concurrency = 3;
    let error = InstallOrchestrator::new(manager(), FakeSidecars::failing(), config)
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions {
                progress: Some(events_tx),
                ..InstallOptions::default()
            },
        )
        .await
        .unwrap_err();
    let OrchestratorError::FilesFailed { failures, .. } = error else {
        panic!("expected FilesFailed, got {error:?}");
    };
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].target.ends_with("boom.jar"), "{failures:?}");

    let mut events = Vec::new();
    while let Ok(event) = events_rx.try_recv() {
        events.push(event);
    }
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, InstallEvent::Failed { .. }))
            .count(),
        1,
        "exactly one terminal failure: {events:?}"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, InstallEvent::FileStarted { .. }))
            .count(),
        3
    );
    assert!(!root.join("client.jar").exists());
    assert!(!root.join("ok.jar").exists());
    assert!(!root.join("boom.jar").exists());
    assert_no_transaction_leftovers(&root);
    assert!(
        part.exists(),
        "a failed transfer must keep its part when keep_resumable_parts is true"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires network access to Mojang"]
async fn real_mojang_plan_smoke() {
    // Resolving a real Mojang document keeps the planner honest about shapes
    // that hand-written fixtures miss. The full download is exercised by the
    // mock-server tests above, so this only resolves a plan and an instance
    // document instead of pulling the whole 1.8.9 asset set.
    let (_dir, root, home) = temp_root();
    let client = reqwest::Client::builder()
        .user_agent("ylmcl-orchestrator-smoke")
        .build()
        .unwrap();
    let manifest_bytes = client
        .get("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let manifest: Value = serde_json::from_slice(&manifest_bytes).unwrap();
    let url = manifest["versions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == "1.8.9")
        .expect("1.8.9 in the version manifest")["url"]
        .as_str()
        .unwrap()
        .to_string();
    let document_bytes = client.get(url).send().await.unwrap().bytes().await.unwrap();
    let document: Value = serde_json::from_slice(&document_bytes).unwrap();
    let id = document["id"].as_str().unwrap().to_string();
    let mut graph = VersionGraph::new();
    graph.insert(id.clone(), document).unwrap();

    let request = InstallRequest {
        root_id: id.clone(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(root.join("game"), home),
        instance: Default::default(),
        checksum_policy: ChecksumPolicy::AllowMavenSidecar,
        loader: LoaderSelection::Auto,
        launch: LaunchProfile::default(),
    };
    let plan = resolve_install_plan(&graph, &request).unwrap();
    assert_eq!(plan.identity.id, "1.8.9");
    assert!(!plan.libraries.is_empty());
    assert!(plan.client.sources[0].url.contains(".jar"));
    assert!(plan.asset_index.is_some());

    let instance = resolve_instance_document(&graph, &request).unwrap();
    assert!(instance.json.get("inheritsFrom").is_none());
    assert_eq!(instance.json["id"], "1.8.9");
}

// A minimal stored (uncompressed) ZIP container: enough for the native
// extractor; both header copies carry the real entry CRC.
fn stored_zip(name: &str, content: &[u8]) -> Vec<u8> {
    let size = content.len() as u32;
    let mut out = Vec::new();
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes()); // local header
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // stored
    out.extend_from_slice(&0u16.to_le_bytes()); // time
    out.extend_from_slice(&0u16.to_le_bytes()); // date
    out.extend_from_slice(&crc32fast::hash(content).to_le_bytes()); // CRC
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(content);
    let directory_offset = out.len() as u32;
    out.extend_from_slice(&0x0201_4b50u32.to_le_bytes()); // central header
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&crc32fast::hash(content).to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // local header offset
    out.extend_from_slice(name.as_bytes());
    let directory_size = (46 + name.len()) as u32;
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes()); // end of directory
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&directory_size.to_le_bytes());
    out.extend_from_slice(&directory_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_commit_restores_the_previous_natives_tree() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let archive = stored_zip("native.dll", b"new");
    server.set_body("/native", archive.clone());
    let natives_dir = home.join("cache/natives/test");
    std::fs::create_dir_all(&natives_dir).unwrap();
    std::fs::write(natives_dir.join("keep.dll"), b"old").unwrap();
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    plan.natives.push(NativePlan {
        archive: planned(
            FileRole::NativeArchive,
            TargetRoot::LibrariesDir,
            "org/example/native.jar",
            &server.url("/native"),
            &archive,
        ),
        extract_to: natives_dir.clone(),
        excludes: Vec::new(),
    });

    // A directory where the commit publishes the instance marker fails the
    // transaction after the natives swap has already replaced the old tree.
    std::fs::create_dir_all(root.join("versions/test/test.json")).unwrap();

    let error = orchestrator(FakeSidecars::failing())
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, OrchestratorError::Storage(_)), "{error:?}");
    assert_eq!(
        std::fs::read(natives_dir.join("keep.dll")).unwrap(),
        b"old",
        "a failed commit must put the previous natives tree back"
    );
    assert!(
        !natives_dir.join("native.dll").exists(),
        "the new tree must not survive a failed commit"
    );
    let state_dir = root.join(".ylmcl");
    assert!(!state_dir.join("natives-pending.json").exists());
    assert!(!home.join("cache/natives/.test.previous").exists());
    assert!(!home.join("cache/natives/.test.staged").exists());
}

struct TrackedSidecars {
    release: tokio::sync::Notify,
    released: std::sync::atomic::AtomicBool,
    calls: Mutex<Vec<String>>,
    active: Arc<AtomicUsize>,
    peak: AtomicUsize,
    fail: bool,
}
struct ActiveSidecar(Arc<AtomicUsize>);
impl Drop for ActiveSidecar {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
impl TrackedSidecars {
    fn new(fail: bool) -> Arc<Self> {
        Arc::new(Self {
            release: tokio::sync::Notify::new(),
            released: std::sync::atomic::AtomicBool::new(false),
            calls: Mutex::new(Vec::new()),
            active: Arc::new(AtomicUsize::new(0)),
            peak: AtomicUsize::new(0),
            fail,
        })
    }
    fn release(&self) {
        self.released.store(true, Ordering::SeqCst);
        self.release.notify_waiters();
    }
}
impl SidecarResolver for TrackedSidecars {
    fn resolve_sha1<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Sha1Hex, OrchestratorError>> + Send + 'a>> {
        Box::pin(async move {
            self.calls.lock().unwrap().push(url.to_owned());
            let count = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(count, Ordering::SeqCst);
            let _active = ActiveSidecar(self.active.clone());
            loop {
                let released = self.release.notified();
                if self.released.load(Ordering::SeqCst) {
                    break;
                }
                released.await;
            }
            let index: usize = url.rsplit('/').next().unwrap().parse().unwrap();
            if self.fail {
                if index == 0 {
                    return Err(OrchestratorError::InvalidSidecar {
                        url: url.into(),
                        value: "bad".into(),
                    });
                }
                std::future::pending::<()>().await;
            }
            // Force completion order to differ from declaration order.
            tokio::time::sleep(Duration::from_millis((8 - index % 8) as u64)).await;
            Ok(Sha1Hex::parse(sha1_hex(b"library")).unwrap())
        })
    }
}
fn sidecar_probe_plan(root: &Path, home: &Path, server: &MockServer) -> InstallPlan {
    server.set_body("/client", b"client");
    server.set_body("/library", b"library");
    let mut plan = base_plan(
        root,
        home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            b"client",
        ),
    );
    for index in 0..17 {
        let mut file = planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("probe-{index}.jar"),
            &server.url("/library"),
            b"library",
        );
        file.checksum = ChecksumRef::MavenSidecarSha1 {
            sidecar_url: format!("https://metadata.test/{}", index % 16),
        };
        plan.libraries.push(file);
    }
    plan
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sidecars_are_bounded_deduplicated_and_emit_in_declaration_order() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let plan = sidecar_probe_plan(&root, &home, &server);
    let resolver = TrackedSidecars::new(false);
    let events = Arc::new(Mutex::new(Vec::new()));
    let facts = events.clone();
    let orch = InstallOrchestrator::new(
        manager(),
        resolver.clone(),
        OrchestratorConfig {
            prefetch_concurrency: 0,
            ..Default::default()
        },
    );
    let install = tokio::spawn(async move {
        orch.install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions {
                facts: Some(ylmcl_orchestrator::FactSink::new(move |event| {
                    facts.lock().unwrap().push(event.clone())
                })),
                ..Default::default()
            },
        )
        .await
    });
    wait_until(|| resolver.active.load(Ordering::SeqCst) == 8).await;
    assert_eq!(resolver.calls.lock().unwrap().len(), 8);
    resolver.release();
    let outcome = install.await.unwrap().unwrap();
    assert_eq!(outcome.files_installed, 18);
    assert_eq!(resolver.active.load(Ordering::SeqCst), 0);
    assert_eq!(resolver.peak.load(Ordering::SeqCst), 8);
    assert_eq!(resolver.calls.lock().unwrap().len(), 16);
    let events = events.lock().unwrap();
    let urls: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            InstallEvent::SidecarResolved { url, .. } => Some(url.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        urls,
        (0..16)
            .map(|i| format!("https://metadata.test/{i}"))
            .collect::<Vec<_>>()
    );
    let transaction = events
        .iter()
        .position(|e| matches!(e, InstallEvent::StateChanged(InstallState::TransactionOpen)))
        .unwrap();
    assert_eq!(
        events[..transaction]
            .iter()
            .filter(|e| matches!(e, InstallEvent::SidecarResolved { .. }))
            .count(),
        16
    );
    for index in 0..17 {
        assert_eq!(
            std::fs::read(root.join(format!("libraries/probe-{index}.jar"))).unwrap(),
            b"library"
        );
    }
    assert_no_transaction_leftovers(&root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sidecar_failure_and_cancel_join_all_started_resolvers_before_returning() {
    for cancel_run in [false, true] {
        let (_dir, root, home) = temp_root();
        let server = MockServer::start().await;
        let plan = sidecar_probe_plan(&root, &home, &server);
        let resolver = TrackedSidecars::new(true);
        let events = Arc::new(Mutex::new(Vec::new()));
        let facts = events.clone();
        let cancel = CancelToken::default();
        let options = InstallOptions {
            cancel: cancel.clone(),
            facts: Some(ylmcl_orchestrator::FactSink::new(move |e| {
                facts.lock().unwrap().push(e.clone())
            })),
            ..Default::default()
        };
        let orch = InstallOrchestrator::new(
            manager(),
            resolver.clone(),
            OrchestratorConfig {
                prefetch_concurrency: 0,
                ..Default::default()
            },
        );
        let install = tokio::spawn(async move {
            orch.install(
                InstallInput {
                    plan,
                    instance: instance(),
                },
                options,
            )
            .await
        });
        wait_until(|| resolver.active.load(Ordering::SeqCst) == 8).await;
        if cancel_run {
            cancel.cancel();
        } else {
            resolver.release();
        }
        let error = tokio::time::timeout(Duration::from_secs(5), install)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        if cancel_run {
            assert!(matches!(error, OrchestratorError::Cancelled));
        } else {
            assert!(
                matches!(error,OrchestratorError::InvalidSidecar{url,..} if url.ends_with("/0"))
            );
        }
        assert_eq!(resolver.active.load(Ordering::SeqCst), 0);
        assert_eq!(resolver.calls.lock().unwrap().len(), 8);
        assert!(!events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, InstallEvent::StateChanged(InstallState::TransactionOpen))));
        assert_eq!(server.hits("/client"), 0);
        assert_no_transaction_leftovers(&root);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_attempt_checkpoint_cannot_publish_the_managed_revision() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    server.set_body("/client", b"client");
    let input = InstallInput {
        plan: base_plan(
            &root,
            &home,
            planned(
                FileRole::ClientJar,
                TargetRoot::GameDir,
                "client.jar",
                &server.url("/client"),
                b"client",
            ),
        ),
        instance: instance(),
    };
    let mut orch = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            managed_instance: Some("fixture".into()),
            ..Default::default()
        },
    );
    orch.before_managed_publication(|_| Err("fixture checkpoint denied".into()));
    let failure = orch.install(input, Default::default()).await.unwrap_err();
    assert!(
        matches!(failure, OrchestratorError::PublicationCheckpoint(_)),
        "{failure:?}"
    );
    assert!(!root.join("client.jar").exists());
    assert!(!root.join("versions/test/test.json").exists());
    assert!(ylmcl_storage::revision::read_head(&root, "fixture")
        .unwrap()
        .is_none());
    assert_no_transaction_leftovers(&root);
}

#[path = "support/execution_probe.rs"]
mod execution_probe;

mod window_fairness {
    use super::*;
    include!("support/window_fairness.rs");
}

#[path = "support/critical_path.rs"]
mod critical_path;

#[path = "support/direct_site.rs"]
mod direct_site;
