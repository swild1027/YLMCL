use std::time::{Duration, Instant};
use ylmcl_download::{
    hold_cache_use, part_path, CancelToken, DownloadConfig, DownloadError, DownloadManager,
    DownloadOptions, DownloadSourceMode, DownloadSpec, SourceHealthConfig,
};

#[tokio::test]
async fn yielding_before_the_first_request_keeps_resume_bytes_and_charges_only_the_cooldown() {
    let cache_root = tempfile::tempdir().unwrap();
    let token = CancelToken::default();
    let cache = hold_cache_use(cache_root.path(), &token).await.unwrap();
    let manager = DownloadManager::with_health(
        DownloadConfig {
            source_mode: DownloadSourceMode::Official,
            ..Default::default()
        },
        SourceHealthConfig {
            failure_threshold: 1,
            cooldown_base: Duration::from_secs(60),
            cooldown_spread: Duration::ZERO,
            ..Default::default()
        },
    )
    .unwrap();
    let source = "http://127.0.0.1:1/a";
    let now = Instant::now();
    let delay = manager.health().record_failure(source, now).unwrap();
    let bytes = b"verified body";
    let hash = ylmcl_storage::sha1_hex(bytes);
    let blob = cache_root.path().join(format!("{hash}.blob"));
    let part = part_path(&blob);
    std::fs::write(&part, &bytes[..3]).unwrap();
    let spec = DownloadSpec::new([source], hash, Some(bytes.len() as u64));
    let options = |limit| DownloadOptions {
        defer_initial_cooldown: true,
        cooldown_wait_limit: Some(limit),
        ..Default::default()
    };
    let total = delay + Duration::from_secs(5);
    let error = tokio::time::timeout(
        Duration::from_secs(4),
        manager.cache_artifact(&cache, &spec, options(total), Duration::from_secs(1), true),
    )
    .await
    .unwrap()
    .expect_err("cold download yields");
    let DownloadError::InitialCooldown {
        until,
        remaining_budget,
    } = error
    else {
        panic!("{error}")
    };
    assert_eq!(until, now + delay);
    assert!(remaining_budget >= Duration::from_secs(5) && remaining_budget < total);
    assert!(!blob.exists());
    assert_eq!(std::fs::read(&part).unwrap(), &bytes[..3]);

    // If another producer completed the private prefix meanwhile, it can
    // satisfy the same acquisition locally, despite zero remaining wait.
    std::fs::write(&part, bytes).unwrap();
    let (found, report) = manager
        .cache_artifact(
            &cache,
            &spec,
            options(Duration::ZERO),
            Duration::from_secs(1),
            false,
        )
        .await
        .unwrap();
    assert_eq!(std::fs::read(found.path()).unwrap(), bytes);
    assert_eq!(report.unwrap().network_bytes, 0);
}

#[tokio::test]
async fn cancellation_cleans_non_retained_parts_only_under_the_original_claim() {
    let dir = tempfile::tempdir().unwrap();
    let cancel = CancelToken::default();
    let cache = hold_cache_use(dir.path(), &cancel).await.unwrap();
    let manager = DownloadManager::with_health(
        DownloadConfig::default(),
        SourceHealthConfig {
            failure_threshold: 1,
            cooldown_base: Duration::from_secs(30),
            cooldown_spread: Duration::ZERO,
            ..Default::default()
        },
    )
    .unwrap();
    let url = "http://127.0.0.1:1/pack";
    manager
        .health()
        .record_failure(url, Instant::now())
        .unwrap();
    let hash = ylmcl_storage::sha1_hex(b"complete");
    let spec = DownloadSpec::new([url], hash.clone(), Some(8));
    let file = part_path(&dir.path().join(format!("{hash}.blob")));
    let options = |token: &CancelToken| DownloadOptions {
        cancel: Some(token.clone()),
        defer_initial_cooldown: true,
        ..Default::default()
    };
    std::fs::write(&file, b"old").unwrap();
    let work = manager.cache_artifact(
        &cache,
        &spec,
        options(&cancel),
        Duration::from_secs(5),
        false,
    );
    let stop = async {
        // Cancel only once the real producer holds the claim. Before that
        // point another job could still own the prefix.
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                tokio::time::sleep(Duration::from_millis(5)).await;
                if ylmcl_download::lock::BlobLock::try_acquire(dir.path(), &hash)
                    .unwrap()
                    .is_none()
                {
                    break;
                }
            }
        })
        .await
        .expect("download did not claim its part");
        cancel.cancel();
    };
    let (result, ()) =
        tokio::time::timeout(Duration::from_secs(8), async { tokio::join!(work, stop) })
            .await
            .expect("cancelled waiter did not settle");
    assert!(matches!(result, Err(DownloadError::Cancelled { .. })));
    assert!(!file.exists());

    let second = CancelToken::default();
    let yielded = manager
        .cache_artifact(
            &cache,
            &spec,
            options(&second),
            Duration::from_secs(5),
            false,
        )
        .await;
    assert!(matches!(
        yielded,
        Err(DownloadError::InitialCooldown { .. })
    ));
    let _owner = ylmcl_download::lock::BlobLock::try_acquire(dir.path(), &hash)
        .unwrap()
        .unwrap();
    std::fs::write(&file, b"new").unwrap();
    second.cancel();
    drop(yielded);
    assert_eq!(std::fs::read(file).unwrap(), b"new");
}
