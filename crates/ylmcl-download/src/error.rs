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

    #[error("connection ended while receiving a verified file from {url}")]
    InterruptedBody {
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

    #[error("cannot follow download redirect from {url}: {reason}")]
    Redirect { url: String, reason: &'static str },

    #[error("response from {url} is not a downloadable file")]
    NotDownloadable { url: String },

    #[error("response from {url} exceeds {max_bytes} bytes")]
    ResponseTooLarge { url: String, max_bytes: usize },

    #[error("invalid download configuration: {reason}")]
    InvalidConfig { reason: &'static str },

    #[error("cancelled while downloading {url}")]
    Cancelled { url: String },

    #[error("download stopped for {url}: the failure circuit is open")]
    CircuitOpen { url: String },

    /// Cooperative handoff to the caller before the first network attempt.
    /// No transfer or retry budget is restarted when the item is readmitted.
    #[error("download deferred until a source is ready")]
    InitialCooldown {
        until: std::time::Instant,
        remaining_budget: Duration,
    },

    #[error("{}", cooldown_message(.sources, .retry_after))]
    AllSourcesCooling {
        sources: Vec<String>,
        /// How long until the first cooling host becomes usable again. None
        /// when the list lost its hosts (malformed URLs are always available).
        retry_after: Option<Duration>,
    },
}

/// Human-readable cooldown summary. This is user-facing text: it must name
/// the hosts and the wait in plain units, never the internal Debug shape
/// (for example `Some(78.6411802s)`).
fn cooldown_message(sources: &[String], retry_after: &Option<Duration>) -> String {
    let wait = match retry_after {
        Some(wait) => format!("{:.1}s", wait.as_secs_f64()),
        None => "an unknown delay".to_string(),
    };
    let mut hosts: Vec<String> = sources
        .iter()
        .filter_map(|source| crate::health::host_of(source))
        .collect();
    hosts.sort();
    hosts.dedup();
    let named = if hosts.is_empty() {
        "the configured download sources".to_string()
    } else {
        hosts.join(", ")
    };
    format!(
        "all download sources are cooling down; the earliest returns in {wait}; sources: {named}"
    )
}

impl DownloadError {
    pub(crate) fn is_retryable(&self) -> bool {
        match self {
            Self::Http { .. } | Self::NetworkTimeout { .. } | Self::InterruptedBody { .. } => true,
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
            )
            | Self::Redirect { .. } => true,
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

    /// True when a source cooldown prevented further transfer. This may be
    /// detected before admission or in a server reply, and is recoverable:
    /// the install circuit must not count it as a broken file.
    pub fn is_cooling(&self) -> bool {
        matches!(self, Self::AllSourcesCooling { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cooldown_message_is_human_text_without_debug_shapes() {
        let error = DownloadError::AllSourcesCooling {
            sources: vec![
                "https://bmclapi2.bangbang93.com/maven/a.jar".to_string(),
                "https://resources.download.minecraft.net/00/00112233".to_string(),
                "https://bmclapi2.bangbang93.com/assets/00/00112233".to_string(),
            ],
            retry_after: Some(Duration::from_millis(78_641)),
        };
        let text = error.to_string();
        assert!(!text.contains("Some("), "{text}");
        assert!(!text.contains('['), "{text}");
        assert!(text.contains("78.6s"), "{text}");
        assert!(text.contains("bmclapi2.bangbang93.com"), "{text}");
        assert!(text.contains("resources.download.minecraft.net"), "{text}");
        assert_eq!(text.matches("bmclapi2.bangbang93.com").count(), 1, "{text}");
    }

    #[test]
    fn an_unknown_cooldown_delay_stays_readable() {
        let error = DownloadError::AllSourcesCooling {
            sources: vec!["https://libraries.minecraft.net/a.jar".to_string()],
            retry_after: None,
        };
        let text = error.to_string();
        assert!(text.contains("an unknown delay"), "{text}");
        assert!(text.contains("libraries.minecraft.net"), "{text}");
    }
}
