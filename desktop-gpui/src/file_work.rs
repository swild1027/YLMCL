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

    /// Run a shared engine future on Tokio. The headless branch completes
    /// real fixture I/O inside its GPUI background job rather than awaiting a
    /// Tokio JoinHandle that would wake the deterministic GPUI executor.
    pub(crate) async fn run_async<F, T>(&self, work: F) -> Result<T, String>
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        match self {
            Self::Tokio(rt) => rt.spawn(work).await.map_err(|e| e.to_string()),
            #[cfg(all(test, feature = "headless-ui"))]
            Self::Headless(executor) => {
                executor
                    .spawn(async move {
                        tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .map_err(|e| e.to_string())
                            .map(|rt| rt.block_on(work))
                    })
                    .await
            }
        }
    }
}
