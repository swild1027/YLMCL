//! The existing monitor is the sole writer until a requested handoff commits.
use super::{write_session, ProcessObservation, SessionRecord, SessionScope};
use serde::{Deserialize, Serialize};
use std::path::Path;
use tokio::process::Child;
use tokio::sync::oneshot;
use ylmcl_contract::{CommandError, ErrorCode};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ReceiptOwner {
    Detached,
    Supervisor,
}

pub struct SessionExit {
    pub restore: bool,
    /// True means the live game was handed off. False means it already exited.
    pub reply: oneshot::Sender<Result<bool, CommandError>>,
}

pub struct DesktopSessionControl {
    /// Delivered only after log finalization and release of the session lease.
    pub finished: oneshot::Sender<ylmcl_contract::SessionReport>,
    pub exit: Option<oneshot::Receiver<SessionExit>>,
    pub capture_console: bool,
}

impl DesktopSessionControl {
    pub(crate) fn observe(finished: oneshot::Sender<()>) -> Self {
        let (tx, rx) = oneshot::channel();
        // The legacy observer only waits for settlement. No success signal on monitor loss.
        tokio::spawn(async move {
            if rx.await.is_ok() {
                let _ = finished.send(());
            }
        });
        Self {
            finished: tx,
            exit: None,
            capture_console: true,
        }
    }

    pub(super) fn split(
        self,
    ) -> (
        Option<oneshot::Sender<ylmcl_contract::SessionReport>>,
        Option<oneshot::Receiver<SessionExit>>,
    ) {
        (Some(self.finished), self.exit)
    }
}

pub(super) fn child_creation(child: &Child) -> Option<u64> {
    #[cfg(windows)]
    {
        // SAFETY: this borrowed, unreaped Child owns the kernel process handle.
        unsafe { ylmcl_session::windows::creation_for_handle(child.raw_handle()?) }.ok()
    }
    #[cfg(not(windows))]
    {
        let _ = child;
        None
    }
}

pub(super) fn observe_identity(
    pid: u32,
    created: Option<u64>,
    fallback: &impl Fn(u32) -> ProcessObservation,
) -> ProcessObservation {
    #[cfg(windows)]
    if let Some(created) = created {
        return match ylmcl_session::windows::Process::open(pid) {
            Ok(process) => match process.creation() {
                Ok(actual) if actual != created => ProcessObservation::Exited,
                Ok(_) => match process.exited(0) {
                    Ok(true) => ProcessObservation::Exited,
                    Ok(false) => ProcessObservation::Alive,
                    Err(_) => ProcessObservation::Unknown,
                },
                Err(_) => ProcessObservation::Unknown,
            },
            Err(error) if error.raw_os_error() == Some(87) => ProcessObservation::Exited,
            Err(_) => ProcessObservation::Unknown,
        };
    }
    #[cfg(not(windows))]
    let _ = created;
    fallback(pid)
}

fn failed(error: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!("无法移交游戏会话：{error}"),
    )
}

