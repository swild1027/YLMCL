//! ARCH-BOUNDARY(download): Transport/integrity/cache only. Cooperating readers
//! and GC must share the lease protocol; a download success is not an installed
//! instance. Cancellation does not authorize deletion of user game files.
//! HTTP download pipeline for YLMCL.
//!
//! This crate owns retries, mirror fallback, resumable part files, and the
//! final SHA-1/size gate. It deliberately depends on `ylmcl-storage` for atomic
//! publication, so a failed or cancelled download can never replace a good file.

mod adaptive;
mod admission;
mod asset_route;
mod asset_writer;
pub use admission::OriginActivity;
mod access;
mod cache;
pub mod error;
pub mod file_batch;
mod file_work;
pub use file_work::FileWorkQueue;
pub mod gc;
pub mod health;
mod link;
mod transport;
pub use transport::secure_redirect;
pub mod lock;
pub mod manager;
pub mod materials;
pub mod mirror;
mod progress;
mod rate;
mod recovery;
pub use recovery::{network_changed, NetworkWait, RecoveryQueue, RetryTicket};

pub use adaptive::{
    AdaptiveConfig, ConcurrencyAction, ConcurrencyDecision, ConcurrencyReport, WindowMetrics,
};
pub use cache::{hold_cache_use, is_download_cache, CacheUse, CachedArtifact};
pub use error::DownloadError;
pub use gc::{gc_download_cache, CacheGcPolicy, GcReport};
pub use health::{host_of, CoolingHost, SourceHealth, SourceHealthConfig};
pub use manager::{
    part_meta_path, part_path, AbortHandle, CancelToken, DownloadConfig, DownloadManager,
    DownloadOptions, DownloadProgress, DownloadReport, DownloadRuntime, DownloadSpec,
    PART_META_SUFFIX, PART_SUFFIX,
};
pub use mirror::{expand_sources, mirror_url, DownloadSourceMode, BMCLAPI_BASE};
pub use progress::{
    download_progress_channel, DownloadProgressObserver, DownloadProgressReceiver, TransferMeter,
};
