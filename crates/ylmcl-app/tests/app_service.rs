//! End-to-end tests for the shared application service.
//!
//! One local HTTP fixture serves the manifest, the version document, the asset
//! index, the client jar, one library and one asset object. Every test drives
//! the four command DTOs exactly as a shell would, so these tests cover the
//! whole pipeline the CLI used to own.

use std::collections::HashMap;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use ylmcl_app::{AppConfig, AppService, JobEvent, JobOutcome, LaunchTestHook};
use ylmcl_contract::{
    CommandError, ConcurrencyLimit, CreateInstanceRequest, ErrorCode, InstanceSummary,
    JobOutcomeDto, JobStatus, LaunchRequest, LaunchState, SessionEndReason, SessionReport,
    SessionState, StartInstallRequest, VersionSummary,
};
use ylmcl_orchestrator::InstallEvent;
use ylmcl_storage::sha1_hex;

// ---------------------------------------------------------------------------
// Fixture server
// ---------------------------------------------------------------------------

struct Route {
    status: u16,
    body: Vec<u8>,
    delay: Option<Duration>,
    body_gate: Option<HeldBody>,
}

#[derive(Clone, Default)]
struct HeldBody {
    headers_sent: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}

struct MockServer {
    payload: Arc<std::sync::atomic::AtomicU64>,
    base: String,
    routes: Arc<Mutex<HashMap<String, Route>>>,
    task: JoinHandle<()>,
}

impl MockServer {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let routes = Arc::new(Mutex::new(HashMap::new()));
        let payload = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let bytes = payload.clone();
        let task_routes = Arc::clone(&routes);
        let task = tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                let payload = bytes.clone();
                let routes = Arc::clone(&task_routes);
                tokio::spawn(async move {
                    let _ = handle(socket, payload, routes).await;
                });
            }
        });
        Self {
            payload,
            base: format!("http://{address}"),
            routes,
            task,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    fn set(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.set_status(path, 200, body);
    }

    fn set_status(&self, path: &str, status: u16, body: impl Into<Vec<u8>>) {
        self.routes.lock().unwrap().insert(
            path.to_string(),
            Route {
                status,
                body: body.into(),
                delay: None,
                body_gate: None,
            },
        );
    }

    fn set_delayed(&self, path: &str, body: impl Into<Vec<u8>>, delay: Duration) {
        self.routes.lock().unwrap().insert(
            path.to_string(),
            Route {
                status: 200,
                body: body.into(),
                delay: Some(delay),
                body_gate: None,
            },
        );
    }

    fn hold_body(&self, path: &str) -> HeldBody {
        let gate = HeldBody::default();
        self.routes
            .lock()
            .unwrap()
            .get_mut(path)
            .expect("fixture route exists")
            .body_gate = Some(gate.clone());
        gate
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle(
    mut socket: TcpStream,
    payload: Arc<std::sync::atomic::AtomicU64>,
    routes: Arc<Mutex<HashMap<String, Route>>>,
) -> std::io::Result<()> {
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
    let path = request
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();
    let route = {
        let routes = routes.lock().unwrap();
        routes.get(&path).map(|route| Route {
            status: route.status,
            body: route.body.clone(),
            delay: route.delay,
            body_gate: route.body_gate.clone(),
        })
    };
    let (status, body, delay, gate) = match route {
        Some(route) => (route.status, route.body, route.delay, route.body_gate),
        None => (404, b"not found".to_vec(), None, None),
    };
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        reason(status),
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    if let Some(delay) = delay {
        tokio::time::sleep(delay).await;
    }
    if let Some(gate) = gate {
        gate.headers_sent.notify_one();
        gate.release.notified().await;
    }
    socket.write_all(&body).await?;
    if matches!(path.as_str(), "/client" | "/lib") {
        payload.fetch_add(body.len() as u64, std::sync::atomic::Ordering::Relaxed);
    }
    socket.flush().await
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Error",
    }
}

// ---------------------------------------------------------------------------
// Fixture documents
// ---------------------------------------------------------------------------

const VERSION: &str = "1.8.9";
const CLIENT: &[u8] = b"client-jar";
const LIBRARY: &[u8] = b"library";
const OBJECT: &[u8] = b"object";

fn index_document() -> Vec<u8> {
    let hash = sha1_hex(OBJECT);
    serde_json::to_vec(&json!({
        "objects": {
            "minecraft/lang/en_us.lang": { "hash": hash, "size": OBJECT.len() }
        }
    }))
    .unwrap()
}

/// Serve a complete install tree; `client_path` names the client jar route so a
/// test can point it at a missing or slow path.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn automatic_sharing_is_future_only_and_scoped_to_one_opt_in() {
    use ylmcl_storage::deployment::observe_usage;
    let temp = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let mut cfg = config(&server);
    cfg.data_dir = Some(temp.path().join("data"));
    cfg.cache = Some(temp.path().join("cache"));
    std::fs::create_dir_all(cfg.data_dir.as_ref().unwrap()).unwrap();
    let svc = AppService::new(cfg.clone()).unwrap();
    let create = |name| {
        svc.create_instance(CreateInstanceRequest::new(name, VERSION))
            .unwrap()
    };
    let install = async |game: &InstanceSummary| {
        let job = svc.start_instance_install(&game.id).unwrap();
        assert!(matches!(
            svc.wait(&job.job_id).await.unwrap(),
            JobOutcome::Succeeded(_)
        ));
    };
    let hash = sha1_hex(OBJECT);
    let asset = |game: &InstanceSummary| {
        observe_usage(
            &game
                .game_dir
                .join(format!("assets/objects/{}/{hash}", &hash[..2])),
        )
        .unwrap()
    };
    assert!(!svc.automatic_sharing().unwrap());
    let existing = create("Existing");
    svc.set_automatic_sharing(true).unwrap();
    assert!(AppService::new(cfg.clone())
        .unwrap()
        .automatic_sharing()
        .unwrap());
    install(&existing).await;
    let a = create("A");
    install(&a).await;
    assert_eq!(asset(&existing).links, 1);
    assert_eq!(asset(&a).links, 1);
    let b = create("B");
    install(&b).await;
    assert_eq!(asset(&a).id, asset(&b).id);
    assert_eq!(asset(&a).links, 3);
    assert_eq!(asset(&existing).links, 1);
    svc.managed_sharing(ylmcl_app::SharingAction::Leave {
        instance: a.id.clone(),
    })
    .await
    .unwrap();
    let c = create("C");
    install(&c).await;
    assert_eq!(asset(&a).links, 1);
    assert_eq!(asset(&b).id, asset(&c).id);
    svc.set_automatic_sharing(false).unwrap();
    assert!(!AppService::new(cfg).unwrap().automatic_sharing().unwrap());
    let d = create("D");
    install(&d).await;
    assert_eq!(asset(&d).links, 1);
    assert_eq!(asset(&b).id, asset(&c).id);
    svc.set_automatic_sharing(true).unwrap();
    let e = create("E");
    install(&e).await;
    assert_eq!(asset(&e).links, 1);
    assert_eq!(asset(&existing).links, 1);
}

fn serve_install(server: &MockServer, client_path: &str) {
    let index = index_document();
    server.set("/index", index.clone());
    server.set(client_path, CLIENT);
    server.set("/lib", LIBRARY);
    server.set(&object_path(), OBJECT);
    let version = version_document(server, client_path, &index);
    server.set("/version.json", version);
    let manifest = manifest_document(server, VERSION);
    server.set("/manifest.json", manifest);
}

fn version_document(server: &MockServer, client_path: &str, index: &[u8]) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "id": VERSION,
        "mainClass": "net.minecraft.client.main.Main",
        "type": "release",
        "downloads": {
            "client": {
                "url": server.url(client_path),
                "sha1": sha1_hex(CLIENT),
                "size": CLIENT.len()
            }
        },
        "assetIndex": {
            "id": "5",
            "url": server.url("/index"),
            "sha1": sha1_hex(index),
            "size": index.len()
        },
        "libraries": [{
            "name": "com.example:lib:1.0",
            "downloads": {
                "artifact": {
                    "path": "com/example/lib/1.0/lib-1.0.jar",
                    "url": server.url("/lib"),
                    "sha1": sha1_hex(LIBRARY),
                    "size": LIBRARY.len()
                }
            }
        }]
    }))
    .unwrap()
}

#[tokio::test]
async fn game_quote_uses_the_real_asset_index_without_creating_a_game_or_installing_anything() {
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let temp = scratch_game_dir();
    let data = temp.path().join("data");
    let game = temp.path().join("not-created");
    let service = AppService::new(AppConfig {
        data_dir: Some(data.clone()),
        ..config(&server)
    })
    .unwrap();
    let request = || ylmcl_contract::player::PlayerRequest::GameCost {
        version: VERSION.into(),
        game_dir: game.clone(),
        components: vec![],
    };
    let result = service.player_tool(request()).await.unwrap();
    let ylmcl_contract::player::PlayerResult::Cost(quote) = result else {
        panic!("wrong result")
    };
    assert_eq!(
        quote.estimated_network_bytes,
        (CLIENT.len() + OBJECT.len() + LIBRARY.len() + index_document().len()) as u64
    );
    assert!(quote
        .preview_network_bytes
        .is_some_and(|n| n >= index_document().len() as u64));
    assert!(quote.unresolved.is_empty());
    assert!(!game.exists());

    let catalog = data.join("material-library.json");
    let malformed = b"{ unreadable donor catalog";
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(&catalog, malformed).unwrap();
    let preserved = service.player_tool(request()).await.unwrap();
    let ylmcl_contract::player::PlayerResult::Cost(preserved) = preserved else {
        panic!("wrong result")
    };
    assert_eq!(
        preserved.estimated_network_bytes,
        quote.estimated_network_bytes
    );
    assert_eq!(preserved.estimated_donor_bytes, 0);
    assert_eq!(preserved.unresolved.len(), 1);
    assert!(service
        .player_tool(ylmcl_contract::player::PlayerRequest::ListDonors)
        .await
        .is_err());
    assert_eq!(std::fs::read(catalog).unwrap(), malformed);
    assert!(!game.exists());
}

#[tokio::test]
async fn pack_quote_prices_only_the_final_client_downloads() {
    use std::io::Write;
    use ylmcl_contract::player::{PlayerRequest, PlayerResult};
    let server = MockServer::start().await;
    let dir = scratch_game_dir();
    let service = AppService::new(AppConfig {
        data_dir: Some(dir.path().join("profile")),
        ..config(&server)
    })
    .unwrap();
    let archive = dir.path().join("layers.mrpack");
    let mut pack = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    pack.start_file(ylmcl_core::MODRINTH_INDEX_ENTRY, options)
        .unwrap();
    let dl = |path, bytes: &[u8]| {
        json!({
            "path": path, "downloads": ["https://cdn.modrinth.com/data/example/file.bin"],
            "hashes": {"sha1": sha1_hex(bytes)}, "fileSize": bytes.len(),
        })
    };
    pack.write_all(&serde_json::to_vec(&json!({
        "formatVersion":1,"game":"minecraft","versionId":"1","name":"Layer quote",
        "dependencies":{"minecraft":"1.20.1"},
        "files":[dl("config/replaced.cfg", b"remote overridden"), dl("config/remote.cfg", b"on-wire")]
    })).unwrap()).unwrap();
    pack.start_file("overrides/config/replaced.cfg", options)
        .unwrap();
    pack.write_all(b"common").unwrap();
    pack.start_file("client-overrides/config/replaced.cfg", options)
        .unwrap();
    pack.write_all(b"client").unwrap();
    pack.start_file("server-overrides/config/remote.cfg", options)
        .unwrap();
    pack.write_all(b"must not shadow the client download")
        .unwrap();
    pack.finish().unwrap();
    let PlayerResult::Cost(quote) = service
        .player_tool(PlayerRequest::PackCost { archive })
        .await
        .unwrap()
    else {
        panic!("expected cost")
    };
    assert_eq!(quote.materials, 1);
    assert_eq!(quote.estimated_network_bytes, 7);
}

fn manifest_document(server: &MockServer, id: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "latest": { "release": id, "snapshot": id },
        "versions": [{
            "id": id,
            "type": "release",
            "url": server.url("/version.json"),
            "time": "2025-01-02T03:04:05+00:00",
            "releaseTime": "2025-01-01T00:00:00+00:00"
        }]
    }))
    .unwrap()
}

fn object_path() -> String {
    let hash = sha1_hex(OBJECT);
    format!("/{}/{}", &hash[..2], hash)
}

fn config(server: &MockServer) -> AppConfig {
    AppConfig {
        manifest_url: server.url("/manifest.json"),
        assets_base_url: Some(server.base.clone()),
        verify_existing: false,
        http_timeout: Duration::from_secs(10),
        event_capacity: 4096,
        ..AppConfig::default()
    }
}

fn scratch_game_dir() -> TempDir {
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/app");
    std::fs::create_dir_all(&base).expect("create the scratch root");
    tempfile::tempdir_in(&base).expect("create a scratch game dir")
}

fn request(game: &std::path::Path) -> StartInstallRequest {
    let mut request = StartInstallRequest::new(VERSION, game);
    request.concurrency = Some(ConcurrencyLimit::Fixed { level: 1 });
    request
}

async fn collect_until_finished(
    events: &mut broadcast::Receiver<JobEvent>,
    job_id: &str,
) -> (Vec<InstallEvent>, JobOutcome) {
    let mut seen = Vec::new();
    loop {
        match events.recv().await {
            Ok(JobEvent::Progress { job_id: id, event }) if id == job_id => seen.push(event),
            Ok(JobEvent::Finished {
                job_id: id,
                outcome,
            }) if id == job_id => return (seen, outcome),
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => panic!("the event stream closed"),
        }
    }
}

