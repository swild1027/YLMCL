use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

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
}

impl CacheUse {
    fn root(&self) -> &Path {
        &self.0.root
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
pub async fn hold_cache_use(
    cache: &Path,
    cancel: &CancelToken,
) -> Result<CacheUse, DownloadError> {
    let path = cache_use_lease_path(cache);
    loop {
        if cancel.is_cancelled() {
            return Err(DownloadError::Cancelled {
                url: "cache".into(),
            });
        }
        if let Some(lease) = FileLease::try_acquire_async(&path, true)
            .await
            .map_err(|source| StorageError::Io {
                op: "lock_cache_use",
                path: cache.to_path_buf(),
                source,
            })?
        {
            return Ok(CacheUse(Arc::new(CacheUseInner {
                root: cache.to_owned(),
                _lease: lease,
            })));
        }
        tokio::select! {
            _ = cancel.wait() => return Err(DownloadError::Cancelled { url: "cache".into() }),
            _ = tokio::time::sleep(Duration::from_millis(25)) => {}
        }
    }
}

impl DownloadManager {
    /// Reuse a verified artifact and publish an independently writable copy.
    pub async fn copy_cached(
        &self,
        cache: &Path,
        spec: &DownloadSpec,
        destination: &Path,
        options: DownloadOptions,
        lock_timeout: Duration,
        keep_resumable_parts: bool,
    ) -> Result<(), DownloadError> {
        let abort = self.abort_handle();
        let cancel = options.cancel.clone().unwrap_or_default();
        let cache = hold_cache_use(cache, &cancel).await?;
        let (blob, _) = self
            .cache_artifact(&cache, spec, options, lock_timeout, keep_resumable_parts)
            .await?;
        let mut source = tokio::fs::File::open(blob.path())
            .await
            .map_err(|source| StorageError::Io {
                op: "read_cache_blob",
                path: blob.path().to_owned(),
                source,
            })?;
        let integrity = Integrity::sha1(blob.path().file_stem().unwrap().to_string_lossy(), spec.size)?;
        let mut copy = AtomicFile::create(destination, integrity).await?;
        tokio::select! {
            biased;
            _ = abort.wait() => return Err(DownloadError::CircuitOpen { url: "cache".into() }),
            _ = cancel.wait() => return Err(DownloadError::Cancelled { url: "cache".into() }),
            result = copy.copy_from(&mut source) => result?,
        };
        if !cancel.ready().await {
            return Err(DownloadError::Cancelled {
                url: "cache".into(),
            });
        }
        Ok(copy.commit().await?)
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
            .fill_cache(cache.root(), spec, options, lock_timeout, keep_resumable_parts)
            .await?;
        Ok((CachedArtifact { path, _cache: cache.clone() }, report))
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
        if blob.is_file() {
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
                    if (spec.size == Some(expected) && actual != expected) || actual > expected {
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
        match self.download(spec, &blob, options).await {
            Ok(report) => Ok((blob, Some(report))),
            Err(error) => {
                if !keep_resumable_parts {
                    discard_parts(&blob).await;
                }
                Err(error)
            }
        }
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
        let incoming = cache.join(format!("{key}.fetch"));
        let report = match self.download(spec, &incoming, options).await {
            Ok(report) => report,
            Err(error) => {
                if !keep_resumable_parts {
                    discard_parts(&incoming).await;
                }
                return Err(error);
            }
        };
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
        if verified_hashes(&blob, &FileHash::sha1(sha), spec.size, None)
            .await
            .is_none()
        {
            // Download verified the size and both identities, then synced and
            // published this immutable file under our recipe claim. Renaming
            // it within this directory needs no second read, copy or sync.
            ylmcl_storage::atomic::atomic_replace(&incoming, &blob).await?;
        }
        let bytes = serde_json::to_vec(sha).expect("string serialization");
        let mut mapping = AtomicFile::create(&alias, Integrity::None).await?;
        mapping.write_all(&bytes).await?;
        mapping.commit().await?;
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
    if !matches!(tokio::fs::metadata(path).await, Ok(metadata) if size.is_none_or(|size| metadata.len() == size) && maximum.is_none_or(|limit| metadata.len() <= limit))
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
