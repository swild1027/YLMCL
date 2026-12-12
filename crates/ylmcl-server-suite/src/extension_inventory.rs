//! Disk inventory and reversible changes. A filename is not a runtime enablement signal.
use crate::{
    inspect::{self, filename, plain},
    maintenance, mod_draft, plugins,
    service::field,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn inventory(root: &Path, cache: Option<&Path>) -> Result<Value, String> {
    let facts = inspect::inspect(root)?;
    let loader = facts["kind"].as_str().unwrap_or("").to_ascii_lowercase();
    let index = cache.and_then(ylmcl_storage::jar_index::JarIndex::open);
    let mut rows = plugins::scan_with_index(root, true, index.as_ref())?
        .as_array()
        .ok_or("无效插件清单")?
        .clone();
    let dir = root.join("mods");
    if dir.try_exists().map_err(err)? {
        plain(&dir)?;
        for entry in fs::read_dir(&dir).map_err(err)? {
            let item = entry.map_err(err)?;
            let file = item.file_name().to_string_lossy().into_owned();
            let enabled = file.to_ascii_lowercase().ends_with(".jar");
            if !enabled && !file.ends_with(".jar.disabled") {
                continue;
            }
            let path = item.path();
            let kind = if matches!(loader.as_str(), "forge" | "fabric" | "neoforge") {
                &loader
            } else {
                "inventory"
            };
            let describe = || mod_draft::mod_info(&path, kind);
            let mut row = match &index {
                Some(index) => {
                    index.describe(&path, &format!("server-mod-v1:{kind}"), |_| true, describe)
                }
                None => describe(),
            }
            .unwrap_or_else(|e| json!({"name":file,"error":e}));
            row["type"] = json!("mod");
            row["file"] = json!(file);
            row["enabledOnDisk"] = json!(enabled);
            rows.push(row);
        }
    }
    rows.sort_by_cached_key(|r| r["name"].as_str().unwrap_or("").to_lowercase());
    Ok(json!({"kind":facts["kind"],"version":facts["version"],"items":rows}))
}

fn files(root: &Path, target: &str) -> Result<(PathBuf, PathBuf), String> {
    let (directory, name) = target
        .strip_prefix("mods/")
        .map_or(("plugins", target), |v| ("mods", v));
    if !filename(name) || !name.to_ascii_lowercase().ends_with(".jar") {
        return Err("无效的扩展文件名".into());
    }
    let dir = root.join(directory);
    plain(&dir)?;
    Ok((dir.join(name), dir.join(format!("{name}.disabled"))))
}

pub fn stage_toggle(root: &Path, store: &Path, req: &Value) -> Result<Value, String> {
    let target = field(req, "target")?;
    let enable = req["enable"].as_bool().ok_or("缺少启停选择")?;
    let (on, off) = files(root, target)?;
    let (source, dest) = if enable { (&off, &on) } else { (&on, &off) };
    if dest.try_exists().map_err(err)? {
        return Err("目标文件已存在，请刷新；不会覆盖已有 JAR。".into());
    }
    let plan = maintenance::pending_plan(store)?;
    if plan["revision"] != req["revision"] {
        return Err("待执行清单已变化，请刷新后重新选择。".into());
    }
    if plan["changes"].as_array().into_iter().flatten().any(|r| {
        r["target"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(target))
    }) {
        return Err("该文件已有待执行改动，请先撤回原计划。".into());
    }
    let mut row = if target.starts_with("mods/") {
        let facts = inspect::inspect(root)?;
        let loader = field(&facts, "kind")?.to_ascii_lowercase();
        let mut meta = mod_draft::mod_info(source, &loader)?;
        if enable && meta["clientOnly"] == true {
            return Err("此模组声明仅适用于客户端，不能在服上启用。".into());
        }
        meta["loader"] = json!(loader);
        meta["gameVersion"] = facts["version"].clone();
        meta["kind"] = json!(if enable { "modEnable" } else { "modDisable" });
        meta
    } else {
        let mut meta = plugins::describe(source)?;
        meta["kind"] = json!(if enable { "enable" } else { "disable" });
        meta
    };
    row["target"] = json!(target);
    row["baseline"] = json!(maintenance::optional_hash(source)?.ok_or("文件已移除")?);
    // A draft may still receive the other half of a replacement. Only the
    // complete plan can decide whether there is a duplicate provider.
    let mut rows = plan["changes"].clone();
    rows.as_array_mut().ok_or("无效维护清单")?.push(row);
    maintenance::write_pending(store, &rows)?;
    Ok(rows)
}

/// A retry can find an already completed rename. A missing source alone
/// is not success: the destination must contain the exact reviewed bytes.
pub fn verify_toggle(root: &Path, row: &Value) -> Result<Option<(PathBuf, PathBuf)>, String> {
    let target = field(row, "target")?;
    let (on, off) = files(root, target)?;
    let (from, to) = if matches!(row["kind"].as_str(), Some("enable" | "modEnable")) {
        (off, on)
    } else {
        (on, off)
    };
    let expected = field(row, "baseline")?;
    let source = maintenance::optional_hash(&from)?;
    let dest = maintenance::optional_hash(&to)?;
    match (source.as_deref(), dest.as_deref()) {
        (Some(digest), None) if digest == expected => Ok(Some((from, to))),
        (None, Some(digest)) if digest == expected => Ok(None),
        _ => Err(format!("{target} 自准备清单后已改变，没有覆盖或移除文件。")),
    }
}

pub fn apply_toggle(root: &Path, row: &Value) -> Result<(), String> {
    if let Some((from, to)) = verify_toggle(root, row)? {
        ylmcl_storage::atomic::rename_noclobber_blocking(&from, &to).map_err(err)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn jar(path: &Path, name: &str, depend: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        z.start_file("plugin.yml", zip::write::SimpleFileOptions::default())
            .unwrap();
        write!(z,"name: {name}\nversion: '1.0'\ndescription: Example description\nauthor: Test\ndepend: [{depend}]\ncommands: {{home: {{}}}}\n").unwrap();
        z.finish().unwrap();
    }
    #[test]
    fn swap_same_name_in_both_orders_and_resume_after_disable() {
        for reverse in [false, true] {
            let t = tempfile::tempdir().unwrap();
            let root = t.path().join("root");
            let draft = t.path().join("draft");
            jar(&root.join("plugins/old.jar"), "Core", "");
            jar(&root.join("plugins/new.jar.disabled"), "Core", "");
            jar(&root.join("plugins/use.jar"), "Use", "Core");
            let mut choices = [("new.jar", true), ("old.jar", false)];
            if reverse {
                choices.reverse();
            }
            for (file, on) in choices {
                stage_toggle(&root,&draft,&json!({"target":file,"enable":on,"revision":maintenance::pending_plan(&draft).unwrap()["revision"]})).unwrap();
            }
            let p = maintenance::pending_plan(&draft).unwrap();
            let rev = p["revision"].as_str().unwrap();
            assert!(maintenance::apply(&root, &draft, rev, |row| {
                assert_eq!(row["kind"], "disable");
                Err("interrupted".into())
            })
            .is_err());
            assert!(root.join("plugins/old.jar.disabled").is_file());
            assert!(!root.join("plugins/new.jar").exists());
            maintenance::apply(&root, &draft, rev, |_| Ok(())).unwrap();
            assert!(root.join("plugins/new.jar").is_file());
        }
    }
    #[test]
    fn disable_reenable_and_withdraw_preserve_bytes_and_dependency_checks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("server");
        let store = dir.path().join("plans");
        jar(&root.join("plugins/Core.jar"), "Core", "");
        jar(&root.join("plugins/Homes.jar"), "Homes", "Core");
        let original = fs::read(root.join("plugins/Core.jar")).unwrap();
        let plan = || maintenance::pending_plan(&store).unwrap();
        let toggle = |file: &str, enable: bool| {
            stage_toggle(
                &root,
                &store,
                &json!({"target":file,"enable":enable,"revision":plan()["revision"]}),
            )
        };
        let apply = || {
            maintenance::apply(&root, &store, plan()["revision"].as_str().unwrap(), |_| {
                Ok(())
            })
        };
        toggle("Core.jar", false).unwrap();
        assert!(apply().unwrap_err().contains("Core"));
        assert!(root.join("plugins/Core.jar").is_file());
        maintenance::discard(&store, "Core.jar").unwrap();
        assert!(plan()["changes"].as_array().unwrap().is_empty());
        toggle("Homes.jar", false).unwrap();
        toggle("Core.jar", false).unwrap();
        apply().unwrap();
        let rows = inventory(&root, None).unwrap();
        assert_eq!(rows["items"].as_array().unwrap().len(), 2);
        assert!(rows["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["enabledOnDisk"] == false));
        toggle("Homes.jar", true).unwrap();
        assert!(apply().is_err());
        toggle("Core.jar", true).unwrap();
        apply().unwrap();
        assert_eq!(fs::read(root.join("plugins/Core.jar")).unwrap(), original);
        assert!(!root.join("plugins/Core.jar.disabled").exists());
        assert!(stage_toggle(
            &root,
            &store,
            &json!({"target":"Core.jar","enable":false,"revision":"stale"})
        )
        .is_err());
    }
}
