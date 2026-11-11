#![allow(dead_code, unused_imports)]
include!(env!("YLMCL_BENCH_HELPERS"));

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut contents = Vec::new();
    for index in 0_u64..512 {
        let size = [4096, 16384, 65536][index as usize % 3];
        let mut body = vec![(index % 251) as u8; size];
        body[..8].copy_from_slice(&index.to_le_bytes());
        server.set_body(&format!("/small-{index}"), body.clone());
        contents.push(body);
    }
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/small-0"),
            &contents[0],
        ),
    );
    for index in 1..512 {
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("lib-{index}.jar"),
            &server.url(&format!("/small-{index}")),
            &contents[index],
        ));
    }
    let download_config = DownloadConfig {
        concurrency: 16,
        origin_concurrency: 16,
        max_attempts: 1,
        ..Default::default()
    };
    let download = DownloadManager::new(download_config.clone()).unwrap();
    let counter = download.network_counter();
    let config = OrchestratorConfig {
        download: download_config,
        max_concurrency: 16,
        prefetch_concurrency: 0,
        ..Default::default()
    };
    let begin = Instant::now();
    let outcome = InstallOrchestrator::new(download, FakeSidecars::failing(), config)
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            InstallOptions::default(),
        )
        .await
        .unwrap();
    let install_ms = begin.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(outcome.files_installed, 512);
    assert!(outcome.marker.is_file());
    let expected_bytes: usize = contents.iter().map(Vec::len).sum();
    assert_eq!(
        counter.load(std::sync::atomic::Ordering::Relaxed),
        expected_bytes as u64
    );
    assert_eq!(std::fs::read(root.join("client.jar")).unwrap(), contents[0]);
    for index in 1..512 {
        assert_eq!(
            std::fs::read(root.join(format!("libraries/lib-{index}.jar"))).unwrap(),
            contents[index]
        );
    }
    assert_no_transaction_leftovers(&root);
    println!(
        "{}",
        serde_json::json!({"files":512,"network_bytes":expected_bytes,
        "elapsed_ms":install_ms,"verified":true})
    );
}
