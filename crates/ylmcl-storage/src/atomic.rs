use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha1::{Digest, Sha1};
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use crate::checksum::Integrity;
use crate::error::StorageError;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
const TEMP_ATTEMPTS: u8 = 32;
const COPY_BUFFER: usize = 64 * 1024;

/// A same-directory temporary file that can only become visible through
/// AtomicFile::commit, after size and SHA-1 verification.
pub struct AtomicFile {
    target: PathBuf,
    temp: PathBuf,
    file: Option<File>,
    hasher: Option<Sha1>,
    written: u64,
    write_incomplete: bool,
    integrity: Integrity,
    committed: bool,
}

impl AtomicFile {
    pub async fn create(
        target: impl AsRef<Path>,
        integrity: Integrity,
    ) -> Result<Self, StorageError> {
        Self::open(target.as_ref(), integrity, false).await
    }

    /// Keep a content identity even if the caller has no expected SHA-1.
    pub async fn create_with_sha1(
        target: impl AsRef<Path>,
        integrity: Integrity,
    ) -> Result<Self, StorageError> {
        Self::open(target.as_ref(), integrity, true).await
    }

    async fn open(
        target: &Path,
        integrity: Integrity,
        require_sha1: bool,
    ) -> Result<Self, StorageError> {
        let target = absolute_path(target)?;
        let parent = target.parent().ok_or_else(|| StorageError::InvalidPath {
            path: target.clone(),
            reason: "target has no parent directory",
        })?;
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|source| io_error("create_dir_all", parent, source))?;

        let mut last_collision = None;
        for attempt in 0..TEMP_ATTEMPTS {
            let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let temp = parent.join(format!(
                ".ylmcl-{}-{}-{}.tmp",
                std::process::id(),
                counter,
                attempt
            ));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .await
            {
                Ok(file) => {
                    return Ok(Self {
                        target,
                        temp,
                        file: Some(file),
                        hasher: (require_sha1 || integrity.expected_sha1().is_some())
                            .then(Sha1::new),
                        written: 0,
                        write_incomplete: false,
                        integrity,
                        committed: false,
                    });
                }
                Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => {
                    last_collision = Some(temp);
                }
                Err(source) => return Err(io_error("create_temp", &temp, source)),
            }
        }

        Err(StorageError::TempCollision {
            target: last_collision.unwrap_or(target),
            attempts: TEMP_ATTEMPTS,
        })
    }

    pub fn temp_path(&self) -> &Path {
        &self.temp
    }

    pub fn target_path(&self) -> &Path {
        &self.target
    }

    pub async fn write_all(&mut self, bytes: &[u8]) -> Result<(), StorageError> {
        self.ensure_complete_write()?;
        let Some(file) = self.file.as_mut() else {
            return Err(StorageError::TransactionState {
                id: self.temp.display().to_string(),
                state: "closed",
                expected: "open",
            });
        };

        // AsyncWriteExt::write_all can write a prefix before yielding or failing.
        // Keep the object unusable until the byte count and digest cover that write.
        self.write_incomplete = true;
        file.write_all(bytes)
            .await
            .map_err(|source| io_error("write_temp", &self.temp, source))?;
        if let Some(hasher) = self.hasher.as_mut() {
            hasher.update(bytes);
        }
        self.written += bytes.len() as u64;
        self.write_incomplete = false;
        if let Some(expected) = self.integrity.expected_size() {
            if self.written > expected {
                return Err(StorageError::SizeMismatch {
                    target: self.target.clone(),
                    expected,
                    actual: self.written,
                });
            }
        }
        Ok(())
    }

    pub async fn copy_from<R: AsyncRead + Unpin>(
        &mut self,
        reader: &mut R,
    ) -> Result<u64, StorageError> {
        self.ensure_complete_write()?;
        let start = self.written;
        let mut buffer = vec![0_u8; COPY_BUFFER];
        loop {
            let read = reader
                .read(&mut buffer)
                .await
                .map_err(|source| io_error("read_source", &self.target, source))?;
            if read == 0 {
                break;
            }
            self.write_all(&buffer[..read]).await?;
        }
        Ok(self.written - start)
    }

    pub async fn commit(self) -> Result<(), StorageError> {
        self.publish().await.map(|_| ())
    }

    /// Return the content identity already calculated while writing.
    pub async fn commit_with_sha1(self) -> Result<String, StorageError> {
        if self.hasher.is_none() {
            return Err(StorageError::TransactionState {
                id: self.temp.display().to_string(),
                state: "SHA-1 disabled",
                expected: "SHA-1 enabled",
            });
        }
        self.publish()
            .await
            .map(|digest| digest.expect("hashing was enabled"))
    }

    fn ensure_complete_write(&self) -> Result<(), StorageError> {
        if self.write_incomplete {
            return Err(StorageError::TransactionState {
                id: self.temp.display().to_string(),
                state: "interrupted write",
                expected: "complete write",
            });
        }
        Ok(())
    }

    async fn publish(mut self) -> Result<Option<String>, StorageError> {
        self.ensure_complete_write()?;
        let mut file = self
            .file
            .take()
            .ok_or_else(|| StorageError::TransactionState {
                id: self.temp.display().to_string(),
                state: "closed",
                expected: "open",
            })?;
        file.flush()
            .await
            .map_err(|source| io_error("flush_temp", &self.temp, source))?;
        file.sync_all()
            .await
            .map_err(|source| io_error("sync_temp", &self.temp, source))?;
        drop(file);

        if let Some(expected) = self.integrity.expected_size() {
            if self.written != expected {
                return Err(StorageError::SizeMismatch {
                    target: self.target.clone(),
                    expected,
                    actual: self.written,
                });
            }
        }

        let actual = self
            .hasher
            .take()
            .map(|hasher| hex::encode(hasher.finalize()));
        if let Some(expected) = self.integrity.expected_sha1() {
            let actual = actual.as_deref().expect("verification requires SHA-1");
            if actual != expected.hex() {
                return Err(StorageError::ChecksumMismatch {
                    target: self.target.clone(),
                    expected: expected.hex().to_string(),
                    actual: actual.to_string(),
                });
            }
        }

        atomic_replace(&self.temp, &self.target).await?;
        self.committed = true;
        Ok(actual)
    }

    pub async fn abort(mut self) -> Result<(), StorageError> {
        self.file.take();
        self.committed = true;
        match tokio::fs::remove_file(&self.temp).await {
            Ok(()) => Ok(()),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(io_error("remove_temp", &self.temp, source)),
        }
    }
}

