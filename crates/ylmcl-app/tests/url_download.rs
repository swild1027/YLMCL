//! Real HTTP through AppService, the shared job and the final filesystem publish.
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    task::JoinHandle,
};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    DownloadAction, DownloadRecipe, DownloadTaskSnapshot, DownloadTaskState as State, ErrorCode,
    UrlDownloadRequest, UrlDownloadResult, UrlVerification,
};

const BODY: &[u8] = b"test download contents";

struct Server {
    base: String,
    slow_requests: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let root = base.clone();
        let slow_requests = Arc::new(AtomicUsize::new(0));
        let counts = Arc::clone(&slow_requests);
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let root = root.clone();
                let counts = Arc::clone(&counts);
                tokio::spawn(async move {
                    let mut socket = BufReader::new(socket);
                    let mut line = String::new();
                    socket.read_line(&mut line).await?;
                    let route = line
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or("")
                        .split('?')
                        .next()
                        .unwrap();
                    let route = route.to_owned();
                    let mut ranged = false;
                    loop {
                        line.clear();
                        if socket.read_line(&mut line).await? == 0 || line == "\r\n" {
                            break;
                        }
                        ranged |= line.to_ascii_lowercase().starts_with("range:");
                    }
                    let stream = socket.get_mut();
                    match route.as_str() {
                        "/redirect" => stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: /chunked\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?,
                        "/chunked" => {
                            stream.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Disposition: attachment; filename=plain.bin; filename*=UTF-8''%E6%A0%B7%E6%9C%AC.bin\r\nConnection: close\r\n\r\n").await?;
                            stream.write_all(format!("{:x}\r\n", BODY.len()).as_bytes()).await?;
                            stream.write_all(BODY).await?;
                            stream.write_all(b"\r\n0\r\n\r\n").await?;
                        }
                        "/html" => stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 6\r\nConnection: close\r\n\r\n<html>").await?,
                        "/mislabeled" => {
                            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n3\r\n<ht\r\n").await?;
                            stream.flush().await?;
                            tokio::time::sleep(Duration::from_millis(20)).await;
                            stream.write_all(b"3\r\nml>\r\n0\r\n\r\n").await?;
                        }
                        "/login" => stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?,
                        "/truncated" => stream.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n10\r\nshort").await?,
                        "/slow" if ranged => stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?,
                        "/slow" => {
                            counts.fetch_add(1, Ordering::Relaxed);
                            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 131072\r\nETag: \"version\"\r\nConnection: close\r\n\r\n").await?;
                            for _ in 0..32 {
                                stream.write_all(&[7_u8; 4096]).await?;
                                tokio::time::sleep(Duration::from_millis(35)).await;
                            }
                        }
                        "/v2/project/demo/version/ver00001" | "/v2/project/demo/version/1.0" => {
                            let body = serde_json::json!({"id":"ver00001","project_id":"demo-id","files":[{
                                "url":format!("{root}/artifact"),"filename":"platform.jar",
                                "size":BODY.len(),"primary":true,"hashes":{"sha1":ylmcl_storage::sha1_hex(BODY)}
                            }]}).to_string();
                            stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await?;
                        }
                        "/v2/project/demo/version" => {
                            let body = r#"[{"id":"ver00001","version_number":"1.0"},{"id":"ver00002","version_number":"1.0"}]"#;
                            stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await?;
                        }
                        "/cut" => {
                            let seen=counts.fetch_add(1, Ordering::Relaxed);
                            let body=if seen<3 {&BODY[..5]}else{BODY};
                            stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",BODY.len()).as_bytes()).await?;
                            stream.write_all(body).await?;
                        }
                        "/artifact" => {
                            stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", BODY.len()).as_bytes()).await?;
                            stream.write_all(BODY).await?;
                        }
                        _ => stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?,
                    }
                    Ok::<(), std::io::Error>(())
                });
            }
        });
        Self {
            base,
            slow_requests,
            task,
        }
    }
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Fixture {
    _root: tempfile::TempDir,
    output: PathBuf,
    data: PathBuf,
    server: Server,
    app: AppService,
}

