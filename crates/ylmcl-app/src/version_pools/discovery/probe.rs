//! Only called on a structural hit. Read bounded descriptors, never game
//! archives, databases, credentials, third-party launch commands or saves.
use super::{ordinary, GameLocation, Visit};
use serde::{
    de::{DeserializeOwned, IgnoredAny},
    Deserialize,
};
use std::{fs, io::Read, path::Path, sync::atomic::Ordering::Relaxed};
use ylmcl_contract::GameLayout;

#[derive(Default)]
pub(super) struct Marks {
    pub versions: bool,
    pub indirect_versions: bool,
    pub options: bool,
    pub saves: bool,
    pub resources: bool,
    pub mods: bool,
    pub config: bool,
    pub libraries: bool,
    pub assets: bool,
    pub prism: bool,
    pub instance_cfg: bool,
    pub instance_json: bool,
    pub curse: bool,
    pub old_profile: bool,
    pub modrinth_database: bool,
    pub cargo: bool,
}

fn label(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()
        && s.len() <= 160
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')))
    .then(|| s.to_owned())
}

fn json<T: DeserializeOwned>(file: &Path) -> Option<T> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let meta = fs::symlink_metadata(file).ok()?;
    if !meta.is_file() || !ordinary(&meta) || meta.len() > LIMIT {
        return None;
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT. Check the opened leaf as well as
        // the listing in case an installation was replaced mid-search.
        options.custom_flags(0x0020_0000);
    }
    let handle = options.open(file).ok()?;
    let now = handle.metadata().ok()?;
    if !now.is_file() || !ordinary(&now) || now.len() > LIMIT {
        return None;
    }
    let mut bytes = Vec::with_capacity(now.len() as usize);
    handle.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes)).ok()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Version {
    id: Option<String>,
    inherits_from: Option<String>,
    client_version: Option<String>,
    main_class: Option<String>,
    libraries: Option<IgnoredAny>,
    minecraft_arguments: Option<IgnoredAny>,
    downloads: Option<IgnoredAny>,
    assets: Option<IgnoredAny>,
}

