//! Controlled-source tests for the M5-2B-1 catalog.
//!
//! Every case drives `AppService` (the same entry the CLI/Tauri shells call)
//! against a local HTTP fixture. These are controlled transport/response
//! proofs, not real public-source evidence: the two are reported separately.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    AcquisitionAvailability, AcquisitionFailureReason, CatalogSnapshot, ComponentCatalogRequest,
    ErrorCode, GameCatalogRequest, GameReleaseChannel,
};

#[derive(Clone)]
struct Route {
    status: u16,
    body: Vec<u8>,
}

struct MockServer {
    base: String,
    routes: Arc<Mutex<HashMap<String, Route>>>,
    hits: Arc<Mutex<HashMap<String, usize>>>,
    task: JoinHandle<()>,
}

impl MockServer {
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

    fn set(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.set_status(path, 200, body);
    }

    fn set_status(&self, path: &str, status: u16, body: impl Into<Vec<u8>>) {
        self.routes.lock().unwrap().insert(
            path.to_string(),
            Route {
                status,
                body: body.into(),
            },
        );
    }

    fn hits(&self, path: &str) -> usize {
        self.hits.lock().unwrap().get(path).copied().unwrap_or(0)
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
    let route = routes.lock().unwrap().get(&path).cloned();
    let (status, body) = match route {
        Some(route) => (route.status, route.body),
        None => (404_u16, b"not found".to_vec()),
    };
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nDate: Wed, 04 Nov 2026 12:00:00 GMT\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(&body).await?;
    socket.flush().await
}

fn manifest() -> Value {
    json!({
        "latest": {"release": "1.20.1", "snapshot": "26w01a"},
        "versions": [
            {
                "id": "1.20.1", "type": "release",
                "url": "https://example.test/1.20.1.json",
                "releaseTime": "2023-06-12T08:59:15+00:00"
            },
            {
                "id": "26w01a", "type": "snapshot",
                "url": "https://example.test/26w01a.json",
                "releaseTime": "2026-01-07T12:00:00+00:00"
            }
        ]
    })
}

fn fabric_versions() -> Value {
    json!([
        {"loader": {"version": "0.20.1", "stable": true}, "intermediary": {"version": "1.20.1"}},
        {"loader": {"version": "0.20.0", "stable": true}, "intermediary": {"version": "1.20.1"}},
        {"loader": {"version": "0.20.1", "stable": true}, "intermediary": {"version": "1.20.1"}}
    ])
}

fn service(server: &MockServer) -> AppService {
    for path in [
        "/forge/net/minecraftforge/forge/maven-metadata.xml",
        "/neo/net/neoforged/neoforge/maven-metadata.xml",
    ] {
        server
            .routes
            .lock()
            .unwrap()
            .entry(path.to_string())
            .or_insert(Route {
                status: 200,
                body: b"<metadata><versioning><versions></versions></versioning></metadata>"
                    .to_vec(),
            });
    }
    AppService::new(AppConfig {
        manifest_url: server.url("/manifest.json"),
        fabric_meta_url: server.url("/loader"),
        forge_maven_url: server.url("/forge"),
        neoforge_maven_url: server.url("/neo"),
        http_timeout: Duration::from_secs(5),
        ..AppConfig::default()
    })
    .unwrap()
}

fn component_request(version: &str) -> ComponentCatalogRequest {
    ComponentCatalogRequest {
        game_version: version.to_string(),
        component_ids: Vec::new(),
    }
}

fn prepare(server: &MockServer, fabric_status: u16, fabric_body: Vec<u8>) {
    server.set("/manifest.json", manifest().to_string());
    server.set(
        "/forge/net/minecraftforge/forge/maven-metadata.xml",
        "<metadata><versioning><versions></versions></versioning></metadata>",
    );
    server.set(
        "/neo/net/neoforged/neoforge/maven-metadata.xml",
        "<metadata><versioning><versions></versions></versioning></metadata>",
    );
    server.set_status("/loader/1.20.1", fabric_status, fabric_body);
}

fn fabric(snapshot: &CatalogSnapshot) -> &ylmcl_contract::ComponentCatalogEntry {
    snapshot
        .components
        .iter()
        .find(|entry| entry.id == "fabric")
        .expect("the real source entry must be present")
}

#[tokio::test]
async fn the_game_catalog_is_projected_from_the_official_manifest() {
    let server = MockServer::start().await;
    server.set("/manifest.json", manifest().to_string());
    let snapshot = service(&server)
        .game_catalog(GameCatalogRequest::default())
        .await
        .unwrap();
    snapshot.validate().unwrap();
    assert_eq!(snapshot.source_id, "mojang-version-manifest-v2");
    assert_eq!(snapshot.versions.len(), 2);
    assert_eq!(snapshot.versions[0].id, "26w01a", "sorted by releaseTime");
    assert_eq!(snapshot.versions[0].channel, GameReleaseChannel::Snapshot);
    assert_eq!(snapshot.versions[1].channel, GameReleaseChannel::Release);
    assert_eq!(snapshot.as_of.as_deref(), Some("2026-01-07T12:00:00+00:00"));
    assert_eq!(snapshot.latest_release.as_deref(), Some("1.20.1"));
    assert_eq!(
        snapshot
            .selected(&GameCatalogRequest {
                channel: Some(GameReleaseChannel::Release),
                limit: None,
            })
            .count(),
        1
    );
}

#[tokio::test]
async fn a_failed_manifest_is_an_error_not_an_empty_game_catalog() {
    let server = MockServer::start().await;
    server.set_status("/manifest.json", 500, "unavailable");
    let error = service(&server)
        .game_catalog(GameCatalogRequest::default())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NetworkFailed);
    assert!(error.message.contains("500"), "{error}");
}

