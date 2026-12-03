use crate::{extension_inventory, inspect};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};
use ylmcl_core::environment::{plan_groups, DependencyUnit, EnvironmentSnapshot};

/// Explicit inspection only: normal status polling must not hash a server's JARs.
pub(crate) fn observe(root: &Path) -> Result<Value, String> {
    let listing = extension_inventory::inventory(root, None)?;
    let kind = listing["kind"].as_str().unwrap_or("unknown");
    let mut snapshot = EnvironmentSnapshot::default();
    if let Some(version) = listing["version"].as_str() {
        snapshot.components.push(("game".into(), version.into()));
    }
    snapshot
        .components
        .push(("server_kind".into(), kind.into()));
    let mut units = Vec::new();
    let mut public = Vec::new();
    for row in listing["items"]
        .as_array()
        .ok_or("无法读取扩展目录")?
        .iter()
        .filter(|r| r["enabledOnDisk"] == true)
    {
        let file = row["file"].as_str().ok_or("扩展缺少文件名")?;
        if !inspect::filename(file) {
            return Err("扩展文件名无效".into());
        }
        let plugin = row["type"] == "plugin";
        let rel = format!("{}/{file}", if plugin { "plugins" } else { "mods" });
        let path = root.join(&rel);
        inspect::plain(&path)?;
        let hash = ylmcl_storage::sha1_file_blocking(&path).map_err(|e| e.to_string())?;
        snapshot.files.insert(rel.clone(), Some(hash.clone()));
        let qualify = |v: &str| {
            format!(
                "{}:{}",
                if plugin { "plugin" } else { "mod" },
                v.to_lowercase()
            )
        };
        let ids: Vec<&str> = if plugin {
            row["name"].as_str().into_iter().collect()
        } else {
            row["modIds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect()
        };
        let requires = (!ids.is_empty() && row["error"].is_null())
            .then(|| {
                row["depends"]
                    .as_array()
                    .map(|vs| vs.iter().filter_map(Value::as_str).map(qualify).collect())
            })
            .flatten();
        let safe_ids: Vec<_> = ids
            .iter()
            .copied()
            .filter(|v| {
                v.len() <= 128
                    && v.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            })
            .collect();
        public.push(json!({"kind":if plugin{"plugin"}else{"mod"},"ids":safe_ids,"sha1":hash}));
        let mut unit = DependencyUnit {
            key: rel.clone(),
            provides: ids.into_iter().map(qualify).collect(),
            requires,
        };
        if !plugin {
            let loader = kind.to_ascii_lowercase();
            let selected = matches!(loader.as_str(), "fabric" | "quilt" | "forge" | "neoforge")
                .then_some(loader.as_str());
            match ylmcl_orchestrator::mod_dependencies::mod_unit(&path, &rel, "server", selected) {
                Ok(Some(v)) => {
                    unit.provides = v.provides.iter().map(|s| qualify(s)).collect();
                    unit.requires = v.requires.map(|r| r.iter().map(|s| qualify(s)).collect());
                }
                _ => unit.requires = None,
            }
        }
        units.push(unit);
    }
    let loader = kind.to_ascii_lowercase();
    let platform: BTreeSet<_> = ylmcl_core::environment::platform_mod_ids([loader.as_str()])
        .into_iter()
        .map(|id| format!("mod:{id}"))
        .collect();
    let groups = plan_groups(&units, &[], &platform);
    // Disk inventory is not a declaration that every connected client needs these files.
    Ok(
        json!({"observed":snapshot,"groups":groups,"share":{"schema":1,"scope":"server_disk_not_client_requirements","components":snapshot.components,"entries":public}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn operator_snapshot_does_not_declare_a_plugin_required_on_the_client() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("private-server-folder");
        std::fs::create_dir_all(root.join("plugins")).unwrap();
        std::fs::write(root.join("server.properties"), "motd=test").unwrap();
        let file = root.join("plugins/personal-name.jar");
        let mut archive = zip::ZipWriter::new(std::fs::File::create(file).unwrap());
        archive
            .start_file(
                "plugin.yml",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
        use std::io::Write;
        archive
            .write_all(b"name: Example\nversion: '1'\nmain: example.Main\n")
            .unwrap();
        archive.finish().unwrap();
        let result = observe(&root).unwrap();
        assert!(result["observed"]["files"]["plugins/personal-name.jar"].is_string());
        assert_eq!(
            result["share"]["scope"],
            "server_disk_not_client_requirements"
        );
        let shared = result["share"].to_string();
        assert!(!shared.contains("personal-name") && !shared.contains("private-server-folder"));
        assert_eq!(
            result["groups"]["groups"][0]["active"][0],
            "plugins/personal-name.jar"
        );
    }
}
