//! Publish an update to one existing session receipt. Both the launcher and
//! standalone supervisor use the same conditional replacement on Windows.
use std::{
    fs::OpenOptions,
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

const MAX_RECEIPT: u64 = 1024 * 1024;

fn read_current(path: &Path) -> io::Result<Vec<u8>> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
        };
        options
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    #[cfg(windows)]
    let link = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let link = path.symlink_metadata()?.is_symlink();
    if link || !meta.is_file() || meta.len() > MAX_RECEIPT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid session receipt",
        ));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    (&file).take(MAX_RECEIPT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_RECEIPT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "oversized session receipt",
        ));
    }
    // Close the reader before the rename. Some Windows filesystems deny an
    // atomic replacement even with delete sharing on the open destination.
    Ok(bytes)
}

const DELAYS: [u64; 8] = [13, 29, 53, 97, 179, 307, 509, 797];

fn read_available(
    path: &Path,
    delays: &mut impl Iterator<Item = u64>,
    wait: &mut impl FnMut(Duration),
) -> io::Result<Vec<u8>> {
    loop {
        match read_current(path) {
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) => {
                let Some(ms) = delays.next() else {
                    return Err(e);
                };
                wait(Duration::from_millis(ms));
            }
            result => return result,
        }
    }
}

pub fn read_receipt(path: &Path) -> io::Result<Vec<u8>> {
    read_available(path, &mut DELAYS.into_iter(), &mut std::thread::sleep)
}

pub fn replace_receipt(path: &Path, observed: &[u8], next: &[u8]) -> io::Result<()> {
    publish(path, observed, next, std::thread::sleep)
}

fn publish(
    path: &Path,
    observed: &[u8],
    next: &[u8],
    mut wait: impl FnMut(Duration),
) -> io::Result<()> {
    // Canonicalize the parent, not a possibly replaced final path component.
    let dir = path
        .parent()
        .ok_or(io::ErrorKind::InvalidInput)?
        .canonicalize()?;
    let record = dir.join(path.file_name().ok_or(io::ErrorKind::InvalidInput)?);
    if next.len() as u64 > MAX_RECEIPT {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
    temp.write_all(next)?;
    temp.as_file().sync_all()?;
    // Readers such as Get-Content briefly open a file without FILE_SHARE_DELETE.
    // MoveFileExW can report access denied as well as a sharing violation. Keep
    // the same synced stage and recheck the entire prior receipt on every try.
    let mut delays = DELAYS.into_iter();
    loop {
        let bytes = read_available(&record, &mut delays, &mut wait)?;
        if bytes != observed {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "session receipt changed",
            ));
        }
        match temp.persist(&record) {
            Ok(_) => {
                #[cfg(unix)]
                {
                    let _ = std::fs::File::open(&dir).and_then(|f| f.sync_all());
                }
                return Ok(());
            }
            Err(err) => {
                let Some(ms) = delays.next().filter(|_| {
                    cfg!(windows) && matches!(err.error.raw_os_error(), Some(5 | 32 | 33))
                }) else {
                    return Err(err.error);
                };
                temp = err.file;
                wait(Duration::from_millis(ms));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_never_recreates_or_replaces_an_unrelated_receipt() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("s-test.json");
        assert!(replace_receipt(&file, b"old", b"new").is_err());
        assert!(!file.exists());
        std::fs::write(&file, b"unrelated").unwrap();
        assert!(replace_receipt(&file, b"old", b"new").is_err());
        assert_eq!(read_receipt(&file).unwrap(), b"unrelated");
        replace_receipt(&file, b"unrelated", b"updated").unwrap();
        assert_eq!(read_receipt(&file).unwrap(), b"updated");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn a_reader_can_delay_but_cannot_redirect_the_exit_receipt() {
        use std::os::windows::fs::OpenOptionsExt;
        for changed in [false, true] {
            let d = tempfile::tempdir().unwrap();
            let file = d.path().join("s-test.json");
            std::fs::write(&file, b"started").unwrap();
            let mut reader = Some(
                OpenOptions::new()
                    .read(true)
                    .share_mode(3)
                    .open(&file)
                    .unwrap(),
            );
            let mut waits = 0;
            let result = publish(&file, b"started", b"exited", |_| {
                waits += 1;
                drop(reader.take());
                if changed {
                    std::fs::write(&file, b"other process").unwrap();
                }
            });
            assert!(waits > 0);
            assert_eq!(result.is_ok(), !changed);
            assert_eq!(
                read_receipt(&file).unwrap(),
                if changed {
                    b"other process".as_slice()
                } else {
                    b"exited".as_slice()
                }
            );
            assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
        }
    }
}
