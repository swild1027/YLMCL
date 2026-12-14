//! A catalog Mod is only published by the existing, backed-up maintenance transaction.
use crate::{
    inspect::{self, filename, plain},
    maintenance,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use ylmcl_contract::ServerExtensionChoice;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub(crate) fn target_matches(root: &Path, loader: &str, game: &str) -> Result<(), String> {
    check_target(&inspect::inspect(root)?, loader, game)
}

pub(crate) fn check_target(facts: &Value, loader: &str, game: &str) -> Result<(), String> {
    let ok = match facts["kind"].as_str() {
        Some("Paper") => matches!(loader, "paper" | "spigot" | "bukkit"),
        Some("Bukkit") => loader == "bukkit",
        Some("Fabric") => loader == "fabric",
        Some("Forge") => loader == "forge",
        Some("NeoForge") => loader == "neoforge",
        _ => false,
    };
    if ok && facts["version"] == game {
        Ok(())
    } else {
        Err("服务器入口或版本与所选文件不符。已下载文件保留，未改动服务器。".into())
    }
}

struct Descriptor {
    ids: BTreeSet<String>,
    client: bool,
    name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    depends: Vec<String>,
    authors: Vec<String>,
}

fn descriptor(jar: &Path, loader: &str) -> Result<Option<Descriptor>, String> {
    plain(jar)?;
    let mut archive = zip::ZipArchive::new(std::io::BufReader::with_capacity(
        64 * 1024,
        fs::File::open(jar).map_err(err)?,
    ))
    .map_err(err)?;
    let names: &[&str] = match loader {
        "inventory" => &[
            "fabric.mod.json",
            "META-INF/neoforge.mods.toml",
            "META-INF/mods.toml",
        ],
        "fabric" => &["fabric.mod.json"],
        "forge" => &["META-INF/mods.toml"],
        "neoforge" => &["META-INF/neoforge.mods.toml", "META-INF/mods.toml"],
        _ => return Err("不支持的模组加载器".into()),
    };
    for &name in names {
        let entry = match archive.by_name(name) {
            Ok(e) => e,
            Err(zip::result::ZipError::FileNotFound) => continue,
            Err(e) => return Err(err(e)),
        };
        let mut data = String::new();
        entry.take(524289).read_to_string(&mut data).map_err(err)?;
        if data.len() > 524288 {
            return Err("模组描述文件过大".into());
        }
        let mut ids = BTreeSet::new();
        let mut client = false;
        let (display, version, description, depends, authors);
        if name == "fabric.mod.json" {
            let doc: Value = serde_json::from_str(&data).map_err(err)?;
            ids.insert(doc["id"].as_str().ok_or("缺少 Fabric 模组标识")?.to_owned());
            client = doc["environment"] == "client";
            display = doc["name"].as_str().map(str::to_owned);
            version = doc["version"].as_str().map(str::to_owned);
            authors = doc["authors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| {
                    a.as_str()
                        .or_else(|| a.get("name")?.as_str())
                        .map(str::to_owned)
                })
                .collect();
            description = doc["description"].as_str().map(str::to_owned);
            depends = doc["depends"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(id, _)| id.clone())
                .collect();
        } else {
            let table: toml::Table = data.parse().map_err(err)?;
            let first = table
                .get("mods")
                .and_then(toml::Value::as_array)
                .and_then(|a| a.first());
            let text = |k: &str| {
                first
                    .and_then(|v| v.get(k))
                    .and_then(toml::Value::as_str)
                    .map(str::to_owned)
            };
            display = text("displayName");
            version = text("version").filter(|v| !v.contains("${"));
            description = text("description");
            authors = text("authors").into_iter().collect();
            depends = table
                .get("dependencies")
                .and_then(toml::Value::as_table)
                .into_iter()
                .flat_map(|t| t.values())
                .filter_map(toml::Value::as_array)
                .flatten()
                .filter(|d| {
                    d.get("mandatory").and_then(toml::Value::as_bool) == Some(true)
                        || d.get("type").and_then(toml::Value::as_str) == Some("required")
                })
                .filter_map(|d| d.get("modId")?.as_str().map(str::to_owned))
                .collect();
            for item in table
                .get("mods")
                .and_then(toml::Value::as_array)
                .ok_or("缺少模组列表")?
            {
                ids.insert(
                    item.get("modId")
                        .and_then(toml::Value::as_str)
                        .ok_or("缺少模组标识")?
                        .to_owned(),
                );
            }
        }
        if ids.is_empty()
            || ids.iter().any(|id| {
                id.is_empty()
                    || id.len() > 128
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            })
        {
            return Err("模组标识无效".into());
        }
        return Ok(Some(Descriptor {
            ids,
            client,
            name: display,
            version,
            description,
            depends,
            authors,
        }));
    }
    Ok(None)
}

