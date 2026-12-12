use super::*;

#[tokio::test]
async fn a_mirror_that_recovers_during_a_failed_transfer_is_reconsidered() {
    let primary = MockServer::start().await;
    let mirror = MockServer::start().await;
    let dest = temp_dir();
    let output = dest.path().join("verified.bin");
    let config = DownloadConfig {
        max_attempts: 1,
        cooldown_wait_limit: Duration::ZERO,
        ..config()
    };
    let manager = DownloadManager::with_health(
        config,
        SourceHealthConfig {
            failure_threshold: 1,
            cooldown_base: Duration::from_secs(1),
            cooldown_spread: Duration::ZERO,
            ..Default::default()
        },
    )
    .unwrap();
    let mirror_url = mirror.url("/bad-sha"); // Returns exactly the requested bytes below.
    let cooled_at = Instant::now();
    manager
        .health()
        .record_failure(&mirror_url, cooled_at)
        .unwrap();
    let request = DownloadSpec::new(
        [primary.url("/hold-body"), mirror_url],
        sha1(b"hello worle"),
        Some(11),
    );
    let (result, ()) = tokio::join!(
        manager.download(&request, &output, DownloadOptions::default()),
        async {
            tokio::time::timeout(Duration::from_secs(2), primary.held_body_started())
                .await
                .unwrap();
            tokio::time::sleep_until((cooled_at + Duration::from_secs(1)).into()).await;
            primary.finish_held_body();
        }
    );
    eprintln!(
        "recovered mirror: elapsed_ms={} requests={}/{} published={}",
        cooled_at.elapsed().as_millis(),
        primary.hits("/hold-body"),
        mirror.hits("/bad-sha"),
        output.is_file()
    );
    let report = result.unwrap();
    assert_eq!((report.source_index, report.attempts), (1, 2));
    assert_eq!(
        (primary.hits("/hold-body"), mirror.hits("/bad-sha")),
        (1, 1)
    );
    assert_eq!(std::fs::read(output).unwrap(), b"hello worle");
}

#[tokio::test]
async fn a_still_cooling_alternative_can_return_before_the_primary_retry_deadline() {
    let primary = MockServer::start().await;
    let mirror = MockServer::start().await;
    let dir = temp_dir();
    let manager = DownloadManager::with_health(
        config(),
        SourceHealthConfig {
            failure_threshold: 1,
            cooldown_base: Duration::from_secs(1),
            cooldown_spread: Duration::ZERO,
            ..Default::default()
        },
    )
    .unwrap();
    let mirror_url = mirror.url("/ok");
    let earlier = Instant::now() - Duration::from_millis(600);
    manager
        .health()
        .record_failure(&mirror_url, earlier)
        .unwrap();
    let request = DownloadSpec::new(
        [primary.url("/rate-long"), mirror_url],
        sha1(b"hello world"),
        Some(11),
    );
    let result = manager
        .download(
            &request,
            dir.path().join("payload"),
            DownloadOptions {
                cooldown_wait_limit: Some(Duration::from_millis(850)),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(result.unwrap().source_index, 1);
    assert!(earlier.elapsed() >= Duration::from_secs(1));
    assert_eq!((primary.hits("/rate-long"), mirror.hits("/ok")), (1, 1));
}

#[tokio::test]
async fn reselecting_does_not_retry_exhausted_routes_or_restart_the_file() {
    let a = MockServer::start().await;
    let b = MockServer::start().await;
    let dir = temp_dir();
    let cfg = DownloadConfig {
        max_attempts: 2,
        ..config()
    };
    let manager = DownloadManager::with_health(
        cfg,
        SourceHealthConfig {
            failure_threshold: 3,
            cooldown_base: Duration::from_secs(1),
            cooldown_spread: Duration::ZERO,
            ..Default::default()
        },
    )
    .unwrap();
    let b_url = b.url("/missing");
    // B will recover after A's two attempts, but A must not be reset by
    // the return to source selection, nor the whole file deferrable again.
    for _ in 0..3 {
        manager
            .health()
            .record_failure(&b_url, Instant::now() - Duration::from_millis(600));
    }
    let spec = DownloadSpec::new(
        [a.url("/always-500"), b_url],
        sha1(b"hello world"),
        Some(11),
    );
    let dest = dir.path().join("not-published");
    let result = manager
        .download(
            &spec,
            &dest,
            DownloadOptions {
                defer_initial_cooldown: true,
                ..Default::default()
            },
        )
        .await;
    assert!(
        matches!(
            result,
            Err(DownloadError::Status {
                status: 404,
                attempts: 3,
                ..
            })
        ),
        "{result:?}"
    );
    assert_eq!((a.hits("/always-500"), b.hits("/missing")), (2, 1));
    assert!(!dest.exists());
}

#[tokio::test]
async fn cooldown_reports_the_blocked_redirect_destination_without_its_query() {
    let a = MockServer::start().await;
    let b = MockServer::start().await;
    a.redirect_to(b.url("/ok?signature=test-only"));
    let dir = temp_dir();
    let manager = DownloadManager::with_health(
        config(),
        SourceHealthConfig {
            failure_threshold: 1,
            cooldown_base: Duration::from_secs(60),
            cooldown_spread: Duration::ZERO,
            ..Default::default()
        },
    )
    .unwrap();
    manager
        .health()
        .record_failure(&b.url("/other"), Instant::now())
        .unwrap();
    let result = manager
        .download(
            &spec(&a, &["/redirect"], b"hello world"),
            dir.path().join("target"),
            DownloadOptions {
                cooldown_wait_limit: Some(Duration::ZERO),
                ..Default::default()
            },
        )
        .await;
    let Err(DownloadError::AllSourcesCooling { sources, .. }) = result else {
        panic!("{result:?}")
    };
    assert_eq!(sources, vec![b.url("/ok")]);
    assert_eq!(a.hits("/redirect"), 1);
    assert_eq!(b.hits("/ok?signature=test-only"), 0);
}
