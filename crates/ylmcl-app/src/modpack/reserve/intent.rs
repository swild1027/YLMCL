//! D records explicit commands, not external filesystem mutations. The
//! existing pack index journals a pending choice before touching the JAR.
use super::{checked, error, publish_index, read_index, Reserve};
use crate::instances;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};
use ylmcl_contract::CommandError;
use ylmcl_core::environment::EnvironmentSnapshot;
use ylmcl_storage::sha1_file_blocking;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Choice {
    Keep,
    Disabled,
    Removed,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::modpack) struct Selection {
    action: Choice,
    sha1: String,
    project: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(in crate::modpack) deferred: bool,
}
pub(in crate::modpack) type Choices = BTreeMap<String, Selection>;
pub(in crate::modpack) type Identities = BTreeMap<String, String>;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Pending {
    path: String,
    before: Choice,
    after: Selection,
}

/// The official CDN's project slot is evidence; an arbitrary URL isn't.
pub(in crate::modpack) fn project(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("cdn.modrinth.com")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let mut parts = url.path_segments()?;
    if parts.next()? != "data" {
        return None;
    }
    let id = parts.next()?;
    if parts.next()? != "versions"
        || !parts.next().is_some_and(|v| !v.is_empty())
        || !parts.next().is_some_and(|v| !v.is_empty())
        || parts.next().is_some()
        || id.len() != 8
        || !id.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(format!("modrinth:{id}"))
}

fn fingerprint(root: &Path, path: &str) -> Result<Option<String>, CommandError> {
    let path = checked(root, path)?;
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => sha1_file_blocking(&path).map(Some).map_err(error),
        Ok(_) => Err(error("Mod 位置不是普通文件，不能确认状态。")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(error(e)),
    }
}

fn observe(root: &Path, path: &str, sha1: &str) -> Result<Option<Choice>, CommandError> {
    let active = fingerprint(root, path)?;
    let disabled = fingerprint(root, &format!("{path}.disabled"))?;
    Ok(match (active.as_deref(), disabled.as_deref()) {
        (Some(hash), None) if hash == sha1 => Some(Choice::Keep),
        (None, Some(hash)) if hash == sha1 => Some(Choice::Disabled),
        (None, None) => Some(Choice::Removed),
        _ => None,
    })
}

pub(super) fn observe_pending(
    instance: &instances::LoadedInstance,
    index: &mut Reserve,
) -> Result<(), CommandError> {
    let Some(pending) = index.pending.take() else {
        return Ok(());
    };
    if !ylmcl_core::pack_repair::eligible(&pending.path)
        || !(index
            .members
            .get(&pending.path)
            .is_some_and(|m| m.sha1 == pending.after.sha1)
            || index
                .choices
                .get(&pending.path)
                .is_some_and(|c| c.sha1 == pending.after.sha1))
    {
        return Err(error("Mod 意图回执与发行清单不一致。"));
    }
    match observe(&instance.game_dir(), &pending.path, &pending.after.sha1)? {
        Some(state) if state == pending.after.action => {
            let mut effective = index.effective().ok_or_else(|| error("缺少生效基线"))?;
            put(
                &mut effective,
                &pending.path,
                pending.after.sha1.clone(),
                state,
            );
            index.effective = Some(effective);
            index.choices.insert(pending.path, pending.after);
        }
        Some(state) if state == pending.before => {}
        _ => return Err(error("上次 Mod 操作后的磁盘状态无法确认；请检查对应文件。")),
    }
    Ok(())
}

pub(crate) struct Change {
    instance: Option<instances::LoadedInstance>,
}
impl Change {
    pub(crate) fn settle(mut self) -> Result<(), CommandError> {
        settle(&self.instance.take().expect("pending choice owns instance"))
    }
}
fn settle(instance: &instances::LoadedInstance) -> Result<(), CommandError> {
    let index = read_index(instance)?.ok_or_else(|| error("Mod 意图回执消失"))?;
    publish_index(instance, &index)
}
impl Drop for Change {
    fn drop(&mut self) {
        if let Some(instance) = &self.instance {
            if let Err(error) = settle(instance) {
                ylmcl_storage::diagnostic!("Mod choice left pending: {}", error.message);
            }
        }
    }
}

