//! Exclusive install lock and stale transaction recovery.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::OrchestratorError;

pub struct InstallLock {
    _file: File,
    path: PathBuf,
}

impl InstallLock {
    pub fn acquire(path: impl AsRef<Path>, timeout: Duration) -> Result<Self, OrchestratorError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| {
                OrchestratorError::Storage(ylmcl_storage::StorageError::Io {
                    op: "create_lock_parent",
                    path: parent.to_path_buf(),
                    source,
                })
            })?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|source| {
                OrchestratorError::Storage(ylmcl_storage::StorageError::Io {
                    op: "open_install_lock",
                    path: path.clone(),
                    source,
                })
            })?;

        let deadline = Instant::now() + timeout;
        loop {
            match try_lock(&file) {
                Ok(true) => return Ok(Self { _file: file, path }),
                Ok(false) => {}
                Err(source) => {
                    return Err(OrchestratorError::Storage(
                        ylmcl_storage::StorageError::Io {
                            op: "lock_install",
                            path: path.clone(),
                            source,
                        },
                    ));
                }
            }
            if Instant::now() >= deadline {
                return Err(OrchestratorError::LockTimeout { path });
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}

impl Drop for InstallLock {
    fn drop(&mut self) {
        let _ = unlock(&self._file);
    }
}

impl std::fmt::Debug for InstallLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstallLock")
            .field("path", &self.path)
            .finish()
    }
}

#[cfg(windows)]
fn try_lock(file: &File) -> std::io::Result<bool> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        event: *mut c_void,
    }

    extern "system" {
        fn LockFileEx(
            handle: *mut c_void,
            flags: u32,
            reserved: u32,
            bytes_low: u32,
            bytes_high: u32,
            overlapped: *mut Overlapped,
        ) -> i32;
    }

    const LOCKFILE_FAIL_IMMEDIATELY: u32 = 0x0000_0001;
    const LOCKFILE_EXCLUSIVE_LOCK: u32 = 0x0000_0002;
    const ERROR_LOCK_VIOLATION: i32 = 33;

    let mut overlapped = Overlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        event: std::ptr::null_mut(),
    };
    let ok = unsafe {
        LockFileEx(
            file.as_raw_handle(),
            LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
            0,
            1,
            0,
            &mut overlapped,
        )
    };
    if ok != 0 {
        return Ok(true);
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_LOCK_VIOLATION) {
        Ok(false)
    } else {
        Err(error)
    }
}

#[cfg(windows)]
fn unlock(file: &File) -> std::io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        event: *mut c_void,
    }

    extern "system" {
        fn UnlockFileEx(
            handle: *mut c_void,
            reserved: u32,
            bytes_low: u32,
            bytes_high: u32,
            overlapped: *mut Overlapped,
        ) -> i32;
    }

    let mut overlapped = Overlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        event: std::ptr::null_mut(),
    };
    let ok = unsafe { UnlockFileEx(file.as_raw_handle(), 0, 1, 0, &mut overlapped) };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn try_lock(_file: &File) -> std::io::Result<bool> {
    Ok(true)
}

#[cfg(not(windows))]
fn unlock(_file: &File) -> std::io::Result<()> {
    Ok(())
}
