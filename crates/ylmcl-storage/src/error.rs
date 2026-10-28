use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("io {op} failed for {path}: {source}")]
    Io {
        op: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("temp file collision for {target} after {attempts} attempts")]
    TempCollision { target: PathBuf, attempts: u8 },

    #[error("checksum mismatch for {target}: expected {expected}, actual {actual}")]
    ChecksumMismatch {
        target: PathBuf,
        expected: String,
        actual: String,
    },

    #[error("size mismatch for {target}: expected {expected}, actual {actual}")]
    SizeMismatch {
        target: PathBuf,
        expected: u64,
        actual: u64,
    },

    #[error("missing sha1 for {target}")]
    MissingChecksum { target: PathBuf },

    #[error("invalid sha1: {value}")]
    InvalidChecksum { value: String },

    #[error("json error for {path}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error("atomic replace failed from {temp} to {target}: {source}")]
    AtomicReplace {
        temp: PathBuf,
        target: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("transaction {id} is {state}, expected {expected}")]
    TransactionState {
        id: String,
        state: &'static str,
        expected: &'static str,
    },

    #[error("path conflict for {path}")]
    PathConflict { path: PathBuf },

    #[error("invalid path {path}: {reason}")]
    InvalidPath { path: PathBuf, reason: &'static str },

    #[error("rollback failed for {path}, backup kept at {backup}: {source}")]
    RollbackFailed {
        path: PathBuf,
        backup: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("network timeout for {url} after {elapsed_ms} ms")]
    NetworkTimeout { url: String, elapsed_ms: u64 },

    #[error("http {status} for {url}")]
    HttpStatus { url: String, status: u16 },

    #[error("cancelled while writing {target}")]
    Cancelled { target: PathBuf },
}
