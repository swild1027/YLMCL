//! Inspect the installed signed bridge, the server and its current draft.
//! This is preparation evidence. Only an actual runtime answer can grant a verdict.
use super::{json, manager, Value};
use std::{
    io::{Cursor, Read},
    path::Path,
};

fn api_version(jar: &[u8]) -> Option<String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(jar)).ok()?;
    let mut source = String::new();
    let file = archive.by_name("plugin.yml").ok()?;
    if file.size() > 65536 {
        return None;
    }
    file.take(65537).read_to_string(&mut source).ok()?;
    // Our signed release's descriptor uses a single top-level scalar.
    let value = source
        .lines()
        .find_map(|s| s.strip_prefix("api-version:"))?
        .trim()
        .trim_matches(['\'', '"']);
    version(value).map(|_| value.to_owned())
}

fn version(value: &str) -> Option<[u32; 3]> {
    let mut parts = value.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    parts.next().is_none().then_some([major, minor, patch])
}

fn evidence(
    facts: &Value,
    plugins: &Value,
    pending: &Value,
    api: Option<&str>,
) -> Result<Value, String> {
    let kind = facts["kind"].as_str().ok_or("未读到服务端核心")?;
    let game = facts["version"].as_str();
    let plugins = plugins.as_array().ok_or("插件清单不完整")?;
    let rows = pending["changes"].as_array().ok_or("维护草稿不可读")?;
    let matches = |row: &Value, name: &str| {
        row["name"]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case(name))
    };
    let state = |name: &str| {
        let enabled = plugins
            .iter()
            .any(|p| matches(p, name) && p.get("error").is_none() && p["enabledOnDisk"] != false);
        if rows
            .iter()
            .any(|r| matches(r, name) && matches!(r["kind"].as_str(), Some("enable" | "install")))
        {
            "draft"
        } else if rows
            .iter()
            .any(|r| matches(r, name) && r["kind"] == "disable")
        {
            "disabling"
        } else if enabled {
            "file"
        } else {
            "missing"
        }
    };
    let dep = state("LuckPerms");
    let bridge = state("YlmclPermissions");
    let old = game
        .and_then(version)
        .zip(api.and_then(version))
        .is_some_and(|(a, b)| a < b);
    let known = matches!(kind, "Bukkit" | "Paper" | "Purpur" | "Spigot" | "Folia");
    let incompatible = matches!(kind, "Vanilla" | "Fabric" | "Forge" | "NeoForge" | "Quilt");
    let mut can_stage = true;
    let reason = if incompatible {
        can_stage = false;
        "当前核心不提供这款查询插件所需的 Bukkit 插件环境。".to_owned()
    } else if old && known {
        can_stage = false;
        format!(
            "这款查询插件要求 API {}，当前游戏版本为 {}。",
            api.unwrap_or_default(),
            game.unwrap_or_default()
        )
    } else if bridge == "draft" {
        can_stage = false;
        "查询插件已在维护草稿中。".into()
    } else if bridge == "disabling" {
        can_stage = false;
        "草稿将停用查询插件。如需保留，请先检查待执行改动。".into()
    } else if !known || game.and_then(version).is_none() || api.is_none() {
        "尚不能确认核心和插件 API 是否兼容。自定义核心可先准备草稿，请在维护前核对。".into()
    } else if bridge == "file" {
        "已找到查询插件文件。仅在需要更新时加入草稿。".into()
    } else {
        "查询插件只读权限规则。加入草稿不会写入运行目录或重启。".into()
    };
    let dependency = match dep {
        "file" => "已找到 LuckPerms 文件。是否已加载，以运行中的查询结果为准。",
        "draft" => "LuckPerms 已在同一份草稿中。执行前还会核对依赖。",
        "disabling" => "草稿中有停用 LuckPerms 的改动。需要先撤回该改动才能通过维护检查。",
        _ => "还缺少 LuckPerms。可以先准备查询插件，再把 LuckPerms 加入同一份草稿。",
    };
    Ok(
        json!({"kind":kind,"version":game,"api":api,"canStage":can_stage,
       "reason":reason,"dependency":dependency,"dependencyState":dep,"bridgeState":bridge,
       "draftRevision":pending["revision"]}),
    )
}

pub(super) fn read(data: &Path, dir: &Path, id: &str, jar: &[u8]) -> Result<Value, String> {
    let query = |op: &str| manager(data, dir, json!({"op":op,"id":id}));
    let facts = query("details")?;
    let plugins = query("plugins")?;
    let draft = query("pending")?;
    let mut result = evidence(&facts, &plugins, &draft, api_version(jar).as_deref())?;
    result["serverId"] = json!(id);
    use sha2::{Digest, Sha256};
    result["artifact"] = json!(format!("{:x}", Sha256::digest(jar)));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn inspect(kind: &str, game: &str, files: Value, draft: Value) -> Value {
        evidence(
            &json!({"kind":kind,"version":game}),
            &files,
            &json!({"changes":draft}),
            Some("1.21"),
        )
        .unwrap()
    }
    #[test]
    fn bridge_requires_compatible_evidence_without_excluding_custom_cores() {
        for (kind, game, allowed) in [
            ("Vanilla", "1.21", false),
            ("Paper", "1.20.4", false),
            ("Paper", "1.21.4", true),
            ("Paper", "26.3", true),
            ("Unknown", "1.20", true),
        ] {
            let info = inspect(kind, game, json!([]), json!([]));
            assert_eq!(info["canStage"], allowed);
            assert_eq!(info["dependencyState"], "missing");
        }
        let files = json!([{"name":"LUCKPERMS","enabledOnDisk":true}]);
        assert_eq!(
            inspect("Paper", "1.21", files.clone(), json!([]))["dependencyState"],
            "file"
        );
        assert_eq!(
            inspect(
                "Paper",
                "1.21",
                files,
                json!([{"name":"LuckPerms","kind":"disable"}])
            )["dependencyState"],
            "disabling"
        );
        let draft = json!([{"name":"LuckPerms","kind":"install"},{"name":"YlmclPermissions","kind":"enable"}]);
        let checked = inspect("Paper", "1.21", json!([]), draft);
        assert_eq!(checked["dependencyState"], "draft");
        assert_eq!(checked["canStage"], false);
    }
}
