//! Controlled tests for the M2 managed install. A local HTTP server stands in
//! for the community source, so these are transport/behaviour proofs, not
//! public-source evidence.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    CreateInstanceRequest, ErrorCode, ModpackInstallRequest, ResourceHandleRequest,
    ResourceInstallRequest, ResourceInstallTarget, ResourceSetEnabledRequest,
};

#[derive(Clone)]
struct Route {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

struct MockSource {
    base: String,
    routes: Arc<Mutex<HashMap<String, Route>>>,
    hits: Arc<Mutex<HashMap<String, usize>>>,
    task: JoinHandle<()>,
}

impl MockSource {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let routes: Arc<Mutex<HashMap<String, Route>>> = Arc::new(Mutex::new(HashMap::new()));
        let hits: Arc<Mutex<HashMap<String, usize>>> = Arc::new(Mutex::new(HashMap::new()));
        let task_routes = Arc::clone(&routes);
        let task_hits = Arc::clone(&hits);
        let task = tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                let routes = Arc::clone(&task_routes);
                let hits = Arc::clone(&task_hits);
                tokio::spawn(async move {
                    let _ = handle(socket, routes, hits).await;
                });
            }
        });
        Self {
            base: format!("http://{address}"),
            routes,
            hits,
            task,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    fn json(&self, path: &str, value: &Value) {
        self.set(
            path,
            200,
            "application/json",
            value.to_string().into_bytes(),
        );
    }

    fn bytes(&self, path: &str, body: Vec<u8>) {
        self.set(path, 200, "application/java-archive", body);
    }

    fn set(&self, path: &str, status: u16, content_type: &'static str, body: Vec<u8>) {
        self.routes.lock().unwrap().insert(
            path.to_string(),
            Route {
                status,
                content_type,
                body,
            },
        );
    }

    fn hits(&self, path: &str) -> usize {
        self.hits.lock().unwrap().get(path).copied().unwrap_or(0)
    }
}