pub(crate) fn prepare(
    data: &Path,
    id: &str,
    root: &Path,
    path: &str,
    after: Choice,
) -> Result<Option<Change>, CommandError> {
    if !path.starts_with("mods/") || !ylmcl_core::pack_repair::eligible(path) {
        return Ok(None);
    }
    let instance = instances::load(data, id)?;
    let Some(mut index) = read_index(&instance)? else {
        return Ok(None);
    };
    let prior = index
        .members
        .get(path)
        .map(|m| {
            (
                m.sha1.clone(),
                m.identity
                    .clone()
                    .or_else(|| m.public_url.as_deref().and_then(project)),
            )
        })
        .or_else(|| {
            index
                .choices
                .get(path)
                .map(|selection| (selection.sha1.clone(), selection.project.clone()))
        });
    let Some((sha1, project)) = prior else {
        return Ok(None);
    };
    let project = project.filter(|id| {
        index
            .identities()
            .values()
            .filter(|candidate| *candidate == id)
            .count()
            <= 1
    });
    if index.base_components.is_none()
        || fs::canonicalize(instance.game_dir()).map_err(error)?
            != fs::canonicalize(root).map_err(error)?
    {
        return Ok(None);
    }
    let Some(before) = observe(root, path, &sha1)? else {
        // The selected bytes do not prove this is the pack's member.
        return Ok(None);
    };
    if before == Choice::Removed {
        return Ok(None);
    }
    index.pending = Some(Pending {
        path: path.into(),
        before,
        after: Selection {
            action: after,
            sha1,
            project,
            deferred: false,
        },
    });
    publish_index(&instance, &index)?;
    Ok(Some(Change {
        instance: Some(instance),
    }))
}

fn put(snapshot: &mut EnvironmentSnapshot, path: &str, hash: String, choice: Choice) {
    snapshot.files.remove(path);
    let disabled = format!("{path}.disabled");
    snapshot.files.remove(&disabled);
    match choice {
        Choice::Keep => {
            snapshot.files.insert(path.into(), Some(hash));
        }
        Choice::Disabled => {
            snapshot.files.insert(disabled, Some(hash));
        }
        Choice::Removed => {}
    }
}

pub(in crate::modpack) struct Projection {
    pub effective: EnvironmentSnapshot,
    pub choices: Choices,
    pub retained: Vec<String>,
    pub placements: Vec<(String, Choice)>,
}

pub(in crate::modpack) fn project_choices(
    upstream: &EnvironmentSnapshot,
    observed: &EnvironmentSnapshot,
    next: &EnvironmentSnapshot,
    identities: &Identities,
    choices: &Choices,
) -> Result<Projection, CommandError> {
    let mut effective = next.clone();
    let mut carried = Choices::new();
    let mut retained = Vec::new();
    let mut placements = Vec::new();
    for (previous, choice) in choices {
        let same = next.files.get(previous);
        let matching: Vec<_> = identities
            .iter()
            .filter_map(|(path, id)| (choice.project.as_ref() == Some(id)).then_some(path))
            .collect();
        let unknown = || {
            error(format!(
                "不能确认 {previous} 的新版身份；请独立试装，不自动迁移玩家选择。"
            ))
        };
        let target = match matching.as_slice() {
            [path] if same.is_none() || *path == previous => Some(*path),
            [] if same.and_then(Option::as_ref) == Some(&choice.sha1)
                && !identities.contains_key(previous) =>
            {
                Some(previous)
            }
            [] if same.is_none() => None,
            _ => return Err(unknown()),
        };
        let (key, updated) = if let Some(target) = target {
            let hash = next
                .files
                .get(target)
                .and_then(Option::as_ref)
                .ok_or_else(unknown)?;
            if next.files.contains_key(&format!("{target}.disabled")) {
                return Err(unknown());
            }
            put(&mut effective, target, hash.clone(), choice.action);
            if choice.action != Choice::Keep {
                placements.push((target.clone(), choice.action));
            }
            (
                target.clone(),
                Selection {
                    sha1: hash.clone(),
                    deferred: false,
                    ..choice.clone()
                },
            )
        } else {
            // Retain the tombstone even when this edition doesn't ship the member.
            // Same bytes at a new path are not proof of a logical rename.
            if next.files.iter().any(|(path, hash)| {
                !upstream.files.contains_key(path)
                    && (hash.as_ref() == Some(&choice.sha1)
                        || choice.project.is_none()
                            && path.starts_with("mods/")
                            && !identities.contains_key(path))
            }) {
                return Err(unknown());
            }
            if choice.action == Choice::Keep
                && observed.files.get(previous).and_then(Option::as_ref) == Some(&choice.sha1)
            {
                put(&mut effective, previous, choice.sha1.clone(), Choice::Keep);
                retained.push(previous.clone());
            }
            (previous.clone(), choice.clone())
        };
        if carried.insert(key, updated).is_some() {
            return Err(unknown());
        }
    }
    Ok(Projection {
        effective,
        choices: carried,
        retained,
        placements,
    })
}

