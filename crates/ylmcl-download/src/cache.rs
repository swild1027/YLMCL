pub(crate) mod ownership;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, SystemTime};

use ylmcl_storage::atomic::AtomicFile;
use ylmcl_storage::file_hash::FileHashes;
use ylmcl_storage::{
    hash_file, sha1_hex, FileHash, FileLease, HashAlgorithm, Integrity, StorageError,
};

use crate::lock::{lock_path, BlobLock};
use crate::{
    part_meta_path, part_path, CancelToken, DownloadError, DownloadManager, DownloadOptions,
    DownloadReport, DownloadSpec,
};

// Only admission is cancellable. Once polled, the publication future
// can hand its file to a blocking worker which outlives a dropped waiter.
async fn commit_cache_copy(
    abort: &crate::AbortHandle,
    cancel: &CancelToken,
    publish: impl std::future::Future<Output = Result<(), StorageError>>,
) -> Result<(), DownloadError> {
    tokio::select! {
        biased;
        _ = abort.wait() => return Err(DownloadError::CircuitOpen { url: "cache".into() }),
        ready = cancel.ready() => if !ready {
            return Err(DownloadError::Cancelled { url: "cache".into() });
        },
    }
    Ok(publish.await?)
}

pub(crate) fn cache_use_lease_path(cache: &Path) -> PathBuf {
    cache.join(".ylmcl").join("use.lease")
}

/// Recognizes a directory used by the download cache without enumerating it.
pub fn is_download_cache(directory: &Path) -> bool {
    cache_use_lease_path(directory).is_file()
}

/// One shared lease for a whole install or read batch. Cloning the owner
/// neither opens another handle nor takes another kernel lock.
#[derive(Clone, Debug)]
pub struct CacheUse(Arc<CacheUseInner>);

#[derive(Debug)]
struct CacheUseInner {
    root: PathBuf,
    _lease: FileLease,
    access_warning: AtomicBool,
}

impl CacheUse {
    /// Pinned read for a caller with an independent alternative to a cache fill.
    pub async fn verified_blob(&self, key: &str, size: Option<u64>) -> Option<CachedArtifact> {
        let digest = FileHash::sha1(key).normalized().ok()?;
        let path = self.root().join(format!("{}.blob", digest.value));
        verified_hashes(&path, &digest, size, None).await?;
        self.note_verified_hit(digest.value).await;
        Some(CachedArtifact {
            path,
            _cache: self.clone(),
        })
    }

    fn root(&self) -> &Path {
        &self.0.root
    }

    async fn note_verified_hit(&self, key: String) {
        let owner = self.clone();
        let worker = tokio::task::spawn_blocking(move || {
            crate::access::mark(owner.root(), &key, SystemTime::now())
        });
        if let Err(e) = worker.await.map_err(std::io::Error::other).and_then(|r| r) {
            if !self.0.access_warning.swap(true, Ordering::Relaxed) {
                ylmcl_storage::diagnostic!("warning: cannot record download cache use: {e}");
            }
        }
    }
}

/// A verified cache entry pinned against collection, including after handoff.
/// The pin does not prevent external edits; consuming code still checks bytes.
#[derive(Clone, Debug)]
pub struct CachedArtifact {
    path: PathBuf,
    _cache: CacheUse,
}

impl CachedArtifact {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The queued filesystem operation owns the pin, not just the future
    /// waiting for it. Cancelling a waiter does not let collection race the copy.
    pub async fn copy_to(&self, destination: &Path) -> std::io::Result<u64> {
        let artifact = self.clone();
        let destination = destination.to_owned();
        tokio::task::spawn_blocking(move || std::fs::copy(artifact.path(), destination))
            .await
            .map_err(std::io::Error::other)?
    }
}

