use crate::AppService;
use std::collections::{BTreeMap, BTreeSet};
use ylmcl_contract::{
    ChecklistComparison, ChecklistFile, ChecklistMod, CommandError, ModMetadataSource,
    PlayChecklist,
};

mod files;

pub const CHECKLIST_BYTES: usize = 2 * 1024 * 1024;
const MAX_MODS: usize = 10000;

fn token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
}
// Legacy Forge uses qualified IDs such as BuildCraft|Core. The separator is
// valid evidence in mcmod.info, not a reason to discard the declared identity.
fn metadata_id(s: &str, source: &ModMetadataSource) -> bool {
    if *source == ModMetadataSource::McmodInfo {
        s.len() <= 128 && s.split('|').all(token)
    } else {
        token(s)
    }
}
fn safe_version(value: Option<&str>) -> Option<String> {
    value.filter(|s| token(s)).map(str::to_owned)
}
fn loader(id: &str) -> bool {
    matches!(id, "fabric" | "quilt" | "forge" | "neoforge")
}
fn shareable_name(s: &str) -> bool {
    s.len() > 4
        && s.encode_utf16().count() <= 255
        && s.as_bytes()
            .last_chunk::<4>()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(b".jar"))
        && !s.contains(['/', '\\', ':'])
        && !s.chars().any(char::is_control)
}
fn digest(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn parse(text: &str) -> Result<PlayChecklist, CommandError> {
    if text.len() > CHECKLIST_BYTES {
        return Err(CommandError::invalid_argument("清单超过 2 MiB。"));
    }
    let list: PlayChecklist = serde_json::from_str(text).map_err(|_| {
        CommandError::invalid_argument("无法读取这份清单，请选择 YLMCL 导出的对单文件。")
    })?;
    if !matches!(list.format, 1 | 2) {
        return Err(CommandError::invalid_argument(
            "这份清单的格式版本暂不支持。",
        ));
    }
    if list.declared_vanilla && (!list.loaders.is_empty() || list.unknown_components != 0) {
        return Err(CommandError::invalid_argument(
            "清单同时声明了原版与其他组件。",
        ));
    }
    if list.mods.len() + list.fingerprint_only.len() > MAX_MODS
        || (list.format == 2
            && list.mods.iter().filter(|m| m.sha1.is_none()).count() > list.unknown_files as usize)
        || (list.format == 1
            && (!list.fingerprint_only.is_empty()
                || list.mods.iter().any(|m| m.file_name.is_some())))
        || list
            .fingerprint_only
            .iter()
            .any(|f| !digest(&f.sha1) || f.file_name.as_deref().is_some_and(|s| !shareable_name(s)))
        || list.game.as_deref().is_some_and(|s| !token(s))
        || list
            .loaders
            .iter()
            .any(|(key, v)| !loader(key) || !token(v))
        || list.mods.iter().any(|m| {
            m.file_name.as_deref().is_some_and(|s| !shareable_name(s))
                || !metadata_id(&m.id, &m.source)
                || m.version.as_deref().is_some_and(|s| !token(s))
                || m.sha1.as_deref().is_some_and(|s| !digest(s))
                || m.provided_ids.as_ref().is_some_and(|ids| {
                    ids.len() > 1024 || ids.iter().any(|id| !metadata_id(id, &m.source))
                })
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
    let complete = local.fingerprint_only.is_empty()
        && local.unknown_files == 0
        && local.mods.iter().all(|m| m.provided_ids.is_some());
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
        .filter(|id| metadata_id(id, &row.metadata.source))
        .cloned()
        .collect();
    if !row.issues.is_empty() {
        return None;
    }
    if row.metadata.source == ModMetadataSource::McmodInfo {
        ids.retain(|id| !row.metadata.mod_ids.contains(id));
        return Some(ids.into_iter().collect());
    }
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

    /// Export exactly the reviewed portable text, without overwriting a file.
    pub fn export_play_checklist(text: &str, target: &std::path::Path) -> Result<(), CommandError> {
        use std::io::Write as _;
        Self::validate_play_checklist(text)?;
        if !target
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            return Err(CommandError::invalid_argument("请选择 .json 清单文件。"));
        }
        let dir = target
            .parent()
            .ok_or_else(|| CommandError::invalid_argument("没有输出目录。"))?;
        let save_error = |error: std::io::Error| {
            CommandError::invalid_argument(format!("无法保存清单（不会覆盖已有文件）：{error}"))
        };
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(save_error)?;
        temp.write_all(text.as_bytes()).map_err(save_error)?;
        temp.as_file().sync_all().map_err(save_error)?;
        temp.persist_noclobber(target)
            .map_err(|error| save_error(error.error))?;
        Ok(())
    }

    pub fn check_server_declaration(
        &self,
        instance_id: &str,
        text: &str,
    ) -> Result<ylmcl_contract::player::MultiplayerReport, CommandError> {
        let declaration = ylmcl_contract::player::ServerRequirementDeclaration::parse(text)?;
        let local = serde_json::to_string(&self.play_checklist(instance_id)?)
            .map_err(|error| CommandError::invalid_argument(error.to_string()))?;
        compare_declarations(&local, None, &declaration.requirements)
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
            format: 2,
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
            fingerprint_only: Vec::new(),
            unknown_files: environment.incomplete.min(u32::MAX as usize) as u32,
        };
        if environment.rows.len() > MAX_MODS {
            return Err(CommandError::invalid_argument(
                "启用的 Mod 文件超过一万项。",
            ));
        }
        for row in environment.rows {
            let sha1 = environment
                .snapshot
                .files
                .get(&row.file_name)
                .cloned()
                .flatten();
            let file_name = shareable_name(&row.file_name).then(|| row.file_name.clone());
            let id = row
                .metadata
                .mod_ids
                .first()
                .filter(|id| metadata_id(id, &row.metadata.source));
            let Some(id) = id.filter(|_| row.metadata.source != ModMetadataSource::FileName) else {
                if let Some(sha1) = sha1 {
                    list.fingerprint_only
                        .push(ChecklistFile { file_name, sha1 });
                }
                continue;
            };
            let provided_ids = provided_ids(&row);
            let meta = &row.metadata;
            list.mods.push(ChecklistMod {
                file_name,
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
        if (a.format == 1 && a.unknown_files > 0) || (b.format == 1 && b.unknown_files > 0) {
            result.unknown.push("旧版清单没有保存这些未识别文件的指纹。用新版重新导出旧清单对应的游戏，即可比较可读的文件。".into());
        }
        files::compare(&a, &b, &mut result);
        if a.unknown_files != 0 || b.unknown_files != 0 {
            result.unknown.push(format!(
                "清单中仍有未能核对的文件或读取记录：你这边 {} 处，朋友那边 {} 处。",
                a.unknown_files, b.unknown_files
            ));
        }
        Ok(result)
    }
}

#[cfg(test)]
mod declaration_tests {
    use super::*;
    #[test]
    fn a_fingerprint_without_mod_identity_does_not_claim_a_server_rule_is_satisfied_or_missing() {
        let list = serde_json::json!({"format":2,"game":"1.7.10","declared_vanilla":false,
            "unknown_components":0,"loaders":{"forge":"10"},"mods":[],"unknown_files":0,
            "fingerprint_only":[{"file_name":"optional.jar","sha1":"b".repeat(40)}]});
        let rule: ylmcl_contract::player::ServerRule = serde_json::from_value(
            serde_json::json!({"mod_id":"optional","version":null,"sha1":"b".repeat(40)}),
        )
        .unwrap();
        let r = compare_declarations(&list.to_string(), None, &[rule]).unwrap();
        assert!(r.declarations_satisfied.is_empty() && r.required_changes.is_empty());
        assert_eq!(r.evidence[0].status, "unknown");
    }
}