impl Fixture {
    async fn new() -> Self {
        let server = Server::start().await;
        let root = tempfile::tempdir().unwrap();
        let output = root.path().join("out");
        let data = root.path().join("data");
        std::fs::create_dir(&output).unwrap();
        let app = AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            cache: Some(data.join("cache")),
            modrinth_api_url: server.url("/v2"),
            ..AppConfig::default()
        })
        .unwrap();
        Self {
            _root: root,
            output,
            data,
            server,
            app,
        }
    }

    fn start(&self, url: String, directory: &Path, sha1: Option<String>) -> DownloadTaskSnapshot {
        self.app
            .start_download(DownloadRecipe::Url(UrlDownloadRequest {
                url: Some(url),
                directory: directory.to_owned(),
                sha1,
            }))
            .unwrap()
    }

    async fn run(&self, path: &str, sha1: Option<String>) -> DownloadTaskSnapshot {
        let url = if path.starts_with('/') {
            self.server.url(path)
        } else {
            path.into()
        };
        let task = self.start(url, &self.output, sha1);
        self.wait(&task.task_id).await
    }

    async fn wait(&self, id: &str) -> DownloadTaskSnapshot {
        tokio::time::timeout(Duration::from_secs(6), self.app.wait_download(id))
            .await
            .unwrap()
            .unwrap()
    }
}

