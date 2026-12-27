use serde::{Deserialize, Serialize};
use std::{fs::File, io, path::Path};

/// Physical identity, not content evidence or permission to mutate a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Identity {
    volume: u64,
    id: [u8; 16],
}

impl Identity {
    pub fn same_volume(self, other: Self) -> bool {
        self.volume == other.volume
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Observation {
    pub identity: Identity,
    pub links: u64,
    pub allocated: Option<u64>,
}

pub(crate) fn open(path: &Path, deny_write: bool) -> io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE,
            FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        let file = File::options()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(
                FILE_SHARE_READ | FILE_SHARE_DELETE | if deny_write { 0 } else { FILE_SHARE_WRITE },
            )
            .open(path)?;
        let meta = file.metadata()?;
        if meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
            return Ok(file);
        }
    }
    #[cfg(not(windows))]
    let _ = deny_write;
    #[cfg(not(windows))]
    if std::fs::symlink_metadata(path)?.is_file() {
        let file = File::open(path)?;
        if file.metadata()?.is_file() {
            return Ok(file);
        }
    }
    Err(io::Error::other("expected an ordinary file"))
}

#[cfg(windows)]
fn open_directory(path: &Path, pin: Option<bool>) -> io::Result<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let mut options = File::options();
    if pin.is_some() {
        options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    }
    let delete = if pin == Some(true) { DELETE } else { 0 };
    let list = if pin.is_some() {
        windows_sys::Win32::Storage::FileSystem::FILE_LIST_DIRECTORY
    } else {
        0
    };
    let file = options
        .access_mode(FILE_READ_ATTRIBUTES | delete | list)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("expected an ordinary directory"));
    }
    Ok(file)
}

/// Hold this ordinary directory against rename while walking its children.
/// A deletion preflight may also request DELETE access, never a disposition.
#[cfg(windows)]
pub fn pin_directory(path: &Path, check_delete: bool) -> io::Result<(File, Identity)> {
    let file = open_directory(path, Some(check_delete))?;
    let id = observe(&file)?.identity;
    Ok((file, id))
}

/// Observe a directory without following a link at its last component.
/// Only a genuine missing directory returns None.
pub fn directory_identity(path: &Path) -> io::Result<Option<Identity>> {
    #[cfg(windows)]
    let file = match open_directory(path, None) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    #[cfg(not(windows))]
    let file = {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(io::Error::other("expected an ordinary directory")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
        let file = File::open(path)?;
        if !file.metadata()?.is_dir() {
            return Err(io::Error::other("expected an ordinary directory"));
        }
        file
    };
    observe(&file).map(|seen| Some(seen.identity))
}

#[cfg(windows)]
pub(crate) fn observe(file: &File) -> io::Result<Observation> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, FileStandardInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
        BY_HANDLE_FILE_INFORMATION, FILE_ID_INFO, FILE_STANDARD_INFO,
    };
    let handle = file.as_raw_handle();
    let mut identity = FILE_ID_INFO::default();
    let mut standard = FILE_STANDARD_INFO::default();
    // SAFETY: handle stays live, and each information class receives its
    // exact initialized output structure and length.
    unsafe {
        if GetFileInformationByHandleEx(
            handle,
            FileIdInfo,
            (&mut identity as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        ) != 0
        {
            if GetFileInformationByHandleEx(
                handle,
                FileStandardInfo,
                (&mut standard as *mut FILE_STANDARD_INFO).cast(),
                size_of::<FILE_STANDARD_INFO>() as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            return Ok(Observation {
                identity: Identity {
                    volume: identity.VolumeSerialNumber,
                    id: identity.FileId.Identifier,
                },
                links: u64::from(standard.NumberOfLinks),
                allocated: u64::try_from(standard.AllocationSize).ok(),
            });
        }
        // Older/non-NTFS local volumes can lack FileIdInfo. The legacy
        // identity is never evidence for sharing or ReFS block cloning.
        let mut legacy = BY_HANDLE_FILE_INFORMATION::default();
        if GetFileInformationByHandle(handle, &mut legacy) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut id = [0_u8; 16];
        id[..4].copy_from_slice(&legacy.nFileIndexLow.to_le_bytes());
        id[4..8].copy_from_slice(&legacy.nFileIndexHigh.to_le_bytes());
        id[15] = 1;
        Ok(Observation {
            identity: Identity {
                volume: u64::from(legacy.dwVolumeSerialNumber),
                id,
            },
            links: u64::from(legacy.nNumberOfLinks),
            allocated: None,
        })
    }
}

#[cfg(unix)]
pub(crate) fn observe(file: &File) -> io::Result<Observation> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    let mut id = [0; 16];
    id[..8].copy_from_slice(&meta.ino().to_le_bytes());
    Ok(Observation {
        identity: Identity {
            volume: meta.dev(),
            id,
        },
        links: meta.nlink(),
        allocated: meta.blocks().checked_mul(512),
    })
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn observe(_file: &File) -> io::Result<Observation> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}
