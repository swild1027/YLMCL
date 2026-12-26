pub mod creation;
#[cfg(windows)]
mod peer;
#[cfg(windows)]
pub use peer::{verified_client_pid, verify_client};
use sha2::{Digest, Sha256};
use std::{io, path::Path};

pub fn pipe_name(data: &Path) -> io::Result<String> {
    let local =
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("缺少本地用户目录"))?;
    std::fs::create_dir_all(data)?;
    let key = format!(
        "{}|{}",
        Path::new(&local).display(),
        data.canonicalize()?.display()
    )
    .to_lowercase();
    Ok(format!(
        r"\\.\pipe\YLMCL-suite-{:x}",
        Sha256::digest(key.as_bytes())
    ))
}
#[cfg(windows)]
fn verify_peer(
    pipe: &std::fs::File,
    exe: &Path,
    extra_access: u32,
) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::{
        ffi::OsString,
        os::windows::{
            ffi::OsStringExt,
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
        },
    };
    use windows_sys::Win32::System::{
        Pipes::GetNamedPipeServerProcessId,
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    let mut pid = 0;
    let mut name = vec![0u16; 512];
    let mut len = name.len() as u32;
    let process = unsafe {
        if GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) == 0 {
            return Err(io::Error::last_os_error());
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | extra_access, 0, pid);
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let process = OwnedHandle::from_raw_handle(handle);
        while QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut len) == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error()
                != Some(windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER as i32)
                || name.len() >= 32768
            {
                return Err(error);
            }
            name.resize(32768, 0);
            len = name.len() as u32;
        }
        process
    };
    peer::verify_process(&process)?;
    let peer =
        std::path::PathBuf::from(OsString::from_wide(&name[..len as usize])).canonicalize()?;
    if peer != exe.canonicalize()? {
        return Err(io::Error::other(
            "当前管理进程属于另一个套件版本。请先在对应版本中停服。",
        ));
    }
    Ok(process)
}

/// Connect to the installed manager only. Opening suite management must never start one.
#[cfg(windows)]
pub fn retire_manager(data: &Path, exe: &Path) -> Result<(), String> {
    use std::{
        fs::OpenOptions,
        io::Write,
        os::windows::io::AsRawHandle,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{
            ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_BUSY, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        Storage::FileSystem::ReadFile,
        System::{
            Pipes::{SetNamedPipeHandleState, PIPE_NOWAIT},
            Threading::{WaitForSingleObject, PROCESS_SYNCHRONIZE},
        },
    };
    let name = pipe_name(data).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut pipe = loop {
        match OpenOptions::new().read(true).write(true).open(&name) {
            Ok(pipe) => break pipe,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(25))
            }
            Err(e) => return Err(format!("无法连接套件管理器：{e}")),
        }
    };
    let process = verify_peer(&pipe, exe, PROCESS_SYNCHRONIZE).map_err(|e| e.to_string())?;
    let mode = PIPE_NOWAIT;
    if unsafe {
        SetNamedPipeHandleState(
            pipe.as_raw_handle(),
            &mode,
            std::ptr::null(),
            std::ptr::null(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error().to_string());
    }
    pipe.write_all(b"{\"protocol\":1,\"op\":\"retireManager\"}\n")
        .map_err(|e| e.to_string())?;
    let mut response = Vec::new();
    let mut buffer = [0u8; 1024];
    loop {
        if Instant::now() >= deadline {
            return Err("等待管理器退出回执超时。".into());
        }
        // std::fs::File maps both an empty pipe and a closed pipe to EOF on Windows.
        let mut read = 0;
        let ok = unsafe {
            ReadFile(
                pipe.as_raw_handle(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut read,
                std::ptr::null_mut(),
            )
        };
        if ok != 0 && read != 0 {
            let read = read as usize;
            if response.len() + read > 8192 {
                return Err("管理器退出回执过长".into());
            }
            response.extend_from_slice(&buffer[..read]);
            // A live manager can decline retirement and keep serving. The
            // newline terminates the reply independently of pipe teardown.
            if response.last() == Some(&b'\n') {
                break;
            }
            continue;
        }
        if ok != 0 {
            std::thread::sleep(Duration::from_millis(25));
            continue;
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_BROKEN_PIPE) => break,
            Some(ERROR_NO_DATA) => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => return Err(format!("管理器未完成退出请求：{error}")),
        }
    }
    drop(pipe);
    let response: serde_json::Value =
        serde_json::from_slice(&response).map_err(|e| e.to_string())?;
    let wait = match response["error"].as_str() {
        // The previous manager requires an instance id for requests it does not recognize.
        Some("缺少参数 id") => 65_000,
        Some(reason) => return Err(reason.to_owned()),
        None if response["value"]["retiring"] == true => 5_000,
        None => return Err("管理器未确认退出".into()),
    };
    match unsafe { WaitForSingleObject(process.as_raw_handle(), wait) } {
        WAIT_OBJECT_0 => Ok(()),
        WAIT_TIMEOUT => {
            Err("管理器仍在运行。请检查是否有服务器、维护计划或其他窗口仍在使用套件。".into())
        }
        _ => Err(io::Error::last_os_error().to_string()),
    }
}

