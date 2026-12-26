//! The Shell may load preview providers and cloud clients into the process
//! which hosts IFileDialog. Keep the modal picker native but its lifetime
//! separate from GPUI. No daemon, temporary files or paths in argv.
use crate::{dialog, platform};
use anyhow::{Context as _, Result, ensure};
use gpui::{BackgroundExecutor, PathPromptOptions};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    env,
    ffi::OsString,
    io::{self, BufRead, Read, Write},
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HWND,
        System::{
            Console::{GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
            Pipes::{GetNamedPipeServerProcessId, PeekNamedPipe},
            Threading::{
                CREATE_NO_WINDOW, OpenProcess, PROCESS_NAME_FORMAT,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
        UI::{
            Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled},
            WindowsAndMessaging::GetWindowThreadProcessId,
        },
    },
    core::{Owned, PWSTR},
};

const ARG: &str = "--ylmcl-native-picker";
static ENABLED: AtomicBool = AtomicBool::new(false);
const REQUEST_LIMIT: usize = 512 * 1024;
const REPLY_LIMIT: usize = 64 * 1024 * 1024;

// Rapid sequences (cancel, correct a choice, open again) shouldn't start
// the Shell from cold every time. At most one idle process, no polling.
// Dropping its stdin unblocks the child. No paths are kept in this slot.
const REUSE: Duration = Duration::from_millis(2500);
static KEEP_WARM: AtomicBool = AtomicBool::new(true);
static IDLE: parking_lot::Mutex<Option<(Instant, Child)>> = parking_lot::Mutex::new(None);

/// Disable the grace period when the application is parked or under pressure.
/// Never interrupt an active dialog.
pub fn set_file_dialog_reuse(enabled: bool) {
    KEEP_WARM.store(enabled, Ordering::Relaxed);
    if !enabled {
        IDLE.lock().take();
    }
}

fn acquire() -> Option<Child> {
    let idle = IDLE.lock().take();
    if let Some((since, mut child)) = idle
        && since.elapsed() < REUSE
        && matches!(child.try_wait(), Ok(None))
    {
        return Some(child);
    }
    Command::new(env::current_exe().ok()?)
        .arg(ARG)
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

fn release(child: Child, pool: &BackgroundExecutor) {
    let since = Instant::now();
    {
        let mut idle = IDLE.lock();
        if !KEEP_WARM.load(Ordering::Relaxed) {
            return;
        }
        *idle = Some((since, child));
    }
    let delay = pool.timer(REUSE);
    pool.spawn(async move {
        delay.await;
        let mut idle = IDLE.lock();
        if idle.as_ref().is_some_and(|(stamp, _)| *stamp == since) {
            idle.take();
        }
    })
    .detach();
}

#[derive(Serialize, Deserialize)]
enum Request {
    Open {
        files: bool,
        directories: bool,
        multiple: bool,
        prompt: Option<String>,
    },
    Save {
        directory: PathBuf,
        name: Option<String>,
    },
}
type Selection = Option<Vec<PathBuf>>;
type Reply = std::result::Result<Selection, String>;

impl Request {
    fn show(self, owner: HWND) -> Result<Selection> {
        let owner = (!owner.0.is_null()).then_some(owner);
        match self {
            Self::Open {
                files,
                directories,
                multiple,
                prompt,
            } => platform::file_open_dialog(
                PathPromptOptions {
                    files,
                    directories,
                    multiple,
                    prompt: prompt.map(Into::into),
                },
                owner,
            ),
            Self::Save { directory, name } => {
                Ok(platform::file_save_dialog(directory, name, owner)?.map(|path| vec![path]))
            }
        }
    }

    fn run(self, owner: HWND, pool: &BackgroundExecutor) -> Result<Selection> {
        if !ENABLED.load(Ordering::Relaxed) {
            return self.show(owner);
        }
        let message = frame(&(owner.0 as usize, &self), REQUEST_LIMIT)?;
        let Some(mut worker) = acquire() else {
            // Process creation may be disallowed by local policy. No picker
            // has appeared yet, so the existing STA is a safe fallback.
            return self.show(owner);
        };
        let enabled = !owner.0.is_null() && unsafe { IsWindowEnabled(owner).as_bool() };
        let result = (|| {
            let mut input = worker.stdin.take().context("missing picker input")?;
            let output = worker.stdout.as_mut().context("missing picker output")?;
            input.write_all(&message)?;
            dialog::wait_for_picker(input, || read_frame::<Reply>(output, REPLY_LIMIT))
        })();
        // Never issue a second request after a protocol error. Hold the
        // serialization lease until the modal loop has really ended.
        if result.is_err() {
            // A multi-selection can be larger than the pipe. Don't wait
            // for a child that is still trying to finish a discarded write.
            worker.stdout.take();
            worker.wait()?;
        }
        if result.is_err() && enabled
            && owns(owner, std::process::id())
            && !unsafe { IsWindowEnabled(owner).as_bool() }
        {
            // A shell extension may have terminated the process during Show.
            unsafe {
                let _ = EnableWindow(owner, true);
            }
        }
        let (reply, input) = result?;
        let selection = reply.map_err(anyhow::Error::msg)?;
        if let Some(paths) = &selection {
            let multi = matches!(self, Self::Open { multiple: true, .. });
            ensure!(
                !paths.is_empty()
                    && (multi || paths.len() == 1)
                    && paths.iter().all(|p| p.is_absolute()),
                "invalid picker response"
            );
        }
        worker.stdin = Some(input);
        release(worker, pool);
        Ok(selection)
    }
}

pub(super) fn open(
    owner: HWND,
    options: PathPromptOptions,
    pool: &BackgroundExecutor,
) -> Result<Selection> {
    Request::Open {
        files: options.files,
        directories: options.directories,
        multiple: options.multiple,
        prompt: options.prompt.map(|text| text.to_string()),
    }
    .run(owner, pool)
}

pub(super) fn save(
    owner: HWND,
    directory: PathBuf,
    name: Option<String>,
    pool: &BackgroundExecutor,
) -> Result<Option<PathBuf>> {
    Ok(Request::Save { directory, name }
        .run(owner, pool)?
        .and_then(|mut paths| paths.pop()))
}

fn frame(value: &impl Serialize, limit: usize) -> Result<Vec<u8>> {
    let mut packet = vec![0; 4];
    serde_json::to_writer(&mut packet, value)?;
    let length = packet.len() - 4;
    ensure!(length <= limit, "picker message too large");
    packet[..4].copy_from_slice(&(length as u32).to_le_bytes());
    Ok(packet)
}

fn read_frame<T: DeserializeOwned>(reader: &mut impl Read, limit: usize) -> Result<T> {
    let mut header = [0; 4];
    reader.read_exact(&mut header)?;
    let length = u32::from_le_bytes(header) as usize;
    ensure!(length <= limit, "picker message too large");
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn owns(window: HWND, pid: u32) -> bool {
    let mut owner = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut owner)) != 0 && owner == pid }
}

