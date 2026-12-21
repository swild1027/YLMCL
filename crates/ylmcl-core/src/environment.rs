//! Immutable facts for a single observation. Only collect the projection the operation needs:
//! "unknown digest" is not absence. Never put account secrets or canonical host paths in this value.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentSnapshot {
    pub components: Vec<(String, String)>,
    pub files: BTreeMap<String, Option<String>>,
}

/// Built-in IDs are provided by the selected platform, not removable JARs.
/// An unrecognised server kind must not satisfy an arbitrary Mod dependency.
pub fn platform_mod_ids<'a>(components: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    let mut ids = BTreeSet::from(["java".to_owned(), "minecraft".to_owned()]);
    ids.extend(
        components
            .into_iter()
            .filter_map(|id| match id {
                "fabric" => Some("fabricloader"),
                "quilt" => Some("quilt_loader"),
                "forge" => Some("forge"),
                "neoforge" => Some("neoforge"),
                _ => None,
            })
            .map(str::to_owned),
    );
    ids
}

impl EnvironmentSnapshot {
    pub fn differences(base: &Self, local: &Self, candidate: &Self) -> Vec<FileDifference> {
        // All three snapshots already have ordered keys. Merge the cursors
        // directly and only allocate a path for a reported difference.
        let mut sides = [
            base.files.iter().peekable(),
            local.files.iter().peekable(),
            candidate.files.iter().peekable(),
        ];
        let mut output = Vec::new();
        while let Some(path) = sides
            .iter_mut()
            .filter_map(|side| side.peek().map(|&(key, _)| key))
            .min()
        {
            let [old, here, next] = sides.each_mut().map(|side| {
                side.next_if(|&(key, _)| key == path)
                    .map(|(_, digest)| digest)
            });
            if let Some(action) = FileAction::between(old, here, next) {
                output.push(FileDifference {
                    path: path.clone(),
                    action,
                });
            }
        }
        output
    }
}

