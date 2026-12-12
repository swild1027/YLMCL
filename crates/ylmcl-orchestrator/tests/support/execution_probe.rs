//! Manual loopback comparison; exercise the public vanilla install transaction.
use super::*;
use std::sync::OnceLock;
use ylmcl_orchestrator::FactSink;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "manual Release execution-window measurement"]
async fn measure_stage3_execution() {
    let scenario = std::env::var("EXECUTION_CASE").unwrap_or_else(|_| "slow".into());
    let warm = scenario == "warm";
    let cancel = scenario == "cancel";
    let all = scenario == "all" || warm;
    let mixed = scenario == "mixed" || scenario == "disk";
    let count = if scenario == "disk" { 48 } else { 12 };
    let (a, b) = (MockServer::start().await, MockServer::start().await);
    let (_dir, root, home) = temp_root();
    let cache = home.join("probe-cache");
    std::fs::create_dir_all(&cache).unwrap();
    let mut files = Vec::new();
    let mut expected = Vec::new();
    for i in 0..count {
        let origin = if all || (mixed && i % 2 == 0) || (!mixed && i < 4) {
            &a
        } else {
            &b
        };
        let slow = std::ptr::eq(origin, &b) && (scenario == "slow" || cancel);
        let path = if slow {
            format!("/execution-slow/{i}")
        } else {
            format!("/item/{i}")
        };
        let data = vec![(17 + i) as u8; 4096];
        origin.set_body(&path, data.clone());
        if warm {
            std::fs::write(cache.join(format!("{}.blob", sha1_hex(&data))), &data).unwrap();
        }
        let file = format!("{i:03}.jar");
        files.push(planned(
            if i == 0 {
                FileRole::ClientJar
            } else {
                FileRole::Library
            },
            if i == 0 {
                TargetRoot::GameDir
            } else {
                TargetRoot::LibrariesDir
            },
            &file,
            &origin.url(&path),
            &data,
        ));
        expected.push((
            if i == 0 {
                root.join(file)
            } else {
                root.join("libraries").join(file)
            },
            data,
        ));
    }
    let mut plan = base_plan(&root, &home, files.remove(0));
    plan.libraries = files;
    let cfg = OrchestratorConfig {
        download: DownloadConfig {
            concurrency: 4,
            origin_concurrency: 4,
            adaptive: None,
            max_attempts: 1,
            ..Default::default()
        },
        max_concurrency: 4,
        download_cache: Some(cache),
        prefetch_concurrency: 0,
        ..Default::default()
    };
    let manager = DownloadManager::with_health(
        cfg.download.clone(),
        SourceHealthConfig {
            failure_threshold: 1,
            cooldown_base: Duration::from_secs(1),
            cooldown_spread: Duration::ZERO,
            ..Default::default()
        },
    )
    .unwrap();
    let first = Arc::new(OnceLock::<Instant>::new());
    let high = Arc::new(AtomicUsize::new(0));
    let (first2, high2) = (first.clone(), high.clone());
    let states = [a.state.clone(), b.state.clone()];
    let staged = Arc::new(AtomicUsize::new(0));
    let n = staged.clone();
    let sink = FactSink::new(move |event| {
        if matches!(event, InstallEvent::FileStaged { .. }) {
            let _ = first2.set(Instant::now());
            let seen: usize = states
                .iter()
                .map(|s| s.hits.lock().unwrap().values().sum::<usize>())
                .sum();
            let previous = n.fetch_add(1, Ordering::Relaxed);
            high2.fetch_max(seen.saturating_sub(previous), Ordering::Relaxed);
        }
    });
    let token = CancelToken::default();
    let opts = InstallOptions {
        facts: Some(sink),
        cancel: token.clone(),
        ..Default::default()
    };
    let started = Instant::now();
    if !mixed {
        manager.health().record_failure(&a.url("/seed"), started);
    }
    let hold = manager.clone();
    let sample = tokio::spawn(async move {
        tokio::time::sleep_until(tokio::time::Instant::from_std(
            started + Duration::from_millis(150),
        ))
        .await;
        let permits = hold.available_permits();
        if cancel {
            token.cancel();
        }
        permits
    });
    let result = InstallOrchestrator::new(manager, FakeSidecars::failing(), cfg)
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            opts,
        )
        .await;
    let elapsed = started.elapsed().as_millis();
    let permits = sample.await.unwrap();
    let hits = |s: &MockServer| s.state.hits.lock().unwrap().values().sum::<usize>();
    let bytes = if cancel {
        assert!(
            matches!(result, Err(OrchestratorError::Cancelled)),
            "{result:?}"
        );
        assert!(!root.join("versions/test/test.json").exists());
        assert!(expected.iter().all(|(target, _)| !target.exists()));
        0
    } else {
        let result = result.unwrap();
        assert!(result.marker.is_file());
        for (target, bytes) in &expected {
            assert_eq!(&std::fs::read(target).unwrap(), bytes);
        }
        assert_eq!(hits(&a) + hits(&b), if warm { 0 } else { count });
        result.bytes_downloaded
    };
    assert_no_transaction_leftovers(&root);
    let ms = |t: Option<&Instant>| t.map(|x| x.duration_since(started).as_millis());
    println!(
        "EXECUTION {}",
        serde_json::json!({"scenario":scenario,"total_ms":elapsed,
        "first_b_ms":ms(b.state.first.get()),"first_a_ms":ms(a.state.first.get()),"stage_ms":ms(first.get()),
        "a_hits":hits(&a),"b_hits":hits(&b),"bytes":bytes,"permits_150ms":permits,
        "received_minus_previously_staged_high":high.load(Ordering::Relaxed),"staged":staged.load(Ordering::Relaxed)})
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires a real Minecraft asset index and its verified local objects"]
async fn real_vanilla_manifest() {
    let index = PathBuf::from(std::env::var_os("YLMCL_REPLAY_ASSET_INDEX").unwrap());
    let payload = std::fs::read(&index).unwrap();
    let doc: Value = serde_json::from_slice(&payload).unwrap();
    let objects = doc["objects"].as_object().unwrap();
    let src = index.parent().unwrap().parent().unwrap().join("objects");
    let server = MockServer::start().await;
    let mut unique = HashSet::new();
    for meta in objects.values() {
        let hash = meta["hash"].as_str().unwrap();
        assert!(hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
        if unique.insert(hash) {
            let suffix = format!("{}/{hash}", &hash[..2]);
            let body = std::fs::read(src.join(&suffix)).unwrap();
            assert_eq!(sha1_hex(&body), hash);
            server.set_body(&format!("/{suffix}"), body);
        }
    }
    server.set_body("/index", &payload[..]);
    server.set_body("/client", b"client");
    server.set_body("/lib", b"lib");
    let (_d, root, home) = temp_root();
    let input = InstallInput {
        plan: indexed_plan(&root, &home, &server, &payload),
        instance: instance(),
    };
    let config = OrchestratorConfig {
        max_concurrency: 4,
        download: DownloadConfig {
            concurrency: 4,
            origin_concurrency: 4,
            ..Default::default()
        },
        asset_base_url: Some(server.base.clone()),
        ..Default::default()
    };
    let orch = InstallOrchestrator::new(
        DownloadManager::new(config.download.clone()).unwrap(),
        FakeSidecars::failing(),
        config,
    );
    for phase in ["cold", "warm"] {
        let first = Arc::new(OnceLock::new());
        let observed = first.clone();
        let now = Instant::now();
        let start_hits: usize = server.state.hits.lock().unwrap().values().sum();
        let result = orch
            .install(
                input.clone(),
                InstallOptions {
                    facts: Some(FactSink::new(move |e| {
                        if matches!(e, InstallEvent::FileStaged { .. }) {
                            let _ = observed.set(now.elapsed().as_millis());
                        }
                    })),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let elapsed = now.elapsed().as_millis();
        let hits = server.state.hits.lock().unwrap().values().sum::<usize>() - start_hits;
        if phase == "warm" {
            assert_eq!((hits, result.bytes_downloaded), (0, 0));
        }
        for &h in &unique {
            let file = root.join(format!("assets/objects/{}/{h}", &h[..2]));
            assert_eq!(sha1_hex(&std::fs::read(file).unwrap()), h);
            assert_eq!(server.hits(&format!("/{}/{h}", &h[..2])), 1);
        }
        assert!(result.marker.is_file());
        assert_no_transaction_leftovers(&root);
        println!(
            "MANIFEST {}",
            serde_json::json!({"phase":phase,"logical":objects.len(),"distinct":unique.len(),"http":hits,"installed":result.files_installed,"bytes":result.bytes_downloaded,"stage_ms":first.get(),"total_ms":elapsed})
        );
    }
}
