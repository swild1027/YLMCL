//! DOWNLOAD-PACK M1: the one-confirmation create + install use case.
//!
//! ARCH-BOUNDARY(app): the app owns the stable dedupe key, the persisted
//! request record, instance creation and the install job reference.
//! CLI/GPUI call the same [`AppService`] method. Terminal
//! truth stays in the existing job (`status`/`JobStatusSnapshot`/events), so
//! this module deliberately introduces no second business state machine.
//!
//! The creation record is persisted before the install job starts; failed jobs
//! and normal restarts reuse that identity. A record-write error only removes an
//! unchanged empty instance. No generic arbitrary-crash transaction layer is implied.
//! The same key/request is idempotent; a different request is refused.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use ylmcl_contract::{
    CommandError, CreateAndInstallRequest, CreateAndInstallResponse, ErrorCode, JobStatus,
    StartInstallRequest, StartInstallResponse,
};
use ylmcl_storage::sha1_hex;

use crate::{instances, AppService};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct InstallRequestRecord {
    dedupe_key: String,
    fingerprint: String,
    instance_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    job_id: Option<String>,
    created_unix_ms: u64,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// A stable fingerprint of the whole request. The record refuses to be
/// reused by a different request even when the caller repeats a dedupe key.
fn fingerprint(request: &CreateAndInstallRequest) -> Result<String, CommandError> {
    let bytes = serde_json::to_vec(request).map_err(|error| {
        CommandError::new(
            ErrorCode::InvalidArgument,
            format!("cannot fingerprint create/install request: {error}"),
        )
    })?;
    Ok(sha1_hex(&bytes))
}

/// The dedupe key never becomes a filename component: a hash keeps it safe
/// from path separators, unicode and host-specific naming rules.
fn record_path(data_dir: &Path, dedupe_key: &str) -> PathBuf {
    data_dir
        .join("acquisition")
        .join("requests")
        .join(format!("{}.json", sha1_hex(dedupe_key.as_bytes())))
}

fn read_record(path: &Path) -> Result<Option<InstallRequestRecord>, CommandError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!(
                    "cannot read create/install record {}: {error}",
                    path.display()
                ),
            ))
        }
    };
    let record: InstallRequestRecord = serde_json::from_slice(&bytes).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!(
                "create/install record {} is unreadable; refusing to overwrite it: {error}",
                path.display()
            ),
        )
    })?;
    Ok(Some(record))
}

fn write_record(path: &Path, record: &InstallRequestRecord) -> Result<(), CommandError> {
    let bytes = serde_json::to_vec(record).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode create/install record: {error}"),
        )
    })?;
    ylmcl_storage::write_atomic_blocking(path, &bytes).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!(
                "cannot persist create/install record {}: {error}",
                path.display()
            ),
        )
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RequestDecision {
    CreateAndStart,
    ReuseRunning,
    ReuseCommitted,
    Resume,
}

/// Pure decision layer: the persisted record plus the existing job state are
/// the only inputs. This is what makes duplicate clicks, failed jobs and a
/// restart after a crash all follow the same rule.
fn decide(
    record: Option<&InstallRequestRecord>,
    request_fingerprint: &str,
    job_state: Option<JobStatus>,
) -> Result<RequestDecision, CommandError> {
    let Some(record) = record else {
        return Ok(RequestDecision::CreateAndStart);
    };
    if record.fingerprint != request_fingerprint {
        return Err(CommandError::invalid_argument(format!(
            "dedupe key {} was already used by a different create/install request; use a new key",
            record.dedupe_key
        )));
    }
    Ok(match job_state {
        Some(JobStatus::Running) => RequestDecision::ReuseRunning,
        Some(JobStatus::Committed) => RequestDecision::ReuseCommitted,
        // Failed, cancelled, no job id, or an unknown job after a restart:
        // the instance already exists, so only the install is restarted.
        Some(JobStatus::Failed) | Some(JobStatus::Cancelled) | None => RequestDecision::Resume,
    })
}

