use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::fs;
use tokio::io::AsyncRead;

use crate::atomic::{absolute_path, atomic_replace, io_error, write_atomic, AtomicFile};
use crate::checksum::{ExpectedSha1, Integrity};
use crate::error::StorageError;
use crate::file_hash::{sha1_file_and_size, sha1_opened};
use crate::file_identity::{self, Identity, Observation};

/// File name of the transaction manifest inside a staging directory.
pub const MANIFEST_FILE_NAME: &str = "manifest.json";
/// Directory that records which entries actually reached their target.
pub const APPLIED_DIR_NAME: &str = ".applied";
/// Prefix of a transaction staging directory.
pub const TRANSACTION_PREFIX: &str = ".ylmcl-txn-";
/// Directory holding staged payloads inside a staging directory.
pub const STAGED_FILES_DIR_NAME: &str = "files";
/// Directory holding pre-replacement backups inside a staging directory.
pub const BACKUP_DIR_NAME: &str = "backup";
const PHYSICAL_BACKUP_DIR_NAME: &str = "physical-backup";
// Older readers may restore over a later edit. Keep v4 journals out of that
// path, while still understanding older manifests without inventing evidence.
const PHYSICAL_WITNESS_VERSION: u32 = 4;
// v5 can carry the new-file witness inline. Older readers must stop instead
// of treating a missing sidecar as proof that a fresh asset was not published.
const INLINE_ASSET_VERSION: u32 = 5;
const MANIFEST_VERSION: u32 = INLINE_ASSET_VERSION;
static TXN_COUNTER: AtomicU64 = AtomicU64::new(0);
static RELOCATION_COUNTER: AtomicU64 = AtomicU64::new(0);
static MANIFEST_NANOS: AtomicU64 = AtomicU64::new(0);
static MANIFEST_WRITES: AtomicU64 = AtomicU64::new(0);
static MANIFEST_TIMING: AtomicBool = AtomicBool::new(false);

/// Enables opt-in timing of manifest rewrites. Disabling resets the counters.
pub fn set_manifest_timing(enabled: bool) {
    if enabled {
        MANIFEST_NANOS.store(0, Ordering::Relaxed);
        MANIFEST_WRITES.store(0, Ordering::Relaxed);
    }
    MANIFEST_TIMING.store(enabled, Ordering::Relaxed);
}

/// Returns `(writes, elapsed_nanos)` collected while timing was enabled.
pub fn manifest_timing() -> (u64, u64) {
    (
        MANIFEST_WRITES.load(Ordering::Relaxed),
        MANIFEST_NANOS.load(Ordering::Relaxed),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum TxnState {
    Staging,
    Applying,
    Committed,
    Aborted,
    RollbackFailed,
    RolledBack,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    relative: PathBuf,
    sha1: String,
    size: u64,
    is_marker: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    remove: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    new_asset: Option<Identity>,
}

impl Entry {
    fn independent_asset(&self) -> bool {
        self.hash_object() || self.new_asset.is_some() && self.inline_candidate()
    }
    // Legacy asset indices also materialize independent, named copies.
    // Their full ancestry is checked separately from the hash buckets.
    fn inline_candidate(&self) -> bool {
        self.hash_object()
            || (!self.is_marker
                && !self.remove
                && self
                    .relative
                    .strip_prefix("assets/virtual")
                    .is_ok_and(|p| p.components().nth(1).is_some())
                && self.sha1.len() == 40
                && self
                    .sha1
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
    }
    fn hash_object(&self) -> bool {
        let hash = &self.sha1;
        !self.is_marker
            && !self.remove
            && hash.len() == 40
            && hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && self.relative.file_name() == Some(hash.as_ref())
            && self.relative.parent().and_then(Path::file_name) == Some(hash[..2].as_ref())
            && self.relative.parent().and_then(Path::parent) == Some(Path::new("assets/objects"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Manifest {
    version: u32,
    id: String,
    target_root: PathBuf,
    marker: Option<PathBuf>,
    entries: Vec<Entry>,
    state: TxnState,
}

/// A durable proof of what is about to change, written before publication.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct AppliedMarker {
    sha1: String,
    existed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    witness: Option<WriteWitness>,
    #[serde(default, rename = "physical", skip_serializing_if = "Option::is_none")]
    legacy_physical: Option<LegacyPhysicalWrite>,
}

// v3 recorded the physical relationship, but not the old payload digest.
// Only legacy removals recorded that digest in the manifest entry itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LegacyPhysicalWrite {
    previous: Identity,
    published: Option<Identity>,
    backup: Identity,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct WriteWitness {
    previous: Option<Identity>,
    /// None means that the operation unlinks the recorded prior object.
    published: Option<Identity>,
    backup: Option<BackupWitness>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct BackupWitness {
    identity: Identity,
    sha1: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryOutcome {
    Cleaned { id: String },
    RolledBack { id: String, files: usize },
    Skipped { id: String, reason: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    pub cleaned: usize,
    pub rolled_back: usize,
    pub skipped: usize,
    pub outcomes: Vec<RecoveryOutcome>,
}

/// A staged, crash-recoverable installation of one instance.
///
/// Artifacts are written and verified inside a sibling staging directory. The
/// JSON marker is the last file to be replaced; until it is in place, the old
/// instance remains the committed state. Already shared files require an
/// independent rollback snapshot. An ordinary single-link replacement may
/// use a temporary hard-link backup.
pub struct InstallTransaction {
    /// Preconditions apply only during a live commit. Recovery undoes applied entries.
    expected: std::collections::HashMap<PathBuf, Option<String>>,
    detach: std::collections::HashMap<PathBuf, Identity>,
    absent_witnesses: Vec<PathBuf>,
    id: String,
    target_root: PathBuf,
    staging_root: PathBuf,
    staging_identity: Identity,
    marker: Option<PathBuf>,
    entries: Vec<Entry>,
    staged_paths: std::collections::HashSet<PathBuf>,
    state: TxnState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Materialization {
    IndependentCopy,
    RefsBlockClone,
}

// A fresh asset uses create_new in the private stage. Its cleanup owner must
// outlive verification of the whole batch, including any failed sibling.
struct PreparedEntry {
    entry: Entry,
    mode: Materialization,
    pending: Option<tempfile::TempPath>,
}

/// The per-target state directory: locks and transaction directories live
/// inside the target root, never beside it.
pub fn state_dir_for(target_root: &Path) -> PathBuf {
    target_root.join(".ylmcl")
}

/// Transaction staging directories directly under `dir`.
pub fn transaction_dirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(TRANSACTION_PREFIX)
                && entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false)
        })
        .map(|entry| entry.path())
        .collect()
}

/// What a leftover transaction directory proves about its commit point.
///
/// The transaction manifest is the only durable record of "this install
/// reached its commit point". Callers must ask this instead of comparing file
/// bytes: two installs of the same version write identical bytes, so content
/// equality cannot tell a finished commit from a half-applied one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitState {
    /// The transaction reached its commit point; its targets are the live ones.
    Committed,
    /// It never reached the commit point; recovery rolls it back.
    Uncommitted,
}

/// Read the durable commit point of transaction `id` under `state_dir`.
///
/// - `Ok(Some(Committed))`: the manifest says the commit finished.
/// - `Ok(Some(Uncommitted))`: no completed decision is proven, either because
///   the manifest says it did not commit or because the leftover directory
///   lacks its manifest. Recovery checks whether that directory has evidence.
/// - `Ok(None)`: there is no such directory; an earlier recovery already
///   settled it and the caller has no record to ask.
/// - `Err`: the manifest exists but cannot be trusted. Callers keep their
///   evidence and refuse to act instead of guessing.
pub fn transaction_commit_state(
    state_dir: &Path,
    id: &str,
) -> Result<Option<CommitState>, StorageError> {
    Ok(match transaction_evidence(state_dir, id)? {
        TransactionEvidence::Absent => None,
        TransactionEvidence::NoManifest => Some(CommitState::Uncommitted),
        TransactionEvidence::Decision(d) => Some(d),
    })
}

pub(crate) enum TransactionEvidence {
    Absent,
    NoManifest,
    Decision(CommitState),
}

pub(crate) fn transaction_evidence(
    state_dir: &Path,
    id: &str,
) -> Result<TransactionEvidence, StorageError> {
    if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err(StorageError::InvalidPath {
            path: state_dir.join(id),
            reason: "transaction id is not a plain directory name",
        });
    }
    let dir = state_dir.join(format!("{}{}", TRANSACTION_PREFIX, id));
    let path = dir.join(MANIFEST_FILE_NAME);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
            return match std::fs::symlink_metadata(&dir) {
                Ok(m) if m.is_dir() => Ok(TransactionEvidence::NoManifest),
                Ok(_) => Err(StorageError::InvalidPath {
                    path: dir,
                    reason: "transaction root is not a directory",
                }),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    Ok(TransactionEvidence::Absent)
                }
                Err(e) => Err(io_error("stat_transaction", dir, e)),
            };
        }
        Err(source) => return Err(io_error("read_transaction_manifest", &path, source)),
    };
    let manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|source| StorageError::Json {
            path: path.clone(),
            source,
        })?;
    if !(1..=MANIFEST_VERSION).contains(&manifest.version) {
        return Err(io_error(
            "read_transaction_manifest_version",
            &path,
            std::io::Error::other(format!(
                "manifest version {} is not supported",
                manifest.version
            )),
        ));
    }
    if manifest.id != id {
        return Err(io_error(
            "read_transaction_manifest_identity",
            &path,
            std::io::Error::other(format!("the manifest names transaction {:?}", manifest.id)),
        ));
    }
    Ok(TransactionEvidence::Decision(match manifest.state {
        TxnState::Committed => CommitState::Committed,
        TxnState::Staging
        | TxnState::Applying
        | TxnState::Aborted
        | TxnState::RollbackFailed
        | TxnState::RolledBack => CommitState::Uncommitted,
    }))
}

/// Path of the staged payload directory inside a staging directory.
pub fn staged_files_dir(staging: &Path) -> PathBuf {
    staging.join(STAGED_FILES_DIR_NAME)
}

/// Path of the backup directory inside a staging directory.
pub fn backup_dir(staging: &Path) -> PathBuf {
    staging.join(BACKUP_DIR_NAME)
}

/// A durable commit receipt. Cleanup is explicit, never performed by Drop.
pub struct CommittedInstall {
    transaction: InstallTransaction,
}
impl CommittedInstall {
    pub async fn cleanup(self) -> Result<(), StorageError> {
        self.transaction.cleanup().await?;
        #[cfg(all(feature = "fault-lab", debug_assertions))]
        interrupt("after-cleanup");
        Ok(())
    }
}

