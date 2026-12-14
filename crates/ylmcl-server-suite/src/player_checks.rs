//! Bind baseline observations to an immutable backup and compare only a stopped
//! trial restored from that backup. Do not read a live region as proof.
use crate::{
    duty, inspect, notebook, registry,
    service::{field, read_optional, store},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
use ylmcl_contract::player::{CheckResult, ServerRule, WorldCard, WorldCheck};
use ylmcl_core::world::probe;

#[derive(Serialize, Deserialize)]
struct SnapshotCard {
    backup_id: String,
    card: WorldCard,
}
fn world(root: &Path, name: &str) -> Result<PathBuf, String> {
    if !inspect::filename(name) {
        return Err("无效的世界目录名".into());
    }
    let p = root.join(name);
    if !inspect::plain(&p)?.is_dir() {
        return Err("世界目录不存在".into());
    }
    Ok(p)
}
pub fn save_card(server: &str, dir: &Path, req: &Value) -> Result<Value, String> {
    let id = duty::key(field(req, "requestId")?)?;
    let backup_id = field(req, "backupId")?;
    let snapshot = notebook::snapshot(dir, backup_id)?;
    let name = field(req, "world")?;
    let path = world(&snapshot.join("files"), name)?;
    let title = notebook::text(req, "title", 128)?.to_owned();
    let checks: Vec<WorldCheck> =
        serde_json::from_value(req["checks"].clone()).map_err(|e| e.to_string())?;
    if checks.is_empty() || checks.len() > 64 {
        return Err("验收卡需要 1 到 64 项检查".into());
    }
    let mut expected = Vec::new();
    for c in &checks {
        expected.push(match c {
            WorldCheck::Container { point } => Some(probe::container(&path, point)?),
            WorldCheck::Manual { point, description } => {
                probe::region(&path, point)?;
                if description.trim().is_empty() || description.len() > 2048 {
                    return Err("人工检查需要有效说明".into());
                }
                None
            }
        });
    }
    let result = json!(SnapshotCard {
        backup_id: backup_id.into(),
        card: WorldCard {
            id: id.into(),
            instance_id: server.into(),
            world: name.into(),
            title,
            checks,
            expected
        }
    });
    let cards = dir.join("world-cards");
    fs::create_dir_all(&cards).map_err(|e| e.to_string())?;
    store(&cards.join(format!("{id}.json")), &result)?;
    Ok(result)
}
pub fn list(dir: &Path) -> Result<Value, String> {
    let folder = dir.join("world-cards");
    let mut rows = Vec::new();
    if folder.try_exists().map_err(|e| e.to_string())? {
        for entry in fs::read_dir(folder).map_err(|e| e.to_string())? {
            let p = entry.map_err(|e| e.to_string())?.path();
            if p.extension().is_some_and(|v| v == "json") {
                rows.push(read_optional(&p)?);
            }
        }
    }
    rows.sort_by(|l, r| l["card"]["id"].as_str().cmp(&r["card"]["id"].as_str()));
    Ok(json!(rows))
}
pub fn compare(data: &Path, dir: &Path, root: &Path, req: &Value) -> Result<Value, String> {
    let origin = read_optional(&dir.join("clone.json"))?;
    let source = field(&origin, "source")?;
    registry::resolve(data, source)?;
    let id = duty::key(field(req, "cardId")?)?;
    let reference: SnapshotCard = serde_json::from_value(read_optional(
        &data
            .join("servers")
            .join(source)
            .join("world-cards")
            .join(format!("{id}.json")),
    )?)
    .map_err(|e| e.to_string())?;
    if reference.card.instance_id != source
        || origin["backupId"] != reference.backup_id
        || reference.card.expected.len() != reference.card.checks.len()
    {
        return Err("验收卡不属于该副本的原服和备份".into());
    }
    let path = world(root, &reference.card.world)?;
    let results = reference
        .card
        .checks
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let (state, detail, observed) = match c {
                WorldCheck::Container { point } => match probe::container(&path, point) {
                    Ok(v) => (
                        if Some(&v) == reference.card.expected[i].as_ref() {
                            "passed"
                        } else {
                            "changed"
                        },
                        "停服副本的容器类型、物品标识与总数".into(),
                        Some(v),
                    ),
                    Err(e) => ("unknown", e, None),
                },
                WorldCheck::Manual { description, .. } => ("manual", description.clone(), None),
            };
            CheckResult {
                state: state.into(),
                detail,
                observed,
            }
        })
        .collect::<Vec<_>>();
    Ok(json!({"reference":reference,"trial":req["id"],"results":results}))
}
pub fn save_requirements(id: &str, dir: &Path, req: &Value) -> Result<Value, String> {
    let rules: Vec<ServerRule> =
        serde_json::from_value(req["requirements"].clone()).map_err(|e| e.to_string())?;
    ServerRule::validate_all(&rules).map_err(|e| e.message)?;
    if let Some(expected) = req.get("expected") {
        let current = requirements(dir)?;
        let old = current
            .get("requirements")
            .cloned()
            .unwrap_or_else(|| json!([]));
        let expected: Vec<ServerRule> =
            serde_json::from_value(expected.clone()).map_err(|e| e.to_string())?;
        if serde_json::to_value(expected).map_err(|e| e.to_string())? != old {
            return Err("服主声明已在另一窗口改动，请重新读取后再保存。".into());
        }
    }
    let result =
        json!({"format":1,"serverId":id,"source":"operator_declaration","requirements":rules});
    store(&dir.join("server-requirements.json"), &result)?;
    Ok(result)
}
pub fn requirements(dir: &Path) -> Result<Value, String> {
    read_optional(&dir.join("server-requirements.json"))
}

/// Only a validated, explicitly saved declaration may cross to the player.
/// A trial starts with an independent snapshot, never a live link.
pub fn saved_rules(id: &str, dir: &Path) -> Result<Option<Value>, String> {
    let raw = requirements(dir)?;
    if raw.is_null() {
        return Ok(None);
    }
    if raw["serverId"] != id {
        return Err("声明所属服务器不一致".into());
    }
    let declaration: ylmcl_contract::player::ServerRequirementDeclaration =
        serde_json::from_value(raw).map_err(|_| "服主声明无法读取")?;
    declaration.validate().map_err(|e| e.message)?;
    serde_json::to_value(declaration)
        .map(Some)
        .map_err(|e| e.to_string())
}

pub fn client_review(id: &str, dir: &Path) -> Value {
    let rules = saved_rules(id, dir);
    let plan = crate::maintenance::pending_plan(&dir.join("maintenance")).ok();
    let rows = plan.as_ref().and_then(|v| v["changes"].as_array());
    json!({
        "declaration":rules.as_ref().ok().and_then(Option::as_ref),
        "invalid":rules.is_err(),
        "trial":dir.join("clone.json").is_file(),
        "changes":rows.map(|r|r.len()),
        "revision":plan.as_ref().map(|v|&v["revision"]),
        "connectionEdit":rows.is_some_and(|r|r.iter().any(|c|c["target"]=="server.properties"))
    })
}
