//! Controls for transfers that precede, or do not need, an install job.
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tokio::sync::watch;
use ylmcl_contract::{CommandError, PackImportUpdate};
use ylmcl_download::CancelToken;

pub(crate) struct Transfer {
    pub token: CancelToken,
    done: watch::Sender<bool>,
}
#[derive(Default)]
pub(crate) struct Transfers(Mutex<BTreeMap<String, Arc<Transfer>>>);

impl Transfers {
    pub fn begin(&self) -> (String, Arc<Transfer>) {
        let id = crate::job::next_id();
        let task = Arc::new(Transfer {
            token: CancelToken::default(),
            done: watch::channel(false).0,
        });
        self.0.lock().unwrap().insert(id.clone(), task.clone());
        (id, task)
    }
    pub fn get(&self, id: &str) -> Option<Arc<Transfer>> {
        self.0.lock().unwrap().get(id).cloned()
    }
    pub fn finish(&self, id: &str) {
        if let Some(task) = self.0.lock().unwrap().remove(id) {
            task.done.send_replace(true);
        }
    }
    pub async fn shutdown(&self) {
        let tasks: Vec<_> = self.0.lock().unwrap().values().cloned().collect();
        for task in &tasks {
            task.token.cancel();
        }
        for task in tasks {
            let mut done = task.done.subscribe();
            while !*done.borrow_and_update() {
                if done.changed().await.is_err() {
                    break;
                }
            }
        }
    }
}

tokio::task_local! { static TOKEN: CancelToken; }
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
pub(crate) async fn observe<T>(
    service: &crate::AppService,
    observer: impl Fn(PackImportUpdate) + Send + Sync + 'static,
    operation: impl std::future::Future<Output = Result<T, CommandError>>,
) -> Result<T, CommandError> {
    let (id, task) = {
        let state = service.inner.lock().unwrap();
        if state.shutting_down {
            return Err(CommandError::invalid_argument("启动器正在退出。"));
        }
        service.transfers.begin()
    };
    struct Completion<'a>(&'a Transfers, String);
    impl Drop for Completion<'_> {
        fn drop(&mut self) {
            self.0.finish(&self.1);
        }
    }
    let _completion = Completion(&service.transfers, id.clone());
    observer(PackImportUpdate::Started { transfer_id: id });
    scope(
        task.token.clone(),
        crate::modpack::observe(observer, operation),
    )
    .await
}
