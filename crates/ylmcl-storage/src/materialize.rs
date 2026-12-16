//! The optional Windows block-clone fast path. A cloned file is still a
//! separately owned private stage, not a material-store or source alias.
use crate::{atomic::io_error, ExpectedSha1, StorageError};
use std::{fs::File, path::Path};

pub(crate) enum Prepared {
    Stream(File),
    Cloned {
        file: tempfile::TempPath,
        bytes: u64,
    },
}

/// Prepare a private, independently writable, verified cache publication.
/// The caller retains its source lease and owns the atomic rename.
pub fn try_verified_clone(
    source: &File,
    target: &Path,
    expected: &ExpectedSha1,
) -> Result<Option<tempfile::TempPath>, StorageError> {
    #[cfg(windows)]
    {
        Ok(windows::clone(source, target, expected, None)?.map(|(temp, _)| temp))
    }
    #[cfg(not(windows))]
    {
        let _ = (source, target, expected);
        Ok(None)
    }
}

pub(crate) fn prepare(
    source: &Path,
    target: &Path,
    expected: &ExpectedSha1,
    strong: Option<&str>,
) -> Result<Prepared, StorageError> {
    let file = File::open(source).map_err(|e| io_error("open_material_source", source, e))?;
    #[cfg(windows)]
    if let Some((file, bytes)) = windows::clone(&file, target, expected, strong)? {
        return Ok(Prepared::Cloned { file, bytes });
    }
    #[cfg(not(windows))]
    let _ = (target, expected, strong);
    Ok(Prepared::Stream(file))
}

/// Volume capability only. An individual copy still checks both opens,
/// the clone result, independent identity, content and durability.
pub(crate) fn block_clone_capable(file: &File) -> bool {
    #[cfg(windows)]
    {
        windows::refs(file)
    }
    #[cfg(not(windows))]
    {
        let _ = file;
        false
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        io::{Read, Seek},
        mem::size_of,
        os::windows::{fs::MetadataExt, io::AsRawHandle},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, FileStandardInfo, GetFileInformationByHandleEx, GetVolumeInformationByHandleW,
        FILE_ID_INFO, FILE_STANDARD_INFO,
    };

    const MIN_CLONE: u64 = 1024 * 1024;
    const BLOCK_REFCOUNTING: u32 = 0x0800_0000;
    const REPARSE_POINT: u32 = 0x400;

    pub(super) fn clone(
        source: &File,
        target: &Path,
        expected: &ExpectedSha1,
        strong: Option<&str>,
    ) -> Result<Option<(tempfile::TempPath, u64)>, StorageError> {
        let Ok(meta) = source.metadata() else {
            return Ok(None);
        };
        let size = meta.len();
        if size < MIN_CLONE
            || !meta.is_file()
            || meta.file_attributes() & REPARSE_POINT != 0
            || expected.size().is_some_and(|expected| expected != size)
            || !refs(source)
        {
            return Ok(None);
        }
        let Some(before) = id(source) else {
            return Ok(None);
        };
        let Some(parent) = target.parent() else {
            return Ok(None);
        };
        std::fs::create_dir_all(parent).map_err(|e| io_error("create_staging", parent, e))?;
        let mut temp = tempfile::Builder::new()
            .prefix(".ylmcl-clone-")
            .tempfile_in(parent)
            .map_err(|e| io_error("create_clone_stage", target, e))?;
        let Some(private) = id(temp.as_file()) else {
            return Ok(None);
        };
        if before.0 != private.0 || before == private || !single_link(temp.as_file()) {
            return Ok(None);
        }
        // The existing backend handles extent/cluster rounding and sparse
        // attributes. Any partial result is discarded with this private name.
        if reflink_copy::reflink_file(source, temp.as_file()).is_err() {
            return Ok(None);
        }
        if id(temp.as_file()) != Some(private) || !single_link(temp.as_file()) {
            return Ok(None);
        }
        // Assert the bytes on the actual independently owned destination;
        // the source lookup, digest in a receipt, and successful ioctl do
        // not by themselves establish verified material.
        let path = temp.path().to_owned();
        let target_file = temp.as_file_mut();
        target_file
            .rewind()
            .map_err(|e| io_error("seek_clone", &path, e))?;
        let mut weak = sha1::Sha1::new();
        let mut strong_hash = strong.map(|_| Sha256::new());
        let mut buffer = vec![0; 128 * 1024];
        let mut bytes = 0_u64;
        let mut bounded = (&mut *target_file).take(size.saturating_add(1));
        loop {
            let n = bounded
                .read(&mut buffer)
                .map_err(|e| io_error("read_clone", &path, e))?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            weak.update(&buffer[..n]);
            if let Some(hash) = &mut strong_hash {
                hash.update(&buffer[..n]);
            }
        }
        if size != bytes {
            return Err(StorageError::SizeMismatch {
                target: target.to_owned(),
                expected: size,
                actual: bytes,
            });
        }
        verify(target, expected.hex(), hex::encode(weak.finalize()))?;
        if let Some((expected, hash)) = strong.zip(strong_hash) {
            verify(target, expected, hex::encode(hash.finalize()))?;
        }
        // The transaction publishes this path by rename; flush the verified
        // clone first, just as AtomicFile does for streamed copies.
        target_file
            .sync_all()
            .map_err(|e| io_error("sync_clone", &path, e))?;
        Ok(Some((temp.into_temp_path(), bytes)))
    }

    fn verify(target: &Path, expected: &str, actual: String) -> Result<(), StorageError> {
        if actual == expected {
            return Ok(());
        }
        Err(StorageError::ChecksumMismatch {
            target: target.to_owned(),
            expected: expected.to_owned(),
            actual,
        })
    }

    pub(super) fn refs(file: &File) -> bool {
        let mut name = [0_u16; 16];
        let mut flags = 0;
        // SAFETY: the handle and writable flag/name buffers remain live.
        let ok = unsafe {
            GetVolumeInformationByHandleW(
                file.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut flags,
                name.as_mut_ptr(),
                name.len() as u32,
            )
        };
        const REFS: &[u16] = &[b'R' as u16, b'e' as u16, b'F' as u16, b'S' as u16, 0];
        ok != 0 && flags & BLOCK_REFCOUNTING != 0 && name.starts_with(REFS)
    }

    fn id(file: &File) -> Option<(u64, [u8; 16])> {
        let mut info = FILE_ID_INFO::default();
        // SAFETY: FileIdInfo expects this exact initialized structure.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&mut info as *mut FILE_ID_INFO).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        };
        (ok != 0).then_some((info.VolumeSerialNumber, info.FileId.Identifier))
    }

    fn single_link(file: &File) -> bool {
        let mut info = FILE_STANDARD_INFO::default();
        // SAFETY: FileStandardInfo expects this exact initialized structure.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileStandardInfo,
                (&mut info as *mut FILE_STANDARD_INFO).cast(),
                size_of::<FILE_STANDARD_INFO>() as u32,
            )
        };
        ok != 0 && info.NumberOfLinks == 1
    }
}
