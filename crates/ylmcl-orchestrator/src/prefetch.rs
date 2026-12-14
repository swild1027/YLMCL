//! A bounded set of known artifacts can fetch during asset-index resolution.
//! The same futures are consumed by normal staging, so no file gains a second
//! attempt budget. Workers only write the cache and always settle before commit.
use super::*;
use tokio::{runtime::Handle, sync::oneshot};

#[derive(Clone, Copy)]
enum EarlyKind {
    Metadata,
    Artifact,
    Asset,
}

type Pending = HashMap<String, oneshot::Receiver<Result<Fetched, OrchestratorError>>>;
type Discovery = Arc<std::sync::Mutex<Option<Pending>>>;

struct ObjectWindow {
    cache: CacheUse,
    stop: CancelToken,
    shared: Discovery,
    limit: usize,
    wait_limit: Option<Duration>,
}

/// Stop admission and join workers without tying their lifetime to the waiter.
/// Each cache worker owns a clone of the batch's pin.
struct CacheWorkers {
    tasks: JoinSet<()>,
    stop: CancelToken,
    executor: Handle,
}

impl CacheWorkers {
    fn new(stop: CancelToken) -> Self {
        Self {
            tasks: JoinSet::new(),
            stop,
            executor: Handle::current(),
        }
    }

    async fn stop_and_join(&mut self) {
        self.stop.cancel();
        Self::join(&mut self.tasks).await;
    }

    async fn join(tasks: &mut JoinSet<()>) {
        while tasks.join_next().await.is_some() {}
    }
}

impl Drop for CacheWorkers {
    fn drop(&mut self) {
        if self.tasks.is_empty() {
            return;
        }
        self.stop.cancel();
        let mut tasks = std::mem::take(&mut self.tasks);
        // Joining has to be async. Keep the workers on the original runtime,
        // even if the waiter was dropped outside that runtime.
        self.executor.spawn(async move {
            Self::join(&mut tasks).await;
        });
    }
}

pub struct CachePreparation {
    work: CacheWorkers,
    /// Freeze new admissions at handoff without waiting for in-flight bodies.
    discovery: Option<Discovery>,
    pending: Pending,
    inventory_objects: Pending,
    after_metadata: Vec<oneshot::Sender<()>>,
}
impl CachePreparation {
    fn new(stop: CancelToken) -> Self {
        Self {
            work: CacheWorkers::new(stop),
            discovery: None,
            pending: Pending::new(),
            inventory_objects: Pending::new(),
            after_metadata: Vec::new(),
        }
    }
    /// The same bounded prefetches can fill the freed lanes while the
    /// transaction and inventory are prepared, not only at final staging.
    pub(super) fn metadata_ready(&mut self) {
        for start in self.after_metadata.drain(..) {
            let _ = start.send(());
        }
    }

    pub(super) fn handoff(&mut self) {
        if let Some(shared) = self.discovery.take() {
            if let Some(pending) = shared.lock().unwrap().take() {
                self.pending.extend(pending);
            }
        }
    }
    pub(crate) fn take(
        &mut self,
        sha: &Sha1Hex,
    ) -> Option<oneshot::Receiver<Result<Fetched, OrchestratorError>>> {
        self.pending.remove(sha.as_str())
    }
    pub(super) fn take_for(
        &mut self,
        entry: &Entry,
    ) -> Option<oneshot::Receiver<Result<Fetched, OrchestratorError>>> {
        if matches!(entry.role, FileRole::AssetObject | FileRole::AssetMapping) {
            if let Some(rx) = self.inventory_objects.remove(entry.sha.as_str()) {
                return Some(rx);
            }
        }
        self.take(&entry.sha)
    }

    pub async fn settle(mut self) -> u64 {
        self.handoff();
        self.work.stop_and_join().await;
        // Entries may become valid on disk before the inventory takes them.
        // Their verified cache fill still consumed bytes in this installation.
        self.pending
            .into_values()
            .chain(self.inventory_objects.into_values())
            .filter_map(|mut r| r.try_recv().ok()?.ok())
            .map(|f| f.downloaded_bytes)
            .sum()
    }
}

