use std::collections::{BTreeMap, HashSet};

use serde_json::Value;
use ylmcl_contract::CommandError;
use ylmcl_core::{ModpackPlan, VersionGraph};
use ylmcl_orchestrator::zip::PackArchive;

use super::{LocalPack, OverridesDir, MAX_INDEX_BYTES};

pub(super) fn identify(archive: &mut PackArchive) -> Result<Option<LocalPack>, CommandError> {
    let mut roots: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for name in archive.names() {
        let parts: Vec<_> = name.split('/').collect();
        if parts.len() < 3 {
            continue;
        }
        let position = parts.len() - 3;
        if parts[position] != "versions"
            || parts[position + 2] != format!("{}.json", parts[position + 1])
        {
            continue;
        }
        let prefix = if position == 0 {
            String::new()
        } else {
            format!("{}/", parts[..position].join("/"))
        };
        roots
            .entry(prefix)
            .or_default()
            .push((parts[position + 1].into(), name.into()));
    }
    if roots.is_empty() {
        return Ok(None);
    }
    if roots.len() != 1 {
        return Err(CommandError::invalid_argument(
            "客户端压缩包包含多个游戏根目录，请单独打包需要的客户端。",
        ));
    }
    let (prefix, documents) = roots.into_iter().next().expect("one game root");
    let mut graph = VersionGraph::new();
    let mut dependencies = HashSet::new();
    for (id, path) in &documents {
        let bytes = archive.read(path, MAX_INDEX_BYTES).map_err(invalid)?;
        let json: Value = serde_json::from_slice(&bytes).map_err(invalid)?;
        for field in ["inheritsFrom", "jar"] {
            if let Some(parent) = json
                .get(field)
                .and_then(Value::as_str)
                .filter(|parent| *parent != id)
            {
                dependencies.insert(parent.to_owned());
            }
        }
        graph.insert(id, json).map_err(invalid)?;
    }
    let mut leaves = documents
        .iter()
        .filter(|(id, _)| !dependencies.contains(id));
    let Some((version, _)) = leaves.next() else {
        return Err(CommandError::invalid_argument(
            "客户端版本继承关系无效，未找到可启动版本。",
        ));
    };
    if leaves.next().is_some() {
        return Err(CommandError::invalid_argument(
            "客户端压缩包包含多个独立版本，请只保留所需版本及其父版本后导入。",
        ));
    }
    graph.chain(version).map_err(invalid)?;
    Ok(Some(LocalPack {
        plan: ModpackPlan {
            minecraft: version.clone(),
            loader: None,
            files: Vec::new(),
        },
        overrides: OverridesDir {
            pack_icon: None,
            dir: prefix.trim_end_matches('/').into(),
            exclude: Vec::new(),
            prism_patch: None,
            mapped: Vec::new(),
            selected: None,
            memory_mb: None,
            archives: Vec::new(),
        },
        name: Some(version.clone()),
    }))
}

fn invalid(error: impl std::fmt::Display) -> CommandError {
    CommandError::invalid_argument(format!("客户端版本文件无效：{error}"))
}