/// Pin the cache while a consumer reads verified blobs. GC takes the same
/// lease exclusively before deleting any entry.
pub async fn hold_cache_use(cache: &Path, cancel: &CancelToken) -> Result<CacheUse, DownloadError> {
    let path = cache_use_lease_path(cache);
    loop {
        if cancel.is_cancelled() {
            return Err(DownloadError::Cancelled {
                url: "cache".into(),
            });
        }
        let token = cancel.clone();
        let root = cache.to_owned();
        let lock = path.clone();
        if let Some(lease) =
            tokio::task::spawn_blocking(move || token.cache_admission(&root, &lock))
                .await
                .map_err(std::io::Error::other)
                .and_then(|r| r)
                .map_err(|source| StorageError::Io {
                    op: "lock_cache_use",
                    path: cache.to_path_buf(),
                    source,
                })?
        {
            return Ok(CacheUse(Arc::new(CacheUseInner {
                root: cache.to_owned(),
                _lease: lease,
                access_warning: AtomicBool::new(false),
            })));
        }
        tokio::select! {
            _ = cancel.wait() => return Err(DownloadError::Cancelled { url: "cache".into() }),
            _ = tokio::time::sleep(Duration::from_millis(25)) => {}
        }
    }
}

impl DownloadManager {
    /// Attribute a verified read to the consuming task, even when it also
    /// considered an installed donor for this object.
    pub async fn verified_cache_hit(
        &self,
        cache: &CacheUse,
        key: &str,
        size: Option<u64>,
    ) -> Option<CachedArtifact> {
        let hit = cache.verified_blob(key, size).await?;
        self.cache_hits
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Some(hit)
    }

    /// Reuse a verified artifact and publish an independently writable copy.
    pub async fn copy_cached(
        &self,
        cache: &Path,
        spec: &DownloadSpec,
        destination: &Path,
        mut options: DownloadOptions,
        lock_timeout: Duration,
        keep_resumable_parts: bool,
    ) -> Result<(), DownloadError> {
        let cancel = options.cancel.clone().unwrap_or_default();
        let cache = hold_cache_use(cache, &cancel).await?;
        let expected = spec.checksum.normalized()?;
        if expected.algorithm == HashAlgorithm::Sha1
            && self
                .try_copy_canonical_hit(
                    &cache,
                    &expected.value,
                    spec,
                    destination,
                    &options,
                    &cancel,
                )
                .await?
        {
            return Ok(());
        }
        if expected.can_identify_installed_material() {
            if self
                .installed_copy(
                    &options.installed_artifacts,
                    &expected,
                    crate::materials::Assembly {
                        sha: &expected.value,
                        size: spec.size,
                        maximum: options.max_bytes,
                        source: "",
                        destination,
                    },
                    &cancel,
                )
                .await?
                .is_some()
            {
                // The recipient is independently writable. An available donor
                // does not by itself justify another long-lived cache copy.
                return Ok(());
            }
            options.installed_artifacts = Default::default();
        }
        let (blob, _) = self
            .cache_artifact(&cache, spec, options, lock_timeout, keep_resumable_parts)
            .await?;
        let source =
            tokio::fs::File::open(blob.path())
                .await
                .map_err(|source| StorageError::Io {
                    op: "read_cache_blob",
                    path: blob.path().to_owned(),
                    source,
                })?;
        let integrity = Integrity::sha1(
            blob.path().file_stem().unwrap().to_string_lossy(),
            spec.size,
        )?;
        self.publish_cache_copy(source, destination, integrity, &cancel)
            .await
    }

