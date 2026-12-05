//! A bounded set of known artifacts can fetch during asset-index resolution.
//! The same futures are consumed by normal staging, so no file gains a second
//! attempt budget. Workers only write the cache and always settle before commit.
use super::*;
use tokio::sync::oneshot;

type Pending = HashMap<String, oneshot::Receiver<Result<Fetched, OrchestratorError>>>;
type Discovery = Arc<std::sync::Mutex<Option<Pending>>>;

struct ObjectWindow {
    cache: PathBuf,
    stop: CancelToken,
    shared: Discovery,
    limit: usize,
    wait_limit: Option<Duration>,
}

pub struct CachePreparation {
    /// Freeze new admissions at handoff without waiting for in-flight bodies.
    discovery: Option<Discovery>,
    // An early worker may finish before the main transaction pins the cache.
    lease: Option<ylmcl_storage::FileLease>,
    pending: HashMap<String, oneshot::Receiver<Result<Fetched, OrchestratorError>>>,
    inventory_objects: Pending,
    workers: JoinSet<()>,
    stop: CancelToken,
}
impl CachePreparation {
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
        self.stop.cancel();
        while self.workers.join_next().await.is_some() {}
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
    /// Start the same verified, bounded futures used by normal staging. No
    /// processor output or game file is published during loader execution.
    pub async fn prepare_during_loader(
        &self,
        plan: &InstallPlan,
        cancel: &CancelToken,
    ) -> Result<Option<CachePreparation>, OrchestratorError> {
        if self.config.prefetch_concurrency == 0 || self.config.between_files_delay.is_some() {
            return Ok(None);
        }
        let cache = self
            .config
            .download_cache
            .clone()
            .unwrap_or_else(|| plan.layout.root_game_dir.join(".ylmcl-download-cache"));
        let lease = ylmcl_download::hold_cache_use(&cache, cancel).await?;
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
                let limit = self
                    .config
                    .max_concurrency
                    .saturating_sub(1)
                    .min(self.config.prefetch_concurrency);
                if limit == 0 {
                    return Ok(None);
                }
                let spec = DownloadSpec::new(
                    index.file.sources.iter().map(|s| s.url.clone()),
                    hex.clone(),
                    index.file.size,
                );
                let (tx, rx) = oneshot::channel();
                let mut pending = Pending::new();
                pending.insert(hex.to_ascii_lowercase(), rx);
                let shared = Arc::new(std::sync::Mutex::new(Some(Pending::new())));
                let stop = cancel.child();
                let mut early = CachePreparation {
                    lease: Some(lease),
                    pending,
                    discovery: Some(shared.clone()),
                    inventory_objects: Pending::new(),
                    workers: JoinSet::new(),
                    stop: stop.clone(),
                };
                let this = self.clone();
                let mut plan = plan.clone();
                early.workers.spawn(async move {
                    let result = this.early_fetch(&cache, &spec, &stop, false, None).await;
                    let blob = result.as_ref().ok().map(|r| r.blob.clone());
                    let _ = tx.send(result);
                    let Some(blob) = blob else {
                        return;
                    };
                    if stop.is_cancelled() || shared.lock().unwrap().is_none() {
                        return;
                    }
                    use tokio::io::AsyncReadExt;
                    let Ok(file) = tokio::fs::File::open(blob).await else {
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
                    let Ok(value) = serde_json::from_slice(&bytes) else {
                        return;
                    };
                    if this.hydrate_assets(&mut plan, &value).is_err() {
                        return;
                    }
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
        let mut early = self.start_cache_preparation(plan, &cache, &options);
        if let Some(preparation) = &mut early {
            preparation.lease = Some(lease);
        }
        Ok(early)
    }

    /// Overlap read-only verification with bounded, cache-only acquisitions.
    /// Handoff closes admissions without cancelling already-started transfers.
    pub(super) async fn during_verification<T: Send + 'static>(
        &self,
        cache: &Path,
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
            let prep = preparation.get_or_insert_with(|| CachePreparation {
                lease: None,
                pending: Pending::new(),
                discovery: None,
                inventory_objects: Pending::new(),
                workers: JoinSet::new(),
                stop: options.cancel.child(),
            });
            if prep.lease.is_none() {
                prep.lease = Some(ylmcl_download::hold_cache_use(cache, &options.cancel).await?);
            }
            let cache = cache.to_owned();
            let stop = prep.stop.clone();
            let owner = self.clone();
            let shared = shared.clone();
            let wait_limit = options.cooldown_wait_limit;
            let known: HashSet<_> = prep.pending.keys().cloned().collect();
            prep.workers.spawn(async move {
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
                    .early_fetch(&cache, &spec, &stop, true, wait_limit)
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
        cache: &Path,
        spec: &DownloadSpec,
        cancel: &CancelToken,
        asset_object: bool,
        cooldown_wait_limit: Option<Duration>,
    ) -> Result<Fetched, OrchestratorError> {
        let (blob, source) = self
            .download
            .cache_artifact(
                cache,
                spec,
                ylmcl_download::DownloadOptions {
                    cancel: Some(cancel.clone()),
                    cooldown_wait_limit,
                    asset_objects: asset_object.then(|| self.config.asset_object_sources.clone()),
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
            blob,
            downloaded_bytes: source.as_ref().map_or(0, |r| r.network_bytes),
            source,
        })
    }

    pub(crate) fn start_cache_preparation(
        &self,
        plan: &InstallPlan,
        cache: &Path,
        options: &InstallOptions,
    ) -> Option<CachePreparation> {
        if self.config.prefetch_concurrency == 0 || self.config.between_files_delay.is_some() {
            return None;
        }
        let mut seen = HashSet::new();
        let mut specs = Vec::new();
        let limit = self
            .config
            .prefetch_concurrency
            .min(self.config.max_concurrency)
            .max(1);
        for file in std::iter::once(&plan.client)
            .chain(plan.libraries.iter())
            .chain(plan.natives.iter().map(|native| &native.archive))
            .chain(plan.logging.iter().map(|logging| &logging.file))
        {
            let ChecksumRef::Sha1 { hex } = &file.checksum else {
                continue;
            };
            // This is an optimization choice, never a validity verdict. The
            // inventory still verifies existing files through its normal owner.
            if file.path(&plan.layout).is_file() || !seen.insert(hex.to_ascii_lowercase()) {
                continue;
            }
            specs.push(ylmcl_download::DownloadSpec::new(
                file.sources.iter().map(|source| source.url.clone()),
                hex.clone(),
                file.size,
            ));
            if specs.len() == limit {
                break;
            }
        }
        if specs.is_empty() {
            return None;
        }
        let total = specs.len();
        let available = Arc::new(AtomicU64::new(0));
        let failed = Arc::new(AtomicU64::new(0));
        let stop = options.cancel.child();
        let mut preparation = CachePreparation {
            lease: None,
            discovery: None,
            pending: HashMap::new(),
            inventory_objects: Pending::new(),
            workers: JoinSet::new(),
            stop,
        };
        self.emit(
            options,
            InstallEvent::CachePreparation {
                available: 0,
                total,
                failed: 0,
                settled: false,
            },
        );
        for spec in specs {
            let (sender, receiver) = oneshot::channel();
            preparation
                .pending
                .insert(spec.checksum.value.to_ascii_lowercase(), receiver);
            let this = self.clone();
            let cache = cache.to_path_buf();
            let mut options = options.clone();
            options.cancel = preparation.stop.clone();
            let available = Arc::clone(&available);
            let failed = Arc::clone(&failed);
            preparation.workers.spawn(async move {
                let result = async {
                    let _lease = ylmcl_download::hold_cache_use(&cache, &options.cancel).await?;
                    let (blob, report) = this
                        .download
                        .cache_artifact(
                            &cache,
                            &spec,
                            ylmcl_download::DownloadOptions {
                                cancel: Some(options.cancel.clone()),
                                ..Default::default()
                            },
                            this.config.cache_lock_timeout,
                            this.config.keep_resumable_parts,
                        )
                        .await
                        .map_err(|error| match error {
                            DownloadError::Cancelled { .. } => OrchestratorError::Cancelled,
                            other => other.into(),
                        })?;
                    Ok::<_, OrchestratorError>(Fetched {
                        blob,
                        downloaded_bytes: report.as_ref().map_or(0, |report| report.network_bytes),
                        source: report,
                    })
                }
                .await;
                if result.is_ok() {
                    available.fetch_add(1, Ordering::Relaxed);
                } else {
                    failed.fetch_add(1, Ordering::Relaxed);
                }
                let ready = available.load(Ordering::Relaxed) as usize;
                let failures = failed.load(Ordering::Relaxed) as usize;
                this.emit(
                    &options,
                    InstallEvent::CachePreparation {
                        available: ready,
                        total,
                        failed: failures,
                        settled: ready + failures == total,
                    },
                );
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
        orch.during_verification(
            cache.path(),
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
        assert_eq!(tokio::fs::read(fetched.blob).await.unwrap(), b"body");
        server.await.unwrap();
        assert_eq!(prep.settle().await, 0);
    }
}