async fn wait_for_first_file(events: &mut broadcast::Receiver<JobEvent>, job_id: &str) {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match events.recv().await {
                Ok(JobEvent::Progress {
                    job_id: id,
                    event: InstallEvent::FileStarted { .. },
                }) if id == job_id => return,
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => panic!("the event stream closed"),
            }
        }
    })
    .await
    .expect("a file started before the timeout");
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn persisted_retry_cannot_recreate_or_replace_a_bound_target() {
    use ylmcl_app::storage_center::Area::Target;
    use ylmcl_contract::{DownloadRecipe, DownloadTaskState};
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    server.set("/lib", b"bad");
    let mut cfg = config(&server);
    cfg.data_dir = Some(dir.path().join("data"));
    let app = AppService::new(cfg.clone()).unwrap();
    let original = app.set_future_storage(Target, Some(dir.path())).unwrap();
    let task = app
        .start_download(DownloadRecipe::Install(request(std::path::Path::new(""))))
        .unwrap()
        .task_id;
    assert_eq!(
        app.wait_download(&task).await.unwrap().state,
        DownloadTaskState::Failed
    );
    let future = app.set_future_storage(Target, Some(dir.path())).unwrap();
    drop(app);
    server.set("/lib", LIBRARY);
    let saved = dir.path().join("offline");
    std::fs::rename(&original, &saved).unwrap();
    let app = AppService::new(cfg).unwrap();
    for replaced in [false, true] {
        if replaced {
            std::fs::create_dir(&original).unwrap();
        }
        assert!(app.start_install(request(&original)).is_err());
        app.retry_download(&task).unwrap();
        let result = app.wait_download(&task).await.unwrap();
        assert_eq!(result.state, DownloadTaskState::Failed);
        assert!(result.error.unwrap().message.contains("身份"));
        assert_eq!(original.exists(), replaced);
    }
    std::fs::remove_dir(&original).unwrap();
    std::fs::rename(&saved, &original).unwrap();
    app.retry_download(&task).unwrap();
    let done = app.wait_download(&task).await.unwrap();
    assert_eq!(done.state, DownloadTaskState::Succeeded, "{:?}", done.error);
    assert_eq!(
        std::fs::read(original.join("versions/1.8.9/1.8.9.jar")).unwrap(),
        CLIENT
    );
    assert_eq!(std::fs::read_dir(future).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn persisted_retry_uses_the_original_verified_cache_and_a_new_execution() {
    use ylmcl_contract::{DownloadRecipe, DownloadTaskState};
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    server.set("/lib", b"corrupt library");
    let mut cfg = config(&server);
    cfg.data_dir = Some(dir.path().join("data"));
    cfg.cache = Some(dir.path().join("cache-a"));
    let service = AppService::new(cfg.clone()).unwrap();
    let first = service
        .start_download(DownloadRecipe::Install(request(&dir.path().join("game"))))
        .unwrap();
    let failed = service.wait_download(&first.task_id).await.unwrap();
    assert_eq!(failed.state, DownloadTaskState::Failed);
    assert!(cfg
        .cache
        .as_ref()
        .unwrap()
        .join(format!("{}.blob", sha1_hex(CLIENT)))
        .is_file());
    drop(service);
    server.set("/lib", LIBRARY);
    server.set("/client", b"a second client transfer would fail");
    cfg.cache = Some(dir.path().join("cache-b"));
    let reopened = AppService::new(cfg).unwrap();
    let retry = reopened.retry_download(&first.task_id).unwrap();
    assert_ne!(retry.execution_id, first.execution_id);
    assert_eq!(retry.attempt, 2);
    let done = reopened.wait_download(&first.task_id).await.unwrap();
    assert_eq!(done.state, DownloadTaskState::Succeeded, "{:?}", done.error);
    assert_eq!(done.previous_attempts.len(), 1);
    assert_eq!(
        std::fs::read(dir.path().join("game/versions/1.8.9/1.8.9.jar")).unwrap(),
        CLIENT
    );
    assert!(!dir.path().join("cache-b").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_saves_an_interrupted_recipe_and_explicit_continue_finishes_it() {
    use ylmcl_contract::{DownloadRecipe, DownloadTaskState};
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    server.set_delayed("/client", CLIENT, Duration::from_secs(30));
    let mut cfg = config(&server);
    cfg.data_dir = Some(dir.path().join("data"));
    let service = AppService::new(cfg.clone()).unwrap();
    let first = service
        .start_download(DownloadRecipe::Install(request(&dir.path().join("game"))))
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !service
            .download_origin_activity()
            .iter()
            .any(|source| source.active_requests > 0)
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("install never entered network admission");
    tokio::time::timeout(Duration::from_secs(2), service.shutdown())
        .await
        .unwrap();
    assert_eq!(
        service.download_status(&first.task_id).unwrap().state,
        DownloadTaskState::RequiresResume
    );
    drop(service);
    server.set("/client", CLIENT);
    let reopened = AppService::new(cfg).unwrap();
    assert!(reopened.download_status(&first.task_id).unwrap().can_retry);
    reopened.retry_download(&first.task_id).unwrap();
    assert_eq!(
        reopened.wait_download(&first.task_id).await.unwrap().state,
        DownloadTaskState::Succeeded
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_full_pack_task_imports_and_installs_under_one_visible_identity() {
    use std::io::Write;
    use ylmcl_contract::{
        DownloadRecipe, DownloadTaskState, ImportModpackRequest, LocalPackDownloadRequest,
    };
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let path = dir.path().join("vanilla.mrpack");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    zip.start_file(
        "modrinth.index.json",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(serde_json::to_string(&json!({"formatVersion":1,"game":"minecraft","versionId":"fixture","name":"Fixture pack","dependencies":{"minecraft":VERSION},"files":[]})).unwrap().as_bytes()).unwrap();
    zip.finish().unwrap();
    let mut cfg = config(&server);
    cfg.data_dir = Some(dir.path().join("data"));
    let service = AppService::new(cfg.clone()).unwrap();
    let task = service
        .start_download(DownloadRecipe::ImportPack(LocalPackDownloadRequest {
            pack: ImportModpackRequest {
                update_from: None,
                keep_repair_materials: None,
                path,
                name: None,
                java: None,
            },
            installer_java: None,
        }))
        .unwrap();
    let done = service.wait_download(&task.task_id).await.unwrap();
    assert_eq!(done.state, DownloadTaskState::Succeeded, "{:?}", done.error);
    assert_eq!(service.list_downloads().tasks.len(), 1);
    let result: ylmcl_contract::PackDownloadResult =
        serde_json::from_value(done.result.unwrap()).unwrap();
    assert_eq!(result.task_id, task.task_id);
    assert!(
        service
            .instance(&result.imported.instance.id)
            .unwrap()
            .installed
    );
    drop(service);
    let reopened = AppService::new(cfg).unwrap();
    assert_eq!(
        reopened.download_status(&task.task_id).unwrap().state,
        DownloadTaskState::Succeeded
    );
    assert!(
        reopened
            .instance(&result.imported.instance.id)
            .unwrap()
            .installed
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_cancels_preparation_and_rejects_new_installs() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    server.set_delayed(
        "/manifest.json",
        manifest_document(&server, VERSION),
        Duration::from_secs(30),
    );
    let service = AppService::new(config(&server)).unwrap();
    let started = service.start_install(request(dir.path())).unwrap();
    tokio::time::timeout(Duration::from_secs(2), service.shutdown())
        .await
        .unwrap();
    assert!(matches!(
        service.wait(&started.job_id).await.unwrap(),
        JobOutcome::Cancelled
    ));
    assert!(service.start_install(request(dir.path())).is_err());
    assert!(!dir.path().join("versions").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn corrupt_version_metadata_fails_before_installing() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&manifest_document(&server, VERSION)).unwrap();
    manifest["versions"][0]["sha1"] = json!("0000000000000000000000000000000000000000");
    server.set("/manifest.json", serde_json::to_vec(&manifest).unwrap());
    let service = AppService::new(config(&server)).unwrap();
    let started = service.start_install(request(dir.path())).unwrap();
    let outcome = service.wait(&started.job_id).await.unwrap();
    let JobOutcome::Failed(error) = outcome else {
        panic!("expected checksum failure");
    };
    assert!(error.message.contains("checksum mismatch"));
    assert!(!dir.path().join("versions").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_versions_projects_the_manifest() {
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let service = AppService::new(config(&server)).expect("service starts");

    let versions = service.list_versions().await.unwrap();
    assert_eq!(
        versions.versions,
        vec![VersionSummary {
            id: VERSION.to_string(),
            kind: "release".to_string(),
            released: "2025-01-01T00:00:00+00:00".to_string(),
        }]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_successful_install_reports_a_committed_snapshot() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let service = AppService::new(config(&server)).expect("service starts");
    let mut events = service.subscribe();

    let started = service.start_install(request(dir.path())).unwrap();
    let (seen, outcome) = collect_until_finished(&mut events, &started.job_id).await;

    match outcome {
        JobOutcome::Succeeded(install) => {
            assert_eq!(install.files_installed, 4, "client, library, index, object");
            assert_eq!(install.asset_objects, 1);
        }
        other => panic!("expected a committed install, got {other:?}"),
    }
    assert!(seen
        .iter()
        .any(|event| matches!(event, InstallEvent::Planned { .. })));
    assert!(seen
        .iter()
        .any(|event| matches!(event, InstallEvent::FileStaged { .. })));

    let snapshot = service.status(&started.job_id).unwrap();
    assert_eq!(snapshot.state, JobStatus::Committed);
    assert!(snapshot.error.is_none());
    let progress = snapshot.progress.expect("progress recorded");
    assert_eq!(progress.completed, 4);
    assert_eq!(progress.total, Some(4));

    let object = dir
        .path()
        .join("assets")
        .join("objects")
        .join(&sha1_hex(OBJECT)[..2])
        .join(sha1_hex(OBJECT));
    assert_eq!(std::fs::read(object).unwrap(), OBJECT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn install_and_repair_preserve_user_files_on_a_chinese_path() {
    let base = scratch_game_dir();
    let game = base.path().join("中文 空格").join("游戏");
    let saves = game.join("saves").join("世界");
    std::fs::create_dir_all(&saves).unwrap();
    let level = saves.join("level.dat");
    std::fs::write(&level, b"level-dat").unwrap();
    let options = game.join("options.txt");
    std::fs::write(&options, b"lang:zh_CN\n").unwrap();
    let sentinel = game.join("mods").join("keep.txt");
    std::fs::create_dir_all(sentinel.parent().unwrap()).unwrap();
    std::fs::write(&sentinel, b"user-sentinel").unwrap();

    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let service = AppService::new(config(&server)).unwrap();
    let started = service.start_install(request(&game)).unwrap();
    match service.wait(&started.job_id).await.unwrap() {
        JobOutcome::Succeeded(install) => {
            assert_eq!(install.files_installed, 4, "client, library, index, object")
        }
        other => panic!("expected a committed install, got {other:?}"),
    }
    let jar = game
        .join("versions")
        .join(VERSION)
        .join(format!("{VERSION}.jar"));
    assert_eq!(std::fs::read(&jar).unwrap(), CLIENT);
    assert_eq!(std::fs::read(&level).unwrap(), b"level-dat");
    assert_eq!(std::fs::read(&options).unwrap(), b"lang:zh_CN\n");
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"user-sentinel");

    // A same-size corruption must be re-downloaded, not skipped as present.
    std::fs::write(&jar, b"corruptjar").unwrap();
    assert_eq!(std::fs::read(&jar).unwrap().len(), CLIENT.len());
    let repair = AppService::new(AppConfig {
        verify_existing: true,
        ..config(&server)
    })
    .unwrap();
    let repaired = repair.start_install(request(&game)).unwrap();
    match repair.wait(&repaired.job_id).await.unwrap() {
        JobOutcome::Succeeded(install) => assert!(
            install.files_installed >= 1,
            "the corrupted client jar must be replaced, got {install:?}"
        ),
        other => panic!("expected a repaired install, got {other:?}"),
    }
    assert_eq!(std::fs::read(&jar).unwrap(), CLIENT);
    assert_eq!(std::fs::read(&level).unwrap(), b"level-dat");
    assert_eq!(std::fs::read(&options).unwrap(), b"lang:zh_CN\n");
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"user-sentinel");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_install_reports_a_structured_error() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    // The client route answers 404, so the client jar cannot be installed.
    server.set_status("/client", 404, b"gone");
    let service = AppService::new(config(&server)).expect("service starts");
    let mut events = service.subscribe();

    let started = service.start_install(request(dir.path())).unwrap();
    let (_, outcome) = collect_until_finished(&mut events, &started.job_id).await;
    assert!(
        matches!(outcome, JobOutcome::Failed(_)),
        "expected a failed job, got {outcome:?}"
    );

    let snapshot = service.status(&started.job_id).unwrap();
    assert_eq!(snapshot.state, JobStatus::Failed);
    let error = snapshot.error.expect("a failed job carries its error");
    assert_eq!(error.code, ErrorCode::InstallFailed);
    assert!(!error.message.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancellation_is_acknowledged_before_the_job_stops() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let gate = server.hold_body("/client");
    let service = AppService::new(config(&server)).expect("service starts");
    let mut events = service.subscribe();

    let started = service.start_install(request(dir.path())).unwrap();
    // With the test's one task slot, mandatory index work must advance to
    // staging while the client body remains held, not wait behind prefetch.
    tokio::time::timeout(Duration::from_secs(10), gate.headers_sent.notified())
        .await
        .expect("client artifact request reached the loopback origin");
    wait_for_first_file(&mut events, &started.job_id).await;

    // The acknowledgement accepts the request before the held transfer ends.
    let cancel = service.cancel(&started.job_id).unwrap();
    gate.release.notify_one();
    assert!(cancel.cancelled);
    assert_eq!(cancel.job_id, started.job_id);

    let (_, outcome) = collect_until_finished(&mut events, &started.job_id).await;
    assert!(matches!(outcome, JobOutcome::Cancelled));
    assert_eq!(
        service.status(&started.job_id).unwrap().state,
        JobStatus::Cancelled
    );

    // A second cancel cannot acknowledge anything: the job is terminal.
    let again = service.cancel(&started.job_id).unwrap();
    assert!(!again.cancelled);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_start_is_rejected_while_the_first_job_runs() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/slow-client");
    server.set_delayed("/slow-client", CLIENT, Duration::from_millis(600));
    let service = AppService::new(config(&server)).expect("service starts");
    let mut events = service.subscribe();

    let first = service.start_install(request(dir.path())).unwrap();
    let error = service.start_install(request(dir.path())).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(
        error.message.contains(&first.job_id),
        "the message names the running job: {}",
        error.message
    );

    let (_, outcome) = collect_until_finished(&mut events, &first.job_id).await;
    assert!(matches!(outcome, JobOutcome::Succeeded(_)));

    // A finished job no longer blocks the next one, and the old result stays
    // queryable while the new job runs.
    let second = service.start_install(request(dir.path())).unwrap();
    assert_ne!(second.job_id, first.job_id);
    assert_eq!(
        service.status(&first.job_id).unwrap().state,
        JobStatus::Committed
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unknown_version_fails_the_job_as_an_argument_error() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let service = AppService::new(config(&server)).expect("service starts");
    let mut events = service.subscribe();

    let request = StartInstallRequest::new("9.9.9", dir.path());
    let started = service.start_install(request).unwrap();
    let (_, outcome) = collect_until_finished(&mut events, &started.job_id).await;

    match outcome {
        JobOutcome::Failed(error) => {
            assert_eq!(error.code, ErrorCode::InvalidArgument);
            assert!(error.message.contains(VERSION) || error.message.contains("9.9.9"));
        }
        other => panic!("expected an argument error, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn status_rejects_an_unknown_job() {
    let server = MockServer::start().await;
    let service = AppService::new(config(&server)).expect("service starts");
    let error = service.status("job-does-not-exist").unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error,
        CommandError::invalid_argument("unknown job: job-does-not-exist")
    );
    assert_eq!(
        service.cancel("job-does-not-exist").unwrap_err().code,
        ErrorCode::InvalidArgument
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changing_the_launcher_default_during_install_keeps_the_plan_layout() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    server.set_delayed("/client", CLIENT, Duration::from_millis(500));
    let mut config = config(&server);
    config.data_dir = Some(dir.path().join("launcher"));
    let service = AppService::new(config).unwrap();
    let instance = service
        .create_instance(CreateInstanceRequest::new("Layout", VERSION))
        .unwrap();
    let mut events = service.subscribe();
    let started = service.start_instance_install(&instance.id).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let JobEvent::Progress {
                job_id,
                event:
                    InstallEvent::FileStarted {
                        role: ylmcl_core::FileRole::ClientJar,
                        ..
                    },
            } = events.recv().await.unwrap()
            {
                if job_id == started.job_id {
                    break;
                }
            }
        }
    })
    .await
    .expect("the prepared plan started its client transfer");
    service
        .set_launcher_isolation_policy(ylmcl_contract::SetLauncherIsolationRequest {
            policy: ylmcl_core::IsolationPolicy::All,
        })
        .unwrap();
    assert!(matches!(
        service.wait(&started.job_id).await.unwrap(),
        JobOutcome::Succeeded(_)
    ));
    let recorded = service.instance(&instance.id).unwrap();
    assert_eq!(recorded.effective_isolation, Some(false));
    assert_eq!(
        service
            .instance_directories(&instance.id)
            .unwrap()
            .writable_dir,
        recorded.game_dir
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_empty_request_is_rejected_before_a_job_is_created() {
    let server = MockServer::start().await;
    let service = AppService::new(config(&server)).expect("service starts");
    let dir = scratch_game_dir();

    let empty_version = StartInstallRequest::new("  ", dir.path());
    let error = service.start_install(empty_version).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(error.message.contains("version"));

    let mut zero = request(dir.path());
    zero.concurrency = Some(ConcurrencyLimit::Fixed { level: 0 });
    let error = service.start_install(zero).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(error.message.contains("concurrency"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_panicking_pipeline_still_reaches_one_failed_terminal_state() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let mut app_config = config(&server);
    app_config.test_panic = Some("injected pipeline panic".to_string());
    let service = AppService::new(app_config).expect("service starts");
    let mut events = service.subscribe();

    let started = service.start_install(request(dir.path())).unwrap();
    let (seen, outcome) = collect_until_finished(&mut events, &started.job_id).await;
    assert!(
        seen.is_empty(),
        "the panic comes before any progress: {seen:?}"
    );
    match &outcome {
        JobOutcome::Failed(error) => {
            assert_eq!(error.code, ErrorCode::InstallFailed);
            assert!(
                error.message.contains("internal error"),
                "the panic is reported as an internal error: {}",
                error.message
            );
        }
        other => panic!("a panicking pipeline must fail, got {other:?}"),
    }

    // Status and wait agree with the event: the job is terminal, not Running.
    let snapshot = service.status(&started.job_id).unwrap();
    assert_eq!(snapshot.state, JobStatus::Failed);
    assert!(snapshot.error.is_some());
    assert!(matches!(
        service.wait(&started.job_id).await.unwrap(),
        JobOutcome::Failed(_)
    ));

    // Exactly one terminal: nothing follows it on the stream.
    let extra = tokio::time::timeout(Duration::from_millis(300), events.recv()).await;
    assert!(
        extra.is_err(),
        "the job emitted an event after its terminal one"
    );
    // The panic happened before any install work, so nothing was written.
    assert!(!dir.path().join("versions").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancel_while_metadata_is_in_flight_stops_before_the_timeout() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    // The manifest answers far beyond the cancel: a cancelled job must not
    // sit through the 60 s client timeout waiting for it.
    server.set_delayed(
        "/manifest.json",
        manifest_document(&server, VERSION),
        Duration::from_secs(30),
    );
    let service = AppService::new(config(&server)).expect("service starts");
    let mut events = service.subscribe();

    let started = service.start_install(request(dir.path())).unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    let cancel = service.cancel(&started.job_id).unwrap();
    assert!(cancel.cancelled);

    let (seen, outcome) = tokio::time::timeout(
        Duration::from_secs(5),
        collect_until_finished(&mut events, &started.job_id),
    )
    .await
    .expect("a cancelled preparation must not wait out the http timeout");
    assert!(matches!(outcome, JobOutcome::Cancelled), "got {outcome:?}");
    assert!(seen.is_empty(), "nothing was installed: {seen:?}");
    assert_eq!(
        service.status(&started.job_id).unwrap().state,
        JobStatus::Cancelled
    );
    // Cancelled during metadata means no transaction was ever opened.
    assert!(!dir.path().join(".ylmcl").exists());
    assert!(!dir.path().join("versions").exists());
}

#[tokio::test]
async fn a_slow_subscriber_sees_lag_instead_of_silent_loss() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    // A deliberately tiny ring buffer, so a subscriber that reads nothing
    // during the install must fall behind.
    let mut tight = config(&server);
    tight.event_capacity = 4;
    let service = AppService::new(tight).expect("service starts");
    let mut events = service.subscribe();

    let started = service.start_install(request(dir.path())).unwrap();
    // Read nothing until the job is over: this is exactly what a stalled shell
    // does, and the terminal state must still be reachable afterwards.
    let outcome = service.wait(&started.job_id).await.expect("wait answers");
    assert!(matches!(outcome, JobOutcome::Succeeded(_)));

    let mut lagged = 0u64;
    let mut finished = false;
    for _ in 0..64 {
        match events.try_recv() {
            Ok(JobEvent::Finished { job_id, .. }) if job_id == started.job_id => {
                finished = true;
                break;
            }
            Ok(_) => {}
            Err(broadcast::error::TryRecvError::Lagged(missed)) => lagged += missed,
            Err(broadcast::error::TryRecvError::Empty) => break,
            Err(broadcast::error::TryRecvError::Closed) => break,
        }
    }
    assert!(
        lagged > 0,
        "a subscriber that never read must be told it missed events"
    );
    assert!(
        finished,
        "the terminal event must still be delivered inside the bounded buffer"
    );
    assert_eq!(
        service.status(&started.job_id).unwrap().state,
        JobStatus::Committed
    );
}
/// A shell that attaches after the fact needs no replay: the snapshot alone
/// answers the terminal outcome, the failed files and the reason.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_job_answers_its_terminal_facts_without_any_subscriber() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let service = AppService::new(config(&server)).expect("service starts");

    // Deliberately no `subscribe`: this shell only polls.
    let started = service.start_install(request(dir.path())).unwrap();
    let outcome = service.wait(&started.job_id).await.expect("wait answers");
    assert!(matches!(outcome, JobOutcome::Succeeded(_)));

    let snapshot = service.status(&started.job_id).unwrap();
    assert_eq!(snapshot.state, JobStatus::Committed);
    match snapshot.outcome.expect("a terminal outcome") {
        JobOutcomeDto::Succeeded { outcome } => {
            assert_eq!(
                outcome["files_installed"], 4,
                "client, library, index, object"
            );
            assert_eq!(outcome["asset_objects"], 1);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(snapshot.failed_files.is_empty());
    assert_eq!(snapshot.failed_files_dropped, 0);
    assert!(snapshot.reason.is_none(), "a commit needs no explanation");

    // The late subscriber gets no history: the snapshot already answered, and
    // the stream is future work only.
    let mut late = service.subscribe();
    assert!(matches!(
        late.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    ));
}

#[cfg(feature = "pack-fixture")]
mod recovery {
    use super::*;
    use std::sync::atomic::Ordering;
    use tokio::time::{sleep, timeout};
    use ylmcl_contract::{
        DownloadAction, DownloadRecipe, DownloadTaskSnapshot, DownloadTaskState as State,
        UrlDownloadRequest,
    };

    async fn waiting(app: &AppService, id: &str) -> DownloadTaskSnapshot {
        timeout(Duration::from_secs(10), async {
            loop {
                let status = app.download_status(id).unwrap();
                assert_eq!(status.state, State::Running, "{status:?}");
                if status.phase == "waiting_network" {
                    assert!(status.can_pause && status.can_cancel && !status.can_retry);
                    assert!(status
                        .control_reason
                        .as_deref()
                        .unwrap()
                        .contains("自动重试"));
                    return status;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the wait should be visible and controllable")
    }

    #[tokio::test]
    async fn required_metadata_and_game_files_resume_in_the_same_install() {
        for route in ["/version.json", "/client"] {
            let dir = scratch_game_dir();
            let server = MockServer::start().await;
            serve_install(&server, "/client");
            server.set_status(route, 503, b"down");
            let app = AppService::new(AppConfig {
                data_dir: Some(dir.path().join("profile")),
                ..config(&server)
            })
            .unwrap();
            let game = dir.path().join("game");
            let start = app.start_install(request(&game)).unwrap();
            let live = waiting(&app, &start.job_id).await;
            assert!(live.execution.failed_files.is_empty());
            assert!(!game
                .join("versions")
                .join(VERSION)
                .join(format!("{VERSION}.jar"))
                .exists());
            serve_install(&server, "/client");
            assert!(app
                .retry_waiting_download(&live.task_id, &live.execution_id)
                .unwrap());
            let outcome = timeout(Duration::from_secs(5), app.wait(&start.job_id))
                .await
                .unwrap()
                .unwrap();
            assert!(matches!(outcome, JobOutcome::Succeeded(_)), "{outcome:?}");
            assert_eq!(
                std::fs::read(
                    game.join("versions")
                        .join(VERSION)
                        .join(format!("{VERSION}.jar"))
                )
                .unwrap(),
                CLIENT
            );
        }
    }

    #[tokio::test]
    async fn outage_shares_one_probe_respects_pause_and_allows_other_work() {
        let root = scratch_game_dir();
        let server = MockServer::start().await;
        let other = MockServer::start().await;
        let app = AppService::new(AppConfig {
            data_dir: Some(root.path().join("profile")),
            ..config(&server)
        })
        .unwrap();
        let output = root.path().join("files");
        std::fs::create_dir(&output).unwrap();
        let start = |s: &MockServer, path: &str| {
            app.start_download(DownloadRecipe::Url(UrlDownloadRequest {
                url: Some(s.url(path)),
                directory: output.clone(),
                sha1: Some(sha1_hex(CLIENT)),
            }))
            .unwrap()
        };
        let finish = |t: &DownloadTaskSnapshot| {
            let id = t.task_id.clone();
            let app = &app;
            async move {
                timeout(Duration::from_secs(4), app.wait_download(&id))
                    .await
                    .unwrap()
                    .unwrap()
            }
        };
        for path in ["/client", "/lib"] {
            server.set_status(path, 503, b"x");
        }
        let first = start(&server, "/client");
        let second = start(&server, "/lib");
        waiting(&app, &first.task_id).await;
        waiting(&app, &second.task_id).await;
        assert!(app
            .retry_waiting_download(&first.task_id, "wrong-execution")
            .is_err());
        let before = server.payload.load(Ordering::Relaxed);
        other.set("/healthy", CLIENT);
        assert_eq!(
            finish(&start(&other, "/healthy")).await.state,
            State::Succeeded
        );
        other.set("/corrupt", b"wrong");
        for path in ["/missing", "/corrupt"] {
            assert_eq!(finish(&start(&other, path)).await.state, State::Failed);
        }
        assert_eq!(server.payload.load(Ordering::Relaxed), before);
        AppService::network_changed();
        timeout(Duration::from_secs(2), async {
            while server.payload.load(Ordering::Relaxed) == before {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        // Even after the two-second minimum interval, the other waiter
        // cannot reuse the same connectivity event to issue a second probe.
        sleep(Duration::from_millis(2200)).await;
        assert_eq!(server.payload.load(Ordering::Relaxed), before + 1);
        waiting(&app, &first.task_id).await;
        waiting(&app, &second.task_id).await;
        assert!(app
            .control_download(&first.task_id, DownloadAction::Pause)
            .unwrap());
        assert!(!app
            .retry_waiting_download(&first.task_id, &first.execution_id)
            .unwrap());
        server.set("/lib", CLIENT);
        server.set("/client", CLIENT);
        AppService::network_changed();
        let result = finish(&second).await;
        assert_eq!(result.state, State::Succeeded, "{result:?}");
        assert_eq!(result.execution_id, second.execution_id);
        assert_eq!(
            app.download_status(&first.task_id).unwrap().state,
            State::Paused
        );
        assert_eq!(
            server.payload.load(Ordering::Relaxed),
            before + 1 + CLIENT.len() as u64
        );
        assert!(app
            .control_download(&first.task_id, DownloadAction::Cancel)
            .unwrap());
        assert_eq!(finish(&first).await.state, State::Cancelled);
        assert!(!output.join("client").exists());
        server.set_status("/closing", 503, b"offline");
        let closing = start(&server, "/closing");
        waiting(&app, &closing.task_id).await;
        timeout(Duration::from_secs(3), app.shutdown())
            .await
            .unwrap();
        assert_eq!(
            app.download_status(&closing.task_id).unwrap().state,
            State::RequiresResume
        );
    }
}

/// A failed job names what failed and why, and the reason is the same text
/// the terminal error carries: two fields, one fact.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_job_names_its_files_and_its_reason() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    // The client jar answers 404, so exactly one file fails while the rest
    // of the plan could still be installed.
    server.set_status("/client", 404, b"gone");
    let service = AppService::new(config(&server)).expect("service starts");

    let started = service.start_install(request(dir.path())).unwrap();
    let outcome = service.wait(&started.job_id).await.expect("wait answers");
    assert!(matches!(outcome, JobOutcome::Failed(_)), "got {outcome:?}");

    let snapshot = service.status(&started.job_id).unwrap();
    assert_eq!(snapshot.state, JobStatus::Failed);
    let error = snapshot
        .error
        .clone()
        .expect("a failed job carries its error");
    assert_eq!(
        snapshot.outcome,
        Some(JobOutcomeDto::Failed {
            error: error.clone()
        }),
        "the snapshot and the stream must carry the same terminal object"
    );
    assert_eq!(
        snapshot.failed_files.len(),
        1,
        "{:?}",
        snapshot.failed_files
    );
    let failed = &snapshot.failed_files[0];
    assert!(
        failed.path.contains("versions") && failed.path.ends_with(".jar"),
        "unexpected failed path: {}",
        failed.path
    );
    assert!(!failed.message.is_empty());
    assert_eq!(snapshot.failed_files_dropped, 0);
    assert_eq!(
        snapshot.reason.as_deref(),
        Some(error.message.as_str()),
        "the reason is the failure message, not a second summary"
    );
}

/// Cancellation is reported by the snapshot too, and a job that already
/// stopped cannot be cancelled again: the recorded outcome wins.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancelled_job_says_who_stopped_it() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    server.set_delayed(
        "/manifest.json",
        manifest_document(&server, VERSION),
        Duration::from_secs(30),
    );
    let service = AppService::new(config(&server)).expect("service starts");

    let started = service.start_install(request(dir.path())).unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(service.cancel(&started.job_id).unwrap().cancelled);

    let outcome = tokio::time::timeout(Duration::from_secs(5), service.wait(&started.job_id))
        .await
        .expect("a cancelled preparation must not wait out the http timeout")
        .expect("wait answers");
    assert!(matches!(outcome, JobOutcome::Cancelled), "got {outcome:?}");

    let snapshot = service.status(&started.job_id).unwrap();
    assert_eq!(snapshot.state, JobStatus::Cancelled);
    assert_eq!(snapshot.outcome, Some(JobOutcomeDto::Cancelled));
    assert_eq!(snapshot.reason.as_deref(), Some("cancelled by request"));
    assert!(snapshot.failed_files.is_empty(), "nothing was attempted");
    assert!(
        !service.cancel(&started.job_id).unwrap().cancelled,
        "a finished job cannot be cancelled a second time"
    );
    assert_eq!(
        service.status(&started.job_id).unwrap(),
        snapshot,
        "the snapshot is stable after the job stopped"
    );
}

/// The second subscriber attaches while the job runs and the first
/// disconnects; the newcomer still reaches the terminal event and the
/// snapshot agrees with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_subscriber_joins_a_running_job_and_reaches_the_terminal_event() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    // Slow one library down, so there is a window to attach in.
    server.set_delayed("/lib", LIBRARY, Duration::from_millis(600));
    let service = AppService::new(config(&server)).expect("service starts");
    let mut first = service.subscribe();

    let started = service.start_install(request(dir.path())).unwrap();
    wait_for_first_file(&mut first, &started.job_id).await;

    let mut second = service.subscribe();
    drop(first);

    let running = service.status(&started.job_id).unwrap();
    assert_eq!(running.state, JobStatus::Running);
    assert!(running.outcome.is_none(), "no outcome before the job ends");
    assert!(running.reason.is_none(), "no reason before the job ends");

    let (seen, outcome) = collect_until_finished(&mut second, &started.job_id).await;
    assert!(matches!(outcome, JobOutcome::Succeeded(_)));
    assert!(
        !seen.is_empty(),
        "the shell that attached mid-job sees the remaining work"
    );

    let terminal = service.status(&started.job_id).unwrap();
    assert_eq!(terminal.state, JobStatus::Committed);
    assert!(matches!(
        terminal.outcome,
        Some(JobOutcomeDto::Succeeded { .. })
    ));
}

/// A shell that reconnects after the job ended gets no replayed terminal
/// message from the stream; it reads the same fact from the snapshot. One job,
/// one terminal notification, one authoritative answer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reconnect_after_the_end_reads_the_terminal_fact_from_the_snapshot() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let service = AppService::new(config(&server)).expect("service starts");

    let started = service.start_install(request(dir.path())).unwrap();
    let (_, outcome) = {
        let mut events = service.subscribe();
        collect_until_finished(&mut events, &started.job_id).await
    };
    assert!(matches!(outcome, JobOutcome::Succeeded(_)));

    let mut late = service.subscribe();
    assert!(
        matches!(late.try_recv(), Err(broadcast::error::TryRecvError::Empty)),
        "the stream must not replay the terminal message to a new subscriber"
    );

    let snapshot = service.status(&started.job_id).unwrap();
    assert_eq!(snapshot.state, JobStatus::Committed);
    assert!(matches!(
        snapshot.outcome,
        Some(JobOutcomeDto::Succeeded { .. })
    ));
    assert!(
        snapshot.reason.is_none(),
        "a committed job has nothing to explain"
    );
    assert!(snapshot.failed_files.is_empty());
    assert!(
        !service.cancel(&started.job_id).unwrap().cancelled,
        "cancelling after the commit must not rewrite the terminal state"
    );
    assert_eq!(
        service.status(&started.job_id).unwrap(),
        snapshot,
        "the snapshot stays the same after a late cancel"
    );
}

// ---------------------------------------------------------------------------
// Instances and owned runtime sessions
// ---------------------------------------------------------------------------

fn instance_config(
    server: &MockServer,
    data_dir: &std::path::Path,
    long_run: bool,
    verify_existing: bool,
) -> AppConfig {
    AppConfig {
        manifest_url: server.url("/manifest.json"),
        assets_base_url: Some(server.base.clone()),
        verify_existing,
        http_timeout: Duration::from_secs(10),
        event_capacity: 4096,
        data_dir: Some(data_dir.to_path_buf()),
        launch_test_hook: if long_run {
            Some(long_run_hook())
        } else {
            None
        },
        ..AppConfig::default()
    }
}

fn long_run_hook() -> LaunchTestHook {
    if cfg!(windows) {
        LaunchTestHook {
            program: std::path::PathBuf::from(
                std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string()),
            ),
            args: vec![
                "/c".to_string(),
                "ping".to_string(),
                "-n".to_string(),
                "4".to_string(),
                "127.0.0.1".to_string(),
            ],
        }
    } else {
        LaunchTestHook {
            program: std::path::PathBuf::from("/bin/sh"),
            args: vec!["-c".to_string(), "sleep 3".to_string()],
        }
    }
}

fn write_installed_marker(service: &AppService, instance_id: &str) {
    let summary = service.instance(instance_id).expect("instance exists");
    let version = summary.game_version().expect("game version").to_string();
    let dir = summary.game_dir.join("versions").join(&version);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{version}.json")),
        serde_json::to_vec(&json!({
            "id": version,
            "mainClass": "net.minecraft.client.main.Main",
            "assets": "legacy",
            "type": "release"
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join(format!("{version}.jar")), b"client").unwrap();
}

async fn wait_for_settled_exit(
    service: &AppService,
    instance_id: &str,
    session_id: &str,
) -> SessionReport {
    for _ in 0..120 {
        let response = service
            .list_instance_sessions(instance_id)
            .expect("list sessions");
        // Process observation can say Exited before the monitor publishes the
        // exit receipt and gives up the game lock. The next operation needs both.
        if let Some(session) = response.sessions.into_iter().find(|s| {
            s.session_id == session_id
                && s.state == SessionState::Exited
                && s.ended_unix_ms.is_some()
                && !s.owned_by_this_process
        }) {
            return session;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("session {session_id} never recorded its exit and released ownership");
}

fn finished_pid() -> u32 {
    let mut command = if cfg!(windows) {
        let mut command =
            Command::new(std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string()));
        command.args(["/c", "exit", "0"]);
        command
    } else {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "exit 0"]);
        command
    };
    let mut child = command.spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    pid
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn install_and_run_on_the_same_instance_are_mutually_exclusive() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/slow-client");
    server.set_delayed("/slow-client", CLIENT, Duration::from_millis(800));
    let service =
        AppService::new(instance_config(&server, dir.path(), true, false)).expect("service");
    let instance = service
        .create_instance(CreateInstanceRequest::new("mutex", VERSION))
        .expect("create instance");
    write_installed_marker(&service, &instance.id);

    let run = service
        .launch(LaunchRequest::for_instance(&instance.id))
        .await
        .expect("launch the instance");
    assert_eq!(run.state, LaunchState::ProcessStarted);
    let session_id = run.session_id.clone().expect("a session id");
    let install_error = service
        .start_instance_install(&instance.id)
        .expect_err("an install must not start while the instance runs");
    assert_eq!(install_error.code, ErrorCode::InvalidArgument);
    assert!(
        install_error.message.contains(&session_id),
        "the conflict names the session: {}",
        install_error.message
    );
    // The legacy entry point must reach the same scope for the same game tree.
    let legacy_install = StartInstallRequest::new(VERSION, &instance.game_dir);
    let legacy_error = service
        .start_install(legacy_install)
        .expect_err("a legacy install of the same game tree must conflict");
    assert!(
        legacy_error.message.contains(&session_id) || legacy_error.message.contains("busy"),
        "the legacy entry sees the same session: {}",
        legacy_error.message
    );

    let ended = wait_for_settled_exit(&service, &instance.id, &session_id).await;
    assert_eq!(ended.session_id, session_id);
    assert!(
        ended.exit_code.is_some(),
        "a natural exit records the child's code, even when the helper process returns non-zero"
    );

    let started = service
        .start_instance_install(&instance.id)
        .expect("install after the session ends");
    let launch_error = service
        .launch(LaunchRequest::for_instance(&instance.id))
        .await
        .expect_err("a launch must not start while the instance installs");
    assert_eq!(launch_error.code, ErrorCode::InvalidArgument);
    assert!(
        launch_error.message.contains(&started.job_id),
        "the conflict names the install job: {}",
        launch_error.message
    );
    let legacy_launch = LaunchRequest::new(VERSION, instance.game_dir.clone());
    let legacy_launch_error = service
        .launch(legacy_launch)
        .await
        .expect_err("a legacy launch of the same game tree must conflict");
    assert!(
        legacy_launch_error.message.contains(&started.job_id)
            || legacy_launch_error.message.contains("busy"),
        "the legacy launch sees the same install: {}",
        legacy_launch_error.message
    );
    assert!(service.cancel(&started.job_id).unwrap().cancelled);
    assert!(matches!(
        service.wait(&started.job_id).await.unwrap(),
        JobOutcome::Cancelled
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restarted_service_reports_the_previous_session_as_lost() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    let service =
        AppService::new(instance_config(&server, dir.path(), false, false)).expect("service");
    let instance = service
        .create_instance(CreateInstanceRequest::new("restart", VERSION))
        .expect("create instance");
    let sessions = instance
        .game_dir
        .join(".ylmcl")
        .join("runtime")
        .join("sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    let pid = finished_pid();
    let record = json!({
        "schema_version": 1,
        "session_id": "s-previous",
        "instance_id": instance.id,
        "pid": pid,
        "owner_pid": pid,
        "state": "started",
        "started_unix_ms": 1,
        "log_path": "logs/s-previous.log"
    });
    std::fs::write(
        sessions.join("s-previous.json"),
        serde_json::to_vec_pretty(&record).unwrap(),
    )
    .unwrap();

    let restarted =
        AppService::new(instance_config(&server, dir.path(), false, false)).expect("service");
    let response = restarted
        .list_instance_sessions(&instance.id)
        .expect("list sessions after restart");
    assert!(response.issues.is_empty(), "{:?}", response.issues);
    let report = response.sessions.first().expect("the record survives");
    assert_eq!(report.state, SessionState::Lost);
    assert_eq!(report.reason, Some(SessionEndReason::LauncherLost));
    assert_eq!(report.process_alive, Some(false));
    assert_eq!(report.exit_code, None);
    assert!(!report.owned_by_this_process);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropping_the_waiting_caller_does_not_stop_or_lose_the_started_game() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let service = std::sync::Arc::new(
        AppService::new(instance_config(&server, dir.path(), true, false)).unwrap(),
    );
    let instance = service
        .create_instance(CreateInstanceRequest::new("detach waiter", VERSION))
        .unwrap();
    let install = service.start_instance_install(&instance.id).unwrap();
    let outcome = service.wait(&install.job_id).await.unwrap();
    assert!(matches!(outcome, JobOutcome::Succeeded(_)), "{outcome:?}");

    let set_pre_launch = |command| {
        service
            .set_version_settings(ylmcl_contract::SetVersionSettingsRequest {
                instance_id: instance.id.clone(),
                settings: ylmcl_contract::VersionSettingsOverrides {
                    pre_launch_command: command,
                    pre_launch_wait: Some(true),
                    ..Default::default()
                },
            })
            .unwrap();
    };
    set_pre_launch(Some(
        if cfg!(windows) { "exit /b 7" } else { "exit 7" }.into(),
    ));
    let error = service
        .launch(LaunchRequest::for_instance(&instance.id))
        .await
        .unwrap_err();
    assert!(
        error.message.contains("pre-launch command failed"),
        "{error}"
    );
    assert!(service
        .list_instance_sessions(&instance.id)
        .unwrap()
        .sessions
        .is_empty());
    set_pre_launch(None);

    let mut request = LaunchRequest::for_instance(&instance.id);
    request.wait = true;
    let (settled, finished) = tokio::sync::oneshot::channel();
    let waiting = tokio::spawn({
        let service = service.clone();
        async move {
            service
                .launch_desktop_observed(request, false, None, Some(settled), &|_| {})
                .await
        }
    });
    let running = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let sessions = service
                .list_instance_sessions(&instance.id)
                .unwrap()
                .sessions;
            if let Some(session) = sessions
                .into_iter()
                .find(|s| s.state == SessionState::Started && s.process_alive == Some(true))
            {
                break session;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    waiting.abort();
    assert!(waiting.await.unwrap_err().is_cancelled());
    let error = service.start_instance_install(&instance.id).unwrap_err();
    assert!(error.message.contains(&running.session_id), "{error}");
    tokio::time::timeout(Duration::from_secs(10), finished)
        .await
        .unwrap()
        .unwrap();
    let ended = wait_for_settled_exit(&service, &instance.id, &running.session_id).await;
    assert_eq!(ended.pid, running.pid);
    assert_eq!(ended.reason, Some(SessionEndReason::NaturalExit));
    let job = service.start_instance_install(&instance.id).unwrap();
    let outcome = service.wait(&job.job_id).await.unwrap();
    assert!(matches!(outcome, JobOutcome::Succeeded(_)), "{outcome:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_instance_install_records_its_revision_and_the_second_run_skips() {
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let service =
        AppService::new(instance_config(&server, dir.path(), false, true)).expect("service");
    let instance = service
        .create_instance(CreateInstanceRequest::new("twice", VERSION))
        .expect("create instance");

    let first = service
        .start_instance_install(&instance.id)
        .expect("first install starts");
    let first_outcome = service.wait(&first.job_id).await.expect("first outcome");
    match first_outcome {
        JobOutcome::Succeeded(outcome) => {
            assert_eq!(outcome.files_installed, 4);
        }
        other => panic!("expected a committed install, got {other:?}"),
    }
    let after_first = service.instance(&instance.id).unwrap();
    assert!(after_first.installed);
    assert_eq!(after_first.install_revision, 1);
    let registry_file = dir
        .path()
        .join("instances")
        .join(&instance.id)
        .join("instance.json");
    let first_projection = std::fs::read(&registry_file).unwrap();

    let second = service
        .start_instance_install(&instance.id)
        .expect("second install starts");
    let second_outcome = service.wait(&second.job_id).await.expect("second outcome");
    match second_outcome {
        JobOutcome::Succeeded(outcome) => {
            assert_eq!(outcome.files_installed, 0);
            assert_eq!(outcome.files_skipped, 4);
        }
        other => panic!("expected a skipped second install, got {other:?}"),
    }
    let after_second = service.instance(&instance.id).unwrap();
    assert_eq!(after_second.install_revision, 2);
    assert_eq!(after_second.game_version(), Some(VERSION));
    // Simulate a registry volume that returned with only the previous projection.
    std::fs::write(&registry_file, first_projection).unwrap();
    let marker = after_second
        .game_dir
        .join("versions")
        .join(VERSION)
        .join(format!("{VERSION}.json"));
    let marker_time = std::fs::metadata(&marker).unwrap().modified().unwrap();
    let reopened = AppService::new(instance_config(&server, dir.path(), false, true)).unwrap();
    for _ in 0..2 {
        let list = reopened.open_instances().await.unwrap();
        assert!(list.issues.is_empty(), "{:?}", list.issues);
        assert_eq!(list.instances[0].install_revision, 2);
        assert_eq!(reopened.instance(&instance.id).unwrap().install_revision, 2);
        assert_eq!(
            std::fs::metadata(&marker).unwrap().modified().unwrap(),
            marker_time
        );
    }
}

#[tokio::test]
async fn editing_runtime_configuration_preserves_identity_and_reopens() {
    let temp = scratch_game_dir();
    let config = AppConfig {
        data_dir: Some(temp.path().to_path_buf()),
        ..Default::default()
    };
    let service = AppService::new(config.clone()).unwrap();
    let original = service
        .create_instance(CreateInstanceRequest::new("Test", "1.20.1"))
        .unwrap();
    service
        .set_version_settings(ylmcl_contract::SetVersionSettingsRequest {
            instance_id: original.id.clone(),
            settings: ylmcl_contract::VersionSettingsOverrides {
                java: ylmcl_contract::JavaSelection::Path {
                    path: "C:/JDK/bin/java.exe".into(),
                },
                memory: Some(ylmcl_contract::MemorySetting::Fixed { megabytes: 2048 }),
                ..Default::default()
            },
        })
        .unwrap();
    let changed = service
        .update_instance_config(ylmcl_contract::UpdateInstanceConfigRequest {
            instance_id: original.id.clone(),
            player_name: "M1Player".into(),
        })
        .unwrap();
    assert_eq!(changed.id, original.id);
    assert_eq!(changed.game_dir, original.game_dir);
    assert_eq!(changed.identity.name, "M1Player");
    assert_ne!(changed.identity.uuid, original.identity.uuid);
    let reopened = AppService::new(config)
        .unwrap()
        .instance(&original.id)
        .unwrap();
    assert_eq!(reopened.identity, changed.identity);
    assert_eq!(reopened.java, changed.java);
    assert_eq!(reopened.memory_mb, Some(2048));
    assert!(reopened.java.is_some());
}

// ---------------------------------------------------------------------------
// Defaults are one atomic group; unrelated selection and per-instance overrides survive edits.
#[test]
fn startup_defaults_survive_restart_without_materializing_inheritance() {
    use ylmcl_contract::{
        GameWindow, LaunchDefaults, MemorySetting, SetVersionSettingsRequest,
        VersionSettingsOverrides,
    };
    let temp = scratch_game_dir();
    let config = AppConfig {
        data_dir: Some(temp.path().to_owned()),
        ..Default::default()
    };
    let service = AppService::new(config.clone()).unwrap();
    let first = service
        .create_instance(CreateInstanceRequest::new("follow", "1.20.1"))
        .unwrap();
    let second = service
        .create_instance(CreateInstanceRequest::new("fixed", "1.20.1"))
        .unwrap();
    let baseline = service.launch_defaults().unwrap();
    let defaults = LaunchDefaults {
        memory: Some(MemorySetting::Fixed { megabytes: 6144 }),
        window: GameWindow::Fullscreen,
        ..Default::default()
    };
    service
        .save_launch_defaults(defaults.clone(), baseline.clone())
        .unwrap();
    assert!(service
        .save_launch_defaults(baseline.clone(), baseline)
        .is_err());
    let second_override = VersionSettingsOverrides {
        memory: Some(MemorySetting::Fixed { megabytes: 3072 }),
        ..Default::default()
    };
    service
        .set_version_settings(SetVersionSettingsRequest {
            instance_id: second.id.clone(),
            settings: second_override,
        })
        .unwrap();
    drop(service);
    let reopened = AppService::new(config).unwrap();
    assert_eq!(reopened.launch_defaults().unwrap(), defaults);
    assert_eq!(
        reopened
            .version_memory_preview(&first.id, None)
            .unwrap()
            .allocated_mb,
        6144
    );
    assert_eq!(
        reopened
            .version_memory_preview(&second.id, None)
            .unwrap()
            .allocated_mb,
        3072
    );
    assert_eq!(
        reopened
            .version_memory_preview(&second.id, Some(MemorySetting::FollowGlobal))
            .unwrap()
            .allocated_mb,
        6144
    );
    let invalid = LaunchDefaults {
        window: GameWindow::Sized {
            width: 0,
            height: 680,
        },
        ..defaults.clone()
    };
    assert!(reopened
        .save_launch_defaults(invalid, defaults.clone())
        .is_err());
    assert_eq!(reopened.launch_defaults().unwrap(), defaults);
}

#[test]
fn native_settings_drafts_compare_only_their_own_group() {
    use ylmcl_contract::{IsolationPolicy, SetLauncherSettingsRequest, SourcePreference};
    let root = scratch_game_dir();
    let service = AppService::new(AppConfig {
        data_dir: Some(root.path().into()),
        ..Default::default()
    })
    .unwrap();
    let old = service.launcher_state().unwrap();
    let mut next = old.settings.clone();
    next.sources.version_list = SourcePreference::MirrorFirst;
    service
        .save_isolation_policy(IsolationPolicy::All, old.isolation_policy)
        .unwrap();
    service
        .set_launcher_settings_if_unchanged(
            SetLauncherSettingsRequest {
                settings: next.clone(),
            },
            Some(&old.settings),
        )
        .unwrap();
    assert!(service
        .set_launcher_settings_if_unchanged(
            SetLauncherSettingsRequest {
                settings: old.settings.clone()
            },
            Some(&old.settings)
        )
        .is_err());
    assert!(service
        .save_isolation_policy(IsolationPolicy::NonRelease, old.isolation_policy)
        .is_err());
    let saved = service.launcher_state().unwrap();
    assert_eq!(saved.settings, next);
    assert_eq!(saved.isolation_policy, IsolationPolicy::All);
}

#[test]
fn portable_preferences_are_scoped_and_compare_before_writing() {
    use ylmcl_contract::{GameWindow, LaunchDefaults, MemorySetting};
    let temp = scratch_game_dir();
    let service = AppService::new(AppConfig {
        data_dir: Some(temp.path().into()),
        ..Default::default()
    })
    .unwrap();
    let old = service.launch_defaults().unwrap();
    service
        .save_launch_defaults(
            LaunchDefaults {
                memory: Some(MemorySetting::Fixed { megabytes: 1024 }),
                pre_launch_command: Some("private-local-command".into()),
                ..old.clone()
            },
            old,
        )
        .unwrap();
    let saved = service.portable_settings().unwrap();
    assert!(!serde_json::to_string(&saved)
        .unwrap()
        .contains("private-local-command"));
    let mut changed = saved.clone();
    changed.window = GameWindow::Fullscreen;
    service
        .restore_portable_settings(changed.clone(), saved.clone())
        .unwrap();
    assert!(service
        .restore_portable_settings(saved.clone(), saved)
        .is_err());
    assert_eq!(service.portable_settings().unwrap(), changed);
    assert_eq!(
        service
            .launch_defaults()
            .unwrap()
            .pre_launch_command
            .as_deref(),
        Some("private-local-command")
    );
}

// Local version pools / scan / per-version settings
// ---------------------------------------------------------------------------

mod local_versions {
    use super::*;
    use ylmcl_contract::{
        AddVersionRootRequest, CancelVersionScanRequest, DeleteLocalVersionRequest,
        ExportVersionLaunchScriptRequest, GetVersionSettingsRequest, InstallLocalModRequest,
        ListLocalModsRequest, LocalVersionDeletePreviewRequest, SetLocalModEnabledRequest,
        SetVersionSettingsRequest, StartVersionScanRequest, VersionCategory, VersionScanState,
        VersionSettingsOverrides,
    };

    fn service(data_dir: &std::path::Path) -> AppService {
        AppService::new(AppConfig {
            data_dir: Some(data_dir.to_path_buf()),
            ..AppConfig::default()
        })
        .unwrap()
    }

    fn game_root() -> TempDir {
        let root = TempDir::new().unwrap();
        let version = root.path().join("versions/1.20.1");
        std::fs::create_dir_all(&version).unwrap();
        std::fs::write(
            version.join("1.20.1.json"),
            r#"{"id":"1.20.1","type":"release","mainClass":"net.minecraft.client.main.Main"}"#,
        )
        .unwrap();
        std::fs::write(version.join("1.20.1.jar"), "jar").unwrap();
        root
    }

    #[test]
    fn an_added_root_is_a_pool_the_scan_reports_incrementally() {
        let data = TempDir::new().unwrap();
        let root = game_root();
        let service = service(data.path());

        let added = service
            .add_version_root(AddVersionRootRequest {
                path: root.path().to_path_buf(),
            })
            .unwrap();
        assert_eq!(added.pool.kind, ylmcl_contract::VersionPoolKind::Discovered);
        assert_eq!(added.versions.len(), 1);
        assert_eq!(added.versions[0].category, VersionCategory::Vanilla);
        let local_id = added.versions[0]
            .instance_id
            .clone()
            .expect("an added root registers its version for launch");
        let summary = service.instance(&local_id).unwrap();
        assert_eq!(summary.source.id, "local-version");
        assert_eq!(summary.components[0].id, "game");
        assert_eq!(summary.components[0].version, "1.20.1");

        let started = service
            .start_version_scan(StartVersionScanRequest {
                include_fixed_volumes: false,
            })
            .unwrap();
        assert!(!started.reused);
        let ready = wait_for_terminal(&service, &started.scan_id);
        assert!(
            ready
                .pools
                .iter()
                .any(|pool| pool.pool.root == std::path::absolute(root.path()).unwrap()),
            "{ready:?}"
        );

        // A second start either attaches to the running task or replaces the
        // finished one; it never spawns two enumerators for the same call.
        let again = service
            .start_version_scan(StartVersionScanRequest {
                include_fixed_volumes: false,
            })
            .unwrap();
        assert!(!again.reused, "a finished scan is replaced by a new task");
        wait_for_terminal(&service, &again.scan_id);

        let listed = service.list_version_pools().unwrap();
        assert!(listed
            .pools
            .iter()
            .any(|pool| pool.pool.root == std::path::absolute(root.path()).unwrap()));
        assert!(
            listed
                .pools
                .iter()
                .all(|pool| pool.pool.kind == ylmcl_contract::VersionPoolKind::Discovered),
            "a registered external version must not be projected as a managed pool"
        );
        let listed_row = listed
            .pools
            .iter()
            .flat_map(|pool| pool.versions.iter())
            .find(|entry| entry.version_id == "1.20.1")
            .expect("listed row");
        assert_eq!(listed_row.instance_id.as_deref(), Some(local_id.as_str()));

        // A version folder added after registration is listed, but it must not
        // advertise an id that was never registered for launch.
        let later = root.path().join("versions/1.21");
        std::fs::create_dir_all(&later).unwrap();
        std::fs::write(later.join("1.21.json"), r#"{"id":"1.21","type":"release"}"#).unwrap();
        let relisted = service.list_version_pools().unwrap();
        let later_row = relisted
            .pools
            .iter()
            .flat_map(|pool| pool.versions.iter())
            .find(|entry| entry.version_id == "1.21")
            .expect("new folder is listed");
        assert!(
            later_row.instance_id.is_none(),
            "an unregistered folder must not expose a launch id"
        );
        let cancelled = service
            .cancel_version_scan(&CancelVersionScanRequest {
                scan_id: again.scan_id.clone(),
            })
            .unwrap();
        assert!(!cancelled.cancelled, "a terminal scan is not cancellable");
    }

    fn wait_for_terminal(service: &AppService, scan_id: &str) -> ylmcl_contract::VersionScanStatus {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let status = service.version_scan_status(scan_id).unwrap();
            if status.state.is_terminal() {
                return status;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "scan {scan_id} did not reach a terminal state: {status:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn scan_status_and_cancel_reject_an_unknown_id() {
        let data = TempDir::new().unwrap();
        let service = service(data.path());
        let error = service.version_scan_status("scan-unknown").unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        let error = service
            .cancel_version_scan(&CancelVersionScanRequest {
                scan_id: "scan-unknown".to_string(),
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
    }

    #[test]
    fn per_version_settings_round_trip_through_the_service() {
        let data = TempDir::new().unwrap();
        let service = service(data.path());
        let instance = service
            .create_instance(CreateInstanceRequest::new("Fixture", "1.20.1"))
            .unwrap();
        let request = SetVersionSettingsRequest {
            instance_id: instance.id.clone(),
            settings: VersionSettingsOverrides {
                window_title: Some("YLMCL".to_string()),
                memory: Some(ylmcl_contract::MemorySetting::Fixed { megabytes: 2048 }),
                login: Some(ylmcl_contract::VersionLogin::Online {
                    account_id: Some("acct-1".to_string()),
                }),
                ..Default::default()
            },
        };
        let saved = service.set_version_settings(request).unwrap();
        assert!(saved.updated_unix_ms > 0);
        let reread = service
            .version_settings(&GetVersionSettingsRequest {
                instance_id: instance.id.clone(),
            })
            .unwrap();
        assert_eq!(reread.settings, saved.settings);
        assert_eq!(reread.settings.window_title.as_deref(), Some("YLMCL"));
        assert_eq!(
            reread.settings.login,
            Some(ylmcl_contract::VersionLogin::Online {
                account_id: Some("acct-1".to_string())
            })
        );

        let error = service
            .set_version_settings(SetVersionSettingsRequest {
                instance_id: instance.id.clone(),
                settings: VersionSettingsOverrides {
                    memory: Some(ylmcl_contract::MemorySetting::Fixed { megabytes: 100 }),
                    ..Default::default()
                },
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(
            service
                .version_settings(&GetVersionSettingsRequest {
                    instance_id: instance.id.clone(),
                })
                .unwrap()
                .settings,
            saved.settings,
            "a rejected update leaves the saved document unchanged"
        );
        assert_eq!(
            service
                .set_version_settings(SetVersionSettingsRequest {
                    instance_id: "i-missing".into(),
                    settings: saved.settings,
                })
                .unwrap_err()
                .code,
            ErrorCode::InvalidArgument
        );
    }

    #[test]
    fn a_scan_task_is_reused_while_it_runs() {
        let data = TempDir::new().unwrap();
        let service = service(data.path());
        let first = service
            .start_version_scan(StartVersionScanRequest {
                include_fixed_volumes: false,
            })
            .unwrap();
        let second = service
            .start_version_scan(StartVersionScanRequest {
                include_fixed_volumes: false,
            })
            .unwrap();
        if second.reused {
            // Attaching to a still-running scan must return the same task id.
            assert_eq!(first.scan_id, second.scan_id);
        }
        wait_for_terminal(&service, &second.scan_id);
    }

    #[test]
    fn the_automatic_first_scan_is_consumed_once_per_data_directory() {
        let data = TempDir::new().unwrap();
        let app = service(data.path());
        let first = app.version_scan_bootstrap().unwrap();
        assert!(first.should_auto_scan);
        assert!(first.active_scan.is_none());
        assert!(!app.version_scan_bootstrap().unwrap().should_auto_scan);

        // The marker is on disk: a restarted service must not auto-scan again.
        let reopened = service(data.path());
        assert!(!reopened.version_scan_bootstrap().unwrap().should_auto_scan);
        assert!(data.path().join("version-scan.json").is_file());
    }

    #[test]
    fn a_shared_local_version_directory_refuses_mod_writes_but_lists_rows() {
        let data = TempDir::new().unwrap();
        let service = service(data.path());
        let root = game_root();
        let mods = root.path().join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("existing.jar"), b"existing").unwrap();
        let summary = service
            .register_local_version(
                root.path(),
                "1.20.1",
                vec![ylmcl_contract::InstanceComponent {
                    id: "game".to_string(),
                    version: "1.20.1".to_string(),
                    source: None,
                }],
            )
            .unwrap();
        let listed = service
            .list_local_mods(ListLocalModsRequest {
                instance_id: summary.id.clone(),
            })
            .unwrap();
        assert_eq!(listed.rows.len(), 1, "reading a shared version is allowed");

        let source = data.path().join("picked.jar");
        std::fs::write(&source, b"picked").unwrap();
        let error = service
            .install_local_mod(InstallLocalModRequest {
                instance_id: summary.id.clone(),
                path: source,
                overwrite: false,
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("开启版本隔离"), "{error}");
        assert!(!mods.join("picked.jar").exists());
        assert_eq!(
            std::fs::read(data.path().join("picked.jar")).unwrap(),
            b"picked"
        );
        let error = service
            .set_local_mod_enabled(SetLocalModEnabledRequest {
                instance_id: summary.id.clone(),
                row_id: listed.rows[0].row_id.clone(),
                enabled: false,
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);

        // The shared root itself is never listed as a managed pool.
        let pools = service.list_version_pools().unwrap();
        assert!(pools
            .pools
            .iter()
            .all(|pool| pool.pool.kind == ylmcl_contract::VersionPoolKind::Discovered));
    }

    #[test]
    fn a_cancelled_scan_keeps_the_pools_it_already_confirmed() {
        // Cancellation granularity is between enumeration steps, so the test
        // asserts that a terminal cancelled/finished task never loses the pools
        // it published before the stop.
        let data = TempDir::new().unwrap();
        let root = game_root();
        let service = service(data.path());
        service
            .add_version_root(AddVersionRootRequest {
                path: root.path().to_path_buf(),
            })
            .unwrap();
        let started = service
            .start_version_scan(StartVersionScanRequest {
                include_fixed_volumes: false,
            })
            .unwrap();
        let status = wait_for_terminal(&service, &started.scan_id);
        assert!(matches!(
            status.state,
            VersionScanState::Completed | VersionScanState::Cancelled
        ));
        assert!(status.pools.iter().any(|pool| pool
            .versions
            .iter()
            .any(|entry| entry.version_id == "1.20.1")));
    }

    #[test]
    fn an_external_version_previews_and_deletes_only_its_own_directory() {
        let data = TempDir::new().unwrap();
        let root = game_root();
        let service = service(data.path());
        let added = service
            .add_version_root(AddVersionRootRequest {
                path: root.path().to_path_buf(),
            })
            .unwrap();
        let instance_id = added.versions[0].instance_id.clone().unwrap();

        let registered = service.instance(&instance_id).unwrap();
        assert_eq!(
            registered.game_dir,
            std::path::absolute(root.path()).unwrap()
        );

        let preview = service
            .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
                instance_id: instance_id.clone(),
            })
            .unwrap();
        assert_eq!(preview.version_id, "1.20.1");
        assert!(preview.version_dir_exists);
        assert!(preview.version_dir.ends_with("versions/1.20.1"));

        let wrong = preview.version_dir.parent().unwrap().join("other");
        let error = service
            .delete_local_version_confirmed(DeleteLocalVersionRequest {
                instance_id: instance_id.clone(),
                confirmed_path: wrong,
                confirmation: preview.confirmation.clone(),
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(root.path().join("versions/1.20.1").is_dir());

        service
            .delete_local_version_confirmed(DeleteLocalVersionRequest {
                instance_id: instance_id.clone(),
                confirmed_path: preview.version_dir,
                confirmation: preview.confirmation,
            })
            .unwrap();
        assert!(!root.path().join("versions/1.20.1").exists());
        assert!(service.instance(&instance_id).is_err());

        let listed = service.list_version_pools().unwrap();
        assert_eq!(listed.pools[0].versions.len(), 0);
    }

    #[test]
    fn registration_only_confirmation_cannot_delete_a_returning_world() {
        let data = TempDir::new().unwrap();
        let root = game_root();
        let service = service(data.path());
        let added = service
            .add_version_root(AddVersionRootRequest {
                path: root.path().to_owned(),
            })
            .unwrap();
        let id = added.versions[0].instance_id.clone().unwrap();
        let version = root.path().join("versions/1.20.1");
        let away = root.path().join("away");
        let inspect = || {
            service.local_version_delete_preview(&LocalVersionDeletePreviewRequest {
                instance_id: id.clone(),
            })
        };
        let remove = |preview: ylmcl_contract::LocalVersionDeletePreview| {
            service.delete_local_version_confirmed(DeleteLocalVersionRequest {
                instance_id: id.clone(),
                confirmed_path: preview.version_dir,
                confirmation: preview.confirmation,
            })
        };
        let existed = inspect().unwrap();
        std::fs::rename(&version, &away).unwrap();
        let absent = inspect().unwrap();
        assert!(!absent.version_dir_exists);
        std::fs::rename(&away, &version).unwrap();
        std::fs::create_dir_all(version.join("saves")).unwrap();
        std::fs::write(
            version.join("saves/original.dat"),
            b"returned original directory",
        )
        .unwrap();
        assert!(remove(absent).is_err());
        assert!(version.join("saves/original.dat").is_file());
        std::fs::rename(&version, &away).unwrap();
        std::fs::create_dir_all(version.join("saves")).unwrap();
        let world = version.join("saves/level.dat");
        std::fs::write(&world, b"a returning world").unwrap();
        assert!(
            remove(existed).is_err(),
            "a different directory at the same path is not approved"
        );
        assert_eq!(std::fs::read(&world).unwrap(), b"a returning world");
        assert!(service.instance(&id).is_ok());

        // A non-directory in that slot is not a missing version.
        std::fs::rename(&version, root.path().join("still-owned")).unwrap();
        std::fs::write(&version, b"not a directory").unwrap();
        assert!(inspect().is_err());
        std::fs::remove_file(&version).unwrap();
        let preview = inspect().unwrap();
        assert!(!remove(preview).unwrap().directory_deleted);
        assert!(service.instance(&id).is_err());
        assert!(root.path().join("still-owned/saves/level.dat").is_file());
    }

    #[test]
    fn deleting_a_parent_still_referenced_by_another_version_is_refused() {
        let data = TempDir::new().unwrap();
        let root = game_root();
        let child = root.path().join("versions/fabric-loader-0.16.9-1.20.1");
        std::fs::create_dir_all(&child).unwrap();
        std::fs::write(
            child.join("fabric-loader-0.16.9-1.20.1.json"),
            r#"{"id":"fabric-loader-0.16.9-1.20.1","inheritsFrom":"1.20.1","type":"release",
"libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9"}]}"#,
        )
        .unwrap();
        let service = service(data.path());
        let added = service
            .add_version_root(AddVersionRootRequest {
                path: root.path().to_path_buf(),
            })
            .unwrap();
        let parent_id = added
            .versions
            .iter()
            .find(|entry| entry.version_id == "1.20.1")
            .and_then(|entry| entry.instance_id.clone())
            .unwrap();
        let child_id = added
            .versions
            .iter()
            .find(|entry| entry.version_id == "fabric-loader-0.16.9-1.20.1")
            .and_then(|entry| entry.instance_id.clone())
            .unwrap();
        let parent_preview = service
            .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
                instance_id: parent_id.clone(),
            })
            .unwrap();

        let error = service
            .delete_local_version_confirmed(DeleteLocalVersionRequest {
                instance_id: parent_id.clone(),
                confirmed_path: parent_preview.version_dir.clone(),
                confirmation: parent_preview.confirmation.clone(),
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("references"), "{error}");
        assert!(root.path().join("versions/1.20.1").is_dir());

        // Removing the child first releases the reference.
        let child_preview = service
            .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
                instance_id: child_id.clone(),
            })
            .unwrap();
        service
            .delete_local_version_confirmed(DeleteLocalVersionRequest {
                instance_id: child_id,
                confirmed_path: child_preview.version_dir,
                confirmation: child_preview.confirmation,
            })
            .unwrap();
        service
            .delete_local_version_confirmed(DeleteLocalVersionRequest {
                instance_id: parent_id,
                confirmed_path: parent_preview.version_dir,
                confirmation: parent_preview.confirmation,
            })
            .unwrap();
        assert!(!root.path().join("versions/1.20.1").exists());
    }

    #[test]
    fn deleting_a_parent_referenced_through_the_jar_field_is_refused() {
        let data = TempDir::new().unwrap();
        let root = game_root();
        let legacy = root.path().join("versions/legacy");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(
            legacy.join("legacy.json"),
            r#"{"id":"legacy","jar":"1.20.1","type":"release"}"#,
        )
        .unwrap();
        let service = service(data.path());
        let added = service
            .add_version_root(AddVersionRootRequest {
                path: root.path().to_path_buf(),
            })
            .unwrap();
        let parent_id = added
            .versions
            .iter()
            .find(|entry| entry.version_id == "1.20.1")
            .and_then(|entry| entry.instance_id.clone())
            .unwrap();
        let preview = service
            .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
                instance_id: parent_id.clone(),
            })
            .unwrap();
        let error = service
            .delete_local_version_confirmed(DeleteLocalVersionRequest {
                instance_id: parent_id,
                confirmed_path: preview.version_dir,
                confirmation: preview.confirmation,
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("references"), "{error}");
        assert!(error.message.contains("jar"), "{error}");
    }

    #[test]
    fn a_scan_does_not_turn_a_managed_instance_directory_into_an_external_pool() {
        let data = TempDir::new().unwrap();
        let service = service(data.path());
        let instance = service
            .create_instance(CreateInstanceRequest::new("Managed", "1.20.1"))
            .unwrap();
        let version = instance.game_dir.join("versions/1.20.1");
        std::fs::create_dir_all(&version).unwrap();
        std::fs::write(
            version.join("1.20.1.json"),
            r#"{"id":"1.20.1","type":"release"}"#,
        )
        .unwrap();
        std::fs::write(version.join("1.20.1.jar"), b"jar").unwrap();

        let started = service
            .start_version_scan(StartVersionScanRequest {
                include_fixed_volumes: false,
            })
            .unwrap();
        let status = wait_for_terminal(&service, &started.scan_id);
        assert_eq!(status.state, VersionScanState::Completed);
        assert!(
            !status
                .pools
                .iter()
                .any(|pool| pool.pool.root == std::path::absolute(&instance.game_dir).unwrap()),
            "a managed instance game root must not be reported as a discovered pool"
        );

        // The read side still projects it as the managed pool it is.
        let listed = service.list_version_pools().unwrap();
        let managed = listed
            .pools
            .iter()
            .find(|pool| pool.pool.kind == ylmcl_contract::VersionPoolKind::Managed)
            .expect("managed pool");
        assert_eq!(managed.pool.pool_id, instance.id);
        assert_eq!(managed.versions.len(), 1);
        let added = service
            .add_version_root(AddVersionRootRequest {
                path: instance.game_dir.clone(),
            })
            .unwrap();
        assert_eq!(added.pool.kind, ylmcl_contract::VersionPoolKind::Managed);
        assert_eq!(
            added.versions[0].instance_id.as_deref(),
            Some(instance.id.as_str())
        );
        let instances = service.list_instances().unwrap().instances;
        let for_root: Vec<_> = instances
            .iter()
            .filter(|entry| entry.game_dir == instance.game_dir)
            .collect();
        assert_eq!(for_root.len(), 1);
        assert_eq!(for_root[0].id, instance.id);
    }

    #[test]
    fn a_launch_script_calls_the_installed_launcher_with_the_instance_and_data_dir() {
        let data = TempDir::new().unwrap();
        let root = game_root();
        let service = service(data.path());
        let added = service
            .add_version_root(AddVersionRootRequest {
                path: root.path().to_path_buf(),
            })
            .unwrap();
        let instance_id = added.versions[0].instance_id.clone().unwrap();
        let target = data.path().join("launch.cmd");

        let response = service
            .export_version_launch_script(ExportVersionLaunchScriptRequest {
                instance_id: instance_id.clone(),
                target_path: target.clone(),
                overwrite: false,
            })
            .unwrap();
        assert_eq!(response.target_path, std::path::absolute(&target).unwrap());
        let script = std::fs::read_to_string(&target).unwrap();
        assert!(script.starts_with("@echo off\r\n"), "{script}");
        assert!(
            script.contains(&format!("--launch-instance={instance_id}")),
            "{script}"
        );
        let launcher = std::path::absolute(std::env::current_exe().unwrap()).unwrap();
        assert!(script.contains(&launcher.display().to_string()), "{script}");
        let data_dir = std::path::absolute(data.path()).unwrap();
        assert!(script.contains(&data_dir.display().to_string()), "{script}");

        let error = service
            .export_version_launch_script(ExportVersionLaunchScriptRequest {
                instance_id,
                target_path: target.clone(),
                overwrite: false,
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("already exists"), "{error}");

        let not_cmd = data.path().join("launch.txt");
        let error = service
            .export_version_launch_script(ExportVersionLaunchScriptRequest {
                instance_id: added.versions[0].instance_id.clone().unwrap(),
                target_path: not_cmd,
                overwrite: false,
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains(".cmd"), "{error}");
    }

    #[test]
    fn the_launch_script_escapes_percent_and_keeps_non_ascii_and_bang_paths() {
        let data = TempDir::new().unwrap();
        let special = data.path().join("100% done 中文!");
        std::fs::create_dir_all(&special).unwrap();
        let root = game_root();
        let service = service(&special);
        let added = service
            .add_version_root(AddVersionRootRequest {
                path: root.path().to_path_buf(),
            })
            .unwrap();
        let target = special.join("run me!.cmd");
        service
            .export_version_launch_script(ExportVersionLaunchScriptRequest {
                instance_id: added.versions[0].instance_id.clone().unwrap(),
                target_path: target.clone(),
                overwrite: false,
            })
            .unwrap();
        let script = std::fs::read_to_string(&target).unwrap();
        assert!(
            script.contains("setlocal DisableDelayedExpansion"),
            "a caller's delayed expansion must not turn `!` into a variable: {script}"
        );
        assert!(
            script.contains("100%% done 中文!"),
            "a batch literal percent must be doubled: {script}"
        );
        assert!(
            !script.contains("100% done"),
            "an unescaped percent pair would expand as a variable: {script}"
        );
    }
}

// ---------------------------------------------------------------------------
// Local Mod rows, local file operations and the basic ZIP export
// ---------------------------------------------------------------------------

mod local_mods {
    use super::*;
    use ylmcl_contract::{
        ExportVersionZipRequest, InstallLocalModRequest, ListLocalModsRequest,
        RemoveLocalModRequest, ResourceReceipt, SetLocalModEnabledRequest,
    };

    fn service(data_dir: &std::path::Path) -> AppService {
        AppService::new(AppConfig {
            data_dir: Some(data_dir.to_path_buf()),
            ..AppConfig::default()
        })
        .unwrap()
    }

    fn instance(service: &AppService) -> InstanceSummary {
        service
            .create_instance(CreateInstanceRequest::new("Mods", "1.20.1"))
            .unwrap()
    }

    fn write_mod(instance: &InstanceSummary, name: &str, bytes: &[u8]) {
        let mods = instance.game_dir.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join(name), bytes).unwrap();
    }

    fn row_named<'a>(
        response: &'a ylmcl_contract::ListLocalModsResponse,
        name: &str,
    ) -> &'a ylmcl_contract::LocalModRow {
        response
            .rows
            .iter()
            .find(|row| row.file_name == name)
            .unwrap_or_else(|| panic!("row {name} not in {:?}", response.rows))
    }

    #[test]
    fn local_rows_toggle_remove_and_install_and_keep_managed_receipts() {
        let data = TempDir::new().unwrap();
        let service = service(data.path());
        let instance = instance(&service);
        write_mod(&instance, "player.jar", b"player bytes");
        write_mod(&instance, "managed.jar", b"managed bytes");
        write_mod(&instance, "off.jar.disabled", b"off bytes");

        // A managed receipt for one of the files, written exactly as the
        // resource installer persists it.
        let sha1 = sha1_hex(b"managed bytes");
        let receipt_id = sha1_hex(b"managed-receipt");
        let receipt = ResourceReceipt {
            receipt_id: receipt_id.clone(),
            instance_id: instance.id.clone(),
            source_id: "modrinth-v2".to_string(),
            project_icon_url: None,
            project_id: "project".to_string(),
            version_id: "version".to_string(),
            file_id: "file".to_string(),
            file_name: "managed.jar".to_string(),
            relative_path: "mods/managed.jar".to_string(),
            sha1: sha1.clone(),
            size_bytes: 13,
            game_version: "1.20.1".to_string(),
            loader: Some("fabric".to_string()),
            enabled: true,
            dependencies: Vec::new(),
            installed_unix_ms: 0,
        };
        let receipts = data.path().join("acquisition/receipts");
        std::fs::create_dir_all(&receipts).unwrap();
        std::fs::write(
            receipts.join(format!("{receipt_id}.json")),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();

        let listed = service
            .list_local_mods(ListLocalModsRequest {
                instance_id: instance.id.clone(),
            })
            .unwrap();
        assert_eq!(listed.rows.len(), 3);
        assert!(!row_named(&listed, "off.jar").enabled);
        assert!(row_named(&listed, "off.jar")
            .disk_path
            .to_string_lossy()
            .ends_with("off.jar.disabled"));
        assert!(row_named(&listed, "player.jar")
            .disk_path
            .to_string_lossy()
            .ends_with("player.jar"));
        let managed = row_named(&listed, "managed.jar");
        assert!(managed.managed);
        assert_eq!(managed.receipt_id.as_deref(), Some(receipt_id.as_str()));
        assert_eq!(managed.sha1.as_deref(), Some(sha1.as_str()));

        // A managed toggle goes through the resource receipt.
        let disabled = service
            .set_local_mod_enabled(SetLocalModEnabledRequest {
                instance_id: instance.id.clone(),
                row_id: managed.row_id.clone(),
                enabled: false,
            })
            .unwrap();
        assert!(!disabled.enabled);
        assert!(disabled.managed);
        assert_eq!(disabled.receipt_id.as_deref(), Some(receipt_id.as_str()));
        assert!(!instance.game_dir.join("mods/managed.jar").exists());
        assert!(instance.game_dir.join("mods/managed.jar.disabled").exists());
        let persisted: ResourceReceipt = serde_json::from_slice(
            &std::fs::read(receipts.join(format!("{receipt_id}.json"))).unwrap(),
        )
        .unwrap();
        assert!(!persisted.enabled);

        // A player file is toggled in place, not through a receipt.
        let player = row_named(&listed, "player.jar").clone();
        let enabled = service
            .set_local_mod_enabled(SetLocalModEnabledRequest {
                instance_id: instance.id.clone(),
                row_id: player.row_id.clone(),
                enabled: false,
            })
            .unwrap();
        assert!(!enabled.enabled);
        assert!(instance.game_dir.join("mods/player.jar.disabled").exists());

        let removed = service
            .remove_local_mod(RemoveLocalModRequest {
                instance_id: instance.id.clone(),
                confirmation: service
                    .local_mod_remove_preview(&instance.id, &player.row_id)
                    .unwrap()
                    .confirmation,
                row_id: player.row_id,
            })
            .unwrap();
        assert!(removed.removed);
        assert!(!instance.game_dir.join("mods/player.jar.disabled").exists());

        // Installing a player-selected file creates a local row, not a receipt.
        let source = data.path().join("picked.jar");
        std::fs::write(&source, b"picked bytes").unwrap();
        let installed = service
            .install_local_mod(InstallLocalModRequest {
                instance_id: instance.id.clone(),
                path: source,
                overwrite: false,
            })
            .unwrap();
        assert!(!installed.managed);
        assert!(instance.game_dir.join("mods/picked.jar").is_file());
        assert!(!receipts.join("picked.jar").exists());
    }

    #[test]
    fn install_refuses_to_replace_a_same_named_file_without_confirmation() {
        let data = TempDir::new().unwrap();
        let service = service(data.path());
        let instance = instance(&service);
        write_mod(&instance, "same.jar", b"existing");
        let source = data.path().join("same.jar");
        std::fs::write(&source, b"replacement").unwrap();
        let error = service
            .install_local_mod(InstallLocalModRequest {
                instance_id: instance.id.clone(),
                path: source.clone(),
                overwrite: false,
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        let replaced = service
            .install_local_mod(InstallLocalModRequest {
                instance_id: instance.id.clone(),
                path: source,
                overwrite: true,
            })
            .unwrap();
        assert!(replaced.file_name == "same.jar");
        assert_eq!(
            std::fs::read(instance.game_dir.join("mods/same.jar")).unwrap(),
            b"replacement"
        );
        let destination = instance.game_dir.join("mods/same.jar");
        service
            .install_local_mod(InstallLocalModRequest {
                instance_id: instance.id,
                path: destination.clone(),
                overwrite: true,
            })
            .unwrap();
        assert_eq!(std::fs::read(destination).unwrap(), b"replacement");
    }

    #[test]
    fn the_export_archive_contains_the_manifest_enabled_mods_and_config_only() {
        let data = TempDir::new().unwrap();
        let service = service(data.path());
        let instance = instance(&service);
        write_mod(&instance, "enabled.jar", b"enabled bytes");
        write_mod(&instance, "disabled.jar.disabled", b"disabled bytes");
        let config = instance.game_dir.join("config");
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("options.txt"), b"config bytes").unwrap();
        let saves = instance.game_dir.join("saves/world");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("level.dat"), b"world").unwrap();

        let target = data.path().join("version-export.zip");
        let response = service
            .export_version_zip(ExportVersionZipRequest {
                instance_id: instance.id.clone(),
                target_path: target.clone(),
                overwrite: false,
            })
            .unwrap();
        assert_eq!(response.entries, 3);
        assert!(response.bytes > 0);
        assert!(response.skipped.is_empty(), "{:?}", response.skipped);

        let bytes = std::fs::read(&target).unwrap();
        let manifest = ylmcl_orchestrator::zip::read_zip_entry(
            &bytes,
            ylmcl_contract::EXPORT_MANIFEST_ENTRY,
            usize::MAX,
        )
        .unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        assert_eq!(manifest["minecraft_version"], "1.20.1");
        let mods = manifest["mods"].as_array().unwrap();
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0]["file_name"], "enabled.jar");
        assert_eq!(
            ylmcl_orchestrator::zip::read_zip_entry(&bytes, "mods/enabled.jar", usize::MAX)
                .unwrap(),
            b"enabled bytes"
        );
        assert_eq!(
            ylmcl_orchestrator::zip::read_zip_entry(&bytes, "config/options.txt", usize::MAX)
                .unwrap(),
            b"config bytes"
        );
        assert!(
            ylmcl_orchestrator::zip::read_zip_entry(&bytes, "mods/disabled.jar", usize::MAX)
                .is_err()
        );
        assert!(ylmcl_orchestrator::zip::read_zip_entry(
            &bytes,
            "saves/world/level.dat",
            usize::MAX
        )
        .is_err());

        let existing = service
            .export_version_zip(ExportVersionZipRequest {
                instance_id: instance.id,
                target_path: target,
                overwrite: false,
            })
            .unwrap_err();
        assert_eq!(existing.code, ErrorCode::InvalidArgument);
    }
}

// Enable only for isolated debug tests. The regular application binary has no environment-triggered exit points.
#[cfg(all(feature = "fault-lab", debug_assertions))]
#[tokio::test]
async fn full_install_fault_child() {
    let Some(root) = std::env::var_os("YLMCL_INSTALL_LAB_ROOT").map(std::path::PathBuf::from)
    else {
        return;
    };
    let mode = std::env::var("YLMCL_INSTALL_LAB_MODE").unwrap();
    if mode == "recover" {
        ylmcl_storage::InstallTransaction::recover(ylmcl_storage::state_dir_for(&root))
            .await
            .unwrap();
        return;
    }
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let mut v: serde_json::Value =
        serde_json::from_slice(&version_document(&server, "/client", &index_document())).unwrap();
    if mode == "old" {
        let old = b"old-game-client";
        server.set("/client", old);
        v["downloads"]["client"]["sha1"] = json!(sha1_hex(old));
        v["downloads"]["client"]["size"] = json!(old.len());
        v["mainClass"] = json!("fixture.Old");
    } else if mode == "network" {
        let breaker = TcpListener::bind("127.0.0.1:0").await.unwrap();
        v["downloads"]["client"]["url"] =
            json!(format!("http://{}/client", breaker.local_addr().unwrap()));
        tokio::spawn(async move {
            while let Ok((socket, _)) = breaker.accept().await {
                drop(socket);
            }
        });
    }
    server.set("/version.json", serde_json::to_vec(&v).unwrap());
    let service = AppService::new(config(&server)).unwrap();
    let job = service.start_install(request(&root)).unwrap();
    let outcome = service.wait(&job.job_id).await.unwrap();
    if mode == "network" || mode == "disk" {
        let JobOutcome::Failed(reason) = outcome else {
            panic!("fault was ignored: {outcome:?}")
        };
        if mode == "disk" {
            assert!(reason.message.contains("fault-lab"), "{reason:?}");
        }
    } else {
        assert!(matches!(outcome, JobOutcome::Succeeded(_)), "{outcome:?}");
    }
}

#[cfg(all(feature = "fault-lab", debug_assertions))]
#[test]
fn whole_install_recovers_without_touching_the_world() {
    let child = |root: &std::path::Path, mode: &str, fault: &str, code: i32| {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "full_install_fault_child", "--nocapture"])
            .env("YLMCL_INSTALL_LAB_ROOT", root)
            .env("YLMCL_INSTALL_LAB_MODE", mode)
            .env("YLMCL_TXN_TEST_CRASH", fault)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(code),
            "{mode}/{fault}: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    };
    for fault in ["network", "disk-full", "material", "marker", "committed"] {
        let dir = scratch_game_dir();
        let root = dir.path().join("实例");
        let world = root.join("saves/w/level.dat");
        std::fs::create_dir_all(world.parent().unwrap()).unwrap();
        std::fs::write(&world, b"user-world").unwrap();
        let jar = root.join(format!("versions/{VERSION}/{VERSION}.jar"));
        let marker = root.join(format!("versions/{VERSION}/{VERSION}.json"));
        child(&root, "old", "", 0);
        let before = std::fs::read(&marker).unwrap();
        match fault {
            "network" => child(&root, "network", "", 0),
            "disk-full" => child(&root, "disk", fault, 0),
            point => child(&root, "new", point, 73),
        }
        if matches!(fault, "material" | "marker") {
            child(&root, "recover", "recovery", 73);
        }
        child(&root, "recover", "", 0);
        if fault == "committed" {
            assert_eq!(std::fs::read(&jar).unwrap(), CLIENT);
            assert_ne!(std::fs::read(&marker).unwrap(), before);
        } else {
            assert_eq!(std::fs::read(&jar).unwrap(), b"old-game-client");
            assert_eq!(std::fs::read(&marker).unwrap(), before);
        }
        child(&root, "new", "", 0);
        assert_eq!(std::fs::read(&jar).unwrap(), CLIENT);
        assert_eq!(std::fs::read(&world).unwrap(), b"user-world");
    }
}

#[path = "support/pack_launch_matrix.rs"]
mod pack_launch_matrix;

#[tokio::test]
async fn registered_root_supplies_verified_assets_without_a_material_index() {
    let dir = scratch_game_dir();
    let donor = dir.path().join("external");
    std::fs::create_dir_all(donor.join("versions/classic")).unwrap();
    std::fs::write(
        donor.join("versions/classic/classic.json"),
        br#"{"id":"classic","mainClass":"example.Game","libraries":[]}"#,
    )
    .unwrap();
    let relative = format!("assets/objects{}", object_path());
    let old = donor.join(&relative);
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, OBJECT).unwrap();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    // Deliberately break the HTTP source. Only the registered pool can satisfy this digest.
    server.set_status(&object_path(), 404, vec![]);
    let data = dir.path().join("data");
    let service = AppService::new(AppConfig {
        data_dir: Some(data.clone()),
        ..config(&server)
    })
    .unwrap();
    service
        .add_version_root(ylmcl_contract::AddVersionRootRequest { path: donor })
        .unwrap();
    let game = dir.path().join("new-game");
    let job = service.start_install(request(&game)).unwrap();
    let result = service.wait(&job.job_id).await.unwrap();
    assert!(matches!(result, JobOutcome::Succeeded(_)), "{result:?}");
    assert_eq!(std::fs::read(game.join(&relative)).unwrap(), OBJECT);
    std::fs::write(game.join(relative), b"changed only in new instance").unwrap();
    assert_eq!(std::fs::read(old).unwrap(), OBJECT);
    assert!(!data.join("material-library.json").exists());
}

#[cfg(all(feature = "fault-lab", debug_assertions))]
#[path = "support/task_commit_boundary.rs"]
mod task_commit_boundary;

#[cfg(all(feature = "fault-lab", debug_assertions))]
#[path = "support/pack_publication.rs"]
mod pack_publication;

#[tokio::test]

async fn donor_business_probe() {
    use std::{fs, sync::atomic::Ordering, time::Instant};
    let dir = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let client = vec![33; 128 << 10];
    let lib = vec![44; 32 << 10];
    let mut doc: serde_json::Value =
        serde_json::from_slice(&version_document(&server, "/client", &index_document())).unwrap();
    for (path, body) in [("/client", &client), ("/lib", &lib)] {
        let f = if path == "/client" {
            &mut doc["downloads"]["client"]
        } else {
            &mut doc["libraries"][0]["downloads"]["artifact"]
        };
        f["sha1"] = json!(sha1_hex(body));
        f["size"] = json!(body.len());
        server.set(path, body.clone());
    }
    server.set("/version.json", serde_json::to_vec(&doc).unwrap());
    let mut cfg = instance_config(&server, dir.path(), false, true);
    let cache = dir.path().join("cache");
    cfg.cache = Some(cache.clone());
    let svc = AppService::new(cfg).unwrap();
    let create = |name: &str| {
        svc.create_instance(CreateInstanceRequest::new(name, VERSION))
            .unwrap()
    };
    let a = create("source");
    let external = match std::env::var_os("YLMCL_DONOR_TEST_PARENT") {
        Some(parent) => tempfile::tempdir_in(parent).unwrap(),
        None => tempfile::tempdir().unwrap(),
    };
    let routed = svc
        .set_future_storage(
            ylmcl_app::storage_center::Area::Instances,
            Some(external.path()),
        )
        .unwrap();
    let b = create("recipient");
    assert!(b.game_dir.starts_with(routed));
    let jar = format!("versions/{VERSION}/{VERSION}.jar");
    let install = |id: String| {
        let svc = &svc;
        async move {
            let job = svc.start_instance_install(&id).unwrap();
            assert!(matches!(
                svc.wait(&job.job_id).await.unwrap(),
                JobOutcome::Succeeded(_)
            ));
        }
    };
    install(a.id.clone()).await;
    fs::remove_file(cache.join(format!("{}.blob", sha1_hex(OBJECT)))).unwrap();
    let blobs = [&client, &lib].map(|v| cache.join(format!("{}.blob", sha1_hex(v))));
    for blob in &blobs {
        fs::remove_file(blob).unwrap();
    }
    let quote = svc
        .player_tool(ylmcl_contract::player::PlayerRequest::GameCost {
            version: VERSION.into(),
            game_dir: b.game_dir.clone(),
            components: vec![],
        })
        .await
        .unwrap();
    let ylmcl_contract::player::PlayerResult::Cost(cost) = quote else {
        panic!()
    };
    assert_eq!(cost.estimated_network_bytes, 0);
    assert!(cost.estimated_donor_bytes >= (client.len() + lib.len()) as u64);
    for (label, id) in [("other", &b.id), ("warm", &b.id)] {
        server.payload.store(0, Ordering::Relaxed);

        let start = Instant::now();
        install(id.clone()).await;
        let elapsed = start.elapsed();

        assert_eq!(server.payload.load(Ordering::Relaxed), 0);
        let stored: u64 = blobs
            .iter()
            .filter_map(|f| fs::metadata(f).ok())
            .map(|m| m.len())
            .sum();
        println!(
            "{label} network={} blob={stored} elapsed={elapsed:?}",
            server.payload.load(Ordering::Relaxed)
        );
    }
    assert_eq!(server.payload.load(Ordering::Relaxed), 0);
    assert!(blobs.iter().all(|f| !f.exists()));
    fs::write(b.game_dir.join(&jar), b"local").unwrap();
    assert_eq!(fs::read(a.game_dir.join(&jar)).unwrap(), client);
    fs::write(a.game_dir.join(&jar), vec![1; client.len()]).unwrap();
    fs::write(&blobs[1], vec![0; lib.len()]).unwrap();
    let c = create("bad");
    install(c.id.clone()).await;
    assert_eq!(server.payload.load(Ordering::Relaxed), client.len() as u64);
    assert_eq!(fs::read(c.game_dir.join(&jar)).unwrap(), client);
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manual_multi_sharing_installed_assets_respects_registration_and_edits() {
    use std::fs;
    use ylmcl_storage::deployment::observe_usage;
    let home = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let mut cfg = config(&server);
    cfg.data_dir = Some(home.path().join("data"));
    cfg.cache = Some(home.path().join("cache"));
    let svc = AppService::new(cfg).unwrap();
    let mut games = Vec::new();
    for name in ["A", "B", "C", "D"] {
        let row = svc
            .create_instance(CreateInstanceRequest::new(name, VERSION))
            .unwrap();
        let job = svc.start_instance_install(&row.id).unwrap();
        assert!(matches!(
            svc.wait(&job.job_id).await.unwrap(),
            JobOutcome::Succeeded(_)
        ));
        for rel in ["saves/home/level.dat", "config/personal.txt"] {
            let path = row.game_dir.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "private").unwrap();
        }
        games.push(row);
    }
    let sha = sha1_hex(OBJECT);
    let asset = format!("assets/objects/{}/{sha}", &sha[..2]);
    let selection = || games.iter().take(3).map(|i| i.id.clone()).collect();
    let state = |i: usize, path: &str| observe_usage(&games[i].game_dir.join(path)).unwrap();
    let review = svc.scan_sharing_selection(selection()).unwrap();
    let choice = (0..review.count())
        .find(|i| review.path(*i) == asset)
        .unwrap();
    assert_eq!(review.participants(choice).count(), 3);
    assert_eq!(review.savings(choice), 2 * OBJECT.len() as u64);
    assert!((0..review.count()).any(|i| review.category(i) == "游戏程序与依赖"));
    fs::write(games[1].game_dir.join(&asset), b"changed").unwrap();
    assert!(svc
        .apply_sharing_selection(Arc::new(review), [choice].into_iter().collect())
        .await
        .is_err());
    for i in 0..4 {
        assert_eq!(state(i, &asset).links, 1)
    }
    fs::write(games[1].game_dir.join(&asset), OBJECT).unwrap();
    let review = svc.scan_sharing_selection(selection()).unwrap();
    let groups = review.count();
    assert_eq!(
        svc.apply_sharing_selection(Arc::new(review), (0..groups).collect())
            .await
            .unwrap(),
        groups
    );
    for i in 0..3 {
        assert_eq!(state(i, &asset).id, state(0, &asset).id);
        assert_eq!(state(i, &asset).links, 4);
        assert_eq!(state(i, "saves/home/level.dat").links, 1);
        assert_eq!(state(i, "config/personal.txt").links, 1);
    }
    assert_eq!(state(3, &asset).links, 1);
    let review = svc.scan_sharing_selection(selection()).unwrap();
    assert_eq!(review.count(), 0);
    svc.managed_sharing(ylmcl_app::SharingAction::Leave {
        instance: games[1].id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(state(1, &asset).links, 1);
    assert_eq!(state(0, &asset).links, 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn explicit_cancel_forgets_only_its_empty_new_game_and_new_objects() {
    for player_edit in [false, true] {
        let tmp = scratch_game_dir();
        let server = MockServer::start().await;
        serve_install(&server, "/client");
        let gate = server.hold_body("/client");
        let data = tmp.path().join("data");
        let cache = tmp.path().join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let saved = cache.join(format!("{}.blob", ylmcl_storage::sha1_hex(LIBRARY)));
        std::fs::write(&saved, LIBRARY).unwrap();
        let config = AppConfig {
            data_dir: Some(data.clone()),
            cache: Some(cache.clone()),
            ..config(&server)
        };
        let service = AppService::new(config.clone()).unwrap();
        let mut events = service.subscribe();
        let request = ylmcl_contract::CreateAndInstallRequest {
            dedupe_key: "fresh-cancel".into(),
            instance: ylmcl_contract::CreateInstanceRequest::new("新建", VERSION),
            installer_java: None,
            source_mode: None,
        };
        let receipt = service.create_and_install(request.clone()).unwrap();
        let game = service.instance(&receipt.instance_id).unwrap().game_dir;
        tokio::time::timeout(Duration::from_secs(10), gate.headers_sent.notified())
            .await
            .unwrap();
        wait_for_first_file(&mut events, &receipt.job_id).await;
        let index = cache.join(format!(
            "{}.blob",
            ylmcl_storage::sha1_hex(&index_document())
        ));
        assert!(index.exists(), "test needs an actual fresh cache fill");
        if player_edit {
            std::fs::write(game.join("user.txt"), b"mine").unwrap();
        }
        assert!(service.cancel(&receipt.job_id).unwrap().cancelled);
        gate.release.notify_one();
        let done = service.wait_download(&receipt.job_id).await.unwrap();
        assert_eq!(
            done.state,
            ylmcl_contract::DownloadTaskState::Cancelled,
            "{done:?}"
        );
        assert!(done.persistence_error.is_none(), "{done:?}");
        assert!(!data
            .join("acquisition/tasks")
            .join(format!("{}.json", receipt.job_id))
            .exists());
        assert!(!data
            .join("acquisition/requests")
            .join(format!("{}.json", ylmcl_storage::sha1_hex(b"fresh-cancel")))
            .exists());
        assert!(service.list_downloads().tasks.is_empty());
        assert!(service.download_history_prefix(1).tasks.is_empty());
        let reopened = AppService::new(config).unwrap();
        assert!(reopened.list_downloads().tasks.is_empty());
        assert_eq!(game.exists(), player_edit);
        if player_edit {
            assert_eq!(std::fs::read(game.join("user.txt")).unwrap(), b"mine");
        }
        assert_eq!(std::fs::read(&saved).unwrap(), LIBRARY);
        assert!(!index.exists(), "unused fresh index retained");
        assert!(!cache.join(".ylmcl/exclusive-fill.v1").exists());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn explicit_cancel_after_pack_extraction_preserves_source_and_player_edits() {
    use std::io::Write;
    use ylmcl_contract::{
        DownloadRecipe, DownloadTaskState, ImportModpackRequest, LocalPackDownloadRequest,
    };
    for edited in [false, true] {
        let tmp = scratch_game_dir();
        let server = MockServer::start().await;
        serve_install(&server, "/client");
        let gate = server.hold_body("/client");
        let path = tmp.path().join("original.mrpack");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        zip.start_file(
            "modrinth.index.json",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(serde_json::to_string(&json!({"formatVersion":1,"game":"minecraft","versionId":"qa","name":"QA","dependencies":{"minecraft":VERSION},"files":[]})).unwrap().as_bytes()).unwrap();
        zip.start_file(
            "overrides/config/demo.cfg",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(b"original").unwrap();
        zip.finish().unwrap();
        let mut cfg = config(&server);
        cfg.data_dir = Some(tmp.path().join("data"));
        cfg.cache = edited.then(|| tmp.path().join("cache"));
        cfg.modrinth_api_url = server.base.clone();
        let app = AppService::new(cfg).unwrap();
        let task = app
            .start_download(DownloadRecipe::ImportPack(LocalPackDownloadRequest {
                pack: ImportModpackRequest {
                    update_from: None,
                    keep_repair_materials: None,
                    path: path.clone(),
                    name: None,
                    java: None,
                },
                installer_java: None,
            }))
            .unwrap();
        tokio::time::timeout(Duration::from_secs(10), gate.headers_sent.notified())
            .await
            .unwrap();
        let id = app
            .download_status(&task.task_id)
            .unwrap()
            .instance_id
            .unwrap();
        let folder = app.instance(&id).unwrap().game_dir;
        let file = folder.join("config/demo.cfg");
        assert_eq!(std::fs::read(&file).unwrap(), b"original");
        if edited {
            std::fs::write(&file, b"my edits").unwrap();
        }
        assert!(app
            .control_download(&task.task_id, ylmcl_contract::DownloadAction::Cancel)
            .unwrap());
        gate.release.notify_one();
        let done = app.wait_download(&task.task_id).await.unwrap();
        assert_eq!(done.state, DownloadTaskState::Cancelled, "{:?}", done.error);
        assert!(path.is_file());
        assert_eq!(folder.exists(), edited);
        if edited {
            assert_eq!(std::fs::read(&file).unwrap(), b"my edits");
        }
        assert!(app.list_downloads().tasks.is_empty());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn explicit_cancel_after_forge_resolution_retires_installer_and_embedded_jar() {
    use std::io::{Cursor, Write};
    let tmp = scratch_game_dir();
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let gate = server.hold_body("/manifest.json");
    let loader = "11.15.1.2318";
    let ver = format!("{VERSION}-{loader}");
    let artifact = format!("net.minecraftforge:forge:{ver}");
    let embedded = format!("forge-{ver}-universal.jar");
    let url = format!("/net/minecraftforge/forge/{ver}/forge-{ver}-installer.jar");
    let profile = json!({
        "install":{"minecraft":VERSION,"path":artifact,"filePath":embedded},
        "versionInfo":{"id":"qa-forge","inheritsFrom":VERSION,"libraries":[{"name":artifact}]}
    });
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        "install_profile.json",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(profile.to_string().as_bytes()).unwrap();
    zip.start_file(embedded, zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"test-forge").unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let sha = ylmcl_storage::sha1_hex(&bytes);
    server.set(&url, bytes);
    server.set(&format!("{url}.sha1"), sha.clone());
    let cache = tmp.path().join("cache");
    let service = AppService::new(AppConfig {
        forge_maven_url: server.base.clone(),
        data_dir: Some(tmp.path().join("data")),
        cache: Some(cache.clone()),
        ..config(&server)
    })
    .unwrap();
    let mut instance = ylmcl_contract::CreateInstanceRequest::new("Forge", VERSION);
    instance.components.push(ylmcl_contract::InstanceComponent {
        id: "forge".into(),
        version: loader.into(),
        source: None,
    });
    let receipt = service
        .create_and_install(ylmcl_contract::CreateAndInstallRequest {
            instance,
            dedupe_key: "forge-user-stop".into(),
            installer_java: None,
            source_mode: None,
        })
        .unwrap();
    let game = service.instance(&receipt.instance_id).unwrap().game_dir;
    assert!(
        tokio::time::timeout(Duration::from_secs(8), gate.headers_sent.notified())
            .await
            .is_ok(),
        "{:?}",
        service.download_status(&receipt.job_id)
    );
    let installer = game.join(".ylmcl/installers").join(format!("{sha}.jar"));
    let universal = cache.join(format!("{}.blob", ylmcl_storage::sha1_hex(b"test-forge")));
    assert!(installer.exists() && universal.exists());
    assert!(service.cancel(&receipt.job_id).unwrap().cancelled);
    gate.release.notify_one();
    let done = service.wait_download(&receipt.job_id).await.unwrap();
    assert_eq!(
        done.state,
        ylmcl_contract::DownloadTaskState::Cancelled,
        "{done:?}"
    );
    assert!(!game.exists());
    assert!(!universal.exists());
    assert!(!cache.join(format!("{sha}.blob")).exists());
}
