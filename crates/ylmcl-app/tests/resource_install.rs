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
    CheckModUpdatesRequest, CreateInstanceRequest, ErrorCode, ListLocalModsRequest,
    ModUpdateApplyRequest, ModpackInstallRequest, ResourceHandleRequest, ResourceInstallRequest,
    ResourceInstallTarget, ResourceReceipt, ResourceSetEnabledRequest, SetVersionSettingsRequest,
    VersionSettingsOverrides,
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
            body: br#"{"project_type":"mod","categories":[],"icon_url":"https://cdn.modrinth.com/data/fixture/icon.png"}"#.to_vec(),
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
            if path.starts_with("/slow/") {
                for chunk in route.body.chunks(4096) {
                    socket.write_all(chunk).await?;
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            } else {
                socket.write_all(&route.body).await?;
            }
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
        file_label: None,
        source: Default::default(),
        instance_id: instance_id.to_string(),
        project_id: "proj-example".to_string(),
        game_version: "1.20.1".to_string(),
        loader: Some("fabric".to_string()),
        file_id: "ver-001".to_string(),
        expected_sha1: sha1,
        target: None,
    }
}

#[tokio::test]
async fn resource_transfer_can_pause_and_cancel_without_publishing_a_file_or_receipt() {
    use ylmcl_contract::{DownloadAction, DownloadRecipe, DownloadTaskState};
    let source = MockSource::start().await;
    let data = tempfile::tempdir().unwrap();
    let app = Arc::new(service(&source, data.path()));
    let instance = installed_instance(&app, mod_instance("Control test", "1.20.1"));
    let bytes = vec![1; 512 * 1024];
    let sha1 = sha1_of(&bytes);
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/slow/mod.jar"),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes("/slow/mod.jar", bytes);
    let req = request(&instance.id, Some(sha1));
    let id = app
        .start_download(DownloadRecipe::Resource(req))
        .unwrap()
        .task_id;
    let worker = app.clone();
    let task_id = id.clone();
    let task = tokio::spawn(async move {
        let result = worker.wait_download(&task_id).await.unwrap();
        assert_eq!(result.state, DownloadTaskState::Cancelled);
        Err::<(), _>(ylmcl_contract::CommandError::new(
            ErrorCode::Cancelled,
            "cancelled",
        ))
    });
    let target = instance.game_dir.join("mods/example-mod.jar");
    let partial = instance.game_dir.join("mods/example-mod.jar.part");
    tokio::time::timeout(Duration::from_secs(5), async {
        while !std::fs::metadata(&partial).is_ok_and(|m| m.len() > 0) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    app.control_download(&id, DownloadAction::Pause).unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;
    let size = std::fs::metadata(&partial).unwrap().len();
    tokio::time::sleep(Duration::from_millis(180)).await;
    assert_eq!(std::fs::metadata(&partial).unwrap().len(), size);
    app.control_download(&id, DownloadAction::Cancel).unwrap();
    let error = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Cancelled);
    assert!(!target.exists());
    assert!(receipts(data.path()).is_empty());
    let final_size = std::fs::metadata(&partial).unwrap().len();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        std::fs::metadata(&partial).unwrap().len(),
        final_size,
        "resource writer outlived cancellation"
    );
}

