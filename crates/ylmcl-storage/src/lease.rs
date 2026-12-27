//! Kernel-owned leases. Files remain in place; ownership ends with the handle,
//! never by a timeout or unlink that could invalidate a successor's lock.
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

#[derive(Debug)]
pub struct FileLease {
    _file: File,
}

impl FileLease {
    pub async fn try_acquire_async(path: &Path, shared: bool) -> io::Result<Option<Self>> {
        let path = path.to_path_buf();
        tokio::task::spawn_blocking(move || Self::try_acquire(&path, shared))
            .await
            .map_err(io::Error::other)?
    }

    fn open(path: &Path) -> io::Result<File> {
        // In a batch every object normally shares an existing lock directory.
        // Let the first open create the leaf. Only initialize missing parents.
        let options = Self::open_options(true);
        match options.open(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let Some(parent) = path.parent() else {
                    return Err(e);
                };
                std::fs::create_dir_all(parent)?;
                options.open(path)
            }
            result => result,
        }
    }

    fn open_options(create: bool) -> OpenOptions {
        let mut options = OpenOptions::new();
        options
            .create(create)
            .truncate(false)
            .read(true)
            .write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Cooperating users can open the persistent lock file, not unlink it.
            options.share_mode(3);
        }
        options
    }

    /// Keep the handle open while switching from startup exclusion to normal use.
    pub fn downgrade(&self) -> io::Result<()> {
        self._file.unlock()?;
        self._file.lock_shared()
    }

    /// Serialize short read/modify/publish operations across processes.
    pub fn acquire_exclusive(path: &Path) -> io::Result<Self> {
        let file = Self::open(path)?;
        file.lock()?;
        Ok(Self { _file: file })
    }

    pub fn try_acquire(path: &Path, shared: bool) -> io::Result<Option<Self>> {
        Self::try_lock(Self::open(path)?, shared)
    }

    /// Take a lease without initializing a new file or parent directory.
    pub fn try_acquire_existing(path: &Path, shared: bool) -> io::Result<Option<Self>> {
        Self::try_lock(Self::open_options(false).open(path)?, shared)
    }

    fn try_lock(file: File, shared: bool) -> io::Result<Option<Self>> {
        let result = if shared {
            file.try_lock_shared()
        } else {
            file.try_lock()
        };
        match result {
            Ok(()) => Ok(Some(Self { _file: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/storage");
        std::fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(&base).unwrap()
    }

    #[test]
    fn missing_lock_parents_are_created_only_for_creating_calls() {
        let dir = temp_dir();
        let parent = dir.path().join("nested/locks");
        let path = parent.join("object.lease");
        assert_eq!(
            FileLease::try_acquire_existing(&path, false)
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        assert!(!parent.exists());
        let first = FileLease::try_acquire(&path, false).unwrap().unwrap();
        assert!(FileLease::try_acquire(&path, true).unwrap().is_none());
        drop(first);
        std::fs::write(&path, b"keep").unwrap();
        drop(FileLease::acquire_exclusive(&path).unwrap());
        assert_eq!(std::fs::read(path).unwrap(), b"keep");
    }

    #[test]
    fn readers_exclude_collection_until_the_last_handle_closes() {
        let temp = temp_dir();
        let path = temp.path().join("use.lease");
        let first = FileLease::try_acquire(&path, true).unwrap().unwrap();
        let second = FileLease::try_acquire(&path, true).unwrap().unwrap();
        assert!(FileLease::try_acquire(&path, false).unwrap().is_none());
        drop(first);
        assert!(FileLease::try_acquire(&path, false).unwrap().is_none());
        drop(second);
        let collector = FileLease::try_acquire(&path, false).unwrap().unwrap();
        assert!(FileLease::try_acquire(&path, true).unwrap().is_none());
        drop(collector);
        assert!(path.exists(), "persistent lock identity is never unlinked");
    }
}
