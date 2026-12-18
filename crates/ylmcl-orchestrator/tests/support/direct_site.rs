//! A local origin owned by scripts/download-engine/direct-site.mjs. No URL
//! from the input index is fetched. The server uses synthetic content only.
use super::*;
use futures_util::{stream, StreamExt};
use ylmcl_download::{DownloadOptions, DownloadRuntime, DownloadSpec};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "run via the loopback-only direct-site.mjs driver"]
async fn measure() {
    let port: u16 = std::env::var("YLMCL_DIRECT_PORT").unwrap().parse().unwrap();
    let base = format!("http://127.0.0.1:{port}");
    let mode = std::env::var("YLMCL_DIRECT_MODE").unwrap();
    let index = std::fs::read(std::env::var_os("YLMCL_DIRECT_INDEX").unwrap()).unwrap();
    assert!(index.len() < 2 * 1024 * 1024);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(".ylmcl-test-root"), []).unwrap();
    let root = dir.path().join("game");
    let home = dir.path().join("home");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&home).unwrap();
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &format!("{base}/client"),
            b"client",
        ),
    );
    plan.asset_index = Some(AssetIndexPlan {
        id: "trial".into(),
        file: planned(
            FileRole::AssetIndex,
            TargetRoot::AssetsDir,
            "indexes/trial.json",
            &format!("{base}/index"),
            &index,
        ),
    });
    let binaries: Vec<(String, u64)> = std::env::var_os("YLMCL_DIRECT_BINARIES")
        .map(|path| serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap())
        .unwrap_or_default();
    for (i, (hash, size)) in binaries.iter().enumerate() {
        let mut file = planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("lib-{i}.jar"),
            &format!("{base}/g/{i}"),
            b"",
        );
        file.size = Some(*size);
        file.checksum = ChecksumRef::Sha1 { hex: hash.clone() };
        if i == 0 {
            file.role = FileRole::ClientJar;
            file.target = InstallTarget::new(TargetRoot::GameDir, "client.jar").unwrap();
            plan.client = file;
        } else {
            plan.libraries.push(file);
        }
    }
    let binary_bytes = if binaries.is_empty() {
        6
    } else {
        binaries.iter().map(|(_, size)| size).sum::<u64>()
    };
    let objects: Value = serde_json::from_slice(&index).unwrap();
    let mut seen = std::collections::HashSet::new();
    let specs: Vec<_> = objects["objects"]
        .as_object()
        .unwrap()
        .values()
        .filter(|v| seen.insert(v["hash"].as_str().unwrap()))
        .map(|v| {
            let hash = v["hash"].as_str().unwrap();
            assert!(hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
            DownloadSpec::new(
                [format!("{base}/{}/{hash}", &hash[..2])],
                hash,
                Some(v["size"].as_u64().unwrap()),
            )
        })
        .collect();
    let bytes = specs.iter().map(|s| s.size.unwrap()).sum::<u64>();
    let cfg = DownloadConfig {
        concurrency: 128,
        origin_concurrency: 128,
        adaptive: Some(AdaptiveConfig::guarded()),
        max_attempts: 1,
        ..Default::default()
    };
    let runtime = DownloadRuntime::new(&cfg).unwrap();
    let manager = runtime.manager(cfg.clone()).unwrap();
    let raw = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let width = if mode == "raw" {
        let n = std::env::var("YLMCL_RAW_WIDTH")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!((1..=256).contains(&n));
        n
    } else {
        manager.work_window()
    };
    let start = Instant::now();
    if mode == "managed" {
        let engine = InstallOrchestrator::new(
            manager.clone(),
            FakeSidecars::failing(),
            OrchestratorConfig {
                managed_instance: Some("bench".into()),
                verify_existing: true,
                download: cfg,
                max_concurrency: 128,
                asset_base_url: Some(base),
                download_cache: Some(home.join("cache")),
                ..Default::default()
            },
        );
        let result = engine
            .install(
                InstallInput {
                    plan,
                    instance: instance(),
                },
                InstallOptions::default(),
            )
            .await
            .unwrap();
        assert!(result.marker.is_file());
        assert_eq!(
            result.asset_objects,
            objects["objects"].as_object().unwrap().len()
        );
        assert_eq!(
            manager.network_counter().load(Ordering::Relaxed),
            bytes + binary_bytes + index.len() as u64
        );
    } else {
        assert!(mode == "transfer" || mode == "raw");
        stream::iter(specs.iter().enumerate())
            .map(|(i, s)| {
                let target = root.join(i.to_string());
                let client = &raw;
                let manager = &manager;
                let network_only = mode == "raw";
                async move {
                    if network_only {
                        let mut res = client
                            .get(&s.sources[0])
                            .send()
                            .await
                            .unwrap()
                            .error_for_status()
                            .unwrap();
                        let mut received = 0;
                        while let Some(b) = res.chunk().await.unwrap() {
                            received += b.len() as u64;
                        }
                        assert_eq!(Some(received), s.size);
                    } else {
                        manager
                            .download(s, target, DownloadOptions::default())
                            .await
                            .unwrap();
                    }
                }
            })
            .buffer_unordered(width)
            .for_each(|_| async {})
            .await;
    }
    let elapsed = start.elapsed().as_secs_f64();
    if mode == "managed" {
        assert!(ylmcl_storage::revision::read_head(&root, "bench")
            .unwrap()
            .is_some());
    }
    if mode == "managed" {
        for (i, (hash, _)) in binaries.iter().enumerate() {
            let path = if i == 0 {
                root.join("client.jar")
            } else {
                root.join(format!("libraries/lib-{i}.jar"))
            };
            assert_eq!(sha1_hex(&std::fs::read(path).unwrap()), *hash);
        }
        if objects["virtual"] == true {
            for (name, obj) in objects["objects"].as_object().unwrap() {
                let name = SafeRelativePath::parse(name).unwrap();
                let path = root.join("assets/virtual/trial").join(name.as_str());
                assert_eq!(
                    sha1_hex(&std::fs::read(path).unwrap()),
                    obj["hash"].as_str().unwrap()
                );
            }
        }
    }
    if mode != "raw" {
        for (i, s) in specs.iter().enumerate() {
            let h = &s.checksum.value;
            let target = if mode == "managed" {
                root.join("assets/objects").join(&h[..2]).join(h)
            } else {
                root.join(i.to_string())
            };
            assert_eq!(sha1_hex(&std::fs::read(target).unwrap()), *h);
        }
        assert_no_transaction_leftovers(&root);
    }
    let levels = manager
        .concurrency_decisions()
        .iter()
        .map(|d| d.to)
        .collect::<Vec<_>>();
    println!(
        "DIRECT {}",
        serde_json::json!({"mode":mode,"width":width,"elapsedMs":elapsed*1000.0,
        "objectBytes":bytes,"objectMbps":bytes as f64 *8e-6/elapsed,"levels":levels})
    );
}
