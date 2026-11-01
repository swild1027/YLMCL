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

const JOURNAL_NAME: &str = "natives-pending.json";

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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NativesRecovery {
    /// True when the commit finished and the backup was dropped; false when
    /// the previous natives were restored.
    pub committed: bool,
}

pub(crate) fn journal_path(state_dir: &Path) -> PathBuf {
    state_dir.join(JOURNAL_NAME)
}

/// Sibling tree the new natives are unpacked into. A fixed name is safe: the
/// install lock admits one installer at a time.
pub(crate) fn staged_dir(destination: &Path) -> PathBuf {
    sibling(destination, "staged")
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

/// Clean up backups left by the pre-journal swap (`.<name>.previous-<pid>`).
///
/// That scheme deleted its backup right after the rename, so a leftover means
/// the process died in that window. When the destination is missing the
/// newest leftover is the old tree and is restored; the rest are dropped.
pub(crate) fn sweep_legacy(destination: &Path) -> Result<Option<PathBuf>, OrchestratorError> {
    let Some(parent) = destination.parent() else {
        return Ok(None);
    };
    let name = destination
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "natives".to_string());
    let prefix = format!(".{name}.previous-");
    let entries = match std::fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(natives_io_error(parent, "list the natives parent", error)),
    };
    let mut legacy: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_name) = entry.file_name().into_string() else {
            continue;
        };
        if file_name.starts_with(&prefix) {
            legacy.push(entry.path());
        }
    }
    if legacy.is_empty() {
        return Ok(None);
    }
    legacy.sort();
    let mut restored = None;
    if !destination.exists() {
        if let Some(candidate) = legacy.pop() {
            std::fs::rename(&candidate, destination).map_err(|error| {
                natives_io_error(&candidate, "restore a legacy natives backup", error)
            })?;
            sync_parent(destination)?;
            restored = Some(destination.to_path_buf());
        }
    }
    for path in legacy {
        remove_dir_if_exists(&path)?;
    }
    Ok(restored)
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
    let committed =
        match ylmcl_storage::transaction_commit_state(state_dir, &record.transaction_id)? {
            Some(ylmcl_storage::CommitState::Committed) => true,
            Some(ylmcl_storage::CommitState::Uncommitted) => false,
            None => return Err(OrchestratorError::NativesJournalUnverified {
                journal: journal.clone(),
                reason: format!("transaction {} has no durable commit evidence; natives and journal were preserved for inspection", record.transaction_id),
            }),
        };
    if !committed {
        // The bytes matching is exactly what a same-version reinstall produces;
        // saying so out loud keeps the reason visible when someone wonders why
        // a "finished" install was rolled back.
        if marker_matches(&record).unwrap_or(false) {
            eprintln!(
                "natives recovery: the marker bytes match but transaction {} never committed; \
                 rolling the natives back",
                record.transaction_id
            );
        }
        rollback_record(&record, &journal)?;
    } else {
        finish_record(&record, &journal)?;
    }
    Ok(Some(NativesRecovery { committed }))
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
        assert!(!outcome.committed);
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
        assert!(outcome.committed);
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
        assert!(!outcome.committed);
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
        assert!(outcome.committed);
        assert_eq!(tree(&fixture.destination), "new");
        assert!(!fixture.previous.exists());
        assert!(!fixture.journal().exists());
    }

    #[test]
    fn missing_commit_evidence_preserves_both_trees_and_refuses_to_guess() {
        let fixture = Fixture::new("missing-commit-evidence");
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        std::mem::forget(journal);
        let error = recover(&fixture.state_dir(), &fixture.natives_root()).unwrap_err();
        assert!(matches!(
            error,
            OrchestratorError::NativesJournalUnverified { .. }
        ));
        assert_eq!(tree(&fixture.destination), "new");
        assert_eq!(tree(&fixture.previous), "old");
        assert!(fixture.journal().is_file());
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
        assert!(!outcome.committed);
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
        assert!(!outcome.committed);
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
    fn a_legacy_backup_is_restored_when_the_destination_is_missing() {
        let fixture = Fixture::new("legacy-restore");
        let legacy = fixture.destination.with_file_name(".test.previous-4242");
        write_tree(&legacy, "old");
        let restored = sweep_legacy(&fixture.destination).unwrap();
        assert_eq!(restored.as_deref(), Some(fixture.destination.as_path()));
        assert_eq!(tree(&fixture.destination), "old");
        assert!(!legacy.exists());
    }

    #[test]
    fn legacy_backups_are_dropped_when_the_destination_exists() {
        let fixture = Fixture::new("legacy-drop");
        write_tree(&fixture.destination, "new");
        let legacy = fixture.destination.with_file_name(".test.previous-7");
        write_tree(&legacy, "old");
        assert!(sweep_legacy(&fixture.destination).unwrap().is_none());
        assert_eq!(tree(&fixture.destination), "new");
        assert!(!legacy.exists());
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
        assert!(recovery.committed);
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
