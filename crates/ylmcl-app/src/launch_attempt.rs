//! Small per-instance journal. A click precedes account lookup, Java and the game process.
use crate::AppService;
use std::{
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use ylmcl_contract::{CommandError, ErrorCode, LaunchAttempt, LaunchReport, LaunchRequest};
use ylmcl_storage::{sha1_hex, write_atomic_blocking, FileLease};

const HISTORY: usize = 32;
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn path(data: &Path, instance: &str) -> PathBuf {
    data.join("launch-history")
        .join(format!("{}.json", sha1_hex(instance.as_bytes())))
}

fn read(path: &Path) -> io::Result<Vec<LaunchAttempt>> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn storage_error(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!("无法保存或读取本次启动记录：{e}"),
    )
}

fn record_error(error: &CommandError) -> CommandError {
    let message = crate::session_log::redact_for_display(error.message.as_bytes());
    let mut saved = CommandError::new(error.code, message.chars().take(2048).collect::<String>());
    saved.problem.clone_from(&error.problem);
    saved
}

fn push_stage(record: &mut LaunchAttempt, stage: ylmcl_contract::LaunchStage) {
    if record.observations.len() < 32 && record.observations.last().is_none_or(|s| s.stage != stage)
    {
        record.observations.push(ylmcl_contract::LaunchObservation {
            stage,
            at_unix_ms: crate::unix_ms(),
        });
    }
}

impl AppService {
    /// Window observations arrive after spawn; the exact session, never the newest
    /// record or the selected instance, owns a late notification.
    pub fn record_window_observation(
        &self,
        instance: &str,
        session: &str,
        stage: ylmcl_contract::LaunchStage,
    ) -> Result<(), CommandError> {
        use ylmcl_contract::LaunchStage::*;
        if !matches!(
            stage,
            WaitingForWindow
                | WindowReady
                | ExitedBeforeWindow
                | WindowSlow
                | WindowDetectionUnavailable
        ) {
            return Err(CommandError::invalid_argument("不是窗口观察事件"));
        }
        let file = path(self.require_data_dir()?, instance);
        let _lease =
            FileLease::acquire_exclusive(&file.with_extension("lock")).map_err(storage_error)?;
        let mut memory = self.volatile_attempts.lock().unwrap();
        if let Some(row) = memory
            .iter_mut()
            .find(|r| r.instance_id == instance && r.session_id.as_deref() == Some(session))
        {
            push_stage(row, stage);
            return Ok(());
        }
        drop(memory);
        let mut items = read(&file).map_err(storage_error)?;
        if let Some(row) = items
            .iter_mut()
            .find(|r| r.instance_id == instance && r.session_id.as_deref() == Some(session))
        {
            push_stage(row, stage);
            write_atomic_blocking(&file, &serde_json::to_vec(&items).map_err(storage_error)?)
                .map_err(storage_error)?;
        }
        Ok(())
    }

