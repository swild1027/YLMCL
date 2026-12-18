mod common;

use std::time::{Duration, Instant};

use common::{meta_of, part_of, range_body, sha1, temp_dir, MockServer};
use ylmcl_download::{
    CancelToken, DownloadConfig, DownloadError, DownloadManager, DownloadOptions, DownloadRuntime,
    DownloadSpec, SourceHealthConfig,
};

#[tokio::test]
async fn small_fresh_and_incomplete_transfers_keep_the_same_publication_contract() {
    let server = MockServer::start().await;
    let temp = temp_dir();
    let manager = manager();
    let spec = DownloadSpec::new([server.url("/ok")], sha1(b"hello world"), Some(11));
    for name in ["fresh", "empty", "malformed", "stale"] {
        let dest = temp.path().join(name);
        tokio::fs::write(&dest, b"prior").await.unwrap();
        if name != "fresh" {
            tokio::fs::write(part_of(&dest), b"").await.unwrap();
        }
        if name == "malformed" {
            tokio::fs::write(meta_of(&dest), b"{").await.unwrap();
        }
        if name == "stale" {
            tokio::fs::write(part_of(&dest), b"stale").await.unwrap();
            let prior = serde_json::json!({"checksum":ylmcl_storage::FileHash::sha1(sha1(b"other")),"etag":null,"last_modified":null});
            tokio::fs::write(meta_of(&dest), prior.to_string())
                .await
                .unwrap();
        }
        let report = manager
            .download(&spec, &dest, DownloadOptions::default())
            .await
            .unwrap();
        assert_eq!(report.attempts, 1);
        assert_eq!(report.resumed_from, 0);
        assert_eq!(tokio::fs::read(&dest).await.unwrap(), b"hello world");
        assert!(!part_of(&dest).exists() && !meta_of(&dest).exists());
    }
}

fn config() -> DownloadConfig {
    DownloadConfig {
        concurrency: 4,
        origin_concurrency: 4,
        adaptive: None,
        max_attempts: 3,
        base_backoff: Duration::from_millis(5),
        max_backoff: Duration::from_millis(50),
        idle_timeout: Duration::from_secs(2),
        first_byte_timeout: Duration::from_secs(2),
        connect_timeout: Duration::from_secs(2),
        user_agent: "ylmcl-test".to_string(),
        source_mode: ylmcl_download::DownloadSourceMode::Auto,
        verbose: false,
        cooldown_wait_limit: Duration::from_secs(60),
        speed_limit: None,
    }
}

fn manager() -> DownloadManager {
    DownloadManager::new(config()).unwrap()
}

#[tokio::test]
async fn all_external_hashes_share_verified_blobs_and_gc_prunes_aliases() {
    use ylmcl_storage::{hash_bytes, FileHash, HashAlgorithm};
    let server = MockServer::start().await;
    let dir = temp_dir();
    let body = b"hello world";
    for (index, algorithm) in [
        HashAlgorithm::Sha1,
        HashAlgorithm::Sha256,
        HashAlgorithm::Sha512,
        HashAlgorithm::Md5,
        HashAlgorithm::Murmur2,
    ]
    .into_iter()
    .enumerate()
    {
        let cache = dir.path().join(format!("cache-{index}"));
        let spec = DownloadSpec::with_checksum(
            [server.url("/ok")],
            FileHash {
                algorithm,
                value: hash_bytes(body, algorithm),
            },
            Some(body.len() as u64),
        );
        let first = dir.path().join(format!("first-{index}"));
        let second = dir.path().join(format!("second-{index}"));
        let download = manager();
        let (a, b) = tokio::join!(
            download.copy_cached(
                &cache,
                &spec,
                &first,
                DownloadOptions::default(),
                Duration::from_secs(3),
                true
            ),
            download.copy_cached(
                &cache,
                &spec,
                &second,
                DownloadOptions::default(),
                Duration::from_secs(3),
                true
            )
        );
        a.unwrap();
        b.unwrap();
        assert_eq!(
            download
                .cache_hit_counter()
                .load(std::sync::atomic::Ordering::Relaxed),
            1,
            "{algorithm:?}"
        );
        assert_eq!(
            server.hits("/ok"),
            index + 1,
            "concurrent users download once for {algorithm:?}"
        );
        assert_eq!(std::fs::read(&second).unwrap(), body);
        std::fs::write(&first, b"user edit").unwrap();
        assert_eq!(std::fs::read(&second).unwrap(), body);
        assert_eq!(
            std::fs::read(cache.join(format!("{}.blob", sha1(body)))).unwrap(),
            body
        );
        let aliases = cache.join(".ylmcl/aliases");
        let report = ylmcl_download::gc_download_cache(
            &cache,
            &ylmcl_download::CacheGcPolicy {
                max_idle: Duration::ZERO,
                max_bytes: 0,
            },
            &Default::default(),
            std::time::SystemTime::now() + Duration::from_secs(1),
        )
        .await
        .unwrap();
        assert!(!report.deleted.is_empty());
        if aliases.exists() {
            assert_eq!(std::fs::read_dir(aliases).unwrap().count(), 0);
        }
    }
}

#[tokio::test]
async fn corrupt_external_cache_is_revalidated_and_refetched() {
    use ylmcl_storage::{hash_bytes, FileHash, HashAlgorithm};
    let server = MockServer::start().await;
    let dir = temp_dir();
    let cache = dir.path().join("cache");
    let spec = DownloadSpec::with_checksum(
        [server.url("/ok")],
        FileHash::new("sha512", hash_bytes(b"hello world", HashAlgorithm::Sha512)).unwrap(),
        Some(11),
    );
    let download = manager();
    download
        .copy_cached(
            &cache,
            &spec,
            &dir.path().join("a"),
            DownloadOptions::default(),
            Duration::from_secs(3),
            true,
        )
        .await
        .unwrap();
    std::fs::write(
        cache.join(format!("{}.blob", sha1(b"hello world"))),
        b"wrong bytes",
    )
    .unwrap();
    download
        .copy_cached(
            &cache,
            &spec,
            &dir.path().join("b"),
            DownloadOptions::default(),
            Duration::from_secs(3),
            true,
        )
        .await
        .unwrap();
    assert_eq!(server.hits("/ok"), 2);
    assert_eq!(std::fs::read(dir.path().join("b")).unwrap(), b"hello world");
}

