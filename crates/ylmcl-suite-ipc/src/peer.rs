//! Supplement the pipe ACL and image path check with process-token equality.
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
};
use windows_sys::Win32::{
    Foundation::HANDLE,
    Security::*,
    System::{Pipes::GetNamedPipeClientProcessId, Threading::*},
};

#[derive(Debug, PartialEq)]
struct Identity {
    user: Vec<u8>,
    integrity: Vec<u8>,
    elevated: bool,
}

fn identity(process: HANDLE) -> io::Result<Identity> {
    let mut token = ptr::null_mut();
    // SAFETY: token is returned owned on success. Each SID is copied while the
    // aligned TOKEN_USER or TOKEN_MANDATORY_LABEL buffer is still alive.
    unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let _token = OwnedHandle::from_raw_handle(token);
        let read = |class, data: &mut [usize; 32]| -> io::Result<()> {
            let mut len = 0;
            if GetTokenInformation(
                token,
                class,
                data.as_mut_ptr().cast(),
                if class == TokenElevation {
                    4
                } else {
                    std::mem::size_of_val(data) as u32
                },
                &mut len,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        };
        let sid = |class| -> io::Result<Vec<u8>> {
            let mut data = [0; 32];
            read(class, &mut data)?;
            let p = (*data.as_ptr().cast::<SID_AND_ATTRIBUTES>()).Sid;
            Ok(std::slice::from_raw_parts(p.cast::<u8>(), GetLengthSid(p) as usize).to_vec())
        };
        let mut elevation = [0; 32];
        read(TokenElevation, &mut elevation)?;
        Ok(Identity {
            user: sid(TokenUser)?,
            integrity: sid(TokenIntegrityLevel)?,
            elevated: elevation[0] != 0,
        })
    }
}

pub(super) fn verify_process(process: &OwnedHandle) -> io::Result<()> {
    if identity(process.as_raw_handle())? != identity(unsafe { GetCurrentProcess() })? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "请以同一 Windows 用户和权限级别打开启动器与服主套件。",
        ));
    }
    Ok(())
}

pub fn verify_client(pipe: &impl AsRawHandle) -> io::Result<()> {
    verified_client_pid(pipe).map(drop)
}

pub fn verified_client_pid(pipe: &impl AsRawHandle) -> io::Result<u32> {
    let mut pid = 0;
    // SAFETY: connected pipe is borrowed for the query; own the new handle.
    let process = unsafe {
        if GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid) == 0 {
            return Err(io::Error::last_os_error());
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(handle)
    };
    verify_process(&process)?;
    Ok(pid)
}

#[test]
fn account_and_integrity_are_independent() {
    let real = || identity(unsafe { GetCurrentProcess() }).unwrap();
    let original = real();
    assert!(!original.user.is_empty() && !original.integrity.is_empty());
    let mut other = real();
    assert_eq!(original, other);
    other.user.clear();
    assert_ne!(original, other);
    other = real();
    other.integrity.clear();
    assert_ne!(original, other);
    other = real();
    other.elevated = !other.elevated;
    assert_ne!(original, other);
}
