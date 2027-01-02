//! Durable natives publication.
//!
//! Natives are deliberately outside the install transaction: they are big,
//! per-archive, and their content is not part of the file ledger. They still
//! have to live or die with the commit that owns them, so the swap is
//! journaled instead:
//!
//! 1. the new tree is extracted into a staged sibling of the destination;
//! 2. the intent (paths plus the sha1 of the instance marker this install is
//!    about to write) is written to `.ylmcl/natives-pending.json` and synced;
//! 3. the destination is renamed aside and the staged tree renamed in;
//! 4. after `transaction.commit_retained()` succeeds the journal, backup and
//!    staged tree are removed; only then may the transaction receipt be cleaned.
//!
//! A crash at any point leaves the journal behind. The next run asks the
//! install transaction itself whether it reached its commit point: the journal
//! records the transaction id, and `ylmcl_storage::transaction_commit_state`
//! reads the manifest that only that transaction writes. Marker bytes are kept
//! for context, never as the signal: two installs of the same version produce
//! identical bytes, so content equality cannot tell a finished commit from a
//! half-applied one.
//!
//! Recovery does not trust the paths in the journal either. The destination has
//! to sit directly under this instance's natives root, and the staged and
//! previous trees have to be exactly the sibling names derived from it. A
//! journal that cannot prove this is left untouched (with its evidence) and the
//! install stops instead of deleting directories some other file pointed at.

use std::path::{Path, PathBuf};

use ylmcl_storage::sha1_hex;

use crate::OrchestratorError;

mod receipt;
pub(crate) use receipt::{
    check_reuse, publication_cutoff, record_tree, NativeInput, NativeTree, ReceiptUpdate,
};

pub(crate) enum Publication {
    Unchanged,
    Receipt(ReceiptUpdate),
    Swap(StagedTree),
}

const JOURNAL_NAME: &str = "natives-pending.json";

/// Make a missing native cache from the version's already-installed libraries.
/// The caller owns the same game lease used by installation and launch.
pub fn materialize_launch_natives(
    destination: &Path,
    archives: &[ylmcl_core::LaunchNativeArchive],
) -> Result<(), OrchestratorError> {
    if archives.is_empty() {
        return Ok(());
    }
    let fail = |reason: std::io::Error| natives_error(destination, reason);
    let parent = destination
        .parent()
        .ok_or_else(|| natives_error(destination, "无效的本地库路径"))?;
    let cache = parent
        .parent()
        .ok_or_else(|| natives_error(destination, "缺少缓存目录"))?;
    // Neither a link nor a same-name file counts as an existing cache.
    // Rebuilding is deliberately limited to missing directories. Preserve
    // manually changed trees and other operations' staging directories.
    #[cfg(windows)]
    let mut guards = Vec::with_capacity(2);
    for dir in [cache, parent] {
        if ylmcl_storage::directory_identity(dir)
            .map_err(fail)?
            .is_none()
        {
            std::fs::create_dir(dir).map_err(fail)?;
        }
        #[cfg(windows)]
        guards.push(ylmcl_storage::pin_directory(dir, false).map_err(fail)?.0);
    }
    if ylmcl_storage::directory_identity(destination)
        .map_err(fail)?
        .is_some()
    {
        return Ok(());
    }
    let temp = tempfile::Builder::new()
        .prefix(".launch-")
        .tempdir_in(parent)
        .map_err(fail)?;
    for archive in archives {
        crate::zip::extract_file(
            &archive.path,
            temp.path(),
            &archive.excludes,
            archive.sha1.as_deref(),
        )
        .map_err(|error| natives_error(&archive.path, error))?;
    }
    ylmcl_storage::atomic::rename_noclobber_blocking(temp.path(), destination)
        .map_err(|error| natives_error(destination, error))?;
    let _ = temp.keep();
    Ok(())
}

/// One pending natives swap. Absolute paths, because recovery runs from the
/// game root and must not depend on the plan of the run that crashed.
#[derive(Debug, Clone)]
pub(crate) struct NativesRecord {
    pub transaction_id: String,
    pub destination: PathBuf,
    pub staged: PathBuf,
    pub previous: PathBuf,
    /// Whether the destination existed before the swap. Recovery needs it to
    /// tell "the old tree is still in place" from "this run created the tree".
    pub had_destination: bool,
    /// The instance marker the owning commit writes. Kept as context for
    /// operators; recovery does not read it to decide anything.
    pub marker: PathBuf,
    /// sha1 of the exact marker bytes this install meant to write. Diagnostic
    /// only: identical bytes are exactly what a same-version reinstall
    /// produces, so this can never prove that a commit landed.
    pub marker_sha1: String,
}

/// A swap that happened but whose commit has not reported back yet.
#[derive(Debug)]
pub(crate) struct NativesJournal {
    record: NativesRecord,
    journal: PathBuf,
}

