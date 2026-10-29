//! HTTP download pipeline for YLMCL.
//!
//! This crate owns retries, mirror fallback, resumable part files, and the
//! final SHA-1/size gate. It deliberately depends on `ylmcl-storage` for atomic
//! publication, so a failed or cancelled download can never replace a good file.

pub mod error;
pub mod gc;
pub mod health;
pub mod lock;
pub mod manager;
pub mod mirror;

pub use error::DownloadError;
pub use gc::{gc_download_cache, CacheGcPolicy, GcReport};
pub use health::{host_of, CoolingHost, SourceHealth, SourceHealthConfig};
pub use manager::{
    part_meta_path, part_path, AbortHandle, CancelToken, DownloadConfig, DownloadManager,
    DownloadOptions, DownloadProgress, DownloadReport, DownloadSpec, PART_META_SUFFIX, PART_SUFFIX,
};
pub use mirror::{expand_sources, mirror_url, DownloadSourceMode, BMCLAPI_BASE};