impl Drop for MockSource {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle(
    mut socket: TcpStream,
    routes: Arc<Mutex<HashMap<String, Route>>>,
    hits: Arc<Mutex<HashMap<String, usize>>>,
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
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string();
    {
        let mut counts = hits.lock().unwrap();
        *counts.entry(path.clone()).or_insert(0) += 1;
    }
    let route = routes.lock().unwrap().get(&path).cloned().or_else(|| {
        // A project lookup defaults to a plain mod unless a test overrides it.
        path.starts_with("/v2/project/").then(|| Route {
            status: 200,
            content_type: "application/json",
            body: br#"{"project_type":"mod","categories":[]}"#.to_vec(),
        })
    });
    match route {
        Some(route) => {
            let header = format!(
                "HTTP/1.1 {} OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                route.status,
                route.content_type,
                route.body.len()
            );
            socket.write_all(header.as_bytes()).await?;
            socket.write_all(&route.body).await?;
        }
        None => {
            socket
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await?;
        }
    }
    let _ = socket.shutdown().await;
    Ok(())
}

fn sha1_of(bytes: &[u8]) -> String {
    ylmcl_storage::sha1_hex(bytes)
}

fn service(source: &MockSource, data_dir: &Path) -> AppService {
    AppService::new(AppConfig {
        data_dir: Some(data_dir.to_path_buf()),
        modrinth_api_url: source.url("/v2"),
        http_timeout: Duration::from_secs(5),
        ..AppConfig::default()
    })
    .unwrap()
}

fn mod_instance(name: &str, version: &str) -> CreateInstanceRequest {
    let mut request = CreateInstanceRequest::new(name, version);
    request.components.push(ylmcl_contract::InstanceComponent {
        id: "fabric".into(),
        version: "0.18.4".into(),
        source: None,
    });
    request
}

// A minimal on-disk installation marker for resource-use-case tests. This is
// not a playable game and is never used as real-world acceptance evidence.
fn installed_instance(
    app: &AppService,
    request: CreateInstanceRequest,
) -> ylmcl_contract::InstanceSummary {
    let instance = app.create_instance(request).unwrap();
    let version = instance.game_version().unwrap();
    let version_dir = instance.game_dir.join("versions").join(version);
    std::fs::create_dir_all(&version_dir).unwrap();
    std::fs::write(
        version_dir.join(format!("{version}.json")),
        json!({"id":version,"jar":version,"type":"release"}).to_string(),
    )
    .unwrap();
    std::fs::write(version_dir.join(format!("{version}.jar")), b"fixture only").unwrap();
    app.instance(&instance.id).unwrap()
}

fn version_json(
    project: &str,
    game: &str,
    loader: &str,
    file_url: &str,
    sha1: &str,
    size: usize,
) -> Value {
    json!({
        "id": "ver-001",
        "project_id": project,
        "game_versions": [game],
        "loaders": [loader],
        "files": [{
            "primary": true,
            "filename": "example-mod.jar",
            "url": file_url,
            "size": size,
            "hashes": {"sha1": sha1}
        }],
        "dependencies": []
    })
}

fn request(instance_id: &str, sha1: Option<String>) -> ResourceInstallRequest {
    ResourceInstallRequest {
        instance_id: instance_id.to_string(),
        project_id: "proj-example".to_string(),
        game_version: "1.20.1".to_string(),
        loader: Some("fabric".to_string()),
        file_id: "ver-001".to_string(),
        file_stem: None,
        expected_sha1: sha1,
        target: None,
    }
}

fn receipts(data_dir: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(data_dir.join("acquisition").join("receipts"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_declared_file_is_downloaded_verified_and_receipted() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir: PathBuf = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("Managed", "1.20.1"));
    let bytes = b"example mod bytes".to_vec();
    let sha1 = sha1_of(&bytes);
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes.clone());

    let response = app
        .install_resource(request(&instance.id, Some(sha1.clone())))
        .await
        .unwrap();
    assert!(!response.reused);
    assert_eq!(response.receipt.sha1, sha1);
    assert_eq!(response.receipt.relative_path, "mods/example-mod.jar");
    let installed = instance.game_dir.join("mods").join("example-mod.jar");
    assert_eq!(std::fs::read(&installed).unwrap(), bytes);
    assert_eq!(receipts(&data_dir).len(), 1);

    // The same bytes again reuses the receipt and does not re-download.
    let again = app
        .install_resource(request(&instance.id, Some(sha1)))
        .await
        .unwrap();
    assert!(again.reused);
    assert_eq!(source.hits("/files/example-mod.jar"), 1);
    assert_eq!(receipts(&data_dir).len(), 1);
}

#[tokio::test]
async fn a_player_can_name_the_file_before_install_without_changing_its_format() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("Named", "1.20.1"));
    let bytes = b"named mod bytes".to_vec();
    let sha1 = sha1_of(&bytes);
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes.clone());

    let original = request(&instance.id, Some(sha1));
    let saved = app
        .install_resource(ResourceInstallRequest {
            file_stem: Some("性能优化".into()),
            ..original.clone()
        })
        .await
        .unwrap();
    assert_eq!(saved.receipt.relative_path, "mods/性能优化.jar");
    assert_eq!(
        std::fs::read(instance.game_dir.join(&saved.receipt.relative_path)).unwrap(),
        bytes
    );

    let again = app.install_resource(original.clone()).await.unwrap();
    assert!(again.reused);
    assert_eq!(again.receipt.receipt_id, saved.receipt.receipt_id);
    for name in ["换一个名称", "../outside"] {
        let error = app
            .install_resource(ResourceInstallRequest {
                file_stem: Some(name.into()),
                ..original.clone()
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
    }
    assert_eq!(source.hits("/files/example-mod.jar"), 1);
    assert_eq!(
        std::fs::read_dir(instance.game_dir.join("mods"))
            .unwrap()
            .count(),
        1
    );
    assert_eq!(receipts(&data_dir).len(), 1);
}

#[tokio::test]
async fn bytes_that_do_not_match_the_declared_hash_leave_no_receipt() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("Mismatch", "1.20.1"));
    let declared = sha1_of(b"what the source promised");
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &declared,
            6,
        ),
    );
    source.bytes("/files/example-mod.jar", b"actual".to_vec());

    let error = app
        .install_resource(request(&instance.id, None))
        .await
        .unwrap_err();
    assert!(
        error.code == ErrorCode::InstallFailed || error.code == ErrorCode::NetworkFailed,
        "unexpected code: {error}"
    );
    assert!(receipts(&data_dir).is_empty(), "no receipt for bad bytes");
    assert!(!instance
        .game_dir
        .join("mods")
        .join("example-mod.jar")
        .exists());
}

