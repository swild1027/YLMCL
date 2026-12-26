use super::*;
use ylmcl_orchestrator::HttpSidecarResolver;

fn with_sidecar(root: &Path, home: &Path, server: &MockServer, with_index: bool) -> InstallPlan {
    let mut plan = base_plan(
        root,
        home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/execution-slow/client"),
            b"client",
        ),
    );
    server.set_body("/execution-slow/client", b"client");
    server.set_body("/benchmark/checksum", sha1_hex(b"checked").as_bytes());
    server.set_body("/benchmark/checked", b"checked");
    let mut lib = planned(
        FileRole::Library,
        TargetRoot::LibrariesDir,
        "checked.jar",
        &server.url("/benchmark/checked"),
        b"checked",
    );
    lib.checksum = ChecksumRef::MavenSidecarSha1 {
        sidecar_url: server.url("/benchmark/checksum"),
    };
    plan.libraries.push(lib);
    if with_index {
        let index = br#"{"objects":{}}"#;
        server.set_body("/execution-slow/index", index);
        plan.asset_index = Some(AssetIndexPlan {
            id: "qa".into(),
            file: planned(
                FileRole::AssetIndex,
                TargetRoot::AssetsDir,
                "indexes/qa.json",
                &server.url("/execution-slow/index"),
                index,
            ),
        });
    } else {
        server.set_body("/execution-slow/lib", b"other");
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            "lib.jar",
            &server.url("/execution-slow/lib"),
            b"other",
        ));
    }
    plan
}

