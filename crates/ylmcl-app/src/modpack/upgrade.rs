//! Safe upgrade publishes a new instance. The selected old instance and its worlds are never written.
use super::{reserve, OverridesDir};
use crate::{instances, runtime, AppService};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use ylmcl_contract::{CommandError, PackUpdateBinding};
use ylmcl_core::{
    environment::{EnvironmentSnapshot, FileAction, FileDifference},
    SafeRelativePath,
};
use ylmcl_storage::sha1_file_blocking;

const ROOTS: &[&str] = &[
    "mods",
    "config",
    "defaultconfigs",
    "resourcepacks",
    "shaderpacks",
];
const MAX_FILES: usize = 100_000;
fn error(e: impl std::fmt::Display) -> CommandError {
    CommandError::invalid_argument(e.to_string())
}

pub(super) fn tracked(name: &str) -> bool {
    let Some((dir, rest)) = name.split_once('/') else {
        return false;
    };
    ROOTS.contains(&dir) && !rest.is_empty() && SafeRelativePath::parse(name).is_ok()
}
fn scan(root: &Path) -> Result<EnvironmentSnapshot, CommandError> {
    let mut out = EnvironmentSnapshot::default();
    let mut todo: Vec<String> = ROOTS.iter().map(|r| r.to_string()).collect();
    while let Some(rel) = todo.pop() {
        let path = reserve::checked(root, &rel)?;
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(error(e)),
        };
        if meta.is_dir() {
            for entry in fs::read_dir(path).map_err(error)? {
                let name = entry
                    .map_err(error)?
                    .file_name()
                    .into_string()
                    .map_err(|_| error("文件名不可表示，不能自动合并"))?;
                todo.push(format!("{rel}/{name}"));
            }
        } else if meta.is_file() && tracked(&rel) {
            out.files
                .insert(rel, Some(sha1_file_blocking(&path).map_err(error)?));
        } else {
            return Err(error("发现不能自动比较的文件类型"));
        }
        if out.files.len() + todo.len() > MAX_FILES {
            return Err(error("升级范围超过十万项"));
        }
    }
    Ok(out)
}
pub(super) fn candidate(
    zip: &mut ylmcl_orchestrator::zip::PackArchive,
    overrides: &OverridesDir,
    selected: &[ylmcl_core::PackFile],
    json: &serde_json::Value,
) -> Result<EnvironmentSnapshot, CommandError> {
    let mut out = EnvironmentSnapshot::default();
    let archive_members: BTreeMap<_, _> = reserve::archive_members(Some(zip), overrides)
        .into_iter()
        .filter(|(path, _)| tracked(path))
        .collect();
    let wanted: BTreeSet<_> = archive_members.values().cloned().collect();
    let mut hashes = zip.sha1_entries(&wanted).map_err(error)?;
    for (relative, entry) in archive_members {
        let hash = hashes
            .remove(&entry)
            .ok_or_else(|| error("候选归档的内容清单不完整"))?;
        out.files.insert(relative, Some(hash));
    }
    let declared: BTreeMap<_, _> = json["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| Some((f["path"].as_str()?, f["hashes"]["sha1"].as_str()?)))
        .collect();
    for file in selected.iter().filter(|f| tracked(&f.path)) {
        let hash = declared
            .get(file.path.as_str())
            .filter(|h| h.len() == 40 && h.bytes().all(|v| v.is_ascii_hexdigit()))
            .map(|h| h.to_ascii_lowercase());
        if out.files.insert(file.path.clone(), hash).is_some() {
            return Err(error("候选包声明了重复的目标路径"));
        }
    }
    if out.files.len() > MAX_FILES {
        return Err(error("候选包文件过多"));
    }
    Ok(out)
}

fn plan(
    base: &EnvironmentSnapshot,
    local: &EnvironmentSnapshot,
    next: &EnvironmentSnapshot,
    binding: &PackUpdateBinding,
) -> Result<(Vec<FileDifference>, String), CommandError> {
    // A differently cased path may identify the same target on Windows. Never publish
    // two contradictory actions for such an alias.
    let mut spellings = BTreeMap::new();
    for key in base
        .files
        .keys()
        .chain(local.files.keys())
        .chain(next.files.keys())
    {
        if spellings
            .insert(key.to_lowercase(), key)
            .is_some_and(|old| old != key)
        {
            return Err(error("新旧包路径仅大小写不同，请使用独立纯试装"));
        }
    }
    let token = ylmcl_storage::sha1_hex(
        &serde_json::to_vec(&(
            &binding.instance_id,
            &binding.previous_source,
            &binding.candidate_sha1,
            base,
            local,
            next,
        ))
        .map_err(error)?,
    );
    Ok((EnvironmentSnapshot::differences(base, local, next), token))
}
pub(super) struct MergePreview {
    pub changes: Vec<FileDifference>,
    pub token: Option<String>,
    pub note: Option<String>,
}

/// Prism preview never authorizes a write. On Windows, compare the identity of
/// a case-only rename across versions, but mark two names for the same
/// path inside any one observation as ambiguous. One such file must not
/// hide the other evidence in a large pack; no application token is issued.
pub(super) fn prism_differences(
    instance: &instances::LoadedInstance,
    base: &EnvironmentSnapshot,
    next: &EnvironmentSnapshot,
) -> Result<Vec<FileDifference>, CommandError> {
    let local = scan(&instance.game_dir())?;
    Ok(compare_read_only(base, &local, next, cfg!(windows)))
}

fn compare_read_only(
    base: &EnvironmentSnapshot,
    local: &EnvironmentSnapshot,
    next: &EnvironmentSnapshot,
    case_insensitive: bool,
) -> Vec<FileDifference> {
    if !case_insensitive {
        return EnvironmentSnapshot::differences(base, local, next);
    }
    let mut spellings = BTreeMap::new();
    let mut normalize = |snapshot: &EnvironmentSnapshot| {
        let mut result = EnvironmentSnapshot::default();
        for (path, digest) in &snapshot.files {
            let key = path.to_lowercase();
            result
                .files
                .entry(key.clone())
                .and_modify(|observed| *observed = None)
                .or_insert_with(|| digest.clone());
            spellings.insert(key, path.clone());
        }
        result
    };
    let base = normalize(base);
    let local = normalize(local);
    let next = normalize(next);
    let mut differences = EnvironmentSnapshot::differences(&base, &local, &next);
    for difference in &mut differences {
        difference.path = spellings
            .remove(&difference.path)
            .expect("observed spelling");
    }
    differences
}
pub(super) fn preview(
    instance: &instances::LoadedInstance,
    base: &EnvironmentSnapshot,
    next: &EnvironmentSnapshot,
    binding: &PackUpdateBinding,
) -> Result<MergePreview, CommandError> {
    let mut local = scan(&instance.game_dir())?;
    local.components = crate::environment::profile(instance).components;
    let (changes, token) = plan(base, &local, next, binding)?;
    let valid = !next.files.values().any(Option::is_none)
        && !changes
            .iter()
            .any(|e| matches!(e.action, FileAction::Conflict | FileAction::Unknown));
    if base.components != local.components || base.components != next.components {
        return Ok(MergePreview {
            changes,
            token: None,
            note: Some(
                "游戏或加载器组件与原包不同，不能自动确认玩家改动仍兼容；请独立试装。".into(),
            ),
        });
    }
    Ok(MergePreview {
        changes,
        token: valid.then_some(token),
        note: None,
    })
}
pub(super) fn merge(
    service: &AppService,
    source: &instances::LoadedInstance,
    new_instance: &instances::LoadedInstance,
    binding: &PackUpdateBinding,
    expected: &str,
) -> Result<(), CommandError> {
    let scope = runtime::SessionScope::for_instance(source);
    let _guard = runtime::GameWriteGuard::acquire(
        &service.coordination,
        scope,
        runtime::BusyOwner::Config("pack-upgrade-copy".into()),
    )?;
    let base = reserve::baseline(source)?.ok_or_else(|| error("旧版缺少内容基线，请先独立试装"))?;
    let root = source.game_dir();
    let target = new_instance.game_dir();
    let mut local = scan(&root)?;
    local.components = crate::environment::profile(source).components;
    let mut next = scan(&target)?;
    next.components = crate::environment::profile(new_instance).components;
    if base.components != local.components || base.components != next.components {
        return Err(error("游戏或加载器已变化，不能自动合并"));
    }
    let (changes, token) = plan(&base, &local, &next, binding)?;
    if token != expected
        || changes
            .iter()
            .any(|c| matches!(c.action, FileAction::Conflict | FileAction::Unknown))
    {
        return Err(error(
            "预览后原实例或候选材料已变化，请重新比较；原实例未改动。",
        ));
    }
    for change in changes {
        let to = reserve::checked(&target, &change.path)?;
        match change.action {
            FileAction::PlayerAdded | FileAction::PlayerChanged => {
                let from = reserve::checked(&root, &change.path)?;
                let parent = to.parent().ok_or_else(|| error("无效的合并目标"))?;
                fs::create_dir_all(parent).map_err(error)?;
                let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(error)?;
                std::io::copy(&mut fs::File::open(from).map_err(error)?, tmp.as_file_mut())
                    .map_err(error)?;
                if Some(sha1_file_blocking(tmp.path()).map_err(error)?) != local.files[&change.path]
                {
                    return Err(error("复制期间玩家文件改变，请重新比较"));
                }
                tmp.as_file().sync_all().map_err(error)?;
                tmp.persist(to).map_err(error)?;
            }
            FileAction::PlayerRemoved => fs::remove_file(to).map_err(error)?,
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn prism_read_only_preview_reconciles_cross_version_case_changes_and_marks_aliases_unknown() {
    let files = |rows: &[(&str, &str)]| EnvironmentSnapshot {
        files: rows
            .iter()
            .map(|(p, h)| ((*p).into(), Some((*h).into())))
            .collect(),
        ..Default::default()
    };
    let base = files(&[("config/ru_Ru.lang", "release A")]);
    let local = files(&[("config/ru_Ru.lang", "player B")]);
    let next = files(&[("config/ru_RU.lang", "release C")]);
    let differences = compare_read_only(&base, &local, &next, true);
    assert_eq!(
        differences,
        vec![FileDifference {
            path: "config/ru_RU.lang".into(),
            action: FileAction::Conflict
        }]
    );
    let aliases = compare_read_only(
        &base,
        &local,
        &files(&[("config/ru_RU.lang", "1"), ("config/ru_Ru.lang", "2")]),
        true,
    );
    assert_eq!(aliases[0].action, FileAction::Unknown);
}
