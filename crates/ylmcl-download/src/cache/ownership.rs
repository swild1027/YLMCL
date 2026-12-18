//! A task may roll back only objects it added while it was the sole cache
//! user. The witness is disposable. A second consumer revokes the entire
//! batch before reading, even if it finishes before the first user cancels.
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};
use ylmcl_storage::{deployment::CheckedFile, jar_index::file_stamp, FileLease};

#[derive(Debug, Default)]
pub(crate) struct Ledger {
    batches: Mutex<BTreeMap<PathBuf, Option<Batch>>>,
}
#[derive(Debug)]
struct Batch {
    guard: PathBuf,
    stamp: String,
    objects: Vec<(PathBuf, String)>,
}
fn guard_path(root: &Path) -> PathBuf {
    root.join(".ylmcl").join("exclusive-fill.v1")
}

fn revoke(root: &Path) -> io::Result<()> {
    let path = guard_path(root);
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && m.len() == 0 && crate::access::ordinary(&m) => {
            match fs::remove_file(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                r => r,
            }
        }
        Ok(_) => Ok(()), // an unknown object cannot be our zero-byte witness
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}
impl Ledger {
    // Called in the existing blocking admission worker. A sole first user
    // creates its guard while holding the exclusive GC lease. Other users
    // revoke under the shared lease. No blob-by-blob journal writes.
    pub(crate) fn acquire(
        &self,
        root: &Path,
        lease: &Path,
        tracked: bool,
    ) -> io::Result<Option<FileLease>> {
        let mut batches = self.batches.lock().unwrap();
        if tracked && !batches.contains_key(root) {
            if let Some(sole) = FileLease::try_acquire(lease, false)? {
                let guard = guard_path(root);
                revoke(root)?;
                let batch = fs::File::create_new(&guard).ok().and_then(|f| {
                    drop(f);
                    Some(Batch {
                        stamp: file_stamp(&guard)?,
                        guard,
                        objects: Vec::new(),
                    })
                });
                batches.insert(root.to_path_buf(), batch);
                sole.downgrade()?;
                return Ok(Some(sole));
            }
        }
        let Some(reader) = FileLease::try_acquire(lease, true)? else {
            return Ok(None);
        };
        let owner = batches
            .get(root)
            .and_then(Option::as_ref)
            .is_some_and(|b| file_stamp(&b.guard).as_ref() == Some(&b.stamp));
        if !owner {
            revoke(root)?;
            if tracked {
                batches.insert(root.to_path_buf(), None);
            }
        }
        Ok(Some(reader))
    }

    pub(crate) fn added(&self, root: &Path, path: &Path) {
        let mut batches = self.batches.lock().unwrap();
        if let Some(Some(batch)) = batches.get_mut(root) {
            if let Some(stamp) = file_stamp(path) {
                batch.objects.push((path.to_path_buf(), stamp));
            }
        }
    }

    pub(crate) fn settle(&self, discard: bool) -> io::Result<()> {
        let batches = std::mem::take(&mut *self.batches.lock().unwrap());
        let mut failure = None;
        for (root, batch) in batches {
            let Some(b) = batch else { continue };
            if file_stamp(&b.guard).as_ref() != Some(&b.stamp) {
                continue;
            }
            let Some(_exclusive) =
                FileLease::try_acquire_existing(&super::cache_use_lease_path(&root), false)?
            else {
                continue;
            };
            if file_stamp(&b.guard).as_ref() != Some(&b.stamp) {
                continue;
            }
            revoke(&root)?;
            if !discard {
                continue;
            }
            for (path, before) in b.objects {
                if file_stamp(&path).as_ref() != Some(&before) {
                    continue;
                }
                let Ok(file) = CheckedFile::open(&path) else {
                    continue;
                };
                if !file.state().is_ok_and(|s| s.links == 1)
                    || file_stamp(&path).as_ref() != Some(&before)
                {
                    continue;
                }
                if let Err(e) = fs::remove_file(&path) {
                    if e.kind() != io::ErrorKind::NotFound {
                        failure.get_or_insert(e);
                    }
                }
            }
        }
        failure.map_or(Ok(()), Err)
    }
}