/// One observation per maintenance validation. Only staging an install
/// needs disabled names and the strict replacement identity check.
#[derive(Default)]
pub(crate) struct Inventory {
    files: std::collections::BTreeMap<String, (String, BTreeSet<String>)>,
    owners: std::collections::BTreeMap<String, Vec<String>>,
}

/// Restoring overwrites only the named active paths. Other providers survive.
pub(crate) fn check_restore(
    root: &Path,
    source: &Path,
    names: &BTreeSet<String>,
) -> Result<(), String> {
    let kind = inspect::inspect(root)?["kind"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    let loader = match kind.as_str() {
        "forge" | "neoforge" | "fabric" => kind.as_str(),
        _ => "inventory",
    };
    let current = Inventory::scan(root, loader, false)?;
    let replacing: BTreeSet<_> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
    if replacing.len() != names.len() {
        return Err("备份中存在仅大小写不同的模组文件".into());
    }
    let mut pending = std::collections::BTreeMap::new();
    for name in names {
        let key = name.to_ascii_lowercase();
        let inactive = root.join("mods").join(format!("{name}.disabled"));
        if inactive.try_exists().map_err(err)?
            || current
                .files
                .get(&key)
                .is_some_and(|(actual, _)| actual != name)
        {
            return Err(format!(
                "恢复 mods/{name} 与现有停用文件或大小写不同的同名文件冲突，请先整理"
            ));
        }
        // Legacy JARs without readable metadata can still be restored.
        if let Ok(Some(d)) = descriptor(&source.join("mods").join(name), loader) {
            for id in d.ids {
                current
                    .check_enable(name, &id, &replacing)
                    .map_err(|e| format!("无法恢复 {name}：{e}"))?;
                if let Some(other) = pending.insert(id.clone(), name) {
                    return Err(format!("恢复后 {name} 和 {other} 同时提供 {id}"));
                }
            }
        }
    }
    Ok(())
}

impl Inventory {
    pub(crate) fn scan(root: &Path, loader: &str, install: bool) -> Result<Self, String> {
        let dir = root.join("mods");
        let mut result = Self::default();
        if !dir.try_exists().map_err(err)? {
            return Ok(result);
        }
        plain(&dir)?;
        for entry in fs::read_dir(&dir).map_err(err)? {
            let entry = entry.map_err(err)?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "无法识别模组文件名")?;
            let key = name.to_ascii_lowercase();
            if !(key.ends_with(".jar") || install && key.ends_with(".jar.disabled")) {
                continue;
            }
            let ids = match descriptor(&entry.path(), loader) {
                Ok(Some(d)) => d.ids,
                Err(e) if install => return Err(e),
                _ => BTreeSet::new(),
            };
            for id in &ids {
                result
                    .owners
                    .entry(id.clone())
                    .or_default()
                    .push(key.clone());
            }
            if result.files.insert(key, (name, ids)).is_some() {
                return Err("存在仅大小写不同的模组文件，请先整理".into());
            }
        }
        Ok(result)
    }

    pub(crate) fn check_enable(
        &self,
        target: &str,
        id: &str,
        retiring: &BTreeSet<String>,
    ) -> Result<(), String> {
        for key in self.owners.get(id).into_iter().flatten() {
            if !key.ends_with(".disabled")
                && !target.eq_ignore_ascii_case(key)
                && !retiring.contains(key)
            {
                return Err(format!(
                    "模组 {id} 已由 {} 提供，请在同一次维护中停用旧文件",
                    self.files[key].0
                ));
            }
        }
        Ok(())
    }

    fn destination(&self, incoming: &str, ids: &BTreeSet<String>) -> Result<String, String> {
        let mut existing = None;
        for key in ids
            .iter()
            .flat_map(|id| self.owners.get(id).into_iter().flatten())
        {
            if key.ends_with(".disabled") || existing.is_some_and(|old| old != key) {
                return Err("同一模组存在多个副本或已被停用，请先整理 mods 目录。".into());
            }
            if &self.files[key].1 != ids {
                return Err("新旧 JAR 所含模组不同，不能自动覆盖".into());
            }
            existing = Some(key);
        }
        let incoming_key = incoming.to_ascii_lowercase();
        if self.files.contains_key(&incoming_key) && existing != Some(&incoming_key) {
            return Err("同名 JAR 属于其他模组，未覆盖".into());
        }
        Ok(existing.map_or_else(|| incoming.to_owned(), |key| self.files[key].0.clone()))
    }
}
pub(crate) fn path(root: &Path, row: &Value) -> Result<PathBuf, String> {
    let name = row["target"]
        .as_str()
        .and_then(|p| p.strip_prefix("mods/"))
        .filter(|n| filename(n) && n.to_ascii_lowercase().ends_with(".jar"))
        .ok_or("无效的模组维护目标")?;
    let dir = root.join("mods");
    if dir.try_exists().map_err(err)? {
        plain(&dir)?;
    }
    Ok(dir.join(name))
}
pub(crate) fn preflight(
    root: &Path,
    store: &Path,
    row: &Value,
    inventory: &Inventory,
) -> Result<(), String> {
    let loader = crate::service::field(row, "loader")?;
    let incoming = crate::service::field(row, "sourceFile")?;
    let dest = path(root, row)?;
    let digest = row["sha256"]
        .as_str()
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("无效内容校验值")?;
    let payload = store.join(digest);
    if maintenance::optional_hash(&payload)?.as_deref() != Some(digest) {
        return Err("模组草稿的内容已改变".into());
    }
    let Descriptor { ids, client, .. } = descriptor(&payload, loader)?.ok_or("模组描述不存在")?;
    if client
        || row["modIds"] != json!(ids)
        || dest.file_name().and_then(|s| s.to_str())
            != Some(inventory.destination(incoming, &ids)?.as_str())
    {
        return Err("模组安装位置已改变，请重新准备草稿".into());
    }
    let current = maintenance::optional_hash(&dest)?;
    if current.as_deref() != Some(digest) && json!(current) != row["baseline"] {
        return Err("目录中的模组在准备草稿之后已变化".into());
    }
    Ok(())
}
pub(crate) fn stage(
    root: &Path,
    store: &Path,
    jar: &Path,
    choice: ServerExtensionChoice,
) -> Result<Value, String> {
    target_matches(root, &choice.loader, &choice.game_version)?;
    if !filename(&choice.file_name) || !choice.file_name.to_ascii_lowercase().ends_with(".jar") {
        return Err("期望来源提供的 JAR 文件名".into());
    }
    if jar.file_name().and_then(|s| s.to_str()) != Some(&choice.file_name) {
        return Err("文件名与下载回执不符".into());
    }
    if matches!(choice.loader.as_str(), "paper" | "bukkit" | "spigot") {
        return maintenance::stage_plugin(root, store, jar, Some(&choice));
    }
    stage_mod(
        root,
        store,
        jar,
        &choice.file_name,
        &choice.loader,
        &choice.game_version,
        Some(&choice),
    )
}