#[tokio::test]
async fn verified_reuse_refreshes_eviction_without_touching_payload_or_partial_age() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let cache = dir.path().join("cache");
    let body = b"hello world";
    let first = spec(&server, &["/ok"], body);
    let second = spec(&server, &["/unavailable-mirror"], body);
    let get = |spec: DownloadSpec, name: &str| {
        let target = dir.path().join(name);
        let cache = &cache;
        async move {
            manager()
                .copy_cached(
                    cache,
                    &spec,
                    &target,
                    Default::default(),
                    Duration::from_secs(3),
                    true,
                )
                .await
        }
    };
    get(first, "first").await.unwrap();
    let key = sha1(body);
    let blob = cache.join(format!("{key}.blob"));
    let other = cache.join(format!("{}.blob", sha1(b"not used")));
    let partial = part_of(&blob);
    let old = std::time::SystemTime::now() - Duration::from_secs(3 * 86400);
    std::fs::File::options()
        .write(true)
        .open(&blob)
        .unwrap()
        .set_modified(old)
        .unwrap();
    for file in [&other, &partial] {
        std::fs::File::create(file)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    let payload_time = std::fs::metadata(&blob).unwrap().modified().unwrap();
    get(second.clone(), "second").await.unwrap();
    assert_eq!(server.hits("/unavailable-mirror"), 0);
    assert_eq!(std::fs::read(dir.path().join("second")).unwrap(), body);
    assert_eq!(
        std::fs::metadata(&blob).unwrap().modified().unwrap(),
        payload_time
    );
    let marker = cache.join(".ylmcl/access").join(&key);
    let recorded = std::fs::metadata(&marker).unwrap().modified().unwrap();
    assert!(recorded > payload_time);
    get(second, "third").await.unwrap();
    assert_eq!(
        std::fs::metadata(&marker).unwrap().modified().unwrap(),
        recorded,
        "hot bursts do not rewrite metadata"
    );

    let policy = ylmcl_download::CacheGcPolicy {
        max_idle: Duration::from_secs(86400),
        max_bytes: u64::MAX,
    };
    let result = ylmcl_download::gc_download_cache(
        &cache,
        &policy,
        &Default::default(),
        std::time::SystemTime::now(),
    )
    .await
    .unwrap();
    assert!(result.deleted.contains(&other));
    assert!(result.deleted.contains(&partial));
    assert!(
        blob.is_file(),
        "a verified recent hit preserves the old canonical payload"
    );
    assert!(marker.is_file());
    // A newer-written but unused object loses under a size limit to the
    // old-written, actually used payload.
    let competitor = sha1(b"not visited");
    let competitor = cache.join(format!("{competitor}.blob"));
    std::fs::write(&competitor, b"not visited").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&competitor)
        .unwrap()
        .set_modified(recorded - Duration::from_secs(3600))
        .unwrap();
    ylmcl_download::gc_download_cache(
        &cache,
        &ylmcl_download::CacheGcPolicy {
            max_bytes: body.len() as u64,
            ..policy.clone()
        },
        &Default::default(),
        std::time::SystemTime::now(),
    )
    .await
    .unwrap();
    assert!(blob.is_file() && !competitor.exists());
    ylmcl_download::gc_download_cache(
        &cache,
        &ylmcl_download::CacheGcPolicy {
            max_bytes: 0,
            ..policy
        },
        &Default::default(),
        std::time::SystemTime::now(),
    )
    .await
    .unwrap();
    assert!(!blob.exists() && !marker.exists());
    assert_eq!(
        std::fs::read(dir.path().join("third")).unwrap(),
        body,
        "the instance file is not a cache link"
    );
}

#[tokio::test]
async fn a_same_size_corrupt_sha1_hit_refetches_without_publishing_bad_bytes() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let cache = dir.path().join("cache");
    std::fs::create_dir(&cache).unwrap();
    let wanted = b"hello world";
    let available = spec(&server, &["/ok"], wanted);
    let blob = cache.join(format!("{}.blob", sha1(wanted)));
    std::fs::write(&blob, b"bad payload").unwrap(); // same length as expected
    let target = dir.path().join("file");
    std::fs::write(&target, b"prior visible content").unwrap();
    let unavailable = spec(&server, &["/always-500"], wanted);
    assert!(manager()
        .copy_cached(
            &cache,
            &unavailable,
            &target,
            Default::default(),
            Duration::from_secs(3),
            true
        )
        .await
        .is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"prior visible content");
    std::fs::write(&blob, b"bad payload").unwrap();
    let refill = manager();
    refill
        .copy_cached(
            &cache,
            &available,
            &target,
            Default::default(),
            Duration::from_secs(3),
            true,
        )
        .await
        .unwrap();
    assert_eq!(
        refill
            .cache_hit_counter()
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
    assert_eq!(std::fs::read(&target).unwrap(), wanted);
    assert_eq!(server.hits("/ok"), 1);
}

#[tokio::test]
async fn broken_advisory_metadata_keeps_downloads_usable_and_does_not_authorize_eviction() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let cache = dir.path().join("cache");
    let internals = cache.join(".ylmcl");
    std::fs::create_dir_all(&internals).unwrap();
    let blocked = internals.join("access");
    std::fs::write(&blocked, b"not a cache metadata directory").unwrap();
    let body = b"hello world";
    let path = cache.join(format!("{}.blob", sha1(body)));
    std::fs::write(&path, body).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(48 * 3600))
        .unwrap();
    let request = spec(&server, &["/unavailable-mirror"], body);
    let result = dir.path().join("independent");
    manager()
        .copy_cached(
            &cache,
            &request,
            &result,
            Default::default(),
            Duration::from_secs(3),
            true,
        )
        .await
        .unwrap();
    assert_eq!(std::fs::read(&result).unwrap(), body);
    assert_eq!(
        std::fs::read(&blocked).unwrap(),
        b"not a cache metadata directory"
    );
    assert_eq!(server.hits("/unavailable-mirror"), 0);
    let sweep = ylmcl_download::gc_download_cache(
        &cache,
        &ylmcl_download::CacheGcPolicy {
            max_idle: Duration::ZERO,
            max_bytes: 0,
        },
        &Default::default(),
        std::time::SystemTime::now(),
    )
    .await;
    assert!(sweep.is_err() && path.exists());
}

#[tokio::test]
#[ignore = "controlled release comparison of two-pass and single-pass warm independent copies"]
async fn compare_warm_sha1_materialization_passes() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let cache = dir.path().join("cache");
    std::fs::create_dir(&cache).unwrap();
    let payload = (0..64 * 1024 * 1024)
        .scan(0x6080_1234_u32, |x, _| {
            *x ^= *x << 13;
            *x ^= *x >> 17;
            *x ^= *x << 5;
            Some(*x as u8)
        })
        .collect::<Vec<_>>();
    let wanted = spec(&server, &["/always-500"], &payload);
    let digest = sha1(&payload);
    let length = payload.len() as u64;
    std::fs::write(cache.join(format!("{digest}.blob")), payload).unwrap();
    let download = manager();
    let timeout = Duration::from_secs(10);
    let mut old_ms = Vec::new();
    let mut new_ms = Vec::new();
    for n in 0..8 {
        for fast in if n % 2 == 0 {
            [false, true]
        } else {
            [true, false]
        } {
            let out = dir.path().join(format!("out-{n}-{fast}"));
            let start = Instant::now();
            if fast {
                download
                    .copy_cached(&cache, &wanted, &out, Default::default(), timeout, true)
                    .await
                    .unwrap();
                new_ms.push(start.elapsed().as_secs_f64() * 1000.0);
            } else {
                // Reproduce the previous verified checkout followed by a
                // separate verified AtomicFile copy, not a network download.
                let pin = ylmcl_download::hold_cache_use(&cache, &CancelToken::default())
                    .await
                    .unwrap();
                let (artifact, report) = download
                    .cache_artifact(&pin, &wanted, Default::default(), timeout, true)
                    .await
                    .unwrap();
                assert!(report.is_none());
                let mut input = tokio::fs::File::open(artifact.path()).await.unwrap();
                let mut writer = ylmcl_storage::atomic::AtomicFile::create(
                    &out,
                    ylmcl_storage::Integrity::sha1(&digest, Some(length)).unwrap(),
                )
                .await
                .unwrap();
                assert_eq!(writer.copy_from(&mut input).await.unwrap(), length);
                writer.commit().await.unwrap();
                old_ms.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            assert_eq!(ylmcl_storage::sha1_file_blocking(&out).unwrap(), digest);
            std::fs::remove_file(out).unwrap();
        }
    }
    assert_eq!(server.hits("/always-500"), 0);
    let median = |times: &mut Vec<f64>| {
        times.sort_by(f64::total_cmp);
        (times[3] + times[4]) / 2.0
    };
    println!(
        "{}",
        serde_json::json!({
            "payload_bytes":length,"logical_payload_reads_old":2*length,"logical_payload_reads_new":length,
            "payload_written_both":length,
            "old_median_ms":median(&mut old_ms),"new_median_ms":median(&mut new_ms),
            "old_sorted_ms":old_ms,"new_sorted_ms":new_ms,"public_network_bytes":0
        })
    );
}

