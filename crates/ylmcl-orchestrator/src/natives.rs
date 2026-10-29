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
//! 4. after `transaction.commit()` succeeds the journal, the backup and the
//!    staged tree are removed.
//!
//! A crash at any point leaves the journal behind. On the next run the marker
//! on disk decides: if it already carries the recorded bytes the commit
//! finished, so the backup is dropped; otherwise the previous natives are put
//! back. The install transaction is recovered first, so a marker that was
//! rolled back reads as "not committed" and the natives follow it back.
//!
//! One case is intentionally lenient: when a reinstall produces a marker that
//! is byte-identical to the one already on disk, the recorded sha1 cannot tell
//! a finished commit from a pending one. The plan that produced the marker is
//! the plan that produced the natives, so the two trees are interchangeable;
//! the recovery then finishes forward and only drops the backup.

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
    /// The instance marker the owning commit writes.
    pub marker: PathBuf,
    /// sha1 of the exact marker bytes; the commit-completed signal.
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
        let journal = journal_path(state_dir);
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

/// Finish whatever a crashed run left behind. Called after the install
/// transaction was recovered, so the marker on disk already reflects whether
/// the owning commit landed.
pub(crate) fn recover(state_dir: &Path) -> Result<Option<NativesRecovery>, OrchestratorError> {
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
    let committed = marker_matches(&record)?;
    if committed {
        finish_record(&record, &journal)?;
    } else {
        rollback_record(&record, &journal)?;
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

        fn journal(&self) -> PathBuf {
            journal_path(&self.state_dir())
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
    fn recover_rolls_back_when_the_marker_was_never_committed() {
        let fixture = Fixture::new("recover-uncommitted");
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        std::mem::forget(journal);
        let outcome = recover(&fixture.state_dir()).unwrap().unwrap();
        assert!(!outcome.committed);
        assert_eq!(tree(&fixture.destination), "old");
        assert!(!fixture.journal().exists());
        assert!(!fixture.previous.exists());
        assert!(recover(&fixture.state_dir()).unwrap().is_none());
    }

    #[test]
    fn recover_finishes_forward_when_the_marker_already_committed() {
        let fixture = Fixture::new("recover-committed");
        std::fs::write(&fixture.marker, b"marker-v2").unwrap();
        write_tree(&fixture.destination, "old");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        std::mem::forget(journal);
        let outcome = recover(&fixture.state_dir()).unwrap().unwrap();
        assert!(outcome.committed);
        assert_eq!(tree(&fixture.destination), "new");
        assert!(!fixture.previous.exists());
        assert!(!fixture.journal().exists());
    }

    #[test]
    fn recover_removes_the_tree_this_run_created() {
        let fixture = Fixture::new("recover-fresh");
        write_tree(&fixture.staged, "new");
        let journal = NativesJournal::publish(&fixture.state_dir(), fixture.record()).unwrap();
        std::mem::forget(journal);
        let outcome = recover(&fixture.state_dir()).unwrap().unwrap();
        assert!(!outcome.committed);
        assert!(!fixture.destination.exists());
        assert!(!fixture.journal().exists());
    }

    #[test]
    fn nothing_happens_without_a_journal() {
        let fixture = Fixture::new("no-journal");
        write_tree(&fixture.destination, "old");
        assert!(recover(&fixture.state_dir()).unwrap().is_none());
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
}
