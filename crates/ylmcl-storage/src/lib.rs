//! ARCH-BOUNDARY(storage): Own bytes, atomic publication and durable transaction
//! evidence, not UI outcomes. Retain evidence until every participant settles,
//! including failure/rollback; callers explicitly own receipt cleanup.
//! Filesystem primitives for the YLMCL migration.
//!
//! The crate is intentionally independent of the UI and of HTTP. It owns the
//! rules that decide whether bytes are allowed to become a real file:
//! same-volume temporary files, SHA-1 verification, atomic replacement, JSON
//! transactions, and crash-recoverable install transactions.

static OBSERVER: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();
pub fn observe_diagnostics(observer: fn(&str)) {
    let _ = OBSERVER.set(observer);
}
#[doc(hidden)]
pub fn emit_diagnostic(args: std::fmt::Arguments<'_>) {
    use std::io::Write;
    if let Some(observe) = OBSERVER.get() {
        let message = args.to_string();
        observe(&message);
        let _ = writeln!(std::io::stderr().lock(), "{message}");
    } else {
        let _ = writeln!(std::io::stderr().lock(), "{args}");
    }
}

/// Emit optional host diagnostics without making console availability part of
/// a file/transfer transaction. Keep business errors and durable receipts on
/// their normal channels. In particular a GUI may inherit a closed stderr pipe.
#[macro_export]
macro_rules! diagnostic {
    ($($arg:tt)*) => {{
        $crate::emit_diagnostic(::std::format_args!($($arg)*));
    }};
}

pub mod atomic;
pub mod checksum;
pub mod copy_hash;
pub mod deployment;
#[cfg(windows)]
mod directory_batch;
pub mod error;
pub mod file_hash;
mod file_identity;
#[cfg(windows)]
pub use directory_batch::DirectoryBatch;
#[cfg(windows)]
mod by_name;
#[cfg(windows)]
pub use by_name::{review_metadata, single_file_usage};
pub mod install;
pub mod jar_index;
pub mod json;
pub mod lease;
mod materialize;
pub use materialize::try_verified_clone;
pub mod revision;

pub use atomic::{write_atomic, write_atomic_blocking, write_json_atomic_blocking};
pub use checksum::{sha1_digest, sha1_file, sha1_file_blocking, sha1_hex, ExpectedSha1, Integrity};
pub use error::StorageError;
pub use file_hash::{hash_bytes, hash_file, FileHash, HashAlgorithm};
pub use file_identity::directory_identity;
#[cfg(windows)]
pub use file_identity::pin_directory;
pub use install::{
    backup_dir, manifest_timing, set_manifest_timing, staged_files_dir, state_dir_for,
    transaction_commit_state, transaction_dirs, CommitState, InstallTransaction, RecoveryOutcome,
    RecoveryReport,
};
pub use lease::FileLease;

#[cfg(windows)]
pub mod user_secret;
