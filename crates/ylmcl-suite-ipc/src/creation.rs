//! Durable handoff between the desktop (catalog/Java) and the optional server manager.
//! The journal lock orders commands against phase changes; the shared worker lease
//! spans the IPC handoff, and disappears on process death without a heartbeat timeout.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use ylmcl_download::CancelToken;
use ylmcl_storage::{write_atomic_blocking, FileLease};

type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Resolve,
    Java,
    Handoff,
    Core,
    Archive,
    Mods,
    Extract,
    LoaderDownload,
    Installer,
    Publish,
}
impl Phase {
    fn pausable(self) -> bool {
        matches!(
            self,
            Self::Core | Self::Archive | Self::Mods | Self::LoaderDownload
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Running,
    Pausing,
    Paused,
    Stopping,
    Stopped,
    Failed,
    Interrupted,
    Done,
}
impl Status {
    pub fn live(self) -> bool {
        matches!(
            self,
            Self::Running | Self::Pausing | Self::Paused | Self::Stopping
        )
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub attempt: u64,
    pub input: Value,
    #[serde(default)]
    pub started: u64,
    pub phase: Phase,
    pub status: Status,
    pub result: Option<Value>,
    pub error: Option<String>,
    manager: bool,
    pub bytes: Option<(u64, Option<u64>)>,
}
impl Row {
    fn transition(&self, action: &str) -> Option<Status> {
        match (action, self.status) {
            ("pause", Status::Running) if self.phase.pausable() => Some(Status::Pausing),
            ("resume", Status::Paused) => Some(Status::Running),
            ("stop", Status::Running | Status::Pausing | Status::Paused)
                if self.phase != Phase::Publish =>
            {
                Some(Status::Stopping)
            }
            _ => None,
        }
    }
    pub fn view(&self, free: bool) -> Value {
        let mut view = serde_json::json!(self);
        let mut actions: Vec<_> = ["pause", "resume", "stop"]
            .into_iter()
            .filter(|a| self.transition(a).is_some())
            .collect();
        if free
            && matches!(
                self.status,
                Status::Stopped | Status::Failed | Status::Interrupted
            )
        {
            actions.push("retry");
        }
        view["actions"] = serde_json::json!(actions);
        view.as_object_mut().unwrap().remove("manager");
        view
    }
}
#[derive(Clone)]
pub struct Journal(PathBuf);
impl Journal {
    pub fn new(suite: &Path) -> Self {
        Self(suite.join("creation-tasks"))
    }
    pub fn cache(&self) -> PathBuf {
        self.0.join("cache")
    }
    fn lock(&self) -> Result<FileLease> {
        FileLease::acquire_exclusive(&self.0.join("journal.lock")).map_err(err)
    }
    fn worker(&self, shared: bool) -> Result<Option<FileLease>> {
        FileLease::try_acquire(&self.0.join("worker.lock"), shared).map_err(err)
    }
    fn read(&self) -> Result<Vec<Row>> {
        match fs::read(self.0.join("tasks.json")) {
            Ok(b) => serde_json::from_slice(&b).map_err(err),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(err(e)),
        }
    }
    fn save(&self, rows: &[Row]) -> Result<()> {
        write_atomic_blocking(
            self.0.join("tasks.json"),
            &serde_json::to_vec(rows).map_err(err)?,
        )
        .map_err(err)
    }
    fn recover(&self, rows: &mut [Row]) -> Result<()> {
        if rows.iter().any(|r| r.status.live()) && self.worker(false)?.is_some() {
            for r in rows.iter_mut().filter(|r| r.status.live()) {
                r.status = Status::Interrupted;
            }
            self.save(rows)?;
        }
        Ok(())
    }
    pub fn list(&self) -> Result<Vec<Row>> {
        if !self.0.try_exists().map_err(err)? {
            return Ok(vec![]);
        }
        let _lock = self.lock()?;
        let mut rows = self.read()?;
        self.recover(&mut rows)?;
        Ok(rows)
    }
    pub fn start(
        &self,
        id: &str,
        input: Option<Value>,
        retry: Option<u64>,
    ) -> Result<(Run, FileLease, Row)> {
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("无效建服任务编号".into());
        }
        let _lock = self.lock()?;
        let mut rows = self.read()?;
        self.recover(&mut rows)?;
        if rows.iter().any(|r| r.status.live()) {
            return Err("已有建服任务正在处理，请到建服任务查看。".into());
        }
        let old = rows.iter().position(|r| r.id == id);
        let (input, attempt) = match (old, input, retry) {
            (None, Some(input), None) => (input, 1),
            (Some(i), None, Some(n))
                if rows[i].attempt == n
                    && matches!(
                        rows[i].status,
                        Status::Failed | Status::Interrupted | Status::Stopped
                    ) =>
            {
                (rows[i].input.clone(), n + 1)
            }
            _ => return Err("该次提交已有记录，或任务已经变化，请刷新建服任务。".into()),
        };
        let worker = self.worker(true)?.ok_or("建服任务正在交接")?;
        let row = Row {
            id: id.into(),
            attempt,
            input,
            started: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            phase: Phase::Resolve,
            status: Status::Running,
            result: None,
            error: None,
            manager: false,
            bytes: None,
        };
        if let Some(i) = old {
            rows.remove(i);
        }
        rows.insert(0, row.clone());
        // Bound successful history only; never discard an unfinished/retryable request.
        let mut done = 0;
        rows.retain(|r| {
            if r.status == Status::Done {
                done += 1;
            }
            r.status != Status::Done || done <= 30
        });
        self.save(&rows)?;
        Ok((
            Run {
                journal: self.clone(),
                id: id.into(),
                attempt,
                manager: false,
            },
            worker,
            row,
        ))
    }
    pub fn attach(&self, id: &str, attempt: u64) -> Result<(Run, FileLease)> {
        let _lock = self.lock()?;
        let mut rows = self.read()?;
        self.recover(&mut rows)?;
        let row = locate(&mut rows, id, attempt)?;
        if row.manager || row.phase != Phase::Handoff || row.status != Status::Running {
            return Err("建服交接已停止或失效".into());
        }
        let lease = self.worker(true)?.ok_or("建服任务正在切换")?;
        row.manager = true;
        self.save(&rows)?;
        Ok((
            Run {
                journal: self.clone(),
                id: id.into(),
                attempt,
                manager: true,
            },
            lease,
        ))
    }
    pub fn command(&self, id: &str, attempt: u64, action: &str) -> Result<Row> {
        let _lock = self.lock()?;
        let mut rows = self.read()?;
        self.recover(&mut rows)?;
        let row = locate(&mut rows, id, attempt)?;
        row.status = row
            .transition(action)
            .ok_or("当前步骤已变化，不能执行这个操作。")?;
        let out = row.clone();
        self.save(&rows)?;
        Ok(out)
    }
}
fn locate<'a>(rows: &'a mut [Row], id: &str, attempt: u64) -> Result<&'a mut Row> {
    rows.iter_mut()
        .find(|r| r.id == id && r.attempt == attempt)
        .ok_or_else(|| "建服任务已经变化，请刷新。".into())
}

