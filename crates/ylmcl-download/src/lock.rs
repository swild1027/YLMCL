//! Kernel-owned cache claims. A suspended live owner cannot be timed out.
//! The .lease identity stays in place; .lock contains diagnostic owner metadata.
use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ylmcl_storage::FileLease;
pub const STALE_LOCK: Duration = Duration::from_secs(30);
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(25);
pub fn lock_dir(cache: &Path) -> PathBuf {
    cache.join(".ylmcl").join("locks")
}
pub fn lock_path(cache: &Path, sha: &str) -> PathBuf {
    lock_dir(cache).join(format!("{sha}.lock"))
}
fn lease_path(cache: &Path, sha: &str) -> PathBuf {
    lock_dir(cache).join(format!("{sha}.lease"))
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockHolder {
    pub pid: u32,
    pub token: String,
}
pub fn lock_holder(cache: &Path, sha: &str) -> Option<LockHolder> {
    let body = fs::read_to_string(lock_path(cache, sha)).ok()?;
    let pid = body
        .split_whitespace()
        .find_map(|f| f.strip_prefix("pid=")?.parse().ok())?;
    let token = body
        .split_whitespace()
        .find_map(|f| f.strip_prefix("token=").map(str::to_owned))?;
    Some(LockHolder { pid, token })
}
pub fn is_locked(cache: &Path, sha: &str, _stale: Duration, _now: SystemTime) -> bool {
    !matches!(
        FileLease::try_acquire(&lease_path(cache, sha), false),
        Ok(Some(_))
    )
}
#[derive(Debug)]
pub struct BlobLock {
    path: PathBuf,
    token: String,
    _lease: FileLease,
}
impl BlobLock {
    pub fn try_acquire(cache: &Path, sha: &str) -> Result<Option<Self>, Error> {
        let Some(lease) = FileLease::try_acquire(&lease_path(cache, sha), false)? else {
            return Ok(None);
        };
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = lock_path(cache, sha);
        fs::write(&path, format!("pid={} token={token}", std::process::id()))?;
        Ok(Some(Self {
            path,
            token,
            _lease: lease,
        }))
    }
    pub fn acquire(
        cache: &Path,
        sha: &str,
        timeout: Duration,
        _stale: Duration,
    ) -> Result<Self, Error> {
        let start = Instant::now();
        loop {
            if let Some(lock) = Self::try_acquire(cache, sha)? {
                return Ok(lock);
            }
            if start.elapsed() >= timeout {
                return Err(Error::new(ErrorKind::TimedOut, "cache entry is in use"));
            }
            thread::sleep(POLL_INTERVAL);
        }
    }
    pub async fn acquire_async(
        cache: &Path,
        sha: &str,
        timeout: Duration,
        _stale: Duration,
    ) -> Result<Self, Error> {
        let start = Instant::now();
        loop {
            if let Some(lock) = Self::try_acquire(cache, sha)? {
                return Ok(lock);
            }
            if start.elapsed() >= timeout {
                return Err(Error::new(ErrorKind::TimedOut, "cache entry is in use"));
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn token(&self) -> &str {
        &self.token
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

    fn age_lock(path: &Path, age: Duration) {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - age)
            .unwrap();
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
        age_lock(&path, Duration::from_secs(3600));
        assert!(!is_locked(
            dir.path(),
            &sha(),
            STALE_LOCK,
            SystemTime::now()
        ));
        let lock =
            BlobLock::acquire(dir.path(), &sha(), Duration::from_millis(200), STALE_LOCK).unwrap();
        assert_eq!(lock.path(), path);
        assert_eq!(
            lock_holder(dir.path(), &sha()).map(|holder| holder.token),
            Some(lock.token().to_string())
        );
    }

    #[test]
    fn the_lock_file_names_its_holder() {
        let dir = cache_dir();
        let lock =
            BlobLock::acquire(dir.path(), &sha(), Duration::from_millis(50), STALE_LOCK).unwrap();
        let holder = lock_holder(dir.path(), &sha()).expect("the file names its holder");
        assert_eq!(holder.pid, std::process::id());
        assert_eq!(holder.token, lock.token());
        assert!(lock
            .token()
            .starts_with(&format!("{}-", std::process::id())));
    }

    /// Kernel ownership, not a diagnostic file timestamp, decides liveness.
    /// Even beyond the legacy 400 ms stale window, a second acquirer must
    /// time out even after the file is much older than the window.
    #[test]
    fn a_live_holder_is_never_taken_over_after_a_stale_window() {
        let dir = cache_dir();
        let stale = Duration::from_millis(400);
        let first =
            BlobLock::acquire(dir.path(), &sha(), Duration::from_millis(50), stale).unwrap();
        thread::sleep(Duration::from_millis(1000));
        assert!(
            is_locked(dir.path(), &sha(), stale, SystemTime::now()),
            "the heartbeat must keep the file inside the window"
        );
        let error =
            BlobLock::acquire(dir.path(), &sha(), Duration::from_millis(200), stale).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        drop(first);
    }

    #[test]
    fn a_suspended_holder_cannot_be_taken_over_by_time() {
        let dir = cache_dir();
        let first = BlobLock::acquire(dir.path(), &sha(), Duration::ZERO, STALE_LOCK).unwrap();
        age_lock(first.path(), Duration::from_secs(3600));
        assert!(BlobLock::acquire(
            dir.path(),
            &sha(),
            Duration::from_millis(30),
            Duration::ZERO
        )
        .is_err());
        drop(first);
        let second = BlobLock::acquire(dir.path(), &sha(), Duration::ZERO, STALE_LOCK).unwrap();
        assert_eq!(
            lock_holder(dir.path(), &sha()).unwrap().token,
            second.token()
        );
    }
}