impl AppService {
    /// One player confirmation: create the instance once, then start (or
    /// resume) exactly one install job. Repeating the identical request is
    /// idempotent; terminal state is still queried through `status`.
    pub fn create_and_install(
        &self,
        request: CreateAndInstallRequest,
    ) -> Result<CreateAndInstallResponse, CommandError> {
        request.validate()?;
        let data_dir = self.require_data_dir()?.to_path_buf();
        // The request file lease serializes equal keys across desktop and CLI processes.
        let request_fingerprint = fingerprint(&request)?;
        let path = record_path(&data_dir, &request.dedupe_key);
        let _request_lease = ylmcl_storage::FileLease::acquire_exclusive(
            &path.with_extension("lock"),
        )
        .map_err(|e| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot persist create/install request without its record lock: {e}"),
            )
        })?;
        let existing = read_record(&path)?;
        let job_state = existing
            .as_ref()
            .and_then(|record| record.job_id.as_deref())
            .and_then(|job_id| self.status(job_id).ok())
            .map(|snapshot| snapshot.state);
        let decision = decide(existing.as_ref(), &request_fingerprint, job_state)?;

        let (record, created_now) = match existing {
            None => {
                let created = instances::create(&data_dir, request.instance.clone())?;
                let record = InstallRequestRecord {
                    dedupe_key: request.dedupe_key.clone(),
                    fingerprint: request_fingerprint.clone(),
                    instance_id: created.id().to_owned(),
                    job_id: None,
                    created_unix_ms: now_ms(),
                };
                // Persist creation before any install work: a failure here or
                // a crash later must not produce a second instance.
                if let Err(error) = write_record(&path, &record) {
                    return Err(
                        match instances::remove_fresh(&created, &self.coordination) {
                            Ok(()) => error,
                            Err(rollback) => CommandError::new(
                                ErrorCode::InstallFailed,
                                format!(
                                    "{}。无法撤回新游戏 {}，请先核对游戏库。{}",
                                    error.message,
                                    created.id(),
                                    rollback.message
                                ),
                            ),
                        },
                    );
                }
                (record, true)
            }
            Some(record) => (record, false),
        };

        let (job_id, resumed) = match decision {
            RequestDecision::ReuseRunning | RequestDecision::ReuseCommitted => (
                record
                    .job_id
                    .clone()
                    .expect("job state came from this recorded id"),
                false,
            ),
            RequestDecision::CreateAndStart => (
                self.start_install_for(&request, &record.instance_id)?
                    .job_id,
                false,
            ),
            RequestDecision::Resume => {
                let resumable = record
                    .job_id
                    .as_deref()
                    .filter(|id| self.download_status(id).is_ok_and(|task| task.can_retry));
                let id = if let Some(id) = resumable {
                    self.retry_download(id)?.task_id
                } else {
                    self.start_install_for(&request, &record.instance_id)?
                        .job_id
                };
                (id, true)
            }
        };

        let job_changed = record.job_id.as_ref() != Some(&job_id);
        let updated = InstallRequestRecord {
            job_id: Some(job_id.clone()),
            ..record
        };
        // The job is already running, so this cannot be undone. Name it in the
        // error instead of losing the handle: the caller can still query
        // `status(job_id)` and the single-job gate prevents a second install.
        if let Err(error) = if job_changed {
            write_record(&path, &updated)
        } else {
            Ok(())
        } {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!(
                    "{}; install job {job_id} was already started, query it with status before retrying",
                    error.message
                ),
            ));
        }
        Ok(CreateAndInstallResponse {
            dedupe_key: request.dedupe_key,
            instance_id: updated.instance_id,
            job_id,
            created_now,
            resumed,
            request_fingerprint,
        })
    }

    fn start_install_for(
        &self,
        request: &CreateAndInstallRequest,
        instance_id: &str,
    ) -> Result<StartInstallResponse, CommandError> {
        let mut install = StartInstallRequest::for_instance(instance_id);
        install.source_mode = request.source_mode;
        install.installer_java.clone_from(&request.installer_java);
        self.start_matching_install(install, Some(Expected::Fresh(request)))
    }
}