pub(super) fn suppresses(index: &Reserve, path: &str) -> bool {
    index
        .choices
        .get(path)
        .is_some_and(|choice| !choice.deferred && choice.action != Choice::Keep)
}

pub(super) fn validate(index: &Reserve) -> Result<(), CommandError> {
    if index.choices.iter().any(|(path, choice)| {
        !path.starts_with("mods/")
            || !ylmcl_core::pack_repair::eligible(path)
            || !super::valid_hash(&choice.sha1)
    }) || index.effective.as_ref().is_some_and(|snapshot| {
        snapshot.files.iter().any(|(path, sha)| {
            !super::super::upgrade::tracked(path)
                || !sha.as_ref().is_some_and(|hash| super::valid_hash(hash))
        })
    }) {
        return Err(error("实例的生效清单或玩家意图包含无效记录。"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(path: &str, hash: &str) -> EnvironmentSnapshot {
        EnvironmentSnapshot {
            files: BTreeMap::from([(path.into(), Some(hash.into()))]),
            ..Default::default()
        }
    }

    #[test]
    fn only_unique_platform_identity_rebinds_a_choice_to_a_renamed_mod() {
        let old = snapshot("mods/old.jar", "v1");
        let new = snapshot("mods/new.jar", "v2");
        let project_id =
            project("https://cdn.modrinth.com/data/Example1/versions/Abc/file.jar").unwrap();
        assert!(project(
            "https://cdn.modrinth.com.example.org/data/Example1/versions/Abc/file.jar"
        )
        .is_none());
        let mut evidence = Identities::from([("mods/new.jar".into(), project_id.clone())]);
        let choices = Choices::from([(
            "mods/old.jar".into(),
            Selection {
                action: Choice::Disabled,
                sha1: "v1".into(),
                project: Some(project_id.clone()),
                deferred: false,
            },
        )]);
        let moved = project_choices(&old, &old, &new, &evidence, &choices).unwrap();
        assert_eq!(
            moved.effective.files,
            BTreeMap::from([("mods/new.jar.disabled".into(), Some("v2".into()))])
        );
        assert!(moved.choices.contains_key("mods/new.jar"));
        evidence.insert("mods/another.jar".into(), project_id);
        assert!(project_choices(&old, &old, &new, &evidence, &choices).is_err());

        let no_origin = Choices::from([(
            "mods/old.jar".into(),
            Selection {
                action: Choice::Removed,
                sha1: "v1".into(),
                project: None,
                deferred: false,
            },
        )]);
        assert!(project_choices(
            &old,
            &old,
            &snapshot("mods/new.jar", "v1"),
            &Identities::new(),
            &no_origin
        )
        .is_err());
        assert!(project_choices(
            &old,
            &old,
            &snapshot("mods/old.jar", "unrelated"),
            &Identities::new(),
            &no_origin
        )
        .is_err());
    }
}
