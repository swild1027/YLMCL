//! Cache-only work that can overlap Forge and NeoForge. Do not stage
//! anything into a game directory before the normal inventory and commit.
use super::*;

impl InstallOrchestrator {
    /// Start the same verified, bounded futures used by normal staging. No
    /// processor output or game file is published during loader execution.
    pub async fn prepare_during_loader(
        &self,
        plan: &InstallPlan,
        cancel: &CancelToken,
    ) -> Result<Option<CachePreparation>, OrchestratorError> {
        self.prepare_loader_observed(plan, cancel, &HashSet::new(), |_| {})
            .await
    }

    /// One shared, bounded window, even while the index reader is expanding
    /// asset names. The loader owns the client and its own tool downloads.
    /// Do not turn speculative cache fills into a second network attempt.
    pub async fn prepare_loader_observed(
        &self,
        plan: &InstallPlan,
        cancel: &CancelToken,
        supplied: &HashSet<String>,
        observer: impl Fn(LoaderCacheProgress) + Send + Sync + 'static,
    ) -> Result<Option<CachePreparation>, OrchestratorError> {
        let limit = self.preparation_window();
        if limit == 0 {
            return Ok(None);
        }
        let dir = self
            .config
            .download_cache
            .clone()
            .unwrap_or_else(|| plan.layout.root_game_dir.join(".ylmcl-download-cache"));
        let cache = ylmcl_download::hold_cache_use(&dir, cancel).await?;
        let index = plan
            .asset_index
            .as_ref()
            .filter(|i| !i.file.path(&plan.layout).is_file())
            .and_then(|i| match &i.file.checksum {
                ChecksumRef::Sha1 { hex } if !hex.is_empty() => Some(DownloadSpec::new(
                    i.file.sources.iter().map(|s| s.url.clone()),
                    hex.clone(),
                    i.file.size,
                )),
                _ => None,
            });
        // Sidecar-only plans need the existing per-origin reservation and
        // deferred-start gates, including the single-lane metadata case.
        if index.is_none() && supplied.is_empty() {
            let options = InstallOptions {
                cancel: cancel.clone(),
                ..Default::default()
            };
            return Ok(self.start_cache_preparation(plan, &cache, &options, true));
        }
        let mut artifacts = self.independent_artifacts(plan, supplied, index.as_ref());
        if artifacts.is_empty() && index.is_none() {
            return Ok(None);
        }
        let shared = Arc::new(std::sync::Mutex::new(Some(Pending::new())));
        let stop = cancel.child();
        let mut early = CachePreparation::new(stop.clone());
        early.discovery = Some(shared.clone());
        let cohort = LoaderWindow {
            slots: Arc::new(tokio::sync::Semaphore::new(limit)),
            observer: Arc::new(observer),
        };
        if let Some(spec) = index {
            let (tx, rx) = oneshot::channel();
            early
                .pending
                .insert(spec.checksum.value.to_ascii_lowercase(), rx);
            let (this, cache, stop, shared, cohort) = (
                self.clone(),
                cache.clone(),
                stop.clone(),
                shared.clone(),
                cohort.clone(),
            );
            let plan = plan.clone();
            // Reserve the index before spawning. Neither a cold library nor
            // a single adaptive origin can take this slot from it.
            let index_slot = cohort
                .slots
                .clone()
                .try_acquire_owned()
                .expect("non-empty loader window");
            early.work.tasks.spawn(async move {
                cohort.report(FileRole::AssetIndex, 0, 1, false);
                let result = this
                    .early_fetch(&cache, &spec, &stop, EarlyKind::Metadata, None)
                    .await;
                let blob = result.as_ref().ok().and_then(|v| match &v.input {
                    StagingInput::Cache(b) => Some(b.clone()),
                    _ => None,
                });
                let _ = tx.send(result);
                drop(index_slot);
                if stop.is_cancelled() {
                    return;
                }
                cohort.report(FileRole::AssetIndex, usize::from(blob.is_some()), 1, true);
                let Some(blob) = blob else { return };
                if shared.lock().unwrap().is_none() {
                    return;
                }
                let Some((eligible, asset_root)) =
                    Self::loader_objects(plan, blob.path(), &spec.checksum.value).await
                else {
                    return;
                };
                let total = eligible.len();
                this.fill_object_window(
                    eligible.into_iter(),
                    |a| !asset_root.join(a.relative_path()).is_file(),
                    ObjectWindow {
                        cache,
                        stop,
                        shared,
                        limit,
                        wait_limit: None,
                    },
                    Some((cohort, total)),
                )
                .await;
            });
        }
        if !artifacts.is_empty() {
            // Front-load the tail, then keep taking the next dependency as
            // each request settles. The same cache receivers move to staging.
            artifacts.sort_by_key(|f| std::cmp::Reverse(f.size.unwrap_or_default()));
            let this = self.clone();
            early.work.tasks.spawn(async move {
                let total = artifacts.len();
                this.fill_window(
                    artifacts.into_iter(),
                    ObjectWindow {
                        cache,
                        stop,
                        shared,
                        limit,
                        wait_limit: None,
                    },
                    EarlyKind::Artifact,
                    Some((cohort, total)),
                )
                .await;
            });
        }
        Ok(Some(early))
    }

