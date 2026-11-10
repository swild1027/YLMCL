use std::path::{Path, PathBuf};
use std::time::Duration;

use ylmcl_storage::atomic::AtomicFile;
use ylmcl_storage::{sha1_file, FileLease, HashAlgorithm, Integrity, StorageError};

use crate::lock::{lock_path, BlobLock, STALE_LOCK};
use crate::{
    part_meta_path, part_path, CancelToken, DownloadError, DownloadManager, DownloadOptions,
    DownloadReport, DownloadSpec,
};

/// Pin the cache while a consumer reads verified blobs. GC takes the same
/// lease exclusively before deleting any entry.
pub async fn hold_cache_use(
    cache: &Path,
    cancel: &CancelToken,
) -> Result<FileLease, DownloadError> {
    let path = cache.join(".ylmcl").join("use.lease");
    loop {
        if cancel.is_cancelled() {
            return Err(DownloadError::Cancelled {
                url: "cache".into(),
            });
        }
        if let Some(lease) =
            FileLease::try_acquire(&path, true).map_err(|source| StorageError::Io {
                op: "lock_cache_use",
                path: cache.to_path_buf(),
                source,
            })?
        {
            return Ok(lease);
        }
        tokio::select! {
            _ = cancel.wait() => return Err(DownloadError::Cancelled { url: "cache".into() }),
            _ = tokio::time::sleep(Duration::from_millis(25)) => {}
        }
    }
}

impl DownloadManager {
    /// Reuse a SHA-1 blob and publish a verified, independently writable copy.
    pub async fn copy_cached_sha1(
        &self,
        cache: &Path,
        spec: &DownloadSpec,
        destination: &Path,
        options: DownloadOptions,
        lock_timeout: Duration,
        keep_resumable_parts: bool,
    ) -> Result<(), DownloadError> {
        let cancel = options.cancel.clone().unwrap_or_default();
        let _lease = hold_cache_use(cache, &cancel).await?;
        let (blob, _) = self
            .cache_sha1(cache, spec, options, lock_timeout, keep_resumable_parts)
            .await?;
        let mut source = tokio::fs::File::open(&blob)
            .await
            .map_err(|source| StorageError::Io {
                op: "read_cache_blob",
                path: blob,
                source,
            })?;
        let integrity = Integrity::sha1(&spec.checksum.value, spec.size)?;
        let mut copy = AtomicFile::create(destination, integrity).await?;
        tokio::select! {
            biased;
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

    /// Read or fill the existing SHA-1 blob cache. The caller keeps the
    /// shared cache-use lease until it has finished reading the returned path.
    pub async fn cache_sha1(
        &self,
        cache: &Path,
        spec: &DownloadSpec,
        options: DownloadOptions,
        lock_timeout: Duration,
        keep_resumable_parts: bool,
    ) -> Result<(PathBuf, Option<DownloadReport>), DownloadError> {
        let checksum = spec.checksum.normalized()?;
        if checksum.algorithm != HashAlgorithm::Sha1 {
            return Err(DownloadError::InvalidConfig {
                reason: "SHA-1 blob cache requires a SHA-1 checksum",
            });
        }
        let sha = &checksum.value;
        let claim = BlobLock::acquire_async(cache, sha, lock_timeout, STALE_LOCK);
        let claim = if let Some(token) = options.cancel.as_ref() {
            tokio::select! {
                biased;
                _ = token.wait() => return Err(DownloadError::Cancelled { url: format!("sha1:{sha}") }),
                result = claim => result,
            }
        } else {
            claim.await
        };
        let _cache_lock = claim.map_err(|source| StorageError::Io {
            op: "acquire_cache_lock",
            path: lock_path(cache, sha),
            source,
        })?;

        let blob = cache.join(format!("{sha}.blob"));
        if blob.is_file() {
            if matches!(sha1_file(&blob).await, Ok(actual) if actual == *sha) {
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
}

async fn discard_parts(blob: &Path) {
    let _ = tokio::fs::remove_file(part_path(blob)).await;
    let _ = tokio::fs::remove_file(part_meta_path(blob)).await;
}