#[tokio::test]
async fn a_manifest_without_versions_is_reported_as_a_source_failure() {
    let server = MockServer::start().await;
    server.set("/manifest.json", "{}");
    let error = service(&server)
        .game_catalog(GameCatalogRequest::default())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NetworkFailed);
    assert!(error.message.contains("source failure"), "{error}");
}

#[tokio::test]
async fn real_component_versions_come_from_the_source_and_coverage_is_honest() {
    let server = MockServer::start().await;
    prepare(&server, 200, fabric_versions().to_string().into_bytes());
    let snapshot = service(&server)
        .component_catalog(component_request("1.20.1"))
        .await
        .unwrap();
    snapshot.validate().unwrap();
    assert_eq!(snapshot.game_version, "1.20.1");
    assert_eq!(snapshot.source_id, "fabric-meta");
    assert_eq!(
        snapshot.as_of.as_deref(),
        Some("Wed, 04 Nov 2026 12:00:00 GMT"),
        "source-declared freshness, not a local clock"
    );
    assert!(snapshot.failures.is_empty());
    let entry = fabric(&snapshot);
    assert_eq!(
        entry.versions,
        vec!["0.20.1", "0.20.0"],
        "dedup + source order"
    );
    // M0: real releases + an existing install path are an *attempt*, not
    // full-flow verified support. The structured flag carries that meaning.
    assert_eq!(
        entry.availability,
        AcquisitionAvailability::CompatibilityUnknown
    );
    assert!(!entry.availability.is_installable());
    assert_eq!(entry.installable, Some(true));
    assert!(entry.can_try_install());
    assert_eq!(entry.source_id, "fabric-meta");

    let ids: Vec<&str> = snapshot
        .components
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    for expected in ["forge", "neoforge", "quilt"] {
        assert!(
            ids.contains(&expected),
            "registry coverage missing {expected}"
        );
    }
    for entry in snapshot
        .components
        .iter()
        .filter(|entry| entry.id != "fabric")
    {
        assert!(
            entry.versions.is_empty(),
            "no invented versions for {entry:?}"
        );
        assert_ne!(entry.availability, AcquisitionAvailability::Supported);
        assert_eq!(
            entry.source_id,
            match entry.id.as_str() {
                "forge" => "forge-maven",
                "neoforge" => "neoforge-maven",
                _ => "launcher-loader-registry",
            }
        );
    }
    assert_eq!(
        snapshot
            .components
            .iter()
            .find(|entry| entry.id == "quilt")
            .unwrap()
            .availability,
        AcquisitionAvailability::NotAdapted
    );
    assert_eq!(
        snapshot
            .components
            .iter()
            .find(|entry| entry.id == "forge")
            .unwrap()
            .availability,
        AcquisitionAvailability::NotReleasedForGameVersion
    );
    assert!(!snapshot.selection_is_stale("1.20.1"));
    assert!(snapshot.selection_is_stale("1.20.2"));
}