pub(super) async fn commit(
    restore: bool,
    child: &mut Child,
    scope: &SessionScope,
    record: &mut SessionRecord,
    resources: HandoffResources<'_>,
) -> Result<bool, CommandError> {
    let HandoffResources {
        log,
        secrets,
        java,
        data,
    } = resources;
    // Don't reap here: the original monitor must collect the exit outcome.
    #[cfg(windows)]
    if let Some(created) = record.process_created {
        if !matches!(
            observe_identity(record.pid, Some(created), &super::observe_process),
            ProcessObservation::Alive
        ) {
            return Ok(false);
        }
    }
    let mut published = record.clone();
    if !restore {
        #[cfg(windows)]
        if record.process_created.is_none() {
            return Err(failed("无法确认当前 Java 进程身份"));
        }
        published.owner_pid = 0;
        published.owner_created = None;
        published.handoff = Some(ReceiptOwner::Detached);
        write_session(scope, record, &published).await?;
        *record = published;
        return Ok(true);
    }

    #[cfg(windows)]
    {
        use ylmcl_session::{windows::identity, ProcessIdentity, Transfer, VERSION};
        let game = ProcessIdentity {
            pid: child.id().ok_or_else(|| failed("游戏进程已经结束"))?,
            created: record
                .process_created
                .ok_or_else(|| failed("缺少 Java 进程身份"))?,
        };
        let transfer = Transfer {
            protocol: VERSION,
            game,
            launcher: identity(std::process::id()).map_err(failed)?,
            session_id: record.session_id.clone(),
            record: super::session_path(scope, &record.session_id),
            log: log.to_path_buf(),
            java_lock: java.map(|lease| lease.path.clone()),
            data: data
                .ok_or_else(|| failed("缺少启动器资料目录"))?
                .to_path_buf(),
            secrets: secrets.to_vec(),
        };
        let mut supervisor = match tokio::task::spawn_blocking(move || windows::prepare(transfer))
            .await
            .map_err(failed)?
        {
            Ok(supervisor) => supervisor,
            Err(_)
                if matches!(
                    observe_identity(game.pid, Some(game.created), &super::observe_process),
                    ProcessObservation::Exited
                ) =>
            {
                return Ok(false)
            }
            Err(error) => return Err(failed(error)),
        };

        if !matches!(
            observe_identity(game.pid, Some(game.created), &super::observe_process),
            ProcessObservation::Alive
        ) {
            return Ok(false);
        }

        // The exclusive game lock still belongs to the original monitor. The
        // durable supervised receipt will block writers until that owner
        // publishes the terminal outcome, even if Java exits in the meantime.
        published.owner_pid = supervisor.identity.pid;
        published.owner_created = Some(supervisor.identity.created);
        published.handoff = Some(ReceiptOwner::Supervisor);
        write_session(scope, record, &published).await?;
        if let Err(error) = supervisor.commit() {
            write_session(scope, &published, record).await?;
            return Err(failed(error));
        }
        *record = published;
        Ok(true)
    }
    #[cfg(not(windows))]
    {
        let _ = (child, log, secrets, java, data);
        Err(failed("该平台暂不支持独立会话监控"))
    }
}

pub(super) struct HandoffResources<'a> {
    pub log: &'a Path,
    pub secrets: &'a [String],
    pub java: Option<&'a crate::java::JavaRuntimeLease>,
    pub data: Option<&'a Path>,
}

#[cfg(windows)]
mod windows {
    use std::{
        io::{self, Read, Write},
        os::windows::process::CommandExt,
        process::{Child, ChildStdin, Command, Stdio},
        sync::mpsc,
        time::Duration,
    };
    use ylmcl_session::{windows::identity, ProcessIdentity, Transfer, COMMIT, READY};

    pub(super) struct Prepared {
        child: Child,
        pipe: Option<ChildStdin>,
        committed: bool,
        pub(super) identity: ProcessIdentity,
    }

    impl Drop for Prepared {
        fn drop(&mut self) {
            if !self.committed {
                // This is the new supervisor child, never the game child.
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
    }

    impl Prepared {
        pub(super) fn commit(&mut self) -> io::Result<()> {
            let mut pipe = self.pipe.take().expect("prepared supervisor pipe");
            // No buffered flush is needed. Success means the commit byte
            // reached the anonymous pipe; only then may the original owner quit.
            pipe.write_all(&[COMMIT])?;
            self.committed = true;
            Ok(())
        }
    }

    #[cfg(any(test, embedded_supervisor))]
    // Keep the verified file open until CreateProcess returns. A closed beta
    // has no signed update envelope, so pin the exact paired binary at build time.
    fn verify_companion(path: &std::path::Path, expected: &str) -> io::Result<std::fs::File> {
        use sha2::{Digest, Sha256};
        use std::os::windows::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ)
            .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let metadata = file.metadata()?;
        let changed = || {
            io::Error::other("游戏监控组件校验失败，已停止交接。请检查启动器资料目录中的运行组件。")
        };
        if !metadata.is_file() || crate::player::is_link(&metadata) {
            return Err(changed());
        }
        let mut sha = Sha256::new();
        io::copy(&mut file, &mut sha)?;
        if !format!("{:x}", sha.finalize()).eq_ignore_ascii_case(expected) {
            return Err(changed());
        }
        Ok(file)
    }

