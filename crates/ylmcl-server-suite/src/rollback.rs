use crate::{
    backup,
    inspect::{filename, plain},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

#[cfg(test)]
fn interrupt(point: &str) {
    if std::env::var_os("YLMCL_ROLLBACK_CUT").as_deref() == Some(point.as_ref()) {
        std::process::exit(74);
    }
}

const JOURNAL: &str = "rollback-pending.json";
const STAGE_PREFIX: &str = ".ylmcl-rollback-";
const CLEANUP_PREFIX: &str = "rollback-cleanup-";
const OWNER_PREFIX: &str = ".owner-";
const STAGE_CONTENTS: [&str; 3] = ["next", "previous", "unselected"];
type Manifest = BTreeMap<String, String>;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Scope {
    world: bool,
    config: bool,
}

#[derive(Deserialize, Serialize)]
struct Step {
    path: PathBuf,
    existed: bool,
}

#[derive(Deserialize, Serialize)]
struct Rollback {
    stage: PathBuf,
    steps: Vec<Step>,
    committed: bool,
    // Older journals can be replayed, but cannot authorize deletion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
}

pub(crate) fn components(relative: &Path) -> Result<Vec<&str>, String> {
    let parts: Vec<_> = relative
        .components()
        .map(|c| c.as_os_str().to_str().unwrap_or(""))
        .collect();
    if parts.is_empty() || !parts.iter().all(|p| filename(p)) {
        return Err("备份路径无效".into());
    }
    Ok(parts)
}

pub(crate) fn item(root: &Path, relative: &Path) -> Result<Option<fs::Metadata>, String> {
    let mut path = root.to_owned();
    let mut result = None;
    for part in components(relative)? {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(m) => result = Some(crate::inspect::ordinary(&path, m)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(result)
}

fn world_unit(parts: &[&str], worlds: &BTreeSet<String>) -> Option<usize> {
    let (root, tail) = parts.split_first()?;
    let recognized = worlds.contains(*root)
        || ["_nether", "_the_end"].iter().any(|s| {
            root.strip_suffix(s)
                .is_some_and(|base| worlds.contains(base))
        });
    if !recognized {
        return None;
    }
    let terrain = |part: &str| matches!(part, "region" | "entities" | "poi");
    match tail {
        [first, ..] if terrain(first) => Some(2),
        ["DIM-1" | "DIM1", folder, ..] if terrain(folder) => Some(3),
        ["dimensions", _, dimension @ ..] => dimension
            .iter()
            .position(|p| terrain(p))
            .filter(|p| *p > 0)
            .map(|p| 4 + p),
        _ => None,
    }
}

fn config_file(parts: &[&str]) -> bool {
    let Some(file) = parts.last() else {
        return false;
    };
    if crate::worldpoints::is_beconomy_ledger(parts.iter().copied()) {
        return false;
    }
    if matches!(
        parts,
        ["server.properties" | "bukkit.yml" | "spigot.yml" | "paper.yml" | "purpur.yml"]
    ) {
        return true;
    }
    let file = file.to_ascii_lowercase();
    let config = ["yml", "yaml", "json", "toml", "properties", "conf"]
        .iter()
        .any(|ext| file.ends_with(&format!(".{ext}")));
    match parts {
        ["mods", _] => file.ends_with(".jar"),
        ["config" | "defaultconfigs", _, ..] => {
            config
                && !parts.iter().any(|p| {
                    matches!(
                        p.to_ascii_lowercase().as_str(),
                        "playerdata" | "players" | "userdata" | "stats" | "advancements" | "data"
                    )
                })
        }
        ["plugins", _, _] => matches!(
            file.as_str(),
            "config.yml" | "config.yaml" | "config.json" | "settings.yml" | "settings.yaml"
        ),
        _ => false,
    }
}

struct Plan {
    source: PathBuf,
    units: BTreeMap<PathBuf, Manifest>,
    by_scope: Counts,
    token: String,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize)]
struct Counts {
    world: usize,
    config: usize,
}

fn plan(vault: &Path, id: &str, scope: Scope) -> Result<Plan, String> {
    if !filename(id) || !id.starts_with("backup-") || (!scope.world && !scope.config) {
        return Err("请选择有效备份和恢复范围".into());
    }
    let directory = vault.join(id);
    plain(vault)?;
    plain(&directory)?;
    let manifest = directory.join("manifest.json");
    plain(&manifest)?;
    let bytes = fs::read(manifest).map_err(|e| e.to_string())?;
    #[derive(Deserialize)]
    struct Snapshot {
        info: Value,
        files: Manifest,
    }
    let Snapshot { info, files } = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if info["id"] != id
        || (scope.world && (id.ends_with("-config") || info["format"] == "config-v1"))
    {
        return Err("备份身份或恢复范围不匹配，请重新选择".into());
    }
    let source = directory.join("files");
    plain(&source)?;
    let worlds = files
        .keys()
        .filter_map(|key| {
            let parts = components(Path::new(key)).ok()?;
            match parts.as_slice() {
                [root, "level.dat"] => Some(root.to_string()),
                _ => None,
            }
        })
        .collect();
    // Partition once: validating every selected file against a complete
    // server manifest made config-only restore quadratic in the file count.
    let mut units = BTreeMap::<PathBuf, Manifest>::new();
    let mut by_scope = Counts::default();
    for (key, hash) in files {
        let parts = components(Path::new(&key))?;
        let (unit, count) =
            if let Some(n) = scope.world.then(|| world_unit(&parts, &worlds)).flatten() {
                (parts[..n].iter().collect::<PathBuf>(), &mut by_scope.world)
            } else if scope.config && hash != "directory" && config_file(&parts) {
                (PathBuf::from(&key), &mut by_scope.config)
            } else {
                continue;
            };
        // A terrain subtree can contain thousands of files but the rollback
        // swaps it as a single unit. Count that exact operation, before the
        // UI's path sample is bounded.
        units
            .entry(unit)
            .or_insert_with(|| {
                *count += 1;
                Manifest::new()
            })
            .insert(key, hash);
    }
    let mut digest = Sha256::new();
    digest.update(&bytes);
    digest.update([u8::from(scope.world), u8::from(scope.config)]);
    digest.update((by_scope.world as u64).to_le_bytes());
    digest.update((by_scope.config as u64).to_le_bytes());
    // The same manifest and requested scope can select a different set after a
    // classification change. Confirm the selected paths, not just the input.
    for path in units.keys() {
        digest.update(path.as_os_str().as_encoded_bytes());
        digest.update([0]);
    }
    Ok(Plan {
        source,
        units,
        by_scope,
        token: hex::encode(digest.finalize()),
    })
}

fn validate_mods(
    root: &Path,
    source: &Path,
    units: &BTreeMap<PathBuf, Manifest>,
) -> Result<(), String> {
    let mut incoming = BTreeSet::new();
    for path in units.keys() {
        if let ["mods", name] = components(path)?.as_slice() {
            // Never follow a redirected backup subtree while inspecting descriptors.
            item(source, path)?.ok_or("备份模组缺失")?;
            if !incoming.insert(name.to_string()) {
                return Err("备份模组路径重复".into());
            }
        }
    }
    if !incoming.is_empty() {
        crate::mod_draft::check_restore(root, source, &incoming)?;
    }
    Ok(())
}

pub(crate) fn preview(root: &Path, vault: &Path, id: &str, scope: Scope) -> Result<Value, String> {
    let plan = plan(vault, id, scope)?;
    validate_mods(root, &plan.source, &plan.units)?;
    Ok(
        json!({"token":plan.token,"targets":plan.units.keys().take(80).collect::<Vec<_>>(),
               "count":plan.units.len(),"byScope":plan.by_scope,"preservesPlayerLedgers":true}),
    )
}

fn mkdir_parent(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path.parent().ok_or("路径缺少父目录")?).map_err(|e| e.to_string())
}

// Recovery works only on paths recorded before the first rename.
pub(crate) fn recover(root: &Path, data: &Path) -> Result<(), String> {
    let journal = data.join(JOURNAL);
    match fs::read(&journal) {
        Ok(bytes) => {
            let tx: Rollback = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let ticket = cleanup_ticket(root, data, &tx.stage)?;
            if !plain(&tx.stage)?.is_dir() {
                return Err("回滚恢复目录无效，请保留现场".into());
            }
            restore_uncommitted(root, &tx)?;
            if can_collect(&tx) {
                // Retire the recovery name before touching the stage. A crash
                // during deletion must never send it back through restoration.
                fs::rename(&journal, ticket).map_err(|e| e.to_string())?;
                #[cfg(test)]
                interrupt("cleanup-pending");
            } else {
                ylmcl_storage::diagnostic!("保留回滚恢复资料：{}", tx.stage.display());
                fs::remove_file(&journal).map_err(|e| e.to_string())?;
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    collect_retired(root, data);
    Ok(())
}

fn cleanup_ticket(root: &Path, data: &Path, stage: &Path) -> Result<PathBuf, String> {
    let name = stage
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| filename(name) && name.starts_with(STAGE_PREFIX))
        .filter(|_| stage.parent().is_some() && stage.parent() == root.parent())
        .ok_or("回滚恢复目录无效，请保留现场")?;
    Ok(data.join(format!("{CLEANUP_PREFIX}{name}.json")))
}

fn can_collect(tx: &Rollback) -> bool {
    // A new live path moved back to next/ during recovery might be external
    // data. A displaced replacement is kept in recovery-*/ for the same reason.
    tx.owner.as_ref().is_some_and(|owner| {
        filename(owner)
            && owner.starts_with(OWNER_PREFIX)
            && plain(&tx.stage.join(owner)).is_ok_and(|meta| meta.is_file())
            && fs::read_dir(&tx.stage).is_ok_and(|mut entries| {
                entries.all(|entry| {
                    entry.is_ok_and(|entry| {
                        entry
                            .file_name()
                            .to_str()
                            .is_some_and(|name| name == owner || STAGE_CONTENTS.contains(&name))
                    })
                })
            })
    }) && (tx.committed || tx.steps.iter().all(|step| step.existed))
}

fn collect_retired(root: &Path, data: &Path) {
    // Iterate our durable tickets, not arbitrary siblings of the live server.
    let entries = match fs::read_dir(data) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return,
        Err(e) => {
            ylmcl_storage::diagnostic!("无法枚举回滚清理记录：{e}");
            return;
        }
    };
    for entry in entries.filter_map(|entry| match entry {
        Ok(entry) => Some(entry),
        Err(e) => {
            ylmcl_storage::diagnostic!("无法读取回滚清理目录条目：{e}");
            None
        }
    }) {
        let ticket = entry.path();
        if !entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(CLEANUP_PREFIX) && name.ends_with(".json"))
        {
            continue;
        }
        if let Err(e) = collect_ticket(root, data, &ticket) {
            ylmcl_storage::diagnostic!("保留回滚清理记录 {}：{e}", ticket.display());
        }
    }
}

fn collect_ticket(root: &Path, data: &Path, ticket: &Path) -> Result<(), String> {
    if !plain(ticket)?.is_file() {
        return Err("回滚清理记录不是普通文件".into());
    }
    let bytes = fs::read(ticket).map_err(|e| e.to_string())?;
    let tx: Rollback = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let owner = tx.owner.as_ref().ok_or("回滚清理记录没有归属凭据")?;
    if cleanup_ticket(root, data, &tx.stage)? != ticket {
        return Err("无法确认暂存目录的归属".into());
    }
    match fs::symlink_metadata(&tx.stage) {
        Ok(_) => {
            if !plain(&tx.stage)?.is_dir() || !can_collect(&tx) {
                return Err("无法确认暂存目录可以删除".into());
            }
            for folder in STAGE_CONTENTS {
                let path = tx.stage.join(folder);
                match fs::symlink_metadata(&path) {
                    Ok(_) if plain(&path)?.is_dir() => {
                        fs::remove_dir_all(&path).map_err(|e| e.to_string())?;
                    }
                    Ok(_) => return Err("暂存内容不是普通目录".into()),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.to_string()),
                }
                #[cfg(test)]
                interrupt("cleanup-partial");
            }
            // Keep the owner marker until all potentially large data is gone.
            fs::remove_file(tx.stage.join(owner)).map_err(|e| e.to_string())?;
            fs::remove_dir(&tx.stage).map_err(|e| e.to_string())?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    fs::remove_file(ticket).map_err(|e| e.to_string())
}

fn restore_uncommitted(root: &Path, tx: &Rollback) -> Result<(), String> {
    if !tx.committed {
        for step in tx.steps.iter().rev() {
            let live = root.join(&step.path);
            let previous = Path::new("previous").join(&step.path);
            let old = tx.stage.join(&previous);
            let moved_old = item(&tx.stage, &previous)?.is_some();
            let published_new = item(&tx.stage, &Path::new("next").join(&step.path))?.is_none();
            if moved_old || (!step.existed && published_new) {
                if item(root, &step.path)?.is_some() && !step.existed {
                    let unpublished = tx.stage.join("next").join(&step.path);
                    mkdir_parent(&unpublished)?;
                    fs::rename(&live, unpublished).map_err(|e| e.to_string())?;
                } else if item(root, &step.path)?.is_some() {
                    let displaced = tempfile::Builder::new()
                        .prefix("recovery-")
                        .tempdir_in(&tx.stage)
                        .map_err(|e| e.to_string())?
                        .keep();
                    fs::rename(&live, displaced.join("replacement")).map_err(|e| e.to_string())?;
                }
                if moved_old {
                    mkdir_parent(&live)?;
                    fs::rename(old, live).map_err(|e| e.to_string())?;
                    #[cfg(test)]
                    interrupt("recover-step");
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn apply(
    root: &Path,
    data: &Path,
    vault: &Path,
    id: &str,
    scope: Scope,
    token: &str,
) -> Result<Value, String> {
    let mut guards = crate::world_locks::acquire(root)?;
    let plan = plan(vault, id, scope)?;
    validate_mods(root, &plan.source, &plan.units)?;
    if plan.token != token || plan.units.is_empty() {
        return Err("恢复计划已变更或没有可恢复内容，请重新预览".into());
    }
    let parent = root.parent().ok_or("服务端目录缺少父目录")?;
    let stage = tempfile::Builder::new()
        .prefix(STAGE_PREFIX)
        .tempdir_in(parent)
        .map_err(|e| e.to_string())?;
    let next = stage.path().join("next");
    let mut steps = Vec::new();
    for (path, expected) in &plan.units {
        let existing = item(root, path)?;
        if item(&plan.source, path)?.is_none() {
            return Err("备份文件缺失，未修改服务端".into());
        }
        backup::stage_verified(&plan.source, &next, path, expected)?;
        steps.push(Step {
            path: path.clone(),
            existed: existing.is_some(),
        });
    }
    let trigger = match (scope.world, scope.config) {
        (true, false) => "beforeWorldRollback",
        (false, true) => "beforeConfigRollback",
        _ => "beforeRollback",
    };
    let safety = if scope.config && !scope.world {
        let previous = steps
            .iter()
            .filter(|step| step.existed)
            .map(|step| step.path.clone())
            .collect::<Vec<_>>();
        backup::snapshot_config(root, vault, &previous)?
    } else {
        backup::snapshot(root, vault, trigger, &mut guards)?
    };
    let count = publish(root, data, stage, steps, &BTreeSet::new())?;
    Ok(json!({"backupId":id,"safetyBackupId":safety["id"],"count":count,"byScope":plan.by_scope}))
}

fn publish(
    root: &Path,
    data: &Path,
    stage: tempfile::TempDir,
    steps: Vec<Step>,
    removals: &BTreeSet<PathBuf>,
) -> Result<usize, String> {
    let next = stage.path().join("next");
    let journal = data.join(JOURNAL);
    let mut marker = tempfile::Builder::new()
        .prefix(OWNER_PREFIX)
        .rand_bytes(24)
        .make_in(stage.path(), |path| {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
        })
        .map_err(|e| e.to_string())?;
    let owner = marker
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("暂存目录归属标记无效")?
        .to_owned();
    marker.as_file().sync_all().map_err(|e| e.to_string())?;
    marker.disable_cleanup(true);
    drop(marker);
    let mut tx = Rollback {
        stage: stage.path().to_owned(),
        steps,
        committed: false,
        owner: Some(owner),
    };
    ylmcl_storage::write_json_atomic_blocking(&journal, &tx).map_err(|e| e.to_string())?;
    // From here on, only the journal can authorize disposal of the staging
    // area, whether we finish in this process or recover in the next one.
    let location = stage.keep();
    let result = (|| {
        for step in &tx.steps {
            let live = root.join(&step.path);
            let old = tx.stage.join("previous").join(&step.path);
            if step.existed {
                mkdir_parent(&old)?;
                fs::rename(&live, old).map_err(|e| e.to_string())?;
                #[cfg(test)]
                interrupt("old-moved");
            }
            if !removals.contains(&step.path) {
                mkdir_parent(&live)?;
                fs::rename(next.join(&step.path), &live).map_err(|e| e.to_string())?;
                #[cfg(test)]
                interrupt("new-published");
            }
        }
        tx.committed = true;
        ylmcl_storage::write_json_atomic_blocking(&journal, &tx).map_err(|e| e.to_string())?;
        #[cfg(test)]
        interrupt("committed");
        Ok::<(), String>(())
    })();
    if let Err(recovery) = recover(root, data) {
        return Err(format!(
            "需要恢复中断的回滚：{recovery}。恢复资料在 {}",
            location.display()
        ));
    }
    result?;
    Ok(tx.steps.len())
}

/// Replace the direct members of the chosen worlds. Keep session.lock itself in place
/// so the running-process exclusion stays valid for the entire transaction.
pub(crate) fn publish_worlds(
    root: &Path,
    data: &Path,
    stage: tempfile::TempDir,
    worlds: &[String],
    keep: &BTreeSet<PathBuf>,
    extras: &[PathBuf],
) -> Result<usize, String> {
    let mut removals = BTreeSet::new();
    let mut steps = Vec::new();
    for world in worlds {
        let rel = Path::new(world);
        let live = root.join(rel);
        let next = stage.path().join("next").join(rel);
        if item(root, rel)?.is_none() {
            // Publishing a whole new world must also respect unselected assets.
            for skip in keep.iter().filter(|p| p.parent() == Some(rel)) {
                let source = stage.path().join("next").join(skip);
                if source.try_exists().map_err(|e| e.to_string())? {
                    let ignored = stage.path().join("unselected").join(skip);
                    mkdir_parent(&ignored)?;
                    fs::rename(source, ignored).map_err(|e| e.to_string())?;
                }
            }
            steps.push(Step {
                path: rel.into(),
                existed: false,
            });
            continue;
        }
        if !plain(&live)?.is_dir() {
            return Err("目标世界路径不是文件夹".into());
        }
        let mut members = BTreeSet::new();
        for folder in [&live, &next] {
            for entry in fs::read_dir(folder).map_err(|e| e.to_string())? {
                let name = entry
                    .map_err(|e| e.to_string())?
                    .file_name()
                    .into_string()
                    .map_err(|_| "世界文件名编码无效")?;
                if name == "session.lock" {
                    continue;
                }
                if !filename(&name) {
                    return Err("世界成员路径无效".into());
                }
                members.insert(name);
            }
        }
        for name in members {
            let p = rel.join(name);
            if keep.contains(&p)
                || (cfg!(windows)
                    && keep.iter().any(|k| {
                        k.parent() == Some(rel)
                            && k.file_name()
                                .zip(p.file_name())
                                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                    }))
            {
                continue;
            }
            let existed = item(root, &p)?.is_some();
            if item(&stage.path().join("next"), &p)?.is_none() {
                removals.insert(p.clone());
            }
            steps.push(Step { path: p, existed });
        }
    }
    for path in extras {
        let live = item(root, path)?;
        let saved = item(&stage.path().join("next"), path)?;
        if live.as_ref().is_some_and(|m| !m.is_dir()) || saved.as_ref().is_some_and(|m| !m.is_dir())
        {
            return Err("所选资产不是普通目录，未修改原服".into());
        }
        if saved.is_none() {
            if live.is_none() {
                continue;
            }
            removals.insert(path.clone());
        }
        steps.push(Step {
            path: path.clone(),
            existed: live.is_some(),
        });
    }
    publish(root, data, stage, steps, &removals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interruption_child() {
        let Some(lab) = std::env::var_os("YLMCL_ROLLBACK_LAB").map(PathBuf::from) else {
            return;
        };
        let root = lab.join("server");
        let data = lab.join("manager");
        let vault = lab.join("vault");
        if std::env::var("YLMCL_ROLLBACK_PHASE").unwrap() == "recover" {
            recover(&root, &data).unwrap();
            return;
        }
        let id = fs::read_to_string(lab.join("id")).unwrap();
        let scope = Scope {
            world: false,
            config: true,
        };
        let p = preview(&root, &vault, &id, scope).unwrap();
        apply(
            &root,
            &data,
            &vault,
            &id,
            scope,
            p["token"].as_str().unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn process_exit_in_publish_and_recovery_preserves_world_and_one_config_generation() {
        use std::process::Command;
        for point in ["old-moved", "new-published", "committed"] {
            let lab = tempfile::tempdir().unwrap();
            let root = lab.path().join("server");
            let data = lab.path().join("manager");
            let vault = lab.path().join("vault");
            fs::create_dir_all(&data).unwrap();
            put(&root, "server.properties", "motd=archive");
            put(&root, "world/level.dat", "unchanged world");
            let id = backup::backup(&root, &vault).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned();
            fs::write(lab.path().join("id"), id).unwrap();
            put(&root, "server.properties", "motd=live");
            let run = |mode: &str, fault: &str, expected: i32| {
                let output = Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "rollback::tests::interruption_child"])
                    .env("YLMCL_ROLLBACK_LAB", lab.path())
                    .env("YLMCL_ROLLBACK_PHASE", mode)
                    .env("YLMCL_ROLLBACK_CUT", fault)
                    .output()
                    .unwrap();
                assert_eq!(
                    output.status.code(),
                    Some(expected),
                    "{}",
                    String::from_utf8_lossy(&output.stdout)
                );
            };
            run("apply", point, 74);
            let interrupted: Rollback =
                serde_json::from_slice(&fs::read(data.join(JOURNAL)).unwrap()).unwrap();
            let ticket = cleanup_ticket(&root, &data, &interrupted.stage).unwrap();
            if point != "committed" {
                run("recover", "recover-step", 74);
            }
            if point != "new-published" {
                run("recover", "cleanup-pending", 74);
                assert!(!data.join(JOURNAL).exists() && ticket.is_file());
                run("recover", "cleanup-partial", 74);
                assert!(interrupted.stage.exists() && ticket.is_file());
            }
            run("recover", "", 0);
            assert_eq!(
                fs::read_to_string(root.join("server.properties")).unwrap(),
                if point == "committed" {
                    "motd=archive"
                } else {
                    "motd=live"
                }
            );
            assert_eq!(
                fs::read_to_string(root.join("world/level.dat")).unwrap(),
                "unchanged world"
            );
            assert!(!data.join(JOURNAL).exists());
            assert!(!ticket.exists());
            if point != "new-published" {
                assert!(
                    !interrupted.stage.exists(),
                    "{point}: settled stage was leaked"
                );
            } else {
                let evidence = fs::read_dir(&interrupted.stage)
                    .unwrap()
                    .flatten()
                    .find(|entry| entry.file_name().to_string_lossy().starts_with("recovery-"))
                    .unwrap();
                assert_eq!(
                    fs::read_to_string(evidence.path().join("replacement")).unwrap(),
                    "motd=archive"
                );
            }
        }
    }

    fn put(root: &Path, path: &str, value: &str) {
        let file = root.join(path);
        mkdir_parent(&file).unwrap();
        fs::write(file, value).unwrap();
    }

    #[test]
    fn scope_counts_use_the_complete_plan_and_count_each_terrain_tree_once() {
        let lab = tempfile::tempdir().unwrap();
        let lab = lab.path().canonicalize().unwrap();
        let root = lab.join("server");
        let vault = lab.join("backups");
        put(&root, "world/level.dat", "metadata");
        put(&root, "server.properties", "motd=before");
        let first = backup::backup(&root, &vault).unwrap();
        let id = first["id"].as_str().unwrap();
        let both = Scope {
            world: true,
            config: true,
        };
        let terrain = Scope {
            world: true,
            config: false,
        };
        let preview_config = preview(&root, &vault, id, both).unwrap();
        assert_eq!(preview_config["byScope"], json!({"world":0,"config":1}));
        assert_eq!(preview(&root, &vault, id, terrain).unwrap()["count"], 0);
        put(&root, "server.properties", "motd=later");
        put(&root, "world/level.dat", "live metadata");
        let data = lab.join("data");
        fs::create_dir_all(&data).unwrap();
        let result = apply(
            &root,
            &data,
            &vault,
            id,
            both,
            preview_config["token"].as_str().unwrap(),
        )
        .unwrap();
        assert_eq!(result["byScope"], preview_config["byScope"]);
        assert_eq!(result["count"], 1);
        assert!(result["safetyBackupId"].is_string());
        assert_eq!(
            fs::read_to_string(root.join("world/level.dat")).unwrap(),
            "live metadata"
        );
        assert_eq!(
            fs::read_to_string(root.join("server.properties")).unwrap(),
            "motd=before"
        );

        for i in 0..85 {
            put(&root, &format!("config/demo-{i}.toml"), "change=true");
        }
        put(&root, "world/region/r.0.0.mca", "first");
        put(&root, "world/region/r.0.1.mca", "second");
        put(&root, "world/entities/r.0.1.mca", "third");
        put(&root, "world/playerdata/person.dat", "ignore");
        let many = backup::backup(&root, &vault).unwrap();
        let id = many["id"].as_str().unwrap();
        let report = preview(&root, &vault, id, both).unwrap();
        assert_eq!(report["count"], 88);
        assert_eq!(report["targets"].as_array().unwrap().len(), 80);
        assert_eq!(report["byScope"], json!({"world":2,"config":86}));
        assert_eq!(
            preview(&root, &vault, id, terrain).unwrap()["byScope"],
            json!({"world":2,"config":0})
        );
        let token = report["token"].as_str().unwrap();
        assert!(apply(&root, &data, &vault, id, terrain, token).is_err());
        assert_eq!(
            fs::read_to_string(root.join("world/playerdata/person.dat")).unwrap(),
            "ignore"
        );
    }

    #[test]
    fn stale_cleanup_ticket_cannot_collect_a_reused_stage_name() {
        let lab = tempfile::tempdir().unwrap();
        let root = lab.path().join("server");
        let data = lab.path().join("data");
        let stage = lab.path().join(".ylmcl-rollback-reused");
        put(&stage, "next/user-file", "keep");
        put(&stage, ".owner-different-generation", "");
        let tx = Rollback {
            stage: stage.clone(),
            steps: Vec::new(),
            committed: true,
            owner: Some(".owner-original-generation".into()),
        };
        let ticket = cleanup_ticket(&root, &data, &stage).unwrap();
        fs::create_dir(&data).unwrap();
        ylmcl_storage::write_json_atomic_blocking(&ticket, &tx).unwrap();
        recover(&root, &data).unwrap();
        assert!(ticket.is_file());
        assert_eq!(fs::read(stage.join("next/user-file")).unwrap(), b"keep");
    }

    #[cfg(windows)]
    #[test]
    fn locked_cleanup_never_turns_a_finished_change_back_into_recovery() {
        use std::os::windows::fs::OpenOptionsExt;

        let lab = tempfile::tempdir().unwrap();
        let root = lab.path().join("server");
        let data = lab.path().join("data");
        let stage = lab.path().join(".ylmcl-rollback-locked");
        let saved = stage.join("previous/server.properties");
        let owner = ".owner-test";
        put(&root, "server.properties", "installed");
        put(&stage, "previous/server.properties", "old");
        put(&stage, owner, "");
        let tx = Rollback {
            stage: stage.clone(),
            steps: vec![Step {
                path: "server.properties".into(),
                existed: true,
            }],
            committed: true,
            owner: Some(owner.into()),
        };
        fs::create_dir(&data).unwrap();
        ylmcl_storage::write_json_atomic_blocking(data.join(JOURNAL), &tx).unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(saved)
            .unwrap();
        let ticket = cleanup_ticket(&root, &data, &stage).unwrap();
        recover(&root, &data).unwrap();
        assert!(!data.join(JOURNAL).exists() && ticket.is_file());
        assert!(stage.join(owner).is_file());
        assert_eq!(
            fs::read(root.join("server.properties")).unwrap(),
            b"installed"
        );
        drop(lock);
        recover(&root, &data).unwrap();
        assert!(!stage.exists() && !ticket.exists());
        assert_eq!(
            fs::read(root.join("server.properties")).unwrap(),
            b"installed"
        );
    }

    #[tokio::test]
    async fn stopped_config_restore_preserves_existing_and_new_player_ledgers() {
        use crate::service::Service;
        use std::sync::Arc;

        let fixture = tempfile::tempdir().unwrap();
        let base = fixture.path().canonicalize().unwrap();
        let root = base.join("server");
        let data = base.join("manager");
        fs::create_dir(&data).unwrap();
        let config = "config/beconomy/config.json";
        let ledger = "config/beconomy/user/00000000-0000-0000-0000-000000000001.json";
        let new_player = "config/beconomy/user/00000000-0000-0000-0000-000000000002.json";
        let server_config = "server.properties";
        let scope = json!({"world":false,"config":true});
        put(&root, server_config, "motd=old");
        put(&root, config, r#"{"localSave":true,"databaseSave":false}"#);
        put(&root, ledger, r#"{"balance":10}"#);
        put(&root, "mods/example.jar", "old mod");

        let svc = Arc::new(Service::new(data.clone()));
        let server = svc
            .call(json!({"protocol":1,"op":"register","root":root}))
            .await
            .unwrap();
        let instance = server["id"].as_str().unwrap();
        let vault = data.join("servers").join(instance).join("backups");
        let backup = svc
            .call(json!({"protocol":1,"op":"backup","id":instance,"requestId":"aaaa1111"}))
            .await
            .unwrap();
        let backup_id = backup["id"].as_str().unwrap();
        put(&root, server_config, "motd=new");
        put(&root, config, r#"{"localSave":false,"databaseSave":true}"#);
        put(&root, ledger, r#"{"balance":90}"#);
        put(&root, new_player, r#"{"balance":28}"#);
        put(&root, "mods/example.jar", "new mod");

        let inventory = svc
            .call(json!({"protocol":1,"op":"backupInventory","id":instance,"backupId":backup_id}))
            .await
            .unwrap();
        let records = inventory["rows"].as_array().unwrap();
        assert!(records
            .iter()
            .any(
                |entry| Path::new(entry["path"].as_str().unwrap()) == Path::new(ledger)
                    && entry["category"] == "pluginData"
            ));
        let preview_args = json!({"protocol":1,"op":"previewRollback","id":instance,"backupId":backup_id,"scope":scope});
        let preview = svc.call(preview_args.clone()).await.unwrap();
        assert_eq!(preview["count"], 3);
        assert_eq!(preview["preservesPlayerLedgers"], true);
        assert!(preview["targets"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| Path::new(entry.as_str().unwrap()) != Path::new(ledger)));

        let apply = |request_id, token: &Value| {
            json!({"protocol":1,"op":"restoreScoped","id":instance,"requestId":request_id,
                   "backupId":backup_id,"scope":scope,"planToken":token})
        };
        let result = svc
            .call(apply("bbbb1111", &preview["token"]))
            .await
            .unwrap();
        assert_eq!(result["count"], 3);
        let safety = vault
            .join(result["safetyBackupId"].as_str().unwrap())
            .join("files");
        assert_eq!(
            fs::read_to_string(safety.join(server_config)).unwrap(),
            "motd=new"
        );
        assert!(!safety.join(ledger).exists());
        assert_eq!(
            fs::read_to_string(root.join(server_config)).unwrap(),
            "motd=old"
        );
        assert_eq!(
            fs::read_to_string(root.join(config)).unwrap(),
            r#"{"localSave":true,"databaseSave":false}"#
        );
        assert_eq!(
            fs::read_to_string(root.join("mods/example.jar")).unwrap(),
            "old mod"
        );
        assert_eq!(
            fs::read_to_string(root.join(ledger)).unwrap(),
            r#"{"balance":90}"#
        );
        assert_eq!(
            fs::read_to_string(root.join(new_player)).unwrap(),
            r#"{"balance":28}"#
        );

        // A restore that only fills missing files has nothing to retain in a
        // safety snapshot. It still restores all reviewed configuration paths.
        for target in [server_config, config, "mods/example.jar"] {
            fs::remove_file(root.join(target)).unwrap();
        }
        let before = fs::read_dir(&vault).unwrap().count();
        let result = svc
            .call(apply("cccc1111", &preview["token"]))
            .await
            .unwrap();
        assert_eq!(result["count"], 3);
        assert!(result["safetyBackupId"].is_null());
        assert_eq!(fs::read_dir(&vault).unwrap().count(), before);
        assert_eq!(
            fs::read_to_string(root.join(ledger)).unwrap(),
            r#"{"balance":90}"#
        );
        assert_eq!(
            fs::read_to_string(root.join(new_player)).unwrap(),
            r#"{"balance":28}"#
        );
    }

    #[test]
    fn scoped_restore_preserves_players_and_creates_safety_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let root = base.join("server");
        let data = base.join("data");
        let vault = data.join("backups");
        put(&root, "world/level.dat", "metadata");
        put(&root, "world/region/r.0.0.mca", "old");
        put(&root, "world_nether/DIM-1/region/r.0.0.mca", "nether old");
        put(&root, "world/playerdata/alex.dat", "old inventory");
        put(&root, "server.properties", "motd=old");
        put(&root, "mods/core.jar", "old mod");
        put(&root, "plugins/foo/playerdata.yml", "old plugin data");
        let backup = backup::backup(&root, &vault).unwrap();
        let id = backup["id"].as_str().unwrap();
        put(&root, "world/region/r.0.0.mca", "new");
        put(&root, "world/region/r.1.0.mca", "new region");
        put(&root, "world_nether/DIM-1/region/r.0.0.mca", "nether new");
        put(&root, "world/playerdata/alex.dat", "new inventory");
        put(&root, "server.properties", "motd=new");
        put(&root, "mods/core.jar", "new mod");
        put(&root, "plugins/foo/playerdata.yml", "new plugin data");
        let world = Scope {
            world: true,
            config: false,
        };
        let token = plan(&vault, id, world).unwrap().token;
        let result = apply(&root, &data, &vault, id, world, &token).unwrap();
        assert_eq!(result["count"], 2);
        let safety = vault
            .join(result["safetyBackupId"].as_str().unwrap())
            .join("files");
        let read = |file| fs::read_to_string(root.join(file)).unwrap();
        assert_eq!(read("world/region/r.0.0.mca"), "old");
        assert_eq!(read("world_nether/DIM-1/region/r.0.0.mca"), "nether old");
        assert!(!root.join("world/region/r.1.0.mca").exists());
        assert_eq!(read("world/playerdata/alex.dat"), "new inventory");
        assert_eq!(read("server.properties"), "motd=new");
        assert_eq!(
            fs::read_to_string(safety.join("world/region/r.1.0.mca")).unwrap(),
            "new region"
        );
        let config = Scope {
            world: false,
            config: true,
        };
        let token = plan(&vault, id, config).unwrap().token;
        let result = apply(&root, &data, &vault, id, config, &token).unwrap();
        let safety_config = vault.join(result["safetyBackupId"].as_str().unwrap());
        assert_eq!(
            fs::read(safety_config.join("files/server.properties")).unwrap(),
            b"motd=new"
        );
        assert!(!safety_config.join("files/world").exists());
        let config_id = result["safetyBackupId"].as_str().unwrap();
        let invalid = safety_config
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("invalid-trial");
        assert!(backup::restore(&vault, config_id, &invalid, Some(25566)).is_err());
        assert!(!invalid.exists());
        assert!(preview(&root, &vault, config_id, world).is_err());
        assert!(!safety_config
            .join("files/plugins/foo/playerdata.yml")
            .exists());
        assert!(backup::latest(&vault).unwrap()["id"]
            .as_str()
            .unwrap()
            .ends_with(|c: char| c.is_ascii_digit()));
        let extracted = base.join("configuration-export");
        backup::restore(
            &vault,
            result["safetyBackupId"].as_str().unwrap(),
            &extracted,
            None,
        )
        .unwrap();
        assert_eq!(
            fs::read(extracted.join("mods/core.jar")).unwrap(),
            b"new mod"
        );
        assert_eq!(read("server.properties"), "motd=old");
        assert_eq!(read("mods/core.jar"), "old mod");
        assert_eq!(read("plugins/foo/playerdata.yml"), "new plugin data");
        assert!(!data.join(JOURNAL).exists());
        put(
            &vault.join(id).join("files"),
            "server.properties",
            "corrupted",
        );
        assert!(apply(&root, &data, &vault, id, config, &token)
            .unwrap_err()
            .contains("校验失败"));
        assert_eq!(read("server.properties"), "motd=old");
    }

    #[test]
    fn interrupted_publication_restores_original_files() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let root = base.join("server");
        let data = base.join("data");
        let stage = base.join(".ylmcl-rollback-test");
        put(&root, "server.properties", "replacement");
        put(&root, "config/new.yml", "new");
        put(&stage, "previous/server.properties", "original");
        fs::create_dir(&data).unwrap();
        let tx = Rollback {
            stage: stage.clone(),
            steps: vec![
                Step {
                    path: "server.properties".into(),
                    existed: true,
                },
                Step {
                    path: "config/new.yml".into(),
                    existed: false,
                },
            ],
            committed: false,
            owner: None,
        };
        crate::service::store(&data.join(JOURNAL), &json!(tx)).unwrap();
        recover(&root, &data).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("server.properties")).unwrap(),
            "original"
        );
        assert!(!root.join("config/new.yml").exists());
        assert_eq!(
            fs::read_to_string(stage.join("next/config/new.yml")).unwrap(),
            "new"
        );
        assert!(!data.join(JOURNAL).exists());
    }
}