    async fn publish_cache_copy(
        &self,
        mut source: tokio::fs::File,
        destination: &Path,
        integrity: Integrity,
        cancel: &CancelToken,
    ) -> Result<(), DownloadError> {
        let abort = self.abort_handle();
        #[cfg(windows)]
        if let Some(expected) = integrity
            .expected_sha1()
            .filter(|sha| sha.size().is_some_and(|n| n >= 1024 * 1024))
            .cloned()
        {
            let path = destination.to_owned();
            let file = source.into_std().await;
            let (file, cloned) = tokio::task::spawn_blocking(move || {
                let staged = ylmcl_storage::try_verified_clone(&file, &path, &expected);
                (file, staged)
            })
            .await
            .map_err(|e| StorageError::Io {
                op: "prepare_cache_clone",
                path: destination.into(),
                source: std::io::Error::other(e),
            })?;
            if let Some(temp) = cloned? {
                return commit_cache_copy(
                    &abort,
                    cancel,
                    ylmcl_storage::atomic::publish_staged(temp, destination),
                )
                .await;
            }
            source = tokio::fs::File::from_std(file);
        }
        let mut copy = AtomicFile::create(destination, integrity).await?;
        tokio::select! {
            biased;
            _ = abort.wait() => return Err(DownloadError::CircuitOpen { url: "cache".into() }),
            _ = cancel.wait() => return Err(DownloadError::Cancelled { url: "cache".into() }),
            result = copy.copy_from(&mut source) => result?,
        };
        commit_cache_copy(&abort, cancel, copy.commit()).await
    }