// Only the one-confirmation path issues this proof. "Create only", installs
// of existing games and repairs must never acquire ownership by matching a name.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Creation {
    pub(crate) id: String,
    key: String,
    manifest: String,
    directory: ylmcl_storage::deployment::Identity,
}
impl Creation {
    pub(crate) fn capture(
        req: &CreateAndInstallRequest,
        item: &instances::LoadedInstance,
    ) -> Option<Self> {
        if item.is_local()
            || item.document.install_revision != 0
            || item.document.created_unix_ms != item.document.updated_unix_ms
        {
            return None;
        }
        Some(Self {
            id: item.id().into(),
            key: req.dedupe_key.clone(),
            manifest: sha1_hex(&std::fs::read(item.instance_file()).ok()?),
            directory: ylmcl_storage::directory_identity(&item.dir).ok()??,
        })
    }
    pub(crate) fn discard(
        &self,
        data: &Path,
        job: &crate::job::Job,
        coordination: &crate::runtime::SharedCoordination,
    ) -> Result<bool, CommandError> {
        let path = record_path(data, &self.key);
        let lock = path.with_extension("lock");
        let fail = |e: std::io::Error| {
            CommandError::new(ErrorCode::InstallFailed, format!("清理新建游戏失败：{e}"))
        };
        let lease = ylmcl_storage::FileLease::acquire_exclusive(&lock).map_err(fail)?;
        let Some(request) = read_record(&path)? else {
            return Ok(false);
        };
        if request.instance_id != self.id
            || request.job_id.as_deref() != Some(&job.id)
            || request.dedupe_key != self.key
        {
            return Ok(false);
        }
        let item = instances::load(data, &self.id)?;
        let scope = crate::runtime::SessionScope::for_instance(&item);
        job.reserve_scope(coordination, scope.clone())?;
        let removed = instances::discard_empty_creation(&item, &self.manifest, self.directory)?;
        if removed {
            drop(job.scope_guard.lock().unwrap().take());
            instances::finish_managed_version_delete(&scope.lock_path, &item.dir)?;
        }
        std::fs::remove_file(&path).map_err(fail)?;
        drop(lease);
        // A request key can be used again. Never unlink its synchronization
        // file while another client may already be waiting for the lease.
        Ok(removed)
    }
}

