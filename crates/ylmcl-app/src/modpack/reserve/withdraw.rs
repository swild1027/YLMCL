//! A complete import can become visible before the base game's install.
//! Only an explicitly cancelled full install can withdraw its unchanged
//! candidate. Never enumerate the source pack or a player's original tree.
use super::{error, instances, read_index};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf};
use ylmcl_contract::CommandError;
use ylmcl_storage::{deployment::CheckedFile, jar_index::file_stamp};

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Prepared {
    identity: ylmcl_storage::deployment::Identity,
    stamps: BTreeMap<String, String>,
}
impl Prepared {
    pub(crate) fn capture(game: &instances::LoadedInstance) -> Option<Self> {
        let mut stamps = BTreeMap::new();
        for name in [
            "instance.json",
            "pack-materials/index.json",
            "pack-cover.png",
            "prism-launch-patch.json",
        ] {
            let file = game.dir.join(name);
            if file.try_exists().ok()? {
                stamps.insert(name.into(), file_stamp(&file)?);
            }
        }
        if !stamps.contains_key("pack-materials/index.json")
            || !stamps.contains_key("instance.json")
        {
            return None;
        }
        Some(Self {
            identity: ylmcl_storage::directory_identity(&game.dir).ok()??,
            stamps,
        })
    }

    pub(crate) fn withdraw(&self, game: &instances::LoadedInstance) -> Result<bool, CommandError> {
        if game.is_local()
            || game.document.install_revision != 0
            || game.game_dir() != game.dir.join("game")
        {
            return Ok(false);
        }
        let unchanged = || {
            Self::capture(game)
                .is_some_and(|p| p.identity == self.identity && p.stamps == self.stamps)
        };
        if !unchanged() {
            return Ok(false);
        }
        let Some(index) = read_index(game)? else {
            return Ok(false);
        };
        if index.retained || index.update_from.is_some() || index.pending.is_some() {
            return Ok(false);
        }
        // Read paths supplied by the filesystem only. Receipt names never
        // become delete commands. A changed/added file vetoes the whole pass.
        let mut pending = vec![game.dir.clone()];
        let mut dirs = vec![];
        let mut files: Vec<(PathBuf, String)> = vec![];
        while let Some(parent) = pending.pop() {
            for child in fs::read_dir(&parent).map_err(error)? {
                let path = child.map_err(error)?.path();
                let m = fs::symlink_metadata(&path).map_err(error)?;
                #[cfg(windows)]
                if std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0 {
                    return Ok(false);
                }
                if m.is_symlink() {
                    return Ok(false);
                }
                let Some(rel) = path.strip_prefix(&game.dir).ok().and_then(|p| p.to_str()) else {
                    return Ok(false);
                };
                let rel = rel.replace('\\', "/");
                if m.is_dir() {
                    if !matches!(
                        rel.as_str(),
                        "game" | "pack-materials" | ".ylmcl" | "game/.ylmcl"
                    ) && !rel.strip_prefix("game/").is_some_and(|part| {
                        let prefix = format!("{part}/");
                        index
                            .members
                            .range(prefix.clone()..)
                            .next()
                            .is_some_and(|(s, _)| s.starts_with(&prefix))
                    }) {
                        return Ok(false);
                    }
                    if rel != "game" && rel != "game/.ylmcl" {
                        dirs.push(path.clone());
                    }
                    pending.push(path);
                    continue;
                }
                if !m.is_file() {
                    return Ok(false);
                }
                match rel.as_str() {
                    "instance.json" | "game/.ylmcl-runtime.lock" => continue,
                    "game/.ylmcl/install.lock" if m.len() == 0 => continue,
                    ".ylmcl/install.lock" if m.len() == 0 => {}
                    _ if self.stamps.contains_key(&rel) => {}
                    _ => {
                        let Some(member) = rel
                            .strip_prefix("game/")
                            .and_then(|key| index.members.get(key))
                        else {
                            return Ok(false);
                        };
                        let mut file = CheckedFile::open(&path).map_err(error)?;
                        let state = file.state().map_err(error)?;
                        if state.links != 1
                            || state.len != member.size
                            || file.sha1().map_err(error)? != member.sha1
                        {
                            return Ok(false);
                        }
                    }
                }
                let Some(stamp) = file_stamp(&path) else {
                    return Ok(false);
                };
                files.push((path, stamp));
            }
        }
        if !unchanged() {
            return Ok(false);
        }
        let manifest = ylmcl_storage::sha1_hex(&fs::read(game.instance_file()).map_err(error)?);
        for (path, stamp) in files {
            if file_stamp(&path).as_ref() != Some(&stamp) {
                return Err(error("文件已变化，停止清理。"));
            }
            fs::remove_file(path).map_err(error)?;
        }
        for path in dirs.into_iter().rev() {
            fs::remove_dir(path).map_err(error)?;
        }
        instances::discard_empty_creation(game, &manifest, self.identity)
    }
}
