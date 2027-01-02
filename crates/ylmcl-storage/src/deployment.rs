//! NTFS deployment objects. These are never CAS or recovery objects.
//! An ACL prevents ordinary overwrite, not an owner deliberately changing it.
use crate::{atomic::atomic_replace_blocking, file_identity, StorageError};
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

pub use crate::file_identity::Identity;

/// Advisory only. The actual write checks the source and the destination
/// handles again. Never create a probe file or infer a volume from its letter.
pub fn directory_volume(path: &Path) -> Option<&'static str> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = fs::OpenOptions::new()
            .access_mode(0x80) // FILE_READ_ATTRIBUTES
            .custom_flags(0x02000000) // FILE_FLAG_BACKUP_SEMANTICS
            .open(path)
            .ok()?;
        if windows::is_ntfs(&dir) {
            return Some("NTFS");
        }
        if crate::materialize::block_clone_capable(&dir) {
            return Some("ReFS");
        }
    }
    #[cfg(not(windows))]
    let _ = path;
    None
}

/// A read handle used for candidate donor material, not deployment aliases.
pub fn open_independent_source(path: &Path) -> io::Result<fs::File> {
    let file = file_identity::open(path, true)?;
    if file_identity::observe(&file)?.links != 1 {
        return Err(io::Error::other(
            "aliased deployment is not recovery material",
        ));
    }
    Ok(file)
}

#[derive(Debug, Clone, Copy)]
pub struct FileState {
    pub id: Identity,
    pub links: u64,
    pub len: u64,
    pub allocated: Option<u64>,
}

/// Shared read-only metadata observation, without the write exclusion used for publication.
pub fn observe_usage(path: &Path) -> io::Result<FileState> {
    CheckedFile(file_identity::open(path, false)?).state()
}
pub struct CheckedFile(fs::File);

impl io::Read for CheckedFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        io::Read::read(&mut self.0, buf)
    }
}

impl CheckedFile {
    pub fn open(path: &Path) -> io::Result<Self> {
        Ok(Self(file_identity::open(path, true)?))
    }

    pub fn state(&self) -> io::Result<FileState> {
        let obs = file_identity::observe(&self.0)?;
        Ok(FileState {
            id: obs.identity,
            links: obs.links,
            len: self.0.metadata()?.len(),
            allocated: obs.allocated,
        })
    }

    /// SHA-1 of this opened object, without a second path lookup.
    pub fn sha1(&mut self) -> io::Result<String> {
        use std::io::Seek;
        self.0.rewind()?;
        let mut digest = sha1::Sha1::new();
        io::copy(&mut self.0, &mut digest)?;
        Ok(hex::encode(digest.finalize()))
    }

    pub fn digest(&mut self) -> io::Result<(String, String)> {
        self.digest_observing(|_| Ok(()))
    }

