//! The install coordinator owns its wait budget; storage owns the file lease.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use ylmcl_storage::{FileLease, StorageError};

use crate::OrchestratorError;

pub struct InstallLock {
    _lease: FileLease,
    path: PathBuf,
}

impl InstallLock {
    pub fn acquire(path: impl AsRef<Path>, timeout: Duration) -> Result<Self, OrchestratorError> {
        let path = path.as_ref().to_path_buf();
        let started = Instant::now();
        loop {
            match FileLease::try_acquire(&path, false).map_err(|source| StorageError::Io {
                op: "acquire_install_lock",
                path: path.clone(),
                source,
            })? {
                Some(lease) => {
                    return Ok(Self {
                        _lease: lease,
                        path,
                    })
                }
                None if started.elapsed() >= timeout => {
                    return Err(OrchestratorError::LockTimeout { path });
                }
                None => std::thread::sleep(Duration::from_millis(15)),
            }
        }
    }
}

impl std::fmt::Debug for InstallLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstallLock")
            .field("path", &self.path)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_file_lease_contends_for_the_same_install_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("install.lock");
        let peer = FileLease::try_acquire(&path, false).unwrap().unwrap();
        assert!(matches!(
            InstallLock::acquire(&path, Duration::ZERO),
            Err(OrchestratorError::LockTimeout { .. })
        ));
        drop(peer);
        let _held = InstallLock::acquire(&path, Duration::from_secs(1)).unwrap();
        assert!(FileLease::try_acquire(&path, false).unwrap().is_none());
    }

    #[cfg(windows)]
    #[test]
    fn a_held_install_lock_keeps_its_filename_until_release() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("install.lock");
        let other_name = dir.path().join("renamed.lock");
        let lock = InstallLock::acquire(&path, Duration::ZERO).unwrap();
        assert!(
            std::fs::rename(&path, &other_name).is_err(),
            "a live install lock must keep its on-disk identity"
        );
        drop(lock);
        std::fs::rename(path, other_name).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn the_new_lease_and_the_legacy_windows_first_byte_exclude_each_other() {
        use std::fs::OpenOptions;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("install.lock");
        let open_legacy = || {
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                .unwrap()
        };
        let legacy = open_legacy();
        assert!(legacy_install_lock(&legacy).unwrap());
        assert!(matches!(
            InstallLock::acquire(&path, Duration::ZERO),
            Err(OrchestratorError::LockTimeout { .. })
        ));
        drop(legacy);
        let _held = InstallLock::acquire(&path, Duration::from_secs(1)).unwrap();
        assert!(!legacy_install_lock(&open_legacy()).unwrap());
    }

    // Wire compatibility fixture: older binaries used only byte zero,
    // obtained with ordinary Windows file sharing and LockFileEx.
    #[cfg(windows)]
    fn legacy_install_lock(file: &std::fs::File) -> std::io::Result<bool> {
        use std::{ffi::c_void, os::windows::io::AsRawHandle};

        #[repr(C)]
        struct Overlapped {
            internal: usize,
            internal_high: usize,
            offset_low: u32,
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
        let mut offset = Overlapped {
            internal: 0,
            internal_high: 0,
            offset_low: 0,
            offset_high: 0,
            event: std::ptr::null_mut(),
        };
        // Exclusive, fail immediately, one byte starting at offset zero.
        if unsafe { LockFileEx(file.as_raw_handle(), 3, 0, 1, 0, &mut offset) } != 0 {
            return Ok(true);
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(33) {
            Ok(false)
        } else {
            Err(error)
        }
    }
}