fn adaptive_engine(initial: usize) -> InstallOrchestrator {
    let policy = DownloadConfig {
        concurrency: 8,
        origin_concurrency: 8,
        adaptive: Some(AdaptiveConfig {
            initial,
            ..Default::default()
        }),
        ..Default::default()
    };
    let download = DownloadManager::new(policy.clone()).unwrap();
    let resolver = HttpSidecarResolver::with_download(
        download.clone(),
        Default::default(),
        Duration::from_secs(5),
    );
    InstallOrchestrator::new(
        download,
        Arc::new(resolver),
        OrchestratorConfig {
            max_concurrency: 8,
            download: policy,
            ..Default::default()
        },
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "manual Release critical path comparison with a fresh origin controller"]
async fn measure_critical_path() {
    for round in 0..3 {
        for (index, cap) in [(true, 8), (false, 2), (false, 1)] {
            let (_dir, root, home) = temp_root();
            let server = MockServer::start().await;
            let plan = with_sidecar(&root, &home, &server, index);
            let engine = adaptive_engine(cap);
            let start = Instant::now();
            let prep = if index {
                None
            } else {
                let prep = engine
                    .prepare_during_loader(&plan, &Default::default())
                    .await
                    .unwrap();
                tokio::time::sleep(Duration::from_millis(50)).await;
                prep
            };
            let begin = start.elapsed().as_millis();
            let output = engine
                .install_prepared(
                    InstallInput {
                        plan,
                        instance: instance(),
                    },
                    Default::default(),
                    prep,
                )
                .await
                .unwrap();
            let end = start.elapsed().as_millis();
            assert!(output.marker.is_file());
            assert_no_transaction_leftovers(&root);
            assert_eq!(
                std::fs::read(root.join("libraries/checked.jar")).unwrap(),
                b"checked"
            );
            assert_eq!(std::fs::read(root.join("client.jar")).unwrap(), b"client");
            let seen = server.state.arrivals.lock().unwrap();
            let at = |path: &str| seen.get(path).map(|t| t.duration_since(start).as_millis());
            assert_eq!(server.state.hits.lock().unwrap().values().sum::<usize>(), 4);
            println!(
                "CRITICAL {}",
                serde_json::json!({"round":round, "index":index,"cap":cap,"install_ms":begin,"sha_ms":at("/benchmark/checksum"),"index_ms":at("/execution-slow/index"),"jar_ms":at("/execution-slow/client"),"done_ms":end,"bytes":output.bytes_downloaded})
            );
        }
    }
}

// Gate bodies instead of asserting wall-clock thresholds on shared CI hosts.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn an_independent_asset_index_does_not_wait_for_a_library_checksum() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let plan = with_sidecar(&root, &home, &server, true);
    let held = server.gate("/benchmark/checksum");
    let engine = adaptive_engine(8);
    let task = tokio::spawn(async move {
        engine
            .install(
                InstallInput {
                    plan,
                    instance: instance(),
                },
                Default::default(),
            )
            .await
    });
    tokio::time::timeout(Duration::from_secs(4), async {
        while server.hits("/execution-slow/index") == 0 || server.hits("/benchmark/checksum") == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the index can start before sidecar resolution completes");
    assert_eq!(server.hits("/benchmark/checked"), 0);
    assert!(!root.join("versions/test/test.json").exists());
    held.notify_one();
    let result = task.await.unwrap().unwrap();
    assert_eq!(server.hits("/execution-slow/index"), 1);
    assert_eq!(server.hits("/benchmark/checksum"), 1);
    assert!(result.marker.is_file());
    assert_no_transaction_leftovers(&root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn prefetch_preserves_actual_adaptive_headroom_for_metadata() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let plan = with_sidecar(&root, &home, &server, false);
    let client = server.gate("/execution-slow/client");
    let library = server.gate("/execution-slow/lib");
    let engine = adaptive_engine(2);
    let prep = engine
        .prepare_during_loader(&plan, &Default::default())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(4), async {
        while server.hits("/execution-slow/client") == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let task = tokio::spawn(async move {
        engine
            .install_prepared(
                InstallInput {
                    plan,
                    instance: instance(),
                },
                Default::default(),
                prep,
            )
            .await
    });
    tokio::time::timeout(Duration::from_secs(4), async {
        while server.hits("/benchmark/checksum") == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("two speculative requests must not occupy both live slots");
    client.notify_one();
    library.notify_one();
    let out = task.await.unwrap().unwrap();
    assert!(out.marker.is_file());
    assert_eq!(server.hits("/execution-slow/client"), 1);
    assert_eq!(server.hits("/execution-slow/lib"), 1);
    assert_eq!(server.hits("/benchmark/checked"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn vanilla_index_can_start_before_two_same_origin_bodies_finish() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let index = br#"{"objects":{}}"#;
    server.set_body("/index", index);
    let client = server.gate("/client");
    let library = server.gate("/lib");
    let plan = indexed_plan(&root, &home, &server, index);
    let engine = adaptive_engine(2);
    let task = tokio::spawn(async move {
        engine
            .install(
                InstallInput {
                    plan,
                    instance: instance(),
                },
                Default::default(),
            )
            .await
    });
    wait_until(|| server.hits("/index") == 1 && server.hits("/client") == 1).await;
    assert!(!root.join("versions/test/test.json").exists());
    client.notify_one();
    library.notify_one();
    let outcome = task.await.unwrap().unwrap();
    assert_eq!(server.hits("/index"), 1);
    assert_eq!(server.hits("/lib"), 1);
    assert!(outcome.marker.is_file());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn interrupted_loader_joins_waiting_prefetch_without_opening_a_new_request() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let plan = with_sidecar(&root, &home, &server, false);
    let client = server.gate("/execution-slow/client");
    let engine = adaptive_engine(2);
    let prep = engine
        .prepare_during_loader(&plan, &Default::default())
        .await
        .unwrap()
        .unwrap();
    wait_until(|| server.hits("/execution-slow/client") == 1).await;
    tokio::time::timeout(Duration::from_secs(5), prep.settle())
        .await
        .expect("a held request must not wait for a cancelled metadata phase");
    assert_eq!(server.hits("/execution-slow/lib"), 0);
    assert_eq!(server.hits("/benchmark/checksum"), 0);
    assert!(!root.join("versions/test/test.json").exists());
    assert_no_transaction_leftovers(&root);
    client.notify_one();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn rolling_loader_window_crosses_the_first_batch_without_consuming_owned_inputs() {
    let (_guard, root, home) = temp_root();
    let server = MockServer::start().await;
    let index = br#"{"objects":{}}"#;
    let mut plan = indexed_plan(&root, &home, &server, index);
    server.set_body("/index", index.as_slice());
    let gate = server.gate("/index");
    server.set_body("/client", b"client");
    server.set_body("/lib", b"lib");
    for n in 0..24 {
        let name = format!("sq{n}");
        let path = format!("/r{n}");
        server.set_body(&path, name.as_bytes());
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("{n}.jar"),
            &server.url(&path),
            name.as_bytes(),
        ));
    }
    let orch = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            prefetch_concurrency: 4,
            asset_base_url: Some(server.base.clone()),
            ..Default::default()
        },
    );
    let counts = Arc::new(Mutex::new(Vec::new()));
    let record = counts.clone();
    let inputs = std::collections::HashSet::from([sha1_hex(b"client"), sha1_hex(b"lib")]);
    let early = orch
        .prepare_loader_observed(&plan, &Default::default(), &inputs, move |s| {
            record.lock().unwrap().push(s)
        })
        .await
        .unwrap();
    wait_until(|| {
        counts
            .lock()
            .unwrap()
            .iter()
            .any(|s| s.role == FileRole::Library && s.available == 24 && s.settled)
    })
    .await;
    assert_eq!(server.hits("/index"), 1);
    assert_eq!(server.hits("/lib"), 0);
    assert_eq!(server.hits("/client"), 0);
    assert!(!root.join("libraries/1.jar").exists());
    gate.notify_one();
    let result = orch
        .install_prepared(
            InstallInput {
                plan,
                instance: instance(),
            },
            Default::default(),
            early,
        )
        .await
        .unwrap();
    assert!(result.marker.is_file());
    for n in 0..24 {
        assert_eq!(server.hits(&format!("/r{n}")), 1)
    }
    assert_eq!(server.hits("/client"), 1);
    assert_eq!(server.hits("/lib"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn cancelling_a_rolling_window_stops_admission_and_releases_cache_leases() {
    let (_guard, root, home) = temp_root();
    let server = MockServer::start().await;
    let index = br#"{"objects":{}}"#;
    let plan = indexed_plan(&root, &home, &server, index);
    server.set_body("/index", index.as_slice());
    server.set_body("/lib", b"lib");
    let _gate = server.gate("/lib");
    let cancel = ylmcl_download::CancelToken::default();
    let orch = InstallOrchestrator::new(
        manager(),
        FakeSidecars::failing(),
        OrchestratorConfig::default(),
    );
    let prep = orch
        .prepare_during_loader(&plan, &cancel)
        .await
        .unwrap()
        .unwrap();
    wait_until(|| server.hits("/lib") == 1).await;
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(4), prep.settle())
        .await
        .unwrap();
    assert_eq!(server.hits("/lib"), 1);
    assert!(!root.join("libraries/prepared.jar").exists());
    assert!(!root.join("versions/test/test.json").exists());
}
