//! Only loopback metadata and fresh local test records; never use a user profile.
use gpui_kit::Result;
use serde_json::json;
use std::{io, path::Path, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    runtime::Runtime,
};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    CreateInstanceRequest, DownloadRecipe, DownloadTaskState, ImportModpackRequest,
};

pub(super) struct Fixture {
    pub service: Arc<AppService>,
    pub task: String,
    _metadata: tokio::task::JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self._metadata.abort();
    }
}

impl Fixture {
    pub fn start(runtime: &Runtime, data: &Path) -> Result<Self> {
        let (endpoint, metadata) = runtime.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            let endpoint = format!("http://{}", listener.local_addr()?);
            let task = tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(async move {
                        // Each test request is local and bounded; no forwarding.
                        let _ = tokio::time::timeout(Duration::from_secs(2), respond(stream)).await;
                    });
                }
            });
            Ok::<_, io::Error>((endpoint, task))
        })?;
        let service = Arc::new(
            AppService::new(AppConfig {
                cache: Some(data.join("cache")),
                data_dir: Some(data.to_path_buf()),
                manifest_url: format!("{endpoint}/manifest"),
                java_api_url: endpoint.clone(),
                fabric_meta_url: endpoint.clone(),
                modrinth_api_url: endpoint.clone(),
                forge_maven_url: endpoint.clone(),
                neoforge_maven_url: endpoint.clone(),
                assets_base_url: Some(endpoint),
                http_timeout: Duration::from_secs(2),
                ..Default::default()
            })
            .map_err(|e| io::Error::other(e.message))?,
        );
        // Consume the first-launch marker in our fresh profile. Calling the
        // bootstrap query does not actually start a scan of host game folders.
        service
            .version_scan_bootstrap()
            .map_err(|e| io::Error::other(e.message))?;
        for (name, version) in [
            ("林间生存 · 回放样本", "1.21.1"),
            ("岛屿建筑 · 回放样本", "1.20.1"),
        ] {
            service
                .create_instance(CreateInstanceRequest::new(name, version))
                .map_err(|e| io::Error::other(e.message))?;
        }
        let path = data.join("回放样本-损坏的整合包.mrpack");
        std::fs::write(&path, b"QA: intentionally invalid local archive")?;
        let task = runtime.block_on(async {
            let task = service
                .start_download(DownloadRecipe::PreparePack(ImportModpackRequest {
                    path,
                    keep_repair_materials: None,
                    update_from: None,
                    name: None,
                    java: None,
                }))
                .map_err(|e| io::Error::other(e.message))?;
            let id = task.task_id;
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let task = service
                        .download_status(&id)
                        .map_err(|e| io::Error::other(e.message))?;
                    if task.state == DownloadTaskState::Failed {
                        return Ok::<_, io::Error>(id);
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await?
        })?;
        Ok(Self {
            service,
            task,
            _metadata: metadata,
        })
    }
}

async fn respond(mut stream: TcpStream) -> io::Result<()> {
    let mut request = Vec::new();
    let mut chunk = [0; 1024];
    while !request.windows(4).any(|pair| pair == b"\r\n\r\n") {
        let len = stream.read(&mut chunk).await?;
        if len == 0 || request.len() + len > 8_192 {
            return Ok(());
        }
        request.extend_from_slice(&chunk[..len]);
    }
    let first = request.split(|b| *b == b'\n').next().unwrap_or_default();
    let route = std::str::from_utf8(first)
        .ok()
        .and_then(|line| line.strip_prefix("GET "))
        .and_then(|line| line.split_ascii_whitespace().next())
        .unwrap_or_default();
    let fixture_page;
    let (status, body) = match route.split('?').next().unwrap_or_default() {
        "/search" => {
            let url = reqwest::Url::parse(&format!("http://127.0.0.1{route}"))
                .map_err(io::Error::other)?;
            let number = |key, default| {
                url.query_pairs()
                    .find(|(k, _)| *k == key)
                    .and_then(|(_, value)| value.parse::<usize>().ok())
                    .unwrap_or(default)
            };
            let offset = number("offset", 0);
            let limit = number("limit", 20).min(50);
            let total = 97usize;
            let prefix = url
                .query_pairs()
                .find(|(k, _)| k == "query")
                .map_or_else(|| "feed".to_owned(), |(_, v)| v.into_owned());
            if prefix == "catalog-cancel-fixture" {
                tokio::time::sleep(Duration::from_millis(900)).await;
            } else if offset != 0 {
                tokio::time::sleep(Duration::from_millis(265)).await;
            }
            let hits = if prefix == "memoryprobe" {
                vec![json!({
                    "project_id":"memoryprobe","slug":"memoryprobe","title":"Replay Memory Probe",
                    "description":"Local metadata only","versions":["1.21.1"],"categories":["fabric"],
                })]
            } else {
                (offset..offset.saturating_add(limit).min(total))
                    .map(|i| {
                        let id = format!("{prefix}-{i:03}");
                        json!({
                            "project_id": id, "slug": id, "title": format!("回放项目 {id}"),
                            "description": "用于验证跨页、详情返回和键盘定位的本地样本",
                            "versions": ["1.21.1"], "display_categories": ["fabric"],
                            "client_side": "optional", "server_side": "optional",
                            "downloads": i,
                        })
                    })
                    .collect::<Vec<_>>()
            };
            let total_hits = if prefix == "memoryprobe" { 1 } else { total };
            fixture_page = json!({
                "hits": hits, "offset": offset, "limit": limit, "total_hits": total_hits
            })
            .to_string();
            ("200 OK", fixture_page.as_str())
        }
        "/manifest" => (
            "200 OK",
            r#"{"latest":{"release":"1.21.1","snapshot":"25w01a"},"versions":[{"id":"1.21.1","type":"release","releaseTime":"2024-08-08T12:00:00Z"},{"id":"1.20.1","type":"release","releaseTime":"2023-06-12T12:00:00Z"},{"id":"25w01a","type":"snapshot","releaseTime":"2025-01-01T12:00:00Z"}]}"#,
        ),
        "/v3/info/available_releases" | "/info/available_releases" => (
            "200 OK",
            r#"{"available_lts_releases":[8,17,21],"available_releases":[8,17,21],"most_recent_feature_release":21,"most_recent_feature_version":21,"most_recent_lts":21,"tip_version":22}"#,
        ),
        "/project/memoryprobe/version" => (
            "200 OK",
            r#"[{"id":"memoryfile","name":"Replay Release","version_number":"1.0","version_type":"release","game_versions":["1.21.1"],"loaders":["fabric"],"files":[{"filename":"replay-memory.jar","primary":true,"size":1,"hashes":{"sha1":"0000000000000000000000000000000000000000"}}]}]"#,
        ),
        _ => ("404 Not Found", "{}"),
    };
    let headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(headers.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.shutdown().await
}
