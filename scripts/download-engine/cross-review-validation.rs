#![allow(dead_code, unused_imports)]
// Diagnostic binary: production implementations are imported, never patched.
include!(env!("YLMCL_ORCH_HELPERS"));
include!(env!("YLMCL_REVIEW_MODULES"));
pub use ylmcl_download::SourceHealth;

mod admission {
    include!(env!("YLMCL_ADMISSION_SOURCE"));
    include!(env!("YLMCL_QUEUE_PROBE_SOURCE"));
}

fn emit(value: Value) {
    println!("{value}");
}

fn body_for(index: usize, size: usize) -> Vec<u8> {
    let mut body = vec![(index % 251) as u8; size];
    body[..8].copy_from_slice(&(index as u64).to_le_bytes());
    body
}

struct ReviewTrace {
    path: String,
    arrived_ms: f64,
    completed_ms: Option<f64>,
}
struct ReviewHttpState {
    started: Instant,
    bodies: Mutex<HashMap<String, Vec<u8>>>,
    traces: Mutex<Vec<ReviewTrace>>,
    active: AtomicUsize,
    peak: AtomicUsize,
    body_rate: AtomicUsize,
    body_budget: tokio::sync::Mutex<()>,
    metadata_active: AtomicUsize,
    metadata_peak: AtomicUsize,
}
struct ReviewHttp {
    base: String,
    state: Arc<ReviewHttpState>,
    task: JoinHandle<()>,
}
struct ReviewActive {
    state: Arc<ReviewHttpState>,
    metadata: bool,
}
impl Drop for ReviewActive {
    fn drop(&mut self) {
        self.state.active.fetch_sub(1, Ordering::Relaxed);
        if self.metadata {
            self.state.metadata_active.fetch_sub(1, Ordering::Relaxed);
        }
    }
}
impl ReviewHttp {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(ReviewHttpState {
            started: Instant::now(),
            bodies: Mutex::new(HashMap::new()),
            traces: Mutex::new(Vec::new()),
            active: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            body_rate: AtomicUsize::new(0),
            body_budget: tokio::sync::Mutex::new(()),
            metadata_active: AtomicUsize::new(0),
            metadata_peak: AtomicUsize::new(0),
        });
        let shared = state.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let state = shared.clone();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0_u8; 1024];
                    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                        let read = socket.read(&mut buffer).await.unwrap();
                        if read == 0 {
                            return;
                        }
                        request.extend_from_slice(&buffer[..read]);
                        assert!(request.len() < 16384);
                    }
                    let text = String::from_utf8(request).unwrap();
                    let path = text
                        .lines()
                        .next()
                        .unwrap()
                        .split_whitespace()
                        .nth(1)
                        .unwrap()
                        .to_owned();
                    let body = state
                        .bodies
                        .lock()
                        .unwrap()
                        .get(&path)
                        .expect("fixture response")
                        .clone();
                    let metadata = path.starts_with("/benchmark/sidecar-");
                    let active = state.active.fetch_add(1, Ordering::Relaxed) + 1;
                    state.peak.fetch_max(active, Ordering::Relaxed);
                    if metadata {
                        let active = state.metadata_active.fetch_add(1, Ordering::Relaxed) + 1;
                        state.metadata_peak.fetch_max(active, Ordering::Relaxed);
                    }
                    let _active = ReviewActive {
                        state: state.clone(),
                        metadata,
                    };
                    let index = {
                        let mut traces = state.traces.lock().unwrap();
                        let i = traces.len();
                        traces.push(ReviewTrace {
                            path: path.clone(),
                            arrived_ms: state.started.elapsed().as_secs_f64() * 1000.0,
                            completed_ms: None,
                        });
                        i
                    };
                    if path.starts_with("/benchmark/") {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                    }
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    socket.write_all(header.as_bytes()).await.unwrap();
                    let rate = state.body_rate.load(Ordering::Relaxed);
                    let _budget = if rate > 0 {
                        let budget = state.body_budget.lock().await;
                        tokio::time::sleep(Duration::from_secs_f64(
                            body.len() as f64 / rate as f64,
                        ))
                        .await;
                        Some(budget)
                    } else {
                        None
                    };
                    socket.write_all(&body).await.unwrap();
                    state.traces.lock().unwrap()[index].completed_ms =
                        Some(state.started.elapsed().as_secs_f64() * 1000.0);
                    socket.shutdown().await.unwrap();
                });
            }
        });
        Self {
            base: format!("http://{addr}"),
            state,
            task,
        }
    }
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
    fn set_body(&self, path: &str, body: Vec<u8>) {
        self.state
            .bodies
            .lock()
            .unwrap()
            .insert(path.to_owned(), body);
    }
    fn hits(&self, path: &str) -> usize {
        self.state
            .traces
            .lock()
            .unwrap()
            .iter()
            .filter(|t| t.path == path)
            .count()
    }
    async fn settle(&self, count: usize) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if self
                    .state
                    .traces
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|t| t.completed_ms.is_some())
                    .count()
                    == count
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }
}
impl Drop for ReviewHttp {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn observe_requests(
    download: &DownloadManager,
) -> (Arc<AtomicUsize>, Arc<AtomicUsize>, JoinHandle<()>) {
    let active = Arc::new(AtomicUsize::new(0));
    let queued = Arc::new(AtomicUsize::new(0));
    let a = active.clone();
    let q = queued.clone();
    let download = download.clone();
    let task = tokio::spawn(async move {
        loop {
            for origin in download.origin_activity() {
                a.fetch_max(origin.active_requests, Ordering::Relaxed);
                q.fetch_max(origin.queued_requests, Ordering::Relaxed);
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    });
    (active, queued, task)
}

async fn network_once(arm: &str, capped: bool, round: usize) {
    let dir = tempfile::tempdir().unwrap();
    let server = ReviewHttp::start().await;
    let remote = arm.starts_with("remote-");
    if remote {
        server.state.body_rate.store(65536, Ordering::Relaxed);
    }
    let count = if capped || remote { 64 } else { 1024 };
    let size = 8192;
    let origin_limit = if arm.ends_with("fixed64") {
        64
    } else if arm.ends_with("fixed32") {
        32
    } else if arm.ends_with("fixed16") {
        16
    } else {
        128
    };
    let download = DownloadManager::new(DownloadConfig {
        concurrency: 128,
        origin_concurrency: origin_limit,
        max_attempts: 1,
        adaptive: arm.ends_with("guarded").then(AdaptiveConfig::guarded),
        speed_limit: capped.then_some(64 * 1024),
        ..Default::default()
    })
    .unwrap();
    let counter = download.network_counter();
    for index in 0..count {
        server.set_body(&format!("/benchmark/file-{index}"), body_for(index, size));
    }
    let (peak, queued, observer) = observe_requests(&download);
    let started = Instant::now();
    let mut pending = tokio::task::JoinSet::new();
    let mut next = 0;
    let mut completed = 0;
    loop {
        while pending.len() < 128 && next < count {
            let index = next;
            next += 1;
            let manager = download.clone();
            let target = dir.path().join(format!("{index}.bin"));
            let spec = ylmcl_download::DownloadSpec::new(
                vec![server.url(&format!("/benchmark/file-{index}"))],
                sha1_hex(&body_for(index, size)),
                Some(size as u64),
            );
            pending.spawn(async move {
                let report = manager
                    .download(&spec, target, Default::default())
                    .await
                    .unwrap();
                assert_eq!(report.sha1, spec.checksum.value);
            });
        }
        if pending.is_empty() {
            break;
        }
        pending.join_next().await.unwrap().unwrap();
        completed += 1;
    }
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    observer.abort();
    let _ = observer.await;
    server.settle(count).await;
    assert_eq!(completed, count);
    assert_eq!(counter.load(Ordering::Relaxed), (count * size) as u64);
    for index in 0..count {
        assert_eq!(
            std::fs::read(dir.path().join(format!("{index}.bin"))).unwrap(),
            body_for(index, size)
        );
        assert_eq!(server.hits(&format!("/benchmark/file-{index}")), 1);
    }
    let decisions: Vec<_> = download
        .concurrency_decisions()
        .iter()
        .map(|d| {
            serde_json::json!({"from":d.from,"to":d.to,"action":d.action.name(),
            "throughput_bps":d.throughput_bps,"bytes":d.metrics.bytes})
        })
        .collect();
    emit(serde_json::json!({
        "suite":if remote {"network_remote_capped"} else if capped {"network_capped"} else {"network"},
        "server_body_rate_bps":if remote {Some(65536)} else {None},
        "round":round,"arm":arm,"files":count,"file_bytes":size,
        "request_delay_ms":150,"protocol":"HTTP/1.1 connection-close loopback",
        "global_ceiling":128,"origin_ceiling":origin_limit,
        "speed_limit_bps":if capped {Some(65536)} else {None},
        "elapsed_ms":elapsed,"network_bytes":counter.load(Ordering::Relaxed),
        "peak_active_requests":peak.load(Ordering::Relaxed),
        "peak_queued_requests":queued.load(Ordering::Relaxed),
        "server_peak_requests":server.state.peak.load(Ordering::Relaxed),
        "decisions":decisions,"all_content_verified":true
    }));
}

async fn network() {
    for round in 0..3 {
        let arms = match round {
            0 => ["guarded", "fixed16", "fixed64"],
            1 => ["fixed64", "fixed16", "guarded"],
            _ => ["fixed16", "guarded", "fixed64"],
        };
        for arm in arms {
            network_once(arm, false, round).await;
        }
    }
    // A configured aggregate cap is a counterexample to "more requests is faster".
    for round in 0..3 {
        for arm in if round % 2 == 0 {
            ["fixed16", "fixed64"]
        } else {
            ["fixed64", "fixed16"]
        } {
            network_once(arm, true, round).await;
        }
    }
}

struct PreparedSidecars(HashMap<String, Sha1Hex>);
impl SidecarResolver for PreparedSidecars {
    fn resolve_sha1<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Sha1Hex, OrchestratorError>> + Send + 'a>> {
        Box::pin(async move {
            self.0
                .get(url)
                .cloned()
                .ok_or_else(|| OrchestratorError::InvalidSidecar {
                    url: url.to_owned(),
                    value: "not prepared".into(),
                })
        })
    }
}

async fn sidecar_once(
    count: usize,
    parallel: bool,
    round: usize,
    origin_limit: usize,
    prefetch: usize,
    adaptive: bool,
) {
    let (_dir, root, home) = temp_root();
    let server = ReviewHttp::start().await;
    let client = body_for(10000, 4096);
    server.set_body("/client", client.clone());
    let mut plan = base_plan(
        &root,
        &home,
        planned(
            FileRole::ClientJar,
            TargetRoot::GameDir,
            "client.jar",
            &server.url("/client"),
            &client,
        ),
    );
    let mut urls = Vec::new();
    for index in 0..count {
        let body = body_for(index, 8192);
        let payload = format!("/payload-{index}");
        let checksum = format!("/benchmark/sidecar-{index}");
        server.set_body(&payload, body.clone());
        server.set_body(&checksum, sha1_hex(&body).into_bytes());
        let mut file = planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("lib-{index}.jar"),
            &server.url(&payload),
            &body,
        );
        file.checksum = ChecksumRef::MavenSidecarSha1 {
            sidecar_url: server.url(&checksum),
        };
        plan.libraries.push(file);
        urls.push(server.url(&checksum));
    }
    let known = if prefetch > 0 { 8 } else { 0 };
    for index in 0..known {
        let body = body_for(20000 + index, 8192);
        let path = format!("/benchmark/prefetch-{index}");
        server.set_body(&path, body.clone());
        plan.libraries.push(planned(
            FileRole::Library,
            TargetRoot::LibrariesDir,
            &format!("known-{index}.jar"),
            &server.url(&path),
            &body,
        ));
    }
    let global_ceiling = if adaptive { 128 } else { 16 };
    let origin_limit = if adaptive { 128 } else { origin_limit };
    let config = DownloadConfig {
        concurrency: global_ceiling,
        adaptive: adaptive.then(AdaptiveConfig::guarded),
        origin_concurrency: origin_limit,
        max_attempts: 1,
        ..Default::default()
    };
    let download = DownloadManager::new(config.clone()).unwrap();
    let resolver = Arc::new(ylmcl_orchestrator::HttpSidecarResolver::with_download(
        download.clone(),
        CancelToken::default(),
        Duration::from_secs(10),
    ));
    let phase = Arc::new(Mutex::new(HashMap::<&'static str, f64>::new()));
    let (active, queued, observer) = observe_requests(&download);
    let started = Instant::now();
    let chosen: Arc<dyn SidecarResolver> = if parallel {
        let mut jobs = tokio::task::JoinSet::new();
        let mut iter = urls.iter();
        let mut ready = HashMap::new();
        loop {
            while jobs.len() < 8 {
                let Some(url) = iter.next() else { break };
                let url = url.clone();
                let resolver = resolver.clone();
                jobs.spawn(async move {
                    let sha = resolver.resolve_sha1(&url).await.unwrap();
                    (url, sha)
                });
            }
            if jobs.is_empty() {
                break;
            }
            let (url, sha) = jobs.join_next().await.unwrap().unwrap();
            ready.insert(url, sha);
        }
        Arc::new(PreparedSidecars(ready))
    } else {
        resolver
    };
    let phase_copy = phase.clone();
    let server_clock = server.state.started;
    let options = InstallOptions {
        facts: Some(ylmcl_orchestrator::FactSink::new(move |event| {
            let key = match event {
                InstallEvent::StateChanged(InstallState::ResolvingSidecars) => {
                    Some("resolving_sidecars")
                }
                InstallEvent::StateChanged(InstallState::TransactionOpen) => {
                    Some("transaction_open")
                }
                _ => None,
            };
            if let Some(key) = key {
                let mut phase = phase_copy.lock().unwrap();
                phase.insert(key, started.elapsed().as_secs_f64() * 1000.0);
                if key == "transaction_open" {
                    phase.insert(
                        "transaction_open_server",
                        server_clock.elapsed().as_secs_f64() * 1000.0,
                    );
                }
            }
        })),
        ..Default::default()
    };
    let orchestration = OrchestratorConfig {
        download: config,
        max_concurrency: global_ceiling,
        prefetch_concurrency: prefetch,
        ..Default::default()
    };
    let result = InstallOrchestrator::new(download.clone(), chosen, orchestration)
        .install(
            InstallInput {
                plan,
                instance: instance(),
            },
            options,
        )
        .await
        .unwrap();
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    observer.abort();
    let _ = observer.await;
    download.finish_cache_maintenance().await;
    server.settle(2 * count + 1 + known).await;
    assert_eq!(result.files_installed, count + 1 + known);
    for index in 0..known {
        assert_eq!(
            std::fs::read(root.join(format!("libraries/known-{index}.jar"))).unwrap(),
            body_for(20000 + index, 8192)
        );
        assert_eq!(server.hits(&format!("/benchmark/prefetch-{index}")), 1);
    }
    assert!(active.load(Ordering::Relaxed) <= global_ceiling);
    assert!(server.state.metadata_peak.load(Ordering::Relaxed) <= 8 || origin_limit == 1);
    assert!(result.marker.is_file());
    assert_eq!(std::fs::read(root.join("client.jar")).unwrap(), client);
    for index in 0..count {
        assert_eq!(
            std::fs::read(root.join(format!("libraries/lib-{index}.jar"))).unwrap(),
            body_for(index, 8192)
        );
        assert_eq!(server.hits(&format!("/benchmark/sidecar-{index}")), 1);
        assert_eq!(server.hits(&format!("/payload-{index}")), 1);
    }
    assert_no_transaction_leftovers(&root);
    let phase = phase.lock().unwrap();
    let traces = server.state.traces.lock().unwrap();
    let metadata: Vec<_> = traces
        .iter()
        .filter(|t| t.path.starts_with("/benchmark/sidecar-"))
        .collect();
    assert_eq!(metadata.len(), count);
    assert!(metadata
        .iter()
        .all(|t| t.arrived_ms < phase["transaction_open_server"]));
    let first = metadata
        .iter()
        .map(|t| t.arrived_ms)
        .fold(f64::INFINITY, f64::min);
    let last = metadata
        .iter()
        .map(|t| t.completed_ms.unwrap())
        .fold(0.0, f64::max);
    emit(
        serde_json::json!({"suite":if origin_limit==1 {"sidecars_origin1"} else {"sidecars"},"round":round,
        "arm":if parallel {"bounded8_prepare_prototype"} else {"production"},
        "sidecars":count,"prefetch":prefetch,"profile":if adaptive {"guarded"} else {"fixed"},
        "global_ceiling":global_ceiling,"sidecar_delay_ms":150,"elapsed_ms":elapsed,
        "metadata_ready_from_start_ms":phase["transaction_open"],
        "orchestrator_sidecar_phase_ms":phase["transaction_open"]-phase["resolving_sidecars"],
        "metadata_requests":count,"payload_requests":count+1+known,
        "known_prefetch_files":known,"peak_active_requests":active.load(Ordering::Relaxed),
        "peak_queued_requests":queued.load(Ordering::Relaxed),"server_peak_requests":server.state.peak.load(Ordering::Relaxed),
        "server_metadata_makespan_ms":last-first,"origin_ceiling":origin_limit,
        "server_peak_metadata_requests":server.state.metadata_peak.load(Ordering::Relaxed),
        "files_installed":result.files_installed,"all_content_verified":true}),
    );
}

async fn sidecars(rounds: usize) {
    for count in [1, 16] {
        for round in 0..rounds {
            for parallel in if round % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            } {
                sidecar_once(count, parallel, round, 16, 0, false).await;
            }
        }
    }
    for round in 0..3 {
        for parallel in if round % 2 == 0 {
            [false, true]
        } else {
            [true, false]
        } {
            sidecar_once(8, parallel, round, 1, 0, false).await;
        }
    }
}

async fn verify_files(files: Arc<Vec<(PathBuf, String)>>, arm: &str) {
    if arm == "production_tokio_serial" {
        for (path, expected) in files.iter() {
            assert_eq!(&ylmcl_storage::sha1_file(path).await.unwrap(), expected);
        }
    } else if arm == "blocking_serial" {
        for index in 0..files.len() {
            let shared = files.clone();
            let hash = tokio::task::spawn_blocking(move || {
                ylmcl_storage::sha1_file_blocking(&shared[index].0)
            })
            .await
            .unwrap()
            .unwrap();
            assert_eq!(&hash, &files[index].1);
        }
    } else if arm == "blocking_batch" {
        let shared = files.clone();
        let hashes = tokio::task::spawn_blocking(move || {
            shared
                .iter()
                .map(|(path, _)| ylmcl_storage::sha1_file_blocking(path).unwrap())
                .collect::<Vec<_>>()
        })
        .await
        .unwrap();
        for (actual, (_, expected)) in hashes.iter().zip(files.iter()) {
            assert_eq!(actual, expected);
        }
    } else {
        let limit = if arm == "blocking4" { 4 } else { 8 };
        let mut next = 0;
        let mut jobs = tokio::task::JoinSet::new();
        loop {
            while jobs.len() < limit {
                if next >= files.len() {
                    break;
                }
                let index = next;
                next += 1;
                let shared = files.clone();
                jobs.spawn_blocking(move || {
                    let hash = ylmcl_storage::sha1_file_blocking(&shared[index].0).unwrap();
                    (index, hash)
                });
            }
            if jobs.is_empty() {
                break;
            }
            let (index, hash) = jobs.join_next().await.unwrap().unwrap();
            assert_eq!(hash, files[index].1);
        }
    }
}

async fn inventory(rounds: usize) {
    let (_dir, root, home) = temp_root();
    let server = MockServer::start().await;
    let mut plan = None;
    let mut files = Vec::new();
    let mut total_bytes = 0;
    for index in 0..1028 {
        let size = if index >= 1024 {
            4 * 1024 * 1024
        } else {
            [4096, 16384, 65536][index % 3]
        };
        let body = body_for(index, size);
        let target = if index == 0 {
            root.join("client.jar")
        } else {
            root.join(format!("libraries/lib-{index}.jar"))
        };
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, &body).unwrap();
        files.push((target, sha1_hex(&body)));
        total_bytes += size;
        let entry = planned(
            if index == 0 {
                FileRole::ClientJar
            } else {
                FileRole::Library
            },
            if index == 0 {
                TargetRoot::GameDir
            } else {
                TargetRoot::LibrariesDir
            },
            &if index == 0 {
                "client.jar".to_owned()
            } else {
                format!("lib-{index}.jar")
            },
            &server.url(&format!("/unused-{index}")),
            &body,
        );
        if index == 0 {
            plan = Some(base_plan(&root, &home, entry));
        } else {
            plan.as_mut().unwrap().libraries.push(entry);
        }
    }
    let plan = plan.unwrap();
    let files = Arc::new(files);
    let download = manager();
    let orchestrator = InstallOrchestrator::new(
        download.clone(),
        FakeSidecars::failing(),
        OrchestratorConfig {
            prefetch_concurrency: 0,
            verify_existing: true,
            ..Default::default()
        },
    );
    for round in 0..rounds {
        let phase = Arc::new(Mutex::new((None, None)));
        let p = phase.clone();
        let started = Instant::now();
        let outcome = orchestrator
            .install(
                InstallInput {
                    plan: plan.clone(),
                    instance: instance(),
                },
                InstallOptions {
                    facts: Some(ylmcl_orchestrator::FactSink::new(move |event| {
                        let now = started.elapsed().as_secs_f64() * 1000.0;
                        match event {
                            InstallEvent::StateChanged(InstallState::Downloading) => {
                                p.lock().unwrap().0 = Some(now)
                            }
                            InstallEvent::Planned { .. } => p.lock().unwrap().1 = Some(now),
                            _ => {}
                        }
                    })),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        download.finish_cache_maintenance().await;
        assert!(
            outcome.marker.is_file(),
            "successful verification still commits its marker"
        );
        assert_eq!(outcome.files_installed, 0);
        assert_eq!(outcome.files_skipped, files.len());
        assert_eq!(outcome.bytes_downloaded, 0);
        let phase = phase.lock().unwrap();
        emit(
            serde_json::json!({"suite":"inventory_install","round":round,
            "arm":"production_serial","files":files.len(),"bytes":total_bytes,
            "elapsed_ms":elapsed,"downloading_to_planned_ms":phase.1.unwrap()-phase.0.unwrap(),
            "network_bytes":0,"verify_existing":true,"all_existing_verified":true}),
        );
    }
    if std::env::args().nth(1).as_deref() == Some("inventory-production") {
        for (path, expected) in files.iter() {
            assert_eq!(&sha1_hex(&std::fs::read(path).unwrap()), expected);
        }
        assert_no_transaction_leftovers(&root);
        return;
    }
    let arms = [
        "memory_hash_reference",
        "production_tokio_serial",
        "blocking_serial",
        "blocking_batch",
        "blocking4",
        "blocking8",
    ];
    let memory: Vec<_> = files
        .iter()
        .map(|(path, _)| std::fs::read(path).unwrap())
        .collect();
    // Warm every implementation once; the memory arm is a CPU reference only.
    for arm in arms {
        if arm != "memory_hash_reference" {
            verify_files(files.clone(), arm).await;
        }
    }
    for round in 0..rounds {
        for offset in 0..arms.len() {
            let arm = arms[(offset + round) % arms.len()];
            let gap = Arc::new(std::sync::atomic::AtomicU64::new(0));
            let ticks = Arc::new(AtomicUsize::new(0));
            let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
            let g = gap.clone();
            let t = ticks.clone();
            let ticker = tokio::spawn(async move {
                let mut last = Instant::now();
                let _ = ready_tx.send(());
                loop {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                    let now = Instant::now();
                    g.fetch_max(
                        now.duration_since(last).as_nanos() as u64,
                        Ordering::Relaxed,
                    );
                    t.fetch_add(1, Ordering::Relaxed);
                    last = now;
                }
            });
            ready_rx.await.unwrap();
            let cpu = admission::process_cpu_ns();
            let started = Instant::now();
            if arm == "memory_hash_reference" {
                for (bytes, (_, expected)) in memory.iter().zip(files.iter()) {
                    assert_eq!(&sha1_hex(bytes), expected);
                }
            } else {
                verify_files(files.clone(), arm).await;
            }
            let elapsed = started.elapsed().as_secs_f64() * 1000.0;
            let cpu_ms = cpu
                .zip(admission::process_cpu_ns())
                .map(|(a, b)| (b - a) as f64 / 1_000_000.0);
            ticker.abort();
            let _ = ticker.await;
            emit(
                serde_json::json!({"suite":"inventory_hash","round":round,"arm":arm,
                "files":files.len(),"bytes":total_bytes,
                "elapsed_ms":elapsed,"process_cpu_ms":cpu_ms,
                "max_ticker_gap_ms":gap.load(Ordering::Relaxed) as f64/1_000_000.0,
                "ticker_samples":ticks.load(Ordering::Relaxed),
                "os_cache":"warm seeded files","all_hashes_verified":true}),
            );
        }
    }
    assert_no_transaction_leftovers(&root);
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let suite = args.get(1).map(String::as_str).unwrap_or("queue");
    let rounds = args
        .get(2)
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(20);
    emit(
        serde_json::json!({"suite":"metadata","source_head":env!("YLMCL_SOURCE_HEAD"),
        "production_input":option_env!("YLMCL_PRODUCTION_INPUT").unwrap_or("98bf8d2f67e9fa140be7b4fa46078e9be4342258"),
        "diagnostic_patches_production":false,"requested_suite":suite,"rounds":rounds}),
    );
    match suite {
        "network-production" => {
            for round in 0..rounds {
                for arm in ["guarded", "fixed16", "fixed32", "fixed64"] {
                    network_once(arm, false, round).await;
                }
            }
        }
        "network-caps" => {
            for round in 0..rounds {
                for (arm, capped) in [
                    ("guarded", true),
                    ("fixed16", true),
                    ("remote-guarded", false),
                    ("remote-fixed16", false),
                ] {
                    network_once(arm, capped, round).await;
                }
            }
        }
        "sidecars-production" => {
            for round in 0..rounds {
                for count in [1, 16] {
                    sidecar_once(count, false, round, 16, 8, false).await;
                }
            }
        }
        "sidecars-default" => sidecar_once(16, false, 0, 128, 8, true).await,
        "inventory-production" => inventory(rounds).await,
        "network" => network().await,
        "sidecars" => sidecars(rounds).await,
        "inventory" => inventory(rounds).await,
        "queue" => admission::review_queue(rounds).await,
        _ => panic!("unknown diagnostic suite"),
    }
}
