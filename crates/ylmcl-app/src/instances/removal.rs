//! A confirmation covers a reviewed set of entries, never a recursive
//! wildcard. This inventory is built on removal only, never when listing games.
use super::{invalid_argument, storage_error, LoadedInstance, INSTANCE_FILE};
use crate::player::{checked_under, is_link, world_lock};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
use ylmcl_contract::CommandError;
use ylmcl_storage::{
    deployment::{CheckedFile, Identity},
    jar_index::file_stamp,
};

type Result<T> = std::result::Result<T, CommandError>;

fn changed() -> CommandError {
    invalid_argument("目录或文件发生了变化，请重新检查删除范围。")
}

pub(crate) fn check_registration(instance: &LoadedInstance) -> Result<()> {
    // A local registration is only a manifest, not ownership of an
    // arbitrary subtree in the profile. Never erase a player's extra files.
    let dir = &instance.dir;
    let fail = |e| storage_error(dir, "inspect", e);
    for entry in fs::read_dir(dir).map_err(fail)? {
        let entry = entry.map_err(fail)?;
        let meta = fs::symlink_metadata(entry.path()).map_err(fail)?;
        if entry.file_name() != INSTANCE_FILE || !meta.is_file() || is_link(&meta) {
            return Err(invalid_argument(format!(
                "登记目录中有其他资料，已保留。请先核对并移出：{}",
                dir.display()
            )));
        }
    }
    Ok(())
}

/// Probe the settings writer and stage a possible change before touching
/// game data. Release the writer during the slow file pass.
pub(super) struct SelectionUpdate(Option<tempfile::NamedTempFile>);

impl SelectionUpdate {
    pub(super) fn prepare(instance: &LoadedInstance) -> Result<Self> {
        let _lease = super::launcher_lease(instance.data_dir())?;
        let update = Self(Self::stage(instance, None)?);
        if instance.is_local() {
            for entry in [&instance.dir, &instance.instance_file()] {
                check_removable(
                    entry,
                    &fs::symlink_metadata(entry)
                        .map_err(|e| storage_error(entry, "inspect registration", e))?,
                )?;
            }
        }
        Ok(update)
    }

    // Called under the settings lease before and after the disk pass. A
    // different selection needs no write. Other preferences may have changed
    // since preflight, so only reuse the stage if its actual bytes still fit.
    fn stage(
        instance: &LoadedInstance,
        previous: Option<tempfile::NamedTempFile>,
    ) -> Result<Option<tempfile::NamedTempFile>> {
        use std::io::{Read, Write};
        let data = instance.data_dir();
        let path = super::launcher_file(data);
        let fail = |e| storage_error(&path, "prepare selection", e);
        let before = path
            .try_exists()
            .map_err(fail)?
            .then(|| stamp(&path))
            .transpose()?;
        let Some(mut document) = super::read_launcher_document(data)? else {
            return Ok(None);
        };
        if document.selected_instance_id.as_deref() != Some(instance.id()) {
            return Ok(None);
        }
        let metadata = fs::symlink_metadata(&path).map_err(fail)?;
        if is_link(&metadata) || !metadata.is_file() {
            return Err(changed());
        }
        check_removable(&path, &metadata)?;
        document.selected_instance_id = None;
        let bytes =
            serde_json::to_vec_pretty(&document).map_err(|e| storage_error(&path, "encode", e))?;
        let reusable = previous.filter(|temp| {
            let mut old = Vec::with_capacity(bytes.len());
            temp.reopen()
                .and_then(|f| f.take(bytes.len() as u64 + 1).read_to_end(&mut old))
                .is_ok()
                && old == bytes
        });
        let staged = if let Some(file) = reusable {
            file
        } else {
            let mut file = tempfile::NamedTempFile::new_in(data).map_err(fail)?;
            file.write_all(&bytes).map_err(fail)?;
            file.as_file().sync_all().map_err(fail)?;
            file
        };
        if Some(stamp(&path)?) != before {
            return Err(changed());
        }
        Ok(Some(staged))
    }