    /// The private write verifies the same bytes it publishes, so a known
    /// SHA-1 hit needs only one payload read. A miss or bad digest returns
    /// to the normal per-object acquisition path without touching the target.
    async fn try_copy_canonical_hit(
        &self,
        cache: &CacheUse,
        key: &str,
        spec: &DownloadSpec,
        destination: &Path,
        options: &DownloadOptions,
        cancel: &CancelToken,
    ) -> Result<bool, DownloadError> {
        let path = cache.root().join(format!("{key}.blob"));
        let read_error = |source| StorageError::Io {
            op: "read_cache_blob",
            path: path.clone(),
            source,
        };
        let meta = match tokio::fs::symlink_metadata(&path).await {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(read_error(e).into()),
        };
        let size = meta.len();
        if !meta.is_file()
            || !crate::access::ordinary(&meta)
            || spec.size.is_some_and(|n| n != size)
            || options.max_bytes.is_some_and(|n| size > n)
        {
            return Ok(false);
        }
        if !cancel.ready().await {
            return Err(DownloadError::Cancelled {
                url: "cache".into(),
            });
        }
        let source = match tokio::fs::File::open(&path).await {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(read_error(e).into()),
        };
        match self
            .publish_cache_copy(
                source,
                destination,
                Integrity::sha1(key, Some(size))?,
                cancel,
            )
            .await
        {
            Ok(()) => {
                self.cache_hits
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                // Reuse the mtime observation we already made. Most objects in
                // a newly filled cache need no additional filesystem work.
                if !meta
                    .modified()
                    .is_ok_and(|time| crate::access::is_recent(SystemTime::now(), time))
                {
                    cache.note_verified_hit(key.to_owned()).await;
                }
                Ok(true)
            }
            Err(DownloadError::Storage(
                StorageError::SizeMismatch { .. } | StorageError::ChecksumMismatch { .. },
            )) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Publish an already transferred immutable artifact by its local content hash.
    /// This is an address, not evidence that the upstream issued that hash.
    pub async fn admit_local_fingerprint(
        &self,
        cache: &Path,
        source: &Path,
        digest: &str,
        size: u64,
        cancel: &CancelToken,
        lock_timeout: Duration,
    ) -> Result<(), DownloadError> {
        let normalized = FileHash::sha1(digest).normalized()?;
        let digest = normalized.value.as_str();
        let _lease = hold_cache_use(cache, cancel).await?;
        let claim = BlobLock::acquire_async(cache, digest, lock_timeout);
        let _lock = tokio::select! {
            biased;
            _ = cancel.wait() => return Err(DownloadError::Cancelled { url: "local fingerprint".into() }),
            result = claim => result,
        }.map_err(|source| StorageError::Io {
            op: "acquire_cache_lock", path: lock_path(cache, digest), source,
        })?;
        let blob = cache.join(format!("{digest}.blob"));
        if verified_hashes(&blob, &normalized, Some(size), Some(size))
            .await
            .is_some()
        {
            return Ok(());
        }
        let fresh = matches!(std::fs::symlink_metadata(&blob),Err(e) if e.kind()==std::io::ErrorKind::NotFound);
        let mut input = tokio::fs::File::open(source)
            .await
            .map_err(|error| StorageError::Io {
                op: "read_fingerprinted_artifact",
                path: source.to_path_buf(),
                source: error,
            })?;
        let mut writer = AtomicFile::create(&blob, Integrity::sha1(digest, Some(size))?).await?;
        tokio::select! {
            biased;
            _ = cancel.wait() => return Err(DownloadError::Cancelled { url: "local fingerprint".into() }),
            result = writer.copy_from(&mut input) => result?,
        };
        if !cancel.ready().await {
            return Err(DownloadError::Cancelled {
                url: "local fingerprint".into(),
            });
        }
        writer.commit().await?;
        if fresh {
            cancel.remember_new(cache, &blob);
        }
        Ok(())
    }

    /// Verify the declared hash and read or fill the canonical cache. The
    /// result carries the same cache pin as its producer, without re-locking.
    pub async fn cache_artifact(
        &self,
        cache: &CacheUse,
        spec: &DownloadSpec,
        options: DownloadOptions,
        lock_timeout: Duration,
        keep_resumable_parts: bool,
    ) -> Result<(CachedArtifact, Option<DownloadReport>), DownloadError> {
        let (path, report) = self
            .retry_file(options, |opts| {
                self.fill_cache(cache.root(), spec, opts, lock_timeout, keep_resumable_parts)
            })
            .await?;
        if report.is_none() {
            self.cache_hits
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        // A newly filled SHA-1 blob already carries a fresh production time.
        // External recipes may have downloaded to an alias, then reused an
        // older canonical file instead of replacing it.
        if report.is_none() || spec.checksum.algorithm != HashAlgorithm::Sha1 {
            let key = path
                .file_stem()
                .and_then(|s| s.to_str())
                .expect("canonical names are SHA-1");
            cache.note_verified_hit(key.to_owned()).await;
        }
        Ok((
            CachedArtifact {
                path,
                _cache: cache.clone(),
            },
            report,
        ))
    }

    /// Caller holds the per-key claim until this future has completed or
    /// been dropped. An existing non-retainable prefix must stay with its
    /// owner: parking would lose the only safe opportunity to clean it up.
    async fn download_claimed(
        &self,
        spec: &DownloadSpec,
        target: &Path,
        mut options: DownloadOptions,
        keep: bool,
    ) -> Result<DownloadReport, DownloadError> {
        if keep {
            // The caller still holds the per-key claim. A different task
            // cannot have started a new part under this name.
            struct CancelledParts<'a>(&'a Path, Option<CancelToken>);
            impl Drop for CancelledParts<'_> {
                fn drop(&mut self) {
                    if let Some(token) = self.1.as_ref().filter(|t| t.discarded()) {
                        for p in [part_path(self.0), part_meta_path(self.0)] {
                            if let Err(error) = std::fs::remove_file(p) {
                                if error.kind() != std::io::ErrorKind::NotFound {
                                    token.part_cleanup_failed(error);
                                }
                            }
                        }
                    }
                }
            }
            let mut pending = CancelledParts(target, options.cancel.clone());
            let max = options.max_bytes;
            let result = self.download_once(spec, target, options, max, None).await;
            if result.is_ok() || matches!(result, Err(DownloadError::InitialCooldown { .. })) {
                pending.1 = None;
            }
            return result;
        }
        struct Unfinished<'a>(Option<&'a Path>);
        impl Drop for Unfinished<'_> {
            fn drop(&mut self) {
                let Some(target) = self.0 else {
                    return;
                };
                for path in [part_path(target), part_meta_path(target)] {
                    if let Err(e) = std::fs::remove_file(&path) {
                        if e.kind() != std::io::ErrorKind::NotFound {
                            ylmcl_storage::diagnostic!("cannot discard unfinished cache file: {e}");
                        }
                    }
                }
            }
        }