#[tokio::test]
async fn a_receipt_write_failure_removes_only_the_new_download_and_allows_retry() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("Receipt retry", "1.20.1"));
    let bytes = b"owned new resource";
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &sha1_of(bytes),
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes.to_vec());
    std::fs::create_dir_all(data_dir.join("acquisition")).unwrap();
    let blocker = data_dir.join("acquisition/receipts");
    std::fs::write(&blocker, b"fixture blocks receipt directory").unwrap();
    assert!(app
        .install_resource(request(&instance.id, None))
        .await
        .unwrap_err()
        .message
        .contains("receipt"));
    assert!(!instance.game_dir.join("mods/example-mod.jar").exists());
    assert!(blocker.is_file());
    std::fs::remove_file(blocker).unwrap();
    assert!(
        !app.install_resource(request(&instance.id, None))
            .await
            .unwrap()
            .reused
    );
    assert_eq!(
        app.list_installed_resources(&instance.id)
            .unwrap()
            .receipts
            .len(),
        1
    );
}

#[tokio::test]
async fn an_existing_unmanaged_file_is_never_overwritten() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("UserFile", "1.20.1"));
    let mods = instance.game_dir.join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    let user_file = mods.join("example-mod.jar");
    std::fs::write(&user_file, b"the player put this here").unwrap();
    let bytes = b"managed bytes".to_vec();
    let sha1 = sha1_of(&bytes);
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes);

    let error = app
        .install_resource(request(&instance.id, None))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InstallFailed);
    assert!(error.message.contains("not managed"), "{error}");
    assert_eq!(
        std::fs::read(&user_file).unwrap(),
        b"the player put this here"
    );
    assert!(receipts(&data_dir).is_empty());
    assert_eq!(source.hits("/files/example-mod.jar"), 0);
}

#[tokio::test]
async fn a_missing_required_dependency_blocks_the_install() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("Deps", "1.20.1"));
    let bytes = b"needs a library".to_vec();
    let sha1 = sha1_of(&bytes);
    let mut version = version_json(
        "proj-example",
        "1.20.1",
        "fabric",
        &source.url("/files/example-mod.jar"),
        &sha1,
        bytes.len(),
    );
    version["dependencies"] = json!([
        {"project_id": "proj-library", "file_id": null, "dependency_type": "required"}
    ]);
    source.json("/v2/version/ver-001", &version);
    source.bytes("/files/example-mod.jar", bytes);

    let response = app
        .install_resource(request(&instance.id, None))
        .await
        .expect_err("a required dependency is missing");
    assert!(
        response.message.contains("proj-library"),
        "the missing project must be named: {response}"
    );
    assert_eq!(source.hits("/files/example-mod.jar"), 0);
    assert!(receipts(&data_dir).is_empty());
}

#[tokio::test]
async fn a_changed_hash_on_the_source_is_refused_before_downloading() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("Drift", "1.20.1"));
    let bytes = b"new bytes".to_vec();
    let current = sha1_of(&bytes);
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &current,
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes);

    let stale = sha1_of(b"old bytes");
    let error = app
        .install_resource(request(&instance.id, Some(stale)))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(error.message.contains("re-resolve"), "{error}");
    assert_eq!(source.hits("/files/example-mod.jar"), 0);
}

async fn installed_fixture() -> (MockSource, tempfile::TempDir, AppService, String, String) {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("Manage", "1.20.1"));
    let bytes = b"managed content".to_vec();
    let sha1 = sha1_of(&bytes);
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes);
    let response = app
        .install_resource(request(&instance.id, None))
        .await
        .unwrap();
    (
        source,
        directory,
        app,
        instance.id,
        response.receipt.receipt_id,
    )
}

