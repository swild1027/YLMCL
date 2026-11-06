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
async fn a_real_search_hit_is_projected_into_the_frozen_query_shape() {
    let source = MockSource::start().await;
    source.set(
        "/search",
        200,
        json!({
            "hits": [{
                "project_id": "AANobbMI", "title": "Sodium",
                "description": "A rendering engine",
                "versions": ["1.20.1"], "categories": ["fabric"]
            }],
            "offset": 0, "limit": 20, "total_hits": 74
        })
        .to_string(),
    );
    let result = service(&source).search_resources(query()).await.unwrap();
    assert_eq!(result.items.len(), 1);
    assert_eq!(result.items[0].project_id, "AANobbMI");
    assert_eq!(result.items[0].source_id, "modrinth-v2");
    assert_eq!(result.page.total, Some(74));
    assert!(result.page.has_more);
    assert!(result.empty_reason.is_none());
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
    assert_eq!(file.checksum.algorithm, "sha1");
    assert_eq!(
        file.checksum.value,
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
