//! Controlled HTTP/subprocess coverage; real vendor JVM evidence is separate.
#![cfg(all(test, windows, target_arch = "x86_64"))]
use super::*;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Write};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (path, bytes) in entries {
        zip.start_file(*path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
async fn serve(bytes: Vec<u8>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = vec![0; 8192];
        assert!(stream.read(&mut request).await.unwrap() > 0);
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        stream.write_all(&bytes).await.unwrap();
    });
    format!("http://{address}/runtime.zip")
}
fn release(bytes: &[u8], url: String) -> JavaRelease {
    let hash = format!("{:x}", Sha256::digest(bytes));
    JavaRelease {
        id: hash.clone(),
        sha256: hash,
        major: 17,
        version: "17.0.1".into(),
        image_type: JavaImageType::Jre,
        architecture: "x64".into(),
        os: "windows".into(),
        release_channel: "release".into(),
        published_at: None,
        size: bytes.len() as u64,
        url,
    }
}
async fn acquire(
    service: &AppService,
    r: JavaRelease,
    data: &Path,
) -> Result<JavaRuntime, CommandError> {
    let job = Arc::new(Job::new(
        "java-fixture".into(),
        data.join("assets"),
        "Java test".into(),
    ));
    // Transport is local only in this private acquisition test. Public entry
    // points independently enforce official HTTPS URLs.
    service.acquire_java(&job, r, None, data).await
}
fn fixture_executable(data: &Path) -> PathBuf {
    fixture_executable_for(data, "17.0.1")
}

#[tokio::test]
#[ignore = "contacts public Java catalogs and downloads a real Java 8 into a temporary profile"]
async fn public_catalog_installs_java8() {
    let data = tempfile::Builder::new().prefix("yjava").tempdir().unwrap();
    let service = AppService::new(crate::AppConfig {
        data_dir: Some(data.path().to_path_buf()),
        ..Default::default()
    })
    .unwrap();
    let started = std::time::Instant::now();
    let task = service
        .start_download(ylmcl_contract::DownloadRecipe::JavaAuto { major: 8 })
        .unwrap();
    let runtime: JavaRuntime = service.download_result(&task.task_id).await.unwrap();
    assert!(runtime.available);
    assert_eq!(runtime.major, Some(8));
    assert_eq!(runtime.architecture.as_deref(), Some("x86_64"));
    let output = std::process::Command::new(&runtime.path)
        .arg("-version")
        .output()
        .unwrap();
    assert!(output.status.success());
    eprintln!(
        "Java 8 acquisition in {:.2}s: {}",
        started.elapsed().as_secs_f64(),
        String::from_utf8_lossy(&output.stderr)
    );
    service.shutdown().await;
}

fn fixture_executable_for(data: &Path, version: &str) -> PathBuf {
    let executable = data.join("fixture.exe");
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/m5/java-probe-fixture.rs");
    assert!(std::process::Command::new("rustc")
        .env("YLMCL_FIXTURE_JAVA_VERSION", version)
        .arg(source)
        .args(["--edition=2021", "-o"])
        .arg(&executable)
        .status()
        .unwrap()
        .success());
    executable
}