#[tokio::test]
async fn a_managed_file_can_be_disabled_enabled_and_removed() {
    let (source, directory, app, instance_id, receipt_id) = installed_fixture().await;
    let game_dir = std::fs::read_dir(directory.path().join("data").join("instances"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("game"))
        .find(|path| path.is_dir())
        .unwrap();
    let active = game_dir.join("mods").join("example-mod.jar");
    let disabled = game_dir.join("mods").join("example-mod.jar.disabled");
    assert!(active.exists());

    let off = app
        .set_resource_enabled(ResourceSetEnabledRequest {
            instance_id: instance_id.clone(),
            receipt_id: receipt_id.clone(),
            enabled: false,
        })
        .unwrap();
    assert!(!off.enabled);
    assert!(!active.exists());
    assert!(disabled.exists());
    assert_eq!(
        source.hits("/files/example-mod.jar"),
        1,
        "toggling does not download"
    );

    let listed = app.list_installed_resources(&instance_id).unwrap();
    assert_eq!(listed.receipts.len(), 1);
    assert!(!listed.receipts[0].enabled);

    let on = app
        .set_resource_enabled(ResourceSetEnabledRequest {
            instance_id: instance_id.clone(),
            receipt_id: receipt_id.clone(),
            enabled: true,
        })
        .unwrap();
    assert!(on.enabled);
    assert!(active.exists());
    assert!(!disabled.exists());

    let after = app
        .remove_resource(ResourceHandleRequest {
            instance_id: instance_id.clone(),
            receipt_id,
        })
        .unwrap();
    assert!(after.receipts.is_empty());
    assert!(!active.exists());
    assert!(receipts(&directory.path().join("data")).is_empty());
}

#[tokio::test]
async fn a_file_the_player_modified_is_not_removed() {
    let (source, directory, app, instance_id, receipt_id) = installed_fixture().await;
    let _ = source;
    let game_dir = std::fs::read_dir(directory.path().join("data").join("instances"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("game"))
        .find(|path| path.is_dir())
        .unwrap();
    let active = game_dir.join("mods").join("example-mod.jar");
    std::fs::write(&active, b"the player replaced this").unwrap();

    let error = app
        .remove_resource(ResourceHandleRequest {
            instance_id,
            receipt_id,
        })
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InstallFailed);
    assert!(error.message.contains("no longer matches"), "{error}");
    assert_eq!(std::fs::read(&active).unwrap(), b"the player replaced this");
}

fn publish_dependent(source: &MockSource, kind: &str) {
    let bytes = b"dependent mod";
    let mut version = version_json(
        "dependent",
        "1.20.1",
        "fabric",
        &source.url("/files/dependent.jar"),
        &sha1_of(bytes),
        bytes.len(),
    );
    version["id"] = json!("dependent-v1");
    version["files"][0]["filename"] = json!("dependent.jar");
    version["dependencies"] =
        json!([{"project_id":"proj-example", "version_id":"ver-001", "dependency_type":kind}]);
    source.json("/v2/version/dependent-v1", &version);
    source.bytes("/files/dependent.jar", bytes.to_vec());
}

fn dependent_request(instance_id: &str) -> ResourceInstallRequest {
    ResourceInstallRequest {
        project_id: "dependent".into(),
        file_id: "dependent-v1".into(),
        ..request(instance_id, None)
    }
}

#[tokio::test]
async fn dependency_conflicts_and_disabled_requirements_are_enforced_before_download() {
    let (source, _directory, app, instance_id, receipt_id) = installed_fixture().await;
    publish_dependent(&source, "incompatible");
    assert!(app
        .install_resource(dependent_request(&instance_id))
        .await
        .unwrap_err()
        .message
        .contains("incompatible"));
    assert_eq!(source.hits("/files/dependent.jar"), 0);
    app.set_resource_enabled(ResourceSetEnabledRequest {
        instance_id: instance_id.clone(),
        receipt_id,
        enabled: false,
    })
    .unwrap();
    publish_dependent(&source, "required");
    assert!(app
        .install_resource(dependent_request(&instance_id))
        .await
        .unwrap_err()
        .message
        .contains("requires"));
    assert_eq!(source.hits("/files/dependent.jar"), 0);
}

#[tokio::test]
async fn required_dependencies_cannot_be_disabled_or_removed_and_pin_exact_versions() {
    let (source, _directory, app, instance_id, receipt_id) = installed_fixture().await;
    publish_dependent(&source, "required");
    let mut version = version_json(
        "dependent",
        "1.20.1",
        "fabric",
        &source.url("/files/dependent.jar"),
        &sha1_of(b"dependent mod"),
        13,
    );
    version["dependencies"] = json!([{"project_id":"proj-example","version_id":"different-version","dependency_type":"required"}]);
    source.json("/v2/version/dependent-v1", &version);
    assert!(app
        .install_resource(dependent_request(&instance_id))
        .await
        .unwrap_err()
        .message
        .contains("requires"));
    publish_dependent(&source, "required");
    let dependent = app
        .install_resource(dependent_request(&instance_id))
        .await
        .unwrap();
    assert_eq!(
        dependent.receipt.dependencies[0].file_id.as_deref(),
        Some("ver-001")
    );
    assert!(app
        .set_resource_enabled(ResourceSetEnabledRequest {
            instance_id: instance_id.clone(),
            receipt_id: receipt_id.clone(),
            enabled: false
        })
        .unwrap_err()
        .message
        .contains("required by"));
    assert!(app
        .remove_resource(ResourceHandleRequest {
            instance_id,
            receipt_id
        })
        .unwrap_err()
        .message
        .contains("required by"));
}

#[tokio::test]
async fn reinstall_preserves_player_changes_and_a_disabled_copy() {
    let (_source, _directory, app, instance_id, receipt_id) = installed_fixture().await;
    let game = app.instance(&instance_id).unwrap().game_dir;
    std::fs::write(game.join("mods/example-mod.jar"), b"player modified").unwrap();
    assert!(app
        .install_resource(request(&instance_id, None))
        .await
        .is_err());
    assert_eq!(
        std::fs::read(game.join("mods/example-mod.jar")).unwrap(),
        b"player modified"
    );
    std::fs::write(game.join("mods/example-mod.jar"), b"managed content").unwrap();
    app.set_resource_enabled(ResourceSetEnabledRequest {
        instance_id: instance_id.clone(),
        receipt_id,
        enabled: false,
    })
    .unwrap();
    assert!(app
        .install_resource(request(&instance_id, None))
        .await
        .unwrap_err()
        .message
        .contains("disabled"));
    assert!(!game.join("mods/example-mod.jar").exists());
    assert!(game.join("mods/example-mod.jar.disabled").exists());
}

#[tokio::test]
async fn cancelling_an_inflight_call_releases_the_instance_scope() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let app = service(&source, &directory.path().join("data"));
    let instance = installed_instance(&app, mod_instance("Cancelled", "1.20.1"));
    // The source call suspends after acquiring the game scope. Dropping the
    // future must permit an ordinary edit immediately, without restarting app.
    let result = tokio::time::timeout(
        Duration::ZERO,
        app.install_resource(request(&instance.id, None)),
    )
    .await;
    assert!(result.is_err());
    app.rename_instance(ylmcl_contract::RenameInstanceRequest {
        instance_id: instance.id,
        name: "Released".into(),
    })
    .unwrap();
}

