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

/// Single-entry journals keep their old representation. Older readers reject
/// rather than silently ignore an interrupted multi-entry mutation.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum PendingChanges {
    One(Pending),
    Many(Vec<Pending>),
}

impl PendingChanges {
    fn entries(self) -> Vec<Pending> {
        match self {
            Self::One(entry) => vec![entry],
            Self::Many(entries) => entries,
        }
    }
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
    let root = instance.game_dir();
    reconcile_pending(index, |path, sha| observe(&root, path, sha))
}

fn reconcile_pending(
    index: &mut Reserve,
    mut inspect: impl FnMut(&str, &str) -> Result<Option<Choice>, CommandError>,
) -> Result<(), CommandError> {
    let Some(pending) = index.pending.take() else {
        return Ok(());
    };
    let mut effective = index.effective.take();
    for pending in pending.entries() {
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
        match inspect(&pending.path, &pending.after.sha1)? {
            Some(state) if state == pending.after.action => {
                if effective.is_none() {
                    effective = super::as_baseline(index);
                }
                put(
                    effective.as_mut().ok_or_else(|| error("缺少生效基线"))?,
                    &pending.path,
                    pending.after.sha1.clone(),
                    state,
                );
                index.choices.insert(pending.path, pending.after);
            }
            Some(state) if state == pending.before => {}
            _ => return Err(error("上次 Mod 操作后的磁盘状态无法确认；请检查对应文件。")),
        }
    }
    index.effective = effective;
    Ok(())
}

/// One owned copy of the pack declaration for a homogeneous Mod batch.
/// Journal once before renames, then reconcile actual outcomes once. The
/// normal readers already know how to recover this journal after interruption.
pub(crate) struct BatchChoices<'a> {
    instance: &'a instances::LoadedInstance,
    index: Reserve,
    project_counts: BTreeMap<String, usize>,
    prepared: Vec<Pending>,
}

fn prior(index: &Reserve, path: &str) -> Option<(String, Option<String>)> {
    index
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
                .map(|c| (c.sha1.clone(), c.project.clone()))
        })
}

impl<'a> BatchChoices<'a> {
    pub(crate) fn open(
        instance: &'a instances::LoadedInstance,
        root: &Path,
    ) -> Result<Option<Self>, CommandError> {
        let Some(index) = read_index(instance)? else {
            return Ok(None);
        };
        if index.base_components.is_none()
            || fs::canonicalize(instance.game_dir()).map_err(error)?
                != fs::canonicalize(root).map_err(error)?
        {
            return Ok(None);
        }
        let mut project_counts = BTreeMap::new();
        for identity in index.identities().into_values() {
            *project_counts.entry(identity).or_default() += 1;
        }
        Ok(Some(Self {
            instance,
            index,
            project_counts,
            prepared: Vec::new(),
        }))
    }

    pub(crate) fn note(
        &mut self,
        path: &str,
        before: Choice,
        after: Choice,
        read_sha1: impl FnOnce() -> Result<Option<String>, CommandError>,
    ) -> Result<(), CommandError> {
        if !path.starts_with("mods/") || !ylmcl_core::pack_repair::eligible(path) {
            return Ok(());
        }
        let Some((sha1, project)) = prior(&self.index, path) else {
            return Ok(());
        };
        if read_sha1()?.as_deref() != Some(sha1.as_str()) {
            // A legitimate personal replacement is not an issued pack member.
            return Ok(());
        }
        let project = project.filter(|id| self.project_counts.get(id).copied().unwrap_or(0) <= 1);
        self.prepared.push(Pending {
            path: path.into(),
            before,
            after: Selection {
                action: after,
                sha1,
                project,
                deferred: false,
            },
        });
        Ok(())
    }

    pub(crate) fn journal(&mut self) -> Result<(), CommandError> {
        if self.prepared.is_empty() {
            return Ok(());
        }
        let mut records = std::mem::take(&mut self.prepared);
        self.index.pending = Some(if records.len() == 1 {
            PendingChanges::One(records.pop().expect("first choice"))
        } else {
            PendingChanges::Many(records)
        });
        publish_index(self.instance, &self.index)
    }