#[tokio::test]
async fn desktop_requires_a_choice_before_starting_an_incompatible_java() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path().join("game");
    let version = game.join("versions/fixture");
    std::fs::create_dir_all(&version).unwrap();
    std::fs::write(
        version.join("fixture.json"),
        serde_json::to_vec(&serde_json::json!({
            "id": "fixture", "mainClass": "Example",
            "javaVersion": { "majorVersion": 99 }, "libraries": []
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(version.join("fixture.jar"), b"fixture").unwrap();
    let service = AppService::new(crate::AppConfig {
        data_dir: Some(temp.path().join("data")),
        ..Default::default()
    })
    .unwrap();
    let java = fixture_executable(temp.path());
    service.add_java(java.clone()).await.unwrap();
    let mut request = ylmcl_contract::LaunchRequest::new("fixture", game);
    request.java = Some(java.clone());
    request.wait = true;
    assert_eq!(
        service
            .launch_desktop(request.clone(), false, None)
            .await
            .unwrap_err()
            .code,
        ErrorCode::JavaNotFound
    );
    let report = service
        .launch_desktop(request, false, Some(java))
        .await
        .unwrap();
    assert_eq!(report.java_major, 17);
    assert_eq!(report.exit_code, Some(0));
}

#[tokio::test]
async fn desktop_uses_a_compatible_local_java_when_the_saved_path_is_gone() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path().join("game");
    let version = game.join("versions/fixture");
    std::fs::create_dir_all(&version).unwrap();
    std::fs::write(
        version.join("fixture.json"),
        r#"{"id":"fixture","mainClass":"Example","javaVersion":{"majorVersion":17},"libraries":[]}"#,
    ).unwrap();
    std::fs::write(version.join("fixture.jar"), b"fixture").unwrap();
    let service = AppService::new(crate::AppConfig {
        data_dir: Some(temp.path().join("data")),
        ..Default::default()
    })
    .unwrap();
    let inventory = service
        .add_java(fixture_executable(temp.path()))
        .await
        .unwrap();
    let mut request = ylmcl_contract::LaunchRequest::new("fixture", game);
    request.java = Some(temp.path().join("removed-java.exe"));
    request.wait = true;
    let report = service.launch_desktop(request, false, None).await.unwrap();
    assert_eq!(report.java, inventory.runtimes[0].path);
    assert_eq!(report.exit_code, Some(0));
}

#[tokio::test]
async fn portable_java_deletion_preserves_neighbors_and_respects_live_leases() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let home = temp.path().join("portable-java");
    let executable = home.join("bin/java.exe");
    std::fs::create_dir_all(home.join("bin/server")).unwrap();
    std::fs::copy(fixture_executable(temp.path()), &executable).unwrap();
    std::fs::write(home.join("release"), "JAVA_VERSION=\"17.0.1\"").unwrap();
    std::fs::write(home.join("bin/server/jvm.dll"), b"fixture marker").unwrap();
    let neighbor = temp.path().join("other-runtime-evidence");
    std::fs::write(&neighbor, b"keep").unwrap();
    let service = AppService::new(crate::AppConfig {
        data_dir: Some(data.clone()),
        ..Default::default()
    })
    .unwrap();
    service.add_java(executable.clone()).await.unwrap();
    let preview = service
        .java_delete_preview(executable.clone())
        .await
        .unwrap();
    assert_eq!(java::key(&preview.root), java::key(&home));
    assert!(service
        .delete_java(executable.clone(), temp.path().to_path_buf())
        .await
        .is_err());

    let lease = java::runtime_lease(Some(&data), &executable)
        .unwrap()
        .unwrap();
    assert!(service
        .delete_java(executable.clone(), preview.root.clone())
        .await
        .is_err());
    drop(lease);
    let foreign = home.join("unrelated-world");
    std::fs::write(&foreign, b"keep").unwrap();
    assert!(service
        .delete_java(executable.clone(), preview.root.clone())
        .await
        .is_err());
    assert!(foreign.is_file());
    std::fs::remove_file(foreign).unwrap();
    let nested = home.join("lib/old/saves/world");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(nested.join("level.dat"), b"only world").unwrap();
    assert!(service
        .delete_java(executable.clone(), preview.root.clone())
        .await
        .is_err());
    assert_eq!(
        std::fs::read(nested.join("level.dat")).unwrap(),
        b"only world"
    );
    std::fs::rename(home.join("lib/old"), temp.path().join("rescued")).unwrap();
    let result = service.delete_java(executable, preview.root).await.unwrap();
    assert!(!home.exists());
    assert_eq!(std::fs::read(neighbor).unwrap(), b"keep");
    assert!(result.runtimes.iter().all(|runtime| !runtime.available));
}
#[tokio::test]
async fn stale_java_review_does_not_delete_a_newly_pinned_runtime() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let home = temp.path().join("portable-java");
    let exe = home.join("bin/java.exe");
    std::fs::create_dir_all(home.join("bin/server")).unwrap();
    std::fs::copy(fixture_executable(temp.path()), &exe).unwrap();
    std::fs::write(home.join("release"), "JAVA_VERSION=17.0.1").unwrap();
    std::fs::write(home.join("bin/server/jvm.dll"), b"fixture marker").unwrap();
    let app = AppService::new(crate::AppConfig {
        data_dir: Some(data),
        ..Default::default()
    })
    .unwrap();
    app.add_java(exe.clone()).await.unwrap();
    let before = app.java_delete_preview(exe.clone()).await.unwrap();
    assert!(before.instances.is_empty());
    let id = app
        .create_instance(ylmcl_contract::CreateInstanceRequest::new(
            "linked", "1.20.1",
        ))
        .unwrap()
        .id;
    let mut settings = app
        .version_settings(&ylmcl_contract::GetVersionSettingsRequest {
            instance_id: id.clone(),
        })
        .unwrap()
        .settings;
    settings.java = ylmcl_contract::JavaSelection::Path { path: exe.clone() };
    app.set_version_settings(ylmcl_contract::SetVersionSettingsRequest {
        instance_id: id,
        settings,
    })
    .unwrap();
    let current = app.java_delete_preview(exe.clone()).await.unwrap();
    assert_eq!(current.instances, ["linked"]);
    let result = app.delete_java_confirmed(before).await;
    assert!(
        result.is_err() && exe.is_file(),
        "stale confirmation must not uninstall Java"
    );
    app.delete_java_confirmed(current).await.unwrap();
    assert!(!exe.exists());
}

