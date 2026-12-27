//! Advisory last-use metadata for verified canonical objects, separate from
//! file timestamps and from correctness/retention roots. The cache-use lease
//! covers this metadata too: a collector cannot unlink a live user's marker.
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

// Default cache lifetimes are measured in days. Don't turn repeated hits
// within one hour into synchronous metadata writes.
const GRANULARITY: Duration = Duration::from_secs(3600);

pub(crate) fn is_recent(now: SystemTime, then: SystemTime) -> bool {
    now.duration_since(then).is_ok_and(|age| age < GRANULARITY)
}

fn canonical_key(name: &str) -> bool {
    name.len() == 40
        && name
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub(crate) fn ordinary(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & REPARSE_POINT == 0
    }
    #[cfg(not(windows))]
    !meta.file_type().is_symlink()
}

/// Advisory scan only. Misses and unusual entries use the existing
/// no-follow check. Eviction still rechecks under the cache lease.
pub(crate) fn file_info(path: &Path) -> io::Result<Option<(u64, SystemTime)>> {
    #[cfg(windows)]
    if let Some((false, len, modified)) = ylmcl_storage::review_metadata(path) {
        return Ok(Some((len, modified)));
    }
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && ordinary(&m) => Ok(Some((m.len(), m.modified()?))),
        Ok(_) => Ok(None),
        Err(e) => Err(e),
    }
}

fn directory(cache: &Path, create: bool) -> io::Result<Option<PathBuf>> {
    let mut dir = cache.to_path_buf();
    for part in [".ylmcl", "access"] {
        dir.push(part);
        let mut meta = fs::symlink_metadata(&dir);
        if create && matches!(&meta, Err(e) if e.kind() == io::ErrorKind::NotFound) {
            match fs::create_dir(&dir) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
            meta = fs::symlink_metadata(&dir);
        }
        match meta {
            Ok(meta) if meta.is_dir() && ordinary(&meta) => {}
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "not an ordinary cache metadata directory: {}",
                        dir.display()
                    ),
                ))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        }
    }
    Ok(Some(dir))
}

pub(crate) fn mark(cache: &Path, key: &str, now: SystemTime) -> io::Result<()> {
    if !canonical_key(key) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid canonical cache access key",
        ));
    }
    let blob = cache.join(format!("{key}.blob"));
    let recent = |time| is_recent(now, time);
    let base = fs::symlink_metadata(&blob)?;
    if !base.is_file() || !ordinary(&base) || recent(base.modified()?) {
        return Ok(());
    }
    let dir = directory(cache, true)?.ok_or(io::ErrorKind::NotFound)?;
    let marker = dir.join(key);
    match fs::symlink_metadata(&marker) {
        Ok(meta) if !meta.is_file() || !ordinary(&meta) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected cache access marker",
            ));
        }
        Ok(meta) if recent(meta.modified()?) => return Ok(()),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    // A zero-length marker's mtime is the advisory timestamp. Replace the
    // entry rather than open a potentially replaced marker for modification.
    // A lost marker does not invalidate an artifact or pin; no durable sync.
    let staged = tempfile::NamedTempFile::new_in(dir)?;
    staged.as_file().set_modified(now)?;
    ylmcl_storage::atomic::publish_replacing_file(staged, marker)?;
    Ok(())
}

pub(crate) struct AccessTimes {
    dir: Option<PathBuf>,
    times: HashMap<String, SystemTime>,
}

impl AccessTimes {
    pub(crate) fn load(cache: &Path, now: SystemTime) -> io::Result<Self> {
        let dir = directory(cache, false)?;
        let mut times = HashMap::new();
        if let Some(dir) = &dir {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let name = entry.file_name();
                let Some(key) = name.to_str().filter(|key| canonical_key(key)) else {
                    continue;
                };
                match file_info(&entry.path()) {
                    Ok(Some((0, modified))) => {
                        times.insert(key.to_owned(), modified.min(now));
                    }
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(Self { dir, times })
    }

    pub(crate) fn most_recent(&self, key: &str, produced: SystemTime) -> SystemTime {
        self.times
            .get(key)
            .copied()
            .unwrap_or(produced)
            .max(produced)
    }

    // Only known markers are eligible. Unexpected entries never authorize any
    // action against either metadata or user data.
    pub(crate) fn prune_missing(&self, cache: &Path) -> io::Result<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        for key in self.times.keys() {
            let blob = cache.join(format!("{key}.blob"));
            match fs::symlink_metadata(blob) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => fs::remove_file(dir.join(key))?,
                Err(e) => return Err(e),
                Ok(_) => {}
            }
        }
        Ok(())
    }
}