/// What `recover` did, for callers that want to report it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NativesRecovery {
    /// The commit finished and the backup was dropped.
    Committed,
    /// The commit never happened and the previous tree was restored.
    RolledBack,
    /// The owning transaction directory is already gone, so an earlier
    /// recovery settled the transaction and there is no commit record left to
    /// read. The tree the instance can still use was kept; the journal and any
    /// leftover siblings were moved into quarantine instead of blocking every
    /// later install behind evidence that can never be resolved.
    Orphaned {
        journal: PathBuf,
        moved: Vec<PathBuf>,
    },
}

pub(crate) fn journal_path(state_dir: &Path) -> PathBuf {
    state_dir.join(JOURNAL_NAME)
}

/// Sibling tree the new natives are unpacked into. A fixed name is safe: the
/// install lock admits one installer at a time.
pub(crate) fn staged_dir(destination: &Path) -> PathBuf {
    sibling(destination, "staged")
}

/// Owns only the unpublished sibling. Publication explicitly hands it to the
/// journal, which then owns recovery even if it cannot complete the swap.
pub(crate) struct StagedTree(Option<PathBuf>);

impl StagedTree {
    pub(crate) async fn begin(destination: &Path) -> Result<Self, OrchestratorError> {
        let parent = destination
            .parent()
            .ok_or_else(|| natives_error(destination, "natives directory has no parent"))?;
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| natives_io_error(parent, "create native cache parent", e))?;
        let path = staged_dir(destination);
        match tokio::fs::remove_dir_all(&path).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(natives_io_error(
                    &path,
                    "clear interrupted native staging",
                    e,
                ))
            }
        }
        tokio::fs::create_dir(&path)
            .await
            .map_err(|e| natives_io_error(&path, "create empty native staging", e))?;
        Ok(Self(Some(path)))
    }

    pub(crate) fn path(&self) -> &Path {
        self.0
            .as_deref()
            .expect("stage has not been handed to publication")
    }

    pub(crate) fn hand_off(mut self) -> PathBuf {
        self.0
            .take()
            .expect("stage has not been handed to publication")
    }
}

impl Drop for StagedTree {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            if let Err(e) = std::fs::remove_dir_all(&path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    ylmcl_storage::diagnostic!(
                        "warning: cannot clear unpublished natives at {}: {e}",
                        path.display()
                    );
                }
            }
        }
    }
}

/// Sibling that holds the previous natives for the width of the swap.
pub(crate) fn previous_dir(destination: &Path) -> PathBuf {
    sibling(destination, "previous")
}

fn sibling(destination: &Path, suffix: &str) -> PathBuf {
    let name = destination
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "natives".to_string());
    destination.with_file_name(format!(".{name}.{suffix}"))
}

fn natives_error(path: &Path, reason: impl std::fmt::Display) -> OrchestratorError {
    OrchestratorError::Natives {
        archive: path.to_path_buf(),
        reason: reason.to_string(),
    }
}

fn natives_io_error(path: &Path, action: &str, error: std::io::Error) -> OrchestratorError {
    natives_error(path, format!("cannot {action}: {error}"))
}

impl NativesJournal {
    /// Record the intent, swap the trees in, and hand the journal to the
    /// installer. The caller must `finish` after the commit, or `rollback`
    /// if it never commits; a crash is finished by `recover`.
    pub(crate) fn publish(
        state_dir: &Path,
        mut record: NativesRecord,
    ) -> Result<Self, OrchestratorError> {
        record.had_destination = record.destination.exists();
        if record.previous.exists() {
            return Err(natives_error(
                &record.previous,
                "unsettled previous natives tree; refusing to overwrite the current tree",
            ));
        }
        let journal = journal_path(state_dir);
        if journal.exists() {
            // A journal that is still here means an earlier recovery refused to
            // interpret it. Overwriting it would destroy the only record of a
            // tree this install is about to replace.
            return Err(OrchestratorError::NativesJournalUnverified {
                journal,
                reason: "a pending natives journal was not settled; resolve it before installing"
                    .to_string(),
            });
        }
        write_journal(&journal, &record)?;
        if let Err(error) = swap(&record) {
            // A failed swap must leave the previous natives in place.
            if let Err(restore) = rollback_tree(&record) {
                // Keep the journal when the disk is in an unknown state: the
                // next run has to look at it again.
                return Err(natives_error(
                    &record.destination,
                    format!("{error}; restoring the previous natives also failed: {restore}"),
                ));
            }
            let _ = std::fs::remove_file(&journal);
            return Err(error);
        }
        Ok(Self { record, journal })
    }

    /// The commit succeeded: the new tree is the installed one.
    pub(crate) fn finish(self) -> Result<(), OrchestratorError> {
        finish_record(&self.record, &self.journal)
    }

    /// The commit did not happen: put the previous tree back.
    pub(crate) fn rollback(self) -> Result<(), OrchestratorError> {
        rollback_record(&self.record, &self.journal)
    }
}

const JOURNAL_VERSION: &str = "1";

