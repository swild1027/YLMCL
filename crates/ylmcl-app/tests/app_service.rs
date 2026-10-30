//! End-to-end tests for the shared application service.
//!
//! One local HTTP fixture serves the manifest, the version document, the asset
//! index, the client jar, one library and one asset object. Every test drives
//! the four command DTOs exactly as a shell would, so these tests cover the
//! whole pipeline the CLI used to own.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use ylmcl_app::{AppConfig, AppService, JobEvent, JobOutcome};
use ylmcl_contract::{
    CommandError, ConcurrencyLimit, ErrorCode, JobOutcomeDto, JobStatus, StartInstallRequest,
    VersionSummary,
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
}

struct MockServer {
    base: String,
    routes: Arc<Mutex<HashMap<String, Route>>>,
    task: JoinHandle<()>,
}

impl MockServer {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let routes = Arc::new(Mutex::new(HashMap::new()));
        let task_routes = Arc::clone(&routes);
        let task = tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                let routes = Arc::clone(&task_routes);
                tokio::spawn(async move {
                    let _ = handle(socket, routes).await;
                });
            }
        });
        Self {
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
            },
        );
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle(
    mut socket: TcpStream,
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
        })
    };
    let (status, body, delay) = match route {
        Some(route) => (route.status, route.body, route.delay),
        None => (404, b"not found".to_vec(), None),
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
    socket.write_all(&body).await?;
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
    StartInstallRequest {
        version: VERSION.to_string(),
        game_dir: game.to_path_buf(),
        cache: None,
        concurrency: Some(ConcurrencyLimit::Fixed { level: 1 }),
        source_mode: None,
    }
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
    let service = AppService::new(config(&server)).expect("service starts");
    let mut events = service.subscribe();

    let started = service.start_install(request(dir.path())).unwrap();
    wait_for_first_file(&mut events, &started.job_id).await;

    // The acknowledgement is the request being accepted, not the terminal
    // state: the job is still running when cancel answers.
    let cancel = service.cancel(&started.job_id).unwrap();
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

    let mut request = request(dir.path());
    request.version = "9.9.9".to_string();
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
async fn an_empty_request_is_rejected_before_a_job_is_created() {
    let server = MockServer::start().await;
    let service = AppService::new(config(&server)).expect("service starts");
    let dir = scratch_game_dir();

    let mut empty_version = request(dir.path());
    empty_version.version = "  ".to_string();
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