        let mut unfinished = Unfinished(None);
        if options.defer_initial_cooldown
            && (part_path(target).try_exists().unwrap_or(true)
                || part_meta_path(target).try_exists().unwrap_or(true))
        {
            options.defer_initial_cooldown = false;
            unfinished.0 = Some(target);
        }
        let max = options.max_bytes;
        let result = self.download_once(spec, target, options, max, None).await;
        if result.is_ok() {
            unfinished.0 = None;
        } else if unfinished.0.is_none()
            && !matches!(result, Err(DownloadError::InitialCooldown { .. }))
        {
            discard_parts(target).await;
        }
        result
    }

    async fn fill_cache(
        &self,
        cache: &Path,
        spec: &DownloadSpec,
        options: DownloadOptions,
        lock_timeout: Duration,
        keep_resumable_parts: bool,
    ) -> Result<(PathBuf, Option<DownloadReport>), DownloadError> {
        let abort = self.abort_handle();
        if let Some(maximum) = options.max_bytes {
            if spec.size.is_some_and(|size| size > maximum) {
                return Err(StorageError::SizeMismatch {
                    target: cache.into(),
                    expected: maximum,
                    actual: spec.size.unwrap(),
                }
                .into());
            }
        }
        let checksum = spec.checksum.normalized()?;
        if checksum.algorithm != HashAlgorithm::Sha1 {
            return self
                .cache_external(cache, spec, options, lock_timeout, keep_resumable_parts)
                .await;
        }
        let sha = &checksum.value;
        let claim = BlobLock::acquire_async(cache, sha, lock_timeout);
        let claim = if let Some(token) = options.cancel.as_ref() {
            tokio::select! {
                biased;
                _ = abort.wait() => return Err(DownloadError::CircuitOpen { url: format!("sha1:{sha}") }),
                _ = token.wait() => return Err(DownloadError::Cancelled { url: format!("sha1:{sha}") }),
                result = claim => result,
            }
        } else {
            tokio::select! {
                _ = abort.wait() => return Err(DownloadError::CircuitOpen { url: format!("sha1:{sha}") }),
                result = claim => result,
            }
        };
        let _cache_lock = claim.map_err(|source| StorageError::Io {
            op: "acquire_cache_lock",
            path: lock_path(cache, sha),
            source,
        })?;

        let blob = cache.join(format!("{sha}.blob"));
        let mut fresh = false;
        match tokio::fs::symlink_metadata(&blob).await {
            Ok(metadata) if metadata.is_file() && crate::access::ordinary(&metadata) => {
                if matches!(hash_file(&blob, HashAlgorithm::Sha1).await, Ok(actual) if actual.sha1 == *sha)
                {
                    let actual = tokio::fs::metadata(&blob)
                        .await
                        .map_err(|source| StorageError::Io {
                            op: "read_cache_metadata",
                            path: blob.clone(),
                            source,
                        })?
                        .len();
                    for expected in [spec.size, options.max_bytes].into_iter().flatten() {
                        if (spec.size == Some(expected) && actual != expected) || actual > expected
                        {
                            return Err(StorageError::SizeMismatch {
                                target: blob,
                                expected,
                                actual,
                            }
                            .into());
                        }
                    }
                    return Ok((blob, None));
                }
                let _ = tokio::fs::remove_file(&blob).await;
                discard_parts(&blob).await;
            }
            Ok(_) => {
                return Err(StorageError::Io {
                    op: "read_cache_blob",
                    path: blob,
                    source: std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "cache object is not an ordinary file",
                    ),
                }
                .into())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                fresh = true;
            }
            Err(source) => {
                return Err(StorageError::Io {
                    op: "read_cache_blob",
                    path: blob,
                    source,
                }
                .into())
            }
        }
        let token = options.cancel.clone();
        let report = self
            .download_claimed(spec, &blob, options, keep_resumable_parts)
            .await?;
        if let Some(token) = token.filter(|_| fresh) {
            token.remember_new(cache, &blob);
        }
        Ok((blob, Some(report)))
    }

    async fn cache_external(
        &self,
        cache: &Path,
        spec: &DownloadSpec,
        options: DownloadOptions,
        lock_timeout: Duration,
        keep_resumable_parts: bool,
    ) -> Result<(PathBuf, Option<DownloadReport>), DownloadError> {
        let checksum = spec.checksum.normalized()?;
        // Weak external hashes only match files from this exact source recipe.
        // They never authorize a new mirror or piece-level identity.
        let mut identity = format!(
            "{}:{}:{:?}",
            checksum.algorithm.name(),
            checksum.value,
            spec.size
        );
        if matches!(
            checksum.algorithm,
            HashAlgorithm::Md5 | HashAlgorithm::Murmur2
        ) {
            for source in &spec.sources {
                identity.push('\n');
                identity.push_str(source);
            }
        }
        let key = sha1_hex(identity.as_bytes());
        let lock_key = format!("external-{key}");
        let abort = self.abort_handle();
        let cancel = options.cancel.clone().unwrap_or_default();
        let claim = BlobLock::acquire_async(cache, &lock_key, lock_timeout);
        let _claim = tokio::select! {
            biased;
            _ = abort.wait() => return Err(DownloadError::CircuitOpen { url: "cache".into() }),
            _ = cancel.wait() => return Err(DownloadError::Cancelled { url: "cache".into() }),
            result = claim => result.map_err(|source| StorageError::Io {
                op: "acquire_cache_lock", path: lock_path(cache, &lock_key), source,
            })?,
        };
        let alias = cache.join(".ylmcl/aliases").join(format!("{key}.json"));
        if let Ok(bytes) = tokio::fs::read(&alias).await {
            if let Ok(sha) = serde_json::from_slice::<String>(&bytes) {
                if let Ok(hash) = FileHash::sha1(sha).normalized() {
                    let blob = cache.join(format!("{}.blob", hash.value));
                    if verified_hashes(&blob, &checksum, spec.size, options.max_bytes)
                        .await
                        .is_some_and(|actual| actual.sha1 == hash.value)
                    {
                        return Ok((blob, None));
                    }
                }
            }
        }
        let new_alias = matches!(std::fs::symlink_metadata(&alias),Err(e) if e.kind()==std::io::ErrorKind::NotFound);
        let incoming = cache.join(format!("{key}.fetch"));
        let report = self
            .download_claimed(spec, &incoming, options, keep_resumable_parts)
            .await?;
        let sha = &report.sha1;
        let canonical_claim = BlobLock::acquire_async(cache, sha, lock_timeout);
        let _canonical = tokio::select! {
            biased;
            _ = abort.wait() => return Err(DownloadError::CircuitOpen { url: "cache".into() }),
            _ = cancel.wait() => return Err(DownloadError::Cancelled { url: "cache".into() }),
            result = canonical_claim => result.map_err(|source| StorageError::Io {
                op: "acquire_cache_lock", path: lock_path(cache, sha), source,
            })?,
        };
        let blob = cache.join(format!("{sha}.blob"));
        let mut fresh = false;
        match tokio::fs::symlink_metadata(&blob).await {
            Ok(meta) if meta.is_file() && crate::access::ordinary(&meta) => {}
            Ok(_) => {
                return Err(StorageError::Io {
                    op: "read_cache_blob",
                    path: blob,
                    source: std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "cache object is not an ordinary file",
                    ),
                }
                .into())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                fresh = true;
            }
            Err(source) => {
                return Err(StorageError::Io {
                    op: "read_cache_blob",
                    path: blob,
                    source,
                }
                .into())
            }
        }
        if verified_hashes(&blob, &FileHash::sha1(sha), spec.size, None)
            .await
            .is_none()
        {
            // Download verified the size and both identities, then synced and
            // published this immutable file under our recipe claim. Renaming
            // it within this directory needs no second read, copy or sync.
            ylmcl_storage::atomic::atomic_replace(&incoming, &blob).await?;
            if fresh {
                cancel.remember_new(cache, &blob);
            }
        }
        let bytes = serde_json::to_vec(sha).expect("string serialization");
        let mut mapping = AtomicFile::create(&alias, Integrity::None).await?;
        mapping.write_all(&bytes).await?;
        mapping.commit().await?;
        if new_alias {
            cancel.remember_new(cache, &alias);
        }
        let _ = tokio::fs::remove_file(incoming).await;
        Ok((blob, Some(report)))
    }
}