#[tokio::test]
async fn mod_installs_use_the_instances_real_game_and_loader() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let app = service(&source, &directory.path().join("data"));
    let pending = app
        .create_instance(mod_instance("Pending", "1.20.1"))
        .unwrap();
    assert!(app
        .install_resource(request(&pending.id, None))
        .await
        .unwrap_err()
        .message
        .contains("game installation"));
    let plain = installed_instance(&app, CreateInstanceRequest::new("Vanilla", "1.20.1"));
    assert!(app
        .install_resource(request(&plain.id, None))
        .await
        .unwrap_err()
        .message
        .contains("mod loader"));
    let loaded = installed_instance(&app, mod_instance("Fabric", "1.20.1"));
    let mut wrong = request(&loaded.id, None);
    wrong.loader = Some("forge".into());
    assert!(app
        .install_resource(wrong.clone())
        .await
        .unwrap_err()
        .message
        .contains("loader does not match"));
    wrong.game_version = "1.21.1".into();
    assert!(app
        .install_resource(wrong)
        .await
        .unwrap_err()
        .message
        .contains("instance version changed"));
    assert_eq!(source.hits("/v2/version/ver-001"), 0);
}

#[tokio::test]
async fn resource_paths_and_world_lists_follow_the_instances_isolated_game_directory() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let app = service(&source, &directory.path().join("data"));
    let instance = installed_instance(&app, mod_instance("Isolated", "1.20.1"));
    app.set_instance_isolation(ylmcl_contract::SetInstanceIsolationRequest {
        instance_id: instance.id.clone(),
        policy: Some(ylmcl_core::IsolationPolicy::All),
    })
    .unwrap();
    let bytes = b"isolated resource";
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &sha1_of(bytes),
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes.to_vec());
    let installed = app
        .install_resource(request(&instance.id, None))
        .await
        .unwrap();
    assert_eq!(
        installed.receipt.relative_path,
        "versions/1.20.1/game/mods/example-mod.jar"
    );
    assert!(instance
        .game_dir
        .join(&installed.receipt.relative_path)
        .is_file());
    assert!(!instance.game_dir.join("mods/example-mod.jar").exists());
    let world = instance
        .game_dir
        .join("versions/1.20.1/game/saves/Isolated World");
    std::fs::create_dir_all(&world).unwrap();
    std::fs::write(world.join("level.dat"), b"world fixture").unwrap();
    assert_eq!(
        app.list_resource_worlds(&instance.id).unwrap(),
        ["Isolated World"]
    );
}