    #[test]
    fn a_different_helper_cannot_receive_the_session() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("companion");
        std::fs::write(&path, b"abc").unwrap();
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let held = verify_companion(&path, hash).unwrap();
        assert!(std::fs::write(&path, b"abc").is_err());
        drop(held);
        std::fs::write(&path, b"xyz").unwrap();
        assert!(verify_companion(&path, hash).is_err());
    }

    #[cfg(any(test, embedded_supervisor))]
    struct Companion {
        path: std::path::PathBuf,
        _verified: std::fs::File,
        _parents: [std::fs::File; 2],
    }

    #[cfg(any(test, embedded_supervisor))]
    fn companion(data: &std::path::Path, bytes: &[u8], expected: &str) -> io::Result<Companion> {
        use sha2::{Digest, Sha256};
        if !data.is_absolute()
            || expected.len() != 64
            || !expected.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(io::Error::other("游戏监控组件位置或校验信息无效"));
        }
        // Never trust an adjacent runtime, or replace a file supplied by
        // another writer. Pin the two ordinary directories through spawn.
        let ensure = |dir: &std::path::Path| -> io::Result<std::fs::File> {
            match std::fs::create_dir(dir) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
            Ok(ylmcl_storage::pin_directory(dir, false)?.0)
        };
        let native = data.join("native-desktop");
        let folder = native.join("runtime");
        let parents = [ensure(&native)?, ensure(&folder)?];
        let path = folder.join(format!("session-{expected}.exe"));
        let verified = match verify_companion(&path, expected) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if !format!("{:x}", Sha256::digest(bytes)).eq_ignore_ascii_case(expected) {
                    return Err(io::Error::other(
                        "内置游戏监控组件已损坏，请重新获取启动器。",
                    ));
                }
                let mut draft = tempfile::NamedTempFile::new_in(&folder)?;
                draft.write_all(bytes)?;
                draft.as_file().sync_all()?;
                match draft.persist_noclobber(&path) {
                    Ok(file) => drop(file),
                    Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e.error),
                }
                verify_companion(&path, expected)?
            }
            Err(e) => return Err(e),
        };
        Ok(Companion {
            path,
            _verified: verified,
            _parents: parents,
        })
    }

    #[test]
    fn single_file_helper_is_verified_reusable_and_never_replaces_foreign_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let root = temp.path();
        assert!(companion(root, b"xyz", hash).is_err());
        let path = companion(root, b"abc", hash).unwrap().path;
        let first = std::fs::metadata(&path).unwrap().modified().unwrap();
        let guard = companion(root, b"abc", hash).unwrap();
        assert!(std::fs::write(&path, b"xyz").is_err());
        drop(guard);
        assert_eq!(first, std::fs::metadata(&path).unwrap().modified().unwrap());
        std::fs::write(&path, b"xyz").unwrap();
        assert!(companion(root, b"abc", hash).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"xyz");
        std::fs::remove_file(&path).unwrap();
        drop(companion(root, b"abc", hash).unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
    }

    #[cfg(embedded_supervisor)]
    #[test]
    fn embedded_supervisor_can_handshake_in_an_empty_profile() {
        let dir = tempfile::tempdir().unwrap();
        let me = identity(std::process::id()).unwrap();
        let transfer = || Transfer {
            protocol: ylmcl_session::VERSION,
            game: me,
            launcher: me,
            session_id: "probe".into(),
            record: dir.path().join("probe.json"),
            log: dir.path().join("probe.log"),
            java_lock: None,
            data: dir.path().to_owned(),
            secrets: vec![],
        };
        // Exercise READY and abort before COMMIT. The helper can neither
        // take ownership of the test process nor start a restore.
        drop(prepare(transfer()).unwrap());
        drop(prepare(transfer()).unwrap());
        let runtime = dir.path().join("native-desktop/runtime");
        let mut files = std::fs::read_dir(runtime).unwrap();
        let exe = files.next().unwrap().unwrap().path();
        assert!(files.next().is_none());
        assert_eq!(
            std::fs::read(&exe).unwrap(),
            include_bytes!(env!("YLMCL_BETA_SUPERVISOR_PATH")).as_slice()
        );
        std::fs::write(&exe, b"not the helper").unwrap();
        assert!(prepare(transfer()).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"not the helper");
    }

    pub(super) fn prepare(transfer: Transfer) -> io::Result<Prepared> {
        #[cfg(embedded_supervisor)]
        let embedded = companion(
            &transfer.data,
            include_bytes!(env!("YLMCL_BETA_SUPERVISOR_PATH")),
            env!("YLMCL_BETA_SUPERVISOR_SHA256"),
        )?;
        #[cfg(embedded_supervisor)]
        let helper = &embedded.path;
        #[cfg(not(embedded_supervisor))]
        let helper = ylmcl_session::supervisor_path(&std::env::current_exe()?);
        let mut child = Command::new(helper)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let identity = match identity(child.id()) {
            Ok(identity) => identity,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        let mut pipe = child.stdin.take().expect("piped stdin");
        let mut output = child.stdout.take().expect("piped stdout");
        let mut prepared = Prepared {
            child,
            pipe: None,
            identity,
            committed: false,
        };
        let (send, receive) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("session-handoff".into())
            .spawn(move || {
                let result = (|| -> io::Result<ChildStdin> {
                    serde_json::to_writer(&mut pipe, &transfer)?;
                    pipe.write_all(b"\n")?;
                    let mut ready = [0];
                    output.read_exact(&mut ready)?;
                    if ready != [READY] {
                        return Err(io::Error::other("监控程序未确认会话"));
                    }
                    Ok(pipe)
                })();
                let _ = send.send(result);
            })?;
        prepared.pipe = Some(
            receive
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "等待监控程序超时"))??,
        );
        Ok(prepared)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::runtime::{
        ensure_previous_session_is_settled, new_coordination, start_recorded_session, BusyOwner,
        GameWriteGuard,
    };
    use std::{
        fs::File,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };

    #[tokio::test]
    async fn intentional_detach_still_protects_the_running_game_directory() {
        let dir = tempfile::tempdir().unwrap();
        let scope = SessionScope::for_game_dir(dir.path());
        let coordination = new_coordination();
        let id = "s-detach-fixture";
        let guard =
            GameWriteGuard::acquire(&coordination, scope.clone(), BusyOwner::Session(id.into()))
                .unwrap();
        let log = dir.path().join("game.log");
        File::create(&log).unwrap();
        let mut command = Command::new("powershell.exe");
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 15",
            ])
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let session = start_recorded_session(command, guard, id.into(), log)
            .await
            .unwrap();
        struct Fixture(Child);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = self.0.start_kill();
            }
        }
        let mut game = Fixture(session.child);
        let mut record = session.record;
        assert!(commit(
            false,
            &mut game.0,
            &scope,
            &mut record,
            HandoffResources {
                log: &session.log_path,
                secrets: &[],
                java: None,
                data: None,
            },
        )
        .await
        .unwrap());
        drop(session.guard);
        assert_eq!(record.handoff, Some(ReceiptOwner::Detached));
        assert!(ensure_previous_session_is_settled(&new_coordination(), &scope).is_err());
        game.0.kill().await.unwrap();
        drop(game);
        assert!(ensure_previous_session_is_settled(&new_coordination(), &scope).is_ok());
    }
}