#[tokio::test]
async fn an_empty_source_array_means_no_release_for_this_version() {
    let server = MockServer::start().await;
    prepare(&server, 200, b"[]".to_vec());
    let snapshot = service(&server)
        .component_catalog(component_request("1.20.1"))
        .await
        .unwrap();
    snapshot.validate().unwrap();
    assert_eq!(
        fabric(&snapshot).availability,
        AcquisitionAvailability::NotReleasedForGameVersion
    );
    assert!(fabric(&snapshot).versions.is_empty());
    assert!(snapshot.failures.is_empty());
}

#[tokio::test]
async fn a_404_from_the_source_means_no_release_not_an_empty_result() {
    let server = MockServer::start().await;
    prepare(&server, 404, b"not found".to_vec());
    let snapshot = service(&server)
        .component_catalog(component_request("1.20.1"))
        .await
        .unwrap();
    assert_eq!(
        fabric(&snapshot).availability,
        AcquisitionAvailability::NotReleasedForGameVersion
    );
    assert!(snapshot
        .components
        .iter()
        .any(|entry| entry.availability == AcquisitionAvailability::NotAdapted));
}

#[tokio::test]
async fn a_rate_limit_is_source_restricted_with_a_machine_readable_failure() {
    let server = MockServer::start().await;
    prepare(&server, 429, b"slow down".to_vec());
    let snapshot = service(&server)
        .component_catalog(component_request("1.20.1"))
        .await
        .unwrap();
    assert_eq!(
        fabric(&snapshot).availability,
        AcquisitionAvailability::SourceRestricted
    );
    assert_eq!(snapshot.failures.len(), 1);
    assert_eq!(
        snapshot.failures[0].reason,
        AcquisitionFailureReason::SourceRestricted
    );
    assert_eq!(snapshot.failures[0].code, ErrorCode::InstallFailed);
    assert!(snapshot.failures[0].message.contains("429"));
    assert!(fabric(&snapshot).versions.is_empty());
}

#[tokio::test]
async fn malformed_source_json_is_compatibility_unknown_not_an_empty_result() {
    let server = MockServer::start().await;
    prepare(&server, 200, b"this is not json".to_vec());
    let snapshot = service(&server)
        .component_catalog(component_request("1.20.1"))
        .await
        .unwrap();
    snapshot.validate().unwrap();
    assert_eq!(
        fabric(&snapshot).availability,
        AcquisitionAvailability::CompatibilityUnknown
    );
    assert_eq!(snapshot.failures.len(), 1);
    assert_eq!(
        snapshot.failures[0].reason,
        AcquisitionFailureReason::CatalogResponseInvalid
    );
    assert_eq!(snapshot.failures[0].code, ErrorCode::NetworkFailed);
}

