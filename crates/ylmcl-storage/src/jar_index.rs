//! Disposable display descriptions, never an installation receipt or an integrity decision.
use crate::FileLease;
use rusqlite::{params, Connection, Error, ErrorCode};
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, sync::Mutex, time::Duration};

pub struct JarIndex {
    connection: Mutex<Connection>,
    _lease: FileLease,
    dirty: std::sync::atomic::AtomicBool,
    hits: std::sync::atomic::AtomicUsize,
    reads: std::sync::atomic::AtomicUsize,
}

// Both parts of the unique key live in the table AND its index. Hash the
// parser and native path together and keep only a format tag in column two.
// Length-prefix the parser and reserve a leading NUL outside OS filenames.
fn cache_key(name: &[u8], parser: &str) -> [u8; 33] {
    let mut key = [0; 33];
    let hash = Sha256::new()
        .chain_update((parser.len() as u64).to_le_bytes())
        .chain_update(parser)
        .chain_update(name);
    key[1..].copy_from_slice(&hash.finalize());
    key
}

// Uncompressed v1 entries are ordinary JSON. Cap both directions: oversized
// or malformed cache data is a miss, never an allocation based on its header.
const MAX_BODY: usize = 1024 * 1024;
fn encode<T: Serialize>(value: &T) -> Option<Vec<u8>> {
    let raw = serde_json::to_vec(value).ok()?;
    if raw.len() > MAX_BODY {
        return None;
    }
    if raw.len() >= 256 {
        let mut packed = lz4_flex::block::compress_prepend_size(&raw);
        if packed.len() + 16 < raw.len() {
            packed.insert(0, 0);
            return Some(packed);
        }
    }
    Some(raw)
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    if bytes.len() > MAX_BODY {
        return None;
    }
    if let Some(block) = bytes.strip_prefix(&[0]) {
        let (size, data) = lz4_flex::block::uncompressed_size(block).ok()?;
        if !(256..=MAX_BODY).contains(&size) || size <= bytes.len() {
            return None;
        }
        let mut raw = vec![0; size];
        if lz4_flex::block::decompress_into(data, &mut raw).ok()? != size {
            return None;
        }
        return serde_json::from_slice(&raw).ok();
    }
    serde_json::from_slice(bytes).ok()
}

/// Live metadata observed with the description. Can invalidate a stale
/// selection, never replaces a write lease, object check or content digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JarObservation {
    size: u64,
    stamp: String,
    #[cfg(windows)]
    changed: i64,
}

impl JarObservation {
    pub(crate) fn new(size: u64, stamp: String, #[cfg(windows)] changed: i64) -> Self {
        Self {
            size,
            stamp,
            #[cfg(windows)]
            changed,
        }
    }

    // A rapid rewrite can share the very same NTFS change time, even
    // through a second hard link. Do not persist a metadata-only answer
    // while the clock can still be in that tick. No waits or volume access.
    fn guard_description(&self) -> bool {
        #[cfg(windows)]
        {
            let ticks = self.changed.saturating_sub(116_444_736_000_000_000);
            let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
                return true;
            };
            // Keep the long fallback for whole-second clocks. On NTFS a
            // two-second guard would reread a newly installed pack on every
            // refresh. The short guard still spans multiple timer ticks.
            let window_ms = if ticks % 10_000_000 == 0 { 2_000 } else { 64 };
            let age_ms = now.as_millis() as i128 - i128::from(ticks) / 10_000;
            age_ms <= window_ms
        }
        #[cfg(not(windows))]
        false
    }

    fn description_key(&self, path: &Path, guard: bool) -> Option<[u8; 32]> {
        let mut key = Sha256::new().chain_update(self.stamp.as_bytes());
        if guard {
            // A very recent large JAR is cheaper to parse normally. Never
            // stream a whole mod pack merely to decide whether to hit a cache.
            use std::io::Read;
            if self.size > MAX_BODY as u64 {
                return None;
            }
            let file = crate::file_identity::open(path, true).ok()?;
            key.update([0]);
            if std::io::copy(&mut file.take(self.size + 1), &mut key).ok()? != self.size {
                return None;
            }
        }
        Some(key.finalize().into())
    }

    pub fn size_bytes(&self) -> u64 {
        self.size
    }

    pub fn read(path: &Path) -> Option<Self> {
        #[cfg(windows)]
        if let Some(observed) = crate::by_name::stamp(path) {
            return Some(observed);
        }
        observe_file(path)
    }

    /// Check the real file again even when the original lookup used the
    /// optional by-name fast path. Missing evidence also invalidates the row.
    pub fn still_matches(&self, path: &Path) -> bool {
        observe_file(path).as_ref() == Some(self)
    }

    #[cfg(all(test, windows))]
    pub(crate) fn key(&self) -> &str {
        &self.stamp
    }
}