impl InstallOrchestrator {
    /// Leave a task lane for the checksums or asset index that can unblock
    /// the install. A slow speculative response must not occupy the only lane.
    fn preparation_window(&self) -> usize {
        if self.config.between_files_delay.is_some() {
            return 0;
        }
        let capacity = self
            .config
            .max_concurrency
            .min(self.config.download.concurrency)
            .min(self.config.download.origin_concurrency);
        self.config
            .prefetch_concurrency
            .min(capacity.saturating_sub(1))
    }

    /// Start the same verified, bounded futures used by normal staging. No
    /// processor output or game file is published during loader execution.
    pub async fn prepare_during_loader(
        &self,
        plan: &InstallPlan,
        cancel: &CancelToken,
    ) -> Result<Option<CachePreparation>, OrchestratorError> {
        let limit = self.preparation_window();
        if limit == 0 {
            return Ok(None);
        }
        let cache = self
            .config
            .download_cache
            .clone()
            .unwrap_or_else(|| plan.layout.root_game_dir.join(".ylmcl-download-cache"));
        let cache = ylmcl_download::hold_cache_use(&cache, cancel).await?;
        let options = InstallOptions {
            cancel: cancel.clone(),
            ..Default::default()
        };
        if let Some(index) = plan
            .asset_index
            .as_ref()
            .filter(|i| !i.file.path(&plan.layout).is_file())
        {
            if let ChecksumRef::Sha1 { hex } = &index.file.checksum {
                let spec = DownloadSpec::new(
                    index.file.sources.iter().map(|s| s.url.clone()),
                    hex.clone(),
                    index.file.size,
                );
                let (tx, rx) = oneshot::channel();
                let shared = Arc::new(std::sync::Mutex::new(Some(Pending::new())));
                let stop = cancel.child();
                let mut early = CachePreparation::new(stop.clone());
                early.pending.insert(hex.to_ascii_lowercase(), rx);
                early.discovery = Some(shared.clone());
                let this = self.clone();
                let mut plan = plan.clone();
                early.work.tasks.spawn(async move {
                    let result = this
                        .early_fetch(&cache, &spec, &stop, EarlyKind::Metadata, None)
                        .await;
                    let blob = result.as_ref().ok().and_then(|r| match &r.input {
                        StagingInput::Cache(blob) => Some(blob.clone()),
                        StagingInput::Local(_) | StagingInput::Donor(_) => None,
                    });
                    let _ = tx.send(result);
                    let Some(blob) = blob else {
                        return;
                    };
                    if stop.is_cancelled() || shared.lock().unwrap().is_none() {
                        return;
                    }
                    use tokio::io::AsyncReadExt;
                    let Ok(file) = tokio::fs::File::open(blob.path()).await else {
                        return;
                    };
                    let mut bytes = Vec::new();
                    if file
                        .take((16 << 20) + 1)
                        .read_to_end(&mut bytes)
                        .await
                        .is_err()
                        || bytes.len() > 16 << 20
                        || !ylmcl_storage::sha1_hex(&bytes)
                            .eq_ignore_ascii_case(&spec.checksum.value)
                    {
                        return;
                    }
                    if apply_asset_index_bytes(&mut plan, &bytes).is_err()
                        || Self::validate_asset_paths(&plan).is_err()
                    {
                        return;
                    }
                    // The plan now owns its paths and digests; fetching objects
                    // need not keep the verified JSON bytes alive across I/O.
                    drop(bytes);
                    this.fill_object_window(
                        plan.assets.objects.into_iter(),
                        |a| !plan.layout.assets_dir.join(a.relative_path()).is_file(),
                        ObjectWindow {
                            cache,
                            stop,
                            shared,
                            limit,
                            wait_limit: None,
                        },
                    )
                    .await;
                });
                return Ok(Some(early));
            }
        }
        Ok(self.start_cache_preparation(plan, &cache, &options, true))
    }

