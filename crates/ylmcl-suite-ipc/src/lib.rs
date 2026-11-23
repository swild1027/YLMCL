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
fn verify_peer(pipe: &std::fs::File, exe: &Path) -> io::Result<()> {
    use std::{
        ffi::OsString,
        os::windows::{ffi::OsStringExt, io::AsRawHandle},
    };
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::{
            Pipes::GetNamedPipeServerProcessId,
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
    };
    let mut pid = 0;
    let mut name = vec![0u16; 32768];
    let mut len = name.len() as u32;
    unsafe {
        if GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) == 0 {
            return Err(io::Error::last_os_error());
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let success = QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut len);
        let error = io::Error::last_os_error();
        CloseHandle(handle);
        if success == 0 {
            return Err(error);
        }
    }
    let peer =
        std::path::PathBuf::from(OsString::from_wide(&name[..len as usize])).canonicalize()?;
    if peer != exe.canonicalize()? {
        return Err(io::Error::other(
            "管理进程来自另一个套件版本，请先停止旧版本的服务器并等待管理器退出",
        ));
    }
    Ok(())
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
                verify_peer(&pipe, exe).map_err(|e| e.to_string())?;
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