impl JarIndex {
    /// Contention or an unwritable cache must not make a real JAR disappear.
    pub fn open(cache: &Path) -> Option<Self> {
        fs::create_dir_all(cache).ok()?;
        let lease = FileLease::try_acquire(&cache.join("descriptions.lease"), false).ok()??;
        let path = cache.join("descriptions-v1.sqlite");
        let connect = || -> rusqlite::Result<Connection> {
            let conn = Connection::open_with_flags(
                &path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                    | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
                    | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )?;
            conn.busy_timeout(Duration::ZERO)?;
            conn.execute_batch("PRAGMA journal_mode=MEMORY;
                CREATE TABLE IF NOT EXISTS descriptions (
                    name BLOB NOT NULL, parser TEXT NOT NULL, stamp TEXT NOT NULL, body BLOB NOT NULL,
                    UNIQUE(name,parser));
                BEGIN IMMEDIATE;")?;
            Ok(conn)
        };
        let connection = match connect() {
            Ok(conn) => conn,
            Err(Error::SqliteFailure(e, _))
                if matches!(e.code, ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) =>
            {
                // Dedicated derived file, guarded across processes. Do not unlink an arbitrary
                // file for a permission, schema or disk-full error.
                if !fs::symlink_metadata(&path).ok()?.is_file() {
                    return None;
                }
                fs::remove_file(&path).ok()?;
                connect().ok()?
            }
            Err(_) => return None,
        };
        Some(Self {
            connection: Mutex::new(connection),
            _lease: lease,
            dirty: false.into(),
            hits: 0.into(),
            reads: 0.into(),
        })
    }

    pub fn describe<T: Serialize + DeserializeOwned, E>(
        &self,
        path: &Path,
        parser: &str,
        usable: impl Fn(&T) -> bool,
        read: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        self.describe_observed(path, parser, usable, read)
            .map(|(value, _)| value)
    }

    /// Return the observation used for this particular hit. A change while
    /// parsing a miss leaves the result displayable, but unconfirmed.
    pub fn describe_observed<T: Serialize + DeserializeOwned, E>(
        &self,
        path: &Path,
        parser: &str,
        usable: impl Fn(&T) -> bool,
        read: impl FnOnce() -> Result<T, E>,
    ) -> Result<(T, Option<JarObservation>), E> {
        let Some(before) = JarObservation::read(path) else {
            self.reads
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return read().map(|value| (value, None));
        };
        let original = path.as_os_str().as_encoded_bytes();
        let name = cache_key(original, parser);
        let guard = before.guard_description();
        let key = before.description_key(path, guard);
        let cached = key
            .and_then(|stamp| {
                let conn = self.connection.lock().ok()?;
                let mut query = conn
                    .prepare_cached(
                        "SELECT body FROM descriptions WHERE name=?1 AND parser='2'
                     AND stamp=?2 AND typeof(body)='blob' AND length(body)<=?3",
                    )
                    .ok()?;
                query
                    .query_row(params![&name[..], &stamp[..], MAX_BODY as i64], |r| {
                        r.get::<_, Vec<u8>>(0)
                    })
                    .ok()
            })
            .and_then(|bytes| decode(&bytes));
        if let Some(value) = cached.filter(&usable) {
            self.hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Ok((value, Some(before)));
        }
        self.reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let value = read()?;
        if JarObservation::read(path).as_ref() != Some(&before)
            || (guard && key.is_some() && before.description_key(path, true) != key)
        {
            return Ok((value, None));
        }
        let Some(stamp) = key else {
            return Ok((value, Some(before)));
        };
        if let Some(bytes) = usable(&value).then(|| encode(&value)).flatten() {
            if let Ok(conn) = self.connection.lock() {
                let written = conn.prepare_cached("INSERT OR REPLACE INTO descriptions(name,parser,stamp,body) VALUES(?1,'2',?2,?3)")
                    .and_then(|mut q| q.execute(params![&name[..], &stamp[..], bytes]));
                if written.is_ok() {
                    self.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
                    // Replace a legacy cache entry only after the fresh read.
                    let _ = conn
                        .prepare_cached("DELETE FROM descriptions WHERE name=?1 AND parser=?2")
                        .and_then(|mut q| q.execute(params![original, parser]));
                }
            }
        }
        Ok((value, Some(before)))
    }
}

impl Drop for JarIndex {
    fn drop(&mut self) {
        if std::env::var_os("YLMCL_TRACE_JAR_INDEX").as_deref() == Some("1".as_ref()) {
            crate::diagnostic!(
                "jar description index: hits={} archive_reads={}",
                self.hits.get_mut(),
                self.reads.get_mut()
            );
        }
        if let Ok(conn) = self.connection.get_mut() {
            if *self.dirty.get_mut() {
                let _ = conn.execute_batch(
                    "DELETE FROM descriptions WHERE rowid IN (
                SELECT rowid FROM descriptions ORDER BY rowid DESC LIMIT -1 OFFSET 50000);",
                );
            }
            let _ = conn.execute_batch("COMMIT;");
        }
    }
}