fn pack_request(sha1: Option<String>) -> ModpackInstallRequest {
    ModpackInstallRequest {
        project_id: "proj-pack".to_string(),
        file_id: "pack-ver-001".to_string(),
        name: Some("Example Pack".to_string()),
        expected_sha1: sha1,
        java: None,
    }
}

#[tokio::test]
async fn a_mod_file_is_not_accepted_as_a_modpack() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let bytes = b"not a pack".to_vec();
    let sha1 = sha1_of(&bytes);
    source.json(
        "/v2/version/pack-ver-001",
        &version_json(
            "proj-pack",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes);

    let error = app.install_modpack(pack_request(None)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(error.message.contains(".mrpack"), "{error}");
    assert_eq!(
        source.hits("/files/example-mod.jar"),
        0,
        "a refused pack must not be downloaded"
    );
}

#[tokio::test]
async fn an_unreadable_pack_creates_no_instance() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let bytes = b"this is not a zip archive".to_vec();
    let sha1 = sha1_of(&bytes);
    source.json(
        "/v2/version/pack-ver-001",
        &json!({
            "id": "pack-ver-001",
            "project_id": "proj-pack",
            "game_versions": ["1.20.1"],
            "loaders": ["fabric"],
            "files": [{
                "primary": true,
                "filename": "example-pack.mrpack",
                "url": source.url("/files/example-pack.mrpack"),
                "size": bytes.len(),
                "hashes": {"sha1": sha1}
            }],
            "dependencies": []
        }),
    );
    source.bytes("/files/example-pack.mrpack", bytes);

    let error = app.install_modpack(pack_request(None)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(error.message.contains(".mrpack"), "{error}");
    let instances = data_dir.join("instances");
    assert!(
        !instances.exists()
            || std::fs::read_dir(&instances)
                .map(|entries| entries.count() == 0)
                .unwrap_or(true),
        "a failed import must not leave an instance behind"
    );
    assert!(
        !data_dir
            .join("acquisition")
            .join("downloads")
            .join(format!("{}.mrpack", sha1_of(b"this is not a zip archive")))
            .exists(),
        "the transport container is removed after the attempt"
    );
}

#[tokio::test]
async fn a_pack_with_a_changed_hash_is_refused_before_downloading() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let bytes = b"pack bytes".to_vec();
    let current = sha1_of(&bytes);
    source.json(
        "/v2/version/pack-ver-001",
        &json!({
            "id": "pack-ver-001",
            "project_id": "proj-pack",
            "game_versions": ["1.20.1"],
            "loaders": ["fabric"],
            "files": [{
                "primary": true,
                "filename": "example-pack.mrpack",
                "url": source.url("/files/example-pack.mrpack"),
                "size": bytes.len(),
                "hashes": {"sha1": current}
            }],
            "dependencies": []
        }),
    );
    source.bytes("/files/example-pack.mrpack", bytes);

    let stale = sha1_of(b"old pack");
    let error = app
        .install_modpack(pack_request(Some(stale)))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(error.message.contains("re-resolve"), "{error}");
    assert_eq!(source.hits("/files/example-pack.mrpack"), 0);
}

fn with_target(instance_id: &str, target: ResourceInstallTarget) -> ResourceInstallRequest {
    let mut request = request(instance_id, None);
    if !matches!(target, ResourceInstallTarget::Mods { .. }) {
        request.loader = None;
    }
    request.target = Some(target);
    request
}

