use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How long a cache entry may sit unused, and how large the cache may grow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheGcPolicy {
    pub max_idle: Duration,
    pub max_bytes: u64,
}

impl Default for CacheGcPolicy {
    fn default() -> Self {
        Self {
            max_idle: Duration::from_secs(30 * 24 * 3600),
            max_bytes: 8 * 1024 * 1024 * 1024,
        }
    }
}

/// What a single cache sweep did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GcReport {
    pub deleted: Vec<PathBuf>,
    pub bytes_freed: u64,
    pub kept: usize,
    /// How many times a candidate was spared because its lock was still
    /// beating. A file can be counted once per sweep phase; the point of the
    /// number is that "a live holder kept this" is visible in the outcome
    /// instead of being silent.
    pub locked_kept: usize,
}

#[derive(Debug, Clone)]
struct Candidate {
    path: PathBuf,
    sha: String,
    bytes: u64,
    mtime: SystemTime,
}

/// Sweep a download cache without ever touching anything outside it.
///
/// Only regular files whose name is a sha1 followed by a known state suffix
/// (sha1.blob, sha1.blob.part, sha1.blob.part.meta and their short forms) are
/// candidates. The state directory (.ylmcl) and every
/// directory are skipped, and symlinks are not followed. The current time is
/// injected so retention is testable.
pub async fn gc_download_cache(
    cache: &Path,
    policy: &CacheGcPolicy,
    keep: &HashSet<String>,
    now: SystemTime,
) -> Result<GcReport, std::io::Error> {
    let mut report = GcReport::default();
    let mut candidates = Vec::new();
    let reader = match fs::read_dir(cache) {
        Ok(reader) => reader,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(report),
        Err(error) => return Err(error),
    };
    for entry in reader {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".ylmcl" {
            continue;
        }
        let Some(sha) = cache_key(&name) else {
            continue;
        };
        let metadata = match fs::symlink_metadata(entry.path()) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if !metadata.file_type().is_file() {
            continue;
        }
        let mtime = metadata.modified().unwrap_or(now);
        candidates.push(Candidate {
            path: entry.path(),
            sha,
            bytes: metadata.len(),
            mtime,
        });
    }

    let Some(_collector) =
        ylmcl_storage::FileLease::try_acquire(&cache.join(".ylmcl").join("use.lease"), false)?
    else {
        report.kept = candidates.len();
        report.locked_kept = candidates.len();
        return Ok(report);
    };
    // Age first: a file untouched for longer than max_idle is garbage unless
    // the caller says the current install still needs it, or another launcher
    // holds the cross-process cache lock for it right now. "Holds" means the
    // holder's heartbeat is still refreshing the lock file
    // (see crate::lock); a lock whose owner stopped beating is debris.
    for candidate in &candidates {
        if keep.contains(&candidate.sha) {
            continue;
        }
        let Some(_blob_guard) = crate::lock::BlobLock::try_acquire(cache, &candidate.sha)? else {
            report.locked_kept += 1;
            continue;
        };
        let idle = now
            .duration_since(candidate.mtime)
            .map(|age| age > policy.max_idle)
            .unwrap_or(false);
        if idle && fs::remove_file(&candidate.path).is_ok() {
            report.bytes_freed += candidate.bytes;
            report.deleted.push(candidate.path.clone());
        }
    }

    // Capacity second: LRU by mtime, oldest first, never touching keep.
    let mut remaining: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| candidate.path.exists())
        .collect();
    let mut total: u64 = remaining.iter().map(|candidate| candidate.bytes).sum();
    if total > policy.max_bytes {
        remaining.sort_by(|left, right| {
            left.mtime
                .cmp(&right.mtime)
                .then_with(|| left.path.cmp(&right.path))
        });
        for candidate in remaining {
            if total <= policy.max_bytes {
                break;
            }
            if keep.contains(&candidate.sha) {
                continue;
            }
            let Some(_blob_guard) = crate::lock::BlobLock::try_acquire(cache, &candidate.sha)?
            else {
                report.locked_kept += 1;
                continue;
            };
            if fs::remove_file(&candidate.path).is_ok() {
                total -= candidate.bytes;
                report.bytes_freed += candidate.bytes;
                report.deleted.push(candidate.path.clone());
            }
        }
    }

    report.kept = candidates
        .iter()
        .filter(|candidate| candidate.path.exists())
        .count();
    // Aliases are disposable indexes. A missing canonical blob is a cache miss.
    let aliases = cache.join(".ylmcl/aliases");
    if let Ok(entries) = fs::read_dir(aliases) {
        for entry in entries.flatten() {
            if !entry.file_type()?.is_file() {
                continue;
            }
            if let Ok(bytes) = fs::read(entry.path()) {
                if let Ok(sha) = serde_json::from_slice::<String>(&bytes) {
                    if sha.len() == 40
                        && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
                        && !cache.join(format!("{sha}.blob")).is_file()
                    {
                        fs::remove_file(entry.path())?;
                    }
                }
            }
        }
    }
    Ok(report)
}

