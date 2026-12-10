//! DOWNLOAD-PACK M2 controlled-source tests. Real public-source results are
//! reported separately; these fixtures only prove transport/shape handling.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    AcquisitionAvailability, AcquisitionCategory, DependencyKind, ErrorCode, PageRequest,
    ResourceFilesRequest, ResourceQuery,
};

type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;

struct MockSource {
    base: String,
    routes: Routes,
    task: JoinHandle<()>,
}

impl MockSource {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes: Routes = Arc::new(Mutex::new(HashMap::new()));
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
        Self { base, routes, task }
    }

    fn set(&self, path: &str, status: u16, body: impl Into<Vec<u8>>) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_string(), (status, body.into()));
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }
}

impl Drop for MockSource {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle(mut socket: TcpStream, routes: Routes) -> std::io::Result<()> {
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
    let raw_path = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string();
    let path = raw_path.split('?').next().unwrap_or("/").to_string();
    let (status, body) = routes
        .lock()
        .unwrap()
        .get(&path)
        .cloned()
        .unwrap_or((404_u16, b"not found".to_vec()));
    let reason = if status == 200 { "OK" } else { "Error" };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(&body).await
}

fn service(source: &MockSource) -> AppService {
    AppService::new(AppConfig {
        modrinth_api_url: source.url(""),
        ..AppConfig::default()
    })
    .unwrap()
}

fn query() -> ResourceQuery {
    ResourceQuery {
        source: Default::default(),
        category: AcquisitionCategory::Mod,
        search: "sodium".into(),
        game_version: Some("1.20.1".into()),
        loader: Some("fabric".into()),
        page: PageRequest {
            offset: 0,
            limit: 20,
        },
    }
}

fn files_request() -> ResourceFilesRequest {
    ResourceFilesRequest {
        source: Default::default(),
        project_id: "AANobbMI".into(),
        game_version: "1.20.1".into(),
        loader: Some("fabric".into()),
        page: PageRequest::default(),
    }
}

fn version() -> Value {
    json!({
        "id": "OihdIimA",
        "game_versions": ["1.20.1"],
        "loaders": ["fabric", "quilt"],
        "version_type": "release",
        "files": [{
            "primary": true,
            "filename": "sodium-fabric.jar",
            "size": 971552,
            "hashes": {"sha1": "bcdbf37d9494e405cba210d7a80ed58e756297b5"}
        }],
        "dependencies": [
            {"project_id": "P7dR8mSH", "dependency_type": "required"},
            {"project_id": "optional-proj", "dependency_type": "optional"},
            {"project_id": "blocked-proj", "dependency_type": "incompatible"}
        ]
    })
}

#[tokio::test]
async fn a_search_hit_keeps_its_cover_names_project_links_and_stats() {
    let source = MockSource::start().await;
    source.set(
        "/search",
        200,
        json!({
            "hits": [{
                "project_id": "AANobbMI", "slug": "sodium", "title": "Sodium",
                "icon_url": "https://cdn.modrinth.com/data/AANobbMI/icon.png",
                "date_modified": "2026-09-08T13:30:00Z", "downloads": 24888321,
                "description": "A rendering engine",
                "versions": ["1.20.1"], "categories": ["fabric", "optimization"]
            }],
            "offset": 0, "limit": 20, "total_hits": 74
        })
        .to_string(),
    );
    let result = service(&source).search_resources(query()).await.unwrap();
    assert_eq!(result.items.len(), 1);
    assert_eq!(result.items[0].project_id, "AANobbMI");
    assert_eq!(result.items[0].source_id, "modrinth-v2");
    let project = &result.items[0];
    assert_eq!(project.title, "Sodium");
    assert_eq!(project.categories, ["optimization"]);
    assert_eq!(project.loaders, ["fabric"]);
    assert_eq!(project.localized_title.as_deref(), Some("钠"));
    assert_eq!(
        project.icon_url.as_deref(),
        Some("https://cdn.modrinth.com/data/AANobbMI/icon.png")
    );
    assert_eq!(
        project.project_url.as_deref(),
        Some("https://modrinth.com/mod/sodium")
    );
    assert_eq!(
        project.mcmod_url.as_deref(),
        Some("https://www.mcmod.cn/class/2785.html")
    );
    assert_eq!(project.downloads, Some(24888321));
    assert_eq!(project.updated_at.as_deref(), Some("2026-09-08T13:30:00Z"));
    assert_eq!(result.page.total, Some(74));
    assert!(result.page.has_more);
    assert!(result.empty_reason.is_none());
}

#[tokio::test]
async fn releases_keep_the_publication_order_across_channels_and_pages() {
    let source = MockSource::start().await;
    let mut releases = Vec::new();
    for (id, channel, day, loader) in [
        ("early", "alpha", "02", "fabric"),
        ("beta", "beta", "04", "fabric"),
        ("stable", "release", "03", "fabric"),
        ("forge", "release", "05", "forge"),
    ] {
        let mut release = version();
        release["id"] = json!(id);
        release["loaders"] = json!([loader]);
        release["version_type"] = json!(channel);
        release["date_published"] = json!(format!("2026-10-{day}T00:00:00Z"));
        release["version_number"] = json!(format!("1.2-{channel}"));
        release["name"] = json!(format!("Preview {id}"));
        release["downloads"] = json!(275);
        releases.push(release);
    }
    source.set(
        "/project/AANobbMI/version",
        200,
        json!(releases).to_string(),
    );
    let app = service(&source);
    let mut request = files_request();
    request.page = PageRequest {
        offset: 0,
        limit: 2,
    };
    let first = app.list_resource_files(request.clone()).await.unwrap();
    assert_eq!(first.available_loaders, ["fabric", "forge"]);
    assert_eq!(
        first
            .files
            .iter()
            .map(|file| file.file_id.as_str())
            .collect::<Vec<_>>(),
        ["beta", "stable"]
    );
    assert_eq!(first.files[0].version_name.as_deref(), Some("Preview beta"));
    assert_eq!(first.files[0].version_number.as_deref(), Some("1.2-beta"));
    assert_eq!(first.files[0].downloads, Some(275));
    assert!(first.page.has_more);

    request.page.offset = 2;
    let last = app.list_resource_files(request).await.unwrap();
    assert_eq!(last.files[0].release_channel.as_deref(), Some("alpha"));
    assert_eq!(last.files[0].file_id, "early");
    assert!(!last.page.has_more);
}

#[tokio::test]
async fn full_search_page_without_total_can_continue_and_a_missing_endpoint_is_not_the_end() {
    let source = MockSource::start().await;
    let mut req = query();
    req.page = PageRequest {
        offset: 12,
        limit: 1,
    };
    source.set(
        "/search",
        200,
        json!({"hits":[{"project_id":"next"}]}).to_string(),
    );
    let app = service(&source);
    let result = app.search_server_extensions(req.clone()).await.unwrap();
    assert_eq!(result.page.total, None);
    assert!(result.page.has_more);
    source.set("/search", 404, "not found");
    assert!(app
        .search_server_extensions(req)
        .await
        .unwrap_err()
        .message
        .contains("404"));
}

/// Opt-in: reads the configured credential through the app and never runs the JAR.
#[tokio::test]
#[ignore = "requires a configured CurseForge key and network"]
async fn public_server_mod_curseforge_search_files_and_verified_download() {
    use ylmcl_contract::{ResourceSource, ServerExtensionChoice};
    let temp = tempfile::tempdir().unwrap();
    let app = AppService::new(AppConfig {
        data_dir: Some(temp.path().join("data")),
        ..Default::default()
    })
    .unwrap();
    let mut q = query();
    q.source = ResourceSource::CurseForge;
    q.search = "FerriteCore".into();
    let projects = app.search_server_extensions(q).await.unwrap();
    let project = projects
        .items
        .iter()
        .find(|p| p.title.to_lowercase().contains("ferritecore") && p.source_id == "curseforge-v1")
        .unwrap();
    let mut request = files_request();
    request.source = ResourceSource::CurseForge;
    request.project_id = project.project_id.clone();
    let (title, releases) = app.server_extension_files(request, None).await.unwrap();
    let file = releases
        .files
        .iter()
        .find(|f| {
            f.availability == AcquisitionAvailability::CompatibilityUnknown && f.checksum.is_some()
        })
        .unwrap();
    let choice = ServerExtensionChoice {
        source: ResourceSource::CurseForge,
        project_id: project.project_id.clone(),
        file_id: file.file_id.clone(),
        file_name: file.file_name.clone(),
        game_version: "1.20.1".into(),
        loader: "fabric".into(),
        sha1: file.checksum.as_ref().unwrap().value.clone(),
    };
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let (_, path) = app
        .fetch_server_extension(&choice, temp.path(), tx, Default::default())
        .await
        .unwrap();
    assert_eq!(ylmcl_storage::sha1_file(&path).await.unwrap(), choice.sha1);
    app.check_saved_extension_target(&choice).await.unwrap();
    println!("verified public CF mod: {title} / {}", choice.file_name);
}

/// Opt-in public data pack smoke. Reads configured credentials via AppService,
/// verifies a small ZIP, and never writes into a world.
#[tokio::test]
#[ignore = "requires a configured CurseForge key and network"]
async fn public_server_datapack_curseforge_verified_zip() {
    use ylmcl_contract::{ResourceSource, ServerExtensionChoice};
    let temp = tempfile::tempdir().unwrap();
    let app = AppService::new(AppConfig {
        data_dir: Some(temp.path().join("data")),
        ..Default::default()
    })
    .unwrap();
    let mut q = query();
    q.source = ResourceSource::CurseForge;
    q.category = AcquisitionCategory::DataPack;
    q.search.clear();
    q.loader = Some("datapack".into());
    q.game_version = Some("1.21.1".into());
    let projects = app.search_server_extensions(q).await.unwrap();
    assert_eq!(projects.category, AcquisitionCategory::DataPack);
    let mut failures = Vec::new();
    for project in projects.items.into_iter().take(8) {
        let mut request = files_request();
        request.source = ResourceSource::CurseForge;
        request.project_id = project.project_id.clone();
        request.loader = Some("datapack".into());
        request.game_version = "1.21.1".into();
        let (_, releases) = app.server_extension_files(request, None).await.unwrap();
        let Some(file) = releases.files.into_iter().find(|f| {
            f.availability == AcquisitionAvailability::CompatibilityUnknown
                && f.checksum.is_some()
                && f.size_bytes.is_some_and(|n| n > 0 && n < 8 * 1024 * 1024)
        }) else {
            continue;
        };
        assert_eq!(file.loaders, ["datapack"]);
        let choice = ServerExtensionChoice {
            source: ResourceSource::CurseForge,
            project_id: project.project_id,
            file_id: file.file_id,
            file_name: file.file_name,
            game_version: "1.21.1".into(),
            loader: "datapack".into(),
            sha1: file.checksum.unwrap().value,
        };
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        match app
            .fetch_server_extension(&choice, temp.path(), tx, Default::default())
            .await
        {
            Ok((title, path)) => {
                assert_eq!(ylmcl_storage::sha1_file(&path).await.unwrap(), choice.sha1);
                println!(
                    "verified public CF datapack: {title} / {}",
                    choice.file_name
                );
                return;
            }
            Err(e) => failures.push(e.message),
        }
    }
    panic!("no publicly downloadable verified datapack sampled: {failures:?}");
}

#[tokio::test]
async fn a_source_failure_is_an_error_not_an_empty_search_result() {
    let source = MockSource::start().await;
    source.set("/search", 429, "slow down");
    let error = service(&source)
        .search_resources(query())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InstallFailed);
    assert!(error.message.contains("429"), "{error}");
}