/// Advisory file identity and change key. Never authorizes a write or replaces a content check.
pub fn file_stamp(path: &Path) -> Option<String> {
    #[cfg(windows)]
    return windows_stamp(path, None).map(|o| o.stamp);
    #[cfg(not(windows))]
    observe_file(path).map(|o| o.stamp)
}

#[cfg(windows)]
fn observe_file(path: &Path) -> Option<JarObservation> {
    windows_stamp(path, Some(false))
}

/// For removal, never follow a reparse point. Check the actual opened object
/// even if the directory enumeration just reported an ordinary file.
#[cfg(windows)]
pub fn removal_stamp(path: &Path, check_delete: bool) -> Option<String> {
    if !check_delete {
        if let Some(key) = crate::by_name::stamp(path) {
            return Some(key.stamp);
        }
    }
    windows_stamp(path, Some(check_delete)).map(|o| o.stamp)
}

#[cfg(windows)]
fn windows_stamp(path: &Path, removal: Option<bool>) -> Option<JarObservation> {
    let file = open_for_observation(path, removal).ok()?;
    handle_stamp(&file, removal)
}

#[cfg(windows)]
fn open_for_observation(path: &Path, removal: Option<bool>) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
        FILE_SHARE_READ,
    };
    let mut options = fs::OpenOptions::new();
    options.access_mode(FILE_READ_ATTRIBUTES);
    if removal.is_some() {
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    if removal == Some(true) {
        // Preflight can run in parallel for multiple hard-link names.
        options
            .access_mode(FILE_READ_ATTRIBUTES | DELETE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    }
    options.open(path)
}

#[cfg(windows)]
fn handle_stamp(file: &fs::File, removal: Option<bool>) -> Option<JarObservation> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileBasicInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO,
    };
    let check_delete = removal == Some(true);
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let mut times: FILE_BASIC_INFO = unsafe { std::mem::zeroed() };
    let handle = file.as_raw_handle();
    if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0
        || unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileBasicInfo,
                (&mut times as *mut FILE_BASIC_INFO).cast(),
                std::mem::size_of_val(&times) as u32,
            )
        } == 0
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (removal.is_some() && info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0)
        || (check_delete && info.dwFileAttributes & FILE_ATTRIBUTE_READONLY != 0)
        || times.ChangeTime == 0
        || (info.nFileIndexHigh == 0 && info.nFileIndexLow == 0)
    {
        return None;
    }
    Some(JarObservation::new(
        (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
        format!(
            "{}:{}:{}:{}:{}:{}:{}",
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
            info.nFileSizeHigh,
            info.nFileSizeLow,
            times.ChangeTime,
            times.LastWriteTime
        ),
        times.ChangeTime,
    ))
}
/// Confirm and unlink one previously inventoried name through the *same*
/// non-following handle. An active writer or rename vetoes the open. Never
/// clear read-only on an object shared with another version.
#[cfg(windows)]
pub fn unlink_reviewed(path: &Path, expected: &str) -> std::io::Result<bool> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::{
        Foundation::{
            ERROR_CALL_NOT_IMPLEMENTED, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER,
            ERROR_NOT_SUPPORTED,
        },
        Storage::FileSystem::{
            FileDispositionInfo, FileDispositionInfoEx, SetFileInformationByHandle, DELETE,
            FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
            FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
        },
    };
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | DELETE)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if handle_stamp(&file, Some(true)).is_none_or(|live| live.stamp != expected) {
        return Ok(false);
    }
    let ex = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    };
    // SAFETY: the borrowed file and the exact disposition structure stay
    // alive throughout each synchronous call. Both calls target this handle.
    unsafe {
        if SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfoEx,
            (&raw const ex).cast(),
            size_of_val(&ex) as u32,
        ) == 0
        {
            let error = std::io::Error::last_os_error();
            if !matches!(
                error.raw_os_error().map(|n| n as u32),
                Some(
                    ERROR_INVALID_FUNCTION
                        | ERROR_NOT_SUPPORTED
                        | ERROR_INVALID_PARAMETER
                        | ERROR_CALL_NOT_IMPLEMENTED
                )
            ) {
                return Err(error);
            }
            let legacy = FILE_DISPOSITION_INFO { DeleteFile: true };
            if SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&raw const legacy).cast(),
                size_of_val(&legacy) as u32,
            ) == 0
            {
                return Err(std::io::Error::last_os_error());
            }
        }
    }
    Ok(true)
}

