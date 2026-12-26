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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        location: Option<Box<PrivateLocation>>,
    },
    Prepared {
        task: String,
        transaction: String,
        receipt: Box<Receipt>,
    },
}

/// A private import can be rebuilt or discarded. A folder that later appears
/// at its old path, even with a copied manifest, cannot inherit that authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct PrivateLocation {
    registration: ylmcl_storage::deployment::Identity,
    game: ylmcl_storage::deployment::Identity,
}

impl PrivateLocation {
    fn capture(dir: &Path) -> Result<Self, CommandError> {
        let identity = |p: &Path| {
            ylmcl_storage::directory_identity(p)
                .map_err(error)?
                .ok_or_else(|| invalid_argument("导入目录已变化，请核对原目录。"))
        };
        Ok(Self {
            registration: identity(dir)?,
            game: identity(&dir.join("game"))?,
        })
    }
}

pub(super) fn preparing(task: &str, dir: &Path) -> Result<State, CommandError> {
    Ok(State::Preparing {
        task: task.into(),
        location: Some(Box::new(PrivateLocation::capture(dir)?)),
    })
}

fn verify_location(instance: &LoadedInstance) -> Result<(), CommandError> {
    let Some(State::Preparing { task, location }) = &instance.document.pack_candidate else {
        return Err(invalid_argument("此实例已不是待导入的私有目录。"));
    };
    if instance.is_local()
        || instance.document.install_revision != 0
        || instance.id() != id(task)
        || instance.game_dir() != instance.dir.join("game")
        || location.as_deref() != Some(&PrivateLocation::capture(&instance.dir)?)
    {
        return Err(invalid_argument(
            "无法确认导入目录仍属于此任务，已保留原文件。",
        ));
    }
    Ok(())
}

/// Re-read the on-disk phase while holding the writer guard. An earlier
/// in-memory Preparing snapshot is insufficient after a commit error.
pub(crate) fn check_private(instance: &LoadedInstance) -> Result<String, CommandError> {
    verify_location(instance)?;
    let file = instance.instance_file();
    let meta = fs::symlink_metadata(&file).map_err(error)?;
    if !meta.is_file() || crate::player::is_link(&meta) || meta.len() > 4 * 1024 * 1024 {
        return Err(invalid_argument("无法核对导入记录，已保留原文件。"));
    }
    let bytes = fs::read(&file).map_err(error)?;
    let document: super::StoredInstance = serde_json::from_slice(&bytes).map_err(error)?;
    let current = LoadedInstance {
        profile: instance.profile.clone(),
        dir: instance.dir.clone(),
        document,
    };
    if current.id() != instance.id()
        || current.document.created_unix_ms != instance.document.created_unix_ms
    {
        return Err(invalid_argument("导入记录已更换，已保留原文件。"));
    }
    verify_location(&current)?;
    Ok(ylmcl_storage::sha1_hex(&bytes))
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
    // Preserve the warning across a resumed import without retaining paths,
    // arguments, or a second copy of the source configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_launch: Option<SkippedLaunch>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct SkippedLaunch {
    pub memory: bool,
    pub java_path: bool,
    pub jvm_args: bool,
}
impl SkippedLaunch {
    pub fn notice(self) -> String {
        let kinds = [
            self.memory.then_some("内存"),
            self.java_path.then_some("Java 路径"),
            self.jvm_args.then_some("JVM 参数"),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("、");
        format!("未沿用原实例的{kinds}。首次启动前可在这份游戏的「启动设置」中核对。")
    }
}

pub(crate) fn launch_notice(instance: &LoadedInstance) -> Option<String> {
    let State::Prepared { receipt, .. } = instance.document.pack_candidate.as_ref()? else {
        return None;
    };
    receipt.skipped_launch.map(SkippedLaunch::notice)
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
        Some(State::Preparing { task: owner, .. } | State::Prepared { task: owner, .. }) if owner == task)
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
    if is_preparing(&instance) {
        verify_location(&instance)?;
    }
    let report = InstallTransaction::recover(install::state_dir_for(&instance.dir))
        .await
        .map_err(error)?;
    if report.skipped != 0 {
        return Err(error(
            "候选实例的发布事务无法安全恢复；保留下次核对所需的文件。",
        ));
    }
    let current = load(instance.data_dir(), instance.id(), binding)?
        .ok_or_else(|| error("候选实例在恢复时消失。"))?;
    // Inheriting an add-on collection has its own transaction inside game/.
    // A crash after that commit can leave an unpublished pack. Settle the
    // inner decision before rebuilding only this task's private candidate.
    if is_preparing(&current) && owns(&current, task) {
        check_private(&current)?;
        let root = current.game_dir();
        if !install::transaction_dirs(&install::state_dir_for(&root)).is_empty() {
            let _lease = ylmcl_orchestrator::lock_client_root(&root)
                .await
                .map_err(error)?;
            check_private(&current)?;
        }
    }
    Ok(current)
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
    if !matches!(&instance.document.pack_candidate, Some(State::Preparing {task, ..}) if task == &job.id)
    {
        return Err(invalid_argument("只有准备任务能发布其私有候选。"));
    }
    let expected_manifest = check_private(instance)?;
    let mut tx = InstallTransaction::begin(&instance.dir)
        .await
        .map_err(error)?;
    tx.require_current(Path::new(INSTANCE_FILE), Some(expected_manifest))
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
    super::initialize_selection(instance.data_dir(), instance.id());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_and_publication_require_both_original_directories_and_a_private_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let binding = crate::storage_center::bind_pack_root(data, None).unwrap();
        let task = "task-1";
        let game = create(
            data,
            task,
            &id(task),
            &binding,
            CreateInstanceRequest::new("client", "1.20.1"),
        )
        .unwrap();
        check_private(&game).unwrap();
        let old = data.join("original");
        let dir = game.game_dir();
        fs::rename(&dir, &old).unwrap();
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("player.txt"), "kept").unwrap();
        assert!(check_private(&game).is_err());
        assert_eq!(fs::read(dir.join("player.txt")).unwrap(), b"kept");
        fs::rename(&dir, data.join("replacement")).unwrap();
        fs::rename(&old, &dir).unwrap();
        check_private(&game).unwrap();

        let manifest = fs::read(game.instance_file()).unwrap();
        let mut visible = game.document.clone();
        visible.pack_candidate = None;
        fs::write(game.instance_file(), serde_json::to_vec(&visible).unwrap()).unwrap();
        assert!(check_private(&game).is_err());
        fs::write(game.instance_file(), &manifest).unwrap();

        fs::rename(&game.dir, &old).unwrap();
        fs::create_dir(&game.dir).unwrap();
        fs::rename(old.join("game"), &dir).unwrap();
        fs::write(game.instance_file(), &manifest).unwrap();
        assert!(check_private(&game).is_err());
    }
}
