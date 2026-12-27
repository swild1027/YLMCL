use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::cache::cache_use_lease_path;

mod review;
pub use review::{
    apply_cache_cleanup, apply_with_sources, review_cache, review_with_sources, CacheCleanup,
    CacheCleanupResult, CacheOccupancy, CacheReview, LogicalFiles,
};

/// Invoked only under capacity pressure. Advisory, never permission to delete.
pub type ReplacementCheck =
    std::sync::Arc<dyn Fn(&[(String, u64)]) -> HashSet<String> + Send + Sync>;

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
    /// held. A file can be counted once per sweep phase; the point of the
    /// number is that "a live holder kept this" is visible in the outcome
    /// instead of being silent.
    pub locked_kept: usize,
    /// An active cache owner prevented collection.
    pub skipped_in_use: bool,
}

#[derive(Debug, Clone)]
struct Candidate {
    path: PathBuf,
    sha: String,
    bytes: u64,
    mtime: SystemTime,
    modified: SystemTime,
    completed: bool,
}

struct Scan {
    candidates: Vec<Candidate>,
    other_entries: usize,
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
    let cache = cache.to_path_buf();
    let policy = policy.clone();
    let keep = keep.clone();
    tokio::task::spawn_blocking(move || collect_cache(&cache, &policy, &keep, now, None))
        .await
        .map_err(std::io::Error::other)?
}

pub(crate) fn collect_cache(
    cache: &Path,
    policy: &CacheGcPolicy,
    keep: &HashSet<String>,
    now: SystemTime,
    check: Option<&ReplacementCheck>,
) -> Result<GcReport, std::io::Error> {
    let mut report = GcReport::default();
    match fs::metadata(cache) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(report),
        Err(error) => return Err(error),
    }
    let lease = cache_use_lease_path(cache);
    let Some(idle) = ylmcl_storage::FileLease::try_acquire(&lease, false)? else {
        report.skipped_in_use = true;
        return Ok(report);
    };
    drop(idle);
    // Reading directory metadata is advisory and does not need to exclude
    // installers. A healthy, under-budget cache stops without a write pass.
    let uses = crate::access::AccessTimes::load(cache, now)?;
    let scan = scan(cache, &uses)?;
    let mut total = 0_u64;
    let mut evictable = false;
    let mut expired = false;
    for item in &scan.candidates {
        total = total.saturating_add(item.bytes);
        if !keep.contains(&item.sha) {
            evictable = true;
            expired |= now
                .duration_since(item.mtime)
                .is_ok_and(|age| age > policy.max_idle);
        }
    }
    if !expired && (!evictable || total <= policy.max_bytes) {
        report.kept = scan.candidates.len();
        return Ok(report);
    }
    let Some(_collector) = ylmcl_storage::FileLease::try_acquire(&lease, false)? else {
        report.skipped_in_use = true;
        return Ok(report);
    };
    let uses = crate::access::AccessTimes::load(cache, now)?;
    let mut remaining = scan.candidates.len();
    for_each_policy_candidate(scan.candidates, policy, keep, now, check, |candidate| {
        if !still_candidate(candidate, &uses)? {
            return Ok(false);
        }
        let removed = delete_candidate(cache, candidate, &mut report)?;
        remaining -= usize::from(removed);
        Ok(removed)
    })?;
    report.kept = remaining;
    if !report.deleted.is_empty() {
        prune_state(cache, &uses)?;
    }
    Ok(report)
}

