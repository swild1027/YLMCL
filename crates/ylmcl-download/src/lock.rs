//! Cross-process locks for content-addressed cache entries.
//!
//! Two launchers sharing one download cache must not publish the same blob at
//! the same time, and a cache sweep must not delete a blob another process is
//! still writing. The lock is a `create_new` file: it appears atomically on
//! every supported platform and needs no extra crate.
//!
//! Locks are advisory and self-healing: a lock older than `stale` is treated
//! as debris from a crashed process, so a crash can delay work but never wedge
//! the cache permanently.

use std::fs::{self, OpenOptions};
use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

/// How long a lock may sit untouched before it is considered abandoned.
pub const STALE_LOCK: Duration = Duration::from_secs(30 * 60);

/// Poll interval while waiting for another process to release a lock.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Directory that owns every cache lock file.
pub fn lock_dir(cache: &Path) -> PathBuf {
    cache.join(".ylmcl").join("locks")
}

/// Path of the lock guarding one sha1.
pub fn lock_path(cache: &Path, sha: &str) -> PathBuf {
    lock_dir(cache).join(format!("{sha}.lock"))
}

/// True when a fresh lock says another process owns this sha1.
///
/// A missing file is unlocked; a file older than `stale` is ignored so a
/// crashed process cannot keep an entry alive past the retention window.
pub fn is_locked(cache: &Path, sha: &str, stale: Duration, now: SystemTime) -> bool {
    let path = lock_path(cache, sha);
    let Ok(metadata) = fs::metadata(&path) else {
        return false;
    };
    let modified = metadata.modified().unwrap_or(now);
    now.duration_since(modified)
        .map(|age| age <= stale)
        .unwrap_or(true)
}

/// An exclusive, cross-process claim on one cache entry.
///
/// The lock is released on drop. Dropping cannot fail: if the file is already
/// gone (for example a sweep removed a stale lock) there is nothing to do.
#[derive(Debug)]
pub struct BlobLock {
    path: PathBuf,
}

impl BlobLock {
    /// Wait until this process owns `sha`, or return `TimedOut`.
    ///
    /// `timeout` bounds how long we wait for a live holder; `stale` decides
    /// when an existing file is debris rather than a holder.
    pub fn acquire(
        cache: &Path,
        sha: &str,
        timeout: Duration,
        stale: Duration,
    ) -> Result<Self, Error> {
        let dir = lock_dir(cache);
        fs::create_dir_all(&dir)?;
        let path = lock_path(cache, sha);
        let started = std::time::Instant::now();
        loop {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    let _ = write!(
                        file,
                        "pid={} sha={} started={:?}",
                        std::process::id(),
                        sha,
                        SystemTime::now()
                    );
                    let _ = file.sync_all();
                    return Ok(Self { path });
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    let now = SystemTime::now();
                    if !is_locked(cache, sha, stale, now) {
                        // Stale or unreadable: remove it and retry immediately.
                        let _ = fs::remove_file(&path);
                        continue;
                    }
                    if started.elapsed() >= timeout {
                        return Err(Error::new(
                            ErrorKind::TimedOut,
                            format!("timed out waiting for the cache lock {}", path.display()),
                        ));
                    }
                    sleep(POLL_INTERVAL);
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Async variant of [`Self::acquire`] for callers inside a Tokio task.
    ///
    /// Waiting uses `tokio::time::sleep`, so a blocked launcher yields its
    /// worker instead of parking an OS thread.
    pub async fn acquire_async(
        cache: &Path,
        sha: &str,
        timeout: Duration,
        stale: Duration,
    ) -> Result<Self, Error> {
        let dir = lock_dir(cache);
        fs::create_dir_all(&dir)?;
        let path = lock_path(cache, sha);
        let started = std::time::Instant::now();
        loop {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    let _ = write!(
                        file,
                        "pid={} sha={} started={:?}",
                        std::process::id(),
                        sha,
                        SystemTime::now()
                    );
                    let _ = file.sync_all();
                    return Ok(Self { path });
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    if !is_locked(cache, sha, stale, SystemTime::now()) {
                        let _ = fs::remove_file(&path);
                        continue;
                    }
                    if started.elapsed() >= timeout {
                        return Err(Error::new(
                            ErrorKind::TimedOut,
                            format!("timed out waiting for the cache lock {}", path.display()),
                        ));
                    }
                    tokio::time::sleep(POLL_INTERVAL).await;
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Path of the held lock file.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for BlobLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache_dir() -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
        fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(base).unwrap()
    }

    fn sha() -> String {
        std::iter::repeat_n('a', 40).collect()
    }

    #[test]
    fn a_lock_is_exclusive_and_released_on_drop() {
        let dir = cache_dir();
        let first =
            BlobLock::acquire(dir.path(), &sha(), Duration::from_millis(50), STALE_LOCK).unwrap();
        let error = BlobLock::acquire(dir.path(), &sha(), Duration::from_millis(50), STALE_LOCK)
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        let path = first.path().to_path_buf();
        drop(first);
        assert!(!path.exists(), "dropping the lock must release the file");
        BlobLock::acquire(dir.path(), &sha(), Duration::from_millis(50), STALE_LOCK).unwrap();
    }

    #[test]
    fn a_stale_lock_is_replaced_instead_of_blocking_forever() {
        let dir = cache_dir();
        let path = lock_path(dir.path(), &sha());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"crashed").unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(!is_locked(
            dir.path(),
            &sha(),
            STALE_LOCK,
            SystemTime::now()
        ));
        let lock =
            BlobLock::acquire(dir.path(), &sha(), Duration::from_millis(200), STALE_LOCK).unwrap();
        assert_eq!(lock.path(), path);
    }
}
