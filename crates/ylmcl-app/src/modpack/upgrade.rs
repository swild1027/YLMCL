//! Safe upgrade publishes a new instance. The selected old instance and its worlds are never written.
use super::pack_intent::{self, Choice, Identities};
use super::{reserve, OverridesDir};
use crate::{instances, runtime, AppService};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use ylmcl_contract::{CommandError, PackDeferredChange, PackUpdateBinding};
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
// Release evidence and three-way comparison only. No implicit copy,
// deletion, repair or redistribution of scripts and pack-specific data.
const REVIEW_ROOTS: &[&str] = &[
    "kubejs",
    "scripts",
    "configdefaults",
    "crafttweaker",
    "datapacks",
    "global_packs",
    "openloader",
    "patchouli_books",
];
pub(crate) fn review_only(path: &str) -> bool {
    REVIEW_ROOTS.contains(&path.split('/').next().unwrap_or_default())
}
const MAX_FILES: usize = 100_000;
fn error(e: impl std::fmt::Display) -> CommandError {
    CommandError::invalid_argument(e.to_string())
}

pub(super) fn tracked(name: &str) -> bool {
    let Some((dir, rest)) = name.split_once('/') else {
        return false;
    };
    (ROOTS.contains(&dir) || review_only(name))
        && !rest.is_empty()
        && SafeRelativePath::parse(name).is_ok()
}
fn scan(root: &Path) -> Result<EnvironmentSnapshot, CommandError> {
    let mut out = EnvironmentSnapshot::default();
    let mut todo: Vec<String> = ROOTS
        .iter()
        .chain(REVIEW_ROOTS)
        .map(|r| r.to_string())
        .collect();
    while let Some(rel) = todo.pop() {
        let (path, meta) = match reserve::checked_observation(root, &rel) {
            Ok((path, Some(meta))) => (path, meta),
            Ok((_, None)) => continue,
            Err(_) => {
                out.files.insert(rel, None);
                continue;
            }
        };
        if meta.is_dir() {
            let children = fs::read_dir(path).ok().and_then(|entries| {
                entries
                    .map(|entry| {
                        let name = entry.ok()?.file_name().into_string().ok()?;
                        Some(format!("{rel}/{name}"))
                    })
                    .take(MAX_FILES + 1)
                    .collect::<Option<Vec<_>>>()
            });
            if let Some(children) = children {
                todo.extend(children);
            } else {
                out.files.insert(rel, None);
            }
        } else if meta.is_file() && tracked(&rel) {
            out.files.insert(rel, sha1_file_blocking(&path).ok());
        } else {
            out.files.insert(rel, None);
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
    inspector: Option<&mut dyn ylmcl_orchestrator::zip::MemberInspector>,
) -> Result<EnvironmentSnapshot, CommandError> {
    let mut out = EnvironmentSnapshot::default();
    let archive_members: BTreeMap<_, _> = reserve::archive_members(Some(zip), overrides)
        .into_iter()
        .filter(|(path, _)| tracked(path))
        .collect();
    let wanted: BTreeSet<_> = archive_members.values().cloned().collect();
    let mut hashes = zip
        .sha1_entries_inspected(&wanted, inspector)
        .map_err(error)?;
    for (relative, entry) in archive_members {
        let hash = hashes
            .remove(&entry)
            .ok_or_else(|| error("候选归档的内容清单不完整"))?;
        out.files.insert(relative, Some(hash));
    }
    for file in selected.iter().filter(|f| tracked(&f.path)) {
        let hash = (file.hash_format.eq_ignore_ascii_case("sha1")
            && file.hash.len() == 40
            && file.hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| file.hash.to_ascii_lowercase());
        if out.files.insert(file.path.clone(), hash).is_some() {
            return Err(error("候选包声明了重复的目标路径"));
        }
    }
    if out.files.len() > MAX_FILES {
        return Err(error("候选包文件过多"));
    }
    Ok(out)
}

pub(super) struct MergePreview {
    pub changes: Vec<FileDifference>,
    pub deferred: Vec<PackDeferredChange>,
    pub token: Option<String>,
    pub note: Option<String>,
}

pub(super) fn identities(files: &[ylmcl_core::PackFile]) -> Identities {
    files
        .iter()
        .filter_map(|file| {
            Some((
                file.path.clone(),
                file.downloads
                    .iter()
                    .find_map(|url| pack_intent::project(url))?,
            ))
        })
        .collect()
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
    // Preserve the last spelling in base/local/candidate order. Two
    // spellings on one side are ambiguous, not two writers or a deletion.
    let mut grouped = BTreeMap::new();
    for (side, snapshot) in [base, local, next].into_iter().enumerate() {
        for (path, digest) in &snapshot.files {
            let (spelling, observed) = grouped
                .entry(path.to_lowercase())
                .or_insert((path, [None; 3]));
            *spelling = path;
            observed[side] = Some(if observed[side].is_some() {
                &None
            } else {
                digest
            });
        }
    }
    grouped
        .into_values()
        .filter_map(|(path, [old, here, next])| {
            FileAction::between(old, here, next).map(|action| FileDifference {
                path: path.clone(),
                action,
            })
        })
        .collect()
}

fn core(path: &str) -> bool {
    matches!(
        path.split('/').next(),
        Some("mods" | "config" | "defaultconfigs")
    )
}

fn player(action: FileAction) -> bool {
    matches!(
        action,
        FileAction::PlayerAdded | FileAction::PlayerChanged | FileAction::PlayerRemoved
    )
}

fn unsafe_difference(action: FileAction) -> bool {
    matches!(action, FileAction::Conflict | FileAction::Unknown)
}

struct Coordinated {
    projection: pack_intent::Projection,
    changes: Vec<FileDifference>,
    apply: Vec<FileDifference>,
    deferred: Vec<PackDeferredChange>,
    token: Option<String>,
}

/// Recompute the same decisions after population and bind them to the actual
/// disk observation and candidate bytes before touching any migrated files.
fn coordinate(
    source: &instances::LoadedInstance,
    prior: &reserve::Reserve,
    local: &EnvironmentSnapshot,
    next: &EnvironmentSnapshot,
    identities: &Identities,
    binding: &PackUpdateBinding,
    prism: bool,
) -> Result<Coordinated, CommandError> {
    let upstream = reserve::as_baseline(prior).ok_or_else(|| error("旧版缺少发行清单"))?;
    let effective = prior.effective.as_ref().unwrap_or(&upstream);
    let component_change =
        effective.components != local.components || effective.components != next.components;
    // Previously approved local bytes in E do not become author defaults.
    // Use U on those paths at the next upgrade as well. Explicit Mod commands
    // are projected separately and may own both the active and disabled path.
    let mut base = std::borrow::Cow::Borrowed(effective);
    if prior.effective.is_some() {
        for path in effective.files.keys().chain(upstream.files.keys()) {
            let choice_path = path.strip_suffix(".disabled").unwrap_or(path);
            if prior.choices().contains_key(choice_path) {
                continue;
            }
            match upstream.files.get(path) {
                Some(expected) if effective.files.get(path) != Some(expected) => {
                    base.to_mut().files.insert(path.clone(), expected.clone());
                }
                None => {
                    base.to_mut().files.remove(path);
                }
                _ => {}
            }
        }
    }
    // An absent entry in an old index does not prove the publisher omitted it.
    // Keep known external members, and mark gaps only where the sides differ.
    if !prior.review_roots_v1 {
        for path in local.files.keys().chain(next.files.keys()) {
            if review_only(path) && local.files.get(path) != next.files.get(path) {
                base.to_mut().files.entry(path.clone()).or_insert(None);
            }
        }
    }
    let mut aliases = BTreeSet::new();
    let mut spellings = BTreeMap::new();
    for path in base
        .files
        .keys()
        .chain(local.files.keys())
        .chain(next.files.keys())
    {
        let key = path.to_lowercase();
        if spellings
            .insert(key.clone(), path)
            .is_some_and(|old| old != path)
        {
            aliases.insert(key);
        }
    }
    drop(spellings);
    let mut hold_core = if component_change {
        Some("游戏或加载器已变，保留新版的 Mod 与配置组合")
    } else if prism {
        Some("Prism 的 Mod、配置与启动补丁可能关联；保留新版组合")
    } else if aliases.iter().any(|path| core(path)) {
        Some("存在大小写别名，无法安全确定相关文件的写入位置")
    } else {
        None
    };
    let mut projected = None;
    if hold_core.is_none() {
        match pack_intent::project_choices(&upstream, local, next, identities, prior.choices()) {
            Ok(p) => {
                let differences = EnvironmentSnapshot::differences(&base, local, &p.effective);
                if differences
                    .iter()
                    .any(|d| core(&d.path) && unsafe_difference(d.action))
                {
                    hold_core = Some("本机与新版同时修改了相关文件，保留新版的 Mod 与配置组合");
                } else {
                    projected = Some((p, differences));
                }
            }
            Err(_) => hold_core = Some("有玩家选择无法对应到唯一新版成员，保留新版组合"),
        }
    }
    let (projection, differences) = projected.unwrap_or_else(|| {
        (
            pack_intent::Projection {
                effective: next.clone(),
                choices: prior
                    .choices()
                    .iter()
                    .map(|(p, c)| {
                        let mut choice = c.clone();
                        choice.deferred = true;
                        (p.clone(), choice)
                    })
                    .collect(),
                placements: Vec::new(),
                retained: Vec::new(),
            },
            EnvironmentSnapshot::differences(&base, local, next),
        )
    });
    let next_keys: BTreeSet<_> = next.files.keys().map(|path| path.to_lowercase()).collect();
    let unknown: BTreeSet<_> = local
        .files
        .iter()
        .filter_map(|(p, h)| h.is_none().then_some(p.to_lowercase()))
        .collect();
    let mut deferred = BTreeMap::new();
    if let Some(reason) = hold_core {
        deferred.extend(prior.choices().keys().map(|p| (p.clone(), reason)));
        // Also report local edits whose bytes happen to equal the new
        // defaults: this must not be mistaken for a persisted selection.
        for d in EnvironmentSnapshot::differences(&base, local, &base) {
            if core(&d.path) {
                deferred.insert(d.path, reason);
            }
        }
    }
    let mut apply = Vec::new();
    for d in differences {
        let folded = d.path.to_lowercase();
        let subtree = format!("{folded}/");
        let path_overlap = next_keys
            .range(subtree.clone()..)
            .next()
            .is_some_and(|p| p.starts_with(&subtree))
            || folded
                .match_indices('/')
                .any(|(i, _)| next_keys.contains(&folded[..i]));
        let observation_missing = unknown.contains(&folded)
            || folded
                .match_indices('/')
                .any(|(i, _)| unknown.contains(&folded[..i]));
        if aliases.contains(&folded) || path_overlap {
            deferred.insert(d.path, "大小写别名或文件与目录重叠");
        } else if observation_missing {
            deferred.insert(d.path, "未能读取本机文件或目录，不视为已删除");
        } else if review_only(&d.path)
            && !prior.review_roots_v1
            && !upstream.files.contains_key(&d.path)
        {
            deferred.insert(d.path, "旧发行清单未覆盖此路径，无法确定来源，请手动核对");
        } else if review_only(&d.path) {
            if player(d.action) || unsafe_difference(d.action) {
                deferred.insert(
                    d.path,
                    "脚本与整合包数据仅比较，保留新版，请手动核对旧版改动",
                );
            }
        } else if core(&d.path) && hold_core.is_some() {
            continue;
        } else if unsafe_difference(d.action) {
            deferred.insert(d.path, "两侧均修改或缺少可验证的内容证据");
        } else if player(d.action) {
            if (component_change || prism) && d.action != FileAction::PlayerAdded {
                deferred.insert(d.path, "仅迁入独立新增资源，不覆盖或移除新版文件");
            } else {
                apply.push(d);
            }
        }
    }
    let deferred: Vec<_> = deferred
        .into_iter()
        .map(|(path, reason)| PackDeferredChange {
            path,
            reason: reason.into(),
        })
        .collect();
    drop((aliases, next_keys, unknown));
    // Only preview presents this list. Applying a confirmed merge must
    // recompute the strict decisions and token, but never uses the UI list.
    let changes = if binding.merge_token.is_none() {
        compare_read_only(&base, local, &projection.effective, cfg!(windows))
    } else {
        Vec::new()
    };
    let has_work = !apply.is_empty()
        || !projection.placements.is_empty()
        || !projection.retained.is_empty()
        // Carrying a deferred choice is meaningful even when a protected
        // pack cohort permits no writes. It is not permission to apply it.
        || !projection.choices.is_empty();
    let token = if !next.files.values().any(Option::is_none)
        && (has_work || deferred.is_empty() && hold_core.is_none())
    {
        let revision =
            ylmcl_storage::revision::read_head_with_digest(&source.game_dir(), source.id())
                .map_err(error)?
                .map(|(_, digest)| digest);
        // Prism's protected cohort is installed exactly as a clean trial. The
        // archive SHA already binds it; do not require its ZIP spellings to be
        // representable on the host (for example two case-only config paths).
        let writable_candidate: BTreeMap<_, _> = next
            .files
            .iter()
            .filter(|(p, _)| !prism || !core(p))
            .collect();
        let evidence = (
            &binding.instance_id,
            &binding.previous_source,
            &binding.candidate_sha1,
            &effective,
            &upstream,
            local,
            &next.components,
            writable_candidate,
            identities,
            revision,
        );
        let decision = (
            prior.choices(),
            &projection.choices,
            &projection.retained,
            &projection.placements,
            &apply,
            prism,
        );
        Some(reserve::evidence_digest(&(evidence, decision))?)
    } else {
        None
    };
    Ok(Coordinated {
        projection,
        changes,
        apply,
        deferred,
        token,
    })
}

fn is_prism(instance: &instances::LoadedInstance) -> bool {
    instance.document.source.adapter.as_deref() == Some(crate::source::PRISM_PACK_ADAPTER)
}

fn source_observation(
    instance: &instances::LoadedInstance,
    index: &reserve::Reserve,
) -> Result<(EnvironmentSnapshot, u64, usize), CommandError> {
    let root = instance.game_dir();
    let (generation, addon_paths) = crate::addons::claims(&root)?;
    let mut local = scan(&root)?;
    if !addon_paths.is_empty() {
        // The new pack gets its own base. Do not turn visible overlay
        // bytes (or a pinned local edit of an overlay) into author defaults.
        local
            .files
            .retain(|path, _| !addon_paths.contains(&path.to_lowercase()));
        let fallback;
        let effective = match &index.effective {
            Some(e) => Some(e),
            None => {
                fallback = reserve::as_baseline(index);
                fallback.as_ref()
            }
        };
        if let Some(effective) = effective {
            local.files.extend(
                effective
                    .files
                    .iter()
                    .filter(|(path, _)| addon_paths.contains(&path.to_lowercase()))
                    .map(|(path, hash)| (path.clone(), hash.clone())),
            );
        }
    }
    local.components = crate::environment::profile(instance).components;
    Ok((local, generation, addon_paths.len()))
}

fn addon_witness(token: Option<String>, generation: u64) -> Option<String> {
    token.map(|token| ylmcl_storage::sha1_hex(format!("{token}:{generation}").as_bytes()))
}

pub(super) fn preview(
    instance: &instances::LoadedInstance,
    index: &reserve::Reserve,
    next: &EnvironmentSnapshot,
    identities: &Identities,
    binding: &PackUpdateBinding,
    prism: bool,
) -> Result<MergePreview, CommandError> {
    let (local, addon_generation, addons) = source_observation(instance, index)?;
    let result = coordinate(
        instance,
        index,
        &local,
        next,
        identities,
        binding,
        prism || is_prism(instance),
    )?;
    let mut note = if !result.deferred.is_empty() {
        Some(format!(
            "{} 项留待核对；新实例保留这些位置的发行版本，原实例不变。",
            result.deferred.len()
        ))
    } else if result.token.is_none() && prism {
        Some("没有可单独迁入的新增资源；可独立试装，原实例不变。".into())
    } else {
        None
    };
    if result
        .projection
        .choices
        .values()
        .any(|choice| choice.deferred)
    {
        let message = note.get_or_insert_with(String::new);
        message.push_str(" 选择保留时，暂缓的 Mod 选择只记为待核对，不会改动新版文件。");
    }
    if addons != 0 {
        let message = note.get_or_insert_with(String::new);
        message.push_str(" 附加集合与本机散落改动分开处理；可单独选择继承哪些集合。");
    }
    Ok(MergePreview {
        changes: result.changes,
        deferred: result.deferred,
        token: addon_witness(result.token, addon_generation),
        note,
    })
}
pub(super) fn merge(
    service: &AppService,
    source: &instances::LoadedInstance,
    new_instance: &instances::LoadedInstance,
    binding: &PackUpdateBinding,
    expected: &str,
    next_index: &mut reserve::Reserve,
) -> Result<(), CommandError> {
    let scope = runtime::SessionScope::for_instance(source);
    let _guard = runtime::GameWriteGuard::acquire(
        &service.coordination,
        scope,
        runtime::BusyOwner::Config("pack-upgrade-copy".into()),
    )?;
    let prior =
        reserve::read_index(source)?.ok_or_else(|| error("旧版缺少内容基线，请先独立试装"))?;
    let root = source.game_dir();
    let target = new_instance.game_dir();
    if root.canonicalize().map_err(error)? == target.canonicalize().map_err(error)? {
        return Err(error("候选实例与来源共享实际游戏目录，不能迁入改动。"));
    }
    let (local, addon_generation, _) = source_observation(source, &prior)?;
    let next = reserve::as_baseline(next_index).ok_or_else(|| error("候选缺少发行清单"))?;
    let prism = is_prism(source) || is_prism(new_instance);
    let observed = scan(&target)?;
    let comparable = |p: &str| !prism || !core(p);
    if !observed
        .files
        .iter()
        .filter(|(p, _)| comparable(p))
        .eq(next.files.iter().filter(|(p, _)| comparable(p)))
    {
        return Err(error("候选的暂存文件与已校验清单不同，无法迁入。"));
    }
    let result = coordinate(
        source,
        &prior,
        &local,
        &next,
        &next_index.identities(),
        binding,
        prism,
    )?;
    if addon_witness(result.token, addon_generation).as_deref() != Some(expected) {
        return Err(error(
            "预览后原实例或候选材料已变化，请重新比较；原实例未改动。",
        ));
    }
    let mut effective = result.projection.effective;
    for (path, choice) in result.projection.placements {
        let active = reserve::checked(&target, &path)?;
        if choice == Choice::Disabled {
            let disabled = reserve::checked(&target, &format!("{path}.disabled"))?;
            if disabled.exists() {
                return Err(error("禁用位置已被占用"));
            }
            fs::rename(active, disabled).map_err(error)?;
        } else {
            fs::remove_file(active).map_err(error)?;
        }
    }
    for path in result.projection.retained {
        copy_from(&root, &target, &path, &local, false)?;
    }
    for change in result.apply {
        let to = reserve::checked(&target, &change.path)?;
        match change.action {
            FileAction::PlayerAdded | FileAction::PlayerChanged => {
                copy_from(
                    &root,
                    &target,
                    &change.path,
                    &local,
                    change.action == FileAction::PlayerChanged,
                )?;
                effective
                    .files
                    .insert(change.path.clone(), local.files[&change.path].clone());
            }
            FileAction::PlayerRemoved => {
                fs::remove_file(to).map_err(error)?;
                effective.files.remove(&change.path);
            }
            _ => unreachable!("the plan contains player actions only"),
        }
    }
    next_index.settle_upgrade(effective, result.projection.choices);
    Ok(())
}

fn copy_from(
    root: &Path,
    target: &Path,
    relative: &str,
    observed: &EnvironmentSnapshot,
    replace: bool,
) -> Result<(), CommandError> {
    let from = reserve::checked(root, relative)?;
    let to = reserve::checked(target, relative)?;
    let parent = to.parent().ok_or_else(|| error("无效的合并目标"))?;
    fs::create_dir_all(parent).map_err(error)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(error)?;
    std::io::copy(
        &mut fs::File::open(from).map_err(error)?,
        temp.as_file_mut(),
    )
    .map_err(error)?;
    if Some(sha1_file_blocking(temp.path()).map_err(error)?) != observed.files[relative] {
        return Err(error("复制期间玩家文件改变，请重新比较"));
    }
    temp.as_file().sync_all().map_err(error)?;
    if replace {
        ylmcl_storage::atomic::publish_replacing_file(temp, to).map_err(error)?;
    } else {
        ylmcl_storage::atomic::publish_new_file(temp, to).map_err(error)?;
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
