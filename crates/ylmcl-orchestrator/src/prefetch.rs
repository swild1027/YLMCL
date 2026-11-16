//! A bounded set of known artifacts can fetch during asset-index resolution.
//! The same futures are consumed by normal staging, so no file gains a second
//! attempt budget. Workers only write the cache and always settle before commit.
use super::*;
use tokio::sync::oneshot;

pub(crate) struct CachePreparation {
    pending: HashMap<String, oneshot::Receiver<Result<Fetched, OrchestratorError>>>,
    workers: JoinSet<()>,
    stop: CancelToken,
}
impl CachePreparation {
    pub(crate) fn take(
        &mut self,
        sha: &Sha1Hex,
    ) -> Option<oneshot::Receiver<Result<Fetched, OrchestratorError>>> {
        self.pending.remove(sha.as_str())
    }
    pub(crate) async fn settle(mut self) {
        self.stop.cancel();
        while self.workers.join_next().await.is_some() {}
    }
}

impl InstallOrchestrator {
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
            pending: HashMap::new(),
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
