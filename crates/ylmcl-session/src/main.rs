#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    match supervisor::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("session supervisor: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
mod supervisor {
    use std::{
        fs::{File, OpenOptions},
        io::{self, BufRead, Read, Write},
        os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, process::CommandExt},
        path::Path,
        process::Command,
        time::{SystemTime, UNIX_EPOCH},
    };

    use windows_sys::Win32::{
        Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
        Storage::FileSystem::{
            FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
            FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
        },
        System::Threading::{GetExitCodeProcess, WaitForMultipleObjects, INFINITE},
    };
    use ylmcl_session::{
        windows::{identity, Process},
        SessionLog, Transfer, COMMIT, READY, VERSION,
    };

    fn invalid(reason: &'static str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, reason)
    }

    struct LogChanges(HANDLE);
    impl Drop for LogChanges {
        fn drop(&mut self) {
            unsafe { FindCloseChangeNotification(self.0) };
        }
    }
    impl LogChanges {
        fn open(file: &Path) -> Option<Self> {
            let dir: Vec<u16> = file
                .parent()?
                .as_os_str()
                .encode_wide()
                .chain([0])
                .collect();
            let handle = unsafe {
                FindFirstChangeNotificationW(
                    dir.as_ptr(),
                    0,
                    FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE,
                )
            };
            (handle != INVALID_HANDLE_VALUE && !handle.is_null()).then_some(Self(handle))
        }
    }

    fn maintain(log: &mut SessionLog) {
        if let Err(error) = log.maintain() {
            eprintln!("session log maintenance: {error}");
        }
    }

    pub fn run() -> io::Result<()> {
        let stdin = io::stdin();
        let mut input = stdin.lock();
        let mut bytes = Vec::new();
        (&mut input)
            .take(1024 * 1024)
            .read_until(b'\n', &mut bytes)?;
        let mut request: Transfer = serde_json::from_slice(&bytes)?;
        drop(bytes);
        if request.protocol != VERSION
            || !request.data.is_absolute()
            || !request.record.is_absolute()
            || !request.log.is_absolute()
            || request.record.file_stem().and_then(|name| name.to_str())
                != Some(&request.session_id)
        {
            return Err(invalid("invalid session handoff"));
        }
        // Keep a detached game on the same launcher/supervisor generation.
        std::fs::create_dir_all(request.data.join("native-desktop"))?;
        let _activity = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .share_mode(3)
            .open(request.data.join("native-desktop/activity.lease"))?;
        _activity.try_lock_shared().map_err(io::Error::other)?;
        let game = Process::confirmed(request.game)?;
        let launcher = Process::confirmed(request.launcher)?;
        let java_lock = request
            .java_lock
            .as_ref()
            .map(|path| {
                let file = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .share_mode(3)
                    .open(path)?;
                file.try_lock_shared().map_err(io::Error::other)?;
                Ok::<File, io::Error>(file)
            })
            .transpose()?;
        // Recover the original executable from its confirmed process, not
        // from a command or a writable session file.
        let executable = launcher.executable()?;
        if !executable.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "launcher executable is missing",
            ));
        }
        io::stdout().write_all(&[READY])?;
        io::stdout().flush()?;
        let mut command = [0];
        input.read_exact(&mut command)?;
        if command != [COMMIT] {
            return Err(invalid("handoff was not committed"));
        }
        drop(input);
        let me = identity(std::process::id())?;
        let mut log = SessionLog::new(request.log.clone(), std::mem::take(&mut request.secrets));
        let mut changes = LogChanges::open(&request.log);
        loop {
            let Some(watcher) = &changes else {
                // A volume without change notifications still gets bounded,
                // redacted logging rather than writing raw logs indefinitely.
                if game.exited(1000)? {
                    break;
                }
                maintain(&mut log);
                continue;
            };
            let handles = [game.as_raw(), watcher.0];
            match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) } {
                WAIT_OBJECT_0 => break,
                value if value == WAIT_OBJECT_0 + 1 => {
                    // Batch a burst of writers. For a quiet log the native wait
                    // above is indefinite, with no periodic process polling.
                    if game.exited(250)? {
                        break;
                    }
                    if unsafe { FindNextChangeNotification(watcher.0) } == 0 {
                        changes = None;
                    }
                    maintain(&mut log);
                }
                _ => return Err(io::Error::last_os_error()),
            }
        }
        let mut code = 0;
        if unsafe { GetExitCodeProcess(game.as_raw(), &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let terminal = publish_exit(&request, me, code, &mut log);
        drop(java_lock);
        // Restore even if a full disk prevented the receipt. The new
        // application can still reconcile the known-dead process safely.
        launcher.exited(INFINITE)?;
        Command::new(executable)
            .arg("--data-dir")
            .arg(&request.data)
            .arg("--restore-session")
            .arg(&request.session_id)
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .spawn()?;
        terminal
    }

    fn publish_exit(
        request: &Transfer,
        me: ylmcl_session::ProcessIdentity,
        code: u32,
        log: &mut SessionLog,
    ) -> io::Result<()> {
        maintain(log);
        let mut receipt: serde_json::Value = serde_json::from_reader(File::open(&request.record)?)?;
        if receipt["owner_pid"].as_u64() != Some(u64::from(me.pid))
            || receipt["owner_created"].as_u64() != Some(me.created)
            || receipt["pid"].as_u64() != Some(u64::from(request.game.pid))
            || receipt["process_created"].as_u64() != Some(request.game.created)
            || receipt["session_id"].as_str() != Some(&request.session_id)
            || receipt["state"].as_str() != Some("started")
        {
            return Err(invalid("session ownership changed"));
        }
        let ended = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        if let Ok(mut out) = OpenOptions::new().append(true).open(&request.log) {
            let _ = writeln!(out, "ended_unix_ms: {ended}\nstate: exited\nexit_code: {}\nreason: natural_exit\nprocess_alive: false", code as i32);
        }
        receipt["state"] = "exited".into();
        receipt["reason"] = "natural_exit".into();
        receipt["ended_unix_ms"] = ended.into();
        receipt["exit_code"] = (code as i32).into();
        let dir = request
            .record
            .parent()
            .ok_or_else(|| invalid("invalid receipt path"))?;
        // Keep the standalone supervisor small. tempfile passes both names
        // straight to Windows, so extend their shared parent, never the leaf.
        let dir = dir.canonicalize()?;
        let record = dir.join(
            request
                .record
                .file_name()
                .ok_or_else(|| invalid("missing receipt name"))?,
        );
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut temp, &receipt)?;
        temp.as_file().sync_all()?;
        temp.persist(record).map_err(|error| error.error)?;
        // The durable process receipt stays authoritative. This hint lets
        // an already reopened workbench find the exact failed session.
        if code != 0 {
            if let Some(instance) = receipt["instance_id"].as_str() {
                let _ = ylmcl_session::ExitNotice {
                    instance: instance.to_owned(),
                    session: request.session_id.clone(),
                }
                .publish(&request.data);
            }
        }
        Ok(())
    }
}