#[cfg(windows)]
fn spawn_manager(exe: &Path, data: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{CreateProcessW, CREATE_NO_WINDOW, PROCESS_INFORMATION, STARTUPINFOW},
    };
    // The caller can be an editor, GUI or script with inheritable standard handles.
    // Give the detached manager none of them so callers receive EOF on CLI exit.
    let canonical = data.canonicalize()?;
    let executable = exe.canonicalize()?;
    let mut application: Vec<u16> = executable.as_os_str().encode_wide().collect();
    application.push(0);
    let mut arg = vec![34];
    arg.extend_from_slice(&application[..application.len() - 1]);
    arg.extend("\" serve \"".encode_utf16());
    let directory: Vec<_> = canonical.as_os_str().encode_wide().collect();
    arg.extend_from_slice(&directory);
    arg.extend(std::iter::repeat_n(
        92,
        directory.iter().rev().take_while(|&&c| c == 92).count(),
    ));
    arg.extend([34, 0]);
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of_val(&si) as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        if CreateProcessW(
            application.as_ptr(),
            arg.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            CREATE_NO_WINDOW,
            std::ptr::null(),
            std::ptr::null(),
            &si,
            &mut pi,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    Ok(())
}

#[cfg(windows)]
pub fn request(
    data: &Path,
    exe: &Path,
    value: &serde_json::Value,
    verify: impl Fn() -> Result<(), String>,
) -> Result<serde_json::Value, String> {
    use std::{
        fs::OpenOptions,
        io::{Read, Write},
        time::Duration,
    };
    let name = pipe_name(data).map_err(|e| e.to_string())?;
    let mut bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    if bytes.len() > 65536 {
        return Err("请求过长".into());
    }
    let mut started = false;
    for _ in 0..100 {
        match OpenOptions::new().read(true).write(true).open(&name) {
            Ok(mut pipe) => {
                verify_peer(&pipe, exe, 0).map_err(|e| e.to_string())?;
                pipe.write_all(&bytes).map_err(|e| e.to_string())?;
                let mut response = Vec::new();
                pipe.take(16 * 1024 * 1024 + 1)
                    .read_to_end(&mut response)
                    .map_err(|e| e.to_string())?;
                return serde_json::from_slice(&response).map_err(|e| e.to_string());
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(231) => {
                if !started && e.kind() == io::ErrorKind::NotFound {
                    verify()?;
                    spawn_manager(exe, data).map_err(|e| e.to_string())?;
                    started = true;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("管理进程未响应，请查看本地目录和权限".into())
}

/// Advisory queries must not start or revive the manager. Use a bounded
/// exchange with the same verified pipe peer as ordinary suite requests.
#[cfg(windows)]
pub fn request_existing(
    data: &Path,
    exe: &Path,
    value: &serde_json::Value,
    deadline: std::time::Instant,
) -> Result<Option<serde_json::Value>, String> {
    use std::{
        fs::OpenOptions,
        io::Write,
        os::windows::io::AsRawHandle,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_BUSY},
        Storage::FileSystem::ReadFile,
        System::Pipes::{SetNamedPipeHandleState, PIPE_NOWAIT},
    };
    if !data.try_exists().map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let name = pipe_name(data).map_err(|e| e.to_string())?;
    let mut pipe = loop {
        match OpenOptions::new().read(true).write(true).open(&name) {
            Ok(pipe) => break pipe,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error)
                if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(15))
            }
            Err(error) => return Err(error.to_string()),
        }
    };
    verify_peer(&pipe, exe, 0).map_err(|e| e.to_string())?;
    let mode = PIPE_NOWAIT;
    if unsafe {
        SetNamedPipeHandleState(
            pipe.as_raw_handle(),
            &mode,
            std::ptr::null(),
            std::ptr::null(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error().to_string());
    }
    let mut bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    if bytes.len() > 65536 {
        return Err("请求过长".into());
    }
    pipe.write_all(&bytes).map_err(|e| e.to_string())?;
    let mut response = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        if Instant::now() >= deadline {
            return Err("等待管理器状态超时".into());
        }
        let mut got = 0;
        let ok = unsafe {
            ReadFile(
                pipe.as_raw_handle(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut got,
                std::ptr::null_mut(),
            )
        };
        if ok != 0 && got != 0 {
            response.extend_from_slice(&buffer[..got as usize]);
            if response.len() > 1024 * 1024 {
                return Err("管理器回执过长".into());
            }
            if response.last() == Some(&b'\n') {
                break;
            }
        } else if ok == 0 {
            let error = io::Error::last_os_error();
            match error.raw_os_error().map(|code| code as u32) {
                Some(ERROR_BROKEN_PIPE) => break,
                Some(ERROR_NO_DATA) => std::thread::sleep(Duration::from_millis(15)),
                _ => return Err(error.to_string()),
            }
        } else {
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    serde_json::from_slice(&response)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg(all(test, windows))]
mod existing_manager_tests {
    use super::*;
    use std::{
        fs::File,
        io::{BufRead, BufReader, Write},
        os::windows::io::{AsRawHandle, FromRawHandle},
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE},
        Storage::FileSystem::PIPE_ACCESS_DUPLEX,
        System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_BYTE},
    };

    #[test]
    fn advisory_query_uses_existing_verified_peer_and_never_spawns() {
        let data = tempfile::tempdir().unwrap();
        let name: Vec<_> = pipe_name(data.path())
            .unwrap()
            .encode_utf16()
            .chain([0])
            .collect();
        let raw = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE,
                1,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(raw, INVALID_HANDLE_VALUE);
        let mut pipe = unsafe { File::from_raw_handle(raw) };
        let server = std::thread::spawn(move || {
            let connected = unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) };
            assert!(
                connected != 0
                    || io::Error::last_os_error().raw_os_error()
                        == Some(ERROR_PIPE_CONNECTED as i32)
            );
            let mut line = String::new();
            BufReader::new(&mut pipe).read_line(&mut line).unwrap();
            let request: serde_json::Value = serde_json::from_str(&line).unwrap();
            assert_eq!(request["op"], "status");
            pipe.write_all(b"{\"value\":{\"state\":\"running\"}}\n")
                .unwrap();
        });
        let executable = std::env::current_exe().unwrap();
        let query = serde_json::json!({"op":"status","id":"test"});
        assert_eq!(
            request_existing(
                data.path(),
                &executable,
                &query,
                Instant::now() + Duration::from_secs(2)
            )
            .unwrap()
            .unwrap()["value"]["state"],
            "running"
        );
        server.join().unwrap();
        assert!(request_existing(
            data.path(),
            &executable,
            &query,
            Instant::now() + Duration::from_secs(2)
        )
        .unwrap()
        .is_none());
    }
}