    pub(super) fn finish(self, instance: &LoadedInstance, manifest: &str) -> Result<()> {
        let data = instance.data_dir();
        let _lease = super::launcher_lease(data)?;
        let file = instance.instance_file();
        if stamp(&file)? != manifest {
            return Err(changed());
        }
        if let Some(staged) = Self::stage(instance, self.0)? {
            let path = super::launcher_file(data);
            ylmcl_storage::atomic::publish_replacing_file(staged, &path)
                .map_err(|e| storage_error(&path, "save selection", e))?;
        }
        unlink_reviewed(&file, manifest)
    }
}

fn unlink_reviewed(path: &Path, expected: &str) -> Result<()> {
    let fail = |e| storage_error(path, "delete", e);
    #[cfg(windows)]
    if !ylmcl_storage::jar_index::unlink_reviewed(path, expected).map_err(fail)? {
        return Err(changed());
    }
    #[cfg(not(windows))]
    {
        if stamp(path)? != expected {
            return Err(changed());
        }
        fs::remove_file(path).map_err(fail)?;
    }
    Ok(())
}

struct Folder {
    relative: PathBuf,
    identity: Identity,
    files: Vec<(std::ffi::OsString, String)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Registration,
    Version,
    Java,
}

pub(crate) struct Inventory {
    folders: Vec<Folder>,
    // Keep the game's existing locks until the last removal, without
    // creating session.lock in worlds which don't have one.
    _worlds: Vec<fs::File>,
    scope: Scope,
    pub(crate) digest: String,
}

#[cfg(not(windows))]
fn identity(dir: &Path) -> Result<Identity> {
    ylmcl_storage::directory_identity(dir)
        .map_err(|e| storage_error(dir, "inspect", e))?
        .ok_or_else(changed)
}

// Only used for previously inventoried names. Still recheck every path
// component just before removal, and verify the actual handle separately.
fn checked_removal_path(root: &Path, relative: &Path) -> Result<PathBuf> {
    #[cfg(windows)]
    {
        let mut path = root.to_owned();
        for part in relative.components() {
            let std::path::Component::Normal(name) = part else {
                return Err(changed());
            };
            path.push(name);
            if ylmcl_storage::review_metadata(&path).is_none() {
                return checked_under(root, relative);
            }
        }
        Ok(path)
    }
    #[cfg(not(windows))]
    checked_under(root, relative)
}

fn stamp(path: &Path) -> Result<String> {
    file_stamp(path)
        .ok_or_else(|| invalid_argument(format!("无法核对文件，已停止删除：{}", path.display())))
}

// A normal reader on Windows can allow metadata reads but deny deletion.
// Probe that access for the entire set *before* removing the first file.
// No delete disposition or permission change is requested.
fn check_removable(path: &Path, meta: &fs::Metadata) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        if (meta.is_file() && meta.permissions().readonly())
            || fs::File::options()
                .access_mode(DELETE)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)
                .is_err()
        {
            return Err(invalid_argument(format!(
                "文件正在使用或不允许删除，未开始删除。请先检查：{}",
                path.display()
            )));
        }
    }
    #[cfg(not(windows))]
    let _ = (path, meta);
    Ok(())
}

impl Inventory {
    pub(crate) fn inspect(root: &Path, managed: bool, committing: bool) -> Result<Self> {
        Self::inspect_with(root, managed, committing, &|_| true)
    }
    pub(crate) fn runtime(root: &Path, committing: bool) -> Result<Self> {
        Self::walk(root, Scope::Java, committing, &|_| true)
    }

    pub(crate) fn inspect_with(
        root: &Path,
        managed: bool,
        committing: bool,
        proceed: &dyn Fn(usize) -> bool,
    ) -> Result<Self> {
        Self::walk(
            root,
            if managed {
                Scope::Registration
            } else {
                Scope::Version
            },
            committing,
            proceed,
        )
    }