impl InstallTransaction {
    pub async fn begin(target_root: impl Into<PathBuf>) -> Result<Self, StorageError> {
        let target_root = absolute_path(&target_root.into())?;
        let state_dir = state_dir_for(&target_root);
        fs::create_dir_all(&state_dir)
            .await
            .map_err(|source| io_error("create_state_dir", &state_dir, source))?;

        staging_identity(&state_dir)?;
        let id = format!(
            "{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0),
            TXN_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let staging_root = state_dir.join(format!("{}{}", TRANSACTION_PREFIX, id));
        // Never adopt an existing tree on a name collision.
        fs::create_dir(&staging_root)
            .await
            .map_err(|e| io_error("reserve_staging", &staging_root, e))?;
        let staging_identity = staging_identity(&staging_root)?;
        fs::create_dir(staging_root.join(STAGED_FILES_DIR_NAME))
            .await
            .map_err(|source| io_error("create_staging", &staging_root, source))?;
        fs::create_dir(staging_root.join(BACKUP_DIR_NAME))
            .await
            .map_err(|source| io_error("create_staging", &staging_root, source))?;

        let transaction = Self {
            expected: Default::default(),
            detach: Default::default(),
            absent_witnesses: Vec::new(),
            id,
            target_root,
            staging_root,
            staging_identity,
            marker: None,
            entries: Vec::new(),
            staged_paths: Default::default(),
            state: TxnState::Staging,
        };
        // A transaction that has only staged payloads has not touched a single
        // target. The staging directory is disposable, so the manifest is
        // written once, immediately before the first target is replaced.
        Ok(transaction)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn target_root(&self) -> &Path {
        &self.target_root
    }

    /// Only expose material already admitted to this transaction, for
    /// read-only consumers that verify it again (e.g. native extraction).
    pub fn staged_material(&self, relative: &Path) -> Option<PathBuf> {
        self.staged_paths
            .contains(relative)
            .then(|| self.staging_root.join(STAGED_FILES_DIR_NAME).join(relative))
    }

    /// Scratch area on the staging volume.
    ///
    /// Callers that must materialise intermediate files (for example unpacking
    /// a native archive) do it here, then publish each file through
    /// `stage_file`/`stage_part`. The whole staging directory is
    /// discarded on abort or rollback, so nothing here can leak.
    pub fn scratch_dir(&self) -> PathBuf {
        self.staging_root.join("scratch")
    }

    pub async fn stage_file<R: AsyncRead + Unpin>(
        &mut self,
        relative: impl AsRef<Path>,
        reader: &mut R,
        integrity: Integrity,
    ) -> Result<(), StorageError> {
        self.stage_stream(relative.as_ref(), reader, integrity, None)
            .await
    }

    /// Stage independent bytes against both the transaction's Minecraft
    /// SHA-1 and a caller's stronger content identity in the same read.
    pub async fn stage_material<R: AsyncRead + Unpin>(
        &mut self,
        relative: &Path,
        reader: &mut R,
        integrity: Integrity,
        sha256: &str,
    ) -> Result<(), StorageError> {
        self.stage_stream(relative, reader, integrity, Some(sha256))
            .await
    }

    fn admit_prepared(&mut self, prepared: PreparedEntry) -> Materialization {
        let PreparedEntry {
            entry,
            mode,
            mut pending,
        } = prepared;
        if let Some(temp) = pending.as_mut() {
            temp.disable_cleanup(true);
        }
        self.record_entry(entry);
        mode
    }

    /// Materialize a path into the transaction, optionally using independent
    /// ReFS block cloning. Both outcomes verify bytes before being staged.
    pub async fn stage_path(
        &mut self,
        relative: &Path,
        source: &Path,
        integrity: Integrity,
        sha256: Option<&str>,
    ) -> Result<Materialization, StorageError> {
        let prepared = self
            .prepare_path(relative, source, integrity, sha256)
            .await?;
        Ok(self.admit_prepared(prepared))
    }

    /// Prepare already available, distinct content-addressed objects together.
    /// Nothing is added to the transaction until every copy has settled. Other
    /// layouts must take the ordinary single-path route.
    pub async fn try_stage_assets(
        &mut self,
        assets: &[(&Path, &Path, ExpectedSha1)],
    ) -> Result<bool, StorageError> {
        if !(2..=8).contains(&assets.len()) {
            return Ok(false);
        }
        for (i, (relative, _, expected)) in assets.iter().enumerate() {
            let hash = expected.hex();
            let canonical = Path::new("assets/objects").join(&hash[..2]).join(hash);
            if *relative != canonical
                || assets[..i]
                    .iter()
                    .any(|(_, _, earlier)| earlier.digest() == expected.digest())
            {
                return Ok(false);
            }
        }
        let copies = assets.iter().map(|(relative, source, expected)| {
            self.prepare_path(relative, source, Integrity::Sha1(expected.clone()), None)
        });
        let complete = futures_util::future::join_all(copies)
            .await
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        for prepared in complete {
            self.admit_prepared(prepared);
        }
        Ok(true)
    }

    async fn prepare_path(
        &self,
        relative: &Path,
        source: &Path,
        integrity: Integrity,
        sha256: Option<&str>,
    ) -> Result<PreparedEntry, StorageError> {
        self.ensure_staging()?;
        validate_relative(relative, &self.target_root)?;
        self.ensure_unique(relative)?;
        let expected =
            integrity
                .expected_sha1()
                .cloned()
                .ok_or_else(|| StorageError::MissingChecksum {
                    target: self.target_root.join(relative),
                })?;
        let target = self.staging_root.join(STAGED_FILES_DIR_NAME).join(relative);
        if let Some(size) = expected.size().filter(|n| {
            *n <= 64 * 1024
                && sha256.is_none()
                && matches!(self.expected.get(relative), Some(None))
                && !self.detach.contains_key(relative)
        }) {
            let mut entry = Entry {
                relative: relative.to_path_buf(),
                sha1: expected.hex().to_owned(),
                size,
                remove: false,
                is_marker: false,
                new_asset: None,
            };
            if entry.inline_candidate() {
                let src = source.to_path_buf();
                let dest = target.clone();
                let (cleanup, id) = tokio::task::spawn_blocking(move || {
                    prepare_fresh_asset(&src, &dest, &expected, size)
                })
                .await
                .map_err(|e| io_error("stage_object_worker", target, std::io::Error::other(e)))??;
                entry.new_asset = Some(id);
                return Ok(PreparedEntry {
                    entry,
                    mode: Materialization::IndependentCopy,
                    pending: Some(cleanup),
                });
            }
        }
        // Parent creation belongs to the writer: AtomicFile for a stream,
        // or the clone worker after it has established ReFS eligibility.
        let diagnostic = target.clone();
        let input = source.to_owned();
        let staged = target.clone();
        let sha1 = expected.clone();
        let strong = sha256.map(str::to_owned);
        // If the waiter is dropped, the worker returns the temporary cleanup
        // owner. No background copy can publish an entry on its own.
        let prepared = tokio::task::spawn_blocking(move || {
            crate::materialize::prepare(&input, &staged, &sha1, strong.as_deref())
        })
        .await
        .map_err(|e| {
            io_error(
                "prepare_material_worker",
                diagnostic,
                std::io::Error::other(e),
            )
        })??;
        let (mut entry, mode) = match prepared {
            crate::materialize::Prepared::Stream(file) => {
                let entry = self
                    .prepare_stream(relative, &mut fs::File::from_std(file), integrity, sha256)
                    .await?;
                (entry, Materialization::IndependentCopy)
            }
            crate::materialize::Prepared::Cloned { file, bytes } => {
                crate::atomic::publish_staged(file, &target).await?;
                let entry = Entry {
                    relative: relative.to_owned(),
                    sha1: expected.hex().into(),
                    size: bytes,
                    is_marker: false,
                    remove: false,
                    new_asset: None,
                };
                (entry, Materialization::RefsBlockClone)
            }
        };
        if entry.inline_candidate()
            && matches!(self.expected.get(relative), Some(None))
            && !self.detach.contains_key(relative)
        {
            let (_, observed) = observe_file(&target, true).await?;
            if observed.links != 1 {
                return Err(StorageError::PathConflict { path: target });
            }
            entry.new_asset = Some(observed.identity);
        }
        Ok(PreparedEntry {
            entry,
            mode,
            pending: None,
        })
    }

    /// Stage a real, independent replacement for already verified content.
    /// Equal bytes do not satisfy this operation. Only the observed file may
    /// be detached; an external replacement with equal bytes is a conflict.
    /// The caller still owns the instance lease and the decision to detach.
    pub async fn stage_independent(
        &mut self,
        relative: &Path,
        integrity: Integrity,
    ) -> Result<(), StorageError> {
        self.ensure_staging()?;
        validate_relative(relative, &self.target_root)?;
        self.ensure_unique(relative)?;
        let target = self.target_root.join(relative);
        ensure_within_root(
            &self.target_root,
            target.parent().expect("relative transaction path"),
        )
        .await?;
        let sha = integrity
            .expected_sha1()
            .ok_or_else(|| StorageError::MissingChecksum {
                target: target.clone(),
            })?
            .hex()
            .to_owned();
        let (file, observed) = observe_file(&target, true).await?;
        self.stage_file(relative, &mut fs::File::from_std(file), integrity)
            .await?;
        self.require_current(relative, Some(sha))?;
        self.require_observed_file(relative, observed.identity)
    }

    /// A physical transition must replace this exact observed object, even
    /// if the planned replacement has equal bytes.
    pub fn require_observed_file(
        &mut self,
        relative: &Path,
        identity: crate::deployment::Identity,
    ) -> Result<(), StorageError> {
        self.ensure_staging()?;
        validate_relative(relative, &self.target_root)?;
        self.detach.insert(relative.to_owned(), identity);
        Ok(())
    }

    async fn stage_stream<R: AsyncRead + Unpin>(
        &mut self,
        relative: &Path,
        reader: &mut R,
        integrity: Integrity,
        sha256: Option<&str>,
    ) -> Result<(), StorageError> {
        let entry = self
            .prepare_stream(relative, reader, integrity, sha256)
            .await?;
        self.record_entry(entry);
        Ok(())
    }

    async fn prepare_stream<R: AsyncRead + Unpin>(
        &self,
        relative: &Path,
        reader: &mut R,
        integrity: Integrity,
        sha256: Option<&str>,
    ) -> Result<Entry, StorageError> {
        self.ensure_staging()?;
        validate_relative(relative, &self.target_root)?;
        self.ensure_unique(relative)?;
        let Some(expected) = integrity.expected_sha1().cloned() else {
            return Err(StorageError::MissingChecksum {
                target: self.target_root.join(relative),
            });
        };

        let staged = self.staging_root.join(STAGED_FILES_DIR_NAME).join(relative);
        let mut file = AtomicFile::create(&staged, Integrity::Sha1(expected.clone())).await?;
        let copied = if let Some(sha256) = sha256 {
            file.copy_with_sha256(reader, sha256).await?
        } else {
            file.copy_from(reader).await?
        };
        file.commit().await?;

        Ok(Entry {
            relative: relative.to_path_buf(),
            sha1: expected.hex().to_string(),
            size: copied,
            is_marker: false,
            remove: false,
            new_asset: None,
        })
    }

    /// Verify and move a completed, exclusively owned part into the transaction.
    ///
    /// Use transaction scratch or another private file with no writers or
    /// mutable aliases. An earlier validation of a shared cache path is not
    /// enough. A checksum or size mismatch discards the part. Moving across
    /// volumes requires an independent copy, which is verified before staging.
    pub async fn stage_part(
        &mut self,
        relative: impl AsRef<Path>,
        part: impl AsRef<Path>,
        integrity: Integrity,
    ) -> Result<(), StorageError> {
        self.ensure_staging()?;
        let relative = relative.as_ref();
        validate_relative(relative, &self.target_root)?;
        self.ensure_unique(relative)?;
        let Some(expected) = integrity.expected_sha1().cloned() else {
            return Err(StorageError::MissingChecksum {
                target: self.target_root.join(relative),
            });
        };
        let part = absolute_path(part.as_ref())?;

        let target = self.target_root.join(relative);
        let size = match verify_part(&part, &target, &expected).await {
            Ok(size) => size,
            Err(
                error @ (StorageError::SizeMismatch { .. } | StorageError::ChecksumMismatch { .. }),
            ) => {
                let _ = fs::remove_file(&part).await;
                return Err(error);
            }
            Err(error) => return Err(error),
        };

        let staged = self.staging_root.join(STAGED_FILES_DIR_NAME).join(relative);
        if let Some(parent) = staged.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|source| io_error("create_staging", parent, source))?;
        }
        publish_part(&part, &staged, &target, &expected, &self.scratch_dir()).await?;

        self.record_entry(Entry {
            relative: relative.to_path_buf(),
            sha1: expected.hex().to_string(),
            size,
            is_marker: false,
            remove: false,
            new_asset: None,
        });
        Ok(())
    }

    /// Compatibility alias for [Self::stage_part]. Always verifies the private
    /// part itself, even if the source was validated earlier.
    pub async fn stage_part_verified(
        &mut self,
        relative: impl AsRef<Path>,
        part: impl AsRef<Path>,
        integrity: Integrity,
    ) -> Result<(), StorageError> {
        // A cache path is not a capability proving the copied bytes. Verify the
        // private staging copy once before publication, including same-size edits.
        self.stage_part(relative, part, integrity).await
    }

    pub fn require_current(
        &mut self,
        relative: &Path,
        sha1: Option<String>,
    ) -> Result<(), StorageError> {
        self.ensure_staging()?;
        validate_relative(relative, &self.target_root)?;
        self.expected.insert(relative.to_path_buf(), sha1);
        Ok(())
    }

    pub fn require_absent(&mut self, relative: &Path) -> Result<(), StorageError> {
        self.ensure_staging()?;
        validate_relative(relative, &self.target_root)?;
        self.absent_witnesses.push(relative.to_owned());
        Ok(())
    }

    /// Remove only the observed file. The old file moves atomically into the
    /// rollback area; a committed removal does not leave an empty placeholder.
    pub fn stage_remove(&mut self, relative: &Path, sha1: String) -> Result<(), StorageError> {
        self.ensure_staging()?;
        validate_relative(relative, &self.target_root)?;
        self.ensure_unique(relative)?;
        self.require_current(relative, Some(sha1.clone()))?;
        self.record_entry(Entry {
            relative: relative.to_owned(),
            sha1,
            size: 0,
            is_marker: false,
            remove: true,
            new_asset: None,
        });
        Ok(())
    }

    /// Stage local bookkeeping in the same commit, before the one game marker.
    pub async fn stage_metadata<T: Serialize>(
        &mut self,
        relative: &Path,
        value: &T,
    ) -> Result<(), StorageError> {
        self.ensure_staging()?;
        validate_relative(relative, &self.target_root)?;
        self.ensure_unique(relative)?;
        let bytes = serde_json::to_vec(value).map_err(|source| StorageError::Json {
            path: self.target_root.join(relative),
            source,
        })?;
        self.stage_bytes(relative, &bytes, false).await
    }

    pub async fn stage_json<T: Serialize>(
        &mut self,
        relative: impl AsRef<Path>,
        value: &T,
    ) -> Result<(), StorageError> {
        self.ensure_staging()?;
        if self.marker.is_some() {
            return Err(StorageError::TransactionState {
                id: self.id.clone(),
                state: state_name(self.state),
                expected: "no commit marker",
            });
        }
        let relative = relative.as_ref();
        validate_relative(relative, &self.target_root)?;
        self.ensure_unique(relative)?;

        let bytes = serde_json::to_vec_pretty(value).map_err(|source| StorageError::Json {
            path: self.target_root.join(relative),
            source,
        })?;
        self.stage_bytes(relative, &bytes, true).await?;
        self.marker = Some(relative.to_path_buf());
        Ok(())
    }