#[tokio::test]
async fn external_cache_requires_the_canonical_sha1_even_when_the_external_hash_matches() {
    use ylmcl_storage::{hash_bytes, FileHash, HashAlgorithm};
    let server = MockServer::start().await;
    let dir = temp_dir();
    let cache = dir.path().join("cache");
    let body = b"hello world";
    let spec = DownloadSpec::with_checksum(
        [server.url("/ok")],
        FileHash::new("sha512", hash_bytes(body, HashAlgorithm::Sha512)).unwrap(),
        Some(body.len() as u64),
    );
    let download = manager();
    let copy = |name| {
        let target = dir.path().join(name);
        let download = &download;
        let cache = &cache;
        let spec = &spec;
        async move {
            download
                .copy_cached(
                    cache,
                    spec,
                    &target,
                    DownloadOptions::default(),
                    Duration::from_secs(3),
                    true,
                )
                .await
                .unwrap();
            assert_eq!(std::fs::read(target).unwrap(), body);
        }
    };
    copy("first").await;
    let mut aliases = std::fs::read_dir(cache.join(".ylmcl/aliases")).unwrap();
    let alias = aliases.next().unwrap().unwrap().path();
    assert!(aliases.next().is_none());
    let wrong_sha = sha1(b"unrelated content");
    let wrong_blob = cache.join(format!("{wrong_sha}.blob"));
    std::fs::write(&wrong_blob, body).unwrap();
    std::fs::write(&alias, serde_json::to_vec(&wrong_sha).unwrap()).unwrap();

    copy("second").await;
    assert_eq!(server.hits("/ok"), 2, "wrong canonical identity is a miss");
    let repaired: String = serde_json::from_slice(&std::fs::read(&alias).unwrap()).unwrap();
    assert_eq!(repaired, sha1(body));
    assert_eq!(std::fs::read(&wrong_blob).unwrap(), body);
    copy("third").await;
    assert_eq!(server.hits("/ok"), 2, "repaired alias is a cache hit");
}

fn spec(server: &MockServer, paths: &[&str], body: &[u8]) -> DownloadSpec {
    DownloadSpec {
        sources: paths.iter().map(|path| server.url(path)).collect(),
        checksum: ylmcl_storage::FileHash::sha1(sha1(body)),
        size: Some(body.len() as u64),
        mirror_allowed: true,
    }
}

#[tokio::test]
async fn metadata_uses_the_same_health_memory_without_counting_a_failure_twice() {
    let server = MockServer::start().await;
    let download = manager();
    let cancel = CancelToken::default();
    let source = server.url("/always-500");
    for _ in 0..3 {
        assert!(download.fetch_bytes(&source, 1024, &cancel).await.is_err());
    }
    assert_eq!(
        download
            .health()
            .rank(std::slice::from_ref(&source), Instant::now())[0]
            .failures,
        3
    );
    download
        .fetch_bytes(&server.url("/ok"), 1024, &cancel)
        .await
        .unwrap();
    assert_eq!(
        download
            .health()
            .rank(std::slice::from_ref(&source), Instant::now())[0]
            .failures,
        0
    );
}

#[tokio::test]
async fn child_preparation_stop_preserves_parent_pause_and_parent_stop_wakes_children() {
    let parent = CancelToken::default();
    let child = parent.child();
    parent.set_paused(true);
    child.cancel();
    assert!(parent.is_paused());
    assert!(!parent.is_cancelled());
    assert!(!child.ready().await);
    let next = parent.child();
    parent.cancel();
    assert!(!next.ready().await);
    tokio::time::timeout(Duration::from_secs(1), next.wait())
        .await
        .unwrap();
}

#[tokio::test]
async fn real_http_pressure_reduces_only_the_affected_origin() {
    let bad = MockServer::start().await;
    let good = MockServer::start().await;
    let dir = temp_dir();
    let config = DownloadConfig {
        concurrency: 8,
        origin_concurrency: 4,
        adaptive: Some(ylmcl_download::AdaptiveConfig {
            initial: 4,
            min: 1,
            max: 4,
            window: Duration::from_millis(200),
        }),
        max_attempts: 3,
        base_backoff: Duration::from_millis(1),
        max_backoff: Duration::from_millis(2),
        ..config()
    };
    let runtime = DownloadRuntime::new(&config).unwrap();
    let download = runtime.manager(config).unwrap();
    download
        .download(
            &spec(&good, &["/ok"], b"hello world"),
            dir.path().join("good"),
            Default::default(),
        )
        .await
        .unwrap();
    assert!(download
        .download(
            &spec(&bad, &["/always-500"], b"hello world"),
            dir.path().join("bad"),
            Default::default()
        )
        .await
        .is_err());
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let origins = runtime.origin_activity();
            if origins
                .iter()
                .any(|origin| origin.origin == bad.url("") && origin.request_limit == 2)
            {
                assert_eq!(
                    origins
                        .iter()
                        .find(|origin| origin.origin == good.url(""))
                        .unwrap()
                        .request_limit,
                    4
                );
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("per-origin sampler did not observe real HTTP pressure");
    assert_eq!(download.available_permits(), 8);
}

#[tokio::test]
async fn an_origin_wait_does_not_reserve_a_global_slot_and_can_be_cancelled() {
    let origin_a = MockServer::start().await;
    let origin_b = MockServer::start().await;
    let dir = temp_dir();
    let config = DownloadConfig {
        concurrency: 2,
        origin_concurrency: 1,
        adaptive: None,
        idle_timeout: Duration::from_secs(10),
        ..config()
    };
    let runtime = DownloadRuntime::new(&config).unwrap();
    let manager = runtime.manager(config.clone()).unwrap();
    let second_task = runtime.manager(config.clone()).unwrap();
    let healthy_task = runtime.manager(config).unwrap();
    let a1 = spec(&origin_a, &["/hold-body"], b"hello world");
    let a2 = spec(&origin_a, &["/ok"], b"hello world");
    let b = spec(&origin_b, &["/ok"], b"hello world");
    let cancel = CancelToken::default();
    let first = manager.download(&a1, dir.path().join("a1"), DownloadOptions::default());
    let other_requests = async {
        origin_a.held_body_started().await;
        let queued = second_task.download(
            &a2,
            dir.path().join("a2"),
            DownloadOptions {
                cancel: Some(cancel.clone()),
                ..Default::default()
            },
        );
        let healthy = async {
            healthy_task
                .download(&b, dir.path().join("b"), DownloadOptions::default())
                .await
                .unwrap();
            assert_eq!(origin_a.hits("/ok"), 0);
            assert_eq!(manager.available_permits(), 1);
            cancel.cancel();
        };
        let (queued, ()) = tokio::join!(biased; queued, healthy);
        assert!(matches!(queued, Err(DownloadError::Cancelled { .. })));
        origin_a.finish_held_body();
    };
    let (first, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(first, other_requests)
    })
    .await
    .expect("the healthy origin must finish while A's body is held");
    first.unwrap();
    assert_eq!(origin_a.hits("/ok"), 0);
    assert_eq!(manager.available_permits(), 2);
}

#[tokio::test]
async fn tripping_one_tasks_circuit_releases_its_slot_without_stopping_others() {
    let origin_a = MockServer::start().await;
    let origin_b = MockServer::start().await;
    let dir = temp_dir();
    let config = DownloadConfig {
        concurrency: 1,
        idle_timeout: Duration::from_secs(10),
        ..config()
    };
    let runtime = DownloadRuntime::new(&config).unwrap();
    let task_a = runtime.manager(config.clone()).unwrap();
    let task_b = runtime.manager(config).unwrap();
    let a = spec(&origin_a, &["/hold-body"], b"hello world");
    let b = spec(&origin_b, &["/ok"], b"hello world");
    let a_transfer = task_a.download(&a, dir.path().join("a"), Default::default());
    let b_transfer = async {
        origin_a.held_body_started().await;
        assert_eq!(task_b.available_permits(), 0);
        task_a.abort_handle().abort();
        task_b
            .download(&b, dir.path().join("b"), Default::default())
            .await
    };
    let (a_result, b_result) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(a_transfer, b_transfer)
    })
    .await
    .expect("a task's circuit must release shared capacity");
    assert!(matches!(a_result, Err(DownloadError::CircuitOpen { .. })));
    assert_eq!(b_result.unwrap().bytes, 11);
    let source = task_b.health().rank(&a.sources, Instant::now());
    assert_eq!(source[0].failures, 0);
    assert!(!source[0].cooling);
    assert_eq!(task_b.available_permits(), 1);
    origin_a.finish_held_body();
}

