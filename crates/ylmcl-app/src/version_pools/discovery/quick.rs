//! A short, demand-driven pass. No file index or launcher databases.
//! Only known local containers, likely game names and direct instance children.
use super::{
    local_absolute, ordinary_path, path_key,
    walk::{self, Origin},
    Visit,
};
use std::{
    collections::{HashSet, VecDeque},
    ffi::OsStr,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
enum Look {
    Entry,
    Children,
    Profiles,
    Games,
    Launcher,
}

fn likely(name: &OsStr) -> Option<Look> {
    let name = name.to_str()?.to_ascii_lowercase();
    match name.as_str() {
        ".minecraft" | "minecraft" | "我的世界" | "mc" | "整合包" => Some(Look::Launcher),
        "games" | "游戏" | "mcgames" => Some(Look::Games),
        "instances" => Some(Look::Children),
        "prismlauncher" | "multimc" | "atlauncher" | "modrinthapp" | "hmcl" | "pcl" | "pcl2"
        | "curseforge" => Some(Look::Launcher),
        _ if name.contains("minecraft") || name.contains("我的世界") || name.contains("整合包") => {
            Some(Look::Launcher)
        }
        _ => None,
    }
}

fn inside(path: &Path, roots: Option<&[PathBuf]>) -> bool {
    if !local_absolute(path) {
        return false;
    }
    if let Some(roots) = roots {
        let key = path_key(path);
        return roots.iter().any(|root| {
            key == path_key(root)
                || key.starts_with(&format!("{}\\", path_key(root).trim_end_matches('\\')))
        });
    }
    true
}

pub(super) fn pass(v: &mut Visit, roots: Option<&[PathBuf]>) {
    let mut queue = VecDeque::new();
    let mut seen = HashSet::new();
    let mut add = |p: PathBuf, mode: Look| {
        if inside(&p, roots) {
            queue.push_back((p, mode, Origin::Unknown));
        }
    };
    for known in super::super::default_roots() {
        add(known, Look::Entry);
    }
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        add(home.join(".minecraft"), Look::Entry);
        add(home.join("curseforge/minecraft/Instances"), Look::Children);
        add(
            home.join("Documents/curseforge/minecraft/Instances"),
            Look::Children,
        );
        for key in ["Desktop", "Documents", "Downloads", "Games"] {
            add(home.join(key), Look::Games);
        }
    }
    if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
        for name in [
            "PrismLauncher",
            "MultiMC",
            "ATLauncher",
            ".atlauncher",
            "ModrinthApp",
        ] {
            add(roaming.join(name), Look::Launcher);
        }
    }
    // Initial automatic search never lists complete drives. When the player
    // chooses disks, prioritize portable installations at their top level.
    for root in roots.unwrap_or_default() {
        add(root.clone(), Look::Games);
    }
    // Bound only this first pass; a requested full walk does not use this cap.
    let mut probed = 0;
    while let Some((dir, mode, from)) = queue.pop_front() {
        if probed >= 256 || v.task.cancelled() {
            break;
        }
        if !seen.insert(path_key(&dir)) || v.blocked.covers(&dir) || !ordinary_path(&dir) {
            continue;
        }
        probed += 1;
        let Some(listing) = walk::list(v, &dir, false) else {
            continue;
        };
        if listing.marks.instance_json && crate::instances::is_instance_directory(&dir) {
            continue;
        }
        let kind = walk::recognize(v, &dir, &listing.marks, from);
        if matches!(mode, Look::Entry) {
            continue;
        }
        for name in listing.dirs {
            if v.task.cancelled() {
                return;
            }
            let next = match mode {
                Look::Entry => None,
                Look::Games => likely(&name),
                Look::Children | Look::Profiles => Some(Look::Entry),
                Look::Launcher if name.eq_ignore_ascii_case("instances") => Some(Look::Children),
                Look::Launcher if name.eq_ignore_ascii_case("profiles") => Some(Look::Profiles),
                Look::Launcher if name.eq_ignore_ascii_case(".minecraft") => Some(Look::Entry),
                Look::Launcher if name.eq_ignore_ascii_case("minecraft") => Some(Look::Launcher),
                _ => None,
            };
            if let Some(next) = next {
                let origin = walk::origin(from, &listing.marks, kind, &name);
                queue.push_back((dir.join(name), next, origin));
            }
        }
    }
}
