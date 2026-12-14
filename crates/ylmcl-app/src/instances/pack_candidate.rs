//! An import candidate is private until its metadata transaction commits.
//! A prepared package is visible but is not an installed game; the existing
//! installation Revision owns that later decision.
use super::{invalid_argument, storage_error, LoadedInstance, INSTANCE_FILE};
use crate::storage_center::Location;
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::Path};
use ylmcl_contract::{CommandError, CreateInstanceRequest, PackUpdateBinding, PlatformPackOrigin};
use ylmcl_storage::install::{self, CommitState, InstallTransaction};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub(super) enum State {
    Preparing {
        task: String,
    },
    Prepared {
        task: String,
        transaction: String,
        receipt: Box<Receipt>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Input {
    pub archive_sha1: String,
    pub predecessor: Option<PackUpdateBinding>,
    pub platform: Option<PlatformPackOrigin>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Receipt {
    pub input: Input,
    pub managed_files: usize,
    pub overrides: usize,
}

pub(crate) fn id(task: &str) -> String {
    format!("pack-{}", ylmcl_storage::sha1_hex(task.as_bytes()))
}

pub(crate) fn create(
    data: &Path,
    task: &str,
    id: &str,
    binding: &Location,
    request: CreateInstanceRequest,
) -> Result<LoadedInstance, CommandError> {
    if id != self::id(task) {
        return Err(invalid_argument("旧任务目标不能重新创建，请重新提交导入。"));
    }
    super::create_inner(data, request, Some((id, task, binding)))
}

/// Task recovery alone can address an unpublished directory. Do not scan
/// for similarly named or moved copies, and do not follow a relocated path.
pub(crate) fn load(
    data: &Path,
    id: &str,
    binding: &Location,
) -> Result<Option<LoadedInstance>, CommandError> {
    if !super::valid_instance_id(id) {
        return Err(invalid_argument("任务的候选实例 ID 无效。"));
    }
    let root = binding.pack_root(data)?;
    let dir = root.join(id);
    match fs::symlink_metadata(&dir) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Err(invalid_argument("候选实例目录不是普通目录。")),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            binding.pack_root(data)?;
            return Ok(None);
        }
        Err(e) => return Err(storage_error(&dir, "inspect pack candidate", e)),
    }
    let resolved = dir
        .canonicalize()
        .map_err(|e| storage_error(&dir, "resolve", e))?;
    let expected = root
        .canonicalize()
        .map_err(|e| storage_error(root, "resolve", e))?
        .join(id);
    if resolved != expected {
        return Err(invalid_argument("候选实例目录已重定向，保留原文件。"));
    }
    let instance =
        super::load_instance_dir(data, &dir).map_err(|issue| invalid_argument(issue.message))?;
    if instance.id() != id {
        return Err(invalid_argument("候选实例与任务记录不一致。"));
    }
    Ok(Some(instance))
}

pub(crate) fn visible(instance: &LoadedInstance) -> Result<bool, CommandError> {
    match &instance.document.pack_candidate {
        Some(State::Preparing { .. }) => Ok(false),
        Some(State::Prepared { transaction, .. }) => Ok(!matches!(
            install::transaction_commit_state(&install::state_dir_for(&instance.dir), transaction)
                .map_err(error)?,
            Some(CommitState::Uncommitted)
        )),
        None => Ok(true),
    }
}

fn error(value: impl std::fmt::Display) -> CommandError {
    CommandError::new(ylmcl_contract::ErrorCode::InstallFailed, value.to_string())
}

pub(crate) fn owns(instance: &LoadedInstance, task: &str) -> bool {
    matches!(&instance.document.pack_candidate,
        Some(State::Preparing { task: owner } | State::Prepared { task: owner, .. }) if owner == task)
}

pub(crate) fn is_preparing(instance: &LoadedInstance) -> bool {
    matches!(
        instance.document.pack_candidate,
        Some(State::Preparing { .. })
    )
}

/// Caller holds the candidate's game write lease.
pub(crate) async fn recover(
    instance: LoadedInstance,
    task: &str,
    binding: &Location,
) -> Result<LoadedInstance, CommandError> {
    if instance.document.pack_candidate.is_none() {
        // Compatibility with tasks interrupted before staged publication.
        return Ok(instance);
    }
    if !owns(&instance, task) {
        return Err(invalid_argument("任务不是此候选实例的所有者。"));
    }
    let report = InstallTransaction::recover(install::state_dir_for(&instance.dir))
        .await
        .map_err(error)?;
    if report.skipped != 0 {
        return Err(error(
            "候选实例的发布事务无法安全恢复；保留下次核对所需的文件。",
        ));
    }
    load(instance.data_dir(), instance.id(), binding)?
        .ok_or_else(|| error("候选实例在恢复时消失。"))
}

pub(crate) fn prepared(
    instance: &LoadedInstance,
    input: &Input,
) -> Result<Option<(usize, usize)>, CommandError> {
    let Some(State::Prepared { receipt, .. }) = &instance.document.pack_candidate else {
        return Ok(None);
    };
    if &receipt.input != input || !visible(instance)? {
        return Err(invalid_argument(
            "已准备的候选与本次任务的发行内容或更新依据不同。",
        ));
    }
    Ok(Some((receipt.managed_files, receipt.overrides)))
}

pub(crate) fn completed_counts(
    instance: &LoadedInstance,
) -> Result<Option<(usize, usize)>, CommandError> {
    let Some(State::Prepared { receipt, .. }) = &instance.document.pack_candidate else {
        return Ok(None);
    };
    if !visible(instance)? {
        return Err(invalid_argument("候选的发布事务尚未结算。"));
    }
    Ok(Some((receipt.managed_files, receipt.overrides)))
}

pub(crate) async fn publish(
    instance: &mut LoadedInstance,
    job: &crate::job::Job,
    index: Option<&impl Serialize>,
    receipt: Receipt,
) -> Result<(), CommandError> {
    if !matches!(&instance.document.pack_candidate, Some(State::Preparing {task}) if task == &job.id)
    {
        return Err(invalid_argument("只有准备任务能发布其私有候选。"));
    }
    let mut tx = InstallTransaction::begin(&instance.dir)
        .await
        .map_err(error)?;
    if let Some(index) = index {
        tx.stage_metadata(Path::new("pack-materials/index.json"), index)
            .await
            .map_err(error)?;
    }
    let mut document = instance.document.clone();
    document.pack_candidate = Some(State::Prepared {
        task: job.id.clone(),
        transaction: tx.id().into(),
        receipt: Box::new(receipt),
    });
    tx.stage_json(INSTANCE_FILE, &document)
        .await
        .map_err(error)?;
    job.checkpoint().await?;
    let committed = tx.commit_retained().await.map_err(error)?;
    instance.document = document;
    if let Err(e) = committed.cleanup().await {
        ylmcl_storage::diagnostic!("Pack publication committed; cleanup will be retried: {e}");
    }
    if super::load_launcher_state(instance.data_dir())
        .is_ok_and(|state| state.selected_instance_id.is_none())
    {
        let _ = super::update_launcher_document(instance.data_dir(), |state| {
            if state.selected_instance_id.is_none() {
                state.selected_instance_id = Some(instance.id().into());
            }
        });
    }
    Ok(())
}