    /// Overlap read-only verification with bounded, cache-only acquisitions.
    /// Handoff closes admissions without cancelling already-started transfers.
    pub(super) async fn during_verification<T: Send + 'static>(
        &self,
        cache: &CacheUse,
        preparation: &mut Option<CachePreparation>,
        options: &InstallOptions,
        missing: Vec<ylmcl_core::AssetObject>,
        verify: impl FnOnce() -> Result<T, OrchestratorError> + Send + 'static,
    ) -> Result<T, OrchestratorError> {
        let limit = self
            .config
            .prefetch_concurrency
            .min(self.config.max_concurrency);
        let shared = Arc::new(std::sync::Mutex::new(Some(Pending::new())));
        if limit > 0 && !missing.is_empty() {
            let prep =
                preparation.get_or_insert_with(|| CachePreparation::new(options.cancel.child()));
            let cache = cache.clone();
            let stop = prep.work.stop.clone();
            let owner = self.clone();
            let shared = shared.clone();
            let wait_limit = options.cooldown_wait_limit;
            let known: HashSet<_> = prep.pending.keys().cloned().collect();
            prep.work.tasks.spawn(async move {
                owner
                    .fill_object_window(
                        missing.into_iter(),
                        |a| !known.contains(&a.hash_hex()),
                        ObjectWindow {
                            cache,
                            stop,
                            shared,
                            limit,
                            wait_limit,
                        },
                    )
                    .await;
            });
        }
        let result = tokio::task::spawn_blocking(verify).await;
        if let Some(prep) = preparation {
            if let Some(pending) = shared.lock().unwrap().take() {
                prep.inventory_objects.extend(pending);
            }
        }
        result.map_err(|e| OrchestratorError::TaskPanicked(e.to_string()))?
    }

    /// Both loader preparation and inventory verification use the same cache
    /// contract. Handoff and admission share a lock, so staging can take even
    /// the last registered receiver without an independent second fetch.
    async fn fill_object_window(
        &self,
        assets: impl Iterator<Item = ylmcl_core::AssetObject>,
        wanted: impl Fn(&ylmcl_core::AssetObject) -> bool,
        window: ObjectWindow,
    ) {
        let ObjectWindow {
            cache,
            stop,
            shared,
            limit,
            wait_limit,
        } = window;
        let mut workers = JoinSet::new();
        for asset in assets {
            if stop.is_cancelled() || shared.lock().unwrap().is_none() {
                break;
            }
            if !wanted(&asset) {
                continue;
            }
            let sha = asset.hash_hex();
            if asset.size.is_some_and(|n| n >= 1024 * 1024)
                && self
                    .config
                    .asset_object_sources
                    .hint(&sha, asset.size)
                    .is_some()
            {
                continue;
            }
            let (tx, rx) = oneshot::channel();
            {
                let mut guard = shared.lock().unwrap();
                let Some(pending) = guard.as_mut() else { break };
                let std::collections::hash_map::Entry::Vacant(slot) = pending.entry(sha.clone())
                else {
                    continue;
                };
                slot.insert(rx);
            }
            let spec = DownloadSpec::new(
                [asset.download_url(self.config.asset_base_url.as_deref())],
                sha,
                asset.size,
            );
            let (owner, cache, stop) = (self.clone(), cache.clone(), stop.clone());
            workers.spawn(async move {
                let result = owner
                    .early_fetch(&cache, &spec, &stop, EarlyKind::Asset, wait_limit)
                    .await;
                let ok = result.is_ok();
                let _ = tx.send(result);
                ok
            });
            if workers.len() >= limit && !matches!(workers.join_next().await, Some(Ok(true))) {
                break;
            }
        }
        while workers.join_next().await.is_some() {}
    }

    async fn early_fetch(
        &self,
        cache: &CacheUse,
        spec: &DownloadSpec,
        cancel: &CancelToken,
        kind: EarlyKind,
        cooldown_wait_limit: Option<Duration>,
    ) -> Result<Fetched, OrchestratorError> {
        let owner = if matches!(kind, EarlyKind::Metadata) {
            self.download.with_metadata_priority()
        } else {
            self.download.clone()
        };
        let (blob, source) = owner
            .cache_artifact(
                cache,
                spec,
                ylmcl_download::DownloadOptions {
                    cancel: Some(cancel.clone()),
                    cooldown_wait_limit,
                    defer_initial_cooldown: !matches!(kind, EarlyKind::Metadata)
                        && self.config.between_files_delay.is_none(),
                    asset_objects: matches!(kind, EarlyKind::Asset)
                        .then(|| self.config.asset_object_sources.clone()),
                    ..Default::default()
                },
                self.config.cache_lock_timeout,
                self.config.keep_resumable_parts,
            )
            .await
            .map_err(|e| match e {
                DownloadError::Cancelled { .. } => OrchestratorError::Cancelled,
                other => other.into(),
            })?;
        Ok(Fetched {
            input: StagingInput::Cache(blob),
            downloaded_bytes: source.as_ref().map_or(0, |r| r.network_bytes),
            source,
        })
    }

    pub(crate) fn start_cache_preparation(
        &self,
        plan: &InstallPlan,
        cache: &CacheUse,
        options: &InstallOptions,
        during_loader: bool,
    ) -> Option<CachePreparation> {
        let limit = self.preparation_window();
        if limit == 0 {
            return None;
        }
        let mut seen = HashSet::new();
        let mut specs = Vec::new();
        let files = std::iter::once(&plan.client)
            .chain(plan.libraries.iter())
            .chain(plan.natives.iter().map(|native| &native.archive))
            .chain(plan.logging.iter().map(|logging| &logging.file));
        // Only critical metadata on the same origin competes for its adaptive
        // budget. The global preparation window already leaves one lane.
        let mut metadata_origins: HashSet<_> = files
            .clone()
            .chain(plan.asset_index.iter().map(|i| &i.file))
            .filter_map(|file| match &file.checksum {
                ChecksumRef::MavenSidecarSha1 { sidecar_url } => reqwest::Url::parse(sidecar_url)
                    .ok()
                    .map(|url| url.origin().ascii_serialization()),
                _ => None,
            })
            .collect();
        // A known index can be fetched while independent sidecar hashes are
        // resolved. The normal index consumer still verifies and parses it.
        let index = plan
            .asset_index
            .as_ref()
            .filter(|_| !metadata_origins.is_empty())
            .map(|i| &i.file);
        // Even with no Maven sidecars, the index still unlocks every object.
        // Do not fill its live origin budget before the transaction opens.
        if let Some(index) = &plan.asset_index {
            let sources = index
                .file
                .sources
                .iter()
                .map(|s| s.url.clone())
                .collect::<Vec<_>>();
            metadata_origins.extend(
                ylmcl_download::expand_sources(
                    &sources,
                    self.config.download.source_mode,
                    matches!(index.file.checksum, ChecksumRef::Sha1 { .. }),
                )
                .iter()
                .filter_map(|s| {
                    reqwest::Url::parse(s)
                        .ok()
                        .map(|url| url.origin().ascii_serialization())
                }),
            );
        }
        let mut reserved = HashMap::<String, usize>::new();

        for file in index.into_iter().chain(files) {
            if specs.len() == limit {
                break;
            }
            let ChecksumRef::Sha1 { hex } = &file.checksum else {
                continue;
            };
            // This is an optimization choice, never a validity verdict. The
            // inventory still verifies existing files through its normal owner.
            if file.path(&plan.layout).is_file() || !seen.insert(hex.to_ascii_lowercase()) {
                continue;
            }

            if self.planned_donor(file, plan).is_some() {
                continue;
            }
            let spec = ylmcl_download::DownloadSpec::new(
                file.sources.iter().map(|source| source.url.clone()),
                hex.clone(),
                file.size,
            );
            let mut hold = false;
            if !metadata_origins.is_empty() && file.role != FileRole::AssetIndex {
                if let Some((origin, spare)) =
                    self.download
                        .prefetch_headroom(&spec, &metadata_origins, during_loader)
                {
                    let slots = reserved.entry(origin).or_default();
                    if *slots >= spare {
                        hold = true;
                    } else {
                        *slots += 1;
                    }
                }
            }
            specs.push((spec, hold));
        }
        if specs.is_empty() {
            return None;
        }
        let total = specs.len();
        // A deferred artifact is neither ready nor failed, but its
        // speculative worker is finished. Report these facts independently.
        let progress = Arc::new(std::sync::Mutex::new((0usize, 0usize, 0usize)));
        let stop = options.cancel.child();
        let mut preparation = CachePreparation::new(stop);
        self.emit(
            options,
            InstallEvent::CachePreparation {
                available: 0,
                total,
                failed: 0,
                settled: false,
            },
        );
        let index_hash = plan
            .asset_index
            .as_ref()
            .and_then(|index| match &index.file.checksum {
                ChecksumRef::Sha1 { hex } => Some(hex),
                _ => None,
            });
        for (spec, hold) in specs {
            // Even an equal-hash artifact can be taken to hydrate the index.
            // That direct consumer cannot delegate a cold wait to the file batch.
            let kind =
                if index_hash.is_some_and(|hex| hex.eq_ignore_ascii_case(&spec.checksum.value)) {
                    EarlyKind::Metadata
                } else {
                    EarlyKind::Artifact
                };
            let gate = if matches!(kind, EarlyKind::Artifact) && hold {
                let (start, wait) = oneshot::channel();
                preparation.after_metadata.push(start);
                Some(wait)
            } else {
                None
            };
            let (sender, receiver) = oneshot::channel();
            preparation
                .pending
                .insert(spec.checksum.value.to_ascii_lowercase(), receiver);
            let this = self.clone();
            let cache = cache.clone();
            let mut options = options.clone();
            options.cancel = preparation.work.stop.clone();
            let progress = Arc::clone(&progress);
            preparation.work.tasks.spawn(async move {
                if let Some(wait) = gate {
                    tokio::select! {
                        biased;
                        _ = options.cancel.wait() => return,
                        r = wait => if r.is_err() { return; },
                    }
                }
                let result = this
                    .early_fetch(
                        &cache,
                        &spec,
                        &options.cancel,
                        kind,
                        options.cooldown_wait_limit,
                    )
                    .await;
                let event = {
                    let mut counts = progress.lock().unwrap();
                    let (ready, failed, finished) = &mut *counts;
                    match &result {
                        Ok(_) => *ready += 1,
                        Err(OrchestratorError::Download(DownloadError::InitialCooldown {
                            ..
                        })) => {}
                        Err(_) => *failed += 1,
                    }
                    *finished += 1;
                    InstallEvent::CachePreparation {
                        available: *ready,
                        total,
                        failed: *failed,
                        settled: *finished == total,
                    }
                };
                this.emit(&options, event);
                let _ = sender.send(result);
            });
        }
        Some(preparation)
    }
}