pub(super) enum Expected<'a> {
    Fresh(&'a CreateAndInstallRequest),
    Created(&'a ylmcl_contract::CreateInstanceRequest),
    Existing(&'a ylmcl_contract::InstanceSummary),
}
impl Expected<'_> {
    pub(super) fn check(
        &self,
        item: &crate::instances::LoadedInstance,
    ) -> Result<(), CommandError> {
        match self {
            Self::Fresh(request) => check_created(item, &request.instance),
            Self::Created(request) => check_created(item, request),
            Self::Existing(shown) => {
                let current = &item.document;
                if current.id != shown.id
                    || current.created_unix_ms != shown.created_unix_ms
                    || item.game_dir() != shown.game_dir
                    || current.source != shown.source
                    || current.components != shown.components
                    || current.install_revision != shown.install_revision
                    || item.display_name() != shown.name
                    || current.settings.isolation_policy != shown.isolation_policy
                {
                    return Err(CommandError::invalid_argument(
                        "游戏、存储位置或组件已变化，请回到游戏库重新选择。",
                    ));
                }
                Ok(())
            }
        }
    }
}

/// A saved form is not permission to install over a changed configuration.
pub(super) fn check_created(
    item: &crate::instances::LoadedInstance,
    plan: &ylmcl_contract::CreateInstanceRequest,
) -> Result<(), CommandError> {
    if item.is_installed() {
        return Err(CommandError::invalid_argument(
            "这份游戏已经安装。可以回到游玩页启动。",
        ));
    }
    let mut extras = item.document.components.iter().filter(|c| c.id != "game");
    if item.display_name() != plan.name.trim()
        || item.game_version()? != plan.version.trim()
        || plan.components.iter().any(|expected| {
            extras.next().is_none_or(|actual| {
                actual.id != expected.id
                    || actual.version != expected.version
                    || expected.source.is_some() && actual.source != expected.source
            })
        })
        || extras.next().is_some()
    {
        return Err(CommandError::invalid_argument(
            "这份游戏的名称或组件已更改，请到游戏库核对后再安装。",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ylmcl_contract::{CreateInstanceRequest, SourceMode};

    fn request(name: &str) -> CreateAndInstallRequest {
        CreateAndInstallRequest {
            installer_java: None,
            dedupe_key: "dedupe:new-game-1-20-1".into(),
            instance: CreateInstanceRequest::new(name, "1.20.1"),
            source_mode: None,
        }
    }

    #[test]
    fn rollback_checks_original_manifest_and_only_withdraws_empty_games() {
        let tmp = tempfile::tempdir().unwrap();
        let c = crate::runtime::new_coordination();
        let empty = instances::create(tmp.path(), request("空游戏").instance).unwrap();
        instances::remove_fresh(&empty, &c).unwrap();
        assert!(!empty.dir.exists());
        let fresh = instances::create(tmp.path(), request("已改名").instance).unwrap();
        let mut edited = fresh.document.clone();
        edited.name = "保留这个名字".into();
        let bytes = serde_json::to_vec_pretty(&edited).unwrap();
        std::fs::write(fresh.instance_file(), &bytes).unwrap();
        assert!(instances::remove_fresh(&fresh, &c).is_err());
        assert_eq!(std::fs::read(fresh.instance_file()).unwrap(), bytes);
    }

    #[test]
    fn late_files_veto_unrecorded_rollback() {
        for path in [
            "saves/island/level.dat",
            "config/player.toml",
            "options.txt",
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let fresh = instances::create(tmp.path(), request("保留").instance).unwrap();
            let player = fresh.game_dir().join(path);
            std::fs::create_dir_all(player.parent().unwrap()).unwrap();
            std::fs::write(&player, b"edited").unwrap();
            let result = instances::remove_fresh(&fresh, &crate::runtime::new_coordination());
            assert_eq!(
                std::fs::read(&player).ok().as_deref(),
                Some(b"edited".as_slice()),
                "{path}"
            );
            assert!(result.is_err());
            assert!(instances::load(tmp.path(), fresh.id()).is_ok());
        }
    }

    #[test]
    fn continuation_checks_the_exact_saved_game_without_recreating_it() {
        let root = tempfile::tempdir().unwrap();
        let plan = request("同名").instance;
        let first = crate::instances::create(root.path(), plan.clone()).unwrap();
        let second = crate::instances::create(root.path(), plan.clone()).unwrap();
        assert_ne!(first.id(), second.id());
        check_created(&first, &plan).unwrap();
        let mut changed = plan.clone();
        changed.version = "1.20.2".to_owned();
        assert!(check_created(&first, &changed).is_err());
        changed = plan.clone();
        changed.components.push(ylmcl_contract::InstanceComponent {
            id: "fabric".into(),
            version: "0.16.10".into(),
            source: None,
        });
        assert!(check_created(&first, &changed).is_err());
        let modded = crate::instances::create(root.path(), changed.clone()).unwrap();
        check_created(&modded, &changed).unwrap();
        assert!(check_created(&modded, &plan).is_err());
        changed.name = "新名称".into();
        assert!(check_created(&modded, &changed).is_err());
    }

    #[test]
    fn repair_requires_the_reviewed_components_and_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let game = crate::instances::create(tmp.path(), request("云杉").instance).unwrap();
        let shown = game.summary(false);
        Expected::Existing(&shown).check(&game).unwrap();
        let mut changed = shown.clone();
        changed.components[0].version = "different".into();
        assert!(Expected::Existing(&changed).check(&game).is_err());
        changed = shown.clone();
        changed.game_dir.push("other");
        assert!(Expected::Existing(&changed).check(&game).is_err());
        let mut next = game.clone();
        next.document.install_revision += 1;
        assert!(Expected::Existing(&shown).check(&next).is_err());
        let svc = crate::AppService::new(crate::AppConfig {
            data_dir: Some(tmp.path().to_owned()),
            ..Default::default()
        })
        .unwrap();
        assert!(svc
            .start_reviewed_game_install(&shown, None, Some("ab".repeat(20)))
            .is_err());
        changed = shown.clone();
        changed.components.push(ylmcl_contract::InstanceComponent {
            id: "forge".into(),
            version: "47.2.0".into(),
            source: None,
        });
        assert!(svc
            .start_reviewed_game_install(&changed, None, Some("unverified".into()))
            .unwrap_err()
            .message
            .contains("40"));
        assert!(svc.active_downloads().tasks.is_empty());
    }

    fn record(fp: &str) -> InstallRequestRecord {
        InstallRequestRecord {
            dedupe_key: "dedupe:new-game-1-20-1".into(),
            fingerprint: fp.into(),
            instance_id: "inst-example-001".into(),
            job_id: Some("job-example-001".into()),
            created_unix_ms: 0,
        }
    }

    #[test]
    fn a_new_key_creates_once_and_each_repeat_follows_the_job_state() {
        assert_eq!(
            decide(None, "fp", None).unwrap(),
            RequestDecision::CreateAndStart
        );
        let record = record("fp");
        assert_eq!(
            decide(Some(&record), "fp", Some(JobStatus::Running)).unwrap(),
            RequestDecision::ReuseRunning
        );
        assert_eq!(
            decide(Some(&record), "fp", Some(JobStatus::Committed)).unwrap(),
            RequestDecision::ReuseCommitted
        );
        for state in [Some(JobStatus::Failed), Some(JobStatus::Cancelled), None] {
            assert_eq!(
                decide(Some(&record), "fp", state).unwrap(),
                RequestDecision::Resume
            );
        }
    }

    #[test]
    fn a_different_request_cannot_reuse_a_dedupe_key() {
        let error = decide(Some(&record("old")), "new", Some(JobStatus::Running)).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(
            error.message.contains("different create/install request"),
            "{error}"
        );
    }

    #[test]
    fn the_fingerprint_is_stable_and_sensitive_to_the_request() {
        let a = request("Example");
        let b = request("Example");
        assert_eq!(fingerprint(&a).unwrap(), fingerprint(&b).unwrap());
        assert_ne!(
            fingerprint(&a).unwrap(),
            fingerprint(&request("Other")).unwrap()
        );
        let mut changed = a.clone();
        changed.source_mode = Some(SourceMode::Official);
        assert_ne!(fingerprint(&a).unwrap(), fingerprint(&changed).unwrap());
    }

    #[test]
    fn the_record_path_hashes_the_key_and_round_trips_atomically() {
        let directory = tempfile::tempdir().unwrap();
        let path = record_path(directory.path(), "dedupe:../escape");
        assert!(!path.to_string_lossy().contains(".."));
        assert!(path.to_string_lossy().ends_with(".json"));
        assert!(read_record(&path).unwrap().is_none());
        let record = record("fp");
        write_record(&path, &record).unwrap();
        assert_eq!(read_record(&path).unwrap().as_ref(), Some(&record));
    }

    #[test]
    fn malformed_dedupe_keys_are_refused_before_any_write() {
        let mut bad = request("Example");
        bad.dedupe_key = "../outside".into();
        assert_eq!(bad.validate().unwrap_err().code, ErrorCode::InvalidArgument);
        bad.dedupe_key = " ".into();
        assert_eq!(bad.validate().unwrap_err().code, ErrorCode::InvalidArgument);
        let mut empty = request("Example");
        empty.instance.version = " ".into();
        assert_eq!(
            empty.validate().unwrap_err().code,
            ErrorCode::InvalidArgument
        );
    }
}
