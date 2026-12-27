//! Explicit maintenance never initializes a cache or sweeps a different set
//! of entries from the one the caller reviewed under the cache-wide lease.
use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;

use serde::Serialize;
use sha1::{Digest, Sha1};
use ylmcl_storage::FileLease;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheCleanup {
    /// Use the same age and capacity rules as automatic collection.
    Policy,
    /// Forget reusable completed blobs without interrupting resumable transfers.
    Completed,
}

/// Logical file lengths, not allocated extents or a volume free-space forecast.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LogicalFiles {
    pub files: usize,
    pub logical_bytes: u64,
}

impl LogicalFiles {
    fn add(&mut self, bytes: u64) {
        self.files += 1;
        self.logical_bytes = self.logical_bytes.saturating_add(bytes);
    }
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct CacheOccupancy {
    pub completed: LogicalFiles,
    /// Transfer staging, resumable payloads, and their resume metadata.
    pub staging: LogicalFiles,
    /// Unclassified top-level entries. Their contents are not traversed.
    pub other_entries: usize,
}

impl CacheOccupancy {
    fn add(&mut self, candidate: &Candidate) {
        if candidate.completed {
            self.completed.add(candidate.bytes);
        } else {
            self.staging.add(candidate.bytes);
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CacheReview {
    Uninitialized,
    Busy,
    Ready {
        occupancy: CacheOccupancy,
        cleanup: CacheOccupancy,
        max_idle_seconds: u64,
        max_logical_bytes: u64,
        confirmation: Option<String>,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CacheCleanupResult {
    Uninitialized,
    Busy,
    ReviewChanged,
    Applied {
        removed: CacheOccupancy,
        not_removed: usize,
        locked: usize,
        metadata_cleanup_error: Option<String>,
    },
}

fn ordinary_entry(path: &Path, directory: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta)
            if crate::access::ordinary(&meta)
                && if directory {
                    meta.is_dir()
                } else {
                    meta.is_file()
                } =>
        {
            Ok(true)
        }
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unexpected cache entry: {}", path.display()),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

enum Scope {
    Uninitialized,
    Busy,
    Owned(FileLease),
}

fn maintenance_scope(cache: &Path) -> io::Result<Scope> {
    if !ordinary_entry(&cache.join(".ylmcl"), true)?
        || !ordinary_entry(&cache_use_lease_path(cache), false)?
    {
        return Ok(Scope::Uninitialized);
    }
    match FileLease::try_acquire_existing(&cache_use_lease_path(cache), false) {
        Ok(Some(lease)) => Ok(Scope::Owned(lease)),
        Ok(None) => Ok(Scope::Busy),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Scope::Uninitialized),
        Err(error) => Err(error),
    }
}

struct Plan {
    occupancy: CacheOccupancy,
    cleanup: CacheOccupancy,
    selected: Vec<Candidate>,
    confirmation: Option<String>,
}

fn plan(
    cache: &Path,
    mode: CacheCleanup,
    policy: &CacheGcPolicy,
    uses: &crate::access::AccessTimes,
    now: SystemTime,
    check: Option<&ReplacementCheck>,
) -> io::Result<Plan> {
    let scan = scan(cache, uses)?;
    let mut occupancy = CacheOccupancy {
        other_entries: scan.other_entries,
        ..Default::default()
    };
    for candidate in &scan.candidates {
        occupancy.add(candidate);
    }
    let mut selected = Vec::new();
    match mode {
        CacheCleanup::Completed => {
            selected = scan.candidates;
            selected.retain(|c| c.completed);
        }
        CacheCleanup::Policy => for_each_policy_candidate(
            scan.candidates,
            policy,
            &HashSet::new(),
            now,
            check,
            |candidate| {
                selected.push(candidate.clone());
                Ok(true)
            },
        )?,
    }
    selected.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    let mut cleanup = CacheOccupancy::default();
    for candidate in &selected {
        cleanup.add(candidate);
    }
    let confirmation = if selected.is_empty() {
        None
    } else {
        Some(confirmation(cache, mode, policy, &selected)?)
    };
    Ok(Plan {
        occupancy,
        cleanup,
        selected,
        confirmation,
    })
}

fn file_identity(path: &Path) -> io::Result<same_file::Handle> {
    // The handle is used for identity only. It neither reads the payload
    // nor outlives an observation; metrics don't hash gigabytes of artifacts.
    same_file::Handle::from_path(path)
}

fn confirmation(
    cache: &Path,
    mode: CacheCleanup,
    policy: &CacheGcPolicy,
    selected: &[Candidate],
) -> io::Result<String> {
    let mut digest = Sha1::new();
    digest.update(b"ylmcl-explicit-cache-review-v1");
    let mut scope = DefaultHasher::new();
    fs::canonicalize(cache)?.hash(&mut scope);
    file_identity(&cache_use_lease_path(cache))?.hash(&mut scope);
    (mode as u8).hash(&mut scope);
    policy.max_idle.hash(&mut scope);
    policy.max_bytes.hash(&mut scope);
    digest.update(scope.finish().to_le_bytes());
    for candidate in selected {
        let mut observed = DefaultHasher::new();
        candidate.path.file_name().hash(&mut observed);
        candidate.bytes.hash(&mut observed);
        candidate.modified.hash(&mut observed);
        candidate.mtime.hash(&mut observed);
        file_identity(&candidate.path)?.hash(&mut observed);
        digest.update(observed.finish().to_le_bytes());
    }
    Ok(hex::encode(digest.finalize()))
}

pub async fn review_cache(
    cache: PathBuf,
    mode: CacheCleanup,
    policy: CacheGcPolicy,
) -> io::Result<CacheReview> {
    review_with_sources(cache, mode, policy, None).await
}
pub async fn review_with_sources(
    cache: PathBuf,
    mode: CacheCleanup,
    policy: CacheGcPolicy,
    check: Option<ReplacementCheck>,
) -> io::Result<CacheReview> {
    tokio::task::spawn_blocking(move || {
        let _lease = match maintenance_scope(&cache)? {
            Scope::Uninitialized => return Ok(CacheReview::Uninitialized),
            Scope::Busy => return Ok(CacheReview::Busy),
            Scope::Owned(lease) => lease,
        };
        let now = SystemTime::now();
        let uses = crate::access::AccessTimes::load(&cache, now)?;
        let plan = plan(&cache, mode, &policy, &uses, now, check.as_ref())?;
        Ok(CacheReview::Ready {
            occupancy: plan.occupancy,
            cleanup: plan.cleanup,
            max_idle_seconds: policy.max_idle.as_secs(),
            max_logical_bytes: policy.max_bytes,
            confirmation: plan.confirmation,
        })
    })
    .await
    .map_err(io::Error::other)?
}

pub async fn apply_cache_cleanup(
    cache: PathBuf,
    mode: CacheCleanup,
    policy: CacheGcPolicy,
    reviewed: String,
) -> io::Result<CacheCleanupResult> {
    apply_with_sources(cache, mode, policy, reviewed, None).await
}
pub async fn apply_with_sources(
    cache: PathBuf,
    mode: CacheCleanup,
    policy: CacheGcPolicy,
    reviewed: String,
    check: Option<ReplacementCheck>,
) -> io::Result<CacheCleanupResult> {
    tokio::task::spawn_blocking(move || {
        let _lease = match maintenance_scope(&cache)? {
            Scope::Uninitialized => return Ok(CacheCleanupResult::Uninitialized),
            Scope::Busy => return Ok(CacheCleanupResult::Busy),
            Scope::Owned(lease) => lease,
        };
        let now = SystemTime::now();
        let uses = crate::access::AccessTimes::load(&cache, now)?;
        let plan = plan(&cache, mode, &policy, &uses, now, check.as_ref())?;
        if plan.confirmation.as_deref() != Some(&reviewed) {
            return Ok(CacheCleanupResult::ReviewChanged);
        }
        // All cooperating writers are excluded now. Check the lock directory
        // before creating new claims; never follow unexpected inner links.
        ordinary_entry(&cache.join(".ylmcl/locks"), true)?;
        for candidate in &plan.selected {
            ordinary_entry(&crate::lock::lock_path(&cache, &candidate.sha), false)?;
        }
        let mut report = GcReport::default();
        let mut removed = CacheOccupancy::default();
        for candidate in &plan.selected {
            match delete_candidate(&cache, candidate, &mut report) {
                Ok(true) => removed.add(candidate),
                Ok(false) => {}
                Err(error) => ylmcl_storage::diagnostic!("cache cleanup skipped an entry: {error}"),
            }
        }
        let metadata_cleanup_error = if report.deleted.is_empty() {
            None
        } else {
            prune_state(&cache, &uses)
                .err()
                .map(|error| error.to_string())
        };
        Ok(CacheCleanupResult::Applied {
            removed,
            not_removed: plan.selected.len() - report.deleted.len(),
            locked: report.locked_kept,
            metadata_cleanup_error,
        })
    })
    .await
    .map_err(io::Error::other)?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        FileLease::try_acquire(&cache_use_lease_path(dir.path()), true)
            .unwrap()
            .unwrap();
        dir
    }

    fn filename(ch: char, suffix: &str) -> String {
        format!("{}{suffix}", ch.to_string().repeat(40))
    }

    fn token(review: CacheReview) -> String {
        let CacheReview::Ready {
            confirmation: Some(value),
            ..
        } = review
        else {
            panic!("expected confirmation, got {review:?}")
        };
        value
    }

    #[tokio::test]
    async fn foreign_directory_is_observed_without_creating_cache_state() {
        let dir = tempfile::tempdir().unwrap();
        let blob = dir.path().join(filename('a', ".blob"));
        fs::write(&blob, b"user-owned").unwrap();
        assert!(matches!(
            review_cache(
                dir.path().to_owned(),
                CacheCleanup::Completed,
                Default::default()
            )
            .await
            .unwrap(),
            CacheReview::Uninitialized
        ));
        assert!(matches!(
            apply_cache_cleanup(
                dir.path().to_owned(),
                CacheCleanup::Completed,
                Default::default(),
                "unused".into()
            )
            .await
            .unwrap(),
            CacheCleanupResult::Uninitialized
        ));
        assert_eq!(fs::read(blob).unwrap(), b"user-owned");
        assert!(!dir.path().join(".ylmcl").exists());
    }

    #[tokio::test]
    async fn fresh_content_and_same_length_replacements_require_another_review() {
        let dir = cache();
        let path = dir.path().to_owned();
        let blob = path.join(filename('a', ".blob"));
        fs::write(&blob, b"before").unwrap();
        let before = fs::metadata(&blob).unwrap().modified().unwrap();
        let mode = CacheCleanup::Completed;
        let first = token(
            review_cache(path.clone(), mode, Default::default())
                .await
                .unwrap(),
        );
        fs::rename(&blob, path.join("keep-old-file-identity")).unwrap();
        fs::write(&blob, b"change").unwrap();
        fs::File::options()
            .write(true)
            .open(&blob)
            .unwrap()
            .set_modified(before)
            .unwrap();
        assert!(matches!(
            apply_cache_cleanup(path.clone(), mode, Default::default(), first)
                .await
                .unwrap(),
            CacheCleanupResult::ReviewChanged
        ));
        let second = token(
            review_cache(path.clone(), mode, Default::default())
                .await
                .unwrap(),
        );
        let extra = path.join(filename('b', ".blob"));
        fs::write(&extra, b"new content").unwrap();
        assert!(matches!(
            apply_cache_cleanup(path.clone(), mode, Default::default(), second)
                .await
                .unwrap(),
            CacheCleanupResult::ReviewChanged
        ));
        assert_eq!(fs::read(blob).unwrap(), b"change");
        assert_eq!(fs::read(extra).unwrap(), b"new content");
    }

    #[tokio::test]
    async fn rechecking_a_full_plan_never_substitutes_a_locked_file() {
        let dir = cache();
        let path = dir.path().to_owned();
        let oldest = path.join(filename('a', ".blob"));
        let newer = path.join(filename('b', ".blob"));
        fs::write(&oldest, b"old").unwrap();
        fs::File::options()
            .write(true)
            .open(&oldest)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
        fs::write(&newer, b"new").unwrap();
        let mode = CacheCleanup::Policy;
        let policy = CacheGcPolicy {
            max_bytes: 3,
            ..Default::default()
        };
        let approved = token(
            review_cache(path.clone(), mode, policy.clone())
                .await
                .unwrap(),
        );
        let lock = crate::lock::BlobLock::try_acquire(&path, &"a".repeat(40))
            .unwrap()
            .unwrap();
        let result = apply_cache_cleanup(path, mode, policy, approved)
            .await
            .unwrap();
        assert!(matches!(
            result,
            CacheCleanupResult::Applied {
                not_removed: 1,
                locked: 1,
                ..
            }
        ));
        assert!(oldest.exists() && newer.exists());
        drop(lock);
    }
}
