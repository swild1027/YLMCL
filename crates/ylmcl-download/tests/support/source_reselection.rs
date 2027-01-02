use super::*;

#[tokio::test]
async fn a_stalled_body_is_kept_until_a_matching_range_pulls_ahead() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn check(malformed: bool) {
        const SIZE: usize = 512 * 1024;
        const KEPT: usize = 8192;
        let bytes = (0..SIZE).map(|n| (n % 251) as u8).collect::<Vec<_>>();
        let body = bytes.clone();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/artifact", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut original, _) = listener.accept().await.unwrap();
            let mut buf = [0; 4096];
            original.read(&mut buf).await.unwrap();
            original
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\nConnection: close\r\n\r\n"
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            original.write_all(&body[..KEPT]).await.unwrap();
            let (mut candidate, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let n = candidate.read(&mut buf).await.unwrap();
                assert!(n > 0 && request.len() < 8192);
                request.extend_from_slice(&buf[..n]);
            }
            assert!(String::from_utf8(request)
                .unwrap()
                .to_ascii_lowercase()
                .contains(&format!("range: bytes={KEPT}-")));
            let start = KEPT + usize::from(malformed);
            candidate.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{SIZE}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",SIZE-1,SIZE-start).as_bytes()).await.unwrap();
            if malformed {
                drop(candidate);
                tokio::time::sleep(Duration::from_millis(100)).await;
                original.write_all(&body[KEPT..]).await.unwrap();
            } else {
                candidate.write_all(&body[KEPT..]).await.unwrap();
            }
        });
        let tmp = temp_dir();
        let target = tmp.path().join("verified");
        let spec = DownloadSpec::new([url], sha1(&bytes), Some(SIZE as u64));
        let manager = DownloadManager::new(DownloadConfig {
            idle_timeout: Duration::from_secs(15),
            ..config()
        })
        .unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(12),
            manager.download(&spec, &target, DownloadOptions::default()),
        )
        .await
        .unwrap()
        .unwrap();
        server.await.unwrap();
        assert_eq!(result.switched_slow_tail, !malformed);
        assert_eq!(result.network_bytes, SIZE as u64);
        assert_eq!(std::fs::read(target).unwrap(), bytes);
    }
    tokio::join!(check(false), check(true));
}

#[tokio::test]
async fn only_a_new_manual_attempt_may_reopen_a_local_outage() {
    let origin = MockServer::start().await;
    let manager = DownloadManager::with_health(
        config(),
        SourceHealthConfig {
            failure_threshold: 1,
            cooldown_base: Duration::from_secs(90),
            ..Default::default()
        },
    )
    .unwrap();
    let url = origin.url("/ok");
    let stale = CancelToken::for_task();
    stale.mark_manual_retry();
    tokio::time::sleep(Duration::from_millis(5)).await;
    manager
        .health()
        .record_failure(&url, Instant::now())
        .unwrap();
    let tmp = temp_dir();
    let dst = tmp.path().join("recovered");
    let spec = DownloadSpec::new([url], sha1(b"hello world"), Some(11));
    let options = |token| DownloadOptions {
        cooldown_wait_limit: Some(Duration::ZERO),
        cancel: Some(token),
        ..Default::default()
    };
    for token in [stale, CancelToken::for_task()] {
        assert!(matches!(
            manager.download(&spec, &dst, options(token)).await,
            Err(DownloadError::AllSourcesCooling { .. })
        ));
    }
    assert_eq!(origin.hits("/ok"), 0);
    let retry = CancelToken::for_task();
    retry.mark_manual_retry();
    manager
        .download(&spec, &dst, options(retry.child()))
        .await
        .unwrap();
    assert_eq!(origin.hits("/ok"), 1);
    assert_eq!(std::fs::read(dst).unwrap(), b"hello world");
}

#[tokio::test]
async fn one_probe_per_retry_and_no_probe_inside_retry_after() {
    for rate_limit in [false, true] {
        let server = MockServer::start().await;
        let manager = DownloadManager::with_health(
            config(),
            SourceHealthConfig {
                failure_threshold: 1,
                cooldown_base: Duration::from_secs(90),
                ..Default::default()
            },
        )
        .unwrap();
        let token = CancelToken::for_task();
        let path = if rate_limit {
            "/rate-long"
        } else {
            "/always-500"
        };
        let url = server.url(path);
        if rate_limit {
            manager.fetch_bytes(&url, 128, &token).await.unwrap_err();
        } else {
            manager
                .health()
                .record_failure(&url, Instant::now() - Duration::from_secs(1))
                .unwrap();
        }
        token.mark_manual_retry();
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..16 {
            let (manager, url, child) = (manager.clone(), url.clone(), token.child());
            tasks.spawn(async move { manager.fetch_bytes(&url, 128, &child).await.unwrap_err() });
        }
        while let Some(result) = tasks.join_next().await {
            result.unwrap();
        }
        assert_eq!(server.hits(path), 1);
    }
}

#[tokio::test]
async fn a_healthy_alternative_is_attempted_before_repeating_a_503_or_500() {
    let first = MockServer::start().await;
    let second = MockServer::start().await;
    let tmp = temp_dir();
    let spec = DownloadSpec::new(
        [first.url("/always-500"), second.url("/ok")],
        sha1(b"hello world"),
        Some(11),
    );
    let result = manager()
        .download(&spec, &tmp.path().join("done"), DownloadOptions::default())
        .await
        .unwrap();
    assert_eq!(first.hits("/always-500"), 1);
    assert_eq!(result.attempts, 2);
    assert_eq!(result.source_index, 1);
}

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