#[cfg(test)]
mod inventory_tests {
    use super::*;
    use sha1::Digest;

    #[tokio::test]
    async fn dropped_preparation_does_not_unpin_cache_before_workers_finish() {
        let cache = tempfile::tempdir().unwrap();
        let stop = CancelToken::default();
        let lease = ylmcl_download::hold_cache_use(cache.path(), &stop)
            .await
            .unwrap();
        let mut prep = CachePreparation::new(stop.clone());
        let blob = cache
            .path()
            .join(format!("{}.blob", ylmcl_storage::sha1_hex(b"cache")));
        std::fs::write(&blob, b"cache").unwrap();
        let (started, running) = oneshot::channel();
        let (cancelled, cancellation) = oneshot::channel();
        let (allow_exit, exit) = oneshot::channel();
        prep.work.tasks.spawn(async move {
            let _lease = lease;
            started.send(()).unwrap();
            stop.wait().await;
            cancelled.send(()).unwrap();
            // Stand in for a cache write or cleanup still being awaited.
            exit.await.unwrap();
        });
        running.await.unwrap();
        // Exercise dropping outside Tokio too, without letting the
        // current-thread executor poll the worker before checking the lease.
        std::thread::spawn(move || drop(prep)).join().unwrap();

        // On a current-thread executor the worker cannot have polled since
        // the drop, even if its caller requested cancellation.
        let lease_path = cache.path().join(".ylmcl").join("use.lease");
        assert!(
            ylmcl_storage::FileLease::try_acquire(&lease_path, false)
                .unwrap()
                .is_none(),
            "the cache became collectible while a worker was still alive"
        );
        tokio::time::timeout(Duration::from_secs(3), cancellation)
            .await
            .unwrap()
            .unwrap();
        let policy = CacheGcPolicy {
            max_idle: Duration::MAX,
            max_bytes: 0,
        };
        let sweep = async || {
            ylmcl_download::gc_download_cache(
                cache.path(),
                &policy,
                &HashSet::new(),
                std::time::SystemTime::now(),
            )
            .await
            .unwrap()
        };
        assert!(sweep().await.skipped_in_use);
        assert!(blob.is_file());
        allow_exit.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            while sweep().await.skipped_in_use {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(!blob.exists());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn verification_hands_off_an_inflight_cache_only_request_without_waiting_for_its_body() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let cache = tempfile::tempdir().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (arrived, verification_gate) = std::sync::mpsc::channel();
        let (release, body_gate) = oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = [0; 1024];
            assert!(socket.read(&mut bytes).await.unwrap() > 0);
            arrived.send(()).unwrap();
            body_gate.await.unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbody")
                .await
                .unwrap();
        });
        let m = DownloadManager::new(Default::default()).unwrap();
        let orch = InstallOrchestrator::new(
            m,
            Arc::new(HttpSidecarResolver::new(Duration::from_secs(5)).unwrap()),
            OrchestratorConfig {
                asset_base_url: Some(format!("http://{addr}")),
                prefetch_concurrency: 1,
                ..Default::default()
            },
        );
        let mut prep = None;
        let sha = ylmcl_storage::sha1_hex(b"body");
        let asset = ylmcl_core::AssetObject {
            sha1: sha1::Sha1::digest(b"body").into(),
            size: Some(4),
            virtual_path: "one".into(),
        };
        let later = ylmcl_core::AssetObject {
            sha1: [1; 20],
            size: Some(4),
            virtual_path: "two".into(),
        };
        let lease = ylmcl_download::hold_cache_use(cache.path(), &CancelToken::default())
            .await
            .unwrap();
        orch.during_verification(
            &lease,
            &mut prep,
            &Default::default(),
            vec![asset, later],
            move || {
                verification_gate
                    .recv_timeout(Duration::from_secs(3))
                    .expect("request did not start during disk verification");
                Ok(())
            },
        )
        .await
        .unwrap();
        let mut prep = prep.unwrap();
        assert_eq!(prep.inventory_objects.len(), 1);
        let receive = prep.inventory_objects.remove(&sha).unwrap();
        release.send(()).unwrap();
        let fetched = receive.await.unwrap().unwrap();
        assert_eq!(fetched.downloaded_bytes, 4);
        assert_eq!(
            tokio::fs::read(fetched.input.path()).await.unwrap(),
            b"body"
        );
        server.await.unwrap();
        assert_eq!(prep.settle().await, 0);
    }
}