pub(super) fn parent_connected() -> bool {
    unsafe {
        GetStdHandle(STD_INPUT_HANDLE)
            .and_then(|pipe| PeekNamedPipe(pipe, None, 0, None, None, None))
            .is_ok()
    }
}

fn picker_parent() -> Result<u32> {
    // Require both inherited pipes from the same launcher image. Do not
    // accept an arbitrary owner handle from command-line arguments.
    unsafe {
        let (mut parent, mut destination) = (0, 0);
        GetNamedPipeServerProcessId(GetStdHandle(STD_INPUT_HANDLE)?, &mut parent)?;
        GetNamedPipeServerProcessId(GetStdHandle(STD_OUTPUT_HANDLE)?, &mut destination)?;
        ensure!(parent != 0 && parent == destination, "invalid picker pipes");
        let process = Owned::new(OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            parent,
        )?);
        let mut path = vec![0u16; 32768];
        let mut count = path.len() as u32;
        QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_FORMAT(0),
            PWSTR(path.as_mut_ptr()),
            &mut count,
        )?;
        let path = PathBuf::from(OsString::from_wide(&path[..count as usize]));
        ensure!(
            dunce::simplified(&path) == dunce::simplified(&env::current_exe()?),
            "invalid picker parent"
        );
        Ok(parent)
    }
}

/// Call once at process entry, before creating the application. Returns
/// true when this invocation served only the native picker.
pub fn init_file_dialog_process() -> Result<bool> {
    if env::args_os().nth(1).is_none_or(|arg| arg != ARG) {
        ENABLED.store(true, Ordering::Relaxed);
        return Ok(false);
    }
    ensure!(env::args_os().len() == 2, "invalid picker invocation");
    let pid = picker_parent()?;
    let mut input = io::stdin().lock();
    while !input.fill_buf()?.is_empty() {
        let (raw, request): (usize, Request) = read_frame(&mut input, REQUEST_LIMIT)?;
        let owner = HWND(raw as _);
        ensure!(raw == 0 || owns(owner, pid), "invalid picker window");
        let reply: Reply = dialog::run_picker(|| request.show(owner)).map_err(|e| e.to_string());
        let packet = frame(&reply, REPLY_LIMIT)?;
        let mut out = io::stdout().lock();
        out.write_all(&packet)?;
        out.flush()?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_save_and_cancel_messages_have_distinct_boundaries() {
        let save = Request::Save {
            directory: r"C:\YLMCL\雪 原".into(),
            name: Some("光影 ☀.zip".into()),
        };
        let mut data = frame(&(45usize, &save), REQUEST_LIMIT).unwrap();
        let response: Reply = Ok(None);
        data.extend(frame(&response, REPLY_LIMIT).unwrap());
        let mut input = data.as_slice();
        let (owner, request): (usize, Request) = read_frame(&mut input, REQUEST_LIMIT).unwrap();
        assert_eq!(owner, 45);
        assert!(
            matches!(request, Request::Save { directory, name: Some(name) }
            if directory == PathBuf::from(r"C:\YLMCL\雪 原") && name == "光影 ☀.zip")
        );
        assert_eq!(
            read_frame::<Reply>(&mut input, REPLY_LIMIT).unwrap(),
            response
        );
        assert!(input.is_empty());
    }

    #[test]
    fn malformed_or_truncated_replies_are_never_interpreted_as_selections() {
        let files: Vec<_> = (0..1200)
            .map(|i| PathBuf::from(format!(r"D:\游戏\包 {i}.zip")))
            .collect();
        let reply: Reply = Ok(Some(files));
        let mut bytes = frame(&reply, REPLY_LIMIT).unwrap();
        assert_eq!(
            read_frame::<Reply>(&mut bytes.as_slice(), REPLY_LIMIT).unwrap(),
            reply
        );
        bytes.pop();
        assert!(read_frame::<Reply>(&mut bytes.as_slice(), REPLY_LIMIT).is_err());
        assert!(read_frame::<Reply>(&mut u32::MAX.to_le_bytes().as_slice(), REPLY_LIMIT).is_err());
        assert!(frame(&reply, 100).is_err());
    }
}
