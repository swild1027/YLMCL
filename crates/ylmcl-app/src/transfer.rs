//! Task-local controls shared by install and acquisition Jobs.
use crate::job::Job;
use std::sync::Arc;
use ylmcl_contract::{CommandError, PackImportUpdate};
use ylmcl_download::CancelToken;

tokio::task_local! { static TOKEN: CancelToken; static JOB: Arc<Job>; }
pub(crate) async fn scope_job<T>(
    job: Arc<Job>,
    operation: impl std::future::Future<Output = T>,
) -> T {
    scope(job.cancel.clone(), JOB.scope(job, operation)).await
}
pub(crate) fn current_job() -> Option<Arc<Job>> {
    JOB.try_with(Arc::clone).ok()
}
pub(crate) fn record_update(update: &PackImportUpdate) {
    let _ = JOB.try_with(|job| job.import_update(update));
}
pub(crate) async fn scope<T>(
    token: CancelToken,
    operation: impl std::future::Future<Output = T>,
) -> T {
    TOKEN.scope(token, operation).await
}
pub(crate) fn token() -> CancelToken {
    TOKEN.try_with(Clone::clone).unwrap_or_default()
}
pub(crate) async fn checkpoint() -> Result<(), CommandError> {
    if token().ready().await {
        Ok(())
    } else {
        Err(crate::source::cancellation_error("transfer cancelled"))
    }
}
