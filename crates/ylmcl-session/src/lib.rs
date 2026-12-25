//! Minimal wire contract for handing a live session to the Windows supervisor.
mod exit_notice;
mod log;
mod receipt;
pub use exit_notice::ExitNotice;
pub use log::{redact_for_display, SessionLog};
pub use receipt::{read_receipt, replace_receipt};
#[cfg(windows)]
mod wake;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
#[cfg(windows)]
pub use wake::{ProfileWake, WakeListener};

/// A closed beta is distributed as a standalone desktop folder. The ordinary
/// two-file layout remains the wire format for signed online releases.
pub fn supervisor_path(launcher: &std::path::Path) -> PathBuf {
    let name = "ylmcl-session-supervisor.exe";
    if option_env!("YLMCL_CLOSED_BETA") == Some("1") {
        launcher.with_file_name("runtime").join(name)
    } else {
        launcher.with_file_name(name)
    }
}

pub const VERSION: u32 = 1;
pub const READY: u8 = b'R';
pub const COMMIT: u8 = b'C';

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub created: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Transfer {
    pub protocol: u32,
    pub game: ProcessIdentity,
    pub launcher: ProcessIdentity,
    pub session_id: String,
    pub record: PathBuf,
    pub log: PathBuf,
    pub java_lock: Option<PathBuf>,
    pub data: PathBuf,
    pub secrets: Vec<String>,
}

#[cfg(windows)]
pub mod windows {
    use super::ProcessIdentity;
    use std::{ffi::OsString, io, mem::zeroed, os::windows::ffi::OsStringExt, path::PathBuf};
    use windows_sys::Win32::Foundation::{
        CloseHandle, FILETIME, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    pub struct Process(HANDLE);
    impl Drop for Process {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }
    impl Process {
        pub fn open(pid: u32) -> io::Result<Self> {
            let handle = unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                    0,
                    pid,
                )
            };
            if handle.is_null() {
                Err(io::Error::last_os_error())
            } else {
                Ok(Self(handle))
            }
        }

        pub fn creation(&self) -> io::Result<u64> {
            // SAFETY: this process owns the handle.
            unsafe { creation_for_handle(self.0) }
        }

        pub fn exited(&self, timeout: u32) -> io::Result<bool> {
            match unsafe { WaitForSingleObject(self.0, timeout) } {
                WAIT_OBJECT_0 => Ok(true),
                WAIT_TIMEOUT => Ok(false),
                _ => Err(io::Error::last_os_error()),
            }
        }

        pub fn confirmed(identity: ProcessIdentity) -> io::Result<Self> {
            let process = Self::open(identity.pid)?;
            if process.creation()? != identity.created {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "process identity changed",
                ));
            }
            Ok(process)
        }

        pub fn as_raw(&self) -> HANDLE {
            self.0
        }

        pub fn executable(&self) -> io::Result<PathBuf> {
            let mut buffer = vec![0u16; 32768];
            let mut length = buffer.len() as u32;
            if unsafe { QueryFullProcessImageNameW(self.0, 0, buffer.as_mut_ptr(), &mut length) }
                == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(OsString::from_wide(&buffer[..length as usize]).into())
        }
    }

    /// # Safety
    /// The handle must reference a live kernel process object and remain open
    /// for the duration of this call. The process itself may already have exited.
    pub unsafe fn creation_for_handle(handle: HANDLE) -> io::Result<u64> {
        let mut creation: FILETIME = unsafe { zeroed() };
        let mut exit: FILETIME = unsafe { zeroed() };
        let mut kernel: FILETIME = unsafe { zeroed() };
        let mut user: FILETIME = unsafe { zeroed() };
        if unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok((u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime))
    }

    pub fn identity(pid: u32) -> io::Result<ProcessIdentity> {
        let process = Process::open(pid)?;
        Ok(ProcessIdentity {
            pid,
            created: process.creation()?,
        })
    }
}
