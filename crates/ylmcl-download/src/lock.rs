//! Cross-process locks for content-addressed cache entries.
//!
//! Two launchers sharing one download cache must not publish the same blob at
//! the same time, and a cache sweep must not delete a blob another process is
//! still writing. The lock is a `create_new` file: it appears atomically on
//! every supported platform and needs no extra crate.
//!
//! The file proves who holds it. It records the holder's pid and a random
//! token, and the holder keeps refreshing its modification time every
//! `beat_interval(stale)` (at most two seconds, a quarter of the stale window).
//! A lock is therefore stale only when its owner *stopped beating*, not merely
//! because it has existed for a while, and a waiter that takes a stale lock
//! over cannot be mistaken for the owner:
//!
//! * takeover renames the stale file aside, re-reads it and puts it back if a
//!   rival replaced it in between, so two processes cannot both "win";
//! * `Drop` deletes the file only when it still carries this holder's token,
//!   so an old holder can never delete its successor's lock;
//! * a heartbeat stops as soon as the token no longer matches.
//!
//! `STALE_LOCK` is the window a live holder may miss; it used to be thirty
//! minutes, which meant a crashed downloader wedged a cache entry for half an
//! hour. The state directory (`.ylmcl`) and the blobs themselves are unchanged:
//! this module still only adds and removes lock files.

use std::fs::{self, OpenOptions};
use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long a lock may go without a heartbeat before it is debris.
pub const STALE_LOCK: Duration = Duration::from_secs(30);

/// Upper bound on the heartbeat cadence. A holder is never silent for longer
/// than this, which is what makes the thirty-second window safe.
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(2);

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

/// Who holds a lock file, as the file itself says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockHolder {
    pub pid: u32,
    pub token: String,
}

/// Read the holder recorded in a lock file, if it names one.
pub fn lock_holder(cache: &Path, sha: &str) -> Option<LockHolder> {
    let body = fs::read_to_string(lock_path(cache, sha)).ok()?;
    parse_holder(&body)
}

