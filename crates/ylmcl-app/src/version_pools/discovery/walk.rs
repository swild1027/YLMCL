use super::{
    Visit,
    probe::{self, Marks},
};
use rayon::Scope;
use std::{
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
};
use ylmcl_contract::GameLayout;

pub(super) fn workers(limit: usize) -> usize {
    std::thread::available_parallelism()
        .map_or(2, usize::from)
        .saturating_sub(1)
        .clamp(1, limit.clamp(1, 12))
}

#[derive(Default)]
pub(super) struct Listing {
    pub marks: Marks,
    pub dirs: Vec<OsString>,
}

impl Listing {
    fn entry(&mut self, name: OsString, is_dir: bool) {
        let k = name.as_encoded_bytes();
        let m = &mut self.marks;
        if is_dir {
            if k.eq_ignore_ascii_case(b"versions") {
                m.versions = true;
            } else if k.eq_ignore_ascii_case(b"saves") {
                m.saves = true;
            } else if k.eq_ignore_ascii_case(b"resourcepacks") {
                m.resources = true;
            } else if k.eq_ignore_ascii_case(b"mods") {
                m.mods = true;
            } else if k.eq_ignore_ascii_case(b"config") {
                m.config = true;
            } else if k.eq_ignore_ascii_case(b"libraries") {
                m.libraries = true;
            } else if k.eq_ignore_ascii_case(b"assets") {
                m.assets = true;
            }
            self.dirs.push(name);
        } else {
            match k.len() {
                6 if k.eq_ignore_ascii_case(b"app.db") => m.modrinth_database = true,
                10 if k.eq_ignore_ascii_case(b"Cargo.toml") => m.cargo = true,
                11 if k.eq_ignore_ascii_case(b"options.txt") => m.options = true,
                12 if k.eq_ignore_ascii_case(b"instance.cfg") => m.instance_cfg = true,
                12 if k.eq_ignore_ascii_case(b"profile.json") => m.old_profile = true,
                13 if k.eq_ignore_ascii_case(b"mmc-pack.json") => m.prism = true,
                13 if k.eq_ignore_ascii_case(b"instance.json") => m.instance_json = true,
                22 if k.eq_ignore_ascii_case(b"minecraftinstance.json") => m.curse = true,
                _ => (),
            }
        }
    }
}

pub(super) fn list(v: &Visit, dir: &Path, top: bool) -> Option<Listing> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            v.inaccessible(dir, top, e);
            return None;
        }
    };
    v.count(dir);
    let mut listing = Listing::default();
    for item in entries {
        if v.task.cancelled() {
            return None;
        }
        let entry = match item {
            Ok(entry) => entry,
            Err(e) => {
                v.inaccessible(dir, false, e);
                continue;
            }
        };
        #[cfg(windows)]
        // ReadDir already has the file attributes on Windows.
        let kind = entry.metadata().map(|m| (m.is_dir(), super::ordinary(&m)));
        #[cfg(not(windows))]
        let kind = entry
            .file_type()
            .map(|t| (t.is_dir(), t.is_dir() || t.is_file()));
        match kind {
            Ok((is_dir, true)) => {
                let name = entry.file_name();
                // Only a dedicated test sentinel suppresses an entire tree.
                // No extra open/stat for ordinary directories. A user's folder
                // named "archive", "test" or "backup" is still a valid lead.
                if !v.explicit_folder
                    && !is_dir
                    && dir.parent().is_some()
                    && name.eq_ignore_ascii_case(".ylmcl-test-root")
                {
                    v.pruned.fetch_add(1, Relaxed);
                    return None;
                }
                listing.entry(name, is_dir);
            }
            Ok((_, false)) => {
                if entry.file_name().eq_ignore_ascii_case("versions") {
                    listing.marks.indirect_versions = true;
                }
                v.links.fetch_add(1, Relaxed);
            }
            Err(e) => v.inaccessible(dir, false, e),
        };
    }
    Some(listing)
}

fn any(name: &OsStr, names: &[&str]) -> bool {
    let bytes = name.as_encoded_bytes();
    names
        .iter()
        .any(|n| bytes.eq_ignore_ascii_case(n.as_bytes()))
}

