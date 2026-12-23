//! One answer for the game root and the writable directory selected by isolation.
//! Resolving a path is read-only. Writes must additionally hold the game guard.
use crate::{instances, player::checked_under, runtime};
use std::path::{Path, PathBuf};
use ylmcl_contract::CommandError;

pub(crate) struct GameDirs {
    pub root: PathBuf,
    pub writable: PathBuf,
    pub shared: bool,
}

impl GameDirs {
    pub(crate) fn load(data: &Path, id: &str) -> Result<Self, CommandError> {
        Self::for_instance(&instances::load(data, id)?)
    }

    pub(crate) fn for_instance(instance: &instances::LoadedInstance) -> Result<Self, CommandError> {
        let root = instance.game_dir();
        let writable = instance
            .writable_game_dir(&instance.runtime_version()?, instance.isolation_override()?);
        Ok(Self {
            shared: instance.is_local() && writable == root,
            root,
            writable,
        })
    }

    pub(crate) fn require_isolation(&self) -> Result<(), CommandError> {
        if self.shared {
            return Err(CommandError::invalid_argument(format!(
                "{} is a shared external version directory; Mod/resource writes need a version-owned isolated directory",
                self.writable.display()
            )));
        }
        Ok(())
    }

    pub(crate) fn for_write(
        data: &Path,
        id: &str,
        guard: &runtime::GameWriteGuard,
    ) -> Result<Self, CommandError> {
        let dirs = Self::load(data, id)?;
        if !guard.owns(&runtime::SessionScope::for_game_dir(&dirs.root)) {
            return Err(CommandError::invalid_argument("目标实例的写入租约不匹配。"));
        }
        dirs.require_isolation()?;
        dirs.checked_path(Path::new(""))?;
        Ok(dirs)
    }

    /// Start at the registered root so a link in the isolation prefix also fails closed.
    pub(crate) fn checked_path(&self, relative: &Path) -> Result<PathBuf, CommandError> {
        let base = self
            .writable
            .strip_prefix(&self.root)
            .map_err(|_| CommandError::invalid_argument("游戏资料位置已变化，请重新核对。"))?;
        checked_under(&self.root, &base.join(relative))
    }
}
