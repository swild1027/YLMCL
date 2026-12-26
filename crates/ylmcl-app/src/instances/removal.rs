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
    directory_identity,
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

/// Claim the settings writer and stage any necessary change before touching
/// game data. Lock contention, an unreadable document or a full profile
/// volume must fail here, not after the saves have gone.
pub(super) struct SelectionUpdate {
    _lease: ylmcl_storage::FileLease,
    pending: Option<(PathBuf, String, tempfile::NamedTempFile)>,
}

impl SelectionUpdate {
    pub(super) fn prepare(instance: &LoadedInstance) -> Result<Self> {
        use std::io::Write;
        let data = instance.data_dir();
        let mut update = Self {
            _lease: super::launcher_lease(data)?,
            pending: None,
        };
        let path = super::launcher_file(data);
        let fail = |e| storage_error(&path, "prepare selection", e);
        let before = if path.try_exists().map_err(fail)? {
            Some(stamp(&path)?)
        } else {
            None
        };
        if let Some(mut document) = super::read_launcher_document(data)? {
            if document.selected_instance_id.as_deref() == Some(instance.id()) {
                let metadata = fs::symlink_metadata(&path).map_err(fail)?;
                if is_link(&metadata) || !metadata.is_file() {
                    return Err(changed());
                }
                check_removable(&path, &metadata)?;
                document.selected_instance_id = None;
                let mut staged = tempfile::NamedTempFile::new_in(data).map_err(fail)?;
                staged
                    .write_all(
                        &serde_json::to_vec_pretty(&document)
                            .map_err(|e| storage_error(&path, "encode", e))?,
                    )
                    .map_err(fail)?;
                staged.as_file().sync_all().map_err(fail)?;
                let expected = before.ok_or_else(changed)?;
                if stamp(&path)? != expected {
                    return Err(changed());
                }
                update.pending = Some((path, expected, staged));
            }
        }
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

    pub(super) fn publish(&mut self) -> Result<()> {
        if let Some((path, expected, staged)) = self.pending.take() {
            if stamp(&path)? != expected {
                return Err(invalid_argument(
                    "清理期间启动器设置已改变。已保留新设置，请核对游戏目录和登记。",
                ));
            }
            ylmcl_storage::atomic::publish_replacing_file(staged, &path)
                .map_err(|e| storage_error(&path, "save selection", e))?;
        }
        Ok(())
    }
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

fn identity(dir: &Path) -> Result<Identity> {
    directory_identity(dir)
        .map_err(|e| storage_error(dir, "inspect", e))?
        .ok_or_else(changed)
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
        Self::scan(
            root,
            if managed {
                Scope::Registration
            } else {
                Scope::Version
            },
            committing,
        )
    }

    pub(crate) fn runtime(root: &Path, committing: bool) -> Result<Self> {
        Self::scan(root, Scope::Java, committing)
    }

    fn scan(root: &Path, scope: Scope, committing: bool) -> Result<Self> {
        let mut pending = vec![PathBuf::new()];
        let mut folders = Vec::new();
        let mut worlds = Vec::new();
        let mut hash = Sha256::new();
        while let Some(relative) = pending.pop() {
            let dir = checked_under(root, &relative)?;
            let id = identity(&dir)?;
            let fail = |e| storage_error(&dir, "inspect", e);
            if committing {
                check_removable(&dir, &fs::symlink_metadata(&dir).map_err(fail)?)?;
            }
            let mut entries = fs::read_dir(&dir)
                .map_err(fail)?
                .map(|item| item.map(|e| e.file_name()))
                .collect::<std::io::Result<Vec<_>>>()
                .map_err(fail)?;
            entries.sort_unstable();
            let mut keys = false;
            let mut snapshots = false;
            let mut files = Vec::new();
            hash.update(serde_json::to_vec(&(&relative, id)).map_err(|_| changed())?);
            for name in entries {
                let path = dir.join(&name);
                let meta = fs::symlink_metadata(&path).map_err(fail)?;
                if is_link(&meta) || !(meta.is_file() || meta.is_dir()) {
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
                if meta.is_dir() {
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
                    pending.push(relative.join(name));
                    continue;
                }
                if scope == Scope::Registration
                    && relative == Path::new("game")
                    && name == ".ylmcl-runtime.lock"
                {
                    if meta.len() != 0 {
                        return Err(changed());
                    }
                    continue;
                }
                if committing {
                    check_removable(&path, &meta)?;
                }
                if name.eq_ignore_ascii_case("session.lock") {
                    worlds.push(world_lock(&dir)?.ok_or_else(changed)?);
                }
                // Use file identity and change time in addition to mtime and
                // size. Do not hash gigabytes of region data on the UI path.
                let key = stamp(&path)?;
                hash.update(serde_json::to_vec(&(&name, &key)).map_err(|_| changed())?);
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

    pub(crate) fn remove(&self, root: &Path) -> Result<()> {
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
        for folder in self.folders.iter().rev() {
            let dir = checked_under(root, &folder.relative)?;
            if identity(&dir)? != folder.identity {
                return Err(changed());
            }
            for (name, key) in &folder.files {
                if self.scope == Scope::Registration
                    && folder.relative.as_os_str().is_empty()
                    && name == INSTANCE_FILE
                {
                    continue;
                }
                let path = checked_under(&dir, Path::new(name))?;
                if let Some(expected) = duplicates.get(key) {
                    if Self::linked_file(&path)? != *expected {
                        return Err(changed());
                    }
                } else if stamp(&path)? != *key {
                    return Err(changed());
                }
                fs::remove_file(&path).map_err(|e| storage_error(&path, "delete", e))?;
            }
            if self.scope != Scope::Registration
                || !(folder.relative.as_os_str().is_empty() || folder.relative == Path::new("game"))
            {
                fs::remove_dir(&dir).map_err(|e| storage_error(&dir, "delete", e))?;
            }
        }
        Ok(())
    }
}
