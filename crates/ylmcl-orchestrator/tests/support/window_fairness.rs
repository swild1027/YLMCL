#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_cooling_prefetch_hands_its_wait_to_the_batch_without_starving_the_healthy_file() {
    for during_loader in [true, false] {
        check_cooling_prefetch(during_loader).await;
    }
}

async fn check_cooling_prefetch(during_loader: bool) {
    let (_dir, root, home) = temp_root();
    let (cold, healthy) = (MockServer::start().await, MockServer::start().await);
    cold.set_body("/client", b"c".to_vec());
    cold.set_body("/slow", b"s".to_vec());
    healthy.set_body("/ready", b"r".to_vec());
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &cold.url("/client"),
            b"c",
        ),
    );
    plan.libraries = vec![
        planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            "01.jar",
            &cold.url("/slow"),
            b"s",
        ),
        planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            "02.jar",
            &healthy.url("/ready"),
            b"r",
        ),
    ];
    let config = OrchestratorConfig {
        download: DownloadConfig {
            concurrency: 2,
            origin_concurrency: 2,
            max_attempts: 1,
            ..Default::default()
        },
        max_concurrency: 2,
        prefetch_concurrency: 2,
        ..Default::default()
    };
    let downloader = DownloadManager::with_health(
        config.download.clone(),
        SourceHealthConfig {
            failure_threshold: 1,
            cooldown_base: Duration::from_secs(45),
            cooldown_spread: Duration::ZERO,
            ..Default::default()
        },
    )
    .unwrap();
    downloader
        .health()
        .record_failure(&cold.url("/seed"), Instant::now());
    let orch = InstallOrchestrator::new(downloader, FakeSidecars::failing(), config);
    let stop = CancelToken::default();
    let prepared = if during_loader {
        Some(
            orch.prepare_during_loader(&plan, &stop)
                .await
                .unwrap()
                .expect("active prefetch"),
        )
    } else {
        None
    };
    let observed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let progress = observed.clone();
    let cancel = stop.clone();
    let options = InstallOptions {
        cancel: stop,
        facts: Some(ylmcl_orchestrator::FactSink::new(move |fact| match fact {
            InstallEvent::FileStaged { target, .. } if target.ends_with("02.jar") => {
                cancel.cancel()
            }
            InstallEvent::CachePreparation {
                total: 1,
                available: 0,
                failed: 0,
                settled: true,
            } => progress.store(true, Ordering::Relaxed),
            _ => {}
        })),
        ..Default::default()
    };
    let input = InstallInput {
        plan,
        instance: instance(),
    };
    let result = tokio::time::timeout(
        Duration::from_secs(12),
        orch.install_prepared(input, options, prepared),
    )
    .await
    .expect("the healthy file must be staged without waiting out the cold origin");
    if !during_loader {
        assert!(
            observed.load(Ordering::Relaxed),
            "yielded prefetch is settled, not failed"
        );
    }
    assert!(
        matches!(result, Err(OrchestratorError::Cancelled)),
        "{result:?}"
    );
    assert_eq!(healthy.hits("/ready"), 1);
    assert_eq!(cold.hits("/client") + cold.hits("/slow"), 0);
    assert!(!root.join("versions/test/test.json").exists());
    assert!(!root.join("libraries/02.jar").exists());
    assert_no_transaction_leftovers(&root);
}
