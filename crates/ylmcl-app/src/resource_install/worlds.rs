//! A folder name is only a label. Bind the UI choice and durable task to
//! the same physical save, including retries after reopening the launcher.
use super::{AppService, CommandError, GameDirs, ResourceInstallTarget, ResourceReceipt};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};
use ylmcl_storage::{deployment::Identity, directory_identity};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataPackWorld {
    instance: String,
    folder: String,
    id: Identity,
    // Replacing only level.dat leaves the directory identity unchanged.
    // Bind its revision while confirming / downloading, never over normal play.
    #[serde(default)]
    level_stamp: Option<String>,
}

fn changed() -> CommandError {
    CommandError::invalid_argument(
        "目标世界已移动、被替换或无法核对。请重新选择存档，再安装数据包。",
    )
}

impl DataPackWorld {
    pub(super) fn has_level(&self) -> bool {
        self.level_stamp.is_some()
    }
    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub(crate) fn observe(
        dirs: &GameDirs,
        instance: &str,
        folder: &str,
    ) -> Result<Self, CommandError> {
        if crate::resource_source::checked_file_name(folder)? != folder {
            return Err(changed());
        }
        let relative = Path::new("saves").join(folder);
        let path = dirs.checked_path(&relative)?;
        let id = directory_identity(&path)
            .map_err(|_| changed())?
            .ok_or_else(|| {
                CommandError::invalid_argument(format!(
                    "找不到目标世界「{folder}」。请重新选择存档。"
                ))
            })?;
        let level = dirs.checked_path(&relative.join("level.dat"))?;
        let level_stamp = match fs::symlink_metadata(&level) {
            Ok(m) if m.is_file() => {
                Some(ylmcl_storage::jar_index::file_stamp(&level).ok_or_else(changed)?)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            _ => return Err(changed()),
        };
        Ok(Self {
            instance: instance.into(),
            folder: folder.into(),
            id,
            level_stamp,
        })
    }

    pub(crate) fn bind(
        app: &AppService,
        target: &ResourceInstallTarget,
        shown: Option<Self>,
    ) -> Result<Self, CommandError> {
        let ResourceInstallTarget::DataPacks {
            instance_id,
            world_id,
        } = target
        else {
            return Err(changed());
        };
        target.validate()?;
        let dirs = GameDirs::load(app.require_data_dir()?, instance_id)?;
        dirs.require_isolation()?;
        let live = Self::observe(&dirs, instance_id, world_id)?;
        if shown.is_some_and(|chosen| chosen != live) {
            return Err(changed());
        }
        Ok(live)
    }

    // A replacement world may include the same pack bytes. A new receipt
    // belongs to the original directory, not to all future users of its name.
    pub(super) fn receipt_id(&self, relative: &str) -> String {
        slot(&self.instance, relative, self.id)
    }
}

fn slot(instance: &str, relative: &str, id: Identity) -> String {
    ylmcl_storage::sha1_hex(
        &serde_json::to_vec(&("world-pack-v1", instance, relative, id))
            .expect("fixed serializable inputs"),
    )
}

fn world_path(receipt: &ResourceReceipt) -> Option<&Path> {
    let parent = Path::new(&receipt.relative_path).parent()?;
    if parent.file_name()? != "datapacks" {
        return None;
    }
    let world = parent.parent()?;
    (world.parent()?.file_name()? == "saves").then_some(world)
}

pub(super) fn matches_world(root: &Path, r: &ResourceReceipt) -> bool {
    let Some(path) = world_path(r) else {
        return true;
    };
    let Ok(dir) = crate::player::checked_under(root, path) else {
        return false;
    };
    let Ok(Some(id)) = directory_identity(&dir) else {
        return false;
    };
    r.receipt_id == slot(&r.instance_id, &r.relative_path, id)
        || r.receipt_id
            == ylmcl_storage::sha1_hex(format!("{}:{}", r.instance_id, r.relative_path).as_bytes())
}

pub(super) struct WorldWrite {
    world: DataPackWorld,
    // Absence is also observed: a running game can create the lock while
    // a download is paused. Never create session.lock on the user's behalf.
    _held: Option<fs::File>,
    marker: Option<String>,
}

impl WorldWrite {
    pub(super) fn begin(
        dirs: &GameDirs,
        target: &ResourceInstallTarget,
        reviewed: Option<DataPackWorld>,
    ) -> Result<Option<Self>, CommandError> {
        let ResourceInstallTarget::DataPacks {
            instance_id,
            world_id,
        } = target
        else {
            return Ok(None);
        };
        let world = reviewed.ok_or_else(changed)?;
        if world != DataPackWorld::observe(dirs, instance_id, world_id)? {
            return Err(changed());
        }
        Self::hold(dirs, world).map(Some)
    }

    fn hold(dirs: &GameDirs, world: DataPackWorld) -> Result<Self, CommandError> {
        let dir = dirs.checked_path(&Path::new("saves").join(&world.folder))?;
        let marker = marker_stamp(&dir)?;
        let held = lock(&dir)?;
        if marker.is_some() != held.is_some() || marker_stamp(&dir)? != marker {
            return Err(changed());
        }
        Ok(Self {
            world,
            _held: held,
            marker,
        })
    }

    pub(super) fn world(&self) -> &DataPackWorld {
        &self.world
    }

    pub(super) fn recheck(&self, dirs: &GameDirs) -> Result<(), CommandError> {
        let w = &self.world;
        if &DataPackWorld::observe(dirs, &w.instance, &w.folder)? != w {
            return Err(changed());
        }
        let path = dirs.checked_path(&Path::new("saves").join(&w.folder))?;
        if marker_stamp(&path)? != self.marker {
            return Err(changed());
        }
        Ok(())
    }
}

fn marker_stamp(dir: &Path) -> Result<Option<String>, CommandError> {
    let marker = crate::player::checked_under(dir, Path::new("session.lock"))?;
    if !marker.try_exists().map_err(|_| changed())? {
        return Ok(None);
    }
    Ok(Some(
        ylmcl_storage::jar_index::file_stamp(&marker).ok_or_else(changed)?,
    ))
}

fn lock(dir: &Path) -> Result<Option<fs::File>, CommandError> {
    crate::player::world_lock(dir).map_err(|_| {
        CommandError::invalid_argument("世界正在使用或无法取得存档锁。请退出世界后再管理数据包。")
    })
}

pub(super) fn guard_receipt(
    dirs: &GameDirs,
    receipt: &ResourceReceipt,
) -> Result<Option<WorldWrite>, CommandError> {
    let Some(path) = world_path(receipt) else {
        return Ok(None);
    };
    let folder = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(changed)?;
    let world = DataPackWorld::observe(dirs, &receipt.instance_id, folder)?;
    let guard = WorldWrite::hold(dirs, world)?;
    if !matches_world(&dirs.root, receipt) {
        return Err(changed());
    }
    Ok(Some(guard))
}