    async fn stage_bytes(
        &mut self,
        relative: &Path,
        bytes: &[u8],
        is_marker: bool,
    ) -> Result<(), StorageError> {
        let staged = self.staging_root.join(STAGED_FILES_DIR_NAME).join(relative);
        if let Some(parent) = staged.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|source| io_error("create_staging", parent, source))?;
        }
        let mut file = AtomicFile::create_with_sha1(&staged, Integrity::None).await?;
        file.write_all(bytes).await?;
        let sha1 = file.commit_with_sha1().await?;
        self.record_entry(Entry {
            relative: relative.to_path_buf(),
            sha1,
            size: bytes.len() as u64,
            is_marker,
            remove: false,
            new_asset: None,
        });
        Ok(())
    }

    /// Retain durable commit evidence until all external participants settle.
    /// Dropping the receipt intentionally preserves it for crash recovery.
    /// Callers that have no external participant must call
    /// [`CommittedInstall::cleanup`] explicitly after the commit returns.
    pub async fn commit_retained(mut self) -> Result<CommittedInstall, StorageError> {
        if self.state != TxnState::Staging {
            return Err(StorageError::TransactionState {
                id: self.id.clone(),
                state: state_name(self.state),
                expected: "staging",
            });
        }
        if self.marker.is_none() {
            return Err(StorageError::TransactionState {
                id: self.id.clone(),
                state: state_name(self.state),
                expected: "commit marker",
            });
        }

        for relative in &self.absent_witnesses {
            let path = self.target_root.join(relative);
            match fs::symlink_metadata(&path).await {
                Ok(_) => return Err(StorageError::PathConflict { path }),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(source) => return Err(io_error("inspect_witness", &path, source)),
            }
        }
        self.state = TxnState::Applying;
        self.write_manifest().await?;

        // On a cold install the 256 hash buckets have thousands of children.
        // Only use the preflight while all ordinary directory handles remain held.
        let pinned = self.pin_asset_parents().await;
        let (mut ordered, markers): (Vec<_>, Vec<_>) =
            (0..self.entries.len()).partition(|&i| !self.entries[i].is_marker);
        ordered.extend(markers);
        let mut ordered = ordered.into_iter().peekable();
        let mut applied = Vec::with_capacity(self.entries.len());
        while let Some(entry) = ordered.next() {
            let result = if self.entries[entry].independent_asset() {
                self.apply_objects(entry, &mut ordered, &mut applied, pinned.is_some())
                    .await
            } else {
                self.apply_entry(&self.entries[entry], false)
                    .await
                    .map(|()| applied.push(entry))
            };
            if let Err(error) = result {
                if let Err(rollback_error) = self.rollback_entries(&applied).await {
                    self.state = TxnState::RollbackFailed;
                    let _ = self.write_manifest().await;
                    return Err(rollback_error);
                }
                self.state = TxnState::Aborted;
                let _ = self.write_manifest().await;
                // Keep the Aborted manifest until the caller settles external
                // participants. Recovery rolls it back again (idempotent) and
                // removes it; deleting it here would make a natives journal
                // that outlives this call impossible to answer.
                return Err(error);
            }
        }

        // This write is the commit point. If it fails, leave the staging
        // directory in place: recovery sees Applying and restores the backups.
        self.state = TxnState::Committed;
        if let Err(error) = self.write_manifest().await {
            self.state = TxnState::Applying;
            self.rollback_entries(&applied).await?;
            self.state = TxnState::Aborted;
            let _ = self.write_manifest().await;
            return Err(error);
        }
        #[cfg(all(feature = "fault-lab", debug_assertions))]
        interrupt("committed");
        Ok(CommittedInstall { transaction: self })
    }

    pub async fn abort(mut self) -> Result<(), StorageError> {
        if self.state == TxnState::Committed {
            return Err(StorageError::TransactionState {
                id: self.id.clone(),
                state: state_name(self.state),
                expected: "staging",
            });
        }
        self.state = TxnState::Aborted;
        let _ = self.write_manifest().await;
        self.cleanup().await
    }

    /// Scan a state directory (`<target root>/.ylmcl`) for abandoned
    /// transaction directories and make their state consistent. Committed
    /// ones are cleaned. An interrupted write is rolled back only when its
    /// target and backup still agree with the durable write witness.
    ///
    /// Ownership is checked against `state_dir.parent()`, the target root.
    pub async fn recover(state_dir: impl AsRef<Path>) -> Result<RecoveryReport, StorageError> {
        let state_dir = absolute_path(state_dir.as_ref())?;
        let expected_root = state_dir
            .parent()
            .ok_or_else(|| StorageError::InvalidPath {
                path: state_dir.clone(),
                reason: "state directory has no target root",
            })?;
        recover_in(&state_dir, expected_root).await
    }

    /// Keep up to eight independent publications active. A slow rename must
    /// not stop seven other lanes. Do not start new work after a failure, and
    /// settle every outstanding rename before rollback or the version marker.
    async fn apply_objects(
        &self,
        first: usize,
        ordered: &mut std::iter::Peekable<impl Iterator<Item = usize>>,
        applied: &mut Vec<usize>,
        pinned: bool,
    ) -> Result<(), StorageError> {
        use futures_util::{stream::FuturesUnordered, StreamExt};
        let commit =
            |i: usize| async move { (i, self.apply_entry(&self.entries[i], pinned).await) };
        let mut pending = FuturesUnordered::new();
        pending.push(commit(first));
        let mut failure = None;
        loop {
            while failure.is_none() && pending.len() < 8 {
                let Some(i) = ordered.next_if(|&i| self.entries[i].independent_asset()) else {
                    break;
                };
                pending.push(commit(i));
            }
            match pending.next().await {
                Some((i, Ok(()))) => applied.push(i),
                Some((_, Err(e))) => {
                    failure.get_or_insert(e);
                }
                None => return failure.map_or(Ok(()), Err),
            }
        }
    }

    async fn pin_asset_parents(&self) -> Option<Vec<std::fs::File>> {
        #[cfg(not(windows))]
        {
            None
        }
        #[cfg(windows)]
        {
            let mut directories = std::collections::BTreeSet::new();
            let mut n = 0;
            for entry in &self.entries {
                if entry.new_asset.is_some() {
                    if !entry.inline_candidate() {
                        return None;
                    }
                    // Prefix order opens every ancestor before its children.
                    for parent in entry.relative.parent()?.ancestors() {
                        if !directories.insert(parent.to_owned()) {
                            break;
                        }
                        if directories.len() > 512 {
                            return None;
                        }
                    }
                    n += 1;
                }
            }
            if n < 128 {
                return None;
            }
            let root = self.target_root.clone();
            tokio::task::spawn_blocking(move || {
                use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
                use windows_sys::Win32::Storage::FileSystem::{
                    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
                    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
                };
                let mut held = Vec::with_capacity(directories.len());
                for relative in directories {
                    let path = root.join(&relative);
                    if !relative.as_os_str().is_empty() {
                        match std::fs::create_dir(&path) {
                            Ok(()) => {}
                            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                            Err(_) => return None,
                        }
                    }
                    let dir = std::fs::File::options()
                        // Attribute-only opens are exempt from Windows sharing checks.
                        // Request actual directory access or use the full per-file check.
                        .read(true)
                        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                        .open(path)
                        .ok()?;
                    let meta = dir.metadata().ok()?;
                    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                    {
                        return None;
                    }
                    held.push(dir);
                }
                Some(held)
            })
            .await
            .ok()
            .flatten()
        }
    }

    async fn apply_entry(&self, entry: &Entry, pinned: bool) -> Result<(), StorageError> {
        validate_relative(&entry.relative, &self.target_root)?;
        let staged = self
            .staging_root
            .join(STAGED_FILES_DIR_NAME)
            .join(&entry.relative);
        let target = self.target_root.join(&entry.relative);
        let parent = target.parent().expect("relative transaction path");
        if !pinned || entry.new_asset.is_none() {
            fs::create_dir_all(parent)
                .await
                .map_err(|source| io_error("create_target", parent, source))?;
            ensure_within_root(&self.target_root, parent).await?;
        }

        if let Some(id) = entry.new_asset {
            if !entry.inline_candidate()
                || self.detach.contains_key(&entry.relative)
                || !matches!(self.expected.get(&entry.relative), Some(None))
            {
                return Err(StorageError::PathConflict { path: target });
            }
            // The Applying manifest already holds this exact physical identity.
            // A no-replace rename is the only operation this witness authorizes.
            let diagnostic = target.clone();
            tokio::task::spawn_blocking(move || {
                let guard = file_identity::open(&staged, true)
                    .map_err(|e| io_error("open_staged", &staged, e))?;
                let seen = file_identity::observe(&guard)
                    .map_err(|e| io_error("observe_staged", &staged, e))?;
                if seen.identity != id || seen.links != 1 {
                    return Err(StorageError::PathConflict { path: staged });
                }
                check_publish_space(&target)?;
                let result = crate::atomic::rename_noclobber_blocking(&staged, &target);
                drop(guard);
                match result {
                    Err(StorageError::Io { source, .. })
                        if source.kind() == std::io::ErrorKind::AlreadyExists =>
                    {
                        Err(StorageError::PathConflict { path: target })
                    }
                    other => other,
                }
            })
            .await
            .map_err(|e| io_error("publish_new_asset", diagnostic, std::io::Error::other(e)))??;
            #[cfg(any(test, all(feature = "fault-lab", debug_assertions)))]
            interrupt("material");
            return Ok(());
        }

        // On Windows the open handle denies writes through all aliases. It
        // still allows our rename (and does not block OS-wide directory edits).
        let live = observe_optional(&target, true).await?;
        let detach = self.detach.get(&entry.relative);
        let expected = self.expected.get(&entry.relative);
        let mut observed_sha1 = None;
        let live = if let Some((file, seen)) = live {
            if detach.is_some_and(|id| *id != seen.identity) {
                return Err(StorageError::PathConflict { path: target });
            }
            let file = if let Some(expected) = expected {
                let (file, sha1) = sha1_opened(&target, file).await?;
                if expected.as_deref() != Some(sha1.as_str()) {
                    return Err(StorageError::PathConflict { path: target });
                }
                if detach.is_none() && !entry.remove && sha1 == entry.sha1 {
                    return Ok(());
                }
                observed_sha1 = Some(sha1);
                file
            } else {
                file
            };
            Some((file, seen))
        } else {
            if expected.is_some_and(Option::is_some) || detach.is_some() || entry.remove {
                return Err(StorageError::PathConflict { path: target });
            }
            None
        };

        let previous = live.as_ref().map(|(_, seen)| seen.identity);
        let (staged_guard, published) = if entry.remove {
            (None, None)
        } else {
            let (file, seen) = observe_file(&staged, true).await?;
            if seen.links != 1 || Some(seen.identity) == previous {
                return Err(StorageError::PathConflict { path: staged });
            }
            (Some(file), Some(seen.identity))
        };
        let backup_path = self
            .staging_root
            .join(BACKUP_DIR_NAME)
            .join(&entry.relative);
        let mut move_to_backup = false;
        let (previous_guard, backup) = if let Some((file, seen)) = live {
            let parent = backup_path.parent().expect("relative transaction path");
            fs::create_dir_all(parent)
                .await
                .map_err(|source| io_error("create_backup", parent, source))?;
            let may_link = seen.links == 1 && detach.is_none();
            let (guard, saved) = if entry.remove && may_link {
                // A single-link removal can move the exact old file instead
                // of duplicating it. The witness must precede the move.
                move_to_backup = true;
                let Some(sha1) = observed_sha1 else {
                    return Err(StorageError::PathConflict { path: target });
                };
                (
                    file,
                    BackupWitness {
                        identity: seen.identity,
                        sha1,
                    },
                )
            } else if may_link && fs::hard_link(&target, &backup_path).await.is_ok() {
                let (_, saved) = observe_file(&backup_path, false).await?;
                if saved.identity != seen.identity || saved.links != 2 {
                    return Err(StorageError::PathConflict { path: backup_path });
                }
                let (file, sha1) = match observed_sha1 {
                    Some(sha1) => (file, sha1),
                    None => sha1_opened(&target, file).await?,
                };
                (
                    file,
                    BackupWitness {
                        identity: saved.identity,
                        sha1,
                    },
                )
            } else {
                // Shared objects need an independent old copy. Calculate its
                // digest while copying rather than reading the copy back.
                let integrity = match observed_sha1 {
                    Some(sha1) => Integrity::sha1(sha1, None)?,
                    None => Integrity::None,
                };
                let mut guard = fs::File::from_std(file);
                let sha1 = copy_backup(&backup_path, &mut guard, integrity).await?;
                let (_, saved) = observe_file(&backup_path, false).await?;
                if saved.links != 1
                    || saved.identity == seen.identity
                    || published == Some(saved.identity)
                {
                    return Err(StorageError::PathConflict { path: backup_path });
                }
                (
                    guard.into_std().await,
                    BackupWitness {
                        identity: saved.identity,
                        sha1,
                    },
                )
            };
            (Some(guard), Some(saved))
        } else {
            (None, None)
        };

        let applied = self
            .staging_root
            .join(APPLIED_DIR_NAME)
            .join(&entry.relative);
        let marker = AppliedMarker {
            sha1: entry.sha1.clone(),
            existed: previous.is_some(),
            legacy_physical: None,
            witness: Some(WriteWitness {
                previous,
                published,
                backup,
            }),
        };
        let bytes = serde_json::to_vec(&marker).map_err(|source| StorageError::Json {
            path: applied.clone(),
            source,
        })?;
        write_atomic(&applied, &bytes).await?;

        check_publish_space(&target)?;
        require_identity(&target, previous, false).await?;
        if move_to_backup {
            atomic_replace(&target, &backup_path).await?;
        } else if entry.remove {
            fs::remove_file(&target)
                .await
                .map_err(|source| io_error("unlink_shared", &target, source))?;
        } else {
            require_identity(&staged, published, true).await?;
            atomic_replace(&staged, &target).await?;
        }
        drop((previous_guard, staged_guard));
        #[cfg(any(test, all(feature = "fault-lab", debug_assertions)))]
        interrupt(if entry.is_marker {
            "marker"
        } else {
            "material"
        });
        Ok(())
    }

    async fn rollback_entries(&self, entries: &[usize]) -> Result<(), StorageError> {
        check_slot(&self.staging_root, self.staging_identity)?;
        for &index in entries.iter().rev() {
            rollback_entry(
                &self.target_root,
                &self.staging_root,
                &self.entries[index],
                MANIFEST_VERSION,
            )
            .await?;
        }
        Ok(())
    }

    async fn cleanup(&self) -> Result<(), StorageError> {
        cleanup_staging(&self.staging_root, self.staging_identity).await
    }

    fn ensure_staging(&self) -> Result<(), StorageError> {
        if self.state != TxnState::Staging {
            return Err(StorageError::TransactionState {
                id: self.id.clone(),
                state: state_name(self.state),
                expected: "staging",
            });
        }
        Ok(())
    }

    fn ensure_unique(&self, relative: &Path) -> Result<(), StorageError> {
        if self.staged_paths.contains(relative) {
            return Err(StorageError::PathConflict {
                path: self.target_root.join(relative),
            });
        }
        Ok(())
    }

    fn record_entry(&mut self, entry: Entry) {
        self.staged_paths.insert(entry.relative.clone());
        self.entries.push(entry);
    }

    fn manifest(&self) -> Manifest {
        Manifest {
            version: if self.entries.iter().any(|entry| entry.new_asset.is_some()) {
                MANIFEST_VERSION
            } else {
                PHYSICAL_WITNESS_VERSION
            },
            id: self.id.clone(),
            target_root: self.target_root.clone(),
            marker: self.marker.clone(),
            entries: self.entries.clone(),
            state: self.state,
        }
    }

    async fn write_manifest(&self) -> Result<(), StorageError> {
        let started = MANIFEST_TIMING.load(Ordering::Relaxed).then(Instant::now);
        let result = self.write_manifest_untimed().await;
        if let Some(started) = started {
            MANIFEST_NANOS.fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
            MANIFEST_WRITES.fetch_add(1, Ordering::Relaxed);
        }
        result
    }

    async fn write_manifest_untimed(&self) -> Result<(), StorageError> {
        check_slot(&self.staging_root, self.staging_identity)?;
        let path = self.staging_root.join(MANIFEST_FILE_NAME);
        let bytes =
            serde_json::to_vec_pretty(&self.manifest()).map_err(|source| StorageError::Json {
                path: path.clone(),
                source,
            })?;
        let mut file = AtomicFile::create(&path, Integrity::None).await?;
        file.write_all(&bytes).await?;
        file.commit().await
    }
}