pub(crate) fn stage_local(root: &Path, store: &Path, jar: &Path) -> Result<Value, String> {
    let facts = inspect::inspect(root)?;
    let loader = facts["kind"].as_str().unwrap_or("").to_ascii_lowercase();
    if matches!(loader.as_str(), "paper" | "bukkit") {
        return maintenance::stage(root, store, jar);
    }
    if !matches!(loader.as_str(), "fabric" | "forge" | "neoforge") {
        return Err("未确认这台服支持插件或模组 JAR，可以只下载到本机。".into());
    }
    let game = facts["version"]
        .as_str()
        .ok_or("未能识别游戏版本，不能准备模组变更")?;
    let name = jar
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| filename(s) && s.to_ascii_lowercase().ends_with(".jar"))
        .ok_or("需要普通 JAR 文件")?;
    stage_mod(root, store, jar, name, &loader, game, None)
}

fn stage_mod(
    root: &Path,
    store: &Path,
    jar: &Path,
    file_name: &str,
    loader: &str,
    game: &str,
    choice: Option<&ServerExtensionChoice>,
) -> Result<Value, String> {
    plain(jar)?;
    fs::create_dir_all(store).map_err(err)?;
    let temp = tempfile::tempdir_in(store).map_err(err)?;
    let copy = temp.path().join(file_name);
    fs::copy(jar, &copy).map_err(err)?;
    if let Some(choice) = choice {
        if ylmcl_storage::sha1_file_blocking(&copy).map_err(err)? != choice.sha1 {
            return Err("文件校验不符，请重新下载".into());
        }
    }
    let Descriptor { ids, client, .. } =
        descriptor(&copy, loader)?.ok_or("JAR 未包含所选加载器的模组描述")?;
    if client {
        return Err("模组自述仅适用于客户端，未加入维护".into());
    }
    let file = Inventory::scan(root, loader, true)?.destination(file_name, &ids)?;
    let target = format!("mods/{file}");
    let baseline = maintenance::optional_hash(&root.join("mods").join(&file))?;
    let digest = maintenance::optional_hash(&copy)?.ok_or("下载文件不存在")?;
    let mut rows = maintenance::pending(store)?;
    let arr = rows.as_array_mut().ok_or("无效维护草稿")?;
    if arr.iter().any(|r| {
        r["target"]
            .as_str()
            .is_some_and(|t| t.eq_ignore_ascii_case(&target))
            && (r["kind"] != "modInstall" || r["sha256"] != digest)
    }) {
        return Err("该模组已有不同的待执行改动，请先撤回原计划。".into());
    }
    for other in arr.iter().filter(|r| r["kind"] == "modInstall") {
        let old: BTreeSet<String> = serde_json::from_value(other["modIds"].clone()).map_err(err)?;
        if (!old.is_disjoint(&ids)
            || other["target"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(&target)))
            && old != ids
        {
            return Err("维护草稿中已有冲突的模组".into());
        }
    }
    arr.retain(|r| r["kind"] != "modInstall" || r["modIds"] != json!(ids));
    let blob = store.join(&digest);
    if !blob.exists() {
        fs::rename(&copy, blob).map_err(err)?;
    }
    arr.push(json!({"kind":"modInstall","name":ids.iter().cloned().collect::<Vec<_>>().join(", "),"target":target,"sha256":digest,"baseline":baseline,"modIds":ids,"choice":choice,"loader":loader,"gameVersion":game,"sourceFile":file_name}));
    maintenance::write_pending(store, &rows)?;
    Ok(rows)
}