#[tokio::test]
async fn paper_plugin_files_keep_their_actual_platform_when_search_matches_a_family() {
    let source = MockSource::start().await;
    let app = service(&source);
    let mut request = files_request();
    request.loader = Some("paper".into());
    let mut bukkit = version();
    bukkit["loaders"] = json!(["bukkit"]);
    source.set(
        "/project/AANobbMI",
        200,
        json!({"id":"AANobbMI","title":"Tools","project_type":"mod","server_side":"required"})
            .to_string(),
    );
    source.set(
        "/project/AANobbMI/version",
        200,
        json!([bukkit, version()]).to_string(),
    );
    let (_, page) = app.server_extension_files(request, None).await.unwrap();
    page.validate().unwrap();
    assert_eq!(page.files.len(), 1);
    assert_eq!(page.files[0].loaders, ["bukkit"]);
}

#[tokio::test]
async fn concrete_files_keep_real_hash_dependencies_and_conservative_availability() {
    let source = MockSource::start().await;
    let wrong_version = json!({
        "id": "other", "game_versions": ["1.21.1"], "loaders": ["fabric"],
        "files": [{"primary": true, "filename": "wrong.jar", "hashes": {"sha1": "a"}}]
    });
    source.set(
        "/project/AANobbMI/version",
        200,
        json!([version(), wrong_version]).to_string(),
    );
    let result = service(&source)
        .list_resource_files(files_request())
        .await
        .unwrap();
    result.validate().unwrap();
    assert_eq!(
        result.files.len(),
        1,
        "a version for another game is not offered"
    );
    let file = &result.files[0];
    assert_eq!(file.file_id, "OihdIimA");
    assert_eq!(file.checksum.as_ref().unwrap().algorithm, "sha1");
    assert_eq!(
        file.checksum.as_ref().unwrap().value,
        "bcdbf37d9494e405cba210d7a80ed58e756297b5"
    );
    assert_eq!(
        file.availability,
        AcquisitionAvailability::CompatibilityUnknown,
        "discovery is not full-flow verified support"
    );
    assert!(file
        .dependencies
        .iter()
        .any(|dependency| dependency.kind == DependencyKind::Required));
    assert!(file
        .dependencies
        .iter()
        .any(|dependency| dependency.kind == DependencyKind::Incompatible));
}

#[tokio::test]
async fn no_compatible_file_is_explained_and_a_bad_answer_is_an_error() {
    let source = MockSource::start().await;
    source.set("/project/AANobbMI/version", 200, "[]");
    let result = service(&source)
        .list_resource_files(files_request())
        .await
        .unwrap();
    assert!(result.files.is_empty());
    assert!(result.empty_reason.is_some());

    source.set("/project/AANobbMI/version", 200, "not json");
    let error = service(&source)
        .list_resource_files(files_request())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NetworkFailed);
    assert!(error.message.contains("invalid json"), "{error}");
}