#[tokio::test]
async fn a_redirect_releases_its_origin_and_waits_for_the_destination() {
    let origin_a = MockServer::start().await;
    let origin_b = MockServer::start().await;
    origin_b.redirect_to(origin_a.url("/ok?signature=test-only"));
    let dir = temp_dir();
    let manager = DownloadManager::new(DownloadConfig {
        concurrency: 2,
        origin_concurrency: 1,
        adaptive: None,
        idle_timeout: Duration::from_secs(10),
        ..config()
    })
    .unwrap();
    let held = spec(&origin_a, &["/hold-body"], b"hello world");
    let redirect = spec(&origin_b, &["/redirect"], b"hello world");
    let healthy = spec(&origin_b, &["/ok"], b"hello world");
    let hold = manager.download(&held, dir.path().join("held"), Default::default());
    let redirects = async {
        origin_a.held_body_started().await;
        let redirected =
            manager.download(&redirect, dir.path().join("redirected"), Default::default());
        let check = async {
            while origin_b.hits("/redirect") == 0 {
                tokio::task::yield_now().await;
            }
            manager
                .download(&healthy, dir.path().join("healthy"), Default::default())
                .await
                .unwrap();
            assert_eq!(origin_a.hits("/ok?signature=test-only"), 0);
            origin_a.finish_held_body();
        };
        let (report, ()) = tokio::join!(redirected, check);
        assert_eq!(report.unwrap().source_url, origin_a.url("/ok"));
    };
    let (held_report, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(hold, redirects)
    })
    .await
    .expect("the redirect must release the first origin while waiting for the second");
    held_report.unwrap();
    assert_eq!(origin_a.hits("/ok?signature=test-only"), 1);
}

#[tokio::test]
async fn retry_after_blocks_only_its_origin_and_cancel_stops_the_retry() {
    let origin_a = MockServer::start().await;
    let origin_b = MockServer::start().await;
    let origin_c = MockServer::start().await;
    let dir = temp_dir();
    let manager = DownloadManager::new(DownloadConfig {
        concurrency: 1,
        ..config()
    })
    .unwrap();
    let a = spec(&origin_a, &["/rate-long"], b"hello world");
    let b = spec(&origin_b, &["/ok"], b"hello world");
    let c = spec(&origin_c, &["/ok"], b"hello world");
    let url_a = reqwest::Url::parse(&a.sources[0]).unwrap();
    let url_b = reqwest::Url::parse(&b.sources[0]).unwrap();
    let url_c = reqwest::Url::parse(&c.sources[0]).unwrap();
    let cancel = CancelToken::default();
    let waiting = manager.download(
        &a,
        dir.path().join("a"),
        DownloadOptions {
            cancel: Some(cancel.clone()),
            ..Default::default()
        },
    );
    let healthy = async {
        while manager.health().remaining(&url_a, Instant::now()).is_none() {
            tokio::task::yield_now().await;
        }
        assert!(manager.health().remaining(&url_b, Instant::now()).is_none());
        assert!(manager.health().remaining(&url_c, Instant::now()).is_none());
        let start = Instant::now();
        let (b, c) = tokio::join!(
            manager.download(&b, dir.path().join("b"), DownloadOptions::default()),
            manager.download(&c, dir.path().join("c"), DownloadOptions::default()),
        );
        b.unwrap();
        c.unwrap();
        eprintln!("both healthy origins published in {:?}", start.elapsed());
        assert_eq!(origin_b.hits("/ok"), 1);
        assert_eq!(origin_c.hits("/ok"), 1);
        assert_eq!(origin_a.hits("/rate-long"), 1);
        cancel.cancel();
    };
    let (waiting, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(waiting, healthy)
    })
    .await
    .expect("both healthy origins must finish during the other origin's deadline");
    assert!(matches!(waiting, Err(DownloadError::Cancelled { .. })));
    assert_eq!(origin_a.hits("/rate-long"), 1);
    assert_eq!(manager.available_permits(), 1);
}

#[tokio::test]
async fn source_declared_hashes_share_fallback_and_atomic_publication() {
    use ylmcl_storage::{hash_bytes, FileHash, HashAlgorithm};
    for algorithm in [
        HashAlgorithm::Sha1,
        HashAlgorithm::Sha256,
        HashAlgorithm::Sha512,
        HashAlgorithm::Md5,
        HashAlgorithm::Murmur2,
    ] {
        let server = MockServer::start().await;
        let dir = temp_dir();
        let destination = dir.path().join("artifact");
        tokio::fs::write(&destination, b"previous good file")
            .await
            .unwrap();
        let checksum =
            FileHash::new(algorithm.name(), hash_bytes(b"hello world", algorithm)).unwrap();
        let report = manager()
            .download(
                &DownloadSpec::with_checksum(
                    [server.url("/bad-sha"), server.url("/ok")],
                    checksum,
                    Some(11),
                ),
                &destination,
                DownloadOptions::default(),
            )
            .await
            .unwrap();
        assert_eq!(report.source_index, 1);
        assert_eq!(report.sha1, sha1(b"hello world"));
        assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"hello world");
        assert!(!part_of(&destination).exists());
        assert!(!meta_of(&destination).exists());
    }
}

#[tokio::test]
async fn sha256_parts_resume_and_verify_before_replacing_the_target() {
    use ylmcl_storage::{hash_bytes, FileHash, HashAlgorithm};
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("resume");
    let body = range_body();
    tokio::fs::write(part_of(&destination), &body[..1000])
        .await
        .unwrap();
    let checksum = FileHash::new("sha256", hash_bytes(&body, HashAlgorithm::Sha256)).unwrap();
    let report = manager()
        .download(
            &DownloadSpec::with_checksum([server.url("/range")], checksum, Some(body.len() as u64)),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(server.last_range().as_deref(), Some("bytes=1000-"));
    assert_eq!(report.resumed_from, 1000);
    assert_eq!(tokio::fs::read(destination).await.unwrap(), body);
}

#[tokio::test]
async fn replaces_existing_file_only_after_verification() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("artifact.bin");
    tokio::fs::write(&destination, b"old bytes").await.unwrap();

    let report = manager()
        .download(
            &spec(&server, &["/ok"], b"hello world"),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"hello world");
    assert_eq!(report.sha1, sha1(b"hello world"));
    assert!(!part_of(&destination).exists());
    assert!(!meta_of(&destination).exists());
}

#[tokio::test]
async fn requests_identity_encoding_so_hashes_match_the_wire_bytes() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("artifact.bin");

    let report = manager()
        .download(
            &spec(&server, &["/identity"], b"hello world"),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(report.sha1, sha1(b"hello world"));
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"hello world");
}

#[tokio::test]
async fn published_file_stays_successful_when_partial_cleanup_fails() {
    let server = MockServer::start().await;
    for known_size in [true, false] {
        let dir = temp_dir();
        let target = dir.path().join("download");
        // An inaccessible sidecar must not undo the publication fact.
        tokio::fs::create_dir(meta_of(&target)).await.unwrap();
        let mut request = spec(&server, &["/ok"], b"hello world");
        if !known_size {
            request.size = None;
        }
        let report = manager()
            .download(&request, &target, DownloadOptions::default())
            .await
            .unwrap();
        assert_eq!(tokio::fs::read(&target).await.unwrap(), b"hello world");
        assert_eq!(report.sha1, sha1(b"hello world"));
        assert!(meta_of(&target).is_dir());
    }
}

#[tokio::test]
async fn does_not_retry_404() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("missing.bin");

    let error = manager()
        .download(
            &spec(&server, &["/missing"], b"hello world"),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap_err();

    assert!(matches!(error, DownloadError::Status { status: 404, .. }));
    assert_eq!(server.hits("/missing"), 1);
    assert!(!destination.exists());
}

