//! Fabric's declared nested JARs can supply a required Mod ID. Gather identities
//! and mandatory edges for a trial without unpacking classes or running code.
use crate::zip::{find_zip_entry, PackArchive};
use serde_json::Value;
use std::{collections::BTreeSet, path::Path};
use ylmcl_core::environment::DependencyUnit;

const BUDGET: usize = 32 << 20;
const DESCRIPTOR: usize = 1 << 20;
type EntryReader<'a> = dyn FnMut(&str, usize) -> Result<Option<Vec<u8>>, String> + 'a;
#[derive(Default)]
struct Facts {
    ids: BTreeSet<String>,
    required: BTreeSet<String>,
    consumed: usize,
    visited: usize,
}
impl Facts {
    fn parse(
        &mut self,
        bytes: &[u8],
        side: &str,
        depth: usize,
        read: &mut EntryReader<'_>,
    ) -> Result<(), String> {
        self.visited += 1;
        if depth > 5 || self.visited > 256 {
            return Err("嵌套 Mod 数量或深度超出排查范围".into());
        }
        let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        let applies = v["environment"].as_str().unwrap_or("*");
        if applies != "*" && applies != side {
            if depth == 0 {
                return Err("Mod 声明不适用于此端".into());
            }
            return Ok(());
        }
        self.ids
            .insert(v["id"].as_str().ok_or("缺少 Fabric Mod 标识")?.to_owned());
        if let Some(aliases) = v.get("provides") {
            for alias in aliases.as_array().ok_or("无效的 provides")? {
                self.ids
                    .insert(alias.as_str().ok_or("无效的 Mod 别名")?.into());
            }
        }
        if let Some(deps) = v.get("depends") {
            self.required
                .extend(deps.as_object().ok_or("无效的 depends")?.keys().cloned());
        }
        if let Some(nested) = v.get("jars") {
            for jar in nested.as_array().ok_or("无效的嵌套 JAR 清单")? {
                let name = jar["file"].as_str().ok_or("嵌套 JAR 缺少文件名")?;
                ylmcl_core::SafeRelativePath::parse(name).map_err(|e| e.to_string())?;
                let blob = read(name, BUDGET - self.consumed)?.ok_or("嵌套 JAR 不存在")?;
                self.consumed = self
                    .consumed
                    .checked_add(blob.len())
                    .filter(|v| *v <= BUDGET)
                    .ok_or("嵌套 JAR 过大")?;
                let doc = find_zip_entry(&blob, "fabric.mod.json", DESCRIPTOR)?
                    .ok_or("无法核实嵌套 JAR 的依赖")?;
                self.parse(&doc, side, depth + 1, &mut |n, l| {
                    find_zip_entry(&blob, n, l)
                })?;
            }
        }
        Ok(())
    }
}

pub fn fabric_unit(path: &Path, key: &str, side: &str) -> Result<Option<DependencyUnit>, String> {
    let mut jar = PackArchive::open(path)?;
    let Some(doc) = jar.read_optional("fabric.mod.json", DESCRIPTOR)? else {
        return Ok(None);
    };
    let mut facts = Facts::default();
    facts.parse(&doc, side, 0, &mut |n, limit| jar.read_optional(n, limit))?;
    Ok(Some(DependencyUnit {
        key: key.to_owned(),
        provides: facts.ids.into_iter().collect(),
        requires: Some(facts.required.into_iter().collect()),
    }))
}