    fn walk(
        root: &Path,
        scope: Scope,
        committing: bool,
        proceed: &dyn Fn(usize) -> bool,
    ) -> Result<Self> {
        let mut seen = 0usize;
        let cancelled = || invalid_argument("已取消检查，未删除文件。");
        let mut pending = vec![(PathBuf::new(), 0usize)];
        // DFS retains one non-following handle per ancestor. A new child
        // needs no second, third, ... walk of those same path components.
        #[cfg(windows)]
        let mut ancestors = Vec::new();
        #[cfg(windows)]
        let mut batch = ylmcl_storage::DirectoryBatch::default();
        let mut folders = Vec::new();
        let mut worlds = Vec::new();
        let mut hash = Sha256::new();
        while let Some((relative, depth)) = pending.pop() {
            if !proceed(seen) {
                return Err(cancelled());
            }
            #[cfg(windows)]
            let (dir, id) = {
                ancestors.truncate(depth);
                let dir = root.join(&relative);
                let (guard, id) = ylmcl_storage::pin_directory(&dir, committing)
                    .map_err(|e| storage_error(&dir, "inspect directory", e))?;
                ancestors.push(guard);
                (dir, id)
            };
            #[cfg(not(windows))]
            let (dir, id) = {
                let dir = checked_under(root, &relative)?;
                let id = identity(&dir)?;
                (dir, id)
            };
            let fail = |e| storage_error(&dir, "inspect", e);
            let mut entries = Vec::new();
            #[cfg(windows)]
            let loaded = batch
                .read(
                    ancestors.last().expect("current directory"),
                    |name, directory, link| {
                        if entries.len() % 64 == 63 && !proceed(seen) {
                            return Err(std::io::ErrorKind::Interrupted.into());
                        }
                        entries.push((name, directory, link));
                        Ok(())
                    },
                )
                .map_err(fail)?;
            #[cfg(not(windows))]
            let loaded = false;
            if !loaded {
                for item in fs::read_dir(&dir).map_err(fail)? {
                    if entries.len() % 64 == 63 && !proceed(seen) {
                        return Err(cancelled());
                    }
                    let entry = item.map_err(fail)?;
                    let meta = entry.metadata().map_err(fail)?;
                    entries.push((
                        entry.file_name(),
                        meta.is_dir(),
                        is_link(&meta) || !(meta.is_file() || meta.is_dir()),
                    ));
                }
            }
            entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
            let mut keys = false;
            let mut snapshots = false;
            let mut files = Vec::new();
            hash.update(serde_json::to_vec(&(&relative, id)).map_err(|_| changed())?);
            for (name, directory, special) in entries {
                seen += 1;
                if seen.is_multiple_of(64) && !proceed(seen) {
                    return Err(cancelled());
                }
                if Path::new(&name).file_name() != Some(name.as_os_str()) {
                    return Err(changed());
                }
                let path = dir.join(&name);
                if special {
                    return Err(invalid_argument(format!(
                        "目录中有链接或特殊文件，请先核对：{}",
                        path.display()
                    )));
                }
                if scope == Scope::Java
                    && [
                        "options.txt",
                        "servers.dat",
                        "level.dat",
                        "level.dat_old",
                        "server.properties",
                        "saves",
                        "instance.json",
                        "mods",
                        "resourcepacks",
                        "shaderpacks",
                        "config",
                    ]
                    .iter()
                    .any(|entry| name.eq_ignore_ascii_case(entry))
                {
                    return Err(invalid_argument(format!(
                        "Java 目录中发现游戏资料，已停止清理。请先核对：{}",
                        path.display()
                    )));
                }
                if directory {
                    if relative
                        .file_name()
                        .is_some_and(|s| s.eq_ignore_ascii_case(".ylmcl"))
                        && name
                            .to_string_lossy()
                            .starts_with(ylmcl_storage::install::TRANSACTION_PREFIX)
                    {
                        return Err(invalid_argument(
                            "仍有未结算的文件操作，请先恢复或核对，再删除。",
                        ));
                    }
                    keys |= name.eq_ignore_ascii_case("keys");
                    snapshots |= name.eq_ignore_ascii_case("snapshots");
                    pending.push((relative.join(name), depth + 1));
                    continue;
                }
                if scope == Scope::Registration
                    && relative == Path::new("game")
                    && name == ".ylmcl-runtime.lock"
                {
                    let live = fs::symlink_metadata(&path).map_err(fail)?;
                    if is_link(&live) || !live.is_file() || live.len() != 0 {
                        return Err(changed());
                    }
                    continue;
                }
                if name.eq_ignore_ascii_case("session.lock") {
                    worlds.push(world_lock(&dir)?.ok_or_else(changed)?);
                }
                // Use file identity and change time in addition to mtime and
                // size. Do not hash gigabytes of region data on the UI path.
                #[cfg(windows)]
                let key = ylmcl_storage::jar_index::removal_stamp(&path, committing).ok_or_else(
                    || {
                        invalid_argument(format!(
                            "文件正在使用或无法核对，未开始删除。请先检查：{}",
                            path.display()
                        ))
                    },
                )?;
                #[cfg(not(windows))]
                let key = stamp(&path)?;
                hash.update(serde_json::to_vec(&(&name, &key)).map_err(|_| changed())?);
                // Windows can coalesce ChangeTime for same-length edits with a
                // restored mtime. Bind player settings to the preview by value.
                if scope != Scope::Java
                    && (name.eq_ignore_ascii_case("level.dat")
                        || Path::new(&name).extension().is_some_and(|ext| {
                            [
                                "txt",
                                "json",
                                "toml",
                                "cfg",
                                "ini",
                                "properties",
                                "yaml",
                                "yml",
                            ]
                            .iter()
                            .any(|suffix| ext.eq_ignore_ascii_case(suffix))
                        }))
                {
                    hash.update(Self::linked_file(&path)?.1);
                }
                if committing {
                    files.push((name, key));
                }
            }
            if keys && snapshots {
                return Err(invalid_argument(format!(
                    "发现备份库，请先把它移出删除范围并核对：{}",
                    dir.display()
                )));
            }
            if committing {
                folders.push(Folder {
                    relative,
                    identity: id,
                    files,
                });
            }
        }
        if !proceed(seen) {
            return Err(cancelled());
        }
        Ok(Self {
            folders,
            _worlds: worlds,
            scope,
            digest: hex::encode(hash.finalize()),
        })
    }