fn still_candidate(
    candidate: &Candidate,
    uses: &crate::access::AccessTimes,
) -> std::io::Result<bool> {
    let meta = match fs::symlink_metadata(&candidate.path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if !meta.is_file()
        || !crate::access::ordinary(&meta)
        || meta.len() != candidate.bytes
        || meta.modified()? != candidate.modified
    {
        return Ok(false);
    }
    Ok(!candidate.completed
        || uses.most_recent(&candidate.sha, candidate.modified) == candidate.mtime)
}

fn scan(cache: &Path, uses: &crate::access::AccessTimes) -> std::io::Result<Scan> {
    let mut candidates = Vec::new();
    let mut other_entries = 0;
    for entry in fs::read_dir(cache)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".ylmcl" {
            continue;
        }
        let Some(name) = name.to_str() else {
            other_entries += 1;
            continue;
        };
        let Some(sha) = cache_key(name) else {
            other_entries += 1;
            continue;
        };
        let path = entry.path();
        let (bytes, modified) = match crate::access::file_info(&path) {
            Ok(Some(info)) => info,
            Ok(None) => {
                other_entries += 1;
                continue;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let completed = name.ends_with(crate::manager::BLOB_SUFFIX);
        let mtime = if completed {
            uses.most_recent(&sha, modified)
        } else {
            modified
        };
        candidates.push(Candidate {
            path,
            sha,
            bytes,
            mtime,
            modified,
            completed,
        });
    }
    Ok(Scan {
        candidates,
        other_entries,
    })
}

// Plan and live sweep use the same ordering and retention rule. The live
// sweep can continue towards budget after a locked file; a confirmed plan
// may only touch its already-reviewed entries.
fn for_each_policy_candidate(
    candidates: Vec<Candidate>,
    policy: &CacheGcPolicy,
    keep: &HashSet<String>,
    now: SystemTime,
    check: Option<&ReplacementCheck>,
    mut evict: impl FnMut(&Candidate) -> std::io::Result<bool>,
) -> std::io::Result<()> {
    let mut total = 0u64;
    // Compact the existing inventory in scan order. In particular, a
    // budget preview normally retains every candidate and needs no second Vec.
    let mut remaining = candidates;
    let mut retained = 0;
    for i in 0..remaining.len() {
        let candidate = &remaining[i];
        let expired = now
            .duration_since(candidate.mtime)
            .is_ok_and(|age| age > policy.max_idle);
        if expired && !keep.contains(&candidate.sha) && evict(candidate)? {
            continue;
        }
        total = total.saturating_add(candidate.bytes);
        if retained != i {
            remaining.swap(retained, i);
        }
        retained += 1;
    }
    remaining.truncate(retained);
    if total > policy.max_bytes {
        // Give very recent fills and verified hits a reinstall window. Among
        // older entries reclaim verified replaceable bytes before unique ones.
        let recent = |c: &Candidate| {
            now.duration_since(c.mtime).unwrap_or_default() < Duration::from_secs(86400)
        };
        let covered = check
            .map(|check| {
                // Only the largest 512 can be checked. Bound the temporary
                // records and clone only the keys we will actually pass on.
                use std::{cmp::Reverse, collections::BinaryHeap};
                const LIMIT: usize = 512;
                let mut top = BinaryHeap::with_capacity(LIMIT);
                for c in remaining
                    .iter()
                    .filter(|c| c.completed && !recent(c) && !keep.contains(&c.sha))
                {
                    let key = (Reverse(c.bytes), &c.sha);
                    if top.len() < LIMIT {
                        top.push(key);
                    } else if let Some(mut worst) = top.peek_mut() {
                        if key < *worst {
                            *worst = key;
                        }
                    }
                }
                let batch: Vec<_> = top
                    .into_sorted_vec()
                    .into_iter()
                    .map(|(Reverse(size), key)| (key.clone(), size))
                    .collect();
                if batch.is_empty() {
                    HashSet::new()
                } else {
                    check(&batch)
                }
            })
            .unwrap_or_default();
        remaining.sort_unstable_by(|a, b| {
            let tier = |c: &Candidate| {
                (
                    recent(c),
                    !(c.completed && covered.contains(&c.sha)),
                    c.completed && c.mtime > c.modified,
                    c.mtime,
                )
            };
            tier(a).cmp(&tier(b)).then_with(|| a.path.cmp(&b.path))
        });
        for candidate in remaining {
            if total <= policy.max_bytes {
                break;
            }
            if !keep.contains(&candidate.sha) && evict(&candidate)? {
                total -= candidate.bytes;
            }
        }
    }
    Ok(())
}

fn prune_state(cache: &Path, uses: &crate::access::AccessTimes) -> std::io::Result<()> {
    use std::io::Read;
    uses.prune_missing(cache)?;
    // Aliases are disposable indexes. A missing canonical blob is a cache miss.
    let aliases = cache.join(".ylmcl/aliases");
    if !matches!(fs::symlink_metadata(&aliases), Ok(meta) if meta.is_dir() && crate::access::ordinary(&meta))
    {
        return Ok(());
    }
    if let Ok(entries) = fs::read_dir(aliases) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if !name
                .to_str()
                .and_then(|name| name.strip_suffix(".json"))
                .is_some_and(is_digest)
                || !matches!(fs::symlink_metadata(entry.path()), Ok(meta) if meta.is_file() && crate::access::ordinary(&meta))
            {
                continue;
            }
            let mut bytes = Vec::new();
            if fs::File::open(entry.path())
                .and_then(|file| file.take(256).read_to_end(&mut bytes))
                .is_ok()
            {
                if let Ok(sha) = serde_json::from_slice::<String>(&bytes) {
                    if is_digest(&sha) && !cache.join(format!("{sha}.blob")).is_file() {
                        fs::remove_file(entry.path())?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn is_digest(key: &str) -> bool {
    key.len() == 40 && key.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn delete_candidate(
    cache: &Path,
    candidate: &Candidate,
    report: &mut GcReport,
) -> Result<bool, std::io::Error> {
    let Some(_blob_guard) = crate::lock::BlobLock::try_acquire(cache, &candidate.sha)? else {
        report.locked_kept += 1;
        return Ok(false);
    };
    if fs::remove_file(&candidate.path).is_ok() {
        report.bytes_freed += candidate.bytes;
        report.deleted.push(candidate.path.clone());
        Ok(true)
    } else {
        Ok(false)
    }
}

fn cache_key(name: &str) -> Option<String> {
    let fetch = name
        .strip_suffix(".fetch.part.meta")
        .or_else(|| name.strip_suffix(".fetch.part"))
        .or_else(|| name.strip_suffix(".fetch"));
    if let Some(key) = fetch.filter(|key| is_digest(key)) {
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
    if !is_digest(stem) {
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
        assert!(report.skipped_in_use);
        assert_eq!(report.kept, 0, "the busy cache wasn't enumerated");
        assert!(matches!(
            review_cache(
                dir.path().to_owned(),
                CacheCleanup::Completed,
                policy.clone()
            )
            .await
            .unwrap(),
            CacheReview::Busy
        ));
        assert!(matches!(
            apply_cache_cleanup(
                dir.path().to_owned(),
                CacheCleanup::Completed,
                policy.clone(),
                "unused".to_owned()
            )
            .await
            .unwrap(),
            CacheCleanupResult::Busy
        ));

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

    #[test]
    fn a_candidate_touched_after_the_advisory_scan_is_spared() {
        let dir = cache_dir();
        let now = SystemTime::now();
        let key = sha('6');
        let path = dir.path().join(format!("{key}.blob"));
        write_file(&path, b"usable", now - Duration::from_secs(86400));
        let before = crate::access::AccessTimes::load(dir.path(), now).unwrap();
        let planned = scan(dir.path(), &before).unwrap().candidates.pop().unwrap();
        assert!(still_candidate(&planned, &before).unwrap());
        crate::access::mark(dir.path(), &key, now).unwrap();
        let after = crate::access::AccessTimes::load(dir.path(), now).unwrap();
        assert!(!still_candidate(&planned, &after).unwrap());
        assert!(path.exists());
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

    #[test]
    fn bounded_replacement_probe_keeps_the_original_order_and_tie_break() {
        let now = SystemTime::now();
        let old = now - Duration::from_secs(172800);
        let candidates: Vec<_> = (0..2000)
            .rev()
            .map(|i| {
                let sha = format!("{i:040x}");
                Candidate {
                    path: PathBuf::from(&sha),
                    sha,
                    bytes: 1 + i % 13,
                    mtime: old,
                    modified: old,
                    completed: i % 11 != 0,
                }
            })
            .collect();
        let keep = HashSet::from([format!("{:040x}", 12)]);
        let mut expected: Vec<_> = candidates
            .iter()
            .filter(|c| c.completed && !keep.contains(&c.sha))
            .map(|c| (c.sha.clone(), c.bytes))
            .collect();
        expected.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        expected.truncate(512);
        let called = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let observed = called.clone();
        let check: ReplacementCheck = std::sync::Arc::new(move |probes| {
            observed.store(true, std::sync::atomic::Ordering::Relaxed);
            assert_eq!(probes, expected);
            HashSet::new()
        });
        let mut count = 0;
        let policy = CacheGcPolicy {
            max_bytes: 0,
            ..Default::default()
        };
        for_each_policy_candidate(candidates, &policy, &keep, now, Some(&check), |_| {
            count += 1;
            Ok(true)
        })
        .unwrap();
        assert_eq!(count, 1999);
        assert!(called.load(std::sync::atomic::Ordering::Relaxed));
    }

    #[tokio::test]
    async fn pressure_prefers_replaceable_content_and_buffers_recent_installs() {
        let dir = cache_dir();
        let now = SystemTime::now();
        for (key, age) in [('a', 5), ('b', 3), ('c', 0)] {
            write_file(
                &dir.path().join(format!("{}.blob", sha(key))),
                &[0; 8],
                now - Duration::from_secs(age * 86400),
            );
        }
        let check: ReplacementCheck = std::sync::Arc::new(|_| HashSet::from([sha('b'), sha('c')]));
        let policy = CacheGcPolicy {
            max_bytes: 16,
            ..Default::default()
        };
        collect_cache(dir.path(), &policy, &HashSet::new(), now, Some(&check)).unwrap();
        assert!(!dir.path().join(format!("{}.blob", sha('b'))).exists());
        assert!(dir.path().join(format!("{}.blob", sha('a'))).exists());
        assert!(dir.path().join(format!("{}.blob", sha('c'))).exists());
    }
    #[tokio::test]
    async fn budget_keeps_verified_repeat_use_over_new_single_fill() {
        let dir = cache_dir();
        let now = SystemTime::now();
        let reused = dir.path().join(format!("{}.blob", sha('a')));
        let once = dir.path().join(format!("{}.blob", sha('b')));
        write_file(&reused, &[0; 8], now - Duration::from_secs(7 * 86400));
        crate::access::mark(dir.path(), &sha('a'), now - Duration::from_secs(3600)).unwrap();
        write_file(&once, &[0; 8], now);
        gc_download_cache(
            dir.path(),
            &CacheGcPolicy {
                max_bytes: 8,
                ..Default::default()
            },
            &HashSet::new(),
            now,
        )
        .await
        .unwrap();
        assert!(reused.exists() && !once.exists());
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
        let live =
            crate::lock::BlobLock::acquire_async(dir.path(), &sha('f'), Duration::from_millis(50))
                .await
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

    #[tokio::test]
    async fn a_blob_with_an_unheld_lease_is_collected() {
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