/// Read only the descriptor selected by the active loader. Unknown or conditional
/// declarations are not an empty dependency list.
pub fn mod_unit(
    path: &Path,
    key: &str,
    side: &str,
    loader: Option<&str>,
) -> Result<Option<DependencyUnit>, String> {
    if loader == Some("fabric") {
        return fabric_unit(path, key, side);
    }
    let mut jar = PackArchive::open(path)?;
    let mut found = Vec::new();
    for (id, name) in [
        ("fabric", "fabric.mod.json"),
        ("quilt", "quilt.mod.json"),
        ("forge", "META-INF/mods.toml"),
        ("neoforge", "META-INF/neoforge.mods.toml"),
    ] {
        if loader.is_some_and(|l| l != id) {
            continue;
        }
        if let Some(doc) = jar.read_optional(name, DESCRIPTOR)? {
            found.push((id, doc));
        }
    }
    if found.len() != 1 {
        return Ok(None);
    }
    let (id, doc) = found.pop().unwrap();
    if id == "fabric" {
        let mut facts = Facts::default();
        facts.parse(&doc, side, 0, &mut |n, l| jar.read_optional(n, l))?;
        return Ok(Some(DependencyUnit {
            key: key.into(),
            provides: facts.ids.into_iter().collect(),
            requires: Some(facts.required.into_iter().collect()),
        }));
    }
    let mut provides = BTreeSet::new();
    let mut requires = BTreeSet::new();
    if id == "quilt" {
        let v: Value = serde_json::from_slice(&doc).map_err(|e| e.to_string())?;
        let q = &v["quilt_loader"];
        provides.insert(q["id"].as_str().ok_or("缺少 Quilt ID")?.to_owned());
        if q.get("jars").is_some() {
            return Ok(None);
        }
        for item in q["provides"].as_array().into_iter().flatten() {
            provides.insert(
                item.as_str()
                    .or_else(|| item["id"].as_str())
                    .ok_or("无法解释 Quilt 别名")?
                    .to_owned(),
            );
        }
        if let Some(deps) = q.get("depends") {
            for d in deps.as_array().ok_or("未知 Quilt 前置格式")? {
                if d.get("unless").is_some() || d.is_array() {
                    return Ok(None);
                }
                if d["optional"] == true {
                    continue;
                }
                requires.insert(
                    d.as_str()
                        .or_else(|| d["id"].as_str())
                        .ok_or("缺少 Quilt 前置标识")?
                        .to_owned(),
                );
            }
        }
    } else {
        let v: toml::Value = toml::from_str(std::str::from_utf8(&doc).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        for m in v
            .get("mods")
            .and_then(toml::Value::as_array)
            .ok_or("缺少 Forge Mod 列表")?
        {
            provides.insert(
                m.get("modId")
                    .and_then(toml::Value::as_str)
                    .ok_or("缺少 Mod ID")?
                    .to_owned(),
            );
        }
        if jar
            .read_optional("META-INF/jarjar/metadata.json", DESCRIPTOR)?
            .is_some()
        {
            return Ok(None);
        }
        if let Some(deps) = v.get("dependencies") {
            for list in deps.as_table().ok_or("未知 Forge 前置格式")?.values() {
                for d in list.as_array().ok_or("未知 Forge 前置列表")? {
                    let required = d
                        .get("mandatory")
                        .and_then(toml::Value::as_bool)
                        .or_else(|| {
                            d.get("type")
                                .and_then(toml::Value::as_str)
                                .map(|t| t == "required")
                        })
                        .unwrap_or(true);
                    let applies = d.get("side").and_then(toml::Value::as_str).is_none_or(|s| {
                        s.eq_ignore_ascii_case("both") || s.eq_ignore_ascii_case(side)
                    });
                    if required && applies {
                        requires.insert(
                            d.get("modId")
                                .and_then(toml::Value::as_str)
                                .ok_or("缺少前置标识")?
                                .to_owned(),
                        );
                    }
                }
            }
        }
    }
    Ok(Some(DependencyUnit {
        key: key.into(),
        provides: provides.into_iter().collect(),
        requires: Some(requires.into_iter().collect()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    fn jar(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            zip.start_file(
                *name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }
    #[test]
    fn a_nested_api_supplies_aliases_and_contributes_its_own_dependency() {
        let nested=jar(&[("fabric.mod.json",br#"{"id":"module","provides":["alias"],"depends":{"common":"*"},"environment":"client"}"#.to_vec())]);
        let parent = jar(&[
            (
                "fabric.mod.json",
                br#"{"id":"parent","jars":[{"file":"lib/module.jar"}]}"#.to_vec(),
            ),
            ("lib/module.jar", nested),
        ]);
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("parent.jar");
        std::fs::write(&path, parent).unwrap();
        let client = fabric_unit(&path, "parent", "client").unwrap().unwrap();
        assert!(client.provides.contains(&"alias".into()));
        assert_eq!(client.requires.unwrap(), ["common"]);
        let server = fabric_unit(&path, "parent", "server").unwrap().unwrap();
        assert_eq!(server.provides, ["parent"]);
        assert!(server.requires.unwrap().is_empty());
    }
}