#[tokio::test]
async fn each_category_lands_in_its_own_directory() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("Categories", "1.20.1"));
    let bytes = b"shader bundle".to_vec();
    let sha1 = sha1_of(&bytes);
    source.json(
        "/v2/project/proj-example",
        &json!({"project_type": "shader", "categories": []}),
    );
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes);

    let response = app
        .install_resource(with_target(
            &instance.id,
            ResourceInstallTarget::ShaderPacks {
                instance_id: instance.id.clone(),
            },
        ))
        .await
        .unwrap();
    assert_eq!(
        response.receipt.relative_path,
        "shaderpacks/example-mod.jar"
    );
    assert!(instance
        .game_dir
        .join("shaderpacks")
        .join("example-mod.jar")
        .exists());
}

#[tokio::test]
async fn a_target_that_disagrees_with_the_source_category_is_refused() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("Mismatch", "1.20.1"));
    let bytes = b"actually a mod".to_vec();
    let sha1 = sha1_of(&bytes);
    source.json(
        "/v2/project/proj-example",
        &json!({"project_type": "mod", "categories": []}),
    );
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes);

    let error = app
        .install_resource(with_target(
            &instance.id,
            ResourceInstallTarget::ResourcePacks {
                instance_id: instance.id.clone(),
            },
        ))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(error.message.contains("resource_pack"), "{error}");
    assert_eq!(source.hits("/files/example-mod.jar"), 0);
    assert!(!instance.game_dir.join("resourcepacks").exists());
}

#[tokio::test]
async fn a_data_pack_needs_an_existing_world_and_stays_inside_it() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("Worlds", "1.20.1"));
    let bytes = b"datapack".to_vec();
    let sha1 = sha1_of(&bytes);
    source.json(
        "/v2/project/proj-example",
        &json!({"project_type": "mod", "categories": ["worldgen"]}),
    );
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "datapack",
            &source.url("/files/example-mod.jar"),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes);

    let missing_world = app
        .install_resource(with_target(
            &instance.id,
            ResourceInstallTarget::DataPacks {
                instance_id: instance.id.clone(),
                world_id: "My World".into(),
            },
        ))
        .await
        .unwrap_err();
    assert_eq!(missing_world.code, ErrorCode::InvalidArgument);
    assert!(
        missing_world.message.contains("does not exist"),
        "{missing_world}"
    );

    std::fs::create_dir_all(instance.game_dir.join("saves").join("My World")).unwrap();
    let response = app
        .install_resource(with_target(
            &instance.id,
            ResourceInstallTarget::DataPacks {
                instance_id: instance.id.clone(),
                world_id: "My World".into(),
            },
        ))
        .await
        .unwrap();
    assert_eq!(
        response.receipt.relative_path,
        "saves/My World/datapacks/example-mod.zip"
    );
    assert!(instance
        .game_dir
        .join("saves")
        .join("My World")
        .join("datapacks")
        .join("example-mod.zip")
        .exists());
    let other_world = instance.game_dir.join("saves/Second World");
    std::fs::create_dir_all(&other_world).unwrap();
    std::fs::write(other_world.join("level.dat"), b"world fixture").unwrap();
    let other = app
        .install_resource(with_target(
            &instance.id,
            ResourceInstallTarget::DataPacks {
                instance_id: instance.id.clone(),
                world_id: "Second World".into(),
            },
        ))
        .await
        .unwrap();
    assert_ne!(response.receipt.receipt_id, other.receipt.receipt_id);
    assert_eq!(
        app.list_installed_resources(&instance.id)
            .unwrap()
            .receipts
            .len(),
        2
    );
    assert_eq!(
        app.list_resource_worlds(&instance.id).unwrap(),
        ["Second World"]
    );
    app.remove_resource(ResourceHandleRequest {
        instance_id: instance.id.clone(),
        receipt_id: response.receipt.receipt_id,
    })
    .unwrap();
    assert!(other_world.join("datapacks/example-mod.zip").is_file());
}

#[tokio::test]
async fn a_target_must_name_the_same_instance() {
    let request = with_target(
        "inst-a",
        ResourceInstallTarget::ShaderPacks {
            instance_id: "inst-b".into(),
        },
    );
    let error = request.validate().unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);

    let traversal = ResourceInstallTarget::DataPacks {
        instance_id: "inst-a".into(),
        world_id: "../escape".into(),
    };
    assert_eq!(
        traversal.validate().unwrap_err().code,
        ErrorCode::InvalidArgument
    );
}