fn prune(parent: &Path, name: &OsStr, game: bool, cargo: bool) -> bool {
    if any(
        name,
        &[
            "$recycle.bin",
            "system volume information",
            "node_modules",
            ".git",
            ".gradle",
            ".m2",
            ".cache",
            ".ylmcl",
            "test-tmp",
        ],
    ) || (game
        && any(
            name,
            &[
                "versions",
                "saves",
                "assets",
                "libraries",
                "logs",
                "crash-reports",
                "natives",
                "mods",
                "resourcepacks",
                "shaderpacks",
                "screenshots",
                "config",
            ],
        ))
        || (cargo && any(name, &["fixtures", "target"]))
    {
        return true;
    }
    if any(name, &["cache", ".ylmcl-download-cache"])
        && ylmcl_download::is_download_cache(&parent.join(name))
    {
        return true;
    }
    false
}

#[derive(Clone, Copy, Default)]
pub(super) enum Origin {
    #[default]
    Unknown,
    ModrinthProfiles,
    ModrinthInstance,
    InsidePack,
}

pub(super) fn origin(
    from: Origin,
    marks: &Marks,
    kind: Option<GameLayout>,
    name: &OsStr,
) -> Origin {
    if matches!(from, Origin::ModrinthProfiles) {
        Origin::ModrinthInstance
    } else if marks.modrinth_database && name.eq_ignore_ascii_case("profiles") {
        Origin::ModrinthProfiles
    } else if kind == Some(GameLayout::Prism) && any(name, &["minecraft", ".minecraft"]) {
        Origin::InsidePack
    } else {
        Origin::Unknown
    }
}

pub(super) fn recognize(
    v: &Visit,
    dir: &Path,
    marks: &Marks,
    source: Origin,
) -> Option<GameLayout> {
    let found = probe::identify(v, dir, marks, matches!(source, Origin::ModrinthInstance))?;
    let layout = found.layout;
    if !(matches!(source, Origin::InsidePack) && layout == GameLayout::GameData) {
        v.found(found);
    }
    Some(layout)
}

fn descend<'s>(scope: &Scope<'s>, v: &'s Visit<'_>, dir: PathBuf, from: Origin, top: bool) {
    if v.task.cancelled() {
        return;
    }
    let Some(listing) = list(v, &dir, top) else {
        return;
    };
    let m = &listing.marks;
    if m.instance_json && crate::instances::is_instance_directory(&dir) {
        v.pruned.fetch_add(1, Relaxed);
        return;
    }
    let kind = recognize(v, &dir, m, from);
    for name in listing.dirs {
        if v.task.cancelled() {
            return;
        }
        if prune(&dir, &name, kind.is_some(), m.cargo) {
            v.pruned.fetch_add(1, Relaxed);
            continue;
        }
        let next = dir.join(&name);
        if v.blocked.contains(&next) {
            v.pruned.fetch_add(1, Relaxed);
            continue;
        }
        let next_origin = origin(from, m, kind, &name);
        scope.spawn(move |scope| descend(scope, v, next, next_origin, false));
    }
}

/// One short-lived pool shared by all selected disks. A directory becomes
/// work only after a parent listing proves it exists and is not a link.
/// The scanner keeps pending directories, never an index of all visited paths.
pub(super) fn all(v: &Visit, roots: Vec<PathBuf>, threads: usize) {
    if v.task.cancelled() {
        return;
    }
    let mut targets = Vec::new();
    for root in roots {
        if !v.blocked.covers(&root) && !targets.contains(&root) {
            targets.push(root);
        }
    }
    if targets.is_empty() {
        return;
    }
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|id| format!("ylmcl-search-{id}"))
        .build();
    match pool {
        Ok(pool) => pool.scope(|s| {
            for root in targets {
                s.spawn(move |scope| descend(scope, v, root, Origin::Unknown, true));
            }
        }),
        Err(e) => v.task.finish(
            super::VersionScanState::Failed,
            Some(format!("无法启动文件夹查找。{e}")),
            v.finish(),
        ),
    }
}
