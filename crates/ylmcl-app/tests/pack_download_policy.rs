//! The production local-pack entry point must carry ATLauncher's task budget
//! to actual requests, not just to the enumeration of pending work.
use std::sync::{
    atomic::{AtomicUsize, Ordering::Relaxed},
    Arc,
};
use std::time::Duration;

use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{Notify, Semaphore},
};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    ConcurrencyLimit, ImportModpackRequest, LauncherSettings, SetLauncherSettingsRequest,
};

#[tokio::test]
async fn atlauncher_import_admits_only_three_requests_to_one_origin() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let app = AppService::new(AppConfig {
        data_dir: Some(dir.path().join("profile")),
        ..Default::default()
    })
    .unwrap();
    let mut settings = LauncherSettings::default();
    settings.download.concurrency = ConcurrencyLimit::Fixed { level: 16 };
    app.set_launcher_settings(SetLauncherSettingsRequest { settings })
        .unwrap();

    let peak = Arc::new(AtomicUsize::new(0));
    let active = Arc::new(AtomicUsize::new(0));
    let arrived = Arc::new(Notify::new());
    let allow_body = Arc::new(Semaphore::new(0));
    let server = {
        let (peak, active, arrived, allow_body) = (
            peak.clone(),
            active.clone(),
            arrived.clone(),
            allow_body.clone(),
        );
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (peak, active, arrived, allow_body) = (
                    peak.clone(),
                    active.clone(),
                    arrived.clone(),
                    allow_body.clone(),
                );
                tokio::spawn(async move {
                    let mut buffer = [0; 1024];
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        let read = socket.read(&mut buffer).await.unwrap();
                        if read == 0 {
                            return;
                        }
                        request.extend_from_slice(&buffer[..read]);
                        assert!(request.len() < 8192);
                    }
                    let request = String::from_utf8(request).unwrap();
                    let item = request
                        .split_whitespace()
                        .nth(1)
                        .unwrap()
                        .trim_start_matches('/');
                    let body = format!("distinct resource pack {item}");
                    let count = active.fetch_add(1, Relaxed) + 1;
                    peak.fetch_max(count, Relaxed);
                    arrived.notify_one();
                    allow_body.acquire().await.unwrap().forget();
                    active.fetch_sub(1, Relaxed);
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len(),
                    );
                    socket.write_all(response.as_bytes()).await.unwrap();
                });
            }
        })
    };
    let files: Vec<_> = (0..6)
        .map(|i| {
            let body = format!("distinct resource pack {i}");
            json!({
                "file": format!("{i}.zip"),
                "url": format!("{endpoint}/{i}"),
                "download": "direct",
                "type": "resourcepack",
                "filesize": body.len(),
                "sha1": ylmcl_storage::sha1_hex(body.as_bytes()),
                "client":true,
            })
        })
        .collect();
    let manifest = dir.path().join("Configs.json");
    tokio::fs::write(
        &manifest,
        serde_json::to_vec(&json!({
            "version": "1.0",
            "minecraft": "1.20.1",
            "noConfigs": true,
            "mods": files,
        }))
        .unwrap(),
    )
    .await
    .unwrap();

    let import = app.import_modpack(ImportModpackRequest {
        path: manifest,
        name: Some("ATLauncher download-budget fixture".into()),
        java: None,
        keep_repair_materials: None,
        update_from: None,
    });
    let release = async {
        loop {
            let notified = arrived.notified();
            if active.load(Relaxed) >= 3 {
                break;
            }
            notified.await;
        }
        // The first three now occupy their actual HTTP bodies. Give the other
        // members of the six-wide work window an opportunity to reach the
        // origin before releasing that wave.
        tokio::time::sleep(Duration::from_millis(160)).await;
        allow_body.add_permits(6);
    };
    let outcome = tokio::time::timeout(Duration::from_secs(12), async {
        tokio::join!(import, release).0
    })
    .await;
    server.abort();
    let response = outcome
        .expect("import must run more than one request concurrently")
        .unwrap();
    assert_eq!(peak.load(Relaxed), 3);
    for i in 0..6 {
        let published = response
            .instance
            .game_dir
            .join(format!("resourcepacks/{i}.zip"));
        assert_eq!(
            tokio::fs::read_to_string(published).await.unwrap(),
            format!("distinct resource pack {i}")
        );
    }
}
