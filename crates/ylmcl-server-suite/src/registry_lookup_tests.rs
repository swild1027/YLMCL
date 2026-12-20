use super::*;

#[test]
fn status_rechecks_registration_after_waiting_for_the_server_lock() {
    use std::time::{Duration, Instant};

    for replacement_root in [Some("new-root"), None] {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let service = Service::new(data.to_owned());
        let file = data.join("instances.json");
        let id = "test-server";
        store(&file, &json!([{"id":id, "root":"old-root"}])).unwrap();
        let request = json!({"op":"status","id":id});
        assert_eq!(
            service.dispatch(request.clone()).unwrap()["state"],
            "stopped"
        );
        let server = Arc::clone(&service.servers.lock().unwrap()[id]);
        std::thread::scope(|scope| {
            let locked = server.lock().unwrap();
            let pending = scope.spawn(|| service.dispatch(request));
            // The request clones its per-server handle only after its first
            // registry lookup, and cannot recheck while we hold the lock.
            let until = Instant::now() + Duration::from_secs(5);
            while Arc::strong_count(&server) < 3 && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(Arc::strong_count(&server), 3);
            let new_registry =
                replacement_root.map_or_else(|| json!([]), |root| json!([{"id":id, "root":root}]));
            store(&file, &new_registry).unwrap();
            drop(locked);
            let error = pending.join().unwrap().unwrap_err();
            assert!(error.contains(if replacement_root.is_some() {
                "登记路径已改变"
            } else {
                "找不到已接入的服务器"
            }));
        });
    }
}

#[test]
#[ignore = "controlled registry lookup benchmark; run in Release with --nocapture"]
fn benchmark_registry_poll_dispatch() {
    use std::{hint::black_box, time::Instant};

    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    fs::create_dir(&data).unwrap();
    let service = Service::new(data.clone());
    for count in [1, 32, 256] {
        let rows: Vec<_> = (0..count)
            .map(|i| {
                json!({"id":format!("{i:064x}"), "name":format!("测试服务器-{i}"),
                    "kind":"paper", "root":tmp.path().join(format!("server-{i}"))})
            })
            .collect();
        store(&data.join("instances.json"), &json!(rows)).unwrap();
        let id = rows.last().unwrap()["id"].clone();
        let requests = [
            json!({"op":"status","id":id}),
            json!({"op":"logTail","id":id}),
        ];
        for _ in 0..32 {
            for request in &requests {
                assert!(service.dispatch(request.clone()).is_ok());
            }
        }
        let pairs = 600;
        let start = Instant::now();
        for _ in 0..pairs {
            for request in &requests {
                black_box(service.dispatch(request.clone()).unwrap());
            }
        }
        println!(
            "poll_csv,{count},{pairs},{:.3}",
            start.elapsed().as_secs_f64() * 1000.0
        );
    }
}

#[test]
fn overview_preserves_partial_errors_and_respects_hidden_sections() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let root = tmp.path().join("server");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(root.join("server.properties"), "server-port=25579").unwrap();
    let svc = Service::new(data.clone());
    let id = registry::register(&data, &root).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let dir = data.join("servers").join(&id);
    let backup = dir.join("backups/backup-321");
    fs::create_dir_all(&backup).unwrap();
    fs::create_dir_all(dir.join("maintenance")).unwrap();
    fs::write(dir.join("maintenance/pending.json"), b"{").unwrap();
    fs::write(
        backup.join("info.json"),
        r#"{"createdAt":321,"files":["unneeded"]}"#,
    )
    .unwrap();
    let normal = svc.dispatch(json!({"op":"details","id":id})).unwrap();
    assert!(normal.get("overview").is_none());
    let request = || svc.dispatch(json!({"op":"details","id":id,"includeOverview":true}));
    let mut full = request().unwrap();
    let view = full.as_object_mut().unwrap().remove("overview").unwrap();
    assert_eq!(normal, full);
    assert!(view["pending"]["Err"].is_string());
    assert_eq!(view["latestBackup"]["Ok"], json!({"createdAt":321}));
    assert!(view["preferences"].get("jvmArgs").is_none());
    fs::write(backup.join("info.json"), b"{").unwrap();
    assert!(request().unwrap()["overview"]["latestBackup"]["Err"].is_string());
    let mut prefs = Preferences::default();
    prefs.show_maintenance = false;
    prefs.show_backups = false;
    prefs.save(&dir).unwrap();
    let hidden = request().unwrap();
    assert_eq!(hidden["overview"]["pending"], json!({"Ok":0}));
    assert_eq!(hidden["overview"]["latestBackup"], json!({"Ok":null}));
    fs::write(dir.join("clone.json"), b"{").unwrap();
    assert!(request().is_err());
    assert!(svc.dispatch(json!({"op":"status","id":id})).is_ok());
}
