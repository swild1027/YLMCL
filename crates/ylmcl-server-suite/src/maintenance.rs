use super::{
    inspect::{filename, plain},
    plugins,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};
fn hash(p: &Path) -> Result<String, String> {
    plain(p)?;
    let mut h = Sha256::new();
    io::copy(&mut fs::File::open(p).map_err(|e| e.to_string())?, &mut h)
        .map_err(|e| e.to_string())?;
    Ok(hex::encode(h.finalize()))
}
pub fn optional_hash(p: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(p) {
        Ok(_) => hash(p).map(Some),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
pub(crate) fn write_pending(store: &Path, rows: &Value) -> Result<(), String> {
    let previous = pending_plan(store)?;
    if &previous["changes"] == rows {
        return Ok(());
    }
    fs::create_dir_all(store).map_err(|e| e.to_string())?;
    let revision = revision(&json!([previous["revision"], rows]));
    crate::service::store(
        &store.join("pending.json"),
        &json!({"changes":rows,"revision":revision}),
    )
}
pub fn pending_plan(store: &Path) -> Result<Value, String> {
    let contents = crate::service::read_optional(&store.join("pending.json"))?;
    if contents["changes"].is_array()
        && contents["revision"]
            .as_str()
            .is_some_and(|r| r.len() == 64 && r.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Ok(contents);
    }
    // Existing installed suites stored the array itself and used its content digest as revision.
    let rows = if contents.is_null() {
        json!([])
    } else if contents.is_array() {
        contents
    } else {
        return Err("维护草稿记录损坏".into());
    };
    Ok(json!({"revision":revision(&rows),"changes":rows}))
}
pub fn pending(store: &Path) -> Result<Value, String> {
    Ok(pending_plan(store)?["changes"].take())
}
pub fn stage(root: &Path, store: &Path, jar: &Path) -> Result<Value, String> {
    stage_plugin(root, store, jar, None)
}
pub(crate) fn stage_plugin(
    root: &Path,
    store: &Path,
    jar: &Path,
    choice: Option<&ylmcl_contract::ServerExtensionChoice>,
) -> Result<Value, String> {
    stage_plugin_checked(root, store, jar, choice, None, |_, _, _| Ok(()))
}

pub(crate) fn stage_hangar_file(
    root: &Path,
    store: &Path,
    jar: &Path,
    choice: &ylmcl_contract::HangarSavedExtension,
) -> Result<Value, String> {
    let game = choice
        .hangar
        .game_version
        .as_deref()
        .ok_or("没有核对 Hangar 目标版本")?;
    crate::mod_draft::target_matches(root, "paper", game)?;
    if !filename(&choice.file_name)
        || !choice.file_name.to_ascii_lowercase().ends_with(".jar")
        || jar.file_name().and_then(|v| v.to_str()) != Some(&choice.file_name)
        || choice.sha256.len() != 64
        || !choice.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("Hangar 回执、文件名或摘要无效。".into());
    }
    stage_plugin_checked(root, store, jar, None, Some(choice), |_, _, _| Ok(()))
}

pub(crate) fn stage_trial_plugin(
    root: &Path,
    store: &Path,
    jar: &Path,
    snapshot: &Path,
    protect_pending: bool,
) -> Result<Value, String> {
    stage_plugin_checked(root, store, jar, None, None, |name, target, baseline| {
        if optional_hash(&snapshot.join("plugins").join(target))?.as_deref() != baseline {
            return Err("正式服插件在创建副本后已改变".into());
        }
        if protect_pending
            && pending(store)?.as_array().into_iter().flatten().any(|row| {
                matches!(row["kind"].as_str(), Some("install" | "disable" | "enable"))
                    && (same_field(row, "name", name) || same_field(row, "target", target))
            })
        {
            return Err("正式服草稿已有该插件的改动。请先核对草稿，不会覆盖。".into());
        }
        Ok(())
    })
}

pub(crate) fn same_field(row: &Value, key: &str, value: &str) -> bool {
    row[key]
        .as_str()
        .is_some_and(|v| v.eq_ignore_ascii_case(value))
}

fn stage_plugin_checked(
    root: &Path,
    store: &Path,
    jar: &Path,
    choice: Option<&ylmcl_contract::ServerExtensionChoice>,
    hosted: Option<&ylmcl_contract::HangarSavedExtension>,
    check: impl FnOnce(&str, &str, Option<&str>) -> Result<(), String>,
) -> Result<Value, String> {
    fs::create_dir_all(store).map_err(|e| e.to_string())?;
    plain(jar)?;
    let mut tmp = tempfile::NamedTempFile::new_in(store).map_err(|e| e.to_string())?;
    io::copy(
        &mut fs::File::open(jar).map_err(|e| e.to_string())?,
        &mut tmp,
    )
    .map_err(|e| e.to_string())?;
    if let Some(choice) = choice {
        if ylmcl_storage::sha1_file_blocking(tmp.path()).map_err(|e| e.to_string())? != choice.sha1
        {
            return Err("文件校验不符，请重新下载".into());
        }
    }
    // A generic CurseForge Bukkit-category file may in fact be Paper-only.
    // Bind the descriptor check to the recorded platform, including for reuse.
    let allow_paper = choice.is_none_or(|c| c.loader == "paper");
    let meta = plugins::describe_for(tmp.path(), allow_paper)?;
    let name = meta["name"].as_str().ok_or("缺少插件名称")?;
    let inventory = plugins::scan(root, true)?;
    if inventory.as_array().into_iter().flatten().any(|r| {
        r["enabledOnDisk"] == false
            && r["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
    }) {
        return Err(
            "这个插件已停用。可在模组插件页恢复原文件；不会用下载的 JAR 暗中启用它。".into(),
        );
    }
    let all = inventory
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["enabledOnDisk"] == true)
        .collect::<Vec<_>>();
    let existing: Vec<_> = all
        .into_iter()
        .filter(|p| {
            p["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
        .collect();
    if existing.len() > 1 {
        return Err("已有多个同名插件，请先整理目录".into());
    }
    let target = existing
        .first()
        .and_then(|v| v["file"].as_str())
        .or_else(|| jar.file_name()?.to_str())
        .ok_or("无效文件名")?;
    if !filename(target) || !target.to_lowercase().ends_with(".jar") {
        return Err("期望 .jar 文件名".into());
    }
    let baseline = optional_hash(&root.join("plugins").join(target))?;
    if existing.is_empty() && baseline.is_some() {
        return Err("目标文件属于另一个插件".into());
    }
    // Check the same copied plugin whose descriptor and digest are staged.
    check(name, target, baseline.as_deref())?;
    let digest = hash(tmp.path())?;
    if hosted.is_some_and(|choice| !digest.eq_ignore_ascii_case(&choice.sha256)) {
        return Err("Hangar 文件校验不符，未加入维护。".into());
    }
    let payload = store.join(&digest);
    if !payload.exists() {
        ylmcl_storage::atomic::publish_new_file(tmp, payload).map_err(|e| e.to_string())?;
    }
    let mut rows = pending(store)?;
    let arr = rows.as_array_mut().unwrap();
    if arr.iter().any(|r| {
        r["target"]
            .as_str()
            .is_some_and(|t| t.eq_ignore_ascii_case(target))
            && (matches!(r["kind"].as_str(), Some("disable" | "enable"))
                || ((choice.is_some() || hosted.is_some())
                    && r["kind"] == "install"
                    && r["sha256"] != digest))
    }) {
        return Err("该插件已有不同的待执行改动，请先撤回原计划再选择文件。".into());
    }
    if arr.iter().any(|r| {
        matches!(r["kind"].as_str(), Some("install" | "disable" | "enable"))
            && r["target"]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case(target))
            && !r["name"]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case(name))
    }) {
        return Err("另一个待维护插件已使用此文件名".into());
    }
    arr.retain(|r| {
        !matches!(r["kind"].as_str(), Some("install" | "disable" | "enable"))
            || !r["name"]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case(name))
    });
    let mut row = json!({"kind":"install","name":name,"version":meta["version"],"depends":meta["depends"],"target":target,"sha256":digest,"baseline":baseline});
    if let Some(choice) = choice {
        row["choice"] = json!(choice);
    }
    if let Some(hosted) = hosted {
        row["choice"] = json!(hosted);
    }
    arr.push(row);
    write_pending(store, &rows)?;
    Ok(rows)
}

fn config_file(root: &Path, rel: &str) -> Result<std::path::PathBuf, String> {
    let parts: Vec<_> = rel.split('/').collect();
    if rel != "server.properties"
        && !(parts.len() >= 3
            && parts[0] == "plugins"
            && parts.iter().all(|s| filename(s))
            && matches!(
                rel.rsplit('.').next(),
                Some("yml" | "yaml" | "json" | "toml" | "properties" | "conf")
            ))
    {
        return Err("请选择 server.properties 或插件目录内的文本配置文件".into());
    }
    let mut p = root.to_owned();
    for part in parts {
        p.push(part);
        plain(&p)?;
    }
    if !p.is_file() {
        return Err("配置路径不是普通文件".into());
    }
    Ok(p)
}
pub fn config(root: &Path, rel: &str) -> Result<Value, String> {
    let p = config_file(root, rel)?;
    if plain(&p)?.len() > 32768 {
        return Err("此编辑器支持 32 KiB 以内的 UTF-8 配置".into());
    }
    let text = fs::read_to_string(p).map_err(|e| e.to_string())?;
    Ok(json!({"text":text,"baseline":hex::encode(Sha256::digest(text.as_bytes()))}))
}
fn upsert(store: &Path, row: Value) -> Result<Value, String> {
    fs::create_dir_all(store).map_err(|e| e.to_string())?;
    let mut rows = pending(store)?;
    let arr = rows.as_array_mut().unwrap();
    arr.retain(|r| r["target"] != row["target"]);
    arr.push(row);
    write_pending(store, &rows)?;
    Ok(rows)
}
pub fn stage_config(
    root: &Path,
    store: &Path,
    rel: &str,
    text: &str,
    baseline: &str,
) -> Result<Value, String> {
    if text.len() > 32768 {
        return Err("配置超过编辑上限".into());
    }
    match rel.rsplit('.').next() {
        Some("yml" | "yaml") => {
            serde_yaml_ng::from_str::<serde_yaml_ng::Value>(text)
                .map_err(|e| format!("YAML 语法有误：{e}"))?;
        }
        Some("json") => {
            serde_json::from_str::<Value>(text).map_err(|e| format!("JSON 语法有误：{e}"))?;
        }
        _ => {}
    }
    let original = config(root, rel)?;
    if original["baseline"] != baseline {
        return Err("配置已被其他人修改，请重新读取并对照差异".into());
    }
    upsert(
        store,
        json!({"kind":"config","name":rel,"target":rel,"before":original["text"],"after":text,"baseline":baseline,"sha256":hex::encode(Sha256::digest(text.as_bytes()))}),
    )
}
pub fn disable(root: &Path, store: &Path, file: &str) -> Result<Value, String> {
    if !filename(file) || !file.to_lowercase().ends_with(".jar") {
        return Err("插件文件名无效".into());
    }
    let p = root.join("plugins").join(file);
    plain(&root.join("plugins"))?;
    let v = plugins::describe(&p)?;
    upsert(
        store,
        json!({"kind":"disable","name":v["name"],"version":v["version"],"target":file,"baseline":hash(&p)?}),
    )
}
pub fn discard(store: &Path, target: &str) -> Result<Value, String> {
    let mut rows = pending(store)?;
    rows.as_array_mut()
        .unwrap()
        .retain(|r| r["target"] != target);
    write_pending(store, &rows)?;
    Ok(rows)
}
pub fn revision(rows: &Value) -> String {
    hex::encode(Sha256::digest(rows.to_string().as_bytes()))
}
fn preflight(root: &Path, store: &Path, rows: &Value) -> Result<(), String> {
    let arr = rows.as_array().ok_or("无效维护草稿")?;
    if arr.is_empty() {
        return Err("维护草稿为空".into());
    }
    use std::collections::BTreeSet;
    let dir = root.join("plugins");
    let mut retired_mods = BTreeSet::new();
    let mut retired_plugins = BTreeSet::new();
    let mut targets = BTreeSet::new();
    let mut plugins_changed = false;
    let mut facts = None;
    let mut mod_loader = None;
    let mut installs = false;
    for row in arr {
        let target = crate::service::field(row, "target")?.to_ascii_lowercase();
        if !targets.insert(target.clone()) {
            return Err(format!("{target} 有多项待执行操作"));
        }
        match row["kind"].as_str() {
            Some("modEnable" | "modDisable" | "modInstall") => {
                let loader = crate::service::field(row, "loader")?;
                let file = target.strip_prefix("mods/").ok_or("模组维护目标无效")?;
                if facts.is_none() {
                    facts = Some(crate::inspect::inspect(root)?);
                }
                crate::mod_draft::check_target(
                    facts.as_ref().unwrap(),
                    loader,
                    crate::service::field(row, "gameVersion")?,
                )?;
                if row["kind"] == "modDisable" {
                    retired_mods.insert(file.to_owned());
                } else {
                    mod_loader = Some(loader);
                    installs |= row["kind"] == "modInstall";
                }
            }
            Some("disable" | "enable" | "install") => {
                plugins_changed = true;
                if row["kind"] == "disable" {
                    retired_plugins.insert(target);
                }
            }
            _ => {}
        }
    }
    let mods = mod_loader
        .map(|loader| crate::mod_draft::Inventory::scan(root, loader, installs))
        .transpose()?
        .unwrap_or_default();
    // Project removal by *path*, before folding additions by logical name.
    let installed = if plugins_changed {
        plugins::list(root)?
    } else {
        json!([])
    };
    let mut desired = std::collections::BTreeMap::new();
    for p in installed.as_array().unwrap() {
        if p.get("error").is_none()
            && !retired_plugins.contains(&crate::service::field(p, "file")?.to_ascii_lowercase())
        {
            desired.insert(p["name"].as_str().unwrap_or("").to_lowercase(), p);
        }
    }
    let mut pending_mod_ids = std::collections::BTreeSet::new();
    for row in arr {
        if matches!(row["kind"].as_str(), Some("modEnable" | "modInstall")) {
            for id in row["modIds"].as_array().ok_or("缺少模组标识")? {
                let id = id.as_str().ok_or("模组标识无效")?;
                if row["kind"] == "modEnable" {
                    let file = crate::service::field(row, "target")?
                        .strip_prefix("mods/")
                        .ok_or("无效模组目标")?;
                    mods.check_enable(file, id, &retired_mods)?;
                }
                if !pending_mod_ids.insert(id) {
                    return Err(format!("待执行清单中有多个文件提供同一模组 {id}"));
                }
            }
        }
        let target = row["target"].as_str().ok_or("缺少目标")?;
        if matches!(row["kind"].as_str(), Some("modEnable" | "modDisable")) {
            crate::extension_inventory::verify_toggle(root, row)?;
            continue;
        }
        if row["kind"] == "modInstall" {
            crate::mod_draft::preflight(root, store, row, &mods)?;
            continue;
        }
        if row["kind"] == "config" {
            let c = config(root, target)?;
            if c["baseline"] != row["baseline"] && c["baseline"] != row["sha256"] {
                return Err(format!("{target} 在准备维护后已被修改"));
            }
            continue;
        }
        if !filename(target) {
            return Err("无效插件名".into());
        }
        if let Some(choice) = row.get("choice") {
            let choice: ylmcl_contract::ServerShelfChoice =
                serde_json::from_value(choice.clone()).map_err(|e| e.to_string())?;
            let game = choice.game_version().ok_or("未核对扩展的 Minecraft 版本")?;
            if facts.is_none() {
                facts = Some(crate::inspect::inspect(root)?);
            }
            crate::mod_draft::check_target(facts.as_ref().unwrap(), choice.loader(), game)?;
        }
        let name = row["name"].as_str().ok_or("缺少插件名")?.to_lowercase();
        if row["kind"] != "disable"
            && desired
                .get(&name)
                .is_some_and(|p| p["file"] != target && p["target"] != target)
        {
            return Err(format!("已有另一个同名插件 {name}，不能同时启用"));
        }
        if matches!(row["kind"].as_str(), Some("enable" | "disable")) {
            crate::extension_inventory::verify_toggle(root, row)?;
            if row["kind"] == "enable" {
                desired.insert(name, row);
            }
        } else if row["kind"] == "install" {
            let current = optional_hash(&dir.join(target))?;
            let digest = row["sha256"]
                .as_str()
                .filter(|v| v.len() == 64 && v.bytes().all(|c| c.is_ascii_hexdigit()))
                .ok_or("校验值无效")?;
            if hash(&store.join(digest))? != digest {
                return Err("暂存插件文件已变化".into());
            }
            if current.as_deref() != Some(digest) && json!(current) != row["baseline"] {
                return Err(format!("{target} 在准备维护后已被修改"));
            }
            desired.insert(name, row);
        } else {
            return Err("未知维护草稿条目".into());
        }
    }
    for p in desired.values() {
        for dep in p["depends"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !desired.contains_key(&dep.to_lowercase()) {
                return Err(format!("{} 缺少必需依赖 {dep}", p["name"]));
            }
        }
    }
    Ok(())
}
pub fn validate(root: &Path, store: &Path, expected: &str) -> Result<Value, String> {
    let mut plan = pending_plan(store)?;
    let rows = plan["changes"].take();
    if plan["revision"] != expected {
        return Err("维护草稿已改变，请重新核对".into());
    }
    preflight(root, store, &rows)?;
    Ok(rows)
}
pub fn apply(
    root: &Path,
    store: &Path,
    revision: &str,
    mut written: impl FnMut(&Value) -> Result<(), String>,
) -> Result<Value, String> {
    use std::io::Write;
    let rows = validate(root, store, revision)?;
    let dir = root.join("plugins");
    let changes = rows.as_array().unwrap();
    let retiring = |row: &&Value| matches!(row["kind"].as_str(), Some("disable" | "modDisable"));
    for row in changes
        .iter()
        .filter(retiring)
        .chain(changes.iter().filter(|row| !retiring(row)))
    {
        let target = row["target"].as_str().unwrap();
        if matches!(
            row["kind"].as_str(),
            Some("enable" | "disable" | "modEnable" | "modDisable")
        ) {
            crate::extension_inventory::apply_toggle(root, row)?;
            written(row)?;
            continue;
        }
        let dest = if row["kind"] == "config" {
            config_file(root, target)?
        } else if row["kind"] == "modInstall" {
            let dest = crate::mod_draft::path(root, row)?;
            fs::create_dir_all(root.join("mods")).map_err(|e| e.to_string())?;
            dest
        } else {
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            dir.join(target)
        };
        let digest = row["sha256"].as_str().unwrap();
        let current = optional_hash(&dest)?;
        if current.as_deref() == Some(digest) {
            written(row)?;
            continue;
        }
        if json!(current) != row["baseline"] {
            return Err(format!("{target} 已改变"));
        }
        let mut tmp =
            tempfile::NamedTempFile::new_in(dest.parent().unwrap()).map_err(|e| e.to_string())?;
        if row["kind"] == "config" {
            tmp.write_all(row["after"].as_str().ok_or("缺少配置正文")?.as_bytes())
                .map_err(|e| e.to_string())?;
        } else {
            io::copy(
                &mut fs::File::open(store.join(digest)).map_err(|e| e.to_string())?,
                &mut tmp,
            )
            .map_err(|e| e.to_string())?;
        }
        tmp.as_file().sync_all().map_err(|e| e.to_string())?;
        ylmcl_storage::atomic::publish_replacing_file(tmp, dest).map_err(|e| e.to_string())?;
        written(row)?;
    }
    write_pending(store, &json!([]))?;
    Ok(rows)
}

pub fn templates(store: &Path) -> Result<Value, String> {
    match fs::read(store.join("templates.json")) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| e.to_string()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(e.to_string()),
    }
}
pub fn save_template(store: &Path, name: &str) -> Result<Value, String> {
    if name.trim().is_empty() || name.chars().count() > 60 {
        return Err("模板名称应在 1 至 60 字之间".into());
    }
    let rows = pending(store)?;
    if rows.as_array().unwrap().is_empty() {
        return Err("请先准备维护草稿".into());
    }
    let mut all = templates(store)?;
    if all.get(name).is_none() && all.as_object().is_none_or(|m| m.len() >= 32) {
        return Err("每台服最多保存 32 个维护模板".into());
    }
    all[name] = rows;
    super::service::store(&store.join("templates.json"), &all)?;
    Ok(Value::Null)
}
pub fn load_template(root: &Path, store: &Path, name: &str) -> Result<Value, String> {
    if !pending(store)?.as_array().unwrap().is_empty() {
        return Err("请先处理当前草稿，再载入模板".into());
    }
    let all = templates(store)?;
    let rows = all.get(name).ok_or("模板不存在")?;
    preflight(root, store, rows)?;
    write_pending(store, rows)?;
    Ok(Value::Null)
}
