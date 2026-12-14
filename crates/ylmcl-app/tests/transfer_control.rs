//! Real slow HTTP + file writes: controls must stop work, not only change labels.
use serde_json::json;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    DownloadAction, DownloadRecipe, DownloadTaskState, ErrorCode, ImportModpackRequest,
};

async fn slow_source() -> (String, Vec<u8>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/slow.jar", listener.local_addr().unwrap());
    let bytes = vec![7_u8; 512 * 1024];
    let body = bytes.clone();
    let task = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let body = body.clone();
            tokio::spawn(async move {
                let mut request = [0; 4096];
                let _ = socket.read(&mut request).await;
                if socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .is_err()
                {
                    return;
                }
                for chunk in body.chunks(4096) {
                    if socket.write_all(chunk).await.is_err() {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            });
        }
    });
    (url, bytes, task)
}

fn pack(path: &Path, url: &str, bytes: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    zip.start_file(
        "modrinth.index.json",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(json!({"formatVersion":1,"game":"minecraft","versionId":"test","name":"Slow pack",
        "dependencies":{"minecraft":"1.20.1","fabric-loader":"0.14.23"},
        "files":[{"path":"mods/slow.jar","hashes":{"sha1":ylmcl_storage::sha1_hex(bytes)},"downloads":[url],"fileSize":bytes.len()}]
    }).to_string().as_bytes()).unwrap();
    zip.finish().unwrap();
}

async fn wait_for_bytes(path: &Path, minimum: u64) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if std::fs::metadata(path).is_ok_and(|m| m.len() > minimum) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("downloader did not write a partial file");
}

async fn running_pack(
    app: Arc<AppService>,
    path: PathBuf,
) -> (
    String,
    tokio::task::JoinHandle<
        Result<ylmcl_contract::ImportModpackResponse, ylmcl_contract::CommandError>,
    >,
) {
    let started = app
        .start_download(DownloadRecipe::PreparePack(ImportModpackRequest {
            update_from: None,
            keep_repair_materials: None,
            path,
            name: None,
            java: None,
        }))
        .unwrap();
    let id = started.task_id;
    let task_id = id.clone();
    let task = tokio::spawn(async move {
        let result = app.wait_download(&task_id).await?;
        if result.state == DownloadTaskState::Succeeded {
            Ok(serde_json::from_value(result.result.unwrap()).unwrap())
        } else {
            Err(result.error.unwrap_or_else(|| {
                ylmcl_contract::CommandError::new(ErrorCode::Cancelled, "cancelled")
            }))
        }
    });
    (id, task)
}

#[tokio::test]
async fn pack_pause_resume_cancel_stops_writers_before_removing_instance() {
    let data = tempfile::tempdir().unwrap();
    let (url, bytes, server) = slow_source().await;
    let cover = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let path = data.path().join("slow.mrpack");
    pack(&path, &url, &bytes);
    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.path().into()),
            modrinth_api_url: format!("http://{}", cover.local_addr().unwrap()),
            ..AppConfig::default()
        })
        .unwrap(),
    );
    let (id, task) = running_pack(app.clone(), path).await;
    let candidate = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            // The live task owns the path; unpublished packages do not appear
            // as game instances merely because a transfer has begun.
            if let Some(instance) = app.download_status(&id).unwrap().instance_id {
                break data.path().join("instances").join(instance);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let partial = candidate.join("game/mods/slow.jar.part");
    tokio::select! {
        _ = wait_for_bytes(&partial, 0) => {},
        _ = cover.accept() => panic!("optional cover lookup preceded the required file transfer"),
    }
    assert!(app.list_instances().unwrap().instances.is_empty());
    let mut changes = app.subscribe_download_changes();
    assert!(app.control_download(&id, DownloadAction::Pause).unwrap());
    assert!(changes.has_changed().unwrap());
    changes.borrow_and_update();
    assert_eq!(
        app.active_downloads().tasks[0].state,
        DownloadTaskState::Paused
    );
    tokio::time::sleep(Duration::from_millis(80)).await;
    let paused_size = std::fs::metadata(&partial).unwrap().len();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        std::fs::metadata(&partial).unwrap().len(),
        paused_size,
        "paused download kept writing"
    );
    app.control_download(&id, DownloadAction::Resume).unwrap();
    assert!(changes.has_changed().unwrap());
    changes.borrow_and_update();
    assert_eq!(
        app.active_downloads().tasks[0].state,
        DownloadTaskState::Running
    );
    wait_for_bytes(&partial, paused_size).await;
    app.control_download(&id, DownloadAction::Cancel).unwrap();
    let error = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Cancelled);
    assert!(app.download_status(&id).unwrap().instance_id.is_none());
    assert!(app.list_instances().unwrap().instances.is_empty());
    assert!(app.list_instances().unwrap().selected_instance_id.is_none());
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(
        !candidate.exists(),
        "a late writer recreated the cancelled instance"
    );
    server.abort();
}

#[tokio::test]
async fn shutdown_wakes_a_paused_pack_and_waits_for_its_cleanup() {
    let data = tempfile::tempdir().unwrap();
    let (url, bytes, server) = slow_source().await;
    let path = data.path().join("slow.mrpack");
    pack(&path, &url, &bytes);
    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.path().into()),
            ..AppConfig::default()
        })
        .unwrap(),
    );
    let existing = app
        .create_instance(ylmcl_contract::CreateInstanceRequest::new(
            "Existing", "1.20.1",
        ))
        .unwrap();
    let (id, task) = running_pack(app.clone(), path).await;
    app.control_download(&id, DownloadAction::Pause).unwrap();
    tokio::time::timeout(Duration::from_secs(2), app.shutdown())
        .await
        .expect("closing the launcher deadlocked on pause");
    assert_eq!(task.await.unwrap().unwrap_err().code, ErrorCode::Cancelled);
    let remaining = app.list_instances().unwrap();
    assert_eq!(remaining.instances.len(), 1);
    assert_eq!(remaining.instances[0].id, existing.id);
    assert_eq!(
        remaining.selected_instance_id.as_deref(),
        Some(existing.id.as_str())
    );
    server.abort();
}