#[tokio::test]
async fn java_acquisition_publishes_reuses_and_protects_lifecycle() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path();
    let executable = fixture_executable(data);
    let bytes = archive(&[("fixture/bin/java.exe", &std::fs::read(&executable).unwrap())]);
    let service = AppService::new(crate::AppConfig {
        data_dir: Some(data.to_path_buf()),
        ..Default::default()
    })
    .unwrap();
    let extra = tempfile::tempdir().unwrap();
    let home = service
        .set_future_storage(crate::storage_center::Area::Java, Some(extra.path()))
        .unwrap();
    let r = release(&bytes, serve(bytes.clone()).await);
    let (first, second) = tokio::join!(
        acquire(&service, r.clone(), data),
        acquire(&service, r.clone(), data)
    );
    let installed = first.unwrap();
    assert_eq!(second.unwrap().path, installed.path);
    assert_eq!(installed.major, Some(17));
    assert!(installed.path.is_file());
    assert_eq!(
        service.java_inventory(false).await.unwrap().runtimes[0].managed_id,
        Some(r.id.clone())
    );
    // The one-shot source is gone; a second acquire must use the publication.
    assert!(installed.path.starts_with(&home));
    let actual = home.join("runtimes").join(&r.id);
    assert_eq!(
        service
            .java_delete_preview(installed.path.clone())
            .await
            .unwrap()
            .root,
        actual
    );
    let instance = service
        .create_instance(ylmcl_contract::CreateInstanceRequest::new(
            "linked", "1.20.1",
        ))
        .unwrap();
    let defaults = service
        .version_settings(&ylmcl_contract::GetVersionSettingsRequest {
            instance_id: instance.id.clone(),
        })
        .unwrap()
        .settings;
    let mut draft = defaults.clone();
    draft.java = ylmcl_contract::JavaSelection::Path {
        path: installed.path.clone(),
    };
    service
        .set_version_settings(ylmcl_contract::SetVersionSettingsRequest {
            instance_id: instance.id.clone(),
            settings: draft,
        })
        .unwrap();
    service
        .set_future_storage(crate::storage_center::Area::Java, None)
        .unwrap();
    let preview = service
        .java_delete_preview(installed.path.clone())
        .await
        .unwrap();
    assert_eq!(preview.root, actual);
    assert_eq!(preview.instances, ["linked"]);
    assert!(service
        .delete_java(
            installed.path.clone(),
            java::root(data).join("runtimes").join(&r.id)
        )
        .await
        .is_err());
    service
        .set_version_settings(ylmcl_contract::SetVersionSettingsRequest {
            instance_id: instance.id.clone(),
            settings: defaults,
        })
        .unwrap();
    let orphan = home.join("staging").join(&r.id).join("interrupted");
    std::fs::create_dir_all(&orphan).unwrap();
    std::fs::write(orphan.join("partial"), b"unpublished").unwrap();
    let orphan_download = home.join("staging").join(format!("download-{}", r.id));
    std::fs::create_dir_all(&orphan_download).unwrap();
    std::fs::write(orphan_download.join("archive.zip"), b"interrupted").unwrap();
    assert_eq!(
        acquire(&service, r.clone(), data).await.unwrap().path,
        installed.path
    );
    assert!(!orphan.exists());
    assert!(!orphan_download.exists());
    let lease = java::runtime_lease(Some(data), &installed.path)
        .unwrap()
        .unwrap();
    assert!(service.remove_managed_java(r.id.clone()).await.is_err());
    assert!(installed.path.is_file());
    drop(lease);
    service.add_java(executable.clone()).await.unwrap();
    let invalid = data.join("invalid.exe");
    std::fs::write(&invalid, b"invalid program").unwrap();
    assert_eq!(
        java::select(&service.config, Some(&invalid), 17)
            .unwrap_err()
            .code,
        ErrorCode::InvalidArgument
    );
    std::fs::write(
        installed
            .path
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("receipt.json"),
        b"broken receipt",
    )
    .unwrap();
    let inventory = service.java_inventory(false).await.unwrap();
    assert!(inventory
        .runtimes
        .iter()
        .any(|r| r.managed_id.is_some() && !r.available));
    assert!(inventory
        .runtimes
        .iter()
        .any(|r| r.source == "manual" && r.available));
    assert!(service.delete_java_confirmed(preview).await.is_err());
    assert!(installed.path.exists());
    let nested = actual.join("custom");
    std::fs::create_dir(&nested).unwrap();
    std::fs::write(nested.join("options.txt"), b"keep my settings").unwrap();
    assert!(service.remove_managed_java(r.id.clone()).await.is_err());
    assert_eq!(
        std::fs::read(nested.join("options.txt")).unwrap(),
        b"keep my settings"
    );
    std::fs::rename(&nested, tmp.path().join("saved-settings")).unwrap();
    let broken = service.java_delete_preview(actual.clone()).await.unwrap();
    assert_eq!(broken.root, actual);
    service.delete_java_confirmed(broken).await.unwrap();
    assert!(!installed.path.exists());
    assert!(java::runtime_lease(Some(data), &installed.path).is_err());
    std::fs::write(&executable, b"invalid replacement executable").unwrap();
    assert!(!service.java_inventory(false).await.unwrap().runtimes[0].available);
    service.forget_java(executable.clone()).await.unwrap();
    assert_eq!(
        std::fs::read(&executable).unwrap(),
        b"invalid replacement executable"
    );
    assert!(service
        .java_inventory(false)
        .await
        .unwrap()
        .runtimes
        .is_empty());
    let mut wrong = release(&bytes, serve(bytes.clone()).await);
    wrong.major = 21;
    assert!(acquire(&service, wrong.clone(), data)
        .await
        .unwrap_err()
        .message
        .contains("实际版本"));
    assert!(!java::root(data).join("runtimes").join(wrong.id).exists());
    service.shutdown().await;
}

