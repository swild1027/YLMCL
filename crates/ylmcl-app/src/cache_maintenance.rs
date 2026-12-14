//! App-facing maintenance uses exactly the same cache resolution as downloads.
use std::path::PathBuf;

use serde::Serialize;
use ylmcl_contract::{CommandError, ErrorCode};

use crate::AppService;

pub use ylmcl_download::gc::{CacheCleanup, CacheCleanupResult, CacheReview};

#[derive(Debug, Serialize)]
pub struct SharedCacheReview {
    pub path: PathBuf,
    pub mode: CacheCleanup,
    #[serde(flatten)]
    pub review: CacheReview,
}

fn maintenance_error(error: std::io::Error) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, format!("共享下载缓存：{error}"))
}

impl AppService {
    pub async fn review_shared_cache(
        &self,
        mode: CacheCleanup,
    ) -> Result<Option<SharedCacheReview>, CommandError> {
        let Some(path) = self.configured_file_cache(None)? else {
            return Ok(None);
        };
        let review = ylmcl_download::gc::review_with_sources(
            path.clone(),
            mode,
            self.config.cache_gc.clone(),
            crate::material_sources::replacement_check(self.config.data_dir.as_deref()),
        )
        .await
        .map_err(maintenance_error)?;
        Ok(Some(SharedCacheReview { path, mode, review }))
    }

    pub async fn clean_shared_cache(
        &self,
        mode: CacheCleanup,
        confirmation: String,
    ) -> Result<Option<CacheCleanupResult>, CommandError> {
        let Some(path) = self.configured_file_cache(None)? else {
            return Ok(None);
        };
        ylmcl_download::gc::apply_with_sources(
            path,
            mode,
            self.config.cache_gc.clone(),
            confirmation,
            crate::material_sources::replacement_check(self.config.data_dir.as_deref()),
        )
        .await
        .map(Some)
        .map_err(maintenance_error)
    }
}
