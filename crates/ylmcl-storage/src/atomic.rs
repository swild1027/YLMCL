use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};
use tempfile::TempPath;
use tokio::fs::File;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use crate::checksum::Integrity;
use crate::error::StorageError;

const COPY_BUFFER: usize = 64 * 1024;

struct StagedFile<F> {
    // Close the handle before cleaning up the name.
    file: F,
    temp: TempPath,
    target: PathBuf,
}

enum StageAccess {
    Inherited,
    OwnerOnly,
}

impl StagedFile<std::fs::File> {
    fn open(target: PathBuf, access: StageAccess) -> Result<Self, StorageError> {
        let parent = parent_of(&target)?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if matches!(access, StageAccess::OwnerOnly) {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        // Windows uses the directory's inherited ACL in both cases.
        #[cfg(not(unix))]
        let _ = access;
        let (file, temp) = tempfile::Builder::new()
            .prefix(".ylmcl-")
            .suffix(".tmp")
            .make_in(parent, |path| options.open(path))
            .map_err(|source| io_error("create_temp", &target, source))?
            .into_parts();
        Ok(Self { file, temp, target })
    }

    fn into_async(self) -> StagedFile<File> {
        StagedFile {
            file: File::from_std(self.file),
            temp: self.temp,
            target: self.target,
        }
    }

    fn publish(self) -> Result<(), StorageError> {
        sync_and_publish(self.file, self.temp, &self.target)
    }

    async fn publish_background(self) -> Result<(), StorageError> {
        let Self { file, temp, target } = self;
        replace_in_background(target, move |target| sync_and_publish(file, temp, target)).await
    }

    fn abort(self) -> Result<(), StorageError> {
        drop(self.file);
        let path = self.temp.to_path_buf();
        match self.temp.close() {
            Ok(()) => Ok(()),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(io_error("remove_temp", path, source)),
        }
    }
}

impl StagedFile<File> {
    async fn into_std(self) -> StagedFile<std::fs::File> {
        StagedFile {
            file: self.file.into_std().await,
            temp: self.temp,
            target: self.target,
        }
    }
}

fn parent_of(path: &Path) -> Result<&Path, StorageError> {
    path.parent().ok_or_else(|| StorageError::InvalidPath {
        path: path.to_owned(),
        reason: "target has no parent directory",
    })
}

fn create_parent(path: &Path) -> Result<(), StorageError> {
    let parent = parent_of(path)?;
    std::fs::create_dir_all(parent).map_err(|source| io_error("create_dir_all", parent, source))
}

/// A same-directory temporary file that can only become visible through
/// AtomicFile::commit, after size and SHA-1 verification.
pub struct AtomicFile {
    stage: StagedFile<File>,
    hasher: Option<Sha1>,
    written: u64,
    write_incomplete: bool,
    integrity: Integrity,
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
        let diagnostic = target.clone();
        // The blocking operation returns the cleanup owner, not a bare file
        // handle. If its waiter disappears, Tokio drops the returned owner
        // and the newly created temporary path is still unlinked.
        tokio::task::spawn_blocking(move || Self::open_on_disk(target, integrity, require_sha1))
            .await
            .map_err(|error| {
                io_error(
                    "create_temp_worker",
                    &diagnostic,
                    std::io::Error::other(error),
                )
            })?
    }

    fn open_on_disk(
        target: PathBuf,
        integrity: Integrity,
        require_sha1: bool,
    ) -> Result<Self, StorageError> {
        create_parent(&target)?;
        Ok(Self {
            stage: StagedFile::open(target, StageAccess::Inherited)?.into_async(),
            hasher: (require_sha1 || integrity.expected_sha1().is_some()).then(Sha1::new),
            written: 0,
            write_incomplete: false,
            integrity,
        })
    }

    pub fn temp_path(&self) -> &Path {
        &self.stage.temp
    }

    pub fn target_path(&self) -> &Path {
        &self.stage.target
    }