async fn verified_hashes(
    path: &Path,
    checksum: &FileHash,
    size: Option<u64>,
    maximum: Option<u64>,
) -> Option<FileHashes> {
    if !matches!(tokio::fs::symlink_metadata(path).await, Ok(metadata) if
        metadata.is_file() && crate::access::ordinary(&metadata)
            && size.is_none_or(|size| metadata.len() == size)
            && maximum.is_none_or(|limit| metadata.len() <= limit))
    {
        return None;
    }
    hash_file(path, checksum.algorithm)
        .await
        .ok()
        .filter(|actual| actual.value == checksum.value)
}

async fn discard_parts(blob: &Path) {
    let _ = tokio::fs::remove_file(part_path(blob)).await;
    let _ = tokio::fs::remove_file(part_meta_path(blob)).await;
}

#[cfg(test)]
mod publication_tests {
    use super::*;
    use std::{
        future::{poll_fn, Future},
        task::Poll,
    };

    #[test]
    fn cache_commit_observes_cancellation_only_before_dispatch() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        rt.block_on(async {
            for late in [false, true] {
                for circuit in [false, true] {
                    let dir = tempfile::tempdir().unwrap();
                    let target = dir.path().join("file");
                    std::fs::write(&target, "old").unwrap();
                    let stage = tempfile::NamedTempFile::new_in(dir.path())
                        .unwrap()
                        .into_temp_path();
                    std::fs::write(&stage, "new").unwrap();
                    let cancel = CancelToken::default();
                    let abort = crate::AbortHandle::default();
                    let (release, wait) = tokio::sync::oneshot::channel::<()>();
                    let blocker = tokio::task::spawn_blocking(move || {
                        let _ = wait.blocking_recv();
                    });
                    let mut op = Box::pin(commit_cache_copy(
                        &abort,
                        &cancel,
                        ylmcl_storage::atomic::publish_staged(stage, &target),
                    ));
                    if late {
                        assert!(poll_fn(|cx| Poll::Ready(op.as_mut().poll(cx)))
                            .await
                            .is_pending());
                    }
                    if circuit {
                        abort.abort()
                    } else {
                        cancel.cancel()
                    }
                    if late {
                        assert!(poll_fn(|cx| Poll::Ready(op.as_mut().poll(cx)))
                            .await
                            .is_pending());
                    }
                    release.send(()).unwrap();
                    blocker.await.unwrap();
                    match (op.await, late, circuit) {
                        (Ok(()), true, _)
                        | (Err(DownloadError::Cancelled { .. }), false, false)
                        | (Err(DownloadError::CircuitOpen { .. }), false, true) => {}
                        other => panic!("{other:?}"),
                    }
                    assert_eq!(
                        std::fs::read_to_string(target).unwrap(),
                        if late { "new" } else { "old" }
                    );
                    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
                }
            }
        })
    }
}