fn encode(record: &NativesRecord) -> String {
    let mut text = String::new();
    text.push_str("version=");
    text.push_str(JOURNAL_VERSION);
    text.push('\n');
    for (key, value) in [
        ("transaction_id", record.transaction_id.as_str()),
        ("destination", record.destination.to_string_lossy().as_ref()),
        ("staged", record.staged.to_string_lossy().as_ref()),
        ("previous", record.previous.to_string_lossy().as_ref()),
        (
            "had_destination",
            if record.had_destination {
                "true"
            } else {
                "false"
            },
        ),
        ("marker", record.marker.to_string_lossy().as_ref()),
        ("marker_sha1", record.marker_sha1.as_str()),
    ] {
        text.push_str(key);
        text.push('=');
        text.push_str(value);
        text.push('\n');
    }
    text
}

fn decode(bytes: &[u8]) -> Result<NativesRecord, String> {
    let text =
        std::str::from_utf8(bytes).map_err(|error| format!("the journal is not UTF-8: {error}"))?;
    let mut version = None;
    let mut transaction_id = None;
    let mut destination = None;
    let mut staged = None;
    let mut previous = None;
    let mut had_destination = None;
    let mut marker = None;
    let mut marker_sha1 = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "version" => version = Some(value.to_string()),
            "transaction_id" => transaction_id = Some(value.to_string()),
            "destination" => destination = Some(PathBuf::from(value)),
            "staged" => staged = Some(PathBuf::from(value)),
            "previous" => previous = Some(PathBuf::from(value)),
            "had_destination" => had_destination = Some(value == "true"),
            "marker" => marker = Some(PathBuf::from(value)),
            "marker_sha1" => marker_sha1 = Some(value.to_string()),
            _ => {}
        }
    }
    match version.as_deref() {
        Some(JOURNAL_VERSION) => {}
        other => return Err(format!("unsupported journal version {other:?}")),
    }
    Ok(NativesRecord {
        transaction_id: required(transaction_id, "transaction_id")?,
        destination: required(destination, "destination")?,
        staged: required(staged, "staged")?,
        previous: required(previous, "previous")?,
        had_destination: required(had_destination, "had_destination")?,
        marker: required(marker, "marker")?,
        marker_sha1: required(marker_sha1, "marker_sha1")?,
    })
}

fn required<T>(value: Option<T>, name: &str) -> Result<T, String> {
    value.ok_or_else(|| format!("the journal has no {name} entry"))
}

fn write_journal(journal: &Path, record: &NativesRecord) -> Result<(), OrchestratorError> {
    if let Some(parent) = journal.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| natives_io_error(parent, "create the state directory", error))?;
    }
    let text = encode(record);
    let temp = journal.with_file_name(format!("{JOURNAL_NAME}.tmp"));
    std::fs::write(&temp, text.as_bytes())
        .map_err(|error| natives_io_error(&temp, "write the natives journal", error))?;
    sync_file(&temp)?;
    std::fs::rename(&temp, journal)
        .map_err(|error| natives_io_error(journal, "publish the natives journal", error))?;
    sync_parent(journal)?;
    Ok(())
}

fn sync_file(path: &Path) -> Result<(), OrchestratorError> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|error| natives_io_error(path, "open for sync", error))?;
    file.sync_all()
        .map_err(|error| natives_io_error(path, "flush to disk", error))
}

#[cfg(unix)]
fn sync_parent(path: &Path) -> Result<(), OrchestratorError> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    let directory = std::fs::File::open(parent)
        .map_err(|error| natives_io_error(parent, "open the directory for sync", error))?;
    directory
        .sync_all()
        .map_err(|error| natives_io_error(parent, "flush the directory to disk", error))
}

#[cfg(not(unix))]
fn sync_parent(_path: &Path) -> Result<(), OrchestratorError> {
    Ok(())
}

fn swap(record: &NativesRecord) -> Result<(), OrchestratorError> {
    let destination = &record.destination;
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| natives_io_error(parent, "create the natives parent", error))?;
    }
    if record.had_destination {
        if record.previous.exists() {
            std::fs::remove_dir_all(&record.previous).map_err(|error| {
                natives_io_error(&record.previous, "clear a stale backup", error)
            })?;
        }
        std::fs::rename(destination, &record.previous).map_err(|error| {
            natives_io_error(destination, "move the previous natives aside", error)
        })?;
    }
    if let Err(error) = std::fs::rename(&record.staged, destination) {
        return Err(natives_io_error(
            &record.staged,
            "move the new natives into place",
            error,
        ));
    }
    sync_parent(destination)?;
    Ok(())
}

/// Put the previous tree back. Safe to call when the swap never ran.
fn rollback_tree(record: &NativesRecord) -> Result<(), OrchestratorError> {
    let destination = &record.destination;
    if record.previous.exists() {
        remove_dir_if_exists(destination)?;
        std::fs::rename(&record.previous, destination).map_err(|error| {
            natives_io_error(&record.previous, "restore the previous natives", error)
        })?;
        return sync_parent(destination);
    }
    // No backup exists: the tree at the destination can only belong to this
    // run when there was nothing there before and the staged tree was already
    // moved in.
    if !record.had_destination && destination.exists() && !record.staged.exists() {
        remove_dir_if_exists(destination)?;
        return sync_parent(destination);
    }
    Ok(())
}