#[tokio::test]
async fn falls_back_to_mirror_after_404() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("mirror.bin");

    let report = manager()
        .download(
            &spec(
                &server,
                &["/mirror-primary", "/mirror-secondary"],
                b"hello world",
            ),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(server.hits("/mirror-primary"), 1);
    assert_eq!(server.hits("/mirror-secondary"), 1);
    assert_eq!(report.source_index, 1);
    assert_eq!(report.attempts, 2);
    assert_eq!(report.network_bytes, 11);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"hello world");
}

#[tokio::test]
async fn falls_back_to_a_mirror_when_the_primary_is_corrupt() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("mirror.bin");

    let report = manager()
        .download(
            &spec(&server, &["/bad-sha", "/ok"], b"hello world"),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(report.source_index, 1);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"hello world");
    // The corrupt source gets one same-source retry before the mirror is used.
    assert_eq!(server.hits("/bad-sha"), 2);
}

#[tokio::test]
async fn retries_a_checksum_mismatch_once_on_the_same_source_before_moving_on() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("retry.bin");
    let mut config = config();
    config.max_attempts = 2;
    let manager = DownloadManager::new(config).unwrap();

    let report = manager
        .download(
            &spec(&server, &["/bad-then-good"], b"hello world"),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(server.hits("/bad-then-good"), 2);
    assert_eq!(report.source_index, 0);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"hello world");
}

#[tokio::test]
async fn a_cooling_primary_is_skipped_before_any_request_is_sent() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("fallback.bin");
    let mut config = config();
    config.max_attempts = 1;
    let manager = DownloadManager::with_health(
        config,
        SourceHealthConfig {
            failure_threshold: 4,
            cooldown_base: Duration::from_secs(60),
            ..SourceHealthConfig::default()
        },
    )
    .unwrap();
    let primary = server.url("/fail");
    let fallback = server.url("/ok").replace("127.0.0.1", "localhost");
    for _ in 0..4 {
        manager.health().record_failure(&primary, Instant::now());
    }

    let report = manager
        .download(
            &DownloadSpec {
                sources: vec![primary, fallback],
                checksum: ylmcl_storage::FileHash::sha1(sha1(b"hello world")),
                size: Some(11),
                mirror_allowed: true,
            },
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(server.hits("/fail"), 0, "a cooling host must not be asked");
    assert_eq!(server.hits("/ok"), 1);
    assert_eq!(report.source_index, 1);
}

#[tokio::test]
async fn waits_for_a_cooldown_that_returns_inside_the_limit() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("waited.bin");
    let mut config = config();
    config.cooldown_wait_limit = Duration::from_secs(5);
    let manager = DownloadManager::with_health(
        config,
        SourceHealthConfig {
            failure_threshold: 4,
            cooldown_base: Duration::from_secs(1),
            cooldown_spread: Duration::ZERO,
            ..SourceHealthConfig::default()
        },
    )
    .unwrap();
    let source = server.url("/ok");
    for _ in 0..4 {
        manager.health().record_failure(&source, Instant::now());
    }

    let started = Instant::now();
    let report = manager
        .download(
            &DownloadSpec {
                sources: vec![source],
                checksum: ylmcl_storage::FileHash::sha1(sha1(b"hello world")),
                size: Some(11),
                mirror_allowed: true,
            },
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert!(
        started.elapsed() >= Duration::from_millis(900),
        "the downloader waited for the cooldown, not failed instantly"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(server.hits("/ok"), 1);
    assert_eq!(report.source_index, 0);
}

#[tokio::test]
async fn a_cooldown_wait_does_not_hold_a_concurrency_permit() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let mut config = config();
    config.concurrency = 1;
    config.cooldown_wait_limit = Duration::from_secs(5);
    let manager = DownloadManager::with_health(
        config,
        SourceHealthConfig {
            failure_threshold: 4,
            cooldown_base: Duration::from_secs(1),
            cooldown_spread: Duration::ZERO,
            ..SourceHealthConfig::default()
        },
    )
    .unwrap();
    let cooling = server.url("/ok");
    for _ in 0..4 {
        manager.health().record_failure(&cooling, Instant::now());
    }

    let waiting = tokio::spawn({
        let manager = manager.clone();
        let destination = dir.path().join("one.bin");
        let spec = DownloadSpec {
            sources: vec![cooling],
            checksum: ylmcl_storage::FileHash::sha1(sha1(b"hello world")),
            size: Some(11),
            mirror_allowed: true,
        };
        async move {
            manager
                .download(&spec, &destination, DownloadOptions::default())
                .await
        }
    });

    // Give the waiting task time to enter the cooldown loop. If it held the
    // only permit while sleeping, the permit count would be zero here.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(
        manager.available_permits(),
        1,
        "a sleeping cooldown must not hold the only download permit"
    );

    // A different host name means a different health entry, so this file sees
    // a healthy source even though 127.0.0.1 is cooling.
    let healthy = server.url("/ok").replace("127.0.0.1", "localhost");
    let started = Instant::now();
    manager
        .download(
            &DownloadSpec {
                sources: vec![healthy],
                checksum: ylmcl_storage::FileHash::sha1(sha1(b"hello world")),
                size: Some(11),
                mirror_allowed: true,
            },
            &dir.path().join("two.bin"),
            DownloadOptions::default(),
        )
        .await
        .unwrap();
    assert!(
        started.elapsed() < Duration::from_millis(700),
        "a healthy file must not queue behind a sleeping cooldown"
    );

    waiting.await.unwrap().unwrap();
    assert_eq!(
        server.hits("/ok"),
        2,
        "the waiting file and the healthy file"
    );
}

#[tokio::test]
async fn every_source_cooling_is_a_distinct_error_without_a_request() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("cooling.bin");
    let manager = DownloadManager::with_health(
        config(),
        SourceHealthConfig {
            failure_threshold: 4,
            cooldown_base: Duration::from_secs(60),
            ..SourceHealthConfig::default()
        },
    )
    .unwrap();
    let primary = server.url("/fail");
    for _ in 0..4 {
        manager.health().record_failure(&primary, Instant::now());
    }

    let error = manager
        .download(
            &DownloadSpec {
                sources: vec![primary],
                checksum: ylmcl_storage::FileHash::sha1(sha1(b"hello world")),
                size: Some(11),
                mirror_allowed: true,
            },
            &destination,
            // This checks the no-wait branch, not whether a host comes back
            // before the default wait budget (which depends on its spread).
            DownloadOptions {
                cooldown_wait_limit: Some(Duration::ZERO),
                ..DownloadOptions::default()
            },
        )
        .await
        .unwrap_err();

    assert!(matches!(error, DownloadError::AllSourcesCooling { .. }));
    assert_eq!(server.hits("/fail"), 0);
}

#[tokio::test]
async fn retries_500_with_backoff() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("flaky.bin");

    let report = manager()
        .download(
            &spec(&server, &["/flaky"], b"hello world"),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(server.hits("/flaky"), 3);
    assert_eq!(report.attempts, 3);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"hello world");
}

#[tokio::test]
async fn retries_429_and_honors_retry_after_zero() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("rate.bin");

    let report = manager()
        .download(
            &spec(&server, &["/rate"], b"hello world"),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(server.hits("/rate"), 2);
    assert_eq!(report.attempts, 2);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"hello world");
}