    fn independent_artifacts(
        &self,
        plan: &InstallPlan,
        supplied: &HashSet<String>,
        index: Option<&DownloadSpec>,
    ) -> Vec<DownloadSpec> {
        let mut blocked = supplied.clone();
        if let Some(spec) = index {
            blocked.insert(spec.checksum.value.to_ascii_lowercase());
        }
        let mut artifacts = Vec::new();
        let files = plan
            .libraries
            .iter()
            .chain(plan.natives.iter().map(|n| &n.archive))
            .chain(plan.logging.iter().map(|l| &l.file));
        let origins: HashSet<_> = files
            .clone()
            .chain(std::iter::once(&plan.client))
            .filter_map(|f| match &f.checksum {
                ChecksumRef::MavenSidecarSha1 { sidecar_url } => reqwest::Url::parse(sidecar_url)
                    .ok()
                    .map(|url| url.origin().ascii_serialization()),
                _ => None,
            })
            .collect();
        for file in files {
            let ChecksumRef::Sha1 { hex } = &file.checksum else {
                continue;
            };
            let hash = hex.to_ascii_lowercase();
            if file.sources.is_empty()
                || blocked.contains(&hash)
                || file.path(&plan.layout).is_file()
                || self.planned_donor(file, plan).is_some()
            {
                continue;
            }
            let spec = DownloadSpec::new(
                file.sources.iter().map(|s| s.url.clone()),
                hex.clone(),
                file.size,
            );
            // Don't occupy a connection needed for an unresolved checksum.
            if !origins.is_empty()
                && self
                    .download
                    .prefetch_headroom(&spec, &origins, true)
                    .is_some()
            {
                continue;
            }
            blocked.insert(hash);
            artifacts.push(spec);
        }

        artifacts
    }
    /// Consume the verified index a second time on the real installation path.
    /// This speculative reader never supplies a publication or trust decision.
    async fn loader_objects(
        mut plan: InstallPlan,
        path: &Path,
        expected: &str,
    ) -> Option<(Vec<ylmcl_core::AssetObject>, PathBuf)> {
        use tokio::io::AsyncReadExt;
        let Ok(file) = tokio::fs::File::open(path).await else {
            return None;
        };
        let mut bytes = Vec::new();
        if file
            .take((16 << 20) + 1)
            .read_to_end(&mut bytes)
            .await
            .is_err()
            || bytes.len() > 16 << 20
            || !ylmcl_storage::sha1_hex(&bytes).eq_ignore_ascii_case(expected)
            || apply_asset_index_bytes(&mut plan, &bytes).is_err()
            || Self::validate_asset_paths(&plan).is_err()
        {
            return None;
        }
        drop(bytes);
        let mut seen = HashSet::new();
        let mut eligible = plan.assets.objects;
        eligible.retain(|a| seen.insert(a.sha1));
        Some((eligible, plan.layout.assets_dir))
    }
}