#[cfg(unix)]
fn observe_file(path: &Path) -> Option<JarObservation> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(path).ok()?;
    m.is_file().then(|| {
        JarObservation::new(
            m.len(),
            format!(
                "{}:{}:{}:{}:{}:{}:{}",
                m.dev(),
                m.ino(),
                m.len(),
                m.ctime(),
                m.ctime_nsec(),
                m.mtime(),
                m.mtime_nsec()
            ),
        )
    })
}
#[cfg(not(any(windows, unix)))]
/// Advisory file identity and change key. Never authorizes a write or replaces a content check.
fn observe_file(_: &Path) -> Option<JarObservation> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn description_codec_bounds_both_input_and_expansion() {
        let small = "短模组名";
        assert_eq!(encode(&small).unwrap(), serde_json::to_vec(small).unwrap());
        let entry = "林间地图 1.21.1".repeat(300);
        let mut body = encode(&entry).unwrap();
        assert_eq!(body[0], 0);
        assert!(body.len() < entry.len());
        assert_eq!(decode::<String>(&body).unwrap(), entry);
        body[1..5].copy_from_slice(&(entry.len() as u32 + 3).to_le_bytes());
        assert_eq!(decode::<String>(&body), None, "declared size mismatch");
        for bad in [&[0][..], &[0, 255, 255, 255, 255], &[0, 0, 0, 0, 0]] {
            assert_eq!(decode::<String>(bad), None);
        }
        let huge = "a".repeat(MAX_BODY);
        assert_eq!(encode(&huge), None);
        assert_eq!(decode::<String>(&serde_json::to_vec(&huge).unwrap()), None);
    }

    #[test]
    fn old_keys_migrate_after_a_good_read_and_bad_blocks_are_rebuilt() {
        let dir = tempfile::tempdir().unwrap();
        let jar = dir.path().join("示例.jar");
        let value = "星空".repeat(900);
        fs::write(&jar, &value).unwrap();
        let index = JarIndex::open(&dir.path().join("cache")).unwrap();
        let name = jar.as_os_str().as_encoded_bytes();
        let stamp = JarObservation::read(&jar).unwrap().stamp;
        let sql = || index.connection.lock().unwrap();
        for parser in ["mod", "other"] {
            sql()
                .execute(
                    "INSERT INTO descriptions VALUES (?1,?2,?3,?4)",
                    params![name, parser, stamp, serde_json::to_vec("old").unwrap()],
                )
                .unwrap();
        }
        let old_rows = || {
            sql()
                .query_row(
                    "SELECT COUNT(*) FROM descriptions WHERE name=?1",
                    [name],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap()
        };
        assert!(index
            .describe::<String, _>(&jar, "mod", |_| true, || Err(()))
            .is_err());
        assert_eq!(old_rows(), 2);
        let read = || {
            index
                .describe(&jar, "mod", |_| true, || fs::read_to_string(&jar))
                .unwrap()
        };
        assert_eq!(read(), value);
        assert_eq!(old_rows(), 1);
        assert_eq!(
            sql()
                .execute(
                    "UPDATE descriptions SET body=x'00ffffffff' WHERE parser='2'",
                    []
                )
                .unwrap(),
            1
        );
        assert_eq!(read(), value);
        assert_eq!(
            index
                .describe(&jar, "mod", |_| true, || Err::<String, _>(()))
                .unwrap(),
            value
        );
        assert_eq!(old_rows(), 1);
        // Neither a second loader nor an ambiguous split of parser and path
        // may return this row.
        assert!(index
            .describe::<String, _>(&jar, "other", |_| true, || Err(()))
            .is_err());
        assert_ne!(cache_key(b"bc", "a"), cache_key(b"c", "ab"));
        assert_eq!(fs::read_to_string(jar).unwrap(), value);
    }

    #[test]
    fn equal_metadata_does_not_authorize_a_fresh_description_after_a_rewrite() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("mod.jar");
        fs::write(&file, b"111").unwrap();
        let mut snapshot = JarObservation::read(&file).unwrap();
        let fresh = snapshot.description_key(&file, true).unwrap();
        let settled = snapshot.description_key(&file, false).unwrap();
        assert_ne!(fresh, settled);
        // Use the exact same witness to force the same-clock-tick case on
        // every filesystem, independent of scheduling and timestamp accuracy.
        fs::write(&file, b"222").unwrap();
        assert_ne!(snapshot.description_key(&file, true).unwrap(), fresh);
        fs::write(&file, b"2222").unwrap();
        assert!(snapshot.description_key(&file, true).is_none());
        snapshot.size = MAX_BODY as u64 + 1;
        assert!(snapshot.description_key(&file, true).is_none());
        assert!(snapshot.description_key(&file, false).is_some());
    }

    #[test]
    fn same_length_change_through_another_name_invalidates_cached_description() {
        let dir = tempfile::tempdir().unwrap();
        let index = JarIndex::open(&dir.path().join("index")).unwrap();
        let path = dir.path().join("fixture.jar");
        let alias = dir.path().join("alias.jar");
        fs::write(&path, "one").unwrap();
        fs::hard_link(&path, &alias).unwrap();
        let read = || {
            index
                .describe(
                    &path,
                    "jar",
                    |_: &String| true,
                    || fs::read_to_string(&path),
                )
                .unwrap()
        };
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(read(), "one");
        fs::write(&alias, "two").unwrap();
        fs::File::options()
            .write(true)
            .open(alias)
            .unwrap()
            .set_modified(before)
            .unwrap();
        assert_eq!(read(), "two");
    }

    #[test]
    fn an_observation_belongs_to_the_described_file_even_on_a_cache_hit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("example.jar");
        let index = JarIndex::open(&dir.path().join("cache")).unwrap();
        fs::write(&path, "one").unwrap();
        let (_, changed) = index
            .describe_observed(
                &path,
                "example",
                |_| true,
                || {
                    let first = fs::read_to_string(&path)?;
                    fs::rename(&path, dir.path().join("old"))?;
                    fs::write(&path, "two")?;
                    Ok::<_, std::io::Error>(first)
                },
            )
            .unwrap();
        assert!(changed.is_none());
        let (body, observed) = index
            .describe_observed(&path, "example", |_| true, || fs::read_to_string(&path))
            .unwrap();
        assert_eq!(body, "two");
        let stamp = observed.unwrap();
        assert_eq!(stamp.size_bytes(), 3);
        assert!(stamp.still_matches(&path));
        let (hit, again) = index
            .describe_observed(
                &path,
                "example",
                |_| true,
                || -> Result<String, ()> { panic!("expected cache hit") },
            )
            .unwrap();
        assert_eq!(hit, "two");
        assert_eq!(again.as_ref(), Some(&stamp));
        fs::rename(&path, dir.path().join("previous")).unwrap();
        fs::write(&path, "two").unwrap();
        assert!(!stamp.still_matches(&path));
    }

    #[test]
    fn warm_hits_replace_and_corruption_are_disposable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("example.jar");
        let cache = dir.path().join("cache");
        fs::write(&path, "one").unwrap();
        let calls = Cell::new(0);
        let describe = || {
            JarIndex::open(&cache)
                .unwrap()
                .describe(
                    &path,
                    "fixture",
                    |_| true,
                    || {
                        calls.set(calls.get() + 1);
                        fs::read_to_string(&path)
                    },
                )
                .unwrap()
        };
        assert_eq!(describe(), "one");
        assert_eq!(describe(), "one");
        assert_eq!(calls.get(), 1);
        fs::rename(&path, dir.path().join("old")).unwrap();
        fs::write(&path, "two").unwrap();
        assert_eq!(describe(), "two");
        fs::write(cache.join("descriptions-v1.sqlite"), "not SQLite").unwrap();
        assert_eq!(describe(), "two");
        assert_eq!(calls.get(), 3);
    }
}