#[tokio::test]
async fn a_retry_after_outside_the_wait_budget_falls_back_or_reports_cooling() {
    let origin = MockServer::start().await;
    let fallback = MockServer::start().await;
    let dir = temp_dir();
    let manager = manager();
    let mut request = spec(&origin, &["/rate-wait"], b"hello world");
    let limited = DownloadOptions {
        cooldown_wait_limit: Some(Duration::from_millis(30)),
        ..Default::default()
    };
    let outcome = manager
        .download(&request, dir.path().join("blocked"), limited.clone())
        .await;
    assert!(
        matches!(outcome, Err(DownloadError::AllSourcesCooling {retry_after: Some(wait), ..}) if wait > Duration::from_millis(30))
    );
    assert!(!dir.path().join("blocked").exists());
    assert_eq!(origin.hits("/rate-wait"), 1);
    request.sources.push(fallback.url("/ok"));
    let report = manager
        .download(&request, dir.path().join("fallback"), limited.clone())
        .await
        .unwrap();
    assert_eq!(report.source_index, 1);
    assert_eq!(
        origin.hits("/rate-wait"),
        1,
        "no early retry on this origin"
    );
    assert_eq!(fallback.hits("/ok"), 1);

    // Also exercise an alternate route after the first request (rather than
    // only the case where the primary is already known to be cooling).
    let second_primary = MockServer::start().await;
    request.sources[0] = second_primary.url("/rate-wait");
    let report = DownloadManager::new(config())
        .unwrap()
        .download(&request, dir.path().join("fallback-later"), limited)
        .await
        .unwrap();
    assert_eq!(report.source_index, 1);
    assert_eq!(second_primary.hits("/rate-wait"), 1);
    assert_eq!(fallback.hits("/ok"), 2);
}

#[tokio::test]
async fn initial_source_wait_and_retry_after_spend_the_same_cooldown_budget() {
    let server = MockServer::start().await;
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
    let request = spec(&server, &["/rate-wait"], b"hello world");
    manager
        .health()
        .record_failure(&request.sources[0], Instant::now());
    let outcome = manager
        .download(
            &request,
            dir.path().join("combined"),
            DownloadOptions {
                cooldown_wait_limit: Some(Duration::from_millis(1300)),
                ..Default::default()
            },
        )
        .await;
    assert!(
        matches!(outcome, Err(DownloadError::AllSourcesCooling {retry_after: Some(wait), ..}) if wait > Duration::from_millis(300))
    );
    assert_eq!(
        server.hits("/rate-wait"),
        1,
        "preexisting cooldown spent the retry budget"
    );
}

#[tokio::test]
async fn server_retry_after_is_not_shortened_by_local_backoff_cap() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("rate-wait.bin");
    let started = Instant::now();
    let report = manager()
        .download(
            &spec(&server, &["/rate-wait"], b"hello world"),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();
    assert!(started.elapsed() >= Duration::from_secs(1));
    assert_eq!(server.hits("/rate-wait"), 2);
    assert_eq!(report.attempts, 2);
    assert_eq!(tokio::fs::read(destination).await.unwrap(), b"hello world");
}

#[tokio::test]
async fn a_complete_part_is_published_only_if_its_checksum_matches() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let body = b"hello world";
    let download = manager();
    let spec = spec(&server, &["/ok"], body);

    for (name, seeded, expected_hits) in [("good", body, 0), ("bad", b"wrong bytes", 1)] {
        let destination = dir.path().join(name);
        let part = part_of(&destination);
        std::fs::write(&destination, b"previous contents").unwrap();
        std::fs::write(&part, seeded).unwrap();
        let report = download
            .download(&spec, &destination, DownloadOptions::default())
            .await
            .unwrap();
        assert_eq!(server.hits("/ok"), expected_hits);
        assert_eq!(
            report.network_bytes,
            expected_hits as u64 * body.len() as u64
        );
        assert_eq!(std::fs::read(destination).unwrap(), body);
        assert!(!part.exists());
    }
}

#[tokio::test]
async fn resumes_partial_download_from_an_existing_part_file() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("resume.bin");
    let body = range_body();
    tokio::fs::write(part_of(&destination), &body[..1000])
        .await
        .unwrap();

    let report = manager()
        .download(
            &spec(&server, &["/range"], &body),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(report.resumed_from, 1000);
    assert_eq!(report.network_bytes, (body.len() - 1000) as u64);
    assert_eq!(server.last_range().as_deref(), Some("bytes=1000-"));
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), body);
}

#[tokio::test]
async fn restarts_when_server_ignores_range() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("no-range.bin");
    let body = range_body();
    tokio::fs::write(part_of(&destination), &body[..1000])
        .await
        .unwrap();

    let report = manager()
        .download(
            &spec(&server, &["/no-range"], &body),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(report.resumed_from, 0);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), body);
}

#[tokio::test]
async fn timeout_keeps_part_then_mirror_resumes_it() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("timeout.bin");
    let body = range_body();
    let mut manager_config = config();
    manager_config.max_attempts = 1;
    manager_config.idle_timeout = Duration::from_millis(40);
    manager_config.base_backoff = Duration::from_millis(1);
    let manager = DownloadManager::new(manager_config).unwrap();

    let report = manager
        .download(
            &spec(&server, &["/slow", "/range"], &body),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(report.source_index, 1);
    assert!(report.resumed_from > 0);
    assert!(server.last_range().is_some());
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), body);
}

#[tokio::test]
async fn stalled_response_headers_time_out() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("stalled.bin");
    let mut manager_config = config();
    manager_config.max_attempts = 1;
    manager_config.first_byte_timeout = Duration::from_millis(40);
    let manager = DownloadManager::new(manager_config).unwrap();

    let error = manager
        .download(
            &spec(&server, &["/stall-headers"], b"hello world"),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap_err();

    assert!(
        matches!(error, DownloadError::NetworkTimeout { .. }),
        "unexpected error: {error:?}"
    );
    assert!(!destination.exists());
}

#[tokio::test]
async fn a_stalled_source_is_replaced_by_the_next_mirror() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("mirror.bin");
    let mut manager_config = config();
    manager_config.max_attempts = 1;
    manager_config.first_byte_timeout = Duration::from_millis(40);
    let manager = DownloadManager::new(manager_config).unwrap();

    let report = manager
        .download(
            &spec(&server, &["/stall-headers", "/ok"], b"hello world"),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(report.attempts, 2);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"hello world");
}

#[tokio::test]
async fn a_slow_but_healthy_body_is_not_mistaken_for_a_stalled_request() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("slow-body.bin");
    let body = range_body();
    let mut manager_config = config();
    // Headers arrive immediately, then the body trickles in for almost half a
    // second. A first-byte budget of 100 ms must not kill this transfer.
    manager_config.first_byte_timeout = Duration::from_millis(100);
    manager_config.idle_timeout = Duration::from_millis(200);
    let manager = DownloadManager::new(manager_config).unwrap();

    let report = manager
        .download(
            &spec(&server, &["/slow-body"], &body),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(report.attempts, 1);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), body);
}

#[tokio::test]
async fn checksum_mismatch_discards_part_and_preserves_old_target() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("checksum.bin");
    tokio::fs::write(&destination, b"old bytes").await.unwrap();

    let (observer, mut progress) = ylmcl_download::download_progress_channel();
    let error = manager()
        .download(
            &spec(&server, &["/bad-sha"], b"hello world"),
            &destination,
            DownloadOptions {
                progress_observer: Some(observer),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        DownloadError::Storage(ylmcl_storage::StorageError::ChecksumMismatch { .. })
    ));
    let observed = progress.recv().await.unwrap();
    assert_eq!(observed.downloaded, 11);
    assert_eq!(observed.total, Some(11));
    assert_eq!(progress.recv().await, None);
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"old bytes");
    assert!(!part_of(&destination).exists());
    assert!(!meta_of(&destination).exists());
}

#[tokio::test]
async fn cancellation_keeps_part_for_resume() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let destination = dir.path().join("cancel.bin");
    tokio::fs::write(part_of(&destination), b"partial")
        .await
        .unwrap();
    let token = CancelToken::default();
    token.cancel();

    let error = manager()
        .download(
            &spec(&server, &["/ok"], b"hello world"),
            &destination,
            DownloadOptions {
                cancel: Some(token),
                ..DownloadOptions::default()
            },
        )
        .await
        .unwrap_err();

    assert!(matches!(error, DownloadError::Cancelled { .. }));
    assert_eq!(
        tokio::fs::read(part_of(&destination)).await.unwrap(),
        b"partial"
    );
}

