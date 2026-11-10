//! DOWNLOAD-PACK M1: the one-confirmation create + install use case.
//!
//! ARCH-BOUNDARY(app): the app owns the stable dedupe key, the persisted
//! request record, instance creation and the install job reference. React
//! keeps only a draft; CLI/Tauri call the same [`AppService`] method. Terminal
//! truth stays in the existing job (`status`/`JobStatusSnapshot`/events), so
//! this module deliberately introduces no second business state machine.
//!
//! The creation record is persisted before the install job starts; failed jobs
//! and normal restarts reuse that identity. A record-write error removes the
//! fresh instance. No generic arbitrary-crash transaction layer is implied.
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
        // One confirmation at a time. The install job has its own single-job
        // gate; this lock protects the create + persist window.
        let _guard = self.install_request_lock.lock().map_err(|_| {
            CommandError::new(
                ErrorCode::InstallFailed,
                "create/install coordination lock was poisoned",
            )
        })?;
        let request_fingerprint = fingerprint(&request)?;
        let path = record_path(&data_dir, &request.dedupe_key);
        let existing = read_record(&path)?;
        let job_state = existing
            .as_ref()
            .and_then(|record| record.job_id.as_deref())
            .and_then(|job_id| self.status(job_id).ok())
            .map(|snapshot| snapshot.state);
        let decision = decide(existing.as_ref(), &request_fingerprint, job_state)?;

        let (record, created_now) = match existing {
            None => {
                let created = self.create_instance(request.instance.clone())?;
                let record = InstallRequestRecord {
                    dedupe_key: request.dedupe_key.clone(),
                    fingerprint: request_fingerprint.clone(),
                    instance_id: created.id.clone(),
                    job_id: None,
                    created_unix_ms: now_ms(),
                };
                // Persist creation before any install work: a failure here or
                // a crash later must not produce a second instance.
                if let Err(error) = write_record(&path, &record) {
                    // Without a record the identical retry would create a
                    // second same-named instance, which is exactly what this
                    // use case must prevent. The instance was created by this
                    // call and holds no player data yet, so undo it and keep
                    // the failure as the answer.
                    return Err(match instances::remove_fresh(&data_dir, &created.id) {
                        Ok(()) => error,
                        Err(rollback) => CommandError::new(
                            ErrorCode::InstallFailed,
                            format!(
                                "{}; instance {} could not be removed either ({rollback}), so delete it before retrying",
                                error.message, created.id
                            ),
                        ),
                    });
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
        let instance = self.instance(instance_id)?;
        let game_dir = request
            .game_dir
            .clone()
            .unwrap_or_else(|| instance.game_dir.clone());
        self.start_install(StartInstallRequest {
            version: request.instance.version.clone(),
            game_dir,
            cache: None,
            concurrency: None,
            source_mode: request.source_mode,
            instance_id: Some(instance_id.to_string()),
            installer_java: None,
            installer_sha1: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ylmcl_contract::{CreateInstanceRequest, SourceMode};

    fn request(name: &str) -> CreateAndInstallRequest {
        CreateAndInstallRequest {
            dedupe_key: "dedupe:new-game-1-20-1".into(),
            instance: CreateInstanceRequest::new(name, "1.20.1"),
            game_dir: None,
            source_mode: None,
        }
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