impl Drop for AtomicFile {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        self.file.take();
        let _ = std::fs::remove_file(&self.temp);
    }
}

/// Write a whole document with the same temp + rename rule as every other
/// atomic write. Used by small launcher state documents (instances, sessions)
/// that are not install transactions.
pub async fn write_atomic(target: impl AsRef<Path>, bytes: &[u8]) -> Result<(), StorageError> {
    let mut file = AtomicFile::create(target, Integrity::None).await?;
    file.write_all(bytes).await?;
    file.commit().await
}

/// Blocking form of [`write_atomic`] for synchronous callers that already own
/// a small document in memory.
pub fn write_atomic_blocking(target: impl AsRef<Path>, bytes: &[u8]) -> Result<(), StorageError> {
    let target = absolute_path(target.as_ref())?;
    let parent = target.parent().ok_or_else(|| StorageError::InvalidPath {
        path: target.clone(),
        reason: "target has no parent directory",
    })?;
    std::fs::create_dir_all(parent).map_err(|source| io_error("create_dir_all", parent, source))?;

    let mut last_collision = None;
    for attempt in 0..TEMP_ATTEMPTS {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!(
            ".ylmcl-{}-{}-{}.tmp",
            std::process::id(),
            counter,
            attempt
        ));
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
        {
            Ok(file) => file,
            Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => {
                last_collision = Some(temp);
                continue;
            }
            Err(source) => return Err(io_error("create_temp", &temp, source)),
        };
        let result = (|| {
            use std::io::Write;
            file.write_all(bytes)
                .map_err(|source| io_error("write_temp", &temp, source))?;
            file.sync_all()
                .map_err(|source| io_error("sync_temp", &temp, source))?;
            drop(file);
            atomic_replace_blocking(&temp, &target)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        return result;
    }

    Err(StorageError::TempCollision {
        target: last_collision.unwrap_or(target),
        attempts: TEMP_ATTEMPTS,
    })
}

/// Replace target with temp in one filesystem operation.
///
/// On Windows tokio::fs::rename maps to MoveFileExW with
/// MOVEFILE_REPLACE_EXISTING; on Unix it maps to rename(2). Both replace an
/// existing file atomically when the paths are on the same volume.
pub async fn atomic_replace(temp: &Path, target: &Path) -> Result<(), StorageError> {
    // Replacing an existing file changes a name that other data already
    // depends on, so the parent directory entry has to be durable. Publishing
    // a brand-new file does not: a crash may lose the name, but there is no
    // previous content that could be resurrected inconsistently.
    let overwriting = target.exists();
    tokio::fs::rename(temp, target)
        .await
        .map_err(|source| StorageError::AtomicReplace {
            temp: temp.to_path_buf(),
            target: target.to_path_buf(),
            source,
        })?;
    if overwriting {
        sync_parent(target).await;
    }
    Ok(())
}

/// Blocking form of [`atomic_replace`] for synchronous callers.
///
/// The replacement itself is one filesystem operation; this entry point only
/// exists so that every rename in the workspace is written down once, in the
/// module that owns the atomic-replacement rule.
pub fn atomic_replace_blocking(temp: &Path, target: &Path) -> Result<(), StorageError> {
    let overwriting = target.exists();
    std::fs::rename(temp, target).map_err(|source| StorageError::AtomicReplace {
        temp: temp.to_path_buf(),
        target: target.to_path_buf(),
        source,
    })?;
    if overwriting {
        sync_parent_blocking(target);
    }
    Ok(())
}

pub(crate) fn absolute_path(path: &Path) -> Result<PathBuf, StorageError> {
    std::path::absolute(path).map_err(|source| StorageError::Io {
        op: "absolute",
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn io_error(
    op: &'static str,
    path: impl AsRef<Path>,
    source: std::io::Error,
) -> StorageError {
    StorageError::Io {
        op,
        path: path.as_ref().to_path_buf(),
        source,
    }
}

#[cfg(unix)]
async fn sync_parent(path: &Path) {
    if let Some(parent) = path.parent() {
        if let Ok(dir) = File::open(parent).await {
            let _ = dir.sync_all().await;
        }
    }
}

#[cfg(not(unix))]
async fn sync_parent(_path: &Path) {}

#[cfg(unix)]
fn sync_parent_blocking(path: &Path) {
    if let Some(parent) = path.parent() {
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
}

#[cfg(not(unix))]
fn sync_parent_blocking(_path: &Path) {}