#[tokio::test]
async fn a_task_limit_slows_the_whole_download() {
    let body = range_body();
    let server = MockServer::start().await;
    let manager = DownloadManager::new(DownloadConfig {
        speed_limit: Some(200_000),
        ..config()
    })
    .unwrap();
    let dir = temp_dir();
    let destination = dir.path().join("rate-limited.bin");

    let started = Instant::now();
    manager
        .download(
            &spec(&server, &["/no-range"], &body),
            &destination,
            DownloadOptions::default(),
        )
        .await
        .unwrap();
    let elapsed = started.elapsed();

    assert_eq!(tokio::fs::read(&destination).await.unwrap(), body);
    assert!(
        elapsed >= Duration::from_millis(250),
        "64 KiB at 200 KB/s must take about 0.32s, took {elapsed:?}"
    );
}

#[tokio::test]
async fn enforces_concurrency_limit() {
    let server = MockServer::start().await;
    let manager = DownloadManager::new(DownloadConfig {
        concurrency: 2,
        ..config()
    })
    .unwrap();
    let spec = spec(&server, &["/concurrency"], b"hello world");
    let dir = temp_dir();

    let mut tasks = Vec::new();
    for index in 0..6 {
        let manager = manager.clone();
        let spec = spec.clone();
        let destination = dir.path().join(format!("concurrency-{index}.bin"));
        tasks.push(tokio::spawn(async move {
            manager
                .download(&spec, &destination, DownloadOptions::default())
                .await
        }));
    }
    for task in tasks {
        task.await.unwrap().unwrap();
    }

    assert!(server.max_active() >= 1);
    assert!(
        server.max_active() <= 2,
        "max active {}",
        server.max_active()
    );
}

#[tokio::test]
async fn rejects_an_empty_source_list_without_touching_disk() {
    let dir = temp_dir();
    let destination = dir.path().join("empty.bin");
    let spec = DownloadSpec {
        sources: Vec::new(),
        checksum: ylmcl_storage::FileHash::sha1(sha1(b"hello world")),
        size: Some(11),
        mirror_allowed: true,
    };

    let error = manager()
        .download(&spec, &destination, DownloadOptions::default())
        .await
        .unwrap_err();

    assert!(matches!(error, DownloadError::NoSources { .. }));
    assert!(!destination.exists());
}

#[tokio::test]
async fn bounded_unknown_size_rejects_overflow_without_replacing_a_good_file() {
    let server = MockServer::start().await;
    let dir = temp_dir();
    let target = dir.path().join("bounded.jar");
    tokio::fs::write(&target, b"previous good file")
        .await
        .unwrap();
    let mut artifact = spec(&server, &["/ok"], b"hello world");
    artifact.size = None;
    let error = manager()
        .download_bounded(&artifact, &target, Default::default(), 5)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        DownloadError::Storage(ylmcl_storage::StorageError::SizeMismatch { .. })
    ));
    assert_eq!(
        tokio::fs::read(&target).await.unwrap(),
        b"previous good file"
    );
    assert!(!part_of(&target).exists());
}

#[tokio::test]
async fn file_and_metadata_tasks_share_one_bucket_and_keep_separate_byte_counters() {
    let body = range_body();
    let server = MockServer::start().await;
    let config = DownloadConfig {
        speed_limit: Some(128 * 1024),
        ..config()
    };
    let runtime = DownloadRuntime::new(&config).unwrap();
    let download_one = runtime.manager(config.clone()).unwrap();
    let download_two = runtime.manager(config).unwrap();
    let dir = temp_dir();
    let artifact = spec(&server, &["/no-range"], &body);
    let url = server.url("/no-range");
    let cancel = CancelToken::default();
    let started = Instant::now();
    let (first, second) = tokio::join!(
        download_one.download(&artifact, dir.path().join("one"), Default::default()),
        download_two.fetch_bytes(&url, body.len(), &cancel),
    );
    first.unwrap();
    assert_eq!(second.unwrap(), body);
    for download in [&download_one, &download_two] {
        assert_eq!(
            download
                .network_counter()
                .load(std::sync::atomic::Ordering::Relaxed),
            body.len() as u64
        );
    }
    assert!(
        started.elapsed() >= Duration::from_millis(900),
        "two 64 KiB files at 128 KiB/s: {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn low_rate_wait_holds_a_bounded_slot_and_both_waits_cancel_promptly() {
    let body = range_body();
    let server = MockServer::start().await;
    let download = DownloadManager::new(DownloadConfig {
        concurrency: 1,
        speed_limit: Some(1),
        ..config()
    })
    .unwrap();
    let dir = temp_dir();
    let artifact = spec(&server, &["/no-range"], &body);
    let cancel = CancelToken::default();
    let mut tasks = Vec::new();
    for index in 0..4 {
        let download = download.clone();
        let cancel = cancel.clone();
        let artifact = artifact.clone();
        let target = dir.path().join(format!("slow-{index}"));
        tasks.push(tokio::spawn(async move {
            download
                .download(
                    &artifact,
                    &target,
                    DownloadOptions {
                        cancel: Some(cancel),
                        ..Default::default()
                    },
                )
                .await
        }));
    }
    tokio::time::timeout(Duration::from_secs(2), async {
        while server.hits("/no-range") == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        server.hits("/no-range"),
        1,
        "queued downloads must not open more connections while the byte bucket waits"
    );
    assert_eq!(download.available_permits(), 0);
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(1), async {
        for task in tasks {
            assert!(matches!(
                task.await.unwrap(),
                Err(DownloadError::Cancelled { .. })
            ));
        }
    })
    .await
    .expect("rate wait and permit queue must both interrupt cancellation");
    assert_eq!(download.available_permits(), 1);
    for index in 0..4 {
        assert!(!dir.path().join(format!("slow-{index}")).exists());
    }
}

/// An optional console observer may disappear while a GUI-owned install is
/// running. A cooldown announcement must not replace the transfer result.
#[tokio::test]
async fn closed_diagnostic_pipe_preserves_verified_transfer() {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    const CHILD: &str = "YLMCL_TEST_CLOSED_DIAGNOSTIC_PIPE";
    if std::env::var_os(CHILD).is_none() {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "closed_diagnostic_pipe_preserves_verified_transfer",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stderr.take().unwrap());
        child.stdin.take().unwrap().write_all(b"!").unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "child {:?}: {}",
            output.status,
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    }
    let mut ready = [0];
    std::io::stdin().read_exact(&mut ready).unwrap();
    assert_eq!(ready, *b"!");
    let server = MockServer::start().await;
    let dir = temp_dir();
    let manager = DownloadManager::with_health(
        config(),
        SourceHealthConfig {
            failure_threshold: 1,
            cooldown_base: Duration::from_secs(120),
            ..Default::default()
        },
    )
    .unwrap();
    let primary = server.url("/fail");
    assert!(manager
        .health()
        .record_failure(&primary, Instant::now())
        .is_some());
    let mut request = spec(&server, &["/ok"], b"hello world");
    request.sources = vec![
        primary.clone(),
        server.url("/ok").replace("127.0.0.1", "localhost"),
    ];
    let dest = dir.path().join("verified.bin");
    manager
        .download(&request, &dest, DownloadOptions::default())
        .await
        .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"hello world");
    assert_eq!(server.hits("/fail"), 0);
    // A disconnected diagnostic observer must not suppress a real failure.
    request.sources = vec![primary];
    assert!(matches!(
        manager
            .download(
                &request,
                &dir.path().join("blocked.bin"),
                DownloadOptions::default()
            )
            .await,
        Err(DownloadError::AllSourcesCooling { .. })
    ));
    assert!(!dir.path().join("blocked.bin").exists());
}