fn versions(v: &Visit, dir: &Path, flags: &Marks) -> Option<GameLocation> {
    let pool = dir.join("versions");
    if v.blocked.contains(&pool) {
        return None;
    }
    let entries = match fs::read_dir(&pool) {
        Ok(entries) => entries,
        Err(_) => {
            v.unreadable.fetch_add(1, Relaxed);
            return None;
        }
    };
    let mut count = 0;
    let mut sample = None;
    let mut review = false;
    let mut damaged = false;
    for entry in entries {
        if v.task.cancelled() {
            return None;
        }
        let Ok(entry) = entry else {
            review = true;
            continue;
        };
        let Ok(m) = entry.metadata() else {
            review = true;
            continue;
        };
        if !m.is_dir() || !ordinary(&m) || v.blocked.contains(&entry.path()) {
            continue;
        }
        let id = entry.file_name();
        let Some(id) = id.to_str() else {
            continue;
        };
        let file = entry.path().join(format!("{id}.json"));
        let jar = || {
            fs::symlink_metadata(entry.path().join(format!("{id}.jar")))
                .is_ok_and(|m| m.is_file() && ordinary(&m))
        };
        let Some(doc) = json::<Version>(&file) else {
            if jar()
                || ((flags.assets || flags.libraries)
                    && fs::symlink_metadata(&file).is_ok_and(|m| m.is_file() && ordinary(&m)))
            {
                damaged = true;
            }
            continue;
        };
        if doc.main_class.as_deref().is_none_or(str::is_empty)
            && doc.inherits_from.as_deref().is_none_or(str::is_empty)
            && !(doc.id.as_deref() == Some(id)
                && doc.libraries.is_some()
                && (doc.assets.is_some()
                    || doc.minecraft_arguments.is_some()
                    || doc.downloads.is_some()))
        {
            damaged |= jar();
            continue;
        }
        count += 1;
        review |= doc.id.as_deref() != Some(id) || (doc.inherits_from.is_none() && !jar());
        if count == 1 {
            sample = doc
                .client_version
                .as_deref()
                .or(doc.inherits_from.as_deref())
                .or(doc.id.as_deref())
                .and_then(label);
        } else {
            sample = None
        }
    }
    if count == 0 && !damaged {
        return None;
    }
    Some(GameLocation {
        root: dir.to_owned(),
        layout: if count > 0 {
            GameLayout::Versions
        } else {
            GameLayout::GameData
        },
        name: None,
        minecraft: sample,
        versions: count,
        review: review || damaged,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pack {
    format_version: u32,
    components: Vec<Part>,
}
#[derive(Deserialize)]
struct Part {
    uid: String,
    version: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Curse {
    name: Option<String>,
    game_version: String,
    base_mod_loader: Option<IgnoredAny>,
    installed_modpack: Option<IgnoredAny>,
    is_vanilla: Option<bool>,
}
#[derive(Deserialize)]
struct Atlantic {
    id: String,
    launcher: Launcher,
}
#[derive(Deserialize)]
struct Launcher {
    name: String,
    pack: Option<String>,
    version: Option<String>,
}
#[derive(Deserialize)]
struct Profile {
    metadata: Legacy,
}
#[derive(Deserialize)]
struct Legacy {
    game_version: String,
    name: String,
    loader: IgnoredAny,
}

pub(super) fn identify(v: &Visit, dir: &Path, m: &Marks, modrinth: bool) -> Option<GameLocation> {
    if m.versions {
        if let Some(root) = versions(v, dir, m) {
            return Some(root);
        }
    }
    let one = |layout, name: Option<String>, minecraft: Option<String>| GameLocation {
        root: dir.to_owned(),
        layout,
        name,
        minecraft,
        versions: 0,
        review: false,
    };
    if m.prism && m.instance_cfg {
        if let Some(pack) = json::<Pack>(&dir.join("mmc-pack.json")) {
            if pack.format_version == 1 {
                if let Some(game) = pack.components.iter().find(|p| p.uid == "net.minecraft") {
                    return Some(one(
                        GameLayout::Prism,
                        None,
                        game.version.as_deref().and_then(label),
                    ));
                }
            }
        }
    }
    if m.curse {
        if let Some(p) = json::<Curse>(&dir.join("minecraftinstance.json")) {
            if p.base_mod_loader.is_some()
                || p.installed_modpack.is_some()
                || p.is_vanilla.is_some()
            {
                if let Some(game) = label(&p.game_version) {
                    return Some(one(
                        GameLayout::CurseForge,
                        p.name.as_deref().and_then(label),
                        Some(game),
                    ));
                }
            }
        }
    }
    if m.instance_json {
        if let Some(p) = json::<Atlantic>(&dir.join("instance.json")) {
            if p.launcher.pack.is_some() || p.launcher.version.is_some() {
                if let Some(game) = label(&p.id) {
                    return Some(one(
                        GameLayout::AtLauncher,
                        label(&p.launcher.name),
                        Some(game),
                    ));
                }
            }
        }
    }
    if m.old_profile && (modrinth || m.mods || m.options || m.saves) {
        if let Some(p) = json::<Profile>(&dir.join("profile.json")) {
            let Legacy {
                game_version,
                name,
                loader: _loader,
            } = p.metadata;
            if let Some(version) = label(&game_version) {
                return Some(one(GameLayout::Modrinth, label(&name), Some(version)));
            }
        }
    }
    if modrinth && (m.options || m.mods || m.resources || m.saves || m.config) {
        return Some(one(GameLayout::Modrinth, None, None));
    }
    if m.indirect_versions && (m.options || m.saves || m.assets || m.libraries) {
        return Some(one(GameLayout::IndirectVersions, None, None));
    }
    if m.options && m.saves && (m.resources || m.mods) {
        return Some(one(GameLayout::GameData, None, None));
    }
    None
}
