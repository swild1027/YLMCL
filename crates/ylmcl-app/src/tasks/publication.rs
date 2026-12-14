//! Managed installs bind an attempt to one immutable revision before commit.
//! A task checkpoint is not itself evidence that the filesystem committed.
use super::{error, Job, TaskRecord};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use ylmcl_contract::{CommandError, DownloadRecipe};

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct PublicationIntent {
    execution_id: String,
    task_id: String,
    head: ylmcl_storage::revision::RevisionHead,
}

impl Job {
    pub(crate) fn checkpoint_publication(
        &self,
        head: &ylmcl_storage::revision::RevisionHead,
    ) -> Result<(), CommandError> {
        {
            let mut slot = self.task_record.lock().unwrap();
            let Some(record) = slot.as_mut().filter(|r| r.path.is_some()) else {
                return Ok(());
            };
            if record.facts.instance_id.as_deref() != Some(&head.instance) {
                return Err(error("发布实例与下载任务不一致。"));
            }
            record.publication_intent = Some(PublicationIntent {
                execution_id: record.facts.execution_id.clone(),
                task_id: self.id.clone(),
                head: head.clone(),
            });
        }
        self.save_record()
    }
}

pub(super) fn recover(record: &mut TaskRecord) -> Result<(), CommandError> {
    if record.facts.result.is_none() {
        if let Some(intent) = &record.publication_intent {
            let owner = match &record.recipe {
                DownloadRecipe::Install(r) => r.instance_id(),
                _ => None,
            };
            if intent.task_id != record.facts.task_id
                || intent.execution_id != record.facts.execution_id
                || owner != Some(intent.head.instance.as_str())
                || owner != record.facts.instance_id.as_deref()
            {
                return Err(error("安装提交凭据与任务尝试不一致。"));
            }
            // The task lives at <data>/acquisition/tasks/<id>.json. Resolve
            // the owner in that registry; a checkpoint cannot select an arbitrary
            // OS path and moving the whole launcher data directory remains safe.
            let data = record
                .path
                .as_ref()
                .and_then(|p| p.ancestors().nth(3))
                .ok_or_else(|| error("缺少任务登记目录。"))?;
            let instance = crate::instances::load(data, &intent.head.instance)?;
            record.check_prepared_target(data, &instance)?;
            let root = instance.game_dir();
            if ylmcl_storage::revision::confirms_publication(
                &root,
                &intent.head.instance,
                &intent.head,
            )
            .map_err(|e| error(e.to_string()))?
            {
                record.facts.result = Some(Arc::new(serde_json::json!({
                    "transaction_id":intent.head.publication,"marker":root.join(&intent.head.marker),"recovered_commit":true
                })));
            }
        }
    }
    Ok(())
}