#[tokio::test]
async fn cache_collection_waits_for_the_handed_off_reader_not_the_producer() {
    use std::{collections::HashSet, time::SystemTime};
    use tokio::sync::oneshot;
    use ylmcl_download::{gc_download_cache, hold_cache_use, CacheGcPolicy, CancelToken};

    let cache = tempfile::tempdir().unwrap();
    let payload = b"verified artifact";
    let sha = ylmcl_storage::sha1_hex(payload);
    let path = cache.path().join(format!("{sha}.blob"));
    tokio::fs::write(&path, payload).await.unwrap();
    let cancel = CancelToken::default();
    let batch = hold_cache_use(cache.path(), &cancel).await.unwrap();
    let spec = DownloadSpec::new(std::iter::empty::<&str>(), sha, Some(payload.len() as u64));
    let (artifact, report) = manager()
        .cache_artifact(
            &batch,
            &spec,
            Default::default(),
            Duration::from_secs(1),
            true,
        )
        .await
        .unwrap();
    assert!(report.is_none());
    let (entered, reading) = oneshot::channel();
    let (release, finish) = oneshot::channel();
    let consumer = tokio::spawn(async move {
        entered.send(()).unwrap();
        finish.await.unwrap();
        tokio::fs::read(artifact.path()).await.unwrap()
    });
    reading.await.unwrap();
    drop(batch);
    cancel.cancel();
    let policy = CacheGcPolicy {
        max_idle: Duration::ZERO,
        max_bytes: 0,
    };
    // Use the real collector, not only an exclusive lock probe.
    let keep = HashSet::new();
    let sweep = || gc_download_cache(cache.path(), &policy, &keep, SystemTime::now());
    assert!(sweep().await.unwrap().skipped_in_use);
    release.send(()).unwrap();
    assert_eq!(consumer.await.unwrap(), payload);
    assert_eq!(sweep().await.unwrap().deleted, [path]);
}

#[test]
fn a_dropped_waiter_cannot_unpin_a_queued_cache_copy() {
    use std::{
        future::{poll_fn, Future},
        task::Poll,
    };
    use tokio::sync::oneshot;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let fixture = tempfile::tempdir().unwrap();
        let cache = fixture.path().join("cache");
        let output = fixture.path().join("copy");
        let sha = ylmcl_storage::sha1_hex(b"verified");
        let batch = ylmcl_download::hold_cache_use(&cache, &Default::default())
            .await
            .unwrap();
        std::fs::write(cache.join(format!("{sha}.blob")), b"verified").unwrap();
        let spec = DownloadSpec::new(std::iter::empty::<&str>(), sha, Some(8));
        let (artifact, _) = manager()
            .cache_artifact(
                &batch,
                &spec,
                Default::default(),
                Duration::from_secs(1),
                true,
            )
            .await
            .unwrap();
        let (ready, running) = oneshot::channel();
        let (release, wait) = oneshot::channel();
        let blocker = tokio::task::spawn_blocking(move || {
            ready.send(()).unwrap();
            wait.blocking_recv().unwrap()
        });
        running.await.unwrap();
        let mut copy = Box::pin(artifact.copy_to(&output));
        assert!(poll_fn(|cx| Poll::Ready(copy.as_mut().poll(cx)))
            .await
            .is_pending());
        drop(copy);
        drop((artifact, batch));
        let lease = cache.join(".ylmcl/use.lease");
        assert!(ylmcl_storage::FileLease::try_acquire(&lease, false)
            .unwrap()
            .is_none());
        release.send(()).unwrap();
        blocker.await.unwrap();
        tokio::task::spawn_blocking(|| ()).await.unwrap();
        assert_eq!(std::fs::read(output).unwrap(), b"verified");
        assert!(ylmcl_storage::FileLease::try_acquire(&lease, false)
            .unwrap()
            .is_some());
    });
}

#[tokio::test]
async fn a_local_fingerprint_is_published_once_and_cannot_alias_different_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("artifact");
    let cache = dir.path().join("cache");
    let data = b"synthetic official archive";
    tokio::fs::write(&source, data).await.unwrap();
    let digest = ylmcl_storage::sha1_hex(data);
    let manager = manager();
    let cancel = ylmcl_download::CancelToken::default();
    let lease = std::time::Duration::from_secs(1);
    manager
        .admit_local_fingerprint(&cache, &source, &digest, data.len() as u64, &cancel, lease)
        .await
        .unwrap();
    let path = cache.join(format!("{digest}.blob"));
    assert_eq!(tokio::fs::read(&path).await.unwrap(), data);
    manager
        .admit_local_fingerprint(&cache, &source, &digest, data.len() as u64, &cancel, lease)
        .await
        .unwrap();
    let wrong = ylmcl_storage::sha1_hex(b"a different object");
    assert!(manager
        .admit_local_fingerprint(&cache, &source, &wrong, data.len() as u64, &cancel, lease)
        .await
        .is_err());
    assert!(!cache.join(format!("{wrong}.blob")).exists());
}

#[path = "support/source_reselection.rs"]
mod source_reselection;

#[tokio::test]
async fn cancel_only_purges_exclusive_new_cas_files() {
    for variant in [
        "private", "borrowed", "held", "shutdown", "changed", "linked",
    ] {
        let dir = temp_dir();
        let server = MockServer::start().await;
        let download = manager();
        let cache = dir.path().join("cache");
        let bytes = b"hello world";
        let spec = spec(&server, &["/ok"], bytes);
        let token = CancelToken::for_task();
        let blob = cache.join(format!("{}.blob", sha1(bytes)));
        let out = dir.path().join("copy");
        download
            .copy_cached(
                &cache,
                &spec,
                &out,
                DownloadOptions {
                    cancel: Some(token.child()),
                    ..Default::default()
                },
                Duration::from_secs(3),
                true,
            )
            .await
            .unwrap();
        assert!(blob.exists());
        let mut held = None;
        match variant {
            "held" => {
                held = Some(
                    ylmcl_download::hold_cache_use(&cache, &token)
                        .await
                        .unwrap(),
                )
            }
            "borrowed" => {
                let reader = CancelToken::for_task();
                download
                    .copy_cached(
                        &cache,
                        &spec,
                        &dir.path().join("other"),
                        DownloadOptions {
                            cancel: Some(reader.clone()),
                            ..Default::default()
                        },
                        Duration::from_secs(3),
                        true,
                    )
                    .await
                    .unwrap();
                reader.settle_cache(false).unwrap();
            }
            "changed" => std::fs::write(&blob, b"edited file").unwrap(),
            "linked" => std::fs::hard_link(&blob, dir.path().join("other")).unwrap(),
            _ => {}
        }
        if variant == "shutdown" {
            token.cancel()
        } else {
            token.cancel_by_user()
        }
        token.settle_cache(true).unwrap();
        assert_eq!(blob.exists(), variant != "private", "{variant}");
        assert_eq!(std::fs::read(out).unwrap(), bytes);
        drop(held);
    }
}

#[tokio::test]
async fn partial_cache_payload_follows_explicit_discard_but_survives_interrupt() {
    for manual in [false, true] {
        let server = MockServer::start().await;
        let dir = temp_dir();
        let cache = dir.path().join("cache");
        let token = CancelToken::for_task();
        let download = DownloadManager::new(DownloadConfig {
            speed_limit: Some(1024),
            ..config()
        })
        .unwrap();
        let body = range_body();
        let partial = cache.join(format!("{}.blob.part", sha1(&body)));
        let target = dir.path().join("out");
        let mut s = spec(&server, &["/no-range"], &body);
        s.size = None;
        let job = download.copy_cached(
            &cache,
            &s,
            &target,
            DownloadOptions {
                cancel: Some(token.child()),
                ..Default::default()
            },
            Duration::from_secs(3),
            true,
        );
        let signal = async {
            while !partial.exists() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            if manual {
                token.cancel_by_user()
            } else {
                token.cancel()
            }
        };
        let (result, ()) =
            tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(job, signal) })
                .await
                .unwrap();
        assert!(matches!(result, Err(DownloadError::Cancelled { .. })));
        token.settle_cache(manual).unwrap();
        assert_eq!(partial.is_file(), !manual);
        assert_eq!(
            cache
                .join(format!("{}.blob.part.meta", sha1(&body)))
                .is_file(),
            !manual
        );
        assert!(!target.exists());
    }
}