#[tokio::test]
async fn a_transport_failure_is_a_top_level_error_not_an_empty_catalog() {
    let server = MockServer::start().await;
    prepare(&server, 500, b"down".to_vec());
    let error = service(&server)
        .component_catalog(component_request("1.20.1"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NetworkFailed);
    assert!(
        error.message.contains("empty result is not a substitute"),
        "{error}"
    );
    assert_eq!(server.hits("/manifest.json"), 1, "the manifest did succeed");
    assert_eq!(server.hits("/loader/1.20.1"), 1);
}

#[tokio::test]
async fn an_unknown_game_version_is_refused_before_querying_the_component_source() {
    let server = MockServer::start().await;
    server.set("/manifest.json", manifest().to_string());
    let error = service(&server)
        .component_catalog(component_request("9.9.9"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(error.message.contains("not in the manifest"), "{error}");
    assert_eq!(server.hits("/loader/9.9.9"), 0);
}

#[tokio::test]
async fn a_source_answer_for_another_game_version_is_not_reused() {
    let server = MockServer::start().await;
    prepare(
        &server,
        200,
        json!([
            {"loader": {"version": "0.16.0"}, "intermediary": {"version": "1.21.1"}}
        ])
        .to_string()
        .into_bytes(),
    );
    let snapshot = service(&server)
        .component_catalog(component_request("1.20.1"))
        .await
        .unwrap();
    assert_eq!(
        fabric(&snapshot).availability,
        AcquisitionAvailability::CompatibilityUnknown
    );
    assert_eq!(
        snapshot.failures[0].reason,
        AcquisitionFailureReason::CatalogResponseInvalid
    );
}

#[tokio::test]
async fn a_component_filter_never_invents_versions_or_hits_other_sources() {
    let server = MockServer::start().await;
    prepare(&server, 200, fabric_versions().to_string().into_bytes());
    let snapshot = service(&server)
        .component_catalog(ComponentCatalogRequest {
            game_version: "1.20.1".into(),
            component_ids: vec!["quilt".into()],
        })
        .await
        .unwrap();
    snapshot.validate().unwrap();
    assert_eq!(snapshot.components.len(), 1);
    assert_eq!(snapshot.components[0].id, "quilt");
    assert_eq!(snapshot.source_id, "launcher-loader-registry");
    assert!(snapshot.components[0].versions.is_empty());
    assert_eq!(server.hits("/loader/1.20.1"), 0);
}

#[tokio::test]
async fn the_service_projects_channel_limit_and_labels_a_legitimate_empty_set() {
    let server = MockServer::start().await;
    server.set("/manifest.json", manifest().to_string());
    let app = service(&server);
    let releases = app
        .game_catalog(GameCatalogRequest {
            channel: Some(GameReleaseChannel::Release),
            limit: Some(1),
        })
        .await
        .unwrap();
    releases.validate().unwrap();
    assert_eq!(
        releases.versions.len(),
        1,
        "projection happens in the service"
    );
    assert_eq!(releases.versions[0].id, "1.20.1");
    assert!(releases.empty_reason.is_none());

    // A source that still has versions, but none matching the request, is a
    // legitimate empty answer — not a network failure.
    server.set(
        "/manifest.json",
        json!({
            "versions": [
                {"id": "1.20.1", "type": "release", "url": "https://example.test/1.20.1.json",
                 "releaseTime": "2023-06-12T08:59:15+00:00"}
            ]
        })
        .to_string(),
    );
    let empty = app
        .game_catalog(GameCatalogRequest {
            channel: Some(GameReleaseChannel::Snapshot),
            limit: None,
        })
        .await
        .unwrap();
    empty.validate().unwrap();
    assert!(empty.versions.is_empty());
    assert!(empty.empty_reason.is_some());
}

fn no_op_entries() -> Vec<u8> {
    json!([
        {"loader": {"version": "0.20.1"}, "intermediary": {"version": "0.0.0"}},
        {"loader": {"version": "0.20.0"}, "intermediary": {"version": "0.0.0"}}
    ])
    .to_string()
    .into_bytes()
}

fn refused(snapshot: &CatalogSnapshot) -> &ylmcl_contract::ComponentCatalogEntry {
    let entry = fabric(snapshot);
    assert!(
        entry.versions.is_empty(),
        "a refused answer must not carry versions"
    );
    assert_eq!(entry.installable, Some(false));
    assert!(
        snapshot
            .failures
            .iter()
            .any(|failure| failure.reason == AcquisitionFailureReason::CatalogResponseInvalid),
        "the refusal must stay a recorded, non-retryable source answer: {:?}",
        snapshot.failures
    );
    entry
}

#[tokio::test]
async fn a_no_op_catalog_does_not_download_an_installation_profile() {
    let server = MockServer::start().await;
    let mut game_manifest = manifest();
    game_manifest["latest"]["release"] = json!("26.3");
    game_manifest["versions"][0]["id"] = json!("26.3");
    server.set("/manifest.json", game_manifest.to_string());
    server.set("/loader/26.3", no_op_entries());
    // No profile route exists. Browsing still works and leaves actual profile
    // validation to installation instead of adding another network dependency.
    let snapshot = service(&server)
        .component_catalog(component_request("26.3"))
        .await
        .unwrap();
    snapshot.validate().unwrap();
    let entry = fabric(&snapshot);
    assert_eq!(
        entry.availability,
        AcquisitionAvailability::CompatibilityUnknown
    );
    assert_eq!(entry.installable, Some(true));
    assert_eq!(
        entry.versions,
        vec!["0.20.1".to_string(), "0.20.0".to_string()]
    );
    assert!(snapshot.failures.is_empty());
    assert_eq!(server.hits("/loader/26.3"), 1);
    assert_eq!(server.hits("/loader/26.3/0.20.1/profile/json"), 0);
}

#[tokio::test]
async fn a_mixed_answer_is_refused_instead_of_becoming_no_release() {
    // A genuine no-op entry must not mask a real mapping for another game.
    let server = MockServer::start().await;
    prepare(
        &server,
        200,
        json!([
            {"loader": {"version": "0.20.1"}, "intermediary": {"version": "0.0.0"}},
            {"loader": {"version": "0.19.0"}, "intermediary": {"version": "1.21.1"}}
        ])
        .to_string()
        .into_bytes(),
    );
    let snapshot = service(&server)
        .component_catalog(component_request("1.20.1"))
        .await
        .unwrap();
    let entry = refused(&snapshot);
    assert_ne!(
        entry.availability,
        AcquisitionAvailability::NotReleasedForGameVersion
    );
    assert!(
        server.hits("/loader/1.20.1/0.20.1/profile/json") == 0,
        "a mixed answer is refused before it is explained as a no-op"
    );
}

#[tokio::test]
async fn an_old_obfuscated_answer_still_needs_the_exact_game_mapping() {
    // The legacy rule is untouched: a real mapping named after another game is
    // a mismatch, whether or not the profile would look plausible.
    let server = MockServer::start().await;
    prepare(
        &server,
        200,
        json!([
            {"loader": {"version": "0.16.0"}, "intermediary": {"version": "1.21.1"}}
        ])
        .to_string()
        .into_bytes(),
    );
    let snapshot = service(&server)
        .component_catalog(component_request("1.20.1"))
        .await
        .unwrap();
    let entry = refused(&snapshot);
    assert_ne!(
        entry.availability,
        AcquisitionAvailability::NotReleasedForGameVersion
    );
}

#[tokio::test]
async fn maven_catalogs_filter_exact_game_and_preserve_fabric_release_facts() {
    let server = MockServer::start().await;
    prepare(&server, 200, fabric_versions().to_string().into_bytes());
    server.set("/forge/net/minecraftforge/forge/maven-metadata.xml", "<metadata><versioning><versions><version>1.20.1-47.1.0</version><version>1.20.10-99.0.0</version><version>1.20.1-47.2.0</version></versions></versioning></metadata>");
    let app = service(&server);
    let snapshot = app
        .component_catalog(component_request("1.20.1"))
        .await
        .unwrap();
    let forge = snapshot
        .components
        .iter()
        .find(|item| item.id == "forge")
        .unwrap();
    assert_eq!(forge.versions, vec!["47.2.0", "47.1.0"]);
    assert!(forge.can_try_install());
    assert!(
        forge.version_details.is_empty(),
        "Maven timestamps are not per-release dates"
    );
    let fabric = fabric(&snapshot);
    assert!(fabric
        .version_details
        .iter()
        .all(|item| item.release_channel.as_deref() == Some("release")));
    let neo = snapshot
        .components
        .iter()
        .find(|item| item.id == "neoforge")
        .unwrap();
    assert!(!neo.can_try_install());
}

#[tokio::test]
async fn neoforge_catalog_handles_classic_and_calendar_game_versions() {
    let server = MockServer::start().await;
    server.set(
        "/manifest.json",
        json!({"versions":[
          {"id":"1.21.1","type":"release","url":"https://example.test/a"},
          {"id":"26.2","type":"release","url":"https://example.test/b"}
        ]})
        .to_string(),
    );
    server.set("/neo/net/neoforged/neoforge/maven-metadata.xml", "<metadata><versioning><versions><version>21.1.200</version><version>21.10.1</version><version>26.2.0.67</version><version>26.2.1.1</version></versions></versioning></metadata>");
    let app = service(&server);
    for (game, expected) in [("1.21.1", "21.1.200"), ("26.2", "26.2.0.67")] {
        let snapshot = app
            .component_catalog(ComponentCatalogRequest {
                game_version: game.into(),
                component_ids: vec!["neoforge".into()],
            })
            .await
            .unwrap();
        assert_eq!(snapshot.components[0].versions, vec![expected]);
        assert!(snapshot.components[0].can_try_install());
    }
}

#[tokio::test]
async fn a_fabric_outage_does_not_hide_a_usable_forge_catalog() {
    let server = MockServer::start().await;
    prepare(&server, 500, b"offline".to_vec());
    server.set("/forge/net/minecraftforge/forge/maven-metadata.xml", "<metadata><versioning><versions><version>1.20.1-47.2.0</version></versions></versioning></metadata>");
    let snapshot = service(&server)
        .component_catalog(component_request("1.20.1"))
        .await
        .unwrap();
    assert!(snapshot
        .components
        .iter()
        .any(|entry| entry.id == "forge" && entry.can_try_install()));
    assert!(!snapshot.failures.is_empty());
}