    // Unlinking one of several names for a file changes its metadata. For
    // duplicates within this one plan, verify physical identity and actual
    // bytes instead of mistaking our first unlink for an external change.
    fn linked_file(path: &Path) -> Result<(Identity, String)> {
        let mut file = CheckedFile::open(path).map_err(|_| changed())?;
        Ok((
            file.state().map_err(|_| changed())?.id,
            file.digest().map_err(|_| changed())?.1,
        ))
    }

    /// Only the reviewed registration, its game folder and the held lease may
    /// remain. An arriving save or manual note must leave the game findable.
    pub(super) fn finish_registration(
        &self,
        instance: &LoadedInstance,
        selection: SelectionUpdate,
    ) -> Result<()> {
        let root = &instance.dir;
        #[cfg(windows)]
        let mut pins = Vec::with_capacity(2);
        let mut manifest = None;
        let mut game_seen = false;
        for folder in self.folders.iter().filter(|f| self.retain_dir(f)) {
            let dir = root.join(&folder.relative);
            let fail = |e| storage_error(&dir, "inspect", e);
            #[cfg(windows)]
            let live = {
                let (hold, id) = ylmcl_storage::pin_directory(&dir, false).map_err(fail)?;
                pins.push(hold);
                id
            };
            #[cfg(not(windows))]
            let live = identity(&dir)?;
            if live != folder.identity {
                return Err(changed());
            }
            let game = !folder.relative.as_os_str().is_empty();
            if game {
                game_seen = true;
            } else {
                manifest = folder
                    .files
                    .iter()
                    .find(|(name, _)| name == INSTANCE_FILE)
                    .map(|(_, s)| s);
            }
            let mut count = 0;
            for item in fs::read_dir(&dir).map_err(fail)? {
                let entry = item.map_err(fail)?;
                let name = entry.file_name();
                let meta = entry.metadata().map_err(fail)?;
                let known = if game {
                    name == ".ylmcl-runtime.lock" && meta.is_file() && meta.len() == 0
                } else {
                    (name == INSTANCE_FILE && meta.is_file()) || (name == "game" && meta.is_dir())
                };
                if !known || is_link(&meta) {
                    return Err(changed());
                }
                count += 1;
            }
            if count != (if game { 1 } else { 2 }) {
                return Err(changed());
            }
        }
        if !game_seen {
            return Err(changed());
        }
        selection.finish(instance, manifest.ok_or_else(changed)?)
    }