    pub fn launch_attempts(&self, instance: &str) -> Result<Vec<LaunchAttempt>, CommandError> {
        let disk = read(&path(self.require_data_dir()?, instance));
        let memory = self.volatile_attempts.lock().unwrap();
        let local: Vec<_> = memory
            .iter()
            .filter(|r| r.instance_id == instance)
            .cloned()
            .collect();
        let mut items = match disk {
            Ok(items) => items,
            Err(_) if !local.is_empty() => Vec::new(),
            Err(e) => return Err(storage_error(e)),
        };
        for attempt in local {
            items.retain(|r| r.id != attempt.id);
            items.push(attempt);
        }
        items.sort_by(|a, b| {
            b.started_unix_ms
                .cmp(&a.started_unix_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(items)
    }

    fn remember_unsaved(&self, mut record: LaunchAttempt) {
        let mut memory = self.volatile_attempts.lock().unwrap();
        record.memory_only = true;
        memory.retain(|r| r.id != record.id || r.instance_id != record.instance_id);
        if memory.len() >= HISTORY * 2 {
            memory.remove(0);
        }
        memory.push(record);
    }
}

pub(crate) struct Attempt {
    record: LaunchAttempt,
    service: AppService,
}

impl Attempt {
    pub async fn begin(
        service: &AppService,
        request: &LaunchRequest,
        resume_java: bool,
    ) -> Result<Option<Self>, CommandError> {
        let Some(instance) = &request.instance_id else {
            return Ok(None);
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let id = request.attempt_id.clone().unwrap_or_else(|| {
            format!(
                "a-{:x}-{:x}-{:x}",
                now.as_nanos(),
                std::process::id(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            )
        });
        if id.is_empty()
            || id.len() > 80
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(CommandError::invalid_argument("无效的启动记录编号。"));
        }
        let record = LaunchAttempt {
            observations: Vec::new(),
            environment: Default::default(),
            id,
            instance_id: instance.clone(),
            started_unix_ms: now.as_millis() as u64,
            finished: false,
            player_name: None,
            java_task_id: None,
            session_id: None,
            error: None,
            memory_only: false,
        };
        let mut attempt = Self {
            record,
            service: service.clone(),
        };
        attempt.record = attempt.save(Some(resume_java)).await?;
        Ok(Some(attempt))
    }

    // None updates this attempt; Some reserves a new click or explicitly resumes missing Java.
    async fn save(&self, admission: Option<bool>) -> Result<LaunchAttempt, CommandError> {
        let mut record = self.record.clone();
        let file = path(self.service.require_data_dir()?, &record.instance_id);
        let volatile = self.service.volatile_attempts.clone();
        let result = tokio::task::spawn_blocking(
            move || -> io::Result<Result<LaunchAttempt, CommandError>> {
                let _lease = FileLease::acquire_exclusive(&file.with_extension("lock"))?;
                let mut items = read(&file)?;
                if let Some(resume) = admission {
                    let memory = volatile.lock().unwrap();
                    let disk = items.iter().find(|a| a.id == record.id);
                    let unsaved = memory
                        .iter()
                        .find(|a| a.id == record.id && a.instance_id == record.instance_id);
                    let previous = if disk.is_some_and(|a| a.finished || a.session_id.is_some()) {
                        disk
                    } else {
                        unsaved.or(disk)
                    };
                    if let Some(previous) = previous {
                        if !resume
                            || previous.error.as_ref().map(|e| e.code)
                                != Some(ErrorCode::JavaNotFound)
                        {
                            return Ok(Err(CommandError::invalid_argument(
                                "这次启动已被处理，请重新点击启动。",
                            )));
                        }
                        record.started_unix_ms = previous.started_unix_ms;
                    } else if resume {
                        return Ok(Err(CommandError::invalid_argument(
                            "原启动记录已失效，请重新点击启动。",
                        )));
                    }
                }
                items.retain(|a| a.id != record.id);
                let index = items.partition_point(|a| a.started_unix_ms <= record.started_unix_ms);
                items.insert(index, record.clone());
                if items.len() > HISTORY {
                    items.drain(..items.len() - HISTORY);
                }
                let bytes = serde_json::to_vec(&items).map_err(io::Error::other)?;
                write_atomic_blocking(&file, &bytes).map_err(io::Error::other)?;
                Ok(Ok(record))
            },
        )
        .await
        .map_err(storage_error)?
        .map_err(storage_error);
        match result {
            Ok(Ok(saved)) => {
                self.service
                    .volatile_attempts
                    .lock()
                    .unwrap()
                    .retain(|r| r.id != saved.id || r.instance_id != saved.instance_id);
                Ok(saved)
            }
            Ok(Err(rejected)) => Err(rejected),
            Err(error) => {
                let mut pending = self.record.clone();
                if admission.is_some() {
                    pending.finished = true;
                    pending.error = Some(record_error(&error));
                }
                self.service.remember_unsaved(pending);
                Err(error)
            }
        }
    }

    pub fn observe(&mut self, stage: ylmcl_contract::LaunchStage) {
        push_stage(&mut self.record, stage);
    }
    pub fn environment(&mut self, key: &str, value: String) {
        self.record.environment.insert(key.to_owned(), value);
    }

    pub fn identity(&mut self, player_name: &str) {
        self.record.player_name = Some(player_name.to_owned());
    }

    pub async fn java_task(&mut self, id: &str) {
        self.record.java_task_id = Some(id.to_owned());
        let _ = self.save(None).await;
    }

    pub async fn session(&mut self, id: &str) {
        self.record.session_id = Some(id.to_owned());
        let _ = self.save(None).await;
    }

    pub async fn finish(mut self, result: &Result<LaunchReport, CommandError>) {
        self.record.finished = true;
        self.record.error = result.as_ref().err().map(record_error);
        let _ = self.save(None).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppConfig;
    fn service(path: &Path) -> AppService {
        AppService::new(AppConfig {
            data_dir: Some(path.to_path_buf()),
            ..Default::default()
        })
        .unwrap()
    }
    #[tokio::test]
    async fn late_window_events_stay_with_the_exact_session_and_ignore_unrelated_notifications() {
        let dir = tempfile::tempdir().unwrap();
        let app = service(dir.path());
        let mut request = LaunchRequest::for_instance("test");
        for (id, session) in [("first", "a"), ("later", "b")] {
            request.attempt_id = Some(id.into());
            let mut attempt = Attempt::begin(&app, &request, false)
                .await
                .unwrap()
                .unwrap();
            attempt.observe(ylmcl_contract::LaunchStage::StartingProcess);
            attempt.session(session).await;
        }
        app.record_window_observation("test", "a", ylmcl_contract::LaunchStage::WindowReady)
            .unwrap();
        app.record_window_observation("test", "unrelated", ylmcl_contract::LaunchStage::WindowSlow)
            .unwrap();
        let rows = app.launch_attempts("test").unwrap();
        for row in rows {
            assert_eq!(
                row.observations
                    .iter()
                    .any(|r| r.stage == ylmcl_contract::LaunchStage::WindowReady),
                row.id == "first"
            );
            assert!(!row
                .observations
                .iter()
                .any(|r| r.stage == ylmcl_contract::LaunchStage::WindowSlow));
        }
    }

    #[tokio::test]
    async fn same_java_click_resumes_once_and_reopening_keeps_its_own_error() {
        let dir = tempfile::tempdir().unwrap();
        let app = service(dir.path());
        let mut req = LaunchRequest::for_instance("valley");
        req.attempt_id = Some("click-one".into());
        let first = Attempt::begin(&app, &req, false).await.unwrap().unwrap();
        first
            .finish(&Err(CommandError::new(ErrorCode::JavaNotFound, "Java 21")))
            .await;
        let reopened = service(dir.path());
        let mut resumed = Attempt::begin(&reopened, &req, true)
            .await
            .unwrap()
            .unwrap();
        assert!(Attempt::begin(&app, &req, true).await.is_err());
        resumed.java_task("java-2").await;
        resumed
            .finish(&Err(CommandError::new(
                ErrorCode::InstallFailed,
                "disk full",
            )))
            .await;
        let rows = service(dir.path()).launch_attempts("valley").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].java_task_id.as_deref(), Some("java-2"));
        assert_eq!(rows[0].error.as_ref().unwrap().message, "disk full");
        assert!(rows[0].session_id.is_none());
        assert!(app.launch_attempts("forest").unwrap().is_empty());
        assert!(Attempt::begin(&app, &req, false).await.is_err());
        assert_eq!(app.launch_attempts("valley").unwrap(), rows);
    }
    #[tokio::test]
    async fn missing_java_can_resume_after_the_journal_becomes_writable_again() {
        let dir = tempfile::tempdir().unwrap();
        let app = service(dir.path());
        let mut request = LaunchRequest::for_instance("valley");
        request.attempt_id = Some("java-click".into());
        let first = Attempt::begin(&app, &request, false)
            .await
            .unwrap()
            .unwrap();
        let journal = dir.path().join("launch-history");
        let original = dir.path().join("offline-journal");
        std::fs::rename(&journal, &original).unwrap();
        std::fs::write(&journal, b"occupied").unwrap();
        first
            .finish(&Err(CommandError::new(
                ErrorCode::JavaNotFound,
                "missing Java",
            )))
            .await;
        assert!(app.launch_attempts("valley").unwrap()[0].memory_only);
        std::fs::remove_file(&journal).unwrap();
        std::fs::rename(original, &journal).unwrap();
        let resumed = Attempt::begin(&app, &request, true).await.unwrap().unwrap();
        assert!(!app.launch_attempts("valley").unwrap()[0].memory_only);
        resumed
            .finish(&Err(CommandError::new(ErrorCode::NetworkFailed, "offline")))
            .await;
        assert_eq!(
            app.launch_attempts("valley").unwrap()[0]
                .error
                .as_ref()
                .unwrap()
                .code,
            ErrorCode::NetworkFailed
        );
    }
    #[tokio::test]
    async fn failed_launch_before_instance_resolution_is_queryable_even_when_journal_cannot_be_written(
    ) {
        let dir = tempfile::tempdir().unwrap();
        let app = service(dir.path());
        let mut request = LaunchRequest::for_instance("gone");
        request.attempt_id = Some("first".into());
        let error = app.launch(request.clone()).await.unwrap_err();
        assert_eq!(app.launch_attempts("gone").unwrap()[0].error, Some(error));
        let full = tempfile::tempdir().unwrap();
        let app = service(full.path());
        std::fs::write(full.path().join("launch-history"), b"occupied").unwrap();
        let error = app.launch(request).await.unwrap_err();
        let actual = &app.launch_attempts("gone").unwrap()[0];
        assert!(actual.memory_only && actual.finished);
        assert_eq!(actual.error.as_ref(), Some(&error));
    }
}
