//! Run blocking storage away from the production GUI executor. Headless
//! component tests use GPUI's deterministic background scheduler so real
//! fixture I/O completes without waking the scheduler on a foreign thread.
use tokio::runtime::Handle;

#[derive(Clone)]
pub(crate) enum FileWork {
    Tokio(Handle),
    #[cfg(all(test, feature = "headless-ui"))]
    Headless(gpui_kit::BackgroundExecutor),
}

impl FileWork {
    pub(crate) fn run<F, T>(&self, work: F) -> impl Future<Output = Result<T, String>> + use<F, T>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let scheduler = self.clone();
        async move {
            match scheduler {
                Self::Tokio(rt) => rt.spawn_blocking(work).await.map_err(|e| e.to_string()),
                #[cfg(all(test, feature = "headless-ui"))]
                Self::Headless(executor) => Ok(executor.spawn(async move { work() }).await),
            }
        }
    }
}