#[tokio::test]
async fn standalone_desktop_style_download_schedules_its_pinned_cache_budget() {
    let server = Server::start().await;
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("profile");
    let output = root.path().join("receipt-output");
    std::fs::create_dir(&output).unwrap();
    let cache = data.join("cache");
    let app = AppService::new(AppConfig {
        data_dir: Some(data),
        cache: Some(cache.clone()),
        cache_gc: ylmcl_download::CacheGcPolicy {
            max_idle: Duration::from_secs(3600),
            max_bytes: 0,
        },
        ..Default::default()
    })
    .unwrap();
    let sha1 = ylmcl_storage::sha1_hex(BODY);
    let task = app
        .start_download(DownloadRecipe::Url(UrlDownloadRequest {
            url: Some(server.url("/artifact")),
            directory: output,
            sha1: Some(sha1.clone()),
        }))
        .unwrap();
    let done = tokio::time::timeout(Duration::from_secs(8), app.wait_download(&task.task_id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.state, State::Succeeded, "{done:?}");
    let result: UrlDownloadResult = serde_json::from_value(done.result.unwrap()).unwrap();
    app.shutdown().await; // Waits for the runtime's previously scheduled sweep.
    assert_eq!(std::fs::read(result.path).unwrap(), BODY);
    assert!(
        !cache.join(format!("{sha1}.blob")).exists(),
        "standalone work can enforce the cache budget without a base install"
    );
}

fn result(task: DownloadTaskSnapshot) -> UrlDownloadResult {
    assert_eq!(task.state, State::Succeeded, "{:?}", task.error);
    let saved: UrlDownloadResult = serde_json::from_value(task.result.unwrap()).unwrap();
    let verified = !matches!(saved.verification, UrlVerification::LocalFingerprint);
    assert_eq!(task.verified_bytes, verified.then_some(saved.bytes));
    saved
}

#[tokio::test]
async fn redirect_and_chunked_file_use_content_disposition_and_report_a_local_fingerprint() {
    let fx = Fixture::new().await;
    let saved = result(fx.run("/redirect", None).await);
    assert_eq!(saved.path.file_name().unwrap(), "样本.bin");
    assert_eq!(saved.bytes, BODY.len() as u64);
    assert_eq!(saved.sha1, ylmcl_storage::sha1_hex(BODY));
    assert!(matches!(
        saved.verification,
        UrlVerification::LocalFingerprint
    ));
    assert_eq!(std::fs::read(&saved.path).unwrap(), BODY);
    assert_eq!(std::fs::read_dir(&fx.output).unwrap().count(), 1);
    assert!(fx.app.list_instances().unwrap().instances.is_empty());

    std::fs::write(&saved.path, b"keep existing user data").unwrap();
    let duplicate = fx.run("/chunked", None).await;
    assert_eq!(duplicate.state, State::Failed);
    assert_eq!(
        std::fs::read(saved.path).unwrap(),
        b"keep existing user data"
    );
    assert_eq!(std::fs::read_dir(&fx.output).unwrap().count(), 1);
}

#[tokio::test]
async fn a_corrupt_optional_material_index_does_not_block_direct_links() {
    let fx = Fixture::new().await;
    let index = fx.data.join("material-library.json");
    let original = b"{ malformed optional donor catalog";
    std::fs::create_dir_all(&fx.data).unwrap();
    std::fs::write(&index, original).unwrap();
    let direct = result(fx.run("/chunked", None).await);
    assert_eq!(std::fs::read(direct.path).unwrap(), BODY);
    assert_eq!(
        fx.run("/artifact", Some("f".repeat(40))).await.state,
        State::Failed
    );
    let verified = result(
        fx.run("/artifact", Some(ylmcl_storage::sha1_hex(BODY)))
            .await,
    );
    assert_eq!(std::fs::read(verified.path).unwrap(), BODY);
    assert!(matches!(
        verified.verification,
        UrlVerification::ProvidedChecksum
    ));
    assert_eq!(std::fs::read(index).unwrap(), original);
}

#[tokio::test]
async fn only_complete_and_matching_files_are_published() {
    let fx = Fixture::new().await;
    for route in ["/html", "/mislabeled", "/login"] {
        let failed = fx.run(route, None).await;
        assert_eq!(failed.state, State::Failed);
        assert_eq!(failed.error.unwrap().code, ErrorCode::LinkRequiresAction);
        assert_eq!(
            failed.source_page.as_deref(),
            Some(fx.server.url(route).as_str())
        );
    }
    assert_eq!(fx.run("/truncated", None).await.state, State::Failed);
    assert_eq!(
        fx.run("/artifact", Some("f".repeat(40))).await.state,
        State::Failed
    );
    assert_eq!(std::fs::read_dir(&fx.output).unwrap().count(), 0);
    let saved = result(
        fx.run(
            "/artifact",
            Some(format!(
                " {} ",
                ylmcl_storage::sha1_hex(BODY).to_ascii_uppercase()
            )),
        )
        .await,
    );
    assert!(matches!(
        saved.verification,
        UrlVerification::ProvidedChecksum
    ));
}

#[tokio::test]
async fn idle_exit_waits_for_download_without_interrupting_it() {
    let fx = Fixture::new().await;
    let task = fx.start(fx.server.url("/slow"), &fx.output, None);
    let idle = fx.app.wait_for_idle_exit();
    tokio::pin!(idle);
    assert!(tokio::time::timeout(Duration::from_millis(120), &mut idle)
        .await
        .is_err());
    assert_eq!(
        fx.app.download_status(&task.task_id).unwrap().state,
        State::Running
    );
    let permit = tokio::time::timeout(Duration::from_secs(6), &mut idle)
        .await
        .unwrap()
        .unwrap();
    let completed = fx.wait(&task.task_id).await;
    assert_eq!(completed.execution_id, task.execution_id);
    assert_eq!(
        std::fs::read(result(completed).path).unwrap(),
        vec![7; 131072]
    );
    assert_eq!(fx.server.slow_requests.load(Ordering::Relaxed), 1);

    let another = || {
        DownloadRecipe::Url(UrlDownloadRequest {
            url: Some(fx.server.url("/artifact")),
            directory: fx.output.clone(),
            sha1: None,
        })
    };
    assert!(
        fx.app.start_download(another()).is_err(),
        "sealed admission must remain idle"
    );
    drop(permit); // A failed handoff or a restored UI reopens admission.
    let next = fx.app.start_download(another()).unwrap();
    assert_eq!(fx.wait(&next.task_id).await.state, State::Succeeded);
}

#[tokio::test]
async fn idle_exit_does_not_disturb_a_manually_paused_download() {
    let fx = Fixture::new().await;
    let task = fx.start(fx.server.url("/slow"), &fx.output, None);
    tokio::time::timeout(Duration::from_secs(3), async {
        while fx.app.download_status(&task.task_id).unwrap().network_bytes == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(fx
        .app
        .control_download(&task.task_id, DownloadAction::Pause)
        .unwrap());
    assert!(
        tokio::time::timeout(Duration::from_secs(2), fx.app.wait_for_idle_exit())
            .await
            .unwrap()
            .is_err()
    );
    assert_eq!(
        fx.app.download_status(&task.task_id).unwrap().state,
        State::Paused
    );
    assert!(fx
        .app
        .control_download(&task.task_id, DownloadAction::Resume)
        .unwrap());
    assert_eq!(fx.wait(&task.task_id).await.state, State::Succeeded);
}

#[tokio::test]
async fn a_truncated_verified_file_recovers_without_a_user_action() {
    let fx = Fixture::new().await;
    let task = fx.start(
        fx.server.url("/cut"),
        &fx.output,
        Some(ylmcl_storage::sha1_hex(BODY)),
    );
    let done = tokio::time::timeout(Duration::from_secs(12), fx.app.wait_download(&task.task_id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.execution_id, task.execution_id);
    assert_eq!(done.state, State::Succeeded, "{:?}", done.error);
    assert_eq!(fx.server.slow_requests.load(Ordering::Relaxed), 4);
    assert_eq!(std::fs::read(result(done).path).unwrap(), BODY);
}

#[tokio::test]
async fn temporary_query_is_not_saved_and_unsigned_pause_never_ranges() {
    let fx = Fixture::new().await;
    let task = fx.start(
        fx.server.url("/slow?grant=synthetic-token"),
        &fx.output,
        None,
    );
    let id = &task.task_id;
    let record = fx.data.join("acquisition/tasks").join(format!("{id}.json"));
    assert!(!std::fs::read_to_string(&record)
        .unwrap()
        .contains("synthetic-token"));
    assert!(task.source_page.is_none());
    tokio::time::timeout(Duration::from_secs(3), async {
        while fx.app.download_status(id).unwrap().network_bytes == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(fx.app.control_download(id, DownloadAction::Pause).unwrap());
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(fx.app.control_download(id, DownloadAction::Resume).unwrap());
    let saved = result(fx.wait(id).await);
    let file = saved.path.file_name().unwrap().to_str().unwrap();
    let history = fx.app.download_history(0, 10);
    let title = &history
        .tasks
        .iter()
        .find(|t| t.task_id == *id)
        .unwrap()
        .title;
    assert!(title.contains(file));
    assert!(!title.contains("synthetic-token"));
    assert!(!title.contains(&fx.output.to_string_lossy().to_string()));
    assert!(!std::fs::read_to_string(&record)
        .unwrap()
        .contains("synthetic-token"));
    assert_eq!(fx.server.slow_requests.load(Ordering::Relaxed), 2);
    assert_eq!(std::fs::read(saved.path).unwrap(), vec![7_u8; 131072]);

    let second = fx.start(fx.server.url("/slow?grant=other"), &fx.output, None);
    let id = &second.task_id;
    tokio::time::timeout(Duration::from_secs(3), async {
        while fx.app.download_status(id).unwrap().network_bytes == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(fx.app.control_download(id, DownloadAction::Cancel).unwrap());
    assert_eq!(fx.wait(id).await.state, State::Cancelled);
    assert_eq!(std::fs::read_dir(&fx.output).unwrap().count(), 1);
}

#[tokio::test]
async fn platform_page_resolves_exact_version_checks_bytes_and_reuses_the_verified_cache() {
    let fx = Fixture::new().await;
    let page = "https://modrinth.com/mod/demo/version/ver00001";
    let initial = fx.run(page, None).await;
    assert_eq!(initial.cache_hits, Some(0));
    let first = result(initial);
    assert_eq!(first.path.file_name().unwrap(), "platform.jar");
    assert!(matches!(
        first.verification,
        UrlVerification::SourceChecksum
    ));
    assert_eq!(std::fs::read(first.path).unwrap(), BODY);
    let other = fx.output.join("another-folder");
    std::fs::create_dir(&other).unwrap();
    let second = fx.start(page.into(), &other, None);
    let second = fx.wait(&second.task_id).await;
    assert_eq!(second.network_bytes, 0, "artifact body was retransmitted");
    assert_eq!(second.cache_hits, Some(1));
    assert_eq!(
        fx.app.download_status(&second.task_id).unwrap().cache_hits,
        Some(1)
    );
    assert_eq!(std::fs::read(result(second).path).unwrap(), BODY);
    let duplicate = fx
        .run("https://modrinth.com/mod/demo/version/1.0", None)
        .await;
    assert_eq!(duplicate.error.unwrap().code, ErrorCode::LinkRequiresAction);
    let ambiguous = fx.run("https://modrinth.com/mod/demo", None).await;
    assert_eq!(ambiguous.error.unwrap().code, ErrorCode::LinkRequiresAction);
}

#[tokio::test]
async fn successful_download_notifications_are_batched_without_replaying_history() {
    let f = Fixture::new().await;
    let cursor = f.app.download_success_cursor();
    let mut ids = Vec::new();
    for name in ["one", "two"] {
        let dir = f.output.join(name);
        std::fs::create_dir(&dir).unwrap();
        let task = f
            .app
            .start_download(DownloadRecipe::Url(UrlDownloadRequest {
                url: Some(f.server.url("/artifact")),
                directory: dir,
                sha1: None,
            }))
            .unwrap();
        ids.push(task.task_id);
    }
    for id in &ids {
        assert_eq!(
            f.app.wait_download(id).await.unwrap().state,
            State::Succeeded
        );
    }
    let (next, events) = f.app.download_successes_since(cursor);
    assert_eq!(events.len(), 2);
    assert!(events
        .iter()
        .all(|row| row.kind == "url" && ids.contains(&row.task_id)));
    assert!(f.app.download_successes_since(next).1.is_empty());
}

#[tokio::test]
async fn explicit_cancel_removes_link_journal_while_shutdown_keeps_retry() {
    for shutdown in [false, true] {
        let fx = Fixture::new().await;
        let key = ylmcl_storage::sha1_hex(&[7u8; 131072]);
        let task = fx.start(fx.server.url("/slow"), &fx.output, Some(key.clone()));
        let id = &task.task_id;
        let record = fx.data.join("acquisition/tasks").join(format!("{id}.json"));

        tokio::time::timeout(Duration::from_secs(4), async {
            while fx.app.download_status(id).unwrap().network_bytes == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        if shutdown {
            fx.app.shutdown().await
        } else {
            assert!(fx.app.control_download(id, DownloadAction::Cancel).unwrap());
        }
        let end = fx.app.wait_download(id).await.unwrap();
        assert_eq!(
            end.state,
            if shutdown {
                State::RequiresResume
            } else {
                State::Cancelled
            }
        );
        assert_eq!(record.exists(), shutdown);

        assert_eq!(
            fx.app.download_history_prefix(1).tasks.len(),
            usize::from(shutdown)
        );
        assert_eq!(std::fs::read_dir(&fx.output).unwrap().count(), 0);
    }
}