fn staging_identity(path: &Path) -> Result<Identity, StorageError> {
    file_identity::directory_identity(path)
        .map_err(|e| io_error("inspect_staging_identity", path, e))?
        .ok_or_else(|| StorageError::PathConflict {
            path: path.to_owned(),
        })
}

fn check_slot(path: &Path, expected: Identity) -> Result<(), StorageError> {
    if staging_identity(path)? != expected {
        return Err(StorageError::PathConflict {
            path: path.to_owned(),
        });
    }
    Ok(())
}

// A transaction can be left before writing a manifest. Only our generated
// <pid>-<nanoseconds>-<counter> name AND a known layout permit disposal of
// nonempty staging in that case. Empty directories need no recursive cleanup.
fn generated_name(path: &Path) -> bool {
    let Some(id) = path
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix(TRANSACTION_PREFIX))
    else {
        return false;
    };
    let mut fields = id.split('-');
    (0..3).all(|_| {
        fields.next().is_some_and(|n| {
            !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && n.parse::<u128>().is_ok()
        })
    }) && fields.next().is_none()
}

fn known_child(name: &std::ffi::OsStr) -> bool {
    matches!(
        name.to_str(),
        Some(
            STAGED_FILES_DIR_NAME
                | BACKUP_DIR_NAME
                | APPLIED_DIR_NAME
                | PHYSICAL_BACKUP_DIR_NAME
                | "scratch"
        )
    )
}

fn redirected(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.is_symlink()
    }
}

// Inspect direct children before rollback as well as before cleanup. A
// renamed player folder, link or unrecognised file is not staging evidence.
fn recovery_slot(path: &Path) -> Result<Identity, StorageError> {
    let identity = staging_identity(path)?;
    let fail = |e| io_error("inspect_recovery_slot", path, e);
    for child in std::fs::read_dir(path).map_err(fail)? {
        let child = child.map_err(fail)?;
        let meta = std::fs::symlink_metadata(child.path()).map_err(fail)?;
        if redirected(&meta)
            || !(meta.is_dir() && known_child(&child.file_name())
                || meta.is_file() && child.file_name() == MANIFEST_FILE_NAME)
        {
            return Err(StorageError::PathConflict { path: child.path() });
        }
    }
    Ok(identity)
}

async fn recover_in(dir: &Path, expected_root: &Path) -> Result<RecoveryReport, StorageError> {
    let mut report = RecoveryReport::default();
    if file_identity::directory_identity(dir)
        .map_err(|e| io_error("inspect_state_dir", dir, e))?
        .is_none()
    {
        return Ok(report);
    }
    let mut reader = match fs::read_dir(dir).await {
        Ok(reader) => reader,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(report),
        Err(source) => return Err(io_error("read_recovery_dir", dir, source)),
    };

    while let Some(entry) = reader
        .next_entry()
        .await
        .map_err(|source| io_error("read_recovery_dir", dir, source))?
    {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with(TRANSACTION_PREFIX) || !path.is_dir() {
            continue;
        }

        let slot = match recovery_slot(&path) {
            Ok(id) => id,
            Err(e) => {
                report.skipped += 1;
                report.outcomes.push(RecoveryOutcome::Skipped {
                    id: name,
                    reason: e.to_string(),
                });
                continue;
            }
        };
        let manifest_path = path.join(MANIFEST_FILE_NAME);
        let mut manifest = match fs::read(&manifest_path).await {
            Ok(bytes) => match serde_json::from_slice::<Manifest>(&bytes) {
                Ok(manifest) => manifest,
                Err(source) => {
                    report.skipped += 1;
                    report.outcomes.push(RecoveryOutcome::Skipped {
                        id: name,
                        reason: format!("invalid manifest: {source}"),
                    });
                    continue;
                }
            },
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                match remove_never_applied(&path, slot).await {
                    Ok(()) => {
                        report.cleaned += 1;
                        report.outcomes.push(RecoveryOutcome::Cleaned { id: name });
                    }
                    Err(error) => {
                        report.skipped += 1;
                        report.outcomes.push(RecoveryOutcome::Skipped {
                            id: name,
                            reason: error.to_string(),
                        });
                    }
                }
                continue;
            }
            Err(source) => {
                report.skipped += 1;
                report.outcomes.push(RecoveryOutcome::Skipped {
                    id: name,
                    reason: format!("cannot read manifest: {source}"),
                });
                continue;
            }
        };

        // An unknown format is not garbage: it may describe a transaction this
        // build cannot safely interpret. Keep the directory for a newer
        // recovery path instead of deleting its backups.
        if !(1..=MANIFEST_VERSION).contains(&manifest.version) {
            report.skipped += 1;
            report.outcomes.push(RecoveryOutcome::Skipped {
                id: manifest.id,
                reason: format!(
                    "unsupported manifest version {}; the transaction was kept for manual recovery",
                    manifest.version
                ),
            });
            continue;
        }

        if name.strip_prefix(TRANSACTION_PREFIX) != Some(manifest.id.as_str()) {
            report.skipped += 1;
            report.outcomes.push(RecoveryOutcome::Skipped {
                id: name,
                reason: "transaction directory and manifest IDs disagree".into(),
            });
            continue;
        }
        if !same_root(&manifest.target_root, expected_root) {
            report.skipped += 1;
            report.outcomes.push(RecoveryOutcome::Skipped {
                id: manifest.id,
                reason: "manifest target root does not match the recovery directory".to_string(),
            });
            continue;
        }
        // An unsafe entry can never be executed: rollback would touch a path
        // outside the target root. Keep the transaction intact and report it as
        // skipped so the caller can quarantine it instead of blocking every
        // later install on a recovery error.
        if let Err(error) = validate_manifest_entries(&manifest) {
            report.skipped += 1;
            report.outcomes.push(RecoveryOutcome::Skipped {
                id: manifest.id,
                reason: format!(
                    "the manifest contains an unsafe entry ({error}); the transaction was kept for quarantine"
                ),
            });
            continue;
        }

        // Only the recorded state proves that this transaction reached its
        // commit point. A target marker with the expected bytes can be left
        // over from an earlier, complete install of the same version; treating
        // it as proof would delete the backups of a half-applied transaction.
        let result = match manifest.state {
            TxnState::Committed => Ok(RecoveryOutcome::Cleaned {
                id: manifest.id.clone(),
            }),
            TxnState::RolledBack => Ok(RecoveryOutcome::RolledBack {
                id: manifest.id.clone(),
                files: 0,
            }),
            _ => rollback_and_record_completion(&mut manifest, &path)
                .await
                .map(|files| {
                    if files != 0 {
                        report.rolled_back += 1;
                    }
                    RecoveryOutcome::RolledBack {
                        id: manifest.id.clone(),
                        files,
                    }
                }),
        };
        let result = match result {
            Ok(outcome) => cleanup_staging(&path, slot).await.map(|()| outcome),
            failed => failed,
        };
        match result {
            Ok(outcome) => {
                report.cleaned += 1;
                report.outcomes.push(outcome);
            }
            Err(error) => {
                report.skipped += 1;
                report.outcomes.push(RecoveryOutcome::Skipped {
                    id: manifest.id,
                    reason: error.to_string(),
                });
            }
        }
    }

    Ok(report)
}

async fn rollback_and_record_completion(
    manifest: &mut Manifest,
    path: &Path,
) -> Result<usize, StorageError> {
    let restored = rollback_manifest(manifest, path).await?;
    // Cleanup can itself be interrupted. Persist the fact that no target
    // needs more rollback before removing any remaining witnesses.
    manifest.state = TxnState::RolledBack;
    manifest.version = manifest.version.max(PHYSICAL_WITNESS_VERSION);
    let manifest_path = path.join(MANIFEST_FILE_NAME);
    let bytes = serde_json::to_vec(manifest).map_err(|source| StorageError::Json {
        path: manifest_path.clone(),
        source,
    })?;
    write_atomic(&manifest_path, &bytes).await?;
    Ok(restored)
}

/// Only pristine staging may be discarded without a manifest.
async fn remove_never_applied(path: &Path, slot: Identity) -> Result<(), StorageError> {
    if !generated_name(path) {
        check_slot(path, slot)?;
        return fs::remove_dir(path)
            .await
            .map_err(|e| io_error("remove_empty_slot", path, e));
    }
    for name in [APPLIED_DIR_NAME, BACKUP_DIR_NAME, PHYSICAL_BACKUP_DIR_NAME] {
        let evidence = path.join(name);
        let mut entries = match fs::read_dir(&evidence).await {
            Ok(entries) => entries,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => continue,
            Err(source) => return Err(io_error("inspect_orphan_transaction", &evidence, source)),
        };
        if entries
            .next_entry()
            .await
            .map_err(|source| io_error("inspect_orphan_transaction", &evidence, source))?
            .is_some()
        {
            return Err(StorageError::PathConflict { path: evidence });
        }
    }
    cleanup_staging(path, slot).await
}

async fn cleanup_staging(path: &Path, slot: Identity) -> Result<(), StorageError> {
    check_slot(path, slot)?;
    let mut entries = match fs::read_dir(path).await {
        Ok(entries) => entries,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(source) => return Err(io_error("scan_staging_cleanup", path, source)),
    };
    // Snapshot direct children before removing any of them: the filesystem
    // need not enumerate a directory deterministically while it is changing.
    let mut children = Vec::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|source| io_error("read_staging_cleanup", path, source))?
    {
        let meta = fs::symlink_metadata(entry.path())
            .await
            .map_err(|e| io_error("inspect_cleanup", entry.path(), e))?;
        if redirected(&meta)
            || !(meta.is_file() && entry.file_name() == MANIFEST_FILE_NAME
                || meta.is_dir() && known_child(&entry.file_name()))
        {
            return Err(StorageError::PathConflict { path: entry.path() });
        }
        if entry.file_name() != MANIFEST_FILE_NAME {
            children.push(entry);
        }
    }
    drop(entries);
    for entry in children {
        let child = entry.path();
        let kind = entry
            .file_type()
            .await
            .map_err(|source| io_error("inspect_staging_child", &child, source))?;
        let cleanup = if kind.is_dir() {
            fs::remove_dir_all(&child).await
        } else {
            fs::remove_file(&child).await
        };
        if let Err(source) = cleanup {
            if source.kind() != std::io::ErrorKind::NotFound {
                return Err(io_error("cleanup_staging_child", &child, source));
            }
        }
    }
    // The commit decision is the last entry removed. An empty directory
    // left by a crash can be cleaned without guessing that a publish happened.
    let manifest = path.join(MANIFEST_FILE_NAME);
    if let Err(source) = fs::remove_file(&manifest).await {
        if source.kind() != std::io::ErrorKind::NotFound {
            return Err(io_error("remove_settled_manifest", &manifest, source));
        }
    }
    #[cfg(any(test, all(feature = "fault-lab", debug_assertions)))]
    interrupt("empty-staging");
    match fs::remove_dir(path).await {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(io_error("cleanup_staging", path, source)),
    }
}

