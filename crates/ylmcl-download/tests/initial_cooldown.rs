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
        manager.cache_artifact(&cache, &spec, options(total), Duration::from_secs(1), false),
    )
    .await
    .unwrap()
    .err()
    .expect("cold download yields");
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