#[tokio::test]
async fn resource_publication_does_not_replace_a_file_that_appears_during_download() {
    let source = MockSource::start().await;
    let data = tempfile::tempdir().unwrap();
    let app = Arc::new(service(&source, data.path()));
    let instance = installed_instance(&app, mod_instance("Occupied during download", "1.20.1"));
    let bytes = vec![1; 512 * 1024];
    let sha1 = sha1_of(&bytes);
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/slow/mod.jar"),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes("/slow/mod.jar", bytes);
    let task = tokio::spawn({
        let request = request(&instance.id, Some(sha1));
        let app = Arc::clone(&app);
        async move { app.install_resource(request).await }
    });
    let target = instance.game_dir.join("mods/example-mod.jar");
    let partial = ylmcl_download::part_path(&target);
    tokio::time::timeout(Duration::from_secs(5), async {
        while !std::fs::metadata(&partial).is_ok_and(|meta| meta.len() > 0) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    std::fs::write(&target, b"player's existing file").unwrap();
    let result = tokio::time::timeout(Duration::from_secs(8), task)
        .await
        .unwrap()
        .unwrap();
    assert!(
        std::fs::read(&target).unwrap() == b"player's existing file",
        "the competing file must be preserved"
    );
    assert!(result.is_err());
    assert!(receipts(data.path()).is_empty());
}

#[tokio::test]
async fn interrupted_first_install_is_recognized_only_after_matching_bytes_are_in_place() {
    use ylmcl_contract::{DownloadRecipe, DownloadTaskState, ResourceInstallResponse};

    let source = MockSource::start().await;
    let data = tempfile::tempdir().unwrap();
    let app = service(&source, data.path());
    let instance = installed_instance(&app, mod_instance("Interrupted first install", "1.20.1"));
    let bytes = b"resource bytes for the fixture";
    let sha1 = sha1_of(bytes);
    let route = "/repo/mod.jar";
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url(route),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes(route, bytes.to_vec());
    let req = request(&instance.id, Some(sha1));
    let start = app.start_download(DownloadRecipe::Resource(req)).unwrap();
    let task_id = start.task_id;
    let result = app.wait_download(&task_id).await.unwrap().result.unwrap();
    let installed = serde_json::from_value::<ResourceInstallResponse>(result)
        .unwrap()
        .receipt;
    let target = instance.game_dir.join(&installed.relative_path);
    let receipt_file = receipts(data.path()).pop().unwrap();
    // Leave the exact disk shape of a first placement whose final receipt
    // was not compacted. Observe both sides of the file commit point.
    std::fs::write(
        &receipt_file,
        json!({"pending_install":installed}).to_string(),
    )
    .unwrap();
    let task_file = data
        .path()
        .join("acquisition/tasks")
        .join(format!("{task_id}.json"));
    let mut checkpoint: Value =
        serde_json::from_slice(&std::fs::read(&task_file).unwrap()).unwrap();
    checkpoint["facts"]["state"] = json!("running");
    checkpoint["facts"]["phase"] = json!("installing_resource");
    checkpoint["facts"]["result"] = Value::Null;
    std::fs::write(task_file, checkpoint.to_string()).unwrap();
    std::fs::remove_file(&target).unwrap();
    let reopened = service(&source, data.path());
    let observed = || {
        reopened
            .list_installed_resources(&instance.id)
            .unwrap()
            .receipts
    };
    assert!(
        observed().is_empty(),
        "intent alone is not an installed resource"
    );
    std::fs::write(&target, vec![9; bytes.len()]).unwrap();
    assert!(
        observed().is_empty(),
        "matching length is not matching content"
    );
    std::fs::write(&target, bytes).unwrap();
    assert_eq!(observed().as_slice(), std::slice::from_ref(&installed));

    assert_eq!(
        reopened.download_status(&task_id).unwrap().state,
        DownloadTaskState::RequiresResume
    );
    reopened.retry_download(&task_id).unwrap();
    let result = reopened
        .wait_download(&task_id)
        .await
        .unwrap()
        .result
        .unwrap();
    let retry: ResourceInstallResponse = serde_json::from_value(result).unwrap();
    assert!(retry.reused);
    assert_eq!(retry.receipt, installed);
    assert_eq!(
        source.hits(route),
        1,
        "no second download after a committed placement"
    );
    let settled: Value = serde_json::from_slice(&std::fs::read(receipt_file).unwrap()).unwrap();
    assert!(settled.get("pending_install").is_none());
    assert_eq!(
        serde_json::from_value::<ResourceReceipt>(settled).unwrap(),
        installed
    );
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
async fn display_naming_is_applied_to_new_bytes_not_existing_receipts() {
    use ylmcl_contract::ResourceFileLabel;
    let source = MockSource::start().await;
    let temp = tempfile::tempdir().unwrap();
    let app = service(&source, temp.path());
    let instance = installed_instance(&app, mod_instance("命名试验", "1.20.1"));
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(br#"{"schemaVersion":1,"id":"camp","name":"Moonlight","version":"1.0"}"#)
        .unwrap();
    let content = zip.finish().unwrap().into_inner();
    let hash = sha1_of(&content);
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &hash,
            content.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", content.to_vec());
    let mut req = request(&instance.id, Some(hash));
    let label = ResourceFileLabel {
        title: "钠/测试".into(),
        suffix: false,
    };
    let name = AppService::resource_install_name("example-mod.jar", Some(&label), false).unwrap();
    assert_eq!(name, "[钠·测试] example-mod.jar");
    req.file_label = Some(label);
    let receipt = app.install_resource(req.clone()).await.unwrap().receipt;
    assert_eq!(receipt.file_name, name);
    assert_eq!(
        receipt.project_icon_url.as_deref(),
        Some("https://cdn.modrinth.com/data/fixture/icon.png")
    );
    assert_eq!(
        std::fs::read(instance.game_dir.join(&receipt.relative_path)).unwrap(),
        content
    );
    let listing = app
        .list_local_mods(ListLocalModsRequest {
            instance_id: instance.id.clone(),
        })
        .unwrap();
    assert!(listing.rows.iter().any(|r| r.file_name == name
        && r.metadata.name == "Moonlight"
        && r.project_icon_url == receipt.project_icon_url));
    req.file_label = None;
    let again = app.install_resource(req).await.unwrap();
    assert!(again.reused);
    assert_eq!(again.receipt.relative_path, receipt.relative_path);
    let handle = ResourceHandleRequest {
        instance_id: instance.id.clone(),
        receipt_id: receipt.receipt_id.clone(),
    };
    use ylmcl_contract::ResourceFileCheck as Check;
    assert_eq!(
        app.check_resource_file(handle.clone()).unwrap(),
        Check::Verified
    );
    let path = instance.game_dir.join(&receipt.relative_path);
    let mut changed = content.clone();
    changed[0] ^= 1;
    std::fs::write(&path, &changed).unwrap();
    assert_eq!(
        app.check_resource_file(handle.clone()).unwrap(),
        Check::Modified
    );
    std::fs::rename(&path, path.with_extension("jar.disabled")).unwrap();
    assert_eq!(
        app.check_resource_file(handle.clone()).unwrap(),
        Check::PlacementMismatch
    );
    std::fs::remove_file(path.with_extension("jar.disabled")).unwrap();
    assert_eq!(app.check_resource_file(handle).unwrap(), Check::Missing);

    assert_eq!(
        AppService::resource_install_name(
            "data.jar",
            Some(&ResourceFileLabel {
                title: "世界".into(),
                suffix: true
            }),
            true
        )
        .unwrap(),
        "data [世界].zip"
    );
}

#[tokio::test]
async fn resource_quote_counts_only_verified_enabled_material_without_installing() {
    use ylmcl_contract::player::{PlayerRequest, PlayerResult};
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data = directory.path().join("data");
    let app = service(&source, &data);
    let instance = installed_instance(&app, mod_instance("报价", "1.20.1"));
    let bytes = b"a verified member";
    let sha = sha1_of(bytes);
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url("/files/example-mod.jar"),
            &sha,
            bytes.len(),
        ),
    );
    source.bytes("/files/example-mod.jar", bytes.to_vec());
    let ask = || PlayerRequest::ResourceCost {
        request: request(&instance.id, Some(sha.clone())),
    };
    let PlayerResult::Resource(before) = app.player_tool(ask()).await.unwrap() else {
        panic!("wrong response")
    };
    assert_eq!(before.cost.estimated_network_bytes, bytes.len() as u64);
    assert!(receipts(&data).is_empty());
    app.install_resource(request(&instance.id, Some(sha.clone())))
        .await
        .unwrap();
    let PlayerResult::Resource(after) = app.player_tool(ask()).await.unwrap() else {
        panic!("wrong response")
    };
    assert_eq!(after.cost.installed_bytes, bytes.len() as u64);
    assert_eq!(after.cost.estimated_network_bytes, 0);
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
async fn configured_cache_reuses_one_resource_download_across_instances() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let app = service(&source, &directory.path().join("data"));
    let cache = directory.path().join("cache");
    let mut settings = ylmcl_contract::LauncherSettings::default();
    settings.download.cache_dir = Some(cache.clone());
    app.set_launcher_settings(ylmcl_contract::SetLauncherSettingsRequest { settings })
        .unwrap();
    let bytes = b"shared resource content";
    let sha1 = sha1_of(bytes);
    let route = "/files/example-mod.jar";
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url(route),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes(route, bytes.to_vec());
    let first = installed_instance(&app, mod_instance("First", "1.20.1"));
    let second = installed_instance(&app, mod_instance("Second", "1.20.1"));
    let relative = Path::new("mods/example-mod.jar");
    app.install_resource(request(&first.id, Some(sha1.clone())))
        .await
        .unwrap();
    std::fs::write(first.game_dir.join(relative), b"local edit").unwrap();
    app.install_resource(request(&second.id, Some(sha1.clone())))
        .await
        .unwrap();

    assert_eq!(source.hits(route), 1);
    assert_eq!(
        std::fs::read(cache.join(format!("{sha1}.blob"))).unwrap(),
        bytes
    );
    assert_eq!(
        std::fs::read(second.game_dir.join(relative)).unwrap(),
        bytes
    );
    assert_eq!(
        std::fs::read(first.game_dir.join(relative)).unwrap(),
        b"local edit"
    );
}

#[tokio::test]
async fn installed_pack_material_serves_another_business_without_retaining_an_extra_cache_copy() {
    use std::io::Write;
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let app = service(&source, &directory.path().join("data"));
    let cache = directory.path().join("cache");
    let mut settings = ylmcl_contract::LauncherSettings::default();
    settings.download.cache_dir = Some(cache.clone());
    app.set_launcher_settings(ylmcl_contract::SetLauncherSettingsRequest { settings })
        .unwrap();
    let bytes = b"verify the exact installed bytes";
    let sha1 = sha1_of(bytes);
    let route = "/files/example-mod.jar";
    source.json(
        "/v2/version/ver-001",
        &version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url(route),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes(route, bytes.to_vec());
    let path = directory.path().join("donor.mrpack");
    let mut zipped = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    zipped.start_file("modrinth.index.json", opts).unwrap();
    write!(zipped, "{}", json!({
        "formatVersion": 1, "game": "minecraft", "name": "local material donor", "versionId": "1",
        "dependencies": {"minecraft": "1.20.1"}, "files": []
    })).unwrap();
    zipped
        .start_file("overrides/mods/different-filename.jar", opts)
        .unwrap();
    zipped.write_all(bytes).unwrap();
    zipped.finish().unwrap();
    let donor = app
        .import_modpack(ylmcl_contract::ImportModpackRequest {
            path,
            keep_repair_materials: Some(false),
            name: None,
            java: None,
            update_from: None,
        })
        .await
        .unwrap()
        .instance;
    let second = installed_instance(&app, mod_instance("Recipient", "1.20.1"));
    let third = installed_instance(&app, mod_instance("Fallback", "1.20.1"));
    let expected = second.game_dir.join("mods/example-mod.jar");
    app.install_resource(request(&second.id, Some(sha1.clone())))
        .await
        .unwrap();
    assert_eq!(std::fs::read(&expected).unwrap(), bytes);
    assert_eq!(
        source.hits(route),
        0,
        "pack-to-resource hit makes no payload request"
    );
    assert!(
        !cache.join(format!("{sha1}.blob")).exists(),
        "donation is not persistent duplication"
    );
    let origin = donor.game_dir.join("mods/different-filename.jar");
    std::fs::write(&origin, vec![88; bytes.len()]).unwrap();
    assert_eq!(
        std::fs::read(&expected).unwrap(),
        bytes,
        "recipient must be independent"
    );
    std::fs::remove_file(expected).unwrap();
    app.install_resource(request(&third.id, Some(sha1.clone())))
        .await
        .unwrap();
    assert_eq!(
        source.hits(route),
        1,
        "missing recipient and same-size donor mutation fall back"
    );
    assert_eq!(
        std::fs::read(third.game_dir.join("mods/example-mod.jar")).unwrap(),
        bytes
    );
    assert_eq!(
        std::fs::read(cache.join(format!("{sha1}.blob"))).unwrap(),
        bytes
    );
    let review = app
        .review_shared_cache(ylmcl_app::CacheCleanup::Completed)
        .await
        .unwrap()
        .unwrap();
    let ylmcl_app::CacheReview::Ready {
        confirmation: Some(confirm),
        ..
    } = review.review
    else {
        panic!("completed cache should have an explicit cleanup plan");
    };
    app.clean_shared_cache(ylmcl_app::CacheCleanup::Completed, confirm)
        .await
        .unwrap();
    assert!(!cache.join(format!("{sha1}.blob")).exists());

    let next_path = directory.path().join("reuse-recorded-resource.mrpack");
    let mut zipped = zip::ZipWriter::new(std::fs::File::create(&next_path).unwrap());
    zipped.start_file("modrinth.index.json", opts).unwrap();
    write!(
        zipped,
        "{}",
        json!({
            "formatVersion": 1, "game": "minecraft", "name": "resource receipt recipient",
            "versionId": "2", "dependencies": {"minecraft": "1.20.1"},
            "files": [{
                "path": "mods/another-name.jar", "hashes": {"sha1": sha1},
                "fileSize": bytes.len(), "downloads": [source.url(route)]
            }]
        })
    )
    .unwrap();
    zipped.finish().unwrap();
    let next = app
        .import_modpack(ylmcl_contract::ImportModpackRequest {
            path: next_path,
            keep_repair_materials: Some(false),
            name: None,
            java: None,
            update_from: None,
        })
        .await
        .unwrap()
        .instance;
    assert_eq!(
        source.hits(route),
        1,
        "clearing CAS does not remove the published resource donor"
    );
    assert_eq!(
        std::fs::read(next.game_dir.join("mods/another-name.jar")).unwrap(),
        bytes
    );
    assert!(!cache.join(format!("{sha1}.blob")).exists());
}

const OLD_MOD: &[u8] = b"original example mod";
const NEW_MOD: &[u8] = b"updated example mod!";
const UPDATE_ROUTE: &str = "/files/example-mod-v2.jar";

struct ModUpdateFixture {
    source: MockSource,
    data: tempfile::TempDir,
    app: AppService,
    game_dir: PathBuf,
    receipt: ResourceReceipt,
    update: ModUpdateApplyRequest,
}

impl ModUpdateFixture {
    async fn new() -> Self {
        let source = MockSource::start().await;
        let data = tempfile::tempdir().unwrap();
        let app = service(&source, data.path());
        let instance = installed_instance(&app, mod_instance("Mod update", "1.20.1"));
        let old_sha1 = sha1_of(OLD_MOD);
        source.json(
            "/v2/version/ver-001",
            &version_json(
                "proj-example",
                "1.20.1",
                "fabric",
                &source.url("/files/old.jar"),
                &old_sha1,
                OLD_MOD.len(),
            ),
        );
        source.bytes("/files/old.jar", OLD_MOD.to_vec());
        let installed = app
            .install_resource(request(&instance.id, Some(old_sha1)))
            .await
            .unwrap();
        let row = app
            .list_local_mods(ListLocalModsRequest {
                instance_id: instance.id.clone(),
            })
            .unwrap()
            .rows
            .pop()
            .unwrap();
        let new_sha1 = sha1_of(NEW_MOD);
        let mut release = version_json(
            "proj-example",
            "1.20.1",
            "fabric",
            &source.url(UPDATE_ROUTE),
            &new_sha1,
            NEW_MOD.len(),
        );
        release["id"] = json!("ver-002");
        release["files"][0]["filename"] = json!("example-mod-v2.jar");
        source.json("/v2/version/ver-002", &release);
        source.bytes(UPDATE_ROUTE, NEW_MOD.to_vec());
        Self {
            source,
            data,
            app,
            game_dir: instance.game_dir,
            receipt: installed.receipt,
            update: ModUpdateApplyRequest {
                confirmed_from: None,
                instance_id: instance.id,
                row_id: row.row_id,
                source_id: "modrinth-v2".into(),
                project_id: "proj-example".into(),
                version_id: "ver-002".into(),
                file_id: "ver-002".into(),
                expected_sha1: new_sha1,
                file_name: "example-mod-v2.jar".into(),
            },
        }
    }

    fn current_receipt(&self) -> ResourceReceipt {
        let result = self
            .app
            .list_installed_resources(&self.update.instance_id)
            .unwrap();
        assert_eq!(result.receipts.len(), 1);
        result.receipts.into_iter().next().unwrap()
    }
}

#[cfg(windows)]
#[tokio::test]
async fn a_reopened_launcher_checks_the_game_before_mutating_resources() {
    use ylmcl_contract::{InstallLocalModRequest, LaunchRequest, RemoveLocalModRequest};

    let fixture = ModUpdateFixture::new().await;
    let sessions = fixture.game_dir.join(".ylmcl/runtime/sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    // The live process is the test harness, not a game. A new service does
    // not own this on-disk session, just as after losing an earlier owner.
    let path = sessions.join("s-prior-live.json");
    let mut record = json!({
        "schema_version":1, "session_id":"s-prior-live",
        "instance_id":fixture.update.instance_id, "pid":std::process::id(),
        "owner_pid":std::process::id(), "state":"started",
        "started_unix_ms":1, "log_path":"logs/s-prior-live.log"
    });
    std::fs::write(&path, record.to_string()).unwrap();
    let reopened = service(&fixture.source, fixture.data.path());
    let toggle = ResourceSetEnabledRequest {
        instance_id: fixture.update.instance_id.clone(),
        receipt_id: fixture.receipt.receipt_id.clone(),
        enabled: false,
    };
    assert_eq!(
        reopened
            .list_installed_resources(&toggle.instance_id)
            .unwrap()
            .receipts
            .as_slice(),
        std::slice::from_ref(&fixture.receipt)
    );
    let error = reopened.set_resource_enabled(toggle.clone()).unwrap_err();
    assert!(error.message.contains("s-prior-live"), "{error}");
    let error = reopened
        .remove_resource(ResourceHandleRequest {
            instance_id: toggle.instance_id.clone(),
            receipt_id: toggle.receipt_id.clone(),
        })
        .unwrap_err();
    assert!(error.message.contains("s-prior-live"), "{error}");
    let before = fixture.source.hits("/v2/version/ver-001");
    let error = reopened
        .install_resource(request(&toggle.instance_id, None))
        .await
        .unwrap_err();
    assert!(error.message.contains("s-prior-live"), "{error}");
    assert_eq!(fixture.source.hits("/v2/version/ver-001"), before);
    let local_jar = fixture.data.path().join("player.jar");
    std::fs::write(&local_jar, b"manual Mod fixture").unwrap();
    let local = InstallLocalModRequest {
        instance_id: toggle.instance_id.clone(),
        path: local_jar,
        overwrite: false,
    };
    let error = reopened.install_local_mod(local.clone()).unwrap_err();
    assert!(error.message.contains("s-prior-live"), "{error}");
    let error = reopened
        .launch(LaunchRequest::new(
            "missing-fixture-version",
            fixture.game_dir.clone(),
        ))
        .await
        .unwrap_err();
    assert!(error.message.contains("s-prior-live"), "{error}");
    let live_file = fixture.game_dir.join(&fixture.receipt.relative_path);
    assert_eq!(std::fs::read(&live_file).unwrap(), OLD_MOD);

    record["state"] = json!("exited");
    std::fs::write(path, record.to_string()).unwrap();
    assert!(!reopened.set_resource_enabled(toggle).unwrap().enabled);
    assert!(!live_file.exists());
    let manual = reopened.install_local_mod(local).unwrap();
    assert!(manual.disk_path.exists());
    let removed = reopened
        .remove_local_mod(RemoveLocalModRequest {
            instance_id: fixture.update.instance_id.clone(),
            row_id: fixture.update.row_id.clone(),
            confirmation: reopened
                .local_mod_remove_preview(&fixture.update.instance_id, &fixture.update.row_id)
                .unwrap()
                .confirmation,
        })
        .unwrap();
    assert!(removed.removed);
    assert!(reopened
        .list_installed_resources(&fixture.update.instance_id)
        .unwrap()
        .receipts
        .is_empty());
    assert!(manual.disk_path.exists());
}

#[tokio::test]
async fn a_stale_resource_location_cannot_change_a_save_or_configuration() {
    let fixture = ModUpdateFixture::new().await;
    let record = &receipts(fixture.data.path())[0];
    for target in [
        "config/keys.json",
        "saves/my-world/level.dat",
        "versions/another/mods/a.jar",
    ] {
        let path = fixture.game_dir.join(target);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, OLD_MOD).unwrap();
        let mut stale = fixture.receipt.clone();
        stale.relative_path = target.into();
        stale.file_name = path.file_name().unwrap().to_str().unwrap().into();
        let bytes = serde_json::to_vec(&stale).unwrap();
        std::fs::write(record, &bytes).unwrap();
        let toggle = ResourceSetEnabledRequest {
            instance_id: stale.instance_id.clone(),
            receipt_id: stale.receipt_id.clone(),
            enabled: false,
        };
        let remove = ResourceHandleRequest {
            instance_id: stale.instance_id,
            receipt_id: stale.receipt_id,
        };
        assert!(
            fixture.app.set_resource_enabled(toggle).is_err(),
            "{target}"
        );
        assert!(fixture.app.remove_resource(remove).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), OLD_MOD);
        assert_eq!(std::fs::read(record).unwrap(), bytes);
    }
}

#[tokio::test]
async fn a_conflicting_disabled_copy_does_not_partially_remove_the_installed_resource() {
    let fixture = ModUpdateFixture::new().await;
    let active = fixture.game_dir.join(&fixture.receipt.relative_path);
    let disabled = fixture
        .game_dir
        .join(format!("{}.disabled", fixture.receipt.relative_path));
    std::fs::write(&disabled, b"player's different disabled copy").unwrap();
    let error = fixture
        .app
        .remove_resource(ResourceHandleRequest {
            instance_id: fixture.update.instance_id.clone(),
            receipt_id: fixture.receipt.receipt_id.clone(),
        })
        .unwrap_err();
    assert!(error.message.contains("no longer matches"), "{error}");
    assert_eq!(std::fs::read(active).unwrap(), OLD_MOD);
    assert_eq!(
        std::fs::read(disabled).unwrap(),
        b"player's different disabled copy"
    );
    assert_eq!(fixture.current_receipt(), fixture.receipt);
}

#[tokio::test]
async fn a_stale_resource_row_cannot_authorize_a_newer_install_at_the_same_path() {
    let fixture = ModUpdateFixture::new().await;
    let shown = fixture.current_receipt();
    let update = fixture
        .app
        .apply_local_mod_update(fixture.update.clone())
        .await
        .unwrap();
    let live = fixture.current_receipt();
    assert_eq!(shown.receipt_id, live.receipt_id);
    assert_ne!(shown.sha1, live.sha1);
    let check = fixture.app.check_reviewed_resource(&shown);
    let toggle = fixture.app.toggle_reviewed_resource(&shown);
    let remove = fixture.app.remove_reviewed_resource(&shown);
    assert!(
        check.is_err() && toggle.is_err() && remove.is_err(),
        "stale receipt: check={check:?} toggle={} remove={} replacement still present={}",
        toggle.is_ok(),
        remove.is_ok(),
        update.row.disk_path.is_file()
    );
    assert_eq!(fixture.current_receipt(), live);
    assert_eq!(std::fs::read(&update.row.disk_path).unwrap(), NEW_MOD);
    let disabled = fixture.app.toggle_reviewed_resource(&live).unwrap().receipt;
    assert!(!disabled.enabled);
    assert!(fixture.app.remove_reviewed_resource(&live).is_err());
    assert!(fixture.app.toggle_reviewed_resource(&live).is_err());
    assert_eq!(
        fixture.app.check_reviewed_resource(&live).unwrap(),
        ylmcl_contract::ResourceFileCheck::Verified
    );
    fixture.app.remove_reviewed_resource(&disabled).unwrap();
    assert!(receipts(fixture.data.path()).is_empty());
}

#[tokio::test]
async fn an_update_preserves_the_disabled_slot_and_reuses_its_receipt() {
    let fixture = ModUpdateFixture::new().await;
    let toggle = |enabled| ResourceSetEnabledRequest {
        instance_id: fixture.update.instance_id.clone(),
        receipt_id: fixture.receipt.receipt_id.clone(),
        enabled,
    };
    fixture.app.set_resource_enabled(toggle(false)).unwrap();
    let disabled = fixture.current_receipt();
    let mut stale = fixture.update.clone();
    stale.confirmed_from = Some(("earlier".into(), fixture.receipt.sha1.clone()));
    let saved = serde_json::to_vec(&stale).unwrap();
    let err = fixture
        .app
        .apply_local_mod_update(serde_json::from_slice(&saved).unwrap())
        .await
        .unwrap_err();
    assert!(err.message.contains("重新检查"), "{}", err.message);
    assert_eq!(fixture.current_receipt(), disabled);
    let result = fixture
        .app
        .apply_local_mod_update(fixture.update.clone())
        .await
        .unwrap();
    assert!(!result.row.enabled);
    assert_eq!(result.row.row_id, fixture.update.row_id);
    assert_eq!(result.row.file_id.as_deref(), Some("ver-002"));
    assert_eq!(result.previous_file_id.as_deref(), Some("ver-001"));
    assert_eq!(std::fs::read(&result.row.disk_path).unwrap(), NEW_MOD);
    assert_eq!(
        result.row.disk_path,
        fixture.game_dir.join("mods/example-mod.jar.disabled")
    );
    assert_eq!(
        fixture.current_receipt().receipt_id,
        fixture.receipt.receipt_id
    );
    assert!(!fixture.game_dir.join("mods/example-mod-v2.jar").exists());

    let retry = fixture
        .app
        .apply_local_mod_update(fixture.update.clone())
        .await
        .unwrap();
    assert_eq!(retry.row, result.row);
    assert_eq!(fixture.source.hits(UPDATE_ROUTE), 1);
    fixture.app.set_resource_enabled(toggle(true)).unwrap();
    let mut install = request(
        &fixture.update.instance_id,
        Some(fixture.update.expected_sha1.clone()),
    );
    install.file_id = fixture.update.file_id;
    let reused = fixture.app.install_resource(install).await.unwrap();
    assert!(reused.reused);
    assert_eq!(receipts(fixture.data.path()).len(), 1);
}

#[tokio::test]
async fn corrupt_update_bytes_and_disabled_updates_leave_the_old_mod_usable() {
    let fixture = ModUpdateFixture::new().await;
    fixture
        .source
        .bytes(UPDATE_ROUTE, vec![b'x'; NEW_MOD.len()]);
    let error = fixture
        .app
        .apply_local_mod_update(fixture.update.clone())
        .await
        .unwrap_err();
    assert!(
        error.message.to_ascii_lowercase().contains("checksum"),
        "{error}"
    );
    let installed = fixture.game_dir.join(&fixture.receipt.relative_path);
    assert_eq!(std::fs::read(&installed).unwrap(), OLD_MOD);
    assert_eq!(fixture.current_receipt(), fixture.receipt);

    fixture.source.bytes(UPDATE_ROUTE, NEW_MOD.to_vec());
    std::fs::write(&installed, b"player replaced this file").unwrap();
    let error = fixture
        .app
        .apply_local_mod_update(fixture.update.clone())
        .await
        .unwrap_err();
    assert!(error.message.contains("no longer matches"), "{error}");
    assert_eq!(
        std::fs::read(&installed).unwrap(),
        b"player replaced this file"
    );
    assert_eq!(fixture.current_receipt(), fixture.receipt);

    fixture
        .app
        .set_version_settings(SetVersionSettingsRequest {
            instance_id: fixture.update.instance_id.clone(),
            settings: VersionSettingsOverrides {
                disable_mod_updates: Some(true),
                ..Default::default()
            },
        })
        .unwrap();
    let before = fixture.source.hits("/v2/version/ver-002");
    let error = fixture
        .app
        .check_local_mod_updates(CheckModUpdatesRequest {
            instance_id: fixture.update.instance_id.clone(),
        })
        .await
        .unwrap_err();
    assert!(error.message.contains("disabled"));
    let error = fixture
        .app
        .apply_local_mod_update(fixture.update.clone())
        .await
        .unwrap_err();
    assert!(error.message.contains("disabled"));
    assert_eq!(fixture.source.hits("/v2/version/ver-002"), before);
}

#[tokio::test]
async fn an_interrupted_update_receipt_follows_the_installed_jar() {
    let fixture = ModUpdateFixture::new().await;
    let path = &receipts(fixture.data.path())[0];
    let mut before = serde_json::to_value(&fixture.receipt).unwrap();
    let mut after = before.clone();
    after["version_id"] = json!("ver-002");
    after["file_id"] = json!("ver-002");
    after["sha1"] = json!(&fixture.update.expected_sha1);
    before["pending_update"] = after;
    std::fs::write(path, before.to_string()).unwrap();
    assert_eq!(fixture.current_receipt(), fixture.receipt);

    std::fs::write(
        fixture.game_dir.join(&fixture.receipt.relative_path),
        NEW_MOD,
    )
    .unwrap();
    let current = fixture.current_receipt();
    assert_eq!(current.file_id, "ver-002");
    assert_eq!(current.sha1, fixture.update.expected_sha1);
}

#[tokio::test]
async fn resource_publication_does_not_adopt_a_pending_receipt_for_a_different_slot() {
    let fixture = ModUpdateFixture::new().await;
    let path = &receipts(fixture.data.path())[0];
    let mut record = serde_json::to_value(&fixture.receipt).unwrap();
    let mut unrelated = record.clone();
    unrelated["file_name"] = json!("other.jar");
    unrelated["relative_path"] = json!("mods/other.jar");
    unrelated["sha1"] = json!(&fixture.update.expected_sha1);
    unrelated["file_id"] = json!("another-file");
    record["pending_update"] = unrelated;
    std::fs::write(path, record.to_string()).unwrap();
    std::fs::write(
        fixture.game_dir.join(&fixture.receipt.relative_path),
        NEW_MOD,
    )
    .unwrap();
    assert_eq!(fixture.current_receipt(), fixture.receipt);
}

#[cfg(windows)]
#[tokio::test]
async fn a_locked_jar_or_receipt_keeps_the_previous_mod_usable() {
    use std::os::windows::fs::OpenOptionsExt;

    let fixture = ModUpdateFixture::new().await;
    let installed = fixture.game_dir.join(&fixture.receipt.relative_path);
    let receipt_path = receipts(fixture.data.path()).pop().unwrap();
    for path in [&installed, &receipt_path] {
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(path)
            .unwrap();
        let error = fixture
            .app
            .apply_local_mod_update(fixture.update.clone())
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InstallFailed);
        drop(lock);
        assert_eq!(std::fs::read(&installed).unwrap(), OLD_MOD);
        assert_eq!(fixture.current_receipt(), fixture.receipt);
    }
    assert_eq!(fixture.source.hits(UPDATE_ROUTE), 2);
}

#[cfg(windows)]
#[tokio::test]
async fn an_update_with_identical_bytes_only_changes_the_receipt() {
    use std::os::windows::fs::OpenOptionsExt;

    let fixture = ModUpdateFixture::new().await;
    let mut request = fixture.update.clone();
    request.expected_sha1 = fixture.receipt.sha1.clone();
    let mut release = version_json(
        "proj-example",
        "1.20.1",
        "fabric",
        &fixture.source.url(UPDATE_ROUTE),
        &request.expected_sha1,
        OLD_MOD.len(),
    );
    release["id"] = json!("ver-002");
    release["files"][0]["filename"] = json!(&request.file_name);
    fixture.source.json("/v2/version/ver-002", &release);
    fixture.source.bytes(UPDATE_ROUTE, OLD_MOD.to_vec());
    let installed = fixture.game_dir.join(&fixture.receipt.relative_path);
    let locked = std::fs::File::options()
        .read(true)
        .share_mode(1)
        .open(&installed)
        .unwrap();
    fixture.app.apply_local_mod_update(request).await.unwrap();
    drop(locked);
    assert_eq!(fixture.source.hits(UPDATE_ROUTE), 0);
    assert_eq!(std::fs::read(installed).unwrap(), OLD_MOD);
    assert_eq!(fixture.current_receipt().file_id, "ver-002");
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
    let error = app
        .install_resource(request(&instance.id, None))
        .await
        .unwrap_err();
    assert_eq!(error.code, ylmcl_contract::ErrorCode::InstallFailed);
    assert!(!instance.game_dir.join("mods/example-mod.jar").exists());
    assert_eq!(
        std::fs::read(&blocker).unwrap(),
        b"fixture blocks receipt directory"
    );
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
        AppService::resource_conflict_name(&error),
        Some("example-mod.jar")
    );
    let task = app
        .start_download(ylmcl_contract::DownloadRecipe::Resource(request(
            &instance.id,
            None,
        )))
        .unwrap();
    let failed = app.wait_download(&task.task_id).await.unwrap();
    assert_eq!(failed.state, ylmcl_contract::DownloadTaskState::Failed);
    let folder = || app.download_conflict_folder(&task.task_id, &task.execution_id);
    assert_eq!(folder().unwrap(), mods);
    assert!(app
        .download_conflict_folder(&task.task_id, "different-attempt")
        .is_err());
    let moved = instance.game_dir.join("mods-away");
    std::fs::rename(&mods, &moved).unwrap();
    assert!(folder().is_err());
    std::fs::create_dir(&mods).unwrap();
    std::fs::write(mods.join("example-mod.jar"), b"unrelated").unwrap();
    assert!(
        folder().is_err(),
        "same path now belongs to a different folder"
    );
    std::fs::remove_file(mods.join("example-mod.jar")).unwrap();
    std::fs::remove_dir(&mods).unwrap();
    std::fs::rename(&moved, &mods).unwrap();
    assert_eq!(folder().unwrap(), mods);
    let retry = app.retry_download(&task.task_id).unwrap();
    assert_ne!(task.execution_id, retry.execution_id);
    app.wait_download(&task.task_id).await.unwrap();
    assert!(folder().is_err());
    assert_eq!(
        app.download_conflict_folder(&retry.task_id, &retry.execution_id)
            .unwrap(),
        mods
    );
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

#[path = "support/mod_batch.rs"]
mod mod_batch;

fn publish_dependent(source: &MockSource, kind: &str) {
    publish_dependent_pinned(source, kind, "ver-001");
}

fn publish_dependent_pinned(source: &MockSource, kind: &str, release: &str) {
    publish_dependent_declaration(
        source,
        json!([{"project_id":"proj-example", "version_id":release, "dependency_type":kind}]),
    );
}

fn publish_dependent_declaration(source: &MockSource, dependencies: Value) {
    publish_named_dependent(source, "dependent.jar", dependencies);
}

fn publish_named_dependent(source: &MockSource, name: &str, dependencies: Value) {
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
    version["files"][0]["filename"] = json!(name);
    version["dependencies"] = dependencies;
    source.json("/v2/version/dependent-v1", &version);
    source.bytes("/files/dependent.jar", bytes.to_vec());
}

fn dependent_request(instance_id: &str) -> ResourceInstallRequest {
    ResourceInstallRequest {
        source: Default::default(),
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

fn publish_release(source: &MockSource, release: &str) -> Vec<u8> {
    let bytes = format!("bytes for {release}").into_bytes();
    let route = format!("/files/{release}.jar");
    let mut version = version_json(
        "proj-example",
        "1.20.1",
        "fabric",
        &source.url(&route),
        &sha1_of(&bytes),
        bytes.len(),
    );
    version["id"] = json!(release);
    source.json(&format!("/v2/version/{release}"), &version);
    source.bytes(&route, bytes.clone());
    bytes
}

#[tokio::test]
async fn a_release_pinned_conflict_means_the_same_in_both_install_orders_and_quotes() {
    use ylmcl_contract::player::{PlayerRequest, PlayerResult};
    for release in ["ver-001", "ver-002"] {
        for reverse in [false, true] {
            let source = MockSource::start().await;
            let dir = tempfile::tempdir().unwrap();
            let app = service(&source, dir.path());
            let instance = installed_instance(&app, mod_instance("Order check", "1.20.1"));
            let bytes = publish_release(&source, release);
            publish_dependent(&source, "incompatible");
            let target = ResourceInstallRequest {
                file_id: release.into(),
                ..request(&instance.id, None)
            };
            let dependent = dependent_request(&instance.id);
            let (first, second) = if reverse {
                (dependent, target)
            } else {
                (target, dependent)
            };
            app.install_resource(first).await.unwrap();
            let PlayerResult::Resource(quote) = app
                .player_tool(PlayerRequest::ResourceCost {
                    request: second.clone(),
                })
                .await
                .unwrap()
            else {
                panic!("wrong quote kind")
            };
            let result = app.install_resource(second).await;
            if release == "ver-001" {
                assert!(
                    quote.conflicts.iter().any(|line| line.contains("ver-001")),
                    "reverse={reverse}: {:?}",
                    quote.conflicts
                );
                assert!(result.unwrap_err().message.contains("ver-001"));
                let blocked_path = if reverse {
                    "/files/ver-001.jar"
                } else {
                    "/files/dependent.jar"
                };
                assert_eq!(
                    source.hits(blocked_path),
                    0,
                    "conflict must be decided before downloading"
                );
            } else {
                assert!(
                    quote.conflicts.is_empty(),
                    "reverse={reverse}: {:?}",
                    quote.conflicts
                );
                result.unwrap();
                assert_eq!(
                    std::fs::read(instance.game_dir.join("mods/example-mod.jar")).unwrap(),
                    bytes
                );
                assert_eq!(
                    std::fs::read(instance.game_dir.join("mods/dependent.jar")).unwrap(),
                    b"dependent mod"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_modrinth_version_only_rule_uses_verified_version_evidence_without_guessing_a_project() {
    use ylmcl_contract::player::{PlayerRequest, PlayerResult};
    let source = MockSource::start().await;
    let dir = tempfile::tempdir().unwrap();
    let app = service(&source, dir.path());
    let first = installed_instance(&app, mod_instance("Exact pin", "1.20.1"));
    publish_release(&source, "ver-001");
    publish_release(&source, "ver-002");
    publish_dependent_declaration(
        &source,
        json!([
            {"version_id":"ver-001","dependency_type":"required"},
            {"dependency_type":"required","file_name":"unattributed.jar"}
        ]),
    );
    app.install_resource(request(&first.id, None))
        .await
        .unwrap();
    app.install_resource(dependent_request(&first.id))
        .await
        .unwrap();
    let installed = app
        .list_installed_resources(&first.id)
        .unwrap()
        .receipts
        .into_iter()
        .find(|r| r.project_id == "dependent")
        .unwrap();
    assert_eq!(installed.dependencies.len(), 1);
    assert_eq!(installed.dependencies[0].project_id, None);
    assert_eq!(
        installed.dependencies[0].file_id.as_deref(),
        Some("ver-001")
    );

    let second = installed_instance(&app, mod_instance("Inverse pin", "1.20.1"));
    publish_dependent_declaration(
        &source,
        json!([
            {"project_id":null,"version_id":"ver-001","dependency_type":"incompatible"}
        ]),
    );
    app.install_resource(dependent_request(&second.id))
        .await
        .unwrap();
    let target = request(&second.id, None);
    let PlayerResult::Resource(quote) = app
        .player_tool(PlayerRequest::ResourceCost {
            request: target.clone(),
        })
        .await
        .unwrap()
    else {
        panic!("wrong quote kind")
    };
    assert!(quote
        .conflicts
        .iter()
        .any(|message| message.contains("ver-001")));
    let before = source.hits("/files/ver-001.jar");
    assert!(app
        .install_resource(target)
        .await
        .unwrap_err()
        .message
        .contains("ver-001"));
    assert_eq!(source.hits("/files/ver-001.jar"), before);
    app.install_resource(ResourceInstallRequest {
        file_id: "ver-002".into(),
        ..request(&second.id, None)
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn pinned_reverse_conflicts_apply_when_enabling_and_do_not_block_a_different_release() {
    for release in ["ver-001", "ver-002"] {
        let source = MockSource::start().await;
        let dir = tempfile::tempdir().unwrap();
        let app = service(&source, dir.path());
        let instance = installed_instance(&app, mod_instance("Toggle check", "1.20.1"));
        let original = publish_release(&source, release);
        let target = app
            .install_resource(ResourceInstallRequest {
                file_id: release.into(),
                ..request(&instance.id, None)
            })
            .await
            .unwrap()
            .receipt;
        let toggle = |enabled| ResourceSetEnabledRequest {
            instance_id: instance.id.clone(),
            receipt_id: target.receipt_id.clone(),
            enabled,
        };
        app.set_resource_enabled(toggle(false)).unwrap();
        publish_dependent(&source, "incompatible");
        app.install_resource(dependent_request(&instance.id))
            .await
            .unwrap();
        let result = app.set_resource_enabled(toggle(true));
        let active = instance.game_dir.join(&target.relative_path);
        let disabled = instance
            .game_dir
            .join(format!("{}.disabled", target.relative_path));
        if release == "ver-001" {
            assert!(result.unwrap_err().message.contains("ver-001"));
            assert!(!active.exists());
            assert_eq!(std::fs::read(&disabled).unwrap(), original);
            let edited = vec![b'!'; original.len()];
            std::fs::write(&disabled, &edited).unwrap();
            // A changed local file is no longer the known conflicting
            // release. Moving it must not make a compatibility promise.
            assert!(app.set_resource_enabled(toggle(true)).unwrap().enabled);
            assert_eq!(std::fs::read(active).unwrap(), edited);
        } else {
            assert!(result.unwrap().enabled);
            assert!(!disabled.exists());
            assert_eq!(std::fs::read(active).unwrap(), original);
        }
    }
}

#[tokio::test]
async fn an_update_is_checked_against_the_resulting_enabled_set_before_download() {
    for (kind, pin) in [("required", "ver-001"), ("incompatible", "ver-002")] {
        let fixture = ModUpdateFixture::new().await;
        publish_dependent_pinned(&fixture.source, kind, pin);
        let dependent = fixture
            .app
            .install_resource(dependent_request(&fixture.update.instance_id))
            .await
            .unwrap()
            .receipt;
        let result = fixture
            .app
            .apply_local_mod_update(fixture.update.clone())
            .await;
        assert!(result.unwrap_err().message.contains(pin));
        assert_eq!(fixture.source.hits(UPDATE_ROUTE), 0);
        let target = fixture.game_dir.join(&fixture.receipt.relative_path);
        assert_eq!(std::fs::read(&target).unwrap(), OLD_MOD);
        fixture
            .app
            .set_resource_enabled(ResourceSetEnabledRequest {
                instance_id: fixture.update.instance_id.clone(),
                receipt_id: dependent.receipt_id,
                enabled: false,
            })
            .unwrap();
        assert!(
            fixture
                .app
                .apply_local_mod_update(fixture.update)
                .await
                .unwrap()
                .row
                .enabled
        );
        assert_eq!(std::fs::read(&target).unwrap(), NEW_MOD);
    }
}

#[tokio::test]
async fn a_modified_dependency_is_unverified_not_a_confirmed_conflict_or_match() {
    use ylmcl_contract::{
        player::{PlayerRequest, PlayerResult},
        DependencyState,
    };
    let (source, _directory, app, instance_id, _) = installed_fixture().await;
    let path = app
        .instance(&instance_id)
        .unwrap()
        .game_dir
        .join("mods/example-mod.jar");
    let len = std::fs::metadata(&path).unwrap().len() as usize;
    std::fs::write(&path, vec![b'!'; len]).unwrap();
    publish_dependent(&source, "incompatible");
    let PlayerResult::Resource(quote) = app
        .player_tool(PlayerRequest::ResourceCost {
            request: dependent_request(&instance_id),
        })
        .await
        .unwrap()
    else {
        panic!("wrong quote kind")
    };
    assert!(quote.conflicts.is_empty());
    assert_eq!(quote.dependencies[0].state, DependencyState::Unverified);
    assert!(quote
        .unknown
        .iter()
        .any(|message| message.contains("无法用来源收据验证")));
    publish_dependent(&source, "required");
    let result = app.install_resource(dependent_request(&instance_id)).await;
    assert!(result
        .unwrap_err()
        .message
        .contains("matching source receipt"));
    assert_eq!(source.hits("/files/dependent.jar"), 0);
}

#[tokio::test]
async fn dual_mod_copies_block_both_directions_and_both_entry_points() {
    use ylmcl_contract::{ListLocalModsRequest, SetLocalModEnabledRequest};
    let (source, _directory, app, instance_id, receipt_id) = installed_fixture().await;
    let _ = source;
    let game = app.instance(&instance_id).unwrap().game_dir;
    let managed = game.join("mods/example-mod.jar");
    let managed_other = game.join("mods/example-mod.jar.disabled");
    let local = game.join("mods/player.jar");
    let local_other = game.join("mods/player.jar.disabled");
    let original = std::fs::read(&managed).unwrap();
    std::fs::write(&managed_other, b"managed sibling").unwrap();
    std::fs::write(&local, b"local active").unwrap();
    std::fs::write(&local_other, b"local sibling").unwrap();
    let rows = app
        .list_local_mods(ListLocalModsRequest {
            instance_id: instance_id.clone(),
        })
        .unwrap()
        .rows;
    for desired in [false, true] {
        let err = app
            .set_resource_enabled(ResourceSetEnabledRequest {
                instance_id: instance_id.clone(),
                receipt_id: receipt_id.clone(),
                enabled: desired,
            })
            .unwrap_err();
        assert!(err.message.contains("同时存在"));
        for row in &rows {
            let err = app
                .set_local_mod_enabled(SetLocalModEnabledRequest {
                    instance_id: instance_id.clone(),
                    row_id: row.row_id.clone(),
                    enabled: desired,
                })
                .unwrap_err();
            assert!(err.message.contains("同时存在"));
        }
    }
    assert_eq!(std::fs::read(managed).unwrap(), original);
    assert_eq!(std::fs::read(managed_other).unwrap(), b"managed sibling");
    assert_eq!(std::fs::read(local).unwrap(), b"local active");
    assert_eq!(std::fs::read(local_other).unwrap(), b"local sibling");
    assert!(app.list_installed_resources(&instance_id).unwrap().receipts[0].enabled);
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
async fn cancelling_a_durable_task_releases_the_instance_scope_after_it_settles() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let app = service(&source, &directory.path().join("data"));
    let instance = installed_instance(&app, mod_instance("Cancelled", "1.20.1"));
    let task = app
        .start_download(ylmcl_contract::DownloadRecipe::Resource(request(
            &instance.id,
            None,
        )))
        .unwrap();
    app.control_download(&task.task_id, ylmcl_contract::DownloadAction::Cancel)
        .unwrap();
    let settled = app.wait_download(&task.task_id).await.unwrap();
    assert_eq!(settled.state, ylmcl_contract::DownloadTaskState::Cancelled);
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
        update_from: None,
        source: Default::default(),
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
async fn confirmed_platform_upgrade_uses_the_same_reconciliation_and_origin_receipt() {
    use std::io::Write;
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data = directory.path().join("data");
    let app = service(&source, &data);
    for id in ["pack-ver-001", "pack-ver-002"] {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("modrinth.index.json", options).unwrap();
        zip.write_all(
            json!({"formatVersion":1,"game":"minecraft","versionId":id,
            "dependencies":{"minecraft":"1.20.1"},"files":[]})
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        zip.start_file("overrides/mods/fixture.jar", options)
            .unwrap();
        zip.write_all(b"unchanged pack mod").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let route = format!("/files/{id}.mrpack");
        source.json(
            &format!("/v2/version/{id}"),
            &json!({
                "id": id, "project_id": "proj-pack", "game_versions": ["1.20.1"],
                "loaders": [], "dependencies": [], "files": [{"primary": true,
                "filename": format!("{id}.mrpack"), "url": source.url(&route),
                "size": bytes.len(), "hashes": {"sha1":sha1_of(&bytes)}}]
            }),
        );
        source.bytes(&route, bytes);
    }
    let prior = app
        .install_modpack(pack_request(None))
        .await
        .unwrap()
        .instance;
    let mods = app
        .list_local_mods(ylmcl_contract::ListLocalModsRequest {
            instance_id: prior.id.clone(),
        })
        .unwrap();
    app.remove_local_mod(ylmcl_contract::RemoveLocalModRequest {
        instance_id: prior.id.clone(),
        row_id: mods.rows[0].row_id.clone(),
        confirmation: app
            .local_mod_remove_preview(&prior.id, &mods.rows[0].row_id)
            .unwrap()
            .confirmation,
    })
    .unwrap();
    let mut next = pack_request(None);
    next.file_id = "pack-ver-002".to_string();
    let review = app
        .preview_online_pack_update(&prior.id, next.clone())
        .await
        .unwrap();
    let mut binding = review.binding;
    binding.merge_token = Some(review.merge_token.unwrap());
    next.update_from = Some(binding);
    let installed = app.install_modpack(next).await.unwrap().instance;
    assert_ne!(installed.id, prior.id);
    assert!(!installed.game_dir.join("mods/fixture.jar").exists());
    assert!(app
        .pack_repair_preview(&installed.id)
        .await
        .unwrap()
        .unwrap()
        .missing
        .is_empty());
    assert_eq!(
        app.platform_pack_origin(&installed.id)
            .unwrap()
            .unwrap()
            .file_id,
        "pack-ver-002"
    );
}

#[tokio::test]
async fn concurrent_online_imports_share_one_verified_container_download() {
    use std::io::Write;

    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let cache = directory.path().join("cache");
    let app = service(&source, &data_dir);
    let mut settings = ylmcl_contract::LauncherSettings::default();
    settings.download.cache_dir = Some(cache.clone());
    app.set_launcher_settings(ylmcl_contract::SetLauncherSettingsRequest { settings })
        .unwrap();

    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    archive
        .start_file(
            "modrinth.index.json",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
    archive.write_all(json!({
        "formatVersion": 1, "game": "minecraft", "versionId": "fixture-1", "name": "Online fixture",
        "dependencies": {"minecraft": "1.20.1"}, "files": []
    }).to_string().as_bytes()).unwrap();
    let bytes = archive.finish().unwrap().into_inner();
    let sha1 = sha1_of(&bytes);
    let route = "/files/example-pack.mrpack";
    source.json(
        "/v2/version/pack-ver-001",
        &json!({
            "id": "pack-ver-001", "project_id": "proj-pack", "game_versions": ["1.20.1"],
            "loaders": [], "dependencies": [], "files": [{"primary": true,
                "filename": "example-pack.mrpack", "url": source.url(route), "size": bytes.len(),
                "hashes": {"sha1": sha1}}]
        }),
    );
    source.bytes(route, bytes.clone());

    let mut second = pack_request(Some(sha1.clone()));
    second.name = Some("Second pack".into());
    let (first, second) = tokio::join!(
        app.install_modpack(pack_request(Some(sha1.clone()))),
        app.install_modpack(second)
    );
    let first = first.unwrap();
    assert_ne!(first.instance.id, second.unwrap().instance.id);
    let expected = pack_request(None);
    let origin = app
        .platform_pack_origin(&first.instance.id)
        .unwrap()
        .unwrap();
    assert_eq!(origin.source, expected.source);
    assert_eq!(origin.project_id, expected.project_id);
    assert_eq!(origin.file_id, expected.file_id);
    assert_eq!(origin.archive_sha1, sha1);
    // Neither the archive nor this mock catalog supplied an icon. The UI can
    // still reuse previously seen art by exact identity even for a renamed copy.
    assert_eq!(
        app.version_cover(&first.instance.id)
            .unwrap()
            .platform
            .as_ref(),
        Some(&origin)
    );
    assert!(
        !app.pack_repair_preview(&first.instance.id)
            .await
            .unwrap()
            .unwrap()
            .retained
    );
    assert_eq!(source.hits(route), 1);
    assert_eq!(
        std::fs::read(cache.join(format!("{sha1}.blob"))).unwrap(),
        bytes
    );
    assert!(!data_dir
        .join("acquisition/downloads")
        .join(format!("{sha1}.mrpack"))
        .exists());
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
async fn a_new_session_lock_during_download_prevents_datapack_publication() {
    let source = MockSource::start().await;
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    let app = service(&source, &data_dir);
    let instance = installed_instance(&app, mod_instance("Worlds", "1.20.1"));
    let bytes = vec![9; 256 * 1024];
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
            &source.url("/slow/example-mod.jar"),
            &sha1,
            bytes.len(),
        ),
    );
    source.bytes("/slow/example-mod.jar", bytes);

    let world = instance.game_dir.join("saves/岛屿");
    std::fs::create_dir_all(&world).unwrap();
    std::fs::write(world.join("level.dat"), b"original").unwrap();
    let req = || {
        with_target(
            &instance.id,
            ResourceInstallTarget::DataPacks {
                instance_id: instance.id.clone(),
                world_id: "岛屿".into(),
            },
        )
    };
    let choice = app
        .review_resource_worlds(&instance.id)
        .unwrap()
        .pop()
        .unwrap();
    let task = app.start_data_pack_download(req(), choice).unwrap();
    let target = world.join("datapacks/example-mod.zip");
    let partial = ylmcl_download::part_path(&target);
    tokio::time::timeout(Duration::from_secs(6), async {
        while !std::fs::metadata(&partial).is_ok_and(|meta| meta.len() > 0) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let lock = std::fs::File::create(world.join("session.lock")).unwrap();
    lock.try_lock().unwrap();
    let done = app.wait_download(&task.task_id).await.unwrap();
    assert_eq!(done.state, ylmcl_contract::DownloadTaskState::Failed);
    assert!(!target.exists());
    assert!(receipts(&data_dir).is_empty());
    assert_eq!(std::fs::read(world.join("level.dat")).unwrap(), b"original");
    drop(lock);
    app.retry_download(&task.task_id).unwrap();
    let done = app.wait_download(&task.task_id).await.unwrap();
    assert_eq!(done.state, ylmcl_contract::DownloadTaskState::Succeeded);
    assert_eq!(std::fs::read(&target).unwrap(), vec![9; 256 * 1024]);
}

#[tokio::test]
async fn a_locked_world_rejects_datapack_writes_before_creating_any_files() {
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

    let world = instance.game_dir.join("saves/岛屿");
    std::fs::create_dir_all(&world).unwrap();
    std::fs::write(world.join("level.dat"), b"original").unwrap();
    let req = || {
        with_target(
            &instance.id,
            ResourceInstallTarget::DataPacks {
                instance_id: instance.id.clone(),
                world_id: "岛屿".into(),
            },
        )
    };
    let lock = std::fs::File::create(world.join("session.lock")).unwrap();
    lock.try_lock().unwrap();
    let choice = app
        .review_resource_worlds(&instance.id)
        .unwrap()
        .pop()
        .unwrap();
    // Even a same-length swap inside an unchanged directory supersedes the preview.
    std::fs::rename(world.join("level.dat"), world.join("level.dat_old")).unwrap();
    std::fs::write(world.join("level.dat"), b"replaced").unwrap();
    assert!(app.start_data_pack_download(req(), choice).is_err());
    assert!(!world.join("datapacks").exists());
    std::fs::remove_file(world.join("level.dat")).unwrap();
    std::fs::rename(world.join("level.dat_old"), world.join("level.dat")).unwrap();
    let choice = app
        .review_resource_worlds(&instance.id)
        .unwrap()
        .pop()
        .unwrap();
    let started = app.start_data_pack_download(req(), choice.clone()).unwrap();
    let blocked = app.wait_download(&started.task_id).await.unwrap();
    assert_eq!(blocked.state, ylmcl_contract::DownloadTaskState::Failed);
    assert!(
        !world.join("datapacks").exists(),
        "a running world must not get new packs"
    );
    drop(lock);
    let old = world.with_file_name("original");
    let replacement = world.with_file_name("replacement");
    std::fs::rename(&world, &old).unwrap();
    std::fs::create_dir(&world).unwrap();
    std::fs::write(world.join("level.dat"), b"replacement").unwrap();
    assert!(app.start_data_pack_download(req(), choice.clone()).is_err());
    drop(app);
    let app = service(&source, &data_dir);
    app.retry_download(&started.task_id).unwrap();
    let retried = app.wait_download(&started.task_id).await.unwrap();
    assert_eq!(retried.state, ylmcl_contract::DownloadTaskState::Failed);
    assert!(!world.join("datapacks").exists());
    std::fs::rename(&world, &replacement).unwrap();
    std::fs::rename(&old, &world).unwrap();
    let installed = app.install_resource(req()).await.unwrap();
    let current = world.join("datapacks/example-mod.zip");
    // A later save must not invalidate a completed installation.
    std::fs::write(world.join("level.dat"), b"new progress").unwrap();
    app.toggle_reviewed_resource(&installed.receipt).unwrap();
    let disabled = app
        .list_installed_resources(&instance.id)
        .unwrap()
        .receipts
        .remove(0);
    app.toggle_reviewed_resource(&disabled).unwrap();
    let lock = std::fs::File::open(world.join("session.lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(app.toggle_reviewed_resource(&installed.receipt).is_err());
    assert!(app.remove_reviewed_resource(&installed.receipt).is_err());
    assert_eq!(std::fs::read(&current).unwrap(), b"datapack");
    assert_eq!(
        std::fs::read(world.join("level.dat")).unwrap(),
        b"new progress"
    );
    drop(lock);
    std::fs::rename(&world, &old).unwrap();
    std::fs::rename(&replacement, &world).unwrap();
    std::fs::create_dir(world.join("datapacks")).unwrap();
    std::fs::write(&current, b"datapack").unwrap();
    assert!(app.remove_reviewed_resource(&installed.receipt).is_err());
    assert!(app.toggle_reviewed_resource(&installed.receipt).is_err());
    assert_eq!(std::fs::read(&current).unwrap(), b"datapack");
    std::fs::rename(&world, &replacement).unwrap();
    std::fs::rename(&old, &world).unwrap();
    app.remove_reviewed_resource(&installed.receipt).unwrap();
    assert!(!current.exists());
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
        missing_world.message.contains("找不到目标世界「My World」"),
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

#[tokio::test]
async fn confirmed_mod_removal_refuses_same_length_replacements_and_preserves_normal_remove() {
    let source = MockSource::start().await;
    let data = tempfile::tempdir().unwrap();
    let app = service(&source, data.path());
    let inst = installed_instance(&app, mod_instance("confirm", "1.20.1"));
    let mods = inst.game_dir.join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    let path = mods.join("mine.jar");
    std::fs::write(&path, b"old").unwrap();
    let listing = app
        .list_local_mods(ylmcl_contract::ListLocalModsRequest {
            instance_id: inst.id.clone(),
        })
        .unwrap();
    let row = &listing.rows[0].row_id;
    let observe = || {
        app.local_mod_remove_preview(&inst.id, row)
            .unwrap()
            .confirmation
    };
    let remove = |confirmation| {
        app.remove_local_mod(ylmcl_contract::RemoveLocalModRequest {
            instance_id: inst.id.clone(),
            row_id: row.clone(),
            confirmation,
        })
    };
    let stale = observe();
    std::fs::write(&path, b"new").unwrap();
    assert!(
        remove(stale).is_err(),
        "in-place content changed with the same size"
    );
    let stale = observe();
    std::fs::rename(&path, mods.join("away")).unwrap();
    std::fs::write(&path, b"new").unwrap();
    assert!(
        remove(stale).is_err(),
        "same bytes at the path are a different file object"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    assert!(remove(observe()).unwrap().removed);
    assert!(!path.exists());
    assert_eq!(std::fs::read(mods.join("away")).unwrap(), b"new");
}

#[tokio::test]
async fn reverse_dependency_warning_is_specific_without_vetoing_player_edits() {
    use ylmcl_contract::{
        ListLocalModsRequest, RemoveLocalModRequest, ResourceHandleRequest,
        ResourceSetEnabledRequest, SetLocalModEnabledRequest,
    };

    for action in [
        "resource-disable",
        "mod-disable",
        "resource-remove",
        "mod-remove",
    ] {
        for state in ["verified", "edited", "disabled", "unrelated"] {
            let (source, _temp, app, id, target) = installed_fixture().await;
            if state == "unrelated" {
                publish_dependent_declaration(&source, json!([]));
            } else {
                publish_dependent(&source, "required");
            }
            let dependent = app
                .install_resource(dependent_request(&id))
                .await
                .unwrap()
                .receipt;
            let game = app.instance(&id).unwrap().game_dir;
            let active = game.join(&dependent.relative_path);
            let holder = if state == "disabled" {
                app.set_resource_enabled(ResourceSetEnabledRequest {
                    instance_id: id.clone(),
                    receipt_id: dependent.receipt_id.clone(),
                    enabled: false,
                })
                .unwrap();
                game.join(format!("{}.disabled", dependent.relative_path))
            } else {
                active
            };
            let source_bytes = std::fs::read(&holder).unwrap();
            let bytes = if state == "verified" {
                source_bytes.clone()
            } else {
                vec![b'!'; source_bytes.len()]
            };
            std::fs::write(&holder, &bytes).unwrap();
            let listing = app
                .list_local_mods(ListLocalModsRequest {
                    instance_id: id.clone(),
                })
                .unwrap();
            let row = listing
                .rows
                .iter()
                .find(|r| r.receipt_id.as_deref() == Some(&target))
                .unwrap();
            let b_path = row.disk_path.clone();
            let result = match action {
                "resource-disable" => app
                    .set_resource_enabled(ResourceSetEnabledRequest {
                        instance_id: id.clone(),
                        receipt_id: target.clone(),
                        enabled: false,
                    })
                    .map(|outcome| outcome.dependency_warnings),
                "mod-disable" => app
                    .set_local_mod_enabled(SetLocalModEnabledRequest {
                        instance_id: id.clone(),
                        row_id: row.row_id.clone(),
                        enabled: false,
                    })
                    .map(|outcome| outcome.dependency_warnings),
                "resource-remove" => app
                    .remove_resource(ResourceHandleRequest {
                        instance_id: id.clone(),
                        receipt_id: target.clone(),
                    })
                    .map(|outcome| outcome.dependency_warnings),
                _ => {
                    let preview = app.local_mod_remove_preview(&id, &row.row_id).unwrap();
                    app.remove_local_mod(RemoveLocalModRequest {
                        instance_id: id.clone(),
                        row_id: row.row_id.clone(),
                        confirmation: preview.confirmation,
                    })
                    .map(|outcome| outcome.dependency_warnings)
                }
            };
            if state == "verified" {
                assert!(
                    result.is_err(),
                    "{action} must protect the known active dependent"
                );
                assert!(b_path.exists());
            } else {
                let warnings = result.unwrap();
                assert!(!b_path.exists(), "{action} was not confirmed");
                if state == "edited" {
                    assert_eq!(warnings.len(), 1, "{action}");
                    assert!(
                        warnings[0].contains("dependent.jar") && warnings[0].contains("ver-001"),
                        "{warnings:?}"
                    );
                } else {
                    assert!(warnings.is_empty(), "{action}/{state}: {warnings:?}");
                }
            }
            assert_eq!(std::fs::read(&holder).unwrap(), bytes);
        }
    }
}
