//! Disposable display descriptions, never an installation receipt or an integrity decision.
use crate::FileLease;
use rusqlite::{params, Connection, Error, ErrorCode};
use serde::{de::DeserializeOwned, Serialize};
use std::{fs, path::Path, sync::Mutex, time::Duration};

pub struct JarIndex {
    connection: Mutex<Connection>,
    _lease: FileLease,
    dirty: std::sync::atomic::AtomicBool,
    hits: std::sync::atomic::AtomicUsize,
    reads: std::sync::atomic::AtomicUsize,
}

// Only used for the disposable description index. A miss or an unsupported
// volume takes the ordinary handle path. Never use this to authorize edits.
fn description_stamp(path: &Path) -> Option<String> {
    #[cfg(windows)]
    if let Some(stamp) = crate::by_name::stamp(path) {
        return Some(stamp);
    }
    file_stamp(path)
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
        let Some(before) = description_stamp(path) else {
            self.reads
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return read();
        };
        let name = path.as_os_str().as_encoded_bytes();
        let cached = self
            .connection
            .lock()
            .ok()
            .and_then(|conn| {
                conn.prepare_cached(
                    "SELECT body FROM descriptions WHERE name=?1 AND parser=?2 AND stamp=?3",
                )
                .ok()?
                .query_row(params![name, parser, before], |r| r.get::<_, Vec<u8>>(0))
                .ok()
            })
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        if let Some(value) = cached.filter(&usable) {
            self.hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Ok(value);
        }
        self.reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let value = read()?;
        if usable(&value) && description_stamp(path).as_ref() == Some(&before) {
            if let (Ok(bytes), Ok(conn)) = (serde_json::to_vec(&value), self.connection.lock()) {
                if let Ok(mut insert) = conn.prepare_cached("INSERT OR REPLACE INTO descriptions(name,parser,stamp,body) VALUES(?1,?2,?3,?4)") {
                    if insert.execute(params![name, parser, before, bytes]).is_ok() { self.dirty.store(true,std::sync::atomic::Ordering::Relaxed); }
                }
            }
        }
        Ok(value)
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

#[cfg(windows)]
/// Advisory file identity and change key. Never authorizes a write or replaces a content check.
pub fn file_stamp(path: &Path) -> Option<String> {
    windows_stamp(path, None)
}

/// For removal, never follow a reparse point. Check the actual opened object
/// even if the directory enumeration just reported an ordinary file.
#[cfg(windows)]
pub fn removal_stamp(path: &Path, check_delete: bool) -> Option<String> {
    if !check_delete {
        if let Some(key) = crate::by_name::stamp(path) {
            return Some(key);
        }
    }
    windows_stamp(path, Some(check_delete))
}

#[cfg(windows)]
fn windows_stamp(path: &Path, removal: Option<bool>) -> Option<String> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FileBasicInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES,
    };
    let check_delete = removal == Some(true);
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | if check_delete { DELETE } else { 0 })
        .custom_flags(if removal.is_some() {
            FILE_FLAG_OPEN_REPARSE_POINT
        } else {
            0
        })
        .open(path)
        .ok()?;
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
    Some(format!(
        "{}:{}:{}:{}:{}:{}:{}",
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
        info.nFileSizeHigh,
        info.nFileSizeLow,
        times.ChangeTime,
        times.LastWriteTime
    ))
}
#[cfg(unix)]
/// Advisory file identity and change key. Never authorizes a write or replaces a content check.
pub fn file_stamp(path: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(path).ok()?;
    m.is_file().then(|| {
        format!(
            "{}:{}:{}:{}:{}:{}:{}",
            m.dev(),
            m.ino(),
            m.len(),
            m.ctime(),
            m.ctime_nsec(),
            m.mtime(),
            m.mtime_nsec()
        )
    })
}
#[cfg(not(any(windows, unix)))]
/// Advisory file identity and change key. Never authorizes a write or replaces a content check.
pub fn file_stamp(_: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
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