fn finish_record(record: &NativesRecord, journal: &Path) -> Result<(), OrchestratorError> {
    remove_dir_if_exists(&record.previous)?;
    remove_dir_if_exists(&record.staged)?;
    remove_file_if_exists(journal)?;
    sync_parent(&record.destination)
}

fn rollback_record(record: &NativesRecord, journal: &Path) -> Result<(), OrchestratorError> {
    rollback_tree(record)?;
    remove_dir_if_exists(&record.staged)?;
    remove_file_if_exists(journal)?;
    Ok(())
}

fn remove_dir_if_exists(path: &Path) -> Result<(), OrchestratorError> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(natives_io_error(path, "remove a natives tree", error)),
    }
}

fn remove_file_if_exists(path: &Path) -> Result<(), OrchestratorError> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(natives_io_error(path, "remove the natives journal", error)),
    }
}

fn marker_matches(record: &NativesRecord) -> Result<bool, OrchestratorError> {
    match std::fs::read(&record.marker) {
        Ok(bytes) => Ok(sha1_hex(&bytes) == record.marker_sha1),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(natives_io_error(
            &record.marker,
            "read the instance marker",
            error,
        )),
    }
}

/// Prove that a journal describes this instance's natives tree before
/// touching anything.
///
/// The journal is a plain file on disk: anyone (or an interrupted run of a
/// different build) can leave one behind, and every path in it is used for a
/// rename or a delete. So the paths are re-derived, not trusted:
///
/// - the destination has to sit directly under the natives root this install
///   is about to use, and its last component has to be a plain name;
/// - the staged and previous trees have to be exactly the sibling names
///   derived from that destination.
///
/// Anything else is reported instead of executed, and the journal is kept so
/// the next run can still refuse to act on the same evidence.
fn validate(
    journal: &Path,
    record: &NativesRecord,
    natives_root: &Path,
) -> Result<(), OrchestratorError> {
    let refuse = |reason: String| OrchestratorError::NativesJournalUnverified {
        journal: journal.to_path_buf(),
        reason,
    };
    let destination = &record.destination;
    let Some(parent) = destination.parent() else {
        return Err(refuse(format!(
            "the destination {} has no parent directory",
            destination.display()
        )));
    };
    if !same_path(parent, natives_root) {
        return Err(refuse(format!(
            "the destination {} is not inside this instance's natives root {}",
            destination.display(),
            natives_root.display()
        )));
    }
    let Some(name) = destination.file_name().and_then(|value| value.to_str()) else {
        return Err(refuse(format!(
            "the destination {} does not end in a plain name",
            destination.display()
        )));
    };
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\\') {
        return Err(refuse(format!(
            "the destination name {name:?} is not a plain directory name"
        )));
    }
    if record.staged != staged_dir(destination) {
        return Err(refuse(format!(
            "the staged tree {} is not the sibling derived from the destination",
            record.staged.display()
        )));
    }
    if record.previous != previous_dir(destination) {
        return Err(refuse(format!(
            "the previous tree {} is not the sibling derived from the destination",
            record.previous.display()
        )));
    }
    Ok(())
}