#[tokio::test]
async fn desktop_downloads_missing_java_then_launches_and_selects_offline_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path();
    let executable = fixture_executable_for(data, "99.0.1");
    let bytes = archive(&[("fixture/bin/java.exe", &std::fs::read(executable).unwrap())]);
    let cache = data.join("cache");
    let fixture = release(&bytes, serve(bytes.clone()).await);
    // Fill the real strong-hash cache through HTTP. Its identity is independent
    // of the URL, and the subsequent task must not contact the vendor URL.
    let manager = ylmcl_download::DownloadManager::new(Default::default()).unwrap();
    let spec = DownloadSpec::with_checksum(
        [fixture.url.clone()],
        FileHash::new("sha256", &fixture.sha256).unwrap(),
        Some(fixture.size),
    );
    let cache_use = ylmcl_download::hold_cache_use(&cache, &Default::default())
        .await
        .unwrap();
    manager
        .cache_artifact(
            &cache_use,
            &spec,
            Default::default(),
            std::time::Duration::from_secs(2),
            true,
        )
        .await
        .unwrap();
    drop(cache_use);
    let metadata = serde_json::json!([{"release_type":"ga","timestamp":"2026-01-01T00:00:00Z","version_data":{"major":99,"openjdk_version":"99.0.1"},"binaries":[{"architecture":"x64","os":"windows","image_type":"jre","jvm_impl":"hotspot","package":{"name":"fixture.zip","checksum":fixture.sha256,"size":fixture.size,"link":"https://github.com/adoptium/fixture-not-an-online-package.zip"}}]}]);
    let api = serve(serde_json::to_vec(&metadata).unwrap()).await;
    let api = api.rsplit_once('/').unwrap().0.to_string();
    let config = crate::AppConfig {
        data_dir: Some(data.to_path_buf()),
        cache: Some(cache),
        java_api_url: api,
        ..Default::default()
    };
    let service = AppService::new(config.clone()).unwrap();
    assert!(service
        .java_inventory(false)
        .await
        .unwrap()
        .runtimes
        .is_empty());
    let game = data.join("game");
    let version = game.join("versions/fixture");
    std::fs::create_dir_all(&version).unwrap();
    std::fs::write(
        version.join("fixture.json"),
        r#"{"id":"fixture","mainClass":"Example","javaVersion":{"majorVersion":99},"libraries":[]}"#,
    ).unwrap();
    std::fs::write(version.join("fixture.jar"), b"fixture").unwrap();
    let mut request = ylmcl_contract::LaunchRequest::new("fixture", game);
    request.wait = true;
    assert_eq!(
        service
            .launch_desktop(request.clone(), false, None)
            .await
            .unwrap_err()
            .code,
        ErrorCode::JavaNotFound,
    );
    let report = service.launch_desktop(request, true, None).await.unwrap();
    assert_eq!(report.java_major, 99);
    assert_eq!(report.exit_code, Some(0));
    assert_eq!(
        service.list_downloads().tasks[0].state,
        ylmcl_contract::DownloadTaskState::Succeeded
    );
    service.java_inventory(false).await.unwrap();
    service.shutdown().await;
    drop(service);
    // Both one-shot HTTP sources are gone. Selection must use the persisted JVM.
    let reopened = AppService::new(config).unwrap();
    let selected = java::select(&reopened.config, None, 99).unwrap();
    assert_eq!(selected.0, report.java);
    reopened.shutdown().await;
}
#[tokio::test]
async fn java_acquisition_rejects_corruption_traversal_and_cancel_before_publication() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path();
    let service = AppService::new(crate::AppConfig {
        data_dir: Some(data.to_path_buf()),
        ..Default::default()
    })
    .unwrap();
    for bytes in [
        b"truncated zip".to_vec(),
        archive(&[("../../../../escaped", b"outside")]),
    ] {
        let r = release(&bytes, serve(bytes.clone()).await);
        assert_eq!(
            acquire(&service, r.clone(), data).await.unwrap_err().code,
            ErrorCode::InstallFailed
        );
        assert!(!java::root(data).join("runtimes").join(r.id).exists());
    }
    assert!(!data.join("escaped").exists());
    let bytes = b"corrupt payload".to_vec();
    let mut r = release(&bytes, serve(bytes.clone()).await);
    r.sha256 = "a".repeat(64);
    r.id = r.sha256.clone();
    assert!(acquire(&service, r.clone(), data).await.is_err());
    let job = Arc::new(Job::new(
        "cancelled-java".into(),
        data.join("assets"),
        "cancel".into(),
    ));
    job.request_cancel();
    assert_eq!(
        service
            .acquire_java(&job, r, None, data)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Cancelled
    );
    assert!(service
        .java_inventory(false)
        .await
        .unwrap()
        .runtimes
        .is_empty());
    service.shutdown().await;
}