    /// Reuse this exact read for extra source evidence and cooperative cancellation.
    pub fn digest_observing(
        &mut self,
        mut observe: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<(String, String)> {
        use std::io::{Read, Seek};
        self.0.rewind()?;
        let mut sha1 = sha1::Sha1::new();
        let mut sha256 = Sha256::new();
        let mut buf = vec![0; 128 * 1024];
        loop {
            let n = self.0.read(&mut buf)?;
            if n == 0 {
                break;
            }
            observe(&buf[..n])?;
            sha1.update(&buf[..n]);
            sha256.update(&buf[..n]);
        }
        Ok((hex::encode(sha1.finalize()), hex::encode(sha256.finalize())))
    }

    pub fn block_clone_capable(&self) -> bool {
        crate::materialize::block_clone_capable(&self.0)
    }

    pub fn eligible_volume(&self) -> bool {
        #[cfg(windows)]
        {
            windows::is_ntfs(&self.0)
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

/// Create a new independently allocated deployment anchor. Its source stays
/// untouched. No other path is allowed to link to it until it is sealed.
pub fn seal(source: &mut CheckedFile, anchor: &Path, sha256: &str) -> io::Result<FileState> {
    use std::io::{Read, Seek, Write};
    if !source.eligible_volume() || source.state()?.links != 1 {
        return Err(io::Error::other(
            "deployment requires an independent NTFS source",
        ));
    }
    source.0.rewind()?;
    let mut tmp = tempfile::NamedTempFile::new_in(
        anchor
            .parent()
            .ok_or_else(|| io::Error::other("missing deployment directory"))?,
    )?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let n = source.0.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        tmp.write_all(&buffer[..n])?;
    }
    if hex::encode(hash.finalize()) != sha256 {
        return Err(io::Error::other("deployment source changed"));
    }
    tmp.as_file().sync_all()?;
    #[cfg(windows)]
    windows::protect(tmp.path())?;
    let name = tmp.into_temp_path();
    if !protected(&name)? {
        return Err(io::Error::other(
            "deployment write protection did not take effect",
        ));
    }
    let before = CheckedFile::open(&name)?;
    let state = before.state()?;
    if !before.eligible_volume() || state.links != 1 {
        return Err(io::Error::other(
            "deployment anchor must start independent on NTFS",
        ));
    }
    drop(before);
    name.persist_noclobber(anchor).map_err(|e| e.error)?;
    Ok(state)
}

/// Replace a known independent file with one alias of a verified anchor.
/// The caller holds application writer leases and has already recorded the
/// intended membership; the old file is not opened for writing.
pub fn project(
    anchor: &Path,
    target: &Path,
    alias: &Path,
    anchor_id: Identity,
    old: Identity,
) -> Result<(), StorageError> {
    let op = |error| crate::atomic::io_error("project_deployment", target, error);
    let live = CheckedFile::open(target).map_err(op)?;
    let file = CheckedFile::open(anchor).map_err(op)?;
    let seen = live.state().map_err(op)?;
    if seen.id != old
        || seen.links != 1
        || file.state().map_err(op)?.id != anchor_id
        || !live.eligible_volume()
        || !file.eligible_volume()
    {
        return Err(StorageError::PathConflict {
            path: target.to_owned(),
        });
    }
    fs::hard_link(anchor, alias).map_err(op)?;
    let result = (|| {
        if CheckedFile::open(alias)
            .and_then(|f| f.state())
            .map_err(op)?
            .id
            != anchor_id
            || CheckedFile::open(target)
                .and_then(|f| f.state())
                .map_err(op)?
                .id
                != old
        {
            return Err(StorageError::PathConflict {
                path: target.to_owned(),
            });
        }
        atomic_replace_blocking(alias, target)
    })();
    if result.is_err()
        && CheckedFile::open(alias)
            .and_then(|f| f.state())
            .is_ok_and(|s| s.id == anchor_id)
    {
        // On failure, leave the alias for journal recovery if it cannot be removed.
        let _ = fs::remove_file(alias);
    }
    result
}

pub fn protected(path: &Path) -> io::Result<bool> {
    #[cfg(windows)]
    {
        windows::protected(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(false)
    }
}

pub fn available_space(path: &Path) -> io::Result<Option<u64>> {
    #[cfg(windows)]
    {
        windows::available_space(path).map(Some)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(None)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn windows_anchor_blocks_data_writes_but_allows_replacing_and_unlinking_one_name() {
        let directory = tempfile::tempdir().unwrap();
        let src = directory.path().join("source");
        let live = directory.path().join("live");
        let peer = directory.path().join("peer");
        let anchor = directory.path().join("anchor");
        fs::write(&src, b"independent source").unwrap();
        fs::write(&live, b"independent source").unwrap();
        fs::write(&peer, b"independent source").unwrap();
        let mut file = CheckedFile::open(&src).unwrap();
        assert!(
            file.eligible_volume(),
            "Windows storage test must run on NTFS"
        );
        let key = file.digest().unwrap().1;
        let sealed = seal(&mut file, &anchor, &key).unwrap();
        drop(file);
        for (target, name) in [(&live, "stage-a"), (&peer, "stage-b")] {
            let previous = CheckedFile::open(target).unwrap().state().unwrap().id;
            project(
                &anchor,
                target,
                &directory.path().join(name),
                sealed.id,
                previous,
            )
            .unwrap();
        }
        assert_eq!(
            CheckedFile::open(&anchor).unwrap().state().unwrap().links,
            3
        );
        assert!(protected(&live).unwrap());
        assert!(open_independent_source(&live).is_err());
        assert!(fs::write(&live, b"external in-place edit").is_err());
        let replacement = directory.path().join("editor-stage");
        fs::write(&replacement, b"renamed update").unwrap();
        atomic_replace_blocking(&replacement, &live).unwrap();
        assert_eq!(fs::read(&live).unwrap(), b"renamed update");
        assert_eq!(fs::read(&peer).unwrap(), b"independent source");
        fs::remove_file(&peer).unwrap();
        assert_eq!(
            CheckedFile::open(&anchor).unwrap().state().unwrap().links,
            1
        );
        assert_eq!(fs::read(&src).unwrap(), b"independent source");
        assert!(!protected(&src).unwrap());
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{
        os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::{LocalFree, ERROR_ACCESS_DENIED, HLOCAL},
        Security::{Authorization::*, CreateWellKnownSid, WinWorldSid, DACL_SECURITY_INFORMATION},
        Storage::FileSystem::*,
    };

    struct OwnedSecurity(HLOCAL);
    impl Drop for OwnedSecurity {
        fn drop(&mut self) {
            // SAFETY: allocated by GetSecurityInfo or SetEntriesInAclW.
            if !self.0.is_null() {
                unsafe { LocalFree(self.0) };
            }
        }
    }

    fn status(code: u32) -> io::Result<()> {
        if code == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }

    pub(super) fn is_ntfs(file: &fs::File) -> bool {
        let mut buffer = [0_u16; 16];
        // SAFETY: the handle and the UTF-16 output buffer remain live.
        let ok = unsafe {
            GetVolumeInformationByHandleW(
                file.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        };
        ok != 0 && buffer.starts_with(&[78, 84, 70, 83, 0])
    }

    pub(super) fn protect(path: &Path) -> io::Result<()> {
        let file = fs::OpenOptions::new()
            .access_mode(READ_CONTROL | WRITE_DAC)
            .open(path)?;
        let mut old = null_mut();
        let mut descriptor = null_mut();
        let mut updated = null_mut();
        let mut sid = [0_u32; 17];
        let mut len = size_of_val(&sid) as u32;
        let ptr = sid.as_mut_ptr().cast();
        // SAFETY: every output pointer is initialized and appropriately
        // sized. The SID and descriptor live until the new ACL has been set.
        unsafe {
            if CreateWellKnownSid(WinWorldSid, null_mut(), ptr, &mut len) == 0 {
                return Err(io::Error::last_os_error());
            }
            status(GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut old,
                null_mut(),
                &mut descriptor,
            ))?;
            let _owner = OwnedSecurity(descriptor);
            if old.is_null() {
                return Err(io::Error::other(
                    "deployment requires a normal inherited ACL",
                ));
            }
            let entry = EXPLICIT_ACCESS_W {
                grfAccessPermissions: FILE_WRITE_DATA | FILE_APPEND_DATA,
                grfAccessMode: DENY_ACCESS,
                grfInheritance: 0,
                Trustee: TRUSTEE_W {
                    TrusteeForm: TRUSTEE_IS_SID,
                    TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                    ptstrName: ptr.cast(),
                    ..Default::default()
                },
            };
            status(SetEntriesInAclW(1, &entry, old, &mut updated))?;
            let _acl = OwnedSecurity(updated.cast());
            status(SetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                updated,
                null(),
            ))
        }
    }

    pub(super) fn protected(path: &Path) -> io::Result<bool> {
        for access in [FILE_WRITE_DATA, FILE_APPEND_DATA] {
            let result = fs::OpenOptions::new()
                .access_mode(access)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(path);
            match result {
                Ok(_) => return Ok(false),
                Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(true)
    }

    pub(super) fn available_space(path: &Path) -> io::Result<u64> {
        let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut bytes = 0;
        // SAFETY: the NUL-terminated path and output are valid for the call.
        if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut bytes, null_mut(), null_mut()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(bytes)
    }
}
