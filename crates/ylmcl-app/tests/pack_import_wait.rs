//! A real import first learns a Retry-After via its authorized mirror. The
//! next pack must use its healthy tail before that same origin can return.
use std::{
    io::Write,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Notify,
};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{DownloadAction, DownloadRecipe, DownloadTaskState, ImportModpackRequest};

#[tokio::test]
async fn parked_pack_files_resume_or_cancel_without_hiding_healthy_work() {
    for cancel in [false, true] {
        run_pack(cancel).await;
    }
}

async fn run_pack(cancel: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let healthy = Arc::new(Notify::new());
    let started = Instant::now();
    let mut origins = Vec::new();
    let mut servers = Vec::new();
    for cold in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        origins.push(format!("http://{}", listener.local_addr().unwrap()));
        let (events, healthy) = (events.clone(), healthy.clone());
        servers.push(tokio::spawn(async move {
            while let Ok((mut socket,_))=listener.accept().await {
                let (events,healthy)=(events.clone(),healthy.clone());
                tokio::spawn(async move {
                    let mut request=Vec::new();
                    while !request.ends_with(b"\r\n\r\n") && request.len()<8192 {
                        match socket.read_u8().await {Ok(b)=>request.push(b), Err(_)=>return}
                    }
                    let line=String::from_utf8(request).unwrap();
                    let path=line.split_whitespace().nth(1).unwrap();
                    events.lock().unwrap().push((path.to_owned(),cold,started.elapsed()));
                    if !cold && path=="/6" {healthy.notify_one();}
                    // Keep the cooldown live across seed installation on slower Windows runners.
                    let response=if cold && path=="/seed" {
                        "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 10\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                    } else {
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{path}",path.len())
                    };
                    let _=socket.write_all(response.as_bytes()).await;
                });
            }
        }));
    }

    let app = AppService::new(AppConfig {
        data_dir: Some(tmp.path().join("profile")),
        modrinth_api_url: origins[1].clone(),
        ..Default::default()
    })
    .unwrap();
    let request = |path: std::path::PathBuf, name: &str| ImportModpackRequest {
        path,
        name: Some(name.into()),
        java: None,
        keep_repair_materials: Some(false),
        update_from: None,
    };
    let seed = tmp.path().join("seed.mrpack");
    {
        let file = std::fs::File::create(&seed).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file(
            "modrinth.index.json",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        let doc = json!({"formatVersion":1,"game":"minecraft","name":"cooldown","versionId":"seed","dependencies":{"minecraft":"1.20.1"},"files":[
            {"path":"resourcepacks/seed.zip","hashes":{"sha1":ylmcl_storage::sha1_hex(b"/seed")},"fileSize":5,"downloads":[format!("{}/seed",origins[0]),format!("{}/seed",origins[1])]}
        ]});
        zip.write_all(&serde_json::to_vec(&doc).unwrap()).unwrap();
        zip.finish().unwrap();
    }
    let seed = app.import_modpack(request(seed, "seed")).await.unwrap();
    assert_eq!(
        std::fs::read(seed.instance.game_dir.join("resourcepacks/seed.zip")).unwrap(),
        b"/seed"
    );
    let files:Vec<_>=(0..7).map(|i|{
        let body=format!("/{i}");
        json!({"file":format!("{i}.zip"),"url":format!("{}{body}",origins[usize::from(i==6)]),"download":"direct","type":"resourcepack","filesize":body.len(),"sha1":ylmcl_storage::sha1_hex(body.as_bytes()),"client":true})
    }).collect();
    let manifest = tmp.path().join("Configs.json");
    std::fs::write(
        &manifest,
        serde_json::to_vec(
            &json!({"version":"1","minecraft":"1.20.1","noConfigs":true,"mods":files}),
        )
        .unwrap(),
    )
    .unwrap();
    let task = app
        .start_download(DownloadRecipe::PreparePack(request(manifest, "batch")))
        .unwrap();
    tokio::time::timeout(Duration::from_secs(8), healthy.notified())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let live = app.download_status(&task.task_id).unwrap();
            if live.phase == "waiting_server" {
                let reason = live.control_reason.as_deref().unwrap();
                assert!(
                    reason.contains("6 项") && reason.contains("自动重试"),
                    "{reason}"
                );
                assert!(live.can_pause && live.can_cancel && !live.can_retry);
                assert!(!app
                    .retry_waiting_download(&task.task_id, &task.execution_id)
                    .unwrap());
                AppService::network_changed();
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("cooling files must remain visible");
    if cancel {
        assert!(app
            .control_download(&task.task_id, DownloadAction::Cancel)
            .unwrap());
    }
    let result = tokio::time::timeout(Duration::from_secs(20), app.wait_download(&task.task_id))
        .await
        .unwrap()
        .unwrap();
    for s in servers {
        s.abort();
    }
    let seen = events.lock().unwrap();
    let seed_at = seen.iter().find(|(p, c, _)| p == "/seed" && *c).unwrap().2;
    let live_at = seen.iter().find(|(p, c, _)| p == "/6" && !c).unwrap().2;
    let cold: Vec<_> = seen.iter().filter(|(p, c, _)| p != "/seed" && *c).collect();
    eprintln!("import cold wave: cancel={cancel} seed_ms={} healthy_ms={} cold_ms={:?} total_ms={} outcome={:?}",seed_at.as_millis(),live_at.as_millis(),cold.first().map(|e|e.2.as_millis()),started.elapsed().as_millis(),result.state);
    assert_eq!(seen.iter().filter(|(p, _, _)| p == "/seed").count(), 2);
    let instances = app.list_instances().unwrap().instances;
    let batch = instances.iter().find(|r| r.name == "batch");
    if cancel {
        assert_eq!(result.state, DownloadTaskState::Cancelled);
        assert!(batch.is_none() && cold.is_empty());
    } else {
        assert_eq!(
            result.state,
            DownloadTaskState::Succeeded,
            "{:?}",
            result.error
        );
        assert_eq!(cold.len(), 6);
        assert!(live_at < cold[0].2 && cold[0].2 >= seed_at + Duration::from_secs(10));
        for i in 0..7 {
            assert_eq!(
                std::fs::read_to_string(
                    batch
                        .unwrap()
                        .game_dir
                        .join(format!("resourcepacks/{i}.zip"))
                )
                .unwrap(),
                format!("/{i}")
            );
        }
    }
}