    pub(crate) fn settle(
        mut self,
        inspect: impl FnMut(&str, &str) -> Result<Option<Choice>, CommandError>,
    ) -> Result<(), CommandError> {
        if self.index.pending.is_none() {
            return Ok(());
        }
        reconcile_pending(&mut self.index, inspect)?;
        publish_index(self.instance, &self.index)
    }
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
    prepare_change(data, id, root, path, after, None)
}
pub(crate) fn reinstall(
    data: &Path,
    id: &str,
    root: &Path,
    path: &str,
    staged: &Path,
) -> Result<Option<Change>, CommandError> {
    prepare_change(data, id, root, path, Choice::Keep, Some(staged))
}
fn prepare_change(
    data: &Path,
    id: &str,
    root: &Path,
    path: &str,
    after: Choice,
    reinstall: Option<&Path>,
) -> Result<Option<Change>, CommandError> {
    if !path.starts_with("mods/") || !ylmcl_core::pack_repair::eligible(path) {
        return Ok(None);
    }
    let instance = instances::load(data, id)?;
    let Some(mut index) = read_index(&instance)? else {
        return Ok(None);
    };
    let Some((sha1, project)) = prior(&index, path) else {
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
    if let Some(file) = reinstall {
        if before != Choice::Removed
            || !index
                .choices
                .get(path)
                .is_some_and(|c| c.action == Choice::Removed && c.sha1 == sha1)
            || ylmcl_storage::sha1_file_blocking(file).map_err(error)? != sha1
        {
            return Ok(None);
        }
    } else if before == Choice::Removed {
        return Ok(None);
    }
    index.pending = Some(PendingChanges::One(Pending {
        path: path.into(),
        before,
        after: Selection {
            action: after,
            sha1,
            project,
            deferred: false,
        },
    }));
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
    // One project can have several artifacts. Duplicates are evidence of
    // ambiguity, not permission to choose an arbitrary path.
    let mut by_project = std::collections::HashMap::new();
    if choices.values().any(|c| c.project.is_some()) {
        for (path, project) in identities {
            by_project
                .entry(project)
                .and_modify(|entry| *entry = None)
                .or_insert(Some(path));
        }
    }
    let additions = std::cell::OnceCell::new();
    let mut effective = next.clone();
    let mut carried = Choices::new();
    let mut retained = Vec::new();
    let mut placements = Vec::new();
    for (previous, choice) in choices {
        if choice.action == Choice::Removed
            && (observed.files.contains_key(previous)
                || observed.files.contains_key(&format!("{previous}.disabled")))
        {
            return Err(error(format!("{previous} 在删除后重新出现，需手动核对")));
        }
        let same = next.files.get(previous);
        let matching = choice.project.as_ref().and_then(|key| by_project.get(key));
        let unknown = || {
            error(format!(
                "不能确认 {previous} 的新版身份；请独立试装，不自动迁移玩家选择。"
            ))
        };
        let target = match matching {
            Some(Some(path)) if same.is_none() || *path == previous => Some(*path),
            None if same.and_then(Option::as_ref) == Some(&choice.sha1)
                && !identities.contains_key(previous) =>
            {
                Some(previous)
            }
            None if same.is_none() => None,
            _ => return Err(unknown()),
        };
        let (key, updated) = if let Some(target) = target {
            // Project identity alone cannot turn a config, world or another
            // resource kind into an eligible destination for a Mod command.
            if !target.starts_with("mods/") || !ylmcl_core::pack_repair::eligible(target) {
                return Err(unknown());
            }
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
            let (hashes, unbound) = additions.get_or_init(|| {
                let mut hashes = std::collections::HashSet::new();
                let mut unbound = false;
                for (path, hash) in &next.files {
                    if !upstream.files.contains_key(path) {
                        hashes.extend(hash.as_ref());
                        unbound |= path.starts_with("mods/") && !identities.contains_key(path);
                    }
                }
                (hashes, unbound)
            });
            if hashes.contains(&choice.sha1) || choice.project.is_none() && *unbound {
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

    #[test]
    fn a_pending_batch_recovers_only_the_renames_that_reached_disk() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        fs::create_dir_all(game.join("mods")).unwrap();
        let a = ylmcl_storage::sha1_hex(b"first");
        let b = ylmcl_storage::sha1_hex(b"second");
        let record = |path: &str, sha: &str| {
            serde_json::json!({
                "path":path, "before":"keep",
                "after":{"action":"disabled","sha1":sha}
            })
        };
        let mut index: Reserve = serde_json::from_value(serde_json::json!({
            "base_components":[], "owner":"pack-fixture", "source_sha1":a,
            "retained":false, "bytes":0, "components":0,
            "members":{
                "mods/a.jar":{"sha1":a,"size":5,"archive_entry":null},
                "mods/b.jar":{"sha1":b,"size":6,"archive_entry":null},
            },
            "pending":[record("mods/a.jar",&a),record("mods/b.jar",&b)]
        }))
        .unwrap();
        fs::write(game.join("mods/a.jar.disabled"), b"first").unwrap();
        fs::write(game.join("mods/b.jar"), b"second").unwrap();
        reconcile_pending(&mut index, |path, sha| observe(game, path, sha)).unwrap();
        assert!(index.pending.is_none());
        assert!(index.choices.contains_key("mods/a.jar"));
        assert!(!index.choices.contains_key("mods/b.jar"));
        let effective = index.effective.as_ref().unwrap();
        assert!(effective.files.contains_key("mods/a.jar.disabled"));
        assert!(effective.files.contains_key("mods/b.jar"));
    }

    fn snapshot(path: &str, hash: &str) -> EnvironmentSnapshot {
        EnvironmentSnapshot {
            files: BTreeMap::from([(path.into(), Some(hash.into()))]),
            ..Default::default()
        }
    }

    #[test]
    fn mod_choice_cannot_move_to_configuration_or_another_resource_kind() {
        let old = snapshot("mods/old.jar", "v1");
        let choices = Choices::from([(
            "mods/old.jar".into(),
            Selection {
                action: Choice::Disabled,
                sha1: "v1".into(),
                project: Some("modrinth:Example1".into()),
                deferred: false,
            },
        )]);
        for target in [
            "config/new.cfg",
            "saves/test/level.dat",
            "resourcepacks/theme.zip",
            "mods/index.json",
        ] {
            let files = snapshot(target, "v2");
            let evidence = Identities::from([(target.into(), "modrinth:Example1".into())]);
            assert!(
                project_choices(&old, &old, &files, &evidence, &choices).is_err(),
                "{target}"
            );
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