fn state_name(state: TxnState) -> &'static str {
    match state {
        TxnState::Staging => "staging",
        TxnState::Applying => "applying",
        TxnState::Committed => "committed",
        TxnState::Aborted => "aborted",
        TxnState::RollbackFailed => "rollback_failed",
        TxnState::RolledBack => "rolled_back",
    }
}

/// Compare two spellings of the same directory.
///
/// The orchestrator canonicalizes its root before writing a transaction, which
/// on Windows adds an extended-length (`\\?\`) prefix, while other callers pass a
/// plain absolute path. Canonicalize both sides when possible so recovery does
/// not mistake a path spelling difference for a foreign transaction.
fn same_root(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    let canonical =
        |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    canonical(left) == canonical(right)
}

fn validate_relative(relative: &Path, target_root: &Path) -> Result<(), StorageError> {
    if relative.as_os_str().is_empty() {
        return Err(StorageError::InvalidPath {
            path: target_root.join(relative),
            reason: "relative path is empty",
        });
    }
    for component in relative.components() {
        match component {
            Component::Normal(part) => validate_component(part, target_root, relative)?,
            _ => {
                return Err(StorageError::InvalidPath {
                    path: target_root.join(relative),
                    reason: "path must be relative and must not contain . or ..",
                });
            }
        }
    }
    Ok(())
}

/// Reject names Windows would reinterpret as something other than one file.
///
/// A colon opens an alternate data stream, a trailing dot or space collapses
/// into the same name, and device names (`CON`, `NUL`, `COM1`, ...) address a
/// device instead of a file. These aliases are why a lexically "safe" relative
/// path can still write somewhere the plan never named.
fn validate_component(
    part: &std::ffi::OsStr,
    target_root: &Path,
    relative: &Path,
) -> Result<(), StorageError> {
    let Some(name) = part.to_str() else {
        return Err(StorageError::InvalidPath {
            path: target_root.join(relative),
            reason: "path component is not valid UTF-8",
        });
    };
    let invalid = |reason: &'static str| StorageError::InvalidPath {
        path: target_root.join(relative),
        reason,
    };
    if name.contains(':') {
        return Err(invalid(
            "path component contains a colon or alternate data stream",
        ));
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err(invalid("path component ends with a space or dot"));
    }
    if name.chars().any(|value| (value as u32) < 0x20) {
        return Err(invalid("path component contains a control character"));
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ((stem.starts_with("COM") || stem.starts_with("LPT"))
        && (matches!(stem.as_bytes().get(3..), Some([b'0'..=b'9']))
            || matches!(stem.get(3..), Some("¹" | "²" | "³"))));
    if reserved {
        return Err(invalid("path component is a reserved Windows device name"));
    }
    Ok(())
}

fn validate_manifest_entries(manifest: &Manifest) -> Result<(), StorageError> {
    for entry in &manifest.entries {
        validate_relative(&entry.relative, &manifest.target_root)?;
        if entry.new_asset.is_some()
            && (manifest.version < INLINE_ASSET_VERSION || !entry.inline_candidate())
        {
            return Err(StorageError::PathConflict {
                path: manifest.target_root.join(&entry.relative),
            });
        }
    }
    if let Some(marker) = &manifest.marker {
        validate_relative(marker, &manifest.target_root)?;
    }
    Ok(())
}

async fn rollback_manifest(manifest: &Manifest, staging: &Path) -> Result<usize, StorageError> {
    validate_manifest_entries(manifest)?;
    let mut restored = 0;
    for entry in manifest.entries.iter().rev() {
        if rollback_entry(&manifest.target_root, staging, entry, manifest.version).await? {
            restored += 1;
            #[cfg(any(test, all(feature = "fault-lab", debug_assertions)))]
            interrupt("recovery");
        }
    }
    Ok(restored)
}

async fn rollback_entry(
    target_root: &Path,
    staging_root: &Path,
    entry: &Entry,
    version: u32,
) -> Result<bool, StorageError> {
    validate_relative(&entry.relative, target_root)?;
    let applied = staging_root.join(APPLIED_DIR_NAME).join(&entry.relative);
    let target = target_root.join(&entry.relative);
    let backup = staging_root.join(BACKUP_DIR_NAME).join(&entry.relative);
    let staged = staging_root
        .join(STAGED_FILES_DIR_NAME)
        .join(&entry.relative);
    let parent = target.parent().expect("relative transaction path");
    if let Some(published) = entry.new_asset {
        if version < INLINE_ASSET_VERSION || !entry.inline_candidate() {
            return Err(StorageError::PathConflict { path: target });
        }
        // This operation has no predecessor and never writes a sidecar.
        // Refuse contradictory evidence instead of discarding a backup.
        for path in [&applied, &backup] {
            match fs::symlink_metadata(path).await {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io_error("inspect_asset_evidence", path, e)),
                Ok(_) => {
                    return Err(StorageError::PathConflict {
                        path: path.to_owned(),
                    })
                }
            }
        }
        // A failed no-replace rename leaves our object at the private name.
        // In particular, a competing file at the destination is never ours.
        if let Some((_, seen)) = observe_optional(&staged, false).await? {
            return if seen.identity == published && seen.links == 1 {
                Ok(false)
            } else {
                Err(StorageError::PathConflict { path: staged })
            };
        }
        let live = observe_optional(&target, true).await?;
        if live.is_none() {
            return Ok(false);
        }
        ensure_within_root(target_root, parent).await?;
        let guard = require_published(&target, entry, Some(published), live).await?;
        require_identity(&target, Some(published), true).await?;
        fs::remove_file(&target)
            .await
            .map_err(|e| io_error("remove_new_file", &target, e))?;
        drop(guard);
        return Ok(true);
    }
    let marker =
        match fs::read(&applied).await {
            Ok(bytes) => Some(serde_json::from_slice::<AppliedMarker>(&bytes).map_err(
                |source| StorageError::Json {
                    path: applied.clone(),
                    source,
                },
            )?),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => None,
            Err(source) => return Err(io_error("read_applied_marker", &applied, source)),
        };
    let backup_file = observe_optional(&backup, true).await?;
    if backup_file.is_some() {
        ensure_within_root(
            staging_root,
            backup.parent().expect("relative transaction path"),
        )
        .await?;
    }
    if marker.is_none()
        && backup_file.is_none()
        && !entry.remove
        && observe_optional(&staged, false).await?.is_some()
        && (version >= PHYSICAL_WITNESS_VERSION
            || observe_optional(
                &staging_root
                    .join(PHYSICAL_BACKUP_DIR_NAME)
                    .join(&entry.relative),
                false,
            )
            .await?
            .is_none())
    {
        // A staged payload with no write evidence is not ours to roll back.
        // Its target might already be occupied by a user-created directory.
        return Ok(false);
    }
    let mut live = observe_optional(&target, true).await?;
    if live.is_some() {
        ensure_within_root(target_root, parent).await?;
    }
    if version < PHYSICAL_WITNESS_VERSION {
        let old_physical = staging_root
            .join(PHYSICAL_BACKUP_DIR_NAME)
            .join(&entry.relative);
        let old_physical_file = observe_optional(&old_physical, true).await?;
        if entry.remove {
            let saved = match (backup_file, old_physical_file, marker.as_ref()) {
                // v1–v3 ordinary removal moved the old name without an
                // applied marker. The planned removal already carried SHA-1.
                (Some((file, seen)), None, None) => Some((backup, file, seen)),
                (None, Some((file, seen)), Some(marker))
                    if marker.existed
                        && marker.sha1 == entry.sha1
                        && marker.legacy_physical.as_ref().is_some_and(|witness| {
                            witness.published.is_none()
                                && witness.previous != witness.backup
                                && witness.backup == seen.identity
                        }) =>
                {
                    Some((old_physical, file, seen))
                }
                (None, None, _) => None,
                _ => return Err(StorageError::PathConflict { path: target }),
            };
            if let Some((path, file, seen)) = saved {
                if live.is_some() || seen.links != 1 {
                    return Err(StorageError::PathConflict { path: target });
                }
                ensure_within_root(
                    staging_root,
                    path.parent().expect("relative transaction path"),
                )
                .await?;
                let (guard, sha1) = sha1_opened(&path, file).await?;
                if sha1 != entry.sha1 {
                    return Err(StorageError::PathConflict { path });
                }
                ensure_within_root(target_root, parent).await?;
                require_identity(&path, Some(seen.identity), true).await?;
                require_identity(&target, None, true).await?;
                atomic_replace(&path, &target).await?;
                drop(guard);
                return Ok(true);
            }
            // A preexisting or earlier-restored target is not ours to change.
            if live.is_some() {
                return Ok(false);
            }
            return Err(StorageError::PathConflict { path: target });
        }
        // Earlier journals can still be retired when they need no mutation.
        // Absence of a saved digest or a published identity means an
        // ambiguous replacement must be left for manual inspection.
        let staged_present = observe_optional(&staged, false).await?.is_some();
        if old_physical_file.is_some()
            || ((backup_file.is_some()
                || marker
                    .as_ref()
                    .is_some_and(|m| !m.existed && live.is_some()))
                && !staged_present)
        {
            return Err(StorageError::PathConflict { path: target });
        }
        return Ok(false);
    }

    let Some(marker) = marker else {
        // With no durable witness, only a still-staged replacement (or a
        // never-started removal) is clearly untouched. Never discard a backup
        // when the marker has been lost or the stage is already gone.
        if backup_file.is_some()
            || (entry.remove && live.is_none())
            || (!entry.remove && observe_optional(&staged, false).await?.is_none())
        {
            return Err(StorageError::PathConflict { path: target });
        }
        return Ok(false);
    };
    let Some(witness) = marker.witness else {
        return Err(StorageError::PathConflict { path: applied });
    };
    if marker.sha1 != entry.sha1
        || marker.existed != witness.previous.is_some()
        || marker.existed != witness.backup.is_some()
        || entry.remove == witness.published.is_some()
        || witness
            .published
            .is_some_and(|id| Some(id) == witness.previous)
    {
        return Err(StorageError::PathConflict { path: applied });
    }

    if let Some(saved) = &witness.backup {
        let current = live.as_ref().map(|(_, seen)| seen.identity);
        if current == witness.previous || (current == Some(saved.identity) && backup_file.is_none())
        {
            // Never applied, or an earlier recovery completed the rename.
            // Even a subsequent edit of that object is not ours to overwrite.
            return Ok(false);
        }
        let Some((backup_file, seen)) = backup_file else {
            return Err(StorageError::PathConflict { path: backup });
        };
        if seen.identity != saved.identity || seen.links != 1 {
            return Err(StorageError::PathConflict { path: backup });
        }
        let (backup_guard, sha1) = sha1_opened(&backup, backup_file).await?;
        if sha1 != saved.sha1 {
            return Err(StorageError::PathConflict { path: backup });
        }
        let target_guard =
            require_published(&target, entry, witness.published, live.take()).await?;
        ensure_within_root(target_root, parent).await?;
        require_identity(&backup, Some(saved.identity), true).await?;
        require_identity(&target, witness.published, true).await?;
        atomic_replace(&backup, &target).await?;
        drop((target_guard, backup_guard));
        return Ok(true);
    }

    if backup_file.is_some() {
        return Err(StorageError::PathConflict { path: backup });
    }
    if live.is_none() {
        // A new-file publish never happened, or an earlier recovery removed it.
        return Ok(false);
    }
    let target_guard = require_published(&target, entry, witness.published, live).await?;
    require_identity(&target, witness.published, true).await?;
    fs::remove_file(&target)
        .await
        .map_err(|source| io_error("remove_new_file", &target, source))?;
    drop(target_guard);
    Ok(true)
}

/// Read bytes from the identified object, not from a second path lookup.
async fn require_published(
    path: &Path,
    entry: &Entry,
    published: Option<Identity>,
    live: Option<(std::fs::File, Observation)>,
) -> Result<Option<std::fs::File>, StorageError> {
    match (published, live) {
        (None, None) => Ok(None),
        (Some(id), Some((file, seen))) if seen.identity == id && seen.links == 1 => {
            let (guard, sha1) = sha1_opened(path, file).await?;
            if sha1 == entry.sha1 {
                Ok(Some(guard))
            } else {
                Err(StorageError::PathConflict {
                    path: path.to_owned(),
                })
            }
        }
        _ => Err(StorageError::PathConflict {
            path: path.to_owned(),
        }),
    }
}