impl FileAction {
    /// Outer None is absent. A present entry with no digest is unknown,
    /// even when two or all three sides cannot be read.
    pub fn between(
        old: Option<&Option<String>>,
        here: Option<&Option<String>>,
        next: Option<&Option<String>>,
    ) -> Option<Self> {
        if [old, here, next].contains(&Some(&None)) {
            return Some(Self::Unknown);
        }
        if here == next {
            return None;
        }
        Some(if old == here {
            if next.is_none() {
                Self::AuthorRemoved
            } else if old.is_none() {
                Self::AuthorAdded
            } else {
                Self::AuthorChanged
            }
        } else if old == next {
            if here.is_none() {
                Self::PlayerRemoved
            } else if old.is_none() {
                Self::PlayerAdded
            } else {
                Self::PlayerChanged
            }
        } else {
            Self::Conflict
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileAction {
    AuthorChanged,
    AuthorRemoved,
    AuthorAdded,
    PlayerChanged,
    PlayerRemoved,
    PlayerAdded,
    Conflict,
    Unknown,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDifference {
    pub path: String,
    pub action: FileAction,
}

/// Edges point from a logical file to the files it requires. A trial retains the closure, never just half the filenames.
pub fn dependency_closure(
    graph: &BTreeMap<String, BTreeSet<String>>,
    seeds: &[String],
) -> BTreeSet<String> {
    let mut keep = BTreeSet::new();
    let mut todo = seeds.to_vec();
    while let Some(key) = todo.pop() {
        if keep.insert(key.clone()) {
            if let Some(deps) = graph.get(&key) {
                todo.extend(deps.iter().cloned());
            }
        }
    }
    keep
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DependencyUnit {
    pub key: String,
    pub provides: Vec<String>,
    pub requires: Option<Vec<String>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrialGroup {
    pub seeds: Vec<String>,
    pub active: Vec<String>,
    pub disabled: Vec<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GroupPlan {
    pub groups: Vec<TrialGroup>,
    pub unresolved: Vec<String>,
}

/// All candidates are from the same stopped/observed environment. Missing evidence
/// blocks an automated group; it must not turn a missing prerequisite into a crash suspect.
pub fn plan_groups(
    units: &[DependencyUnit],
    candidates: &[String],
    platform: &BTreeSet<String>,
) -> GroupPlan {
    let mut plan = GroupPlan::default();
    let mut provides = BTreeMap::new();
    let mut all = BTreeSet::new();
    for u in units {
        all.insert(u.key.clone());
        for id in &u.provides {
            let id = id.to_lowercase();
            if provides
                .insert(id.clone(), &u.key)
                .is_some_and(|prior| prior != &u.key)
            {
                plan.unresolved.push(format!("重复声明：{id}"));
            }
        }
    }
    let mut graph = BTreeMap::new();
    for u in units {
        let mut edges = BTreeSet::new();
        if let Some(deps) = &u.requires {
            for id in deps {
                let id = id.to_lowercase();
                if let Some(key) = provides.get(&id) {
                    edges.insert((*key).clone());
                } else if !platform.contains(&id) {
                    plan.unresolved.push(format!("{} 缺少前置：{id}", u.key));
                }
            }
        } else {
            plan.unresolved.push(format!("{} 的依赖声明不完整", u.key));
        }
        graph.insert(u.key.clone(), edges);
    }
    let seeds: BTreeSet<_> = if candidates.is_empty() {
        all.clone()
    } else {
        candidates.iter().cloned().collect()
    };
    if !seeds.is_subset(&all) {
        plan.unresolved.push("候选已不在本次环境中".into());
    }
    if !plan.unresolved.is_empty() || seeds.is_empty() {
        return plan;
    }
    let ordered: Vec<_> = seeds.into_iter().collect();
    let (a, b) = ordered.split_at(ordered.len().div_ceil(2));
    for half in [a, b] {
        if half.is_empty() {
            continue;
        }
        let active = dependency_closure(&graph, half);
        let disabled = all.difference(&active).cloned().collect();
        plan.groups.push(TrialGroup {
            seeds: half.to_vec(),
            active: active.into_iter().collect(),
            disabled,
        });
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_platforms_provide_builtin_mod_ids() {
        let ids = platform_mod_ids(["quilt", "unknown"]);
        assert!(ids.contains("quilt_loader") && ids.contains("minecraft"));
        assert!(!ids.contains("unknown") && !ids.contains("quilt"));
    }
    fn snap(files: &[(&str, &str)]) -> EnvironmentSnapshot {
        EnvironmentSnapshot {
            files: files
                .iter()
                .map(|(k, v)| (k.to_string(), Some(v.to_string())))
                .collect(),
            ..Default::default()
        }
    }
    #[test]
    fn three_way_separates_local_changes_deletion_and_conflict() {
        let base = snap(&[("a", "0"), ("b", "0"), ("c", "0"), ("d", "0")]);
        let mut local = snap(&[("a", "0"), ("b", "1"), ("c", "1"), ("mine", "2")]);
        local.files.insert("unread".into(), None);
        let candidate = snap(&[("a", "1"), ("b", "0"), ("c", "2"), ("d", "0"), ("new", "3")]);
        let changes: Vec<_> = EnvironmentSnapshot::differences(&base, &local, &candidate)
            .into_iter()
            .map(|v| (v.path, v.action))
            .collect();
        use FileAction::*;
        assert_eq!(
            changes,
            [
                ("a", AuthorChanged),
                ("b", PlayerChanged),
                ("c", Conflict),
                ("d", PlayerRemoved),
                ("mine", PlayerAdded),
                ("new", AuthorAdded),
                ("unread", Unknown)
            ]
            .map(|(k, a)| (k.to_string(), a))
        );
    }
    #[test]
    fn merge_keeps_sorted_results_and_unknown_entries_on_any_side() {
        let mut base = snap(&[("b", "old"), ("d", "release")]);
        let mut local = snap(&[("a", "mine"), ("b", "old")]);
        let mut next = snap(&[("b", "new"), ("c", "new"), ("d", "release")]);
        base.files.insert("e".into(), None);
        local.files.insert("f".into(), None);
        next.files.insert("g".into(), None);
        use FileAction::*;
        assert_eq!(
            EnvironmentSnapshot::differences(&base, &local, &next)
                .into_iter()
                .map(|row| (row.path, row.action))
                .collect::<Vec<_>>(),
            [
                ("a", PlayerAdded),
                ("b", AuthorChanged),
                ("c", AuthorAdded),
                ("d", PlayerRemoved),
                ("e", Unknown),
                ("f", Unknown),
                ("g", Unknown)
            ]
            .map(|(p, a)| (p.to_string(), a))
        );
    }

    #[test]
    fn trial_closure_handles_shared_dependencies_and_cycles() {
        let graph = BTreeMap::from([
            ("a".into(), BTreeSet::from(["api".into()])),
            ("api".into(), BTreeSet::from(["a".into()])),
            ("b".into(), BTreeSet::from(["api".into()])),
        ]);
        assert_eq!(
            dependency_closure(&graph, &["a".into()]),
            BTreeSet::from(["a".into(), "api".into()])
        );
    }
}