#[derive(Clone)]
pub struct Run {
    journal: Journal,
    id: String,
    attempt: u64,
    manager: bool,
}
impl Run {
    pub fn cache(&self) -> PathBuf {
        self.journal.cache()
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn attempt(&self) -> u64 {
        self.attempt
    }
    fn edit<T>(&self, f: impl FnOnce(&mut Row) -> Result<T>) -> Result<T> {
        let _lock = self.journal.lock()?;
        let mut rows = self.journal.read()?;
        let row = locate(&mut rows, &self.id, self.attempt)?;
        if row.manager != self.manager || !row.status.live() {
            return Err("建服任务已交接或结束".into());
        }
        let out = f(row)?;
        self.journal.save(&rows)?;
        Ok(out)
    }
    fn enter_now(&self, phase: Phase) -> Result<bool> {
        let _lock = self.journal.lock()?;
        let mut rows = self.journal.read()?;
        let row = locate(&mut rows, &self.id, self.attempt)?;
        if matches!(row.status, Status::Paused | Status::Pausing) {
            return Ok(false);
        }
        if row.manager != self.manager || row.status != Status::Running {
            return Err("已按请求停止建服".into());
        }
        row.phase = phase;
        row.bytes = None;
        self.journal.save(&rows)?;
        Ok(true)
    }
    pub async fn enter(&self, phase: Phase) -> Result<()> {
        while !self.enter_now(phase)? {
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        Ok(())
    }
    pub fn finish(&self, result: &Result<Value>) -> Result<()> {
        self.edit(|row| {
            match result {
                Ok(value) => {
                    row.status = Status::Done;
                    row.result = Some(value.clone());
                }
                Err(_) if row.status == Status::Stopping => row.status = Status::Stopped,
                Err(e) => {
                    row.status = Status::Failed;
                    row.error = Some(e.clone());
                }
            }
            Ok(())
        })
    }
    pub fn progress(&self, bytes: u64, total: Option<u64>) -> Result<()> {
        self.edit(|row| {
            row.bytes = Some((bytes, total));
            Ok(())
        })
    }
    fn ack_pause(&self) -> Result<()> {
        self.edit(|row| {
            if row.status == Status::Pausing {
                row.status = Status::Paused;
            }
            Ok(())
        })
    }
    pub fn monitor(&self) -> Monitor {
        let run = self.clone();
        let token = CancelToken::default();
        let control = token.clone();
        let task = tokio::spawn(async move {
            loop {
                // Atomic rename publishes the whole record. Readers need no writer lock.
                let state = run
                    .journal
                    .read()
                    .and_then(|mut rows| Ok(locate(&mut rows, &run.id, run.attempt)?.status));
                match state {
                    Ok(Status::Pausing) => {
                        control.set_paused(true);
                        let _ = run.ack_pause();
                    }
                    Ok(Status::Running | Status::Paused) => {
                        let pause = matches!(state, Ok(Status::Paused));
                        if control.is_paused() != pause {
                            control.set_paused(pause);
                        }
                    }
                    _ => {
                        control.cancel();
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_millis(180)).await;
            }
        });
        Monitor { token, task }
    }
}
pub struct Monitor {
    pub token: CancelToken,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Monitor {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const ID: &str = "aabbccddeeff00112233445566778899";
    #[test]
    fn owner_survives_handoff_and_stale_controls_cannot_cross_attempts() {
        let dir = tempfile::tempdir().unwrap();
        let j = Journal::new(dir.path());
        let (host, lease, _) = j
            .start(ID, Some(json!({"version":"1.20.1"})), None)
            .unwrap();
        assert!(j.command(ID, 1, "pause").is_err());
        host.enter_now(Phase::Handoff).unwrap();
        let (manager, other) = j.attach(ID, 1).unwrap();
        drop(lease);
        assert!(host.finish(&Err("IPC lost".into())).is_err());
        assert!(j.start(ID, None, Some(1)).is_err());
        manager.enter_now(Phase::Archive).unwrap();
        assert_eq!(j.command(ID, 1, "pause").unwrap().status, Status::Pausing);
        manager.ack_pause().unwrap();
        assert_eq!(j.list().unwrap()[0].status, Status::Paused);
        assert!(!manager.enter_now(Phase::Extract).unwrap());
        j.command(ID, 1, "resume").unwrap();
        manager.enter_now(Phase::Installer).unwrap();
        assert!(j.command(ID, 1, "pause").is_err());
        j.command(ID, 1, "stop").unwrap();
        assert!(manager.enter_now(Phase::Publish).is_err());
        manager.finish(&Err("stopped".into())).unwrap();
        drop(other);
        let (second, guard, row) = j.start(ID, None, Some(1)).unwrap();
        assert_eq!(row.input["version"], "1.20.1");
        assert!(j.command(ID, 1, "stop").is_err());
        drop(guard);
        drop(second);
        assert_eq!(
            Journal::new(dir.path()).list().unwrap()[0].status,
            Status::Interrupted
        );
        let (last, _guard, _) = j.start(ID, None, Some(2)).unwrap();
        last.enter_now(Phase::Publish).unwrap();
        assert!(j.command(ID, 3, "stop").is_err());
        last.finish(&Ok(json!({"id":"registered"}))).unwrap();
        assert_eq!(
            j.list().unwrap()[0].result.as_ref().unwrap()["id"],
            "registered"
        );
    }
}
