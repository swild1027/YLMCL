//! Kernel-owned cache claims. Ownership ends when the lease is dropped.
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use ylmcl_storage::FileLease;

const POLL_INTERVAL: Duration = Duration::from_millis(25);

pub fn lock_path(cache: &Path, key: &str) -> PathBuf {
    cache.join(".ylmcl/locks").join(format!("{key}.lease"))
}

#[derive(Debug)]
pub struct BlobLock {
    _lease: FileLease,
}

impl BlobLock {
    pub fn try_acquire(cache: &Path, key: &str) -> Result<Option<Self>, Error> {
        Ok(FileLease::try_acquire(&lock_path(cache, key), false)?
            .map(|lease| Self { _lease: lease }))
    }

    pub async fn acquire_async(cache: &Path, key: &str, timeout: Duration) -> Result<Self, Error> {
        let start = Instant::now();
        loop {
            if let Some(lease) = FileLease::try_acquire_async(&lock_path(cache, key), false).await?
            {
                return Ok(Self { _lease: lease });
            }
            if start.elapsed() >= timeout {
                return Err(Error::new(ErrorKind::TimedOut, "cache entry is in use"));
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_live_holder_is_exclusive_and_release_reopens_the_same_lease() {
        let dir = tempfile::tempdir().unwrap();
        let key = "a".repeat(40);
        let first = BlobLock::acquire_async(dir.path(), &key, Duration::ZERO)
            .await
            .unwrap();
        let path = lock_path(dir.path(), &key);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        let error = BlobLock::acquire_async(dir.path(), &key, Duration::from_millis(30))
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        drop(first);
        assert!(path.exists());
        BlobLock::acquire_async(dir.path(), &key, Duration::ZERO)
            .await
            .unwrap();
    }
}
