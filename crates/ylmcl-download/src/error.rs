use std::path::PathBuf;
use std::time::Duration;

use ylmcl_storage::StorageError;

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error(transparent)]
    Storage(#[from] StorageError),

    #[error("failed to build the HTTP client: {0}")]
    ClientBuild(#[source] reqwest::Error),

    #[error("http request failed for {url}: {source}")]
    Http {
        url: String,
        #[source]
        source: reqwest::Error,
    },

    #[error("http {status} for {url} after {attempts} attempt(s)")]
    Status {
        url: String,
        status: u16,
        retry_after: Option<Duration>,
        attempts: u32,
    },

    #[error("network timeout for {url} after {elapsed_ms} ms")]
    NetworkTimeout { url: String, elapsed_ms: u64 },

    #[error("no download sources for {destination}")]
    NoSources { destination: PathBuf },

    #[error("invalid download source {url}: {reason}")]
    InvalidSource { url: String, reason: String },

    #[error("invalid download configuration: {reason}")]
    InvalidConfig { reason: &'static str },

    #[error("cancelled while downloading {url}")]
    Cancelled { url: String },

    #[error("download stopped for {url}: the failure circuit is open")]
    CircuitOpen { url: String },

    #[error("all download sources are cooling down: {sources:?}")]
    AllSourcesCooling { sources: Vec<String> },

    #[error("download manager semaphore is closed")]
    ManagerClosed,
}

impl DownloadError {
    pub(crate) fn is_retryable(&self) -> bool {
        match self {
            Self::Http { .. } | Self::NetworkTimeout { .. } => true,
            Self::Status { status, .. } => {
                *status == 408 || *status == 429 || *status == 416 || (500..=599).contains(status)
            }
            _ => false,
        }
    }

    pub(crate) fn is_source_fallback(&self) -> bool {
        match self {
            Self::Status { status, .. } => {
                (400..=499).contains(status) && *status != 408 && *status != 416 && *status != 429
            }
            Self::Storage(
                StorageError::ChecksumMismatch { .. } | StorageError::SizeMismatch { .. },
            ) => true,
            _ => false,
        }
    }

    pub(crate) fn is_fatal(&self) -> bool {
        !self.is_retryable() && !self.is_source_fallback()
    }

    pub(crate) fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::Status { retry_after, .. } => *retry_after,
            _ => None,
        }
    }
}