pub(crate) fn mod_info(path: &Path, loader: &str) -> Result<Value, String> {
    let d = descriptor(path, loader)?.ok_or("没有找到此加载器的模组描述")?;
    let name = d
        .name
        .unwrap_or_else(|| d.ids.iter().cloned().collect::<Vec<_>>().join("、"));
    Ok(
        json!({"name":name,"version":d.version,"authors":d.authors,"description":d.description,"modIds":d.ids,"depends":d.depends,"clientOnly":d.client}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn jar(path: &Path, entries: &[(&str, &str)]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, text) in entries {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }
    fn core(root: &Path, version: &str) {
        jar(
            &root.join("server.jar"),
            &[
                (
                    "META-INF/MANIFEST.MF",
                    "Main-Class: net.fabricmc.installer.ServerLauncher\n",
                ),
                (
                    "install.properties",
                    &format!("game-version={version}\nfabric-loader-version=0.16.0\n"),
                ),
            ],
        );
    }
    fn choice(path: &Path, loader: &str) -> ServerExtensionChoice {
        ServerExtensionChoice {
            source: Default::default(),
            project_id: "project".into(),
            file_id: "release".into(),
            game_version: "1.20.1".into(),
            loader: loader.into(),
            sha1: ylmcl_storage::sha1_file_blocking(path).unwrap(),
            file_name: path.file_name().unwrap().to_str().unwrap().into(),
        }
    }
    #[test]
    fn curseforge_draft_keeps_source_without_writing_live_mods() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let store = tmp.path().join("maintenance");
        let file = tmp.path().join("download/mod.jar");
        core(&root, "1.20.1");
        jar(
            &file,
            &[("fabric.mod.json", r#"{"id":"sample","environment":"*"}"#)],
        );
        let mut selected = choice(&file, "fabric");
        selected.source = ylmcl_contract::ResourceSource::CurseForge;
        let rows = stage(&root, &store, &file, selected).unwrap();
        assert_eq!(rows[0]["choice"]["source"], "curseforge-v1");
        assert!(!root.join("mods/mod.jar").exists());
    }

    #[test]
    fn mod_download_is_a_reviewable_draft_with_identity_and_retry_guards() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let store = tmp.path().join("maintenance");
        let file = tmp.path().join("download/new.jar");
        core(&root, "1.20.1");
        jar(
            &file,
            &[("fabric.mod.json", r#"{"id":"example","environment":"*"}"#)],
        );
        let old = root.join("mods/previous-name.jar");
        jar(
            &old,
            &[("fabric.mod.json", r#"{"id":"example","version":"old"}"#)],
        );
        let before = fs::read(&old).unwrap();
        let rows = stage(&root, &store, &file, choice(&file, "fabric")).unwrap();
        assert_eq!(rows[0]["target"], "mods/previous-name.jar");
        assert_eq!(fs::read(&old).unwrap(), before);
        assert_eq!(
            stage(&root, &store, &file, choice(&file, "fabric")).unwrap(),
            rows
        );
        let plan = maintenance::pending_plan(&store).unwrap();
        let revision = plan["revision"].as_str().unwrap();
        core(&root, "1.21.1");
        assert!(maintenance::validate(&root, &store, revision).is_err());
        core(&root, "1.20.1");
        assert!(maintenance::apply(&root, &store, revision, |_| Err(
            "simulated interruption".into()
        ))
        .is_err());
        maintenance::apply(&root, &store, revision, |_| Ok(())).unwrap();
        assert_eq!(fs::read(&old).unwrap(), fs::read(&file).unwrap());
        assert!(!root.join("mods/new.jar").exists());
        fs::rename(&old, root.join("mods/old.jar.disabled")).unwrap();
        assert!(stage(&root, &store, &file, choice(&file, "fabric")).is_err());
        jar(
            &file,
            &[(
                "fabric.mod.json",
                r#"{"id":"different","environment":"client"}"#,
            )],
        );
        assert!(stage(&root, &store, &file, choice(&file, "fabric")).is_err());
    }
    #[test]
    fn paper_staging_rechecks_server_version_before_maintenance() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let store = tmp.path().join("draft");
        let paper = |v: &str| {
            jar(
                &root.join("paper.jar"),
                &[
                    (
                        "META-INF/MANIFEST.MF",
                        "Main-Class: io.papermc.paperclip.Main\n",
                    ),
                    ("version.json", &format!(r#"{{"id":"{v}"}}"#)),
                ],
            )
        };
        paper("1.20.1");
        let file = tmp.path().join("source/example.jar");
        jar(&file, &[("plugin.yml", "name: Example\nversion: '1'\n")]);
        let paper_api = tmp.path().join("source/paper-only.jar");
        jar(
            &paper_api,
            &[("paper-plugin.yml", "name: PaperOnly\nversion: '1'\n")],
        );
        assert!(stage(&root, &store, &paper_api, choice(&paper_api, "bukkit")).is_err());
        let mut bad = choice(&file, "paper");
        bad.sha1 = "0".repeat(40);
        assert!(stage(&root, &store, &file, bad).is_err());
        stage(&root, &store, &file, choice(&file, "paper")).unwrap();
        let plan = maintenance::pending_plan(&store).unwrap();
        let revision = plan["revision"].as_str().unwrap();
        assert!(!root.join("plugins/example.jar").exists());
        paper("1.21.1");
        assert!(maintenance::validate(&root, &store, revision).is_err());
        paper("1.20.1");
        maintenance::apply(&root, &store, revision, |_| Ok(())).unwrap();
        assert_eq!(
            fs::read(root.join("plugins/example.jar")).unwrap(),
            fs::read(file).unwrap()
        );
    }
    #[test]
    fn local_mod_can_be_imported_disabled_and_enabled_without_replacing_a_duplicate() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let store = tmp.path().join("plans");
        core(&root, "1.20.1");
        let file = tmp.path().join("downloads/local.jar");
        jar(
            &file,
            &[(
                "fabric.mod.json",
                r#"{"id":"local","name":"Local test","description":"A small mod","authors":[{"name":"Test"}]}"#,
            )],
        );
        stage_local(&root, &store, &file).unwrap();
        let plan = || maintenance::pending_plan(&store).unwrap();
        let apply = || {
            maintenance::apply(&root, &store, plan()["revision"].as_str().unwrap(), |_| {
                Ok(())
            })
        };
        apply().unwrap();
        let rows = crate::extension_inventory::inventory(&root, None).unwrap();
        assert_eq!(rows["items"][0]["description"], "A small mod");
        let toggle = |enable: bool| {
            crate::extension_inventory::stage_toggle(
                &root,
                &store,
                &json!({"target":"mods/local.jar","revision":plan()["revision"],"enable":enable}),
            )
        };
        toggle(false).unwrap();
        apply().unwrap();
        assert_eq!(
            fs::read(root.join("mods/local.jar.disabled")).unwrap(),
            fs::read(&file).unwrap()
        );
        let duplicate = root.join("mods/duplicate.jar");
        fs::copy(&file, &duplicate).unwrap();
        toggle(true).unwrap(); // An incomplete draft may still get a matching disable.
        assert!(apply().is_err());
        assert!(!root.join("mods/local.jar").exists());
        fs::remove_file(duplicate).unwrap();
        apply().unwrap();
        assert_eq!(
            fs::read(root.join("mods/local.jar")).unwrap(),
            fs::read(file).unwrap()
        );
    }
    #[test]
    fn mod_switch_is_decided_by_final_providers_in_both_orders() {
        for reverse in [false, true] {
            let t = tempfile::tempdir().unwrap();
            let root = t.path().join("root");
            let store = t.path().join("draft");
            core(&root, "1.20.1");
            for name in ["first.jar", "second.jar.disabled"] {
                jar(
                    &root.join("mods").join(name),
                    &[("fabric.mod.json", r#"{"id":"same"}"#)],
                );
            }
            let vault = t.path().join("vault");
            let snap = crate::backup::backup(&root, &vault).unwrap();
            let id = snap["id"].as_str().unwrap();
            let scope = serde_json::from_value(json!({"world":false,"config":true})).unwrap();
            let before = crate::rollback::preview(&root, &vault, id, scope).unwrap();
            let mut rows = [("mods/first.jar", false), ("mods/second.jar", true)];
            if reverse {
                rows.reverse();
            }
            for (target, enable) in rows {
                crate::extension_inventory::stage_toggle(&root,&store,&json!({"target":target,"enable":enable,"revision":maintenance::pending_plan(&store).unwrap()["revision"]})).unwrap();
            }
            maintenance::apply(
                &root,
                &store,
                maintenance::pending_plan(&store).unwrap()["revision"]
                    .as_str()
                    .unwrap(),
                |_| Ok(()),
            )
            .unwrap();
            assert!(root.join("mods/first.jar.disabled").is_file());
            assert!(root.join("mods/second.jar").is_file());
            assert!(crate::rollback::preview(&root, &vault, id, scope).is_err());
            std::fs::rename(root.join("mods/first.jar.disabled"), t.path().join("away")).unwrap();
            let error = crate::rollback::preview(&root, &vault, id, scope).unwrap_err();
            assert!(error.contains("second.jar"), "{error}");
            assert!(crate::rollback::apply(
                &root,
                &store,
                &vault,
                id,
                scope,
                before["token"].as_str().unwrap()
            )
            .is_err());
            assert!(!root.join("mods/first.jar").exists());
            assert!(root.join("mods/second.jar").exists());
        }
    }
    #[test]
    fn forge_metadata_reads_all_ids_and_keeps_loaders_separate() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("multi.jar");
        let toml = "[[mods]]\nmodId='first'\n[[mods]]\nmodId='second'\n";
        for (loader, metadata) in [
            ("forge", "META-INF/mods.toml"),
            ("neoforge", "META-INF/neoforge.mods.toml"),
        ] {
            jar(&path, &[(metadata, toml)]);
            let ids = descriptor(&path, loader).unwrap().unwrap().ids;
            assert_eq!(
                ids,
                BTreeSet::from(["first".to_owned(), "second".to_owned()])
            );
            assert!(descriptor(&path, "fabric").unwrap().is_none());
        }
    }
    #[test]
    fn hangar_stage_checks_publisher_digest_and_target_without_installing() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let store = tmp.path().join("draft");
        let file = tmp.path().join("download").join("sample.jar");
        jar(
            &root.join("server.jar"),
            &[
                (
                    "META-INF/MANIFEST.MF",
                    "Main-Class: io.papermc.paperclip.Main\n",
                ),
                ("version.json", r#"{"id":"1.21.1"}"#),
            ],
        );
        jar(
            &file,
            &[(
                "plugin.yml",
                "name: Sample\nversion: 1.0\nmain: org.example.Sample\n",
            )],
        );
        let digest = crate::maintenance::optional_hash(&file).unwrap().unwrap();
        let mut saved = ylmcl_contract::HangarSavedExtension {
            hangar: ylmcl_contract::HangarPluginSelection {
                project_id: "sample".into(),
                version: "1.0".into(),
                game_version: Some("1.21.1".into()),
            },
            file_name: "sample.jar".into(),
            sha1: ylmcl_storage::sha1_file_blocking(&file).unwrap(),
            sha256: "0".repeat(64),
        };
        assert!(crate::maintenance::stage_hangar_file(&root, &store, &file, &saved).is_err());
        saved.sha256 = digest;
        let row = crate::maintenance::stage_hangar_file(&root, &store, &file, &saved).unwrap();
        assert_eq!(row[0]["choice"]["hangar"]["project_id"], "sample");
        assert!(!root.join("plugins/sample.jar").exists());
        saved.hangar.game_version = Some("1.20.1".into());
        assert!(crate::maintenance::stage_hangar_file(&root, &store, &file, &saved).is_err());
    }
}