async fn observe_optional(
    path: &Path,
    deny_write: bool,
) -> Result<Option<(std::fs::File, Observation)>, StorageError> {
    match observe_file(path, deny_write).await {
        Ok(seen) => Ok(Some(seen)),
        Err(StorageError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

async fn require_identity(
    path: &Path,
    expected: Option<Identity>,
    independent: bool,
) -> Result<(), StorageError> {
    match (expected, observe_optional(path, false).await?) {
        (None, None) => Ok(()),
        (Some(id), Some((_, seen))) if seen.identity == id && (!independent || seen.links == 1) => {
            Ok(())
        }
        _ => Err(StorageError::PathConflict {
            path: path.to_owned(),
        }),
    }
}

async fn observe_file(
    path: &Path,
    deny_write: bool,
) -> Result<(std::fs::File, Observation), StorageError> {
    let path = path.to_owned();
    let diagnostic = path.clone();
    tokio::task::spawn_blocking(move || {
        let file = file_identity::open(&path, deny_write)?;
        let seen = file_identity::observe(&file)?;
        Ok((file, seen))
    })
    .await
    .map_err(|error| {
        io_error(
            "observe_file_worker",
            &diagnostic,
            std::io::Error::other(error),
        )
    })?
    .map_err(|error| io_error("observe_file", diagnostic, error))
}

async fn copy_backup(
    backup: &Path,
    source: &mut fs::File,
    integrity: Integrity,
) -> Result<String, StorageError> {
    let mut copy = AtomicFile::create_with_sha1(backup, integrity).await?;
    copy.copy_from(source).await?;
    copy.commit_with_sha1().await
}

/// Move a verified part file into the staging tree.
///
/// A rename is the fast path, but it only works when the part and the staging
/// directory are on the same volume. When the caller chose an external cache on
/// another drive, copy the bytes into a temporary file on the staging volume
/// first and rename that within the volume. The original part is removed only
/// after the staged copy is durable.
async fn publish_part(
    part: &Path,
    staged: &Path,
    target: &Path,
    expected: &ExpectedSha1,
    scratch: &Path,
) -> Result<(), StorageError> {
    sync_part(part).await?;
    match atomic_replace(part, staged).await {
        Ok(()) => Ok(()),
        Err(_) => copy_part_for_publish(part, staged, target, expected, scratch).await,
    }
}

async fn sync_part(part: &Path) -> Result<(), StorageError> {
    fs::OpenOptions::new()
        .write(true)
        .open(part)
        .await
        .map_err(|source| io_error("open_staged_for_sync", part, source))?
        .sync_all()
        .await
        .map_err(|source| io_error("sync_staged", part, source))
}

async fn copy_part_for_publish(
    part: &Path,
    staged: &Path,
    target: &Path,
    expected: &ExpectedSha1,
    scratch: &Path,
) -> Result<(), StorageError> {
    fs::create_dir_all(scratch)
        .await
        .map_err(|source| io_error("create_scratch", scratch, source))?;
    let id = RELOCATION_COUNTER.fetch_add(1, Ordering::Relaxed);
    // Scratch is separate from the staged namespace: no legal install path
    // can collide with a temporary copy.
    let incoming = scratch.join(format!("relocated-{id}"));
    let result = async {
        fs::copy(part, &incoming)
            .await
            .map_err(|source| io_error("copy_from_other_volume", &incoming, source))?;
        // Copying opens a new source handle. The earlier verification belongs
        // to the part, not the destination of this copy.
        verify_part(&incoming, target, expected).await?;
        sync_part(&incoming).await?;
        atomic_replace(&incoming, staged).await
    }
    .await;
    if result.is_ok() {
        let _ = fs::remove_file(part).await;
    } else {
        let _ = fs::remove_file(&incoming).await;
    }
    result
}

// The private transaction is itself a stage. For a new asset
// there is no older staged target to replace. Create the independent file once,
// using the very handle that supplies its durable identity. The worker can
// never publish to the game root, even if its waiter vanishes.
fn prepare_fresh_asset(
    source: &Path,
    target: &Path,
    expected: &ExpectedSha1,
    size: u64,
) -> Result<(tempfile::TempPath, Identity), StorageError> {
    use std::io::{Read, Write};
    let file =
        std::fs::File::open(source).map_err(|e| io_error("open_material_source", source, e))?;
    let mut data = Vec::with_capacity(size as usize + 1);
    file.take(size + 1)
        .read_to_end(&mut data)
        .map_err(|e| io_error("read_source", source, e))?;
    if data.len() as u64 != size {
        return Err(StorageError::SizeMismatch {
            target: target.into(),
            expected: size,
            actual: data.len() as u64,
        });
    }
    let actual = crate::sha1_digest(&data);
    if expected.digest() != actual {
        return Err(StorageError::ChecksumMismatch {
            target: target.into(),
            expected: expected.hex().to_owned(),
            actual: hex::encode(actual),
        });
    }
    let parent = target.parent().expect("canonical asset");
    std::fs::create_dir_all(parent).map_err(|e| io_error("create_staging", parent, e))?;
    let mut out = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|e| io_error("create_staged_asset", target, e))?;
    let cleanup = tempfile::TempPath::try_from_path(target.to_owned())
        .map_err(|e| io_error("guard_staged_asset", target, e))?;
    out.write_all(&data)
        .map_err(|e| io_error("write_staged_asset", target, e))?;
    out.sync_all()
        .map_err(|e| io_error("sync_staged_asset", target, e))?;
    let seen =
        file_identity::observe(&out).map_err(|e| io_error("observe_staged_asset", target, e))?;
    if seen.links != 1 {
        return Err(StorageError::PathConflict {
            path: target.to_owned(),
        });
    }
    Ok((cleanup, seen.identity))
}

fn check_publish_space(_target: &Path) -> Result<(), StorageError> {
    #[cfg(all(feature = "fault-lab", debug_assertions))]
    if std::env::var_os("YLMCL_TXN_TEST_CRASH").as_deref() == Some("disk-full".as_ref()) {
        return Err(io_error(
            "publish_material",
            _target,
            std::io::Error::new(std::io::ErrorKind::StorageFull, "fault-lab: disk full"),
        ));
    }
    Ok(())
}

/// Reject a target parent that resolves outside the target root.
///
/// `validate_relative` is lexical; a junction or symlink created below the
/// root can still redirect a perfectly ordinary relative path outside. Only the
/// canonical parent and canonical root are compared, so a link that stays
/// inside the root remains valid.
async fn ensure_within_root(root: &Path, path: &Path) -> Result<(), StorageError> {
    let root = fs::canonicalize(root)
        .await
        .map_err(|source| io_error("canonicalize_root", root, source))?;
    let path = fs::canonicalize(path)
        .await
        .map_err(|source| io_error("canonicalize_target", path, source))?;
    if !path.starts_with(&root) {
        return Err(StorageError::InvalidPath {
            path,
            reason: "path resolves outside the target root",
        });
    }
    Ok(())
}

async fn verify_part(
    path: &Path,
    target: &Path,
    expected: &ExpectedSha1,
) -> Result<u64, StorageError> {
    let (actual, size) = sha1_file_and_size(path).await?;
    if let Some(expected_size) = expected.size() {
        if size != expected_size {
            return Err(StorageError::SizeMismatch {
                target: target.to_owned(),
                expected: expected_size,
                actual: size,
            });
        }
    }
    if actual != expected.hex() {
        return Err(StorageError::ChecksumMismatch {
            target: target.to_owned(),
            expected: expected.hex().to_owned(),
            actual,
        });
    }
    Ok(size)
}

#[cfg(any(test, all(feature = "fault-lab", debug_assertions)))]
fn interrupt(point: &str) {
    if std::env::var_os("YLMCL_TXN_TEST_CRASH").as_deref() == Some(point.as_ref()) {
        // A pack installation commits its private candidate before the
        // game revision. Fault tests can target the latter independently.
        static HIT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let nth = std::env::var("YLMCL_TXN_TEST_NTH")
            .ok()
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(1);
        if HIT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1 == nth {
            std::process::exit(73);
        }
    }
}

#[cfg(test)]
#[path = "install_crash_tests.rs"]
mod crash_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checksum::sha1_hex;
    use serde_json::json;
    use std::fs;
    use tempfile::tempdir_in;

    fn test_dir() -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
        fs::create_dir_all(&base).unwrap();
        tempdir_in(base).unwrap()
    }

    #[tokio::test]
    async fn a_relocated_part_is_verified_before_it_can_replace_staged_bytes() {
        let dir = test_dir();
        let part = dir.path().join("part");
        let target = dir.path().join("live");
        let staged = dir.path().join("staged");
        let scratch = dir.path().join("scratch");
        fs::write(&target, b"live").unwrap();
        fs::write(&staged, b"prior").unwrap();
        let expected = ExpectedSha1::of_bytes(b"data");

        // Model the bytes returned by a fresh copy operation independently
        // of what the initial part verification observed.
        fs::write(&part, b"edit").unwrap();
        let error = copy_part_for_publish(&part, &staged, &target, &expected, &scratch)
            .await
            .unwrap_err();
        assert!(
            matches!(error, StorageError::ChecksumMismatch { target: path, .. } if path == target)
        );
        assert_eq!(fs::read(&staged).unwrap(), b"prior");
        assert_eq!(fs::read(&part).unwrap(), b"edit");
        assert!(fs::read_dir(&scratch).unwrap().next().is_none());

        fs::write(&part, b"data").unwrap();
        copy_part_for_publish(&part, &staged, &target, &expected, &scratch)
            .await
            .unwrap();
        assert_eq!(fs::read(&staged).unwrap(), b"data");
        assert_eq!(fs::read(&target).unwrap(), b"live");
        assert!(!part.exists());
        assert!(fs::read_dir(&scratch).unwrap().next().is_none());
    }

    #[tokio::test]
    async fn same_bytes_can_become_an_independent_file_without_touching_the_other_link() {
        let dir = test_dir();
        let root = dir.path();
        let target = root.join("mod.jar");
        let alias = root.join("second.jar");
        fs::write(&target, b"same").unwrap();
        fs::hard_link(&target, &alias).unwrap();
        let (_, before) = observe_file(&target, false).await.unwrap();
        let mut tx = InstallTransaction::begin(root).await.unwrap();
        tx.stage_independent(
            Path::new("mod.jar"),
            Integrity::Sha1(ExpectedSha1::of_bytes(b"same")),
        )
        .await
        .unwrap();
        tx.stage_json("version.json", &json!({})).await.unwrap();
        tx.commit_retained().await.unwrap().cleanup().await.unwrap();
        let (_, after) = observe_file(&target, false).await.unwrap();
        assert_eq!(after.links, 1);
        assert_ne!(after.identity, before.identity);
        assert_eq!(fs::read(&target).unwrap(), b"same");
        fs::write(&target, b"only this instance").unwrap();
        assert_eq!(fs::read(&alias).unwrap(), b"same");
    }

    #[tokio::test]
    async fn detach_refuses_a_same_byte_replacement_after_staging() {
        let dir = test_dir();
        let root = dir.path();
        let target = root.join("mod.jar");
        let alias = root.join("second.jar");
        let external = root.join("external");
        fs::write(&target, b"same").unwrap();
        fs::hard_link(&target, &alias).unwrap();
        let mut tx = InstallTransaction::begin(root).await.unwrap();
        tx.stage_independent(
            Path::new("mod.jar"),
            Integrity::Sha1(ExpectedSha1::of_bytes(b"same")),
        )
        .await
        .unwrap();
        tx.stage_json("version.json", &json!({})).await.unwrap();
        fs::write(&external, b"same").unwrap();
        let replacement = observe_file(&external, false).await.unwrap().1.identity;
        atomic_replace(&external, &target).await.unwrap();
        assert!(matches!(
            tx.commit_retained().await,
            Err(StorageError::PathConflict { .. })
        ));
        assert_eq!(
            observe_file(&target, false).await.unwrap().1.identity,
            replacement
        );
        assert!(!root.join("version.json").exists());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn shared_snapshot_does_not_copy_while_another_link_is_open_for_write() {
        let dir = test_dir();
        let root = dir.path();
        let target = root.join("mod.jar");
        let alias = root.join("second.jar");
        fs::write(&target, b"old").unwrap();
        fs::hard_link(&target, &alias).unwrap();
        let mut tx = InstallTransaction::begin(root).await.unwrap();
        tx.stage_file(
            "mod.jar",
            &mut &b"new"[..],
            Integrity::Sha1(ExpectedSha1::of_bytes(b"new")),
        )
        .await
        .unwrap();
        tx.stage_json("version.json", &json!({})).await.unwrap();
        let writer = fs::OpenOptions::new().write(true).open(&alias).unwrap();
        assert!(tx.commit_retained().await.is_err());
        drop(writer);
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(fs::read(&alias).unwrap(), b"old");
        assert_eq!(
            InstallTransaction::recover(state_dir_for(root))
                .await
                .unwrap()
                .skipped,
            0
        );
    }

    #[tokio::test]
    async fn cold_asset_no_replace_and_rollback_protect_the_late_winner() {
        let dir = test_dir();
        let root = dir.path().join("game");
        let mut tx = InstallTransaction::begin(&root).await.unwrap();
        let source = dir.path().join("source");
        let mut targets = Vec::new();
        for i in 0..132u32 {
            let bytes = i.to_le_bytes();
            let h = ExpectedSha1::of_bytes(&bytes);
            let path = Path::new("assets/objects")
                .join(&h.hex()[..2])
                .join(h.hex());
            fs::write(&source, bytes).unwrap();
            tx.require_current(&path, None).unwrap();
            tx.stage_path(&path, &source, Integrity::Sha1(h), None)
                .await
                .unwrap();
            targets.push(root.join(path));
        }
        // A legacy named copy has its own identity, even when its contents
        // also appear among the hash objects. A late arrival must win.
        let path = Path::new("assets/virtual/legacy/sounds/menu.ogg");
        tx.require_current(path, None).unwrap();
        tx.stage_path(
            path,
            &source,
            Integrity::Sha1(ExpectedSha1::of_bytes(&131u32.to_le_bytes())),
            None,
        )
        .await
        .unwrap();
        assert!(tx.entries.last().unwrap().new_asset.is_some());
        targets.push(root.join(path));
        let mut journal = tx.manifest();
        assert_eq!(journal.version, MANIFEST_VERSION);
        validate_manifest_entries(&journal).unwrap();
        journal.version = PHYSICAL_WITNESS_VERSION;
        assert!(validate_manifest_entries(&journal).is_err());
        journal.version = MANIFEST_VERSION;
        journal.entries[0].relative = "mods/mod.jar".into();
        assert!(validate_manifest_entries(&journal).is_err());
        #[cfg(windows)]
        {
            let pinned = tx.pin_asset_parents().await.expect("ordinary test root");
            let bucket = targets[0].parent().unwrap();
            let moved = bucket.with_file_name("moved");
            assert!(fs::rename(bucket, &moved).is_err());
            drop(pinned);
            fs::rename(bucket, &moved).unwrap();
            fs::rename(&moved, bucket).unwrap();
        }
        let last = targets.pop().unwrap();
        fs::create_dir_all(last.parent().unwrap()).unwrap();
        let prior = 131u32.to_le_bytes();
        fs::write(&last, prior).unwrap();
        let identity = |path: &Path| {
            file_identity::observe(&file_identity::open(path, false).unwrap())
                .unwrap()
                .identity
        };
        let player = identity(&last);
        tx.stage_json("version.json", &json!({"id":"test"}))
            .await
            .unwrap();
        let error = tx.commit_retained().await.err().unwrap();
        assert!(
            matches!(error,StorageError::PathConflict{ref path} if path.file_name()==last.file_name()),
            "{error:?}"
        );
        assert!(!root.join("version.json").exists());
        assert!(targets.iter().all(|p| !p.exists()));
        let report = InstallTransaction::recover(state_dir_for(&root))
            .await
            .unwrap();
        assert_eq!(report.skipped, 0, "{report:?}");
        assert_eq!(identity(&last), player);
        assert_eq!(fs::read(last).unwrap(), prior);
    }

    #[tokio::test]
    async fn parallel_asset_stage_checks_every_copy_before_admission() {
        let dir = test_dir();
        let root = dir.path().join("game");
        let mut tx = InstallTransaction::begin(&root).await.unwrap();
        let a = ExpectedSha1::of_bytes(b"one");
        let b = ExpectedSha1::of_bytes(b"two");
        let path = |h: &ExpectedSha1| {
            PathBuf::from(format!("assets/objects/{}/{}", &h.hex()[..2], h.hex()))
        };
        let (x, y) = (path(&a), path(&b));
        let (first, second) = (dir.path().join("first"), dir.path().join("second"));
        fs::write(&first, b"one").unwrap();
        fs::write(&second, b"bad").unwrap();
        tx.require_current(&x, None).unwrap();
        tx.require_current(&y, None).unwrap();
        let group = [
            (x.as_path(), first.as_path(), a.clone()),
            (y.as_path(), second.as_path(), b.clone()),
        ];
        assert!(!tx
            .try_stage_assets(&[group[0].clone(), group[0].clone()])
            .await
            .unwrap());
        assert!(!tx
            .try_stage_assets(&[group[0].clone(), (Path::new("mods/second.jar"), &second, b)])
            .await
            .unwrap());
        assert!(matches!(
            tx.try_stage_assets(&group).await,
            Err(StorageError::ChecksumMismatch { .. })
        ));
        assert!(tx.staged_material(&x).is_none() && tx.staged_material(&y).is_none());
        assert!(!root.join(&x).exists() && !root.join(&y).exists());
        fs::write(&second, b"two").unwrap();
        assert!(tx.try_stage_assets(&group).await.unwrap());
        assert_eq!(fs::read(tx.staged_material(&x).unwrap()).unwrap(), b"one");
        assert_eq!(fs::read(tx.staged_material(&y).unwrap()).unwrap(), b"two");
        assert!(matches!(
            tx.try_stage_assets(&group).await,
            Err(StorageError::PathConflict { .. })
        ));
        tx.abort().await.unwrap();
        assert!(!root.join(&x).exists() && !root.join(&y).exists());
        assert_eq!(fs::read(first).unwrap(), b"one");
    }

    #[tokio::test]
    async fn failed_asset_batch_restores_replacements_and_never_publishes_marker() {
        let dir = test_dir();
        let root = dir.path().join("game");
        let mut tx = InstallTransaction::begin(&root).await.unwrap();
        let mut paths = Vec::new();
        for bytes in [b"one", b"two", b"tri", b"end"] {
            let hash = sha1_hex(bytes);
            let path = PathBuf::from(format!("assets/objects/{}/{hash}", &hash[..2]));
            tx.stage_bytes(&path, bytes, false).await.unwrap();
            paths.push(path);
        }
        fs::create_dir_all(root.join(&paths[0]).parent().unwrap()).unwrap();
        fs::write(root.join(&paths[0]), b"prior").unwrap();
        fs::create_dir_all(root.join(&paths[1])).unwrap();
        tx.stage_json("version.json", &json!({"id":"fixture"}))
            .await
            .unwrap();
        assert!(tx.commit_retained().await.is_err());
        assert_eq!(fs::read(root.join(&paths[0])).unwrap(), b"prior");
        assert!(root.join(&paths[1]).is_dir());
        assert!(!root.join(&paths[2]).exists() && !root.join(&paths[3]).exists());
        assert!(!root.join("version.json").exists());
    }

    #[tokio::test]
    async fn independent_path_stage_publishes_checked_bytes_that_can_be_modified_separately() {
        let area = test_dir();
        run_path_materialization(area.path(), false).await;
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "needs two explicitly provided temporary directories on different volumes"]
    async fn cross_volume_copy_is_verified_independent_and_rollback_safe() {
        let from = std::env::var_os("YLMCL_COPY_TEST_FROM").unwrap();
        let to = std::env::var_os("YLMCL_COPY_TEST_TO").unwrap();
        let source = tempfile::tempdir_in(from).unwrap();
        let target = tempfile::tempdir_in(to).unwrap();
        let input = source.path().join("original");
        let data = vec![55u8; 4 * 1024 * 1024];
        std::fs::write(&input, &data).unwrap();
        let origin = crate::deployment::observe_usage(&input).unwrap();
        let rel = Path::new("mods/fixture.jar");
        let result = target.path().join(rel);
        for replace in [false, true] {
            let mut tx = InstallTransaction::begin(target.path()).await.unwrap();
            let actual = tx
                .stage_path(
                    rel,
                    &input,
                    Integrity::sha1(sha1_hex(&data), Some(data.len() as u64)).unwrap(),
                    None,
                )
                .await
                .unwrap();
            assert_eq!(actual, Materialization::IndependentCopy);
            tx.stage_json("instance.json", &json!({"id":"sample"}))
                .await
                .unwrap();
            if replace {
                tx.stage_bytes(Path::new("blocked"), b"x", false)
                    .await
                    .unwrap();
                std::fs::create_dir(target.path().join("blocked")).unwrap();
                assert!(tx.commit_retained().await.is_err());
                assert_eq!(std::fs::read(&result).unwrap(), b"mine");
            } else {
                tx.commit_retained().await.unwrap().cleanup().await.unwrap();
                let dest = crate::deployment::observe_usage(&result).unwrap();
                assert!(!origin.id.same_volume(dest.id));
                assert_eq!(dest.links, 1);
                assert_eq!(std::fs::read(&result).unwrap(), data);
                std::fs::write(&result, b"mine").unwrap();
            }
            assert_eq!(std::fs::read(&input).unwrap(), data);
            println!("cross-volume replacement={replace} {actual:?} source unmodified");
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "needs an explicitly provided scratch directory on a real ReFS volume"]
    async fn refs_path_stage_uses_blocks_but_preserves_independent_writes() {
        let directory = std::env::var_os("YLMCL_REFS_TEST_ROOT").expect("ReFS scratch root");
        run_path_materialization(Path::new(&directory), true).await;
    }

    async fn run_path_materialization(area: &Path, require_refs: bool) {
        use sha2::{Digest, Sha256};
        let scratch = tempfile::tempdir_in(area).unwrap();
        let root = scratch.path().join("root");
        let source = scratch.path().join("source");
        let payload: Vec<_> = (0..4 * 1024 * 1024)
            .scan(0x7d91_8ba4_u32, |state, _| {
                *state ^= *state << 13;
                *state ^= *state >> 17;
                *state ^= *state << 5;
                Some(*state as u8)
            })
            .collect();
        std::fs::write(&source, &payload).unwrap();
        let mut tx = InstallTransaction::begin(&root).await.unwrap();
        let relative = Path::new("mods/check.jar");
        let integrity = Integrity::sha1(sha1_hex(&payload), Some(payload.len() as u64)).unwrap();
        let strong = format!("{:x}", Sha256::digest(&payload));
        let wrong = format!("{:x}", Sha256::digest(b"bad"));
        assert!(matches!(
            tx.stage_path(relative, &source, integrity.clone(), Some(&wrong))
                .await,
            Err(StorageError::ChecksumMismatch { .. })
        ));
        let path = tx
            .stage_path(relative, &source, integrity, Some(&strong))
            .await
            .unwrap();
        if require_refs {
            assert_eq!(
                path,
                Materialization::RefsBlockClone,
                "the explicit ReFS probe must not accept a fallback"
            );
        }
        println!("path materialization: {path:?}");
        tx.stage_json("instance.json", &json!({"id":"refs-path"}))
            .await
            .unwrap();
        tx.commit_retained().await.unwrap().cleanup().await.unwrap();
        let target = root.join(relative);
        assert_eq!(std::fs::read(&target).unwrap(), payload);
        let edited = b"new target content";
        std::fs::write(&target, edited).unwrap();
        assert_eq!(std::fs::read(&source).unwrap(), payload);

        // Exercise the current publication witness and rollback, not only
        // the initial empty-target publish through this materializer.
        let mut replace = InstallTransaction::begin(&root).await.unwrap();
        replace
            .require_current(relative, Some(sha1_hex(edited)))
            .unwrap();
        let kind = replace
            .stage_path(
                relative,
                &source,
                Integrity::sha1(sha1_hex(&payload), Some(payload.len() as u64)).unwrap(),
                Some(&strong),
            )
            .await
            .unwrap();
        assert_eq!(kind, path);
        replace
            .stage_bytes("z-blocker".as_ref(), b"must not publish", false)
            .await
            .unwrap();
        std::fs::create_dir(root.join("z-blocker")).unwrap();
        assert!(replace.commit_retained().await.is_err());
        assert_eq!(std::fs::read(target).unwrap(), edited);
        assert_eq!(std::fs::read(source).unwrap(), payload);
        assert!(root.join("z-blocker").is_dir());
        assert_eq!(
            InstallTransaction::recover(state_dir_for(&root))
                .await
                .unwrap()
                .skipped,
            0
        );
        println!("path replacement and rollback: {kind:?}");
    }

    #[tokio::test]
    async fn material_identity_is_checked_before_recording_an_independent_stage() {
        use sha2::{Digest, Sha256};
        let dir = test_dir();
        let root = dir.path().join("game");
        let mut tx = InstallTransaction::begin(&root).await.unwrap();
        let bytes = b"material";
        let relative = Path::new("mods/addon.jar");
        let legacy = Integrity::sha1(sha1_hex(bytes), Some(bytes.len() as u64)).unwrap();
        let wrong = format!("{:x}", Sha256::digest(b"material of a different owner"));
        assert!(matches!(
            tx.stage_material(relative, &mut &bytes[..], legacy.clone(), &wrong)
                .await,
            Err(StorageError::ChecksumMismatch { .. })
        ));
        assert!(!root.join(relative).exists());
        let correct = format!("{:x}", Sha256::digest(bytes));
        tx.stage_material(relative, &mut &bytes[..], legacy, &correct)
            .await
            .unwrap();
        tx.stage_json("instance.json", &json!({"id":"proof"}))
            .await
            .unwrap();
        tx.commit_retained().await.unwrap().cleanup().await.unwrap();
        assert_eq!(std::fs::read(root.join(relative)).unwrap(), bytes);
    }

    #[tokio::test]
    async fn staging_a_transaction_does_not_write_a_manifest() {
        let dir = test_dir();
        let root = dir.path().join("game");
        let mut tx = InstallTransaction::begin(&root).await.unwrap();
        let mut payload = &b"payload"[..];
        tx.stage_file(
            "client.jar",
            &mut payload,
            Integrity::Sha1(
                crate::checksum::ExpectedSha1::new(sha1_hex(b"payload"), Some(7)).unwrap(),
            ),
        )
        .await
        .unwrap();
        tx.stage_json("instance.json", &json!({"id": "test"}))
            .await
            .unwrap();
        assert!(
            !tx.staging_root.join(MANIFEST_FILE_NAME).exists(),
            "staging must not persist per-file progress"
        );
        tx.abort().await.unwrap();
    }

    #[tokio::test]
    async fn a_matching_marker_in_a_legacy_journal_does_not_prove_ownership() {
        let dir = test_dir();
        let root = dir.path().join("game");
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let state_dir = state_dir_for(&root);
        let staging = state_dir.join(format!("{TRANSACTION_PREFIX}test"));
        fs::create_dir_all(staging.join(APPLIED_DIR_NAME)).unwrap();
        fs::create_dir_all(staging.join(BACKUP_DIR_NAME)).unwrap();

        let old = b"old-marker";
        let previous = b"previous-marker";
        fs::write(root.join("marker.json"), old).unwrap();
        // The target already carries the same bytes as the manifest entry,
        // exactly like a second install of an already-installed version.
        fs::write(
            staging.join(APPLIED_DIR_NAME).join("marker.json"),
            serde_json::to_vec(&json!({ "sha1": sha1_hex(old), "existed": true })).unwrap(),
        )
        .unwrap();
        fs::write(staging.join(BACKUP_DIR_NAME).join("marker.json"), previous).unwrap();

        let manifest = json!({
            "version": 3,
            "id": "test",
            "target_root": root,
            "marker": "marker.json",
            "entries": [{
                "relative": "marker.json",
                "sha1": sha1_hex(old),
                "size": old.len(),
                "is_marker": true
            }],
            "state": "Applying"
        });
        fs::write(
            staging.join(MANIFEST_FILE_NAME),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let report = InstallTransaction::recover(&state_dir).await.unwrap();
        assert_eq!(report.skipped, 1);
        assert_eq!(fs::read(root.join("marker.json")).unwrap(), old);
        assert!(staging.exists());
    }

    /// Build a half-applied transaction fixture without running `commit`.
    #[allow(clippy::too_many_arguments)]
    fn crash_fixture(
        root: &Path,
        relative: &str,
        sha1: &str,
        existed: bool,
        target_bytes: Option<&[u8]>,
        backup_bytes: Option<&[u8]>,
        version: u32,
        state: &str,
    ) -> PathBuf {
        let state_dir = state_dir_for(root);
        let staging = state_dir.join(format!("{TRANSACTION_PREFIX}crash"));
        fs::create_dir_all(staging.join(APPLIED_DIR_NAME)).unwrap();
        fs::create_dir_all(staging.join(BACKUP_DIR_NAME)).unwrap();
        let applied = staging.join(APPLIED_DIR_NAME).join(relative);
        fs::create_dir_all(applied.parent().unwrap()).unwrap();
        if let Some(bytes) = target_bytes {
            fs::write(root.join(relative), bytes).unwrap();
        }
        if let Some(bytes) = backup_bytes {
            let backup = staging.join(BACKUP_DIR_NAME).join(relative);
            fs::create_dir_all(backup.parent().unwrap()).unwrap();
            fs::write(backup, bytes).unwrap();
        }
        let mut marker = json!({ "sha1": sha1, "existed": existed });
        if version == MANIFEST_VERSION {
            let identity = |path: &Path| {
                let file = file_identity::open(path, false).unwrap();
                file_identity::observe(&file).unwrap().identity
            };
            let backup = backup_bytes.map(|bytes| BackupWitness {
                identity: identity(&staging.join(BACKUP_DIR_NAME).join(relative)),
                sha1: sha1_hex(bytes),
            });
            let witness = WriteWitness {
                previous: backup.as_ref().map(|saved| saved.identity),
                published: target_bytes.map(|_| identity(&root.join(relative))),
                backup,
            };
            marker["witness"] = serde_json::to_value(witness).unwrap();
        }
        fs::write(&applied, serde_json::to_vec(&marker).unwrap()).unwrap();
        let manifest = json!({
            "version": version,
            "id": "crash",
            "target_root": root,
            "marker": relative,
            "entries": [{
                "relative": relative,
                "sha1": sha1,
                "size": 4,
                "is_marker": true
            }],
            "state": state
        });
        fs::write(
            staging.join(MANIFEST_FILE_NAME),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        staging
    }

    #[tokio::test]
    async fn recovery_never_deletes_a_preexisting_file_with_the_same_bytes() {
        let dir = test_dir();
        let root = dir.path().join("game");
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let bytes = b"same";
        let sha1 = sha1_hex(bytes);
        // The backup is gone (consumed by an earlier rollback) and the target
        // has identical bytes to the new file. Only the recorded pre-state
        // distinguishes "we created this" from "this was already here".
        let staging = crash_fixture(
            &root,
            "marker.json",
            &sha1,
            true,
            Some(bytes),
            None,
            1,
            "Applying",
        );
        let report = InstallTransaction::recover(state_dir_for(&root))
            .await
            .unwrap();
        assert_eq!(report.rolled_back, 0);
        assert_eq!(fs::read(root.join("marker.json")).unwrap(), bytes);
        assert!(!staging.exists());
    }

    #[tokio::test]
    async fn a_damaged_marker_does_not_authorize_a_delete() {
        let dir = test_dir();
        let root = dir.path().join("game");
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let bytes = b"same";
        let staging = crash_fixture(
            &root,
            "marker.json",
            &sha1_hex(bytes),
            false,
            Some(bytes),
            None,
            1,
            "Applying",
        );
        fs::write(staging.join(APPLIED_DIR_NAME).join("marker.json"), b"{").unwrap();
        let report = InstallTransaction::recover(state_dir_for(&root))
            .await
            .unwrap();
        assert_eq!(report.skipped, 1);
        assert!(staging.is_dir());
        assert_eq!(fs::read(root.join("marker.json")).unwrap(), bytes);
    }

    #[tokio::test]
    async fn recovery_preserves_a_published_backup_when_the_marker_is_lost_or_damaged() {
        for damaged in [false, true] {
            let dir = test_dir();
            let root = dir.path().join("game");
            fs::create_dir_all(&root).unwrap();
            let root = fs::canonicalize(&root).unwrap();
            let staging = crash_fixture(
                &root,
                "marker.json",
                &sha1_hex(b"new!"),
                true,
                Some(b"new!"),
                Some(b"old!"),
                MANIFEST_VERSION,
                "Applying",
            );
            let marker = staging.join(APPLIED_DIR_NAME).join("marker.json");
            if damaged {
                fs::write(marker, b"{").unwrap();
            } else {
                fs::remove_file(marker).unwrap();
            }
            let report = InstallTransaction::recover(state_dir_for(&root))
                .await
                .unwrap();
            assert_eq!(report.skipped, 1);
            assert_eq!(fs::read(root.join("marker.json")).unwrap(), b"new!");
            assert!(staging.exists());
            assert_eq!(
                fs::read(staging.join(BACKUP_DIR_NAME).join("marker.json")).unwrap(),
                b"old!"
            );
        }
    }

    #[tokio::test]
    async fn recovery_removes_a_file_this_transaction_created_and_is_idempotent() {
        let dir = test_dir();
        let root = dir.path().join("game");
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let bytes = b"new!";
        crash_fixture(
            &root,
            "marker.json",
            &sha1_hex(bytes),
            false,
            Some(bytes),
            None,
            MANIFEST_VERSION,
            "Applying",
        );
        let report = InstallTransaction::recover(state_dir_for(&root))
            .await
            .unwrap();
        assert_eq!(report.rolled_back, 1);
        assert!(!root.join("marker.json").exists());
        // A second recovery must not error, double-delete, or resurrect it.
        let again = InstallTransaction::recover(state_dir_for(&root))
            .await
            .unwrap();
        assert_eq!(again.rolled_back, 0);
        assert!(!root.join("marker.json").exists());
    }

    #[tokio::test]
    async fn recovery_restores_the_backup_twice_without_losing_it() {
        let dir = test_dir();
        let root = dir.path().join("game");
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let new_bytes = b"new!";
        let old_bytes = b"old!";
        crash_fixture(
            &root,
            "marker.json",
            &sha1_hex(new_bytes),
            true,
            Some(new_bytes),
            Some(old_bytes),
            MANIFEST_VERSION,
            "Applying",
        );
        let report = InstallTransaction::recover(state_dir_for(&root))
            .await
            .unwrap();
        assert_eq!(report.rolled_back, 1);
        assert_eq!(fs::read(root.join("marker.json")).unwrap(), old_bytes);
        let again = InstallTransaction::recover(state_dir_for(&root))
            .await
            .unwrap();
        assert_eq!(again.rolled_back, 0);
        assert_eq!(fs::read(root.join("marker.json")).unwrap(), old_bytes);
    }

    #[tokio::test]
    async fn a_future_manifest_version_is_kept_for_manual_recovery() {
        let dir = test_dir();
        let root = dir.path().join("game");
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let bytes = b"new!";
        let staging = crash_fixture(
            &root,
            "marker.json",
            &sha1_hex(bytes),
            false,
            Some(bytes),
            None,
            99,
            "Applying",
        );
        let report = InstallTransaction::recover(state_dir_for(&root))
            .await
            .unwrap();
        assert_eq!(report.skipped, 1);
        assert!(staging.exists(), "unknown format must not be deleted");
        assert!(root.join("marker.json").exists());
    }

    #[test]
    fn windows_name_aliases_are_rejected() {
        let root = Path::new("root");
        for name in [
            "con", "CON.txt", "nul", "com1.dll", "lpt9", "a:b", "tail.", "tail ",
        ] {
            assert!(
                validate_relative(Path::new(name), root).is_err(),
                "{name} must be rejected"
            );
        }
        for name in ["assets/objects/ab/cdef", "mods/example.jar", "version.json"] {
            assert!(validate_relative(Path::new(name), root).is_ok(), "{name}");
        }
    }

    fn write_manifest(state_dir: &Path, id: &str, version: u32, state: &str) -> PathBuf {
        let dir = state_dir.join(format!("{TRANSACTION_PREFIX}{id}"));
        fs::create_dir_all(&dir).unwrap();
        let manifest = json!({
            "version": version,
            "id": id,
            "target_root": dir.parent().unwrap(),
            "marker": null,
            "entries": [],
            "state": state
        });
        let path = dir.join(MANIFEST_FILE_NAME);
        fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        path
    }

    #[test]
    fn commit_state_is_none_when_no_record_exists() {
        let dir = test_dir();
        let state_dir = state_dir_for(dir.path());
        assert_eq!(
            transaction_commit_state(&state_dir, "never-existed").unwrap(),
            None
        );
        // A staging directory without a manifest proves nothing was applied.
        fs::create_dir_all(state_dir.join(format!("{TRANSACTION_PREFIX}staged"))).unwrap();
        assert_eq!(
            transaction_commit_state(&state_dir, "staged").unwrap(),
            Some(CommitState::Uncommitted)
        );
    }

    #[test]
    fn commit_state_is_answered_by_the_manifest_not_by_leftover_bytes() {
        let dir = test_dir();
        let state_dir = state_dir_for(dir.path());
        let path = write_manifest(&state_dir, "boss", MANIFEST_VERSION, "Applying");
        assert_eq!(
            transaction_commit_state(&state_dir, "boss").unwrap(),
            Some(CommitState::Uncommitted)
        );
        let committed = json!({
            "version": MANIFEST_VERSION,
            "id": "boss",
            "target_root": state_dir.parent().unwrap(),
            "marker": null,
            "entries": [],
            "state": "Committed"
        });
        fs::write(&path, serde_json::to_vec(&committed).unwrap()).unwrap();
        assert_eq!(
            transaction_commit_state(&state_dir, "boss").unwrap(),
            Some(CommitState::Committed)
        );
    }

    #[test]
    fn commit_state_refuses_ids_it_cannot_resolve_safely() {
        let dir = test_dir();
        let state_dir = state_dir_for(dir.path());
        for id in ["", "../escape", "nested/name", "nested\\name", ".."] {
            assert!(
                transaction_commit_state(&state_dir, id).is_err(),
                "{id:?} must be refused"
            );
        }
    }

    #[test]
    fn commit_state_refuses_manifests_it_cannot_trust() {
        let dir = test_dir();
        let state_dir = state_dir_for(dir.path());
        write_manifest(&state_dir, "future", MANIFEST_VERSION + 1, "Committed");
        assert!(transaction_commit_state(&state_dir, "future").is_err());
        write_manifest(&state_dir, "other", MANIFEST_VERSION, "Committed");
        // The manifest names a different transaction: refuse, do not guess.
        let path = state_dir.join(format!("{TRANSACTION_PREFIX}renamed"));
        fs::create_dir_all(&path).unwrap();
        let manifest = json!({
            "version": MANIFEST_VERSION,
            "id": "other",
            "target_root": state_dir.parent().unwrap(),
            "marker": null,
            "entries": [],
            "state": "Committed"
        });
        fs::write(
            path.join(MANIFEST_FILE_NAME),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        assert!(transaction_commit_state(&state_dir, "renamed").is_err());
    }
}