/// A token no other acquirer can repeat: pid, clock and a counter.
fn fresh_token() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    format!(
        "{}-{nanos}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

fn parse_holder(body: &str) -> Option<LockHolder> {
    let mut pid = None;
    let mut token = None;
    for field in body.split_whitespace() {
        if let Some(value) = field.strip_prefix("pid=") {
            pid = value.parse::<u32>().ok();
        } else if let Some(value) = field.strip_prefix("token=") {
            token = Some(value.to_string());
        }
    }
    Some(LockHolder {
        pid: pid?,
        token: token?,
    })
}

/// How often a holder must touch its file to stay inside `stale`.
///
/// Scaled from the caller's stale window so a test (or a caller with a tighter
/// policy) gets a correspondingly tighter beat, and capped so a thirty-second
/// window costs one write every two seconds.
fn beat_interval(stale: Duration) -> Duration {
    let quarter = stale / 4;
    if quarter < POLL_INTERVAL {
        POLL_INTERVAL
    } else if quarter > HEARTBEAT_INTERVAL {
        HEARTBEAT_INTERVAL
    } else {
        quarter
    }
}

/// True when a fresh lock says another process owns this sha1.
///
/// A missing file is unlocked; a file whose heartbeat stopped for longer than
/// `stale` is ignored so a crashed process cannot keep an entry alive.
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
/// The holder beats the file while the lock lives and releases it on drop.
/// Dropping cannot fail: if the file is gone (a sweep or a successor removed
/// it) there is nothing to do, and if it belongs to someone else it is left
/// alone.
#[derive(Debug)]
pub struct BlobLock {
    path: PathBuf,
    token: String,
    heartbeat: Option<mpsc::Sender<()>>,
    worker: Option<JoinHandle<()>>,
}

enum Attempt {
    Acquired(BlobLock),
    Reclaimed,
    Occupied,
}

impl BlobLock {
    /// Wait until this process owns `sha`, or return `TimedOut`.
    ///
    /// `timeout` bounds how long we wait for a live holder; `stale` decides
    /// when an existing file stopped beating and may be taken over.
    pub fn acquire(
        cache: &Path,
        sha: &str,
        timeout: Duration,
        stale: Duration,
    ) -> Result<Self, Error> {
        let started = Instant::now();
        loop {
            match attempt(cache, sha, stale)? {
                Attempt::Acquired(lock) => return Ok(lock),
                Attempt::Reclaimed => continue,
                Attempt::Occupied => {}
            }
            if started.elapsed() >= timeout {
                return Err(timeout_error(cache, sha));
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    /// Async variant of [`Self::acquire`] for callers inside a Tokio task.
    ///
    /// Waiting yields the worker instead of parking an OS thread; the
    /// heartbeat itself owns its short-lived thread because it must keep
    /// beating while the download future is elsewhere.
    pub async fn acquire_async(
        cache: &Path,
        sha: &str,
        timeout: Duration,
        stale: Duration,
    ) -> Result<Self, Error> {
        let started = Instant::now();
        loop {
            match attempt(cache, sha, stale)? {
                Attempt::Acquired(lock) => return Ok(lock),
                Attempt::Reclaimed => continue,
                Attempt::Occupied => {}
            }
            if started.elapsed() >= timeout {
                return Err(timeout_error(cache, sha));
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Path of the held lock file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The identity this holder wrote into the file and re-verifies on every
    /// beat, so a stale takeover can be told apart from this holder.
    pub fn token(&self) -> &str {
        &self.token
    }

    fn held(path: PathBuf, token: String, stale: Duration) -> Self {
        let (stop, ended) = mpsc::channel::<()>();
        let beat_path = path.clone();
        let beat_token = token.clone();
        let interval = beat_interval(stale);
        let worker = thread::spawn(move || loop {
            match ended.recv_timeout(interval) {
                Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    if !beat(&beat_path, &beat_token) {
                        break;
                    }
                }
            }
        });
        Self {
            path,
            token,
            heartbeat: Some(stop),
            worker: Some(worker),
        }
    }
}

impl Drop for BlobLock {
    fn drop(&mut self) {
        // Stop beating first, then look: the token check keeps a successor's
        // file intact, and no beat can resurrect a file this holder deletes.
        if let Some(stop) = self.heartbeat.take() {
            let _ = stop.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if holder_token(&self.path).as_deref() == Some(self.token.as_str()) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn timeout_error(cache: &Path, sha: &str) -> Error {
    Error::new(
        ErrorKind::TimedOut,
        format!(
            "timed out waiting for the cache lock {}",
            lock_path(cache, sha).display()
        ),
    )
}

/// One acquisition step: create, take a stale lock over, or report occupancy.
fn attempt(cache: &Path, sha: &str, stale: Duration) -> Result<Attempt, Error> {
    let dir = lock_dir(cache);
    fs::create_dir_all(&dir)?;
    let path = lock_path(cache, sha);
    let token = fresh_token();
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => {
            let body = format!(
                "pid={} token={} sha={} acquired={:?}\n",
                std::process::id(),
                token,
                sha,
                SystemTime::now()
            );
            file.write_all(body.as_bytes())?;
            file.sync_all()?;
            return Ok(Attempt::Acquired(BlobLock::held(path, token, stale)));
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    if is_locked(cache, sha, stale, SystemTime::now()) {
        return Ok(Attempt::Occupied);
    }
    if takeover_stale(&path, &dir, sha, stale)? {
        Ok(Attempt::Reclaimed)
    } else {
        Ok(Attempt::Occupied)
    }
}

fn holder_token(path: &Path) -> Option<String> {
    let body = fs::read_to_string(path).ok()?;
    parse_holder(&body).map(|holder| holder.token)
}

fn beat(path: &Path, token: &str) -> bool {
    if holder_token(path).as_deref() != Some(token) {
        return false;
    }
    match OpenOptions::new().write(true).open(path) {
        Ok(file) => file.set_modified(SystemTime::now()).is_ok(),
        Err(_) => false,
    }
}

/// Move a stale lock aside, prove it is the one we judged stale, and drop it.
///
/// Returns `true` when the caller may retry creation immediately. A lock that
/// started beating again, or that a rival replaced between our read and our
/// rename, is left in place (and is put back when we moved it by mistake).
fn takeover_stale(path: &Path, dir: &Path, sha: &str, stale: Duration) -> Result<bool, Error> {
    let observed = match fs::read_to_string(path) {
        Ok(body) => body,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
    };
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
    };
    let now = SystemTime::now();
    let still_stale = metadata
        .modified()
        .map(|modified| {
            now.duration_since(modified)
                .map(|age| age > stale)
                .unwrap_or(false)
        })
        .unwrap_or(false);
    if !still_stale {
        return Ok(false);
    }
    let quarantine = dir.join(format!(".{sha}.takeover-{}", fresh_token()));
    match fs::rename(path, &quarantine) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
    }
    let taken = fs::read_to_string(&quarantine).unwrap_or_default();
    if taken != observed {
        // A rival replaced the stale file between our read and our rename.
        // Put its lock back where it belongs instead of stealing it.
        let _ = fs::rename(&quarantine, path);
        return Ok(false);
    }
    let _ = fs::remove_file(&quarantine);
    Ok(true)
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

    /// The heartbeat, not the creation time, decides whether a lock is alive.
    /// With a 400 ms window and a beat every 100 ms, a second acquirer must
    /// time out even after the file is much older than the window.
    #[test]
    fn a_heartbeating_holder_is_never_taken_over() {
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

    /// A holder that stops beating (a suspended or half-dead process) can be
    /// taken over, and when the old holder finally drops it must not delete
    /// its successor's file.
    #[test]
    fn a_stopped_holder_cannot_delete_its_successors_lock() {
        let dir = cache_dir();
        let stale = Duration::from_millis(200);
        let mut first =
            BlobLock::acquire(dir.path(), &sha(), Duration::from_millis(50), stale).unwrap();
        // Stop beating without dropping: exactly what a suspended process looks
        // like from the outside.
        first.heartbeat.take().unwrap().send(()).unwrap();
        first.worker.take().unwrap().join().unwrap();
        // Let the file age past the window the successor will judge it by.
        thread::sleep(stale + Duration::from_millis(120));

        let second = BlobLock::acquire(dir.path(), &sha(), Duration::from_secs(2), stale).unwrap();
        let successor = second.token().to_string();
        drop(first);
        assert!(
            is_locked(
                dir.path(),
                &sha(),
                Duration::from_secs(60),
                SystemTime::now()
            ),
            "the old holder's drop must keep the successor's lock"
        );
        assert_eq!(
            lock_holder(dir.path(), &sha()).map(|holder| holder.token),
            Some(successor)
        );
        drop(second);
        assert!(!lock_path(dir.path(), &sha()).exists());
    }
}
