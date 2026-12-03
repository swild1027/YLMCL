use crate::AppService;
use std::collections::{BTreeMap, BTreeSet};
use ylmcl_contract::{
    ChecklistComparison, ChecklistMod, CommandError, ModMetadataSource, PlayChecklist,
};

pub const CHECKLIST_BYTES: usize = 2 * 1024 * 1024;
const MAX_MODS: usize = 10000;

fn token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
}
fn safe_version(value: Option<&str>) -> Option<String> {
    value.filter(|s| token(s)).map(str::to_owned)
}
fn loader(id: &str) -> bool {
    matches!(id, "fabric" | "quilt" | "forge" | "neoforge")
}
fn parse(text: &str) -> Result<PlayChecklist, CommandError> {
    if text.len() > CHECKLIST_BYTES {
        return Err(CommandError::invalid_argument("清单超过 2 MiB。"));
    }
    let list: PlayChecklist = serde_json::from_str(text).map_err(|_| {
        CommandError::invalid_argument("无法读取这份清单，请选择 YLMCL 导出的对单文件。")
    })?;
    if list.format != 1 {
        return Err(CommandError::invalid_argument(
            "这份清单的格式版本暂不支持。",
        ));
    }
    if list.declared_vanilla && (!list.loaders.is_empty() || list.unknown_components != 0) {
        return Err(CommandError::invalid_argument(
            "清单同时声明了原版与其他组件。",
        ));
    }
    if list.mods.len() > MAX_MODS
        || list.game.as_deref().is_some_and(|s| !token(s))
        || list
            .loaders
            .iter()
            .any(|(key, v)| !loader(key) || !token(v))
        || list.mods.iter().any(|m| {
            !token(&m.id)
                || m.version.as_deref().is_some_and(|s| !token(s))
                || m.sha1
                    .as_deref()
                    .is_some_and(|s| s.len() != 40 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
                || m.provided_ids
                    .as_ref()
                    .is_some_and(|ids| ids.len() > 1024 || ids.iter().any(|id| !token(id)))
                || m.source == ModMetadataSource::FileName
                || (m.client_only && m.source != ModMetadataSource::FabricModJson)
        })
    {
        return Err(CommandError::invalid_argument(
            "清单中有无法核对的字段或条目过多。",
        ));
    }
    Ok(list)
}
pub(crate) fn server_comparison(
    local: &str,
    friend: &str,
    requirements: &[ylmcl_contract::player::ServerRule],
) -> Result<ylmcl_contract::player::MultiplayerReport, CommandError> {
    compare_declarations(local, Some(friend), requirements)
}

pub(crate) fn compare_declarations(
    local: &str,
    friend: Option<&str>,
    requirements: &[ylmcl_contract::player::ServerRule],
) -> Result<ylmcl_contract::player::MultiplayerReport, CommandError> {
    use ylmcl_contract::player::MultiplayerReport;
    ylmcl_contract::player::ServerRule::validate_all(requirements)?;
    let local = parse(local)?;
    let compared = if let Some(friend) = friend {
        let mut peer_view = local.clone();
        let mut friend = parse(friend)?;
        let declared: BTreeSet<&str> = requirements.iter().map(|r| r.mod_id.as_str()).collect();
        peer_view.mods.retain(|m| !declared.contains(m.id.as_str()));
        friend.mods.retain(|m| !declared.contains(m.id.as_str()));
        AppService::compare_snapshots(peer_view, friend)?
    } else {
        ChecklistComparison::default()
    };
    let mods = index(&local.mods);
    let secondary: BTreeSet<&str> = local
        .mods
        .iter()
        .flat_map(|m| m.provided_ids.iter().flatten().map(String::as_str))
        .collect();
    let complete = local.unknown_files == 0 && local.mods.iter().all(|m| m.provided_ids.is_some());
    let mut result = MultiplayerReport {
        evidence: vec![],
        required_changes: vec![],
        retained_client_only: compared.client_only,
        unknown: compared.unknown,
        declarations_satisfied: vec![],
    };
    result.unknown.extend(
        compared
            .differences
            .into_iter()
            .map(|s| format!("{s} 玩家之间的差异本身不是服务器要求。")),
    );
    for rule in requirements {
        let id = &rule.mod_id;
        let prior = (
            result.required_changes.len(),
            result.declarations_satisfied.len(),
        );
        match mods.get(id.as_str()) {
            None if secondary.contains(id.as_str()) => {
                if rule.version.is_none() && rule.sha1.is_none() {
                    result.declarations_satisfied.push(id.clone());
                } else {
                    result.unknown.push(format!(
                        "{id} 由其他 JAR 提供，没有它自己的版本或文件摘要。"
                    ));
                }
            }
            None if complete => result
                .required_changes
                .push(format!("按服主声明需要 {id}；本机清单中未识别到。")),
            None | Some(None) => result
                .unknown
                .push(format!("{id} 的身份或本机清单不完整。")),
            Some(Some(m)) => {
                let checks = [
                    rule.version
                        .as_ref()
                        .map(|v| m.version.as_ref().map(|found| found == v)),
                    rule.sha1
                        .as_ref()
                        .map(|v| m.sha1.as_ref().map(|found| found.eq_ignore_ascii_case(v))),
                ];
                if checks.contains(&Some(Some(false))) {
                    result
                        .required_changes
                        .push(format!("{id} 不符合服主声明的版本或摘要。"));
                } else if checks.contains(&Some(None)) {
                    result.unknown.push(format!("{id} 缺少核对依据。"));
                } else {
                    result.declarations_satisfied.push(id.clone());
                }
            }
        }
        let status = if result.required_changes.len() != prior.0 {
            "change_required"
        } else if result.declarations_satisfied.len() != prior.1 {
            "satisfied"
        } else {
            "unknown"
        };
        result
            .evidence
            .push(ylmcl_contract::player::ServerDecision {
                mod_id: id.clone(),
                status: status.into(),
                expected_version: rule.version.clone(),
                expected_sha1: rule.sha1.clone(),
            });
    }
    Ok(result)
}

/// A nested JAR with no independently readable manifest is not evidence of absence.
fn provided_ids(row: &ylmcl_contract::LocalModRow) -> Option<Vec<String>> {
    let mut ids: BTreeSet<String> = row
        .metadata
        .contained_mods
        .iter()
        .filter(|id| token(id))
        .cloned()
        .collect();
    let mut jar = ylmcl_orchestrator::zip::PackArchive::open(&row.disk_path).ok()?;
    match row.metadata.source {
        ModMetadataSource::FabricModJson => {
            let json: serde_json::Value =
                serde_json::from_slice(&jar.read("fabric.mod.json", 1 << 20).ok()?).ok()?;
            let add = |v: &serde_json::Value, ids: &mut BTreeSet<String>| {
                if let Some(items) = v["provides"].as_array() {
                    for id in items.iter().filter_map(|s| s.as_str()).filter(|s| token(s)) {
                        ids.insert(id.into());
                    }
                }
            };
            add(&json, &mut ids);
            let mut budget = 16 << 20;
            for nested in json["jars"].as_array().into_iter().flatten() {
                let Some(path) = nested["file"].as_str() else {
                    continue;
                };
                let bytes = jar.read(path, budget).ok()?;
                budget -= bytes.len();
                let meta =
                    ylmcl_orchestrator::zip::read_zip_entry(&bytes, "fabric.mod.json", 1 << 20)
                        .ok()?;
                let v: serde_json::Value = serde_json::from_slice(&meta).ok()?;
                if v["jars"].as_array().is_some_and(|j| !j.is_empty()) {
                    return None;
                }
                let id = v["id"].as_str().filter(|s| token(s))?;
                ids.insert(id.into());
                add(&v, &mut ids);
            }
        }
        ModMetadataSource::ModsToml
            if jar
                .names()
                .any(|name| name == "META-INF/jarjar/metadata.json") =>
        {
            return None
        }
        ModMetadataSource::QuiltModJson => {
            let v: serde_json::Value =
                serde_json::from_slice(&jar.read("quilt.mod.json", 1 << 20).ok()?).ok()?;
            if v["quilt_loader"]["jars"]
                .as_array()
                .is_some_and(|j| !j.is_empty())
            {
                return None;
            }
            for entry in v["quilt_loader"]["provides"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let id = entry
                    .as_str()
                    .or_else(|| entry["id"].as_str())
                    .filter(|s| token(s))?;
                ids.insert(id.into());
            }
        }
        _ => {}
    }
    ids.retain(|id| !row.metadata.mod_ids.contains(id));
    Some(ids.into_iter().collect())
}

fn index(rows: &[ChecklistMod]) -> BTreeMap<&str, Option<&ChecklistMod>> {
    let mut map = BTreeMap::new();
    for row in rows {
        map.entry(row.id.as_str())
            .and_modify(|value| *value = None)
            .or_insert(Some(row));
    }
    map
}

impl AppService {
    pub fn validate_play_checklist(text: &str) -> Result<(), CommandError> {
        parse(text).map(|_| ())
    }

    pub fn play_checklist(&self, instance_id: &str) -> Result<PlayChecklist, CommandError> {
        let instance = self.instance(instance_id)?;
        if !instance.installed {
            return Err(CommandError::invalid_argument(
                "安装完成后才能核对这份游戏。",
            ));
        }
        let environment = crate::environment::ResolvedEnvironment::capture(
            self,
            instance_id,
            crate::environment::Projection::Checklist,
        )?;
        let mut list = PlayChecklist {
            format: 1,
            game: safe_version(instance.game_version()),
            declared_vanilla: instance.source.kind == ylmcl_contract::InstanceSourceKind::Official
                && instance.components.len() == 1
                && instance.components[0].id == "game",
            unknown_components: instance
                .components
                .iter()
                .filter(|c| {
                    c.id != "game" && (!loader(&c.id) || safe_version(Some(&c.version)).is_none())
                })
                .count() as u32,
            loaders: instance
                .components
                .iter()
                .filter(|c| loader(&c.id))
                .filter_map(|c| safe_version(Some(&c.version)).map(|v| (c.id.clone(), v)))
                .collect(),
            mods: Vec::new(),
            unknown_files: 0,
        };
        // Missing receipts or directory issues have no reliable shareable filename.
        let row_issues: usize = environment.rows.iter().map(|r| r.issues.len()).sum();
        list.unknown_files = environment
            .incomplete
            .saturating_sub(row_issues)
            .min(u32::MAX as usize) as u32;
        for row in environment.rows {
            let provided_ids = provided_ids(&row);
            let meta = row.metadata;
            if meta.source == ModMetadataSource::FileName || !row.issues.is_empty() {
                list.unknown_files = list.unknown_files.saturating_add(1);
                continue;
            }
            let Some(id) = meta.mod_ids.first().filter(|id| token(id)) else {
                list.unknown_files = list.unknown_files.saturating_add(1);
                continue;
            };
            if list.mods.len() == MAX_MODS {
                return Err(CommandError::invalid_argument("可识别的 Mod 超过一万项。"));
            }
            // A receipt describes the installation. Read today's bytes only on explicit export.
            let sha1 = environment
                .snapshot
                .files
                .get(&row.file_name)
                .cloned()
                .flatten();
            list.mods.push(ChecklistMod {
                id: id.clone(),
                version: safe_version(meta.version.as_deref()),
                sha1,
                source: meta.source,
                client_only: meta.client_only,
                provided_ids,
            });
        }
        list.mods
            .sort_by(|a, b| a.id.cmp(&b.id).then_with(|| a.sha1.cmp(&b.sha1)));
        if serde_json::to_vec(&list)
            .map_err(|e| CommandError::invalid_argument(e.to_string()))?
            .len()
            > CHECKLIST_BYTES
        {
            return Err(CommandError::invalid_argument("清单超过 2 MiB。"));
        }
        Ok(list)
    }

    /// Compare the snapshot the player previewed. This call never reopens either game.
    pub fn compare_play_checklists(
        left: &str,
        right: &str,
    ) -> Result<ChecklistComparison, CommandError> {
        Self::compare_snapshots(parse(left)?, parse(right)?)
    }
    fn compare_snapshots(
        a: PlayChecklist,
        b: PlayChecklist,
    ) -> Result<ChecklistComparison, CommandError> {
        let mut result = ChecklistComparison::default();
        match (&a.game, &b.game) {
            (Some(l), Some(r)) if l != r => result
                .differences
                .push(format!("Minecraft 版本不同。你是 {l}，朋友是 {r}。")),
            (None, _) | (_, None) => result
                .unknown
                .push("有一方没有可核对的 Minecraft 版本。".into()),
            _ => {}
        }
        if a.loaders != b.loaders {
            if a.declared_vanilla || b.declared_vanilla {
                result.differences.push(format!(
                    "一方的实例登记为原版，另一方记录了加载器。原版在{}。",
                    if a.declared_vanilla {
                        "你这边"
                    } else {
                        "朋友那边"
                    }
                ));
            } else if a.loaders.is_empty() || b.loaders.is_empty() {
                result
                    .unknown
                    .push("一方记录了加载器，另一方没有可核对的加载器声明。".into());
            } else {
                let describe = |m: &BTreeMap<String, String>| {
                    m.iter()
                        .map(|(k, v)| format!("{k} {v}"))
                        .collect::<Vec<_>>()
                        .join("、")
                };
                result.differences.push(format!(
                    "加载器不同。你是 {}，朋友是 {}。",
                    describe(&a.loaders),
                    describe(&b.loaders)
                ));
            }
        }
        if a.unknown_components > 0 || b.unknown_components > 0 {
            result.unknown.push(format!(
                "另有无法解释的版本组件。你的清单 {} 项，朋友的清单 {} 项。",
                a.unknown_components, b.unknown_components
            ));
        }
        let (left, right) = (index(&a.mods), index(&b.mods));
        for id in left
            .keys()
            .chain(right.keys())
            .copied()
            .collect::<BTreeSet<_>>()
        {
            match (left.get(id), right.get(id)) {
                (Some(None), _) | (_, Some(None)) => result
                    .unknown
                    .push(format!("{id} 有重复身份，无法逐项对应。")),
                (Some(Some(l)), Some(Some(r))) => {
                    if l.sha1
                        .as_ref()
                        .zip(r.sha1.as_ref())
                        .is_some_and(|(x, y)| x.eq_ignore_ascii_case(y))
                    {
                        result.matching_mods += 1;
                    } else if l.sha1.is_some() && r.sha1.is_some()
                        || l.version
                            .as_ref()
                            .zip(r.version.as_ref())
                            .is_some_and(|(x, y)| x != y)
                    {
                        let label = format!(
                            "{id} 内容或版本不同。你是 {}，朋友是 {}。",
                            l.version.as_deref().unwrap_or("未知版本"),
                            r.version.as_deref().unwrap_or("未知版本")
                        );
                        if l.client_only && r.client_only {
                            result.client_only.push(label);
                        } else {
                            result.differences.push(label);
                        }
                    } else {
                        result
                            .unknown
                            .push(format!("{id} 缺少足够的文件校验信息。"));
                    }
                }
                (Some(Some(m)), None) | (None, Some(Some(m))) => {
                    let who = if left.contains_key(id) {
                        "你的清单"
                    } else {
                        "朋友的清单"
                    };
                    if m.client_only {
                        result
                            .client_only
                            .push(format!("只有{who}列出 {id}，作者声明为客户端专用。"));
                    } else {
                        result
                            .unknown
                            .push(format!("只有{who}列出 {id}，服务器是否要求安装还需确认。"));
                    }
                }
                _ => {}
            }
        }
        if a.unknown_files != 0 || b.unknown_files != 0 {
            result.unknown.push(format!(
                "还有无法识别的文件或读取问题。你的清单 {} 项，朋友的清单 {} 项。",
                a.unknown_files, b.unknown_files
            ));
        }
        Ok(result)
    }
}