fn same_path(left: &Path, right: &Path) -> bool {
    match (std::path::absolute(left), std::path::absolute(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

/// Finish whatever a crashed run left behind.
///
/// Runs before the install transaction is recovered, because the transaction
/// directory is the only record of whether the owning commit landed and that
/// recovery deletes it. A journal that fails `validate` (or that names a
/// transaction this build cannot read) is kept and reported: the install then
/// refuses to overwrite it instead of guessing.
pub(crate) fn recover(
    state_dir: &Path,
    natives_root: &Path,
) -> Result<Option<NativesRecovery>, OrchestratorError> {
    let journal = journal_path(state_dir);
    let bytes = match std::fs::read(&journal) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(natives_io_error(
                &journal,
                "read the natives journal",
                error,
            ))
        }
    };
    let record: NativesRecord = match decode(&bytes) {
        Ok(record) => record,
        Err(error) => {
            let broken = journal.with_file_name(format!("{JOURNAL_NAME}.corrupt-{}", unix_nanos()));
            let moved = std::fs::rename(&journal, &broken);
            let note = match moved {
                Ok(()) => format!("moved it to {}", broken.display()),
                Err(error) => format!("could not move it aside: {error}"),
            };
            return Err(natives_error(
                &journal,
                format!("cannot read the journal ({error}); {note} and left the natives alone"),
            ));
        }
    };
    validate(&journal, &record, natives_root)?;
    match ylmcl_storage::transaction_commit_state(state_dir, &record.transaction_id)? {
        Some(ylmcl_storage::CommitState::Committed) => {
            finish_record(&record, &journal)?;
            Ok(Some(NativesRecovery::Committed))
        }
        Some(ylmcl_storage::CommitState::Uncommitted) => {
            // The bytes matching is exactly what a same-version reinstall
            // produces; saying so out loud keeps the reason visible when
            // someone wonders why a "finished" install was rolled back.
            if marker_matches(&record).unwrap_or(false) {
                ylmcl_storage::diagnostic!(
                    "natives recovery: the marker bytes match but transaction {} never committed; \
                     rolling the natives back",
                    record.transaction_id
                );
            }
            rollback_record(&record, &journal)?;
            Ok(Some(NativesRecovery::RolledBack))
        }
        None => {
            // An earlier recovery already settled this transaction and removed
            // its directory, so the commit record this journal points at no
            // longer exists. Nothing can ever resolve that evidence again; the
            // only honest options are to keep the usable tree and move the
            // evidence out of the way, never to refuse every future install.
            let (journal_target, moved) = quarantine_orphan(&journal, &record)?;
            Ok(Some(NativesRecovery::Orphaned {
                journal: journal_target,
                moved,
            }))
        }
    }
}

/// Keep whichever tree the instance can still use and move everything else
/// that belongs to a settled-but-unreadable transaction into quarantine.
///
/// A missing destination with a `previous` tree means the swap never finished
/// (the old tree was renamed aside and the new one never landed), so the old
/// tree is restored. When the destination exists it is the live tree and is
/// left untouched. The journal itself, plus any leftover `staged`/`previous`
/// siblings, are preserved under `<state>/quarantine` so a later install can
/// start instead of colliding with them.
fn quarantine_orphan(
    journal: &Path,
    record: &NativesRecord,
) -> Result<(PathBuf, Vec<PathBuf>), OrchestratorError> {
    let state_dir = journal.parent().unwrap_or_else(|| Path::new("."));
    let quarantine = state_dir.join("quarantine");
    std::fs::create_dir_all(&quarantine)
        .map_err(|error| natives_io_error(&quarantine, "create the quarantine directory", error))?;
    let stamp = unix_nanos();
    if !record.destination.exists() && record.previous.exists() {
        std::fs::rename(&record.previous, &record.destination).map_err(|error| {
            natives_io_error(&record.previous, "restore the previous natives", error)
        })?;
        sync_parent(&record.destination)?;
    }
    let mut moved = Vec::new();
    for (path, label) in [(&record.staged, "staged"), (&record.previous, "previous")] {
        if !path.exists() {
            continue;
        }
        let target = quarantine.join(format!("natives-{label}-{stamp}"));
        std::fs::rename(path, &target)
            .map_err(|error| natives_io_error(path, "quarantine a natives tree", error))?;
        moved.push(target);
    }
    let journal_target = quarantine.join(format!("{JOURNAL_NAME}.orphaned-{stamp}"));
    std::fs::rename(journal, &journal_target)
        .map_err(|error| natives_io_error(journal, "quarantine the natives journal", error))?;
    moved.push(journal_target.clone());
    Ok((journal_target, moved))
}

fn unix_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_launch_cache_is_rebuilt_as_a_whole_without_overwriting_existing_data() {
        use std::{fs, io::Write};
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let unrelated = cache.join("natives-launch-staging/demo");
        fs::create_dir_all(&unrelated).unwrap();
        fs::write(unrelated.join("sentinel"), b"keep").unwrap();
        let destination = cache.join("natives/demo");
        let path = dir.path().join("library.jar");
        let mut file = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        file.start_file(
            "windows/x64/test.dll",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        file.write_all(b"fixture").unwrap();
        file.finish().unwrap();
        let archive = ylmcl_core::LaunchNativeArchive {
            sha1: Some(sha1_hex(&fs::read(&path).unwrap())),
            excludes: vec![],
            path,
        };
        let mut bad = archive.clone();
        bad.sha1 = Some("0".repeat(40));
        assert!(materialize_launch_natives(&destination, &[archive.clone(), bad]).is_err());
        assert!(!destination.exists());
        assert_eq!(
            fs::read_dir(destination.parent().unwrap()).unwrap().count(),
            0
        );
        materialize_launch_natives(&destination, std::slice::from_ref(&archive)).unwrap();
        let dll = destination.join("windows/x64/test.dll");
        assert_eq!(fs::read(&dll).unwrap(), b"fixture");
        fs::write(&dll, b"manual").unwrap();
        materialize_launch_natives(&destination, &[archive]).unwrap();
        assert_eq!(fs::read(dll).unwrap(), b"manual");
        assert_eq!(fs::read(unrelated.join("sentinel")).unwrap(), b"keep");
    }

    struct Fixture {
        root: PathBuf,
        destination: PathBuf,
        staged: PathBuf,
        previous: PathBuf,
        marker: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/test-tmp/natives")
                .join(format!("{name}-{}", unix_nanos()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            let destination = root.join("cache/natives/test");
            let previous = previous_dir(&destination);
            let marker = root.join("game/versions/test/test.json");
            std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
            std::fs::write(&marker, b"marker-v1").unwrap();
            Self {
                root,
                staged: staged_dir(&destination),
                destination,
                previous,
                marker,
            }
        }

        fn state_dir(&self) -> PathBuf {
            self.root.join(".ylmcl")
        }

        fn natives_root(&self) -> PathBuf {
            self.root.join("cache/natives")
        }

        fn journal(&self) -> PathBuf {
            journal_path(&self.state_dir())
        }

        /// Write the manifest the owning transaction would have left behind.
        /// This is the only record recovery is allowed to believe.
        fn commit_state(&self, state: &str) {
            let dir = self
                .state_dir()
                .join(format!(".ylmcl-txn-{}", self.record().transaction_id));
            std::fs::create_dir_all(&dir).unwrap();
            let text = serde_json::json!({
                "version": 1,
                "id": self.record().transaction_id,
                "target_root": self.root,
                "marker": serde_json::Value::Null,
                "entries": [],
                "state": state,
            })
            .to_string();
            std::fs::write(dir.join("manifest.json"), text).unwrap();
        }

        fn record(&self) -> NativesRecord {
            NativesRecord {
                transaction_id: "tx-1".to_string(),
                destination: self.destination.clone(),
                staged: self.staged.clone(),
                previous: self.previous.clone(),
                had_destination: false,
                marker: self.marker.clone(),
                marker_sha1: sha1_hex(b"marker-v2"),
            }
        }
    }

    fn write_tree(path: &Path, content: &str) {
        std::fs::create_dir_all(path).unwrap();
        std::fs::write(path.join("content.txt"), content).unwrap();
    }

    fn tree(path: &Path) -> String {
        std::fs::read_to_string(path.join("content.txt")).unwrap()
    }

    fn write_tree_file(path: &Path) {
        std::fs::write(path, b"held open").unwrap();
    }

    /// Windows refuses to delete a file another handle opened without delete
    /// sharing; this is the same failure a loaded DLL or antivirus scan causes.
    #[cfg(windows)]
    fn hold_file_open(path: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .unwrap()
    }

    #[test]
    #[cfg(windows)]
    fn a_blocked_rollback_keeps_the_journal_and_retries_after_release() {
        let fixture = Fixture::new("rollback-blocked");
        fixture.commit_state("Applying");
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        let blocker = fixture.destination.join("hold.bin");
        write_tree_file(&blocker);
        let hold = hold_file_open(&blocker);
        let error = journal.rollback().unwrap_err();
        assert!(
            matches!(error, OrchestratorError::Natives { .. }),
            "{error}"
        );
        assert!(
            fixture.journal().is_file(),
            "a failed rollback must keep its evidence"
        );
        assert_eq!(
            tree(&fixture.previous),
            "old",
            "the previous tree must survive a blocked rollback"
        );

        drop(hold);
        std::fs::remove_file(&blocker).unwrap();
        let outcome = recover(&fixture.state_dir(), &fixture.natives_root())
            .unwrap()
            .unwrap();
        assert!(matches!(outcome, NativesRecovery::RolledBack));
        assert_eq!(tree(&fixture.destination), "old");
        assert!(!fixture.previous.exists());
        assert!(!fixture.journal().exists());
    }

    #[test]
    #[cfg(windows)]
    fn a_blocked_finish_keeps_evidence_and_retries_after_release() {
        let fixture = Fixture::new("finish-blocked");
        fixture.commit_state("Committed");
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        let blocker = fixture.previous.join("hold.bin");
        write_tree_file(&blocker);
        let hold = hold_file_open(&blocker);
        let error = journal.finish().unwrap_err();
        assert!(
            matches!(error, OrchestratorError::Natives { .. }),
            "{error}"
        );
        assert!(
            fixture.journal().is_file(),
            "a failed finish must keep its evidence"
        );
        assert_eq!(
            tree(&fixture.destination),
            "new",
            "the committed tree must stay live"
        );

        drop(hold);
        std::fs::remove_file(&blocker).unwrap();
        let outcome = recover(&fixture.state_dir(), &fixture.natives_root())
            .unwrap()
            .unwrap();
        assert!(matches!(outcome, NativesRecovery::Committed));
        assert_eq!(tree(&fixture.destination), "new");
        assert!(!fixture.previous.exists());
        assert!(!fixture.journal().exists());
    }

    #[test]
    fn finish_keeps_the_new_tree_and_drops_the_backup() {
        let fixture = Fixture::new("finish");
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        assert_eq!(tree(&fixture.destination), "new");
        assert_eq!(tree(&fixture.previous), "old");
        journal.finish().unwrap();
        assert_eq!(tree(&fixture.destination), "new");
        assert!(!fixture.previous.exists());
        assert!(!fixture.staged.exists());
        assert!(!fixture.journal().exists());
    }

    #[test]
    fn rollback_restores_the_previous_tree() {
        let fixture = Fixture::new("rollback");
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        journal.rollback().unwrap();
        assert_eq!(tree(&fixture.destination), "old");
        assert!(!fixture.previous.exists());
        assert!(!fixture.staged.exists());
        assert!(!fixture.journal().exists());
    }

    #[test]
    fn recover_rolls_back_when_the_transaction_never_committed() {
        let fixture = Fixture::new("recover-uncommitted");
        fixture.commit_state("Applying");
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        std::mem::forget(journal);
        let outcome = recover(&fixture.state_dir(), &fixture.natives_root())
            .unwrap()
            .unwrap();
        assert!(matches!(outcome, NativesRecovery::RolledBack));
        assert_eq!(tree(&fixture.destination), "old");
        assert!(!fixture.journal().exists());
        assert!(!fixture.previous.exists());
        assert!(recover(&fixture.state_dir(), &fixture.natives_root())
            .unwrap()
            .is_none());
    }

    #[test]
    fn recover_keeps_the_tree_when_the_transaction_committed() {
        let fixture = Fixture::new("recover-committed");
        fixture.commit_state("Committed");
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        std::mem::forget(journal);
        let outcome = recover(&fixture.state_dir(), &fixture.natives_root())
            .unwrap()
            .unwrap();
        assert!(matches!(outcome, NativesRecovery::Committed));
        assert_eq!(tree(&fixture.destination), "new");
        assert!(!fixture.previous.exists());
        assert!(!fixture.journal().exists());
    }

    /// The transaction directory can be gone while its journal remains when an
    /// earlier recovery already settled the transaction. No commit record is
    /// left to read, so that evidence can never be resolved; refusing forever
    /// would block every later install. Keep the tree the instance can still
    /// use, quarantine the journal and leftovers, and let the install proceed.
    #[test]
    fn an_orphaned_journal_keeps_the_live_tree_and_quarantines_its_evidence() {
        let fixture = Fixture::new("orphaned-quarantine");
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        std::mem::forget(journal);
        let outcome = recover(&fixture.state_dir(), &fixture.natives_root())
            .unwrap()
            .unwrap();
        let NativesRecovery::Orphaned {
            journal: kept,
            moved,
        } = outcome
        else {
            panic!("expected an orphaned journal, got {outcome:?}");
        };
        assert_eq!(tree(&fixture.destination), "new", "keep the live tree");
        assert!(!fixture.previous.exists());
        assert!(!fixture.staged.exists());
        assert!(!fixture.journal().exists());
        assert!(kept.is_file(), "the journal evidence must be preserved");
        assert!(moved.contains(&kept));

        // The next install is no longer blocked by evidence that cannot settle.
        write_tree(&fixture.staged, "next");
        let mut record = fixture.record();
        record.transaction_id = "tx-2".to_string();
        let next = NativesJournal::publish(&fixture.state_dir(), record).unwrap();
        next.finish().unwrap();
        assert_eq!(tree(&fixture.destination), "next");
    }

    /// A missing destination with a previous tree means the swap never
    /// finished; the old tree is still the usable one and is restored.
    #[test]
    fn an_orphaned_journal_restores_the_previous_tree_when_the_destination_is_missing() {
        let fixture = Fixture::new("orphaned-restore");
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        std::mem::forget(journal);
        std::fs::remove_dir_all(&fixture.destination).unwrap();
        let outcome = recover(&fixture.state_dir(), &fixture.natives_root())
            .unwrap()
            .unwrap();
        assert!(matches!(outcome, NativesRecovery::Orphaned { .. }));
        assert_eq!(tree(&fixture.destination), "old");
        assert!(!fixture.previous.exists());
        assert!(!fixture.journal().exists());
    }

    /// A same-version reinstall writes the very same marker bytes, so those
    /// bytes are not a commit record. The transaction is, and it says "not
    /// committed": the trees must go back.
    #[test]
    fn identical_marker_bytes_without_a_commit_roll_back() {
        let fixture = Fixture::new("identical-marker");
        fixture.commit_state("Applying");
        let record = fixture.record();
        std::fs::write(&fixture.marker, b"marker-v2").unwrap();
        assert_eq!(
            sha1_hex(&std::fs::read(&fixture.marker).unwrap()),
            record.marker_sha1
        );
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), record).unwrap();
        std::mem::forget(journal);
        let outcome = recover(&fixture.state_dir(), &fixture.natives_root())
            .unwrap()
            .unwrap();
        assert!(matches!(outcome, NativesRecovery::RolledBack));
        assert_eq!(tree(&fixture.destination), "old");
        assert!(!fixture.journal().exists());
    }

    #[test]
    fn a_journal_pointing_outside_the_natives_root_is_refused() {
        let fixture = Fixture::new("refuse-outside");
        let victim = fixture.root.join("elsewhere/precious");
        write_tree(&victim, "keep me");
        let mut record = fixture.record();
        record.destination = victim.clone();
        record.staged = staged_dir(&victim);
        record.previous = previous_dir(&victim);
        write_journal(&fixture.journal(), &record).unwrap();
        let error = recover(&fixture.state_dir(), &fixture.natives_root()).unwrap_err();
        assert!(
            matches!(error, OrchestratorError::NativesJournalUnverified { .. }),
            "{error}"
        );
        assert_eq!(tree(&victim), "keep me");
        assert!(fixture.journal().is_file());
    }

    #[test]
    fn a_forged_sibling_path_is_refused() {
        let fixture = Fixture::new("refuse-sibling");
        let victim = fixture.root.join("elsewhere/precious");
        write_tree(&victim, "keep me");
        let mut record = fixture.record();
        record.previous = victim.clone();
        write_journal(&fixture.journal(), &record).unwrap();
        let error = recover(&fixture.state_dir(), &fixture.natives_root()).unwrap_err();
        assert!(
            matches!(error, OrchestratorError::NativesJournalUnverified { .. }),
            "{error}"
        );
        assert_eq!(tree(&victim), "keep me");
        assert!(fixture.journal().is_file());
    }

    #[test]
    fn publish_refuses_to_overwrite_an_unsettled_journal() {
        let fixture = Fixture::new("publish-refuses");
        std::fs::create_dir_all(fixture.state_dir()).unwrap();
        std::fs::write(fixture.journal(), b"someone else's evidence").unwrap();
        let error = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap_err();
        assert!(
            matches!(error, OrchestratorError::NativesJournalUnverified { .. }),
            "{error}"
        );
        assert!(fixture.journal().is_file());
    }

    #[test]
    fn recover_removes_the_tree_this_run_created() {
        let fixture = Fixture::new("recover-fresh");
        fixture.commit_state("Applying");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        std::mem::forget(journal);
        let outcome = recover(&fixture.state_dir(), &fixture.natives_root())
            .unwrap()
            .unwrap();
        assert!(matches!(outcome, NativesRecovery::RolledBack));
        assert!(!fixture.destination.exists());
        assert!(!fixture.journal().exists());
    }

    #[test]
    fn nothing_happens_without_a_journal() {
        let fixture = Fixture::new("no-journal");
        write_tree(&fixture.destination, "old");
        assert!(recover(&fixture.state_dir(), &fixture.natives_root())
            .unwrap()
            .is_none());
        assert_eq!(tree(&fixture.destination), "old");
    }

    #[test]
    fn publish_swaps_the_tree_and_leaves_the_journal() {
        let fixture = Fixture::new("publish");
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        assert_eq!(tree(&fixture.destination), "new");
        assert_eq!(tree(&fixture.previous), "old");
        assert!(fixture.journal().is_file());
        journal.finish().unwrap();
    }

    #[test]
    fn a_failed_swap_keeps_the_previous_tree() {
        let fixture = Fixture::new("swap-failure");
        write_tree(&fixture.destination, "old");
        // No staged tree: the rename into the destination cannot succeed.
        let error = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap_err();
        assert!(
            matches!(error, OrchestratorError::Natives { .. }),
            "{error}"
        );
        assert_eq!(tree(&fixture.destination), "old");
        assert!(!fixture.previous.exists());
        assert!(!fixture.journal().exists());
    }
    #[tokio::test]
    async fn a_real_committed_transaction_survives_a_crash_before_native_finish() {
        let f = Fixture::new("real-commit-window");
        write_tree(&f.destination, "old");
        write_tree(&f.staged, "new");
        let mut tx = ylmcl_storage::InstallTransaction::begin(&f.root)
            .await
            .unwrap();
        let mut record = f.record();
        record.transaction_id = tx.id().to_string();
        let value = "test";
        record.marker_sha1 = sha1_hex(b"\"test\"");
        tx.stage_json(f.marker.strip_prefix(&f.root).unwrap(), &value)
            .await
            .unwrap();
        let journal = NativesJournal::publish(&f.state_dir(), record).unwrap();
        let receipt = tx.commit_retained().await.unwrap();
        drop(journal);
        drop(receipt);
        let recovery = recover(&f.state_dir(), &f.natives_root()).unwrap().unwrap();
        assert!(matches!(recovery, NativesRecovery::Committed));
        assert_eq!(
            std::fs::read_to_string(f.destination.join("content.txt")).unwrap(),
            "new"
        );
        assert!(!f.previous.exists());
    }

    #[test]
    fn a_stale_previous_tree_cannot_replace_the_untouched_current_tree() {
        let f = Fixture::new("previous-refusal");
        write_tree(&f.destination, "current");
        write_tree(&f.previous, "stale");
        write_tree(&f.staged, "next");
        assert!(NativesJournal::publish(&f.state_dir(), f.record()).is_err());
        assert_eq!(
            std::fs::read_to_string(f.destination.join("content.txt")).unwrap(),
            "current"
        );
    }
}