    pub async fn write_all(&mut self, bytes: &[u8]) -> Result<(), StorageError> {
        self.ensure_complete_write()?;
        // AsyncWriteExt::write_all can write a prefix before yielding or failing.
        // Keep the object unusable until the byte count and digest cover that write.
        self.write_incomplete = true;
        self.stage
            .file
            .write_all(bytes)
            .await
            .map_err(|source| io_error("write_temp", self.temp_path(), source))?;
        if let Some(hasher) = self.hasher.as_mut() {
            hasher.update(bytes);
        }
        self.written += bytes.len() as u64;
        self.write_incomplete = false;
        if let Some(expected) = self.integrity.expected_size() {
            if self.written > expected {
                return Err(StorageError::SizeMismatch {
                    target: self.target_path().to_owned(),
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
                .map_err(|source| io_error("read_source", self.target_path(), source))?;
            if read == 0 {
                break;
            }
            self.write_all(&buffer[..read]).await?;
        }
        Ok(self.written - start)
    }

    pub(crate) async fn copy_with_sha256<R: AsyncRead + Unpin>(
        &mut self,
        reader: &mut R,
        expected: &str,
    ) -> Result<u64, StorageError> {
        self.ensure_complete_write()?;
        let start = self.written;
        let mut strong = sha2::Sha256::new();
        let mut buffer = vec![0_u8; COPY_BUFFER];
        loop {
            let n = reader
                .read(&mut buffer)
                .await
                .map_err(|source| io_error("read_source", self.target_path(), source))?;
            if n == 0 {
                break;
            }
            strong.update(&buffer[..n]);
            self.write_all(&buffer[..n]).await?;
        }
        let actual = format!("{:x}", strong.finalize());
        if actual != expected {
            // A caller must not publish after discarding this error.
            self.write_incomplete = true;
            return Err(StorageError::ChecksumMismatch {
                target: self.target_path().to_owned(),
                expected: expected.to_owned(),
                actual,
            });
        }
        Ok(self.written - start)
    }

    /// Verify an explicitly known cryptographic digest against the bytes
    /// written to this private file, without a second pass or a weak alias.
    pub async fn copy_checked_digest<R: AsyncRead + Unpin>(
        &mut self,
        reader: &mut R,
        expected: &crate::FileHash,
        size: u64,
    ) -> Result<u64, StorageError> {
        use crate::HashAlgorithm;
        use sha2::{Sha256, Sha512};
        if self.written != 0 {
            return Err(StorageError::TransactionState {
                id: self.temp_path().display().to_string(),
                state: "nonempty stage",
                expected: "empty stage before checking the whole material",
            });
        }
        match expected.algorithm {
            HashAlgorithm::Sha256 => {
                self.copy_exact_digest(reader, Sha256::new(), &expected.value, size)
                    .await
            }
            HashAlgorithm::Sha512 => {
                self.copy_exact_digest(reader, Sha512::new(), &expected.value, size)
                    .await
            }
            _ => Err(StorageError::InvalidChecksum {
                value: expected.algorithm.name().into(),
            }),
        }
    }

    async fn copy_exact_digest<R: AsyncRead + Unpin, H: Digest>(
        &mut self,
        reader: &mut R,
        mut hash: H,
        expected: &str,
        size: u64,
    ) -> Result<u64, StorageError> {
        self.ensure_complete_write()?;
        let mut copied = 0;
        let mut buffer = vec![0; COPY_BUFFER];
        let mut bounded = reader.take(size.saturating_add(1));
        loop {
            let n = match bounded.read(&mut buffer).await {
                Ok(n) => n,
                Err(e) => {
                    self.write_incomplete = true;
                    return Err(io_error("read_source", self.target_path(), e));
                }
            };
            if n == 0 {
                break;
            }
            copied += n as u64;
            if copied > size {
                break;
            }
            self.write_all(&buffer[..n]).await?;
            hash.update(&buffer[..n]);
        }
        if copied != size {
            self.write_incomplete = true;
            return Err(StorageError::SizeMismatch {
                target: self.target_path().into(),
                expected: size,
                actual: copied,
            });
        }
        let actual = hex::encode(hash.finalize());
        if actual != expected {
            self.write_incomplete = true;
            return Err(StorageError::ChecksumMismatch {
                target: self.target_path().into(),
                expected: expected.into(),
                actual,
            });
        }
        Ok(copied)
    }

    pub async fn commit(self) -> Result<(), StorageError> {
        self.publish().await.map(|_| ())
    }

    /// Return the content identity already calculated while writing.
    pub async fn commit_with_sha1(self) -> Result<String, StorageError> {
        if self.hasher.is_none() {
            return Err(StorageError::TransactionState {
                id: self.temp_path().display().to_string(),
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
                id: self.temp_path().display().to_string(),
                state: "interrupted write",
                expected: "complete write",
            });
        }
        Ok(())
    }

    async fn publish(mut self) -> Result<Option<String>, StorageError> {
        self.ensure_complete_write()?;
        self.stage
            .file
            .flush()
            .await
            .map_err(|source| io_error("flush_temp", self.temp_path(), source))?;

        if let Some(expected) = self.integrity.expected_size() {
            if self.written != expected {
                return Err(StorageError::SizeMismatch {
                    target: self.target_path().to_owned(),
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
                    target: self.target_path().to_owned(),
                    expected: expected.hex().to_string(),
                    actual: actual.to_string(),
                });
            }
        }

        self.stage.into_std().await.publish_background().await?;
        Ok(actual)
    }

    pub async fn abort(self) -> Result<(), StorageError> {
        let stage = self.stage.into_std().await;
        let temp = stage.temp.to_path_buf();
        tokio::task::spawn_blocking(move || stage.abort())
            .await
            .map_err(|error| io_error("remove_temp_worker", temp, std::io::Error::other(error)))?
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
    create_parent(&target)?;
    let mut stage = StagedFile::open(target, StageAccess::Inherited)?;
    stage
        .file
        .write_all(bytes)
        .map_err(|source| io_error("write_temp", &*stage.temp, source))?;
    stage.publish()
}

/// Replace a path with an independently written copy, never open its old
/// file object for writing. The source remains available if publication fails.
pub fn copy_atomic_blocking(source: &Path, target: &Path) -> Result<(), StorageError> {
    let mut input =
        std::fs::File::open(source).map_err(|error| io_error("open_copy_source", source, error))?;
    let mut stage = StagedFile::open(absolute_path(target)?, StageAccess::Inherited)?;
    std::io::copy(&mut input, &mut stage.file)
        .map_err(|error| io_error("copy_temp", &*stage.temp, error))?;
    stage.publish()
}

/// Serialize a replaceable internal JSON document into its private stage.
/// The caller must have prepared the parent directory and any writer lease.
/// Unlike exporting to a new filename, this operation may replace its target.
/// On Unix the new document has owner-only permissions, like a named tempfile.
pub fn write_json_atomic_blocking<T: serde::Serialize + ?Sized>(
    target: impl AsRef<Path>,
    value: &T,
) -> Result<(), StorageError> {
    let mut stage = StagedFile::open(absolute_path(target.as_ref())?, StageAccess::OwnerOnly)?;
    {
        let mut writer = BufWriter::new(&mut stage.file);
        serde_json::to_writer(&mut writer, value).map_err(|source| StorageError::Json {
            path: stage.target.clone(),
            source,
        })?;
        writer
            .flush()
            .map_err(|source| io_error("flush_temp", &*stage.temp, source))?;
    }
    stage.publish()
}

fn sync_and_publish(
    file: std::fs::File,
    temp: TempPath,
    target: &Path,
) -> Result<(), StorageError> {
    let synced = file
        .sync_all()
        .map_err(|source| io_error("sync_temp", &*temp, source));
    drop(file);
    synced?;
    publish_staged_blocking(temp, target)
}

/// Publish an already synced, closed, same-directory stage. The background
/// job takes ownership of cleanup when submitted, even if its waiter goes away.
pub async fn publish_staged(temp: TempPath, target: &Path) -> Result<(), StorageError> {
    replace_in_background(target.to_owned(), move |target| {
        publish_staged_blocking(temp, target)
    })
    .await
}

/// Blocking counterpart to publish a closed private stage, with the same
/// Windows long-path behavior and ownership transfer.
pub fn publish_staged_blocking(mut temp: TempPath, target: &Path) -> Result<(), StorageError> {
    // Keep std's Windows long-path handling. Disarm cleanup only after the
    // old name has moved, so no later Drop can remove a reused temp name.
    atomic_replace_blocking(&temp, target)?;
    temp.disable_cleanup(true);
    Ok(())
}

async fn replace_in_background(
    target: PathBuf,
    replace: impl FnOnce(&Path) -> Result<(), StorageError> + Send + 'static,
) -> Result<(), StorageError> {
    let diagnostic = target.clone();
    tokio::task::spawn_blocking(move || replace(&target))
        .await
        .map_err(|error| io_error("replace_worker", diagnostic, std::io::Error::other(error)))?
}

/// Replace target with temp in one filesystem operation.
///
/// On Windows std::fs::rename maps to MoveFileExW with
/// MOVEFILE_REPLACE_EXISTING; on Unix it maps to rename(2). Both replace an
/// existing file atomically when the paths are on the same volume.
pub async fn atomic_replace(temp: &Path, target: &Path) -> Result<(), StorageError> {
    let temp = temp.to_owned();
    replace_in_background(target.to_owned(), move |target| {
        atomic_replace_blocking(&temp, target)
    })
    .await
}

/// Blocking form of [`atomic_replace`] for synchronous callers.
///
/// The replacement itself is one filesystem operation; this entry point only
/// exists so that every rename in the workspace is written down once, in the
/// module that owns the atomic-replacement rule.
pub fn atomic_replace_blocking(temp: &Path, target: &Path) -> Result<(), StorageError> {
    // An overwrite has a previous directory entry to keep from resurfacing.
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

// tempfile 3.27 calls SetFileAttributesW and MoveFileExW with the raw paths.
// Both the private stage and the destination may be beyond MAX_PATH. Keep
// the fast path for ordinary absolute names and never dereference the leaf.
#[cfg(windows)]
fn absolute_entry(path: &Path) -> std::io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    let name = path.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
    Ok(parent.canonicalize()?.join(name))
}

fn stage_endpoints(
    temp: TempPath,
    dest: &Path,
) -> std::io::Result<(TempPath, std::borrow::Cow<'_, Path>)> {
    #[cfg(windows)]
    {
        let needs_extended = |p: &Path| !p.is_absolute() || p.as_os_str().len() >= 248;
        if needs_extended(&temp) || needs_extended(dest) {
            let dest = absolute_entry(dest)?;
            let converted = TempPath::try_from_path(absolute_entry(&temp)?)?;
            // Transfer cleanup ownership only after both conversions succeed.
            let mut original = temp;
            original.disable_cleanup(true);
            return Ok((converted, std::borrow::Cow::Owned(dest)));
        }
    }
    Ok((temp, std::borrow::Cow::Borrowed(dest)))
}

/// Publish a private stage without clobbering a path created concurrently.
/// The caller still owns verification, sync and publication admission.
pub fn publish_new_path(temp: TempPath, dest: impl AsRef<Path>) -> std::io::Result<()> {
    let (temp, dest) = stage_endpoints(temp, dest.as_ref())?;
    temp.persist_noclobber(dest).map_err(|e| e.error)
}

/// Keep the file handle open during publication, including on Windows.
pub fn publish_new_file(
    file: tempfile::NamedTempFile,
    dest: impl AsRef<Path>,
) -> std::io::Result<std::fs::File> {
    let (file, temp) = file.into_parts();
    publish_new_path(temp, dest)?;
    Ok(file)
}

/// Only for callers whose existing contract explicitly authorizes replacement.
pub fn publish_replacing_file(
    file: tempfile::NamedTempFile,
    dest: impl AsRef<Path>,
) -> std::io::Result<std::fs::File> {
    let (file, temp) = file.into_parts();
    let (temp, dest) = stage_endpoints(temp, dest.as_ref())?;
    temp.persist(dest).map_err(|e| e.error)?;
    Ok(file)
}

/// Give an existing file a new name without replacing the destination.
/// Unlike tempfile publication, do not change Windows file attributes:
/// changing them on one hard-link name changes the shared file object.
pub fn rename_noclobber_blocking(from: &Path, to: &Path) -> Result<(), StorageError> {
    #[cfg(windows)]
    let rename = || {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
        let wide = |path: &Path| -> std::io::Result<Vec<u16>> {
            let resolved = absolute_entry(path)?;
            let mut wide: Vec<_> = resolved.as_os_str().encode_wide().collect();
            if wide.contains(&0) {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            wide.push(0);
            Ok(wide)
        };
        let from = wide(from)?;
        let to = wide(to)?;
        // SAFETY: both strings are valid and NUL-terminated throughout the
        // call. No replace or cross-volume copy flag is supplied.
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    };
    #[cfg(not(windows))]
    let rename = || {
        let mut source = tempfile::TempPath::try_from_path(from)?;
        // This is not a scratch file; drop must not remove it on error.
        source.disable_cleanup(true);
        source.persist_noclobber(to).map_err(|error| error.error)
    };
    rename().map_err(|source| io_error("rename_no_replace", to, source))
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
fn sync_parent_blocking(path: &Path) {
    if let Some(parent) = path.parent() {
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
}

#[cfg(not(unix))]
fn sync_parent_blocking(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn long_paths_preserve_no_replace_collision_cleanup_and_explicit_replace() {
        use std::os::windows::fs::MetadataExt as _;
        let lab = tempfile::tempdir().unwrap();
        let deep = (0..9).fold(lab.path().to_owned(), |dir, i| {
            dir.join(format!("世界-{i}-a-long-save-and-pack-directory"))
        });
        std::fs::create_dir_all(&deep).unwrap();
        let target = deep.join("材质包.zip");
        let stage = |bytes: &[u8]| {
            let mut tmp = tempfile::NamedTempFile::new_in(&deep).unwrap();
            tmp.write_all(bytes).unwrap();
            tmp.as_file().sync_all().unwrap();
            tmp
        };
        let a = stage(b"first");
        let old = a.path().to_owned();
        publish_new_file(a, &target).unwrap();
        assert!(!old.exists());
        assert_eq!(target.metadata().unwrap().file_attributes() & 0x100, 0);
        let b = stage(b"second");
        let staged = b.path().to_owned();
        assert_eq!(
            publish_new_path(b.into_temp_path(), &target)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert!(!staged.exists());
        assert_eq!(std::fs::read(&target).unwrap(), b"first");
        publish_replacing_file(stage(b"confirmed"), &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"confirmed");
        let plain = lab.path().join("normal");
        publish_new_path(stage(b"normal").into_temp_path(), &plain).unwrap();
        assert_eq!(std::fs::read(plain).unwrap(), b"normal");
    }

    #[test]
    fn no_clobber_rename_keeps_both_files_and_does_not_change_shared_attributes() {
        let temp = tempfile::tempdir().unwrap();
        let original = temp.path().join("mod.jar");
        let alias = temp.path().join("peer.jar");
        let occupied = temp.path().join("mod.jar.disabled");
        let moved = temp.path().join("independent-name.jar");
        std::fs::write(&original, b"original").unwrap();
        std::fs::hard_link(&original, &alias).unwrap();
        std::fs::write(&occupied, b"other").unwrap();
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt;
        #[cfg(windows)]
        let attributes = alias.metadata().unwrap().file_attributes();
        assert!(rename_noclobber_blocking(&original, &occupied).is_err());
        assert_eq!(std::fs::read(&occupied).unwrap(), b"other");
        assert_eq!(std::fs::read(&original).unwrap(), b"original");
        #[cfg(windows)]
        assert_eq!(alias.metadata().unwrap().file_attributes(), attributes);
        rename_noclobber_blocking(&original, &moved).unwrap();
        assert!(!original.exists());
        assert_eq!(std::fs::read(&moved).unwrap(), b"original");
        assert_eq!(std::fs::read(&alias).unwrap(), b"original");
        #[cfg(windows)]
        assert_eq!(alias.metadata().unwrap().file_attributes(), attributes);
    }

    #[test]
    fn a_submitted_replacement_owns_the_temporary_path_until_it_finishes() {
        check_cancelled_waiter(false);
    }

    #[test]
    fn a_prepared_download_stage_has_the_same_handoff() {
        check_cancelled_waiter(true);
    }

    fn check_cancelled_waiter(already_synced: bool) {
        use std::{
            future::{poll_fn, Future},
            task::Poll,
        };
        use tokio::sync::oneshot;

        let runtime = tokio::runtime::Builder::new_current_thread()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        runtime.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let target = dir.path().join("settings.json");
            std::fs::write(&target, b"previous").unwrap();
            let mut file = StagedFile::open(target.clone(), StageAccess::Inherited).unwrap();
            file.file.write_all(b"new").unwrap();
            // The downloader supplies an already synced stage; ordinary
            // writes submit a file that still needs syncing.
            if already_synced {
                file.file.sync_all().unwrap();
            }
            let (ready, entered) = oneshot::channel();
            let (release, hold) = oneshot::channel::<()>();
            let blocker = tokio::task::spawn_blocking(move || {
                ready.send(()).unwrap();
                let _ = hold.blocking_recv();
            });
            entered.await.unwrap();
            let mut publishing = Box::pin(async {
                if already_synced {
                    drop(file.file);
                    publish_staged(file.temp, &file.target).await
                } else {
                    file.publish_background().await
                }
            });
            assert!(poll_fn(|cx| Poll::Ready(publishing.as_mut().poll(cx)))
                .await
                .is_pending());
            drop(publishing);
            release.send(()).unwrap();
            blocker.await.unwrap();
            // Fence the queued replacement on the same, sole blocking worker.
            tokio::task::spawn_blocking(|| ()).await.unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), b"new");
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        });
    }
}