fn cache_key(name: &str) -> Option<String> {
    let fetch = name
        .strip_suffix(".fetch.part.meta")
        .or_else(|| name.strip_suffix(".fetch.part"))
        .or_else(|| name.strip_suffix(".fetch"));
    if let Some(key) =
        fetch.filter(|key| key.len() == 40 && key.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        return Some(format!("external-{}", key.to_ascii_lowercase()));
    }
    // The downloader writes <sha>.blob next to <sha>.blob.part and
    // <sha>.blob.part.meta. All three belong to the same cache entry; the
    // suffix only describes its state, never whether it is safe to collect.
    // Keep the shorter legacy spellings too, they are cheap to recognize.
    let stem = name
        .strip_suffix(crate::manager::BLOB_PART_META_SUFFIX)
        .or_else(|| name.strip_suffix(crate::manager::BLOB_PART_SUFFIX))
        .or_else(|| name.strip_suffix(crate::manager::PART_META_SUFFIX))
        .or_else(|| name.strip_suffix(crate::manager::PART_SUFFIX))
        .or_else(|| name.strip_suffix(crate::manager::BLOB_SUFFIX))?;
    if stem.len() != 40 || !stem.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(stem.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    fn cache_dir() -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
        fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(base).unwrap()
    }

    /// Child process for the cross-process exclusion test. It holds the same
    /// shared cache-use lease an install holds while it copies blobs.
    #[test]
    fn child_cache_reader_fixture() {
        let Some(cache) = std::env::var_os("YLMCL_TEST_CACHE_READER") else {
            return;
        };
        let cache = PathBuf::from(cache);
        let lease =
            ylmcl_storage::FileLease::try_acquire(&cache.join(".ylmcl").join("use.lease"), true)
                .unwrap()
                .unwrap();
        fs::write(cache.join("reader.ready"), b"ready").unwrap();
        std::thread::sleep(Duration::from_secs(10));
        drop(lease);
    }

    #[tokio::test]
    async fn a_reader_in_another_process_blocks_collection_until_it_exits() {
        let dir = cache_dir();
        let now = SystemTime::now();
        let blob = dir.path().join(format!("{}.blob", sha('7')));
        write_file(&blob, b"busy", now - Duration::from_secs(100 * 24 * 3600));
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "gc::tests::child_cache_reader_fixture"])
            .env("YLMCL_TEST_CACHE_READER", dir.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let started = Instant::now();
        let ready_path = dir.path().join("reader.ready");
        while !ready_path.exists() && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(ready_path.exists(), "the reader must hold the lease first");
        let policy = CacheGcPolicy {
            max_idle: Duration::from_secs(24 * 3600),
            max_bytes: u64::MAX,
        };
        let report = gc_download_cache(dir.path(), &policy, &HashSet::new(), now)
            .await
            .unwrap();
        assert!(blob.exists(), "a live reader keeps its blobs");
        assert_eq!(report.kept, 1);
        assert!(report.locked_kept >= 1);

        let _ = child.kill();
        child.wait().unwrap();
        let report = gc_download_cache(dir.path(), &policy, &HashSet::new(), now)
            .await
            .unwrap();
        assert!(!blob.exists(), "process death releases the shared lease");
        assert_eq!(report.deleted, vec![blob]);
    }

    fn sha(byte: char) -> String {
        std::iter::repeat_n(byte, 40).collect()
    }

    fn write_file(path: &Path, bytes: &[u8], modified: SystemTime) {
        let mut file = fs::File::create(path).unwrap();
        file.write_all(bytes).unwrap();
        file.set_modified(modified).unwrap();
    }

    #[tokio::test]
    async fn idle_entries_are_removed_but_keep_is_respected() {
        let dir = cache_dir();
        let now = SystemTime::now();
        let old = now - Duration::from_secs(48 * 3600);
        let idle = crate::manager::part_path(&dir.path().join(format!(
            "{}{}",
            sha('a'),
            crate::manager::BLOB_SUFFIX
        )));
        let idle_meta = crate::manager::part_meta_path(&dir.path().join(format!(
            "{}{}",
            sha('a'),
            crate::manager::BLOB_SUFFIX
        )));
        let kept = crate::manager::part_path(&dir.path().join(format!(
            "{}{}",
            sha('b'),
            crate::manager::BLOB_SUFFIX
        )));
        let fresh = crate::manager::part_path(&dir.path().join(format!(
            "{}{}",
            sha('c'),
            crate::manager::BLOB_SUFFIX
        )));
        write_file(&idle, b"idle", old);
        write_file(&idle_meta, b"{}", old);
        write_file(&kept, b"keep", old);
        write_file(&fresh, b"new", now);

        let mut retain = HashSet::new();
        retain.insert(sha('b'));
        let policy = CacheGcPolicy {
            max_idle: Duration::from_secs(24 * 3600),
            max_bytes: u64::MAX,
        };
        let report = gc_download_cache(dir.path(), &policy, &retain, now)
            .await
            .unwrap();

        assert!(!idle.exists(), "stale partial payload must be collected");
        assert!(
            !idle_meta.exists(),
            "stale partial metadata must be collected"
        );
        assert!(kept.exists(), "keep protects a partial even when idle");
        assert!(fresh.exists(), "a fresh partial may still be in use");
        assert!(report.deleted.contains(&idle));
        assert!(report.deleted.contains(&idle_meta));
        assert_eq!(report.bytes_freed, 6);
        assert_eq!(report.kept, 2);
    }

    #[tokio::test]
    async fn capacity_evicts_oldest_non_kept_files_first() {
        let dir = cache_dir();
        let now = SystemTime::now();
        let oldest = dir.path().join(format!("{}.blob", sha('c')));
        let newer = dir.path().join(format!("{}.blob", sha('d')));
        write_file(&oldest, &[0_u8; 8], now - Duration::from_secs(10));
        write_file(&newer, &[0_u8; 8], now);
        let policy = CacheGcPolicy {
            max_idle: Duration::from_secs(365 * 24 * 3600),
            max_bytes: 10,
        };
        let report = gc_download_cache(dir.path(), &policy, &HashSet::new(), now)
            .await
            .unwrap();
        assert!(!oldest.exists());
        assert!(newer.exists());
        assert_eq!(report.bytes_freed, 8);
        assert_eq!(report.kept, 1);
    }

    #[tokio::test]
    async fn unrelated_files_and_directories_are_never_touched() {
        let dir = cache_dir();
        let now = SystemTime::now();
        let unrelated = dir.path().join("notes.txt");
        write_file(
            &unrelated,
            b"do not delete",
            now - Duration::from_secs(100 * 24 * 3600),
        );
        let state = dir.path().join(".ylmcl");
        fs::create_dir_all(&state).unwrap();
        let lock = state.join("install.lock");
        write_file(&lock, b"lock", now - Duration::from_secs(100 * 24 * 3600));
        let blob = dir.path().join(format!("{}.blob", sha('e')));
        write_file(&blob, b"old", now - Duration::from_secs(100 * 24 * 3600));

        let policy = CacheGcPolicy {
            max_idle: Duration::from_secs(24 * 3600),
            max_bytes: u64::MAX,
        };
        let report = gc_download_cache(dir.path(), &policy, &HashSet::new(), now)
            .await
            .unwrap();
        assert!(!blob.exists());
        assert!(unrelated.exists());
        assert!(lock.exists());
        assert_eq!(report.kept, 0);
    }

    #[tokio::test]
    async fn a_blob_locked_by_another_launcher_is_never_collected() {
        let dir = cache_dir();
        let now = SystemTime::now();
        let blob = dir.path().join(format!("{}.blob", sha('f')));
        write_file(&blob, b"busy", now - Duration::from_secs(100 * 24 * 3600));
        let live = crate::lock::BlobLock::acquire(
            dir.path(),
            &sha('f'),
            Duration::from_millis(50),
            crate::lock::STALE_LOCK,
        )
        .unwrap();
        let policy = CacheGcPolicy {
            max_idle: Duration::from_secs(24 * 3600),
            max_bytes: 0,
        };
        let report = gc_download_cache(dir.path(), &policy, &HashSet::new(), now)
            .await
            .unwrap();
        assert!(blob.exists(), "a live holder keeps the blob");
        assert_eq!(report.kept, 1);
        assert!(
            report.locked_kept >= 1,
            "the sweep must say a live lock spared the blob, not stay silent"
        );
        drop(live);
        let report = gc_download_cache(dir.path(), &policy, &HashSet::new(), now)
            .await
            .unwrap();
        assert!(!blob.exists(), "once released the blob is collectable");
        assert_eq!(report.deleted, vec![blob]);
        assert_eq!(report.locked_kept, 0);
    }

    /// A lock file whose owner stopped beating is debris: it must not protect
    /// an idle blob forever, which is why the stale window is short and the
    /// heartbeat, not the creation time, is what keeps a lock alive.
    #[tokio::test]
    async fn a_blob_whose_lock_stopped_beating_is_collected() {
        let dir = cache_dir();
        let now = SystemTime::now();
        let sha = sha('9');
        let blob = dir.path().join(format!("{sha}.blob"));
        write_file(
            &blob,
            b"abandoned",
            now - Duration::from_secs(100 * 24 * 3600),
        );
        let lock = crate::lock::lock_path(dir.path(), &sha);
        fs::create_dir_all(lock.parent().unwrap()).unwrap();
        write_file(
            &lock,
            b"pid=1 token=dead sha=9\n",
            now - Duration::from_secs(3600),
        );
        assert!(
            !crate::lock::is_locked(dir.path(), &sha, crate::lock::STALE_LOCK, now),
            "a lock untouched for an hour is debris"
        );
        let policy = CacheGcPolicy {
            max_idle: Duration::from_secs(24 * 3600),
            max_bytes: u64::MAX,
        };
        let report = gc_download_cache(dir.path(), &policy, &HashSet::new(), now)
            .await
            .unwrap();
        assert!(!blob.exists(), "a dead lock must not protect the blob");
        assert_eq!(report.deleted, vec![blob]);
        assert_eq!(report.locked_kept, 0);
    }
}