    pub(crate) fn remove(&self, root: &Path) -> Result<()> {
        self.remove_with_progress(root, &|_, _| {})
    }

    fn retain_dir(&self, folder: &Folder) -> bool {
        self.scope == Scope::Registration
            && (folder.relative.as_os_str().is_empty() || folder.relative == Path::new("game"))
    }

    pub(crate) fn remove_with_progress(
        &self,
        root: &Path,
        progress: &dyn Fn(usize, usize),
    ) -> Result<()> {
        if self.folders.is_empty() {
            return Err(changed());
        }
        let mut duplicates = HashMap::new();
        let mut seen = HashSet::new();
        for folder in &self.folders {
            for (name, key) in &folder.files {
                if !seen.insert(key) && !duplicates.contains_key(key) {
                    let path = checked_under(root, &folder.relative.join(name))?;
                    if stamp(&path)? != *key {
                        return Err(changed());
                    }
                    duplicates.insert(key, Self::linked_file(&path)?);
                }
            }
        }
        drop(seen);
        // Only count items removed here. The registration and its lease are
        // finalized by the caller; finishing the count is not task success.
        let mut total = 0;
        for folder in &self.folders {
            total += folder.files.len() + usize::from(!self.retain_dir(folder));
            if self.scope == Scope::Registration
                && folder.relative.as_os_str().is_empty()
                && folder.files.iter().any(|(name, _)| name == INSTANCE_FILE)
            {
                total -= 1;
            }
        }
        let mut removed = 0;
        progress(removed, total);
        for folder in self.folders.iter().rev() {
            let dir = checked_removal_path(root, &folder.relative)?;
            #[cfg(windows)]
            let (hold, id) = ylmcl_storage::pin_directory(&dir, false)
                .map_err(|e| storage_error(&dir, "inspect", e))?;
            #[cfg(not(windows))]
            let id = identity(&dir)?;
            if id != folder.identity {
                return Err(changed());
            }
            for (name, key) in &folder.files {
                if self.scope == Scope::Registration
                    && folder.relative.as_os_str().is_empty()
                    && name == INSTANCE_FILE
                {
                    continue;
                }
                #[cfg(windows)]
                let path = dir.join(name);
                #[cfg(not(windows))]
                let path = checked_under(&dir, Path::new(name))?;
                let current;
                let observed = if let Some(expected) = duplicates.get(key) {
                    current = stamp(&path)?;
                    if Self::linked_file(&path)? != *expected {
                        return Err(changed());
                    }
                    &current
                } else {
                    key
                };
                unlink_reviewed(&path, observed)?;
                removed += 1;
                progress(removed, total);
            }
            #[cfg(windows)]
            drop(hold);
            if !self.retain_dir(folder) {
                fs::remove_dir(&dir).map_err(|e| storage_error(&dir, "delete", e))?;
                removed += 1;
                progress(removed, total);
            }
        }
        Ok(())
    }
}
