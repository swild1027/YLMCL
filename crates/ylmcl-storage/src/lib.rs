//! ARCH-BOUNDARY(storage): Own bytes, atomic publication and durable transaction
//! evidence, not UI outcomes. Retain evidence until every participant settles,
//! including failure/rollback; callers explicitly own receipt cleanup.
//! Filesystem primitives for the YLMCL migration.
//!
//! The crate is intentionally independent of the UI and of HTTP. It owns the
//! rules that decide whether bytes are allowed to become a real file:
//! same-volume temporary files, SHA-1 verification, atomic replacement, JSON
//! transactions, and crash-recoverable install transactions.

pub mod atomic;
pub mod checksum;
pub mod download;
pub mod error;
pub mod file_hash;
pub mod install;
pub mod json;
pub mod lease;

pub use atomic::{write_atomic, write_atomic_blocking};
pub use checksum::{sha1_digest, sha1_file, sha1_file_blocking, sha1_hex, ExpectedSha1, Integrity};
pub use download::{fetch_to_atomic, DownloadOptions};
pub use error::StorageError;
pub use file_hash::{hash_bytes, hash_file, FileHash, HashAlgorithm};
pub use install::{
    backup_dir, legacy_lock_path, manifest_timing, set_manifest_timing, staged_files_dir,
    state_dir_for, transaction_commit_state, transaction_dirs, CommitState, InstallTransaction,
    RecoveryOutcome, RecoveryReport,
};
pub use lease::FileLease;
