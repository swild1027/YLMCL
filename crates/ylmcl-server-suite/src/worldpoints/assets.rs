use super::*;

pub(super) const LEDGER: &str = "config/beconomy/user";
pub(super) const STAGED: &str = ".ylmcl-beconomy-users";

// The tag lives in the encrypted snapshot, not a synthetic file in user data.
pub(super) const ABSENT: &str = "ylmcl-presence:absent";
pub(super) const EMPTY: &str = "ylmcl-presence:empty";
pub(super) const PRESENT: &str = "ylmcl-presence:present";

pub(super) enum Entry {
    Tree(Box<rustic_core::repofile::Node>),
    Empty,
    LegacyEmpty,
    Absent,
}

impl Member<'_> {
    pub(super) fn read(
        &self,
        repo: &Repository<rustic_core::IndexedFullStatus>,
        snap: &rustic_core::repofile::SnapshotFile,
        point: &str,
    ) -> Result<Entry> {
        if snap.label != format!("{TAG}{point}")
            || !snap.paths.iter().map(String::as_str).eq([self.source])
        {
            return Err("内部快照身份或路径不符".into());
        }
        if self.asset {
            let mut tags = snap
                .tags
                .iter()
                .filter(|s| s.starts_with("ylmcl-presence:"));
            let state = tags.next().map(String::as_str);
            let stats = snap
                .summary
                .as_ref()
                .filter(|s| s.error_count == 0)
                .ok_or("缺少完整的资产快照统计")?;
            if tags.next().is_some() {
                return Err("资产存在性标记冲突".into());
            }
            // rustic omits the virtual as_path node for a genuinely empty
            // source. Require the authenticated empty root AND matching stats;
            // never downgrade a missing node, pack or damaged tree to empty.
            if repo.get_tree(&snap.tree).map_err(err)?.nodes.is_empty() {
                if stats.total_files_processed != 0
                    || stats.total_bytes_processed != 0
                    || stats.total_dirs_processed != 1
                {
                    return Err("空资产快照统计不符".into());
                }
                return match state {
                    Some(ABSENT) => Ok(Entry::Absent),
                    Some(EMPTY) => Ok(Entry::Empty),
                    None => Ok(Entry::LegacyEmpty),
                    _ => Err("资产快照缺少目录".into()),
                };
            }
            if !matches!(state, None | Some(PRESENT)) {
                return Err("资产快照内容与标记不符".into());
            }
        }
        let node = repo
            .node_from_snapshot_and_path(snap, self.source)
            .map_err(err)?;
        if !node.is_dir() {
            return Err("快照成员不是目录".into());
        }
        Ok(Entry::Tree(Box::new(node)))
    }
}

/// A balance ledger is player data, even though BEconomy stores it under config.
/// Classify by its known root regardless of the current database setting: an old
/// or temporarily inactive ledger still belongs to players.
pub(crate) fn is_beconomy_ledger<'a>(parts: impl IntoIterator<Item = &'a str>) -> bool {
    let mut parts = parts.into_iter();
    LEDGER.split('/').all(|expected| {
        parts
            .next()
            .is_some_and(|actual| actual.eq_ignore_ascii_case(expected))
    })
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum ScopeSource {
    Runtime,
    StoppedConfig,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Scope {
    pub cobblemon: Pokemon,
    pub beconomy: Economy,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Pokemon {
    #[default]
    None,
    Nbt,
    Json,
    Mongodb,
    Unknown,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Economy {
    #[default]
    None,
    LocalJson,
    Sqlite,
    Mysql,
    Postgresql,
    Mongodb,
    Unknown,
}

// Read only the storage selectors. Never persist a connection URI or config JSON.
fn config(root: &Path, path: &str) -> Option<Value> {
    let rel = Path::new(path);
    match crate::rollback::item(root, rel) {
        Ok(None) => None,
        Ok(Some(meta)) if meta.is_file() && meta.len() <= 4 * 1024 * 1024 => Some(
            fs::read(root.join(rel))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or(Value::Null),
        ),
        _ => Some(Value::Null),
    }
}
pub(super) fn configured(root: &Path) -> Scope {
    let cobblemon = match config(root, "config/cobblemon/main.json") {
        None => Pokemon::None,
        Some(v) => match v["storageFormat"].as_str() {
            Some("nbt") => Pokemon::Nbt,
            Some("json") => Pokemon::Json,
            Some("mongodb") => Pokemon::Mongodb,
            _ => Pokemon::Unknown,
        },
    };
    let beconomy = match config(root, "config/beconomy/config.json") {
        None if !matches!(crate::rollback::item(root, Path::new(LEDGER)), Ok(None)) => {
            Economy::Unknown
        }
        None => Economy::None,
        Some(v) => match (v["localSave"].as_bool(), v["databaseSave"].as_bool()) {
            (Some(true), Some(false)) => Economy::LocalJson,
            (Some(false), Some(true)) => match v["database"]["type"]
                .as_str()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "sqlite" => Economy::Sqlite,
                "mysql" => Economy::Mysql,
                "mongodb" => Economy::Mongodb,
                "postgresql" => Economy::Postgresql,
                _ => Economy::Unknown,
            },
            _ => Economy::Unknown,
        },
    };
    Scope {
        cobblemon,
        beconomy,
    }
}
impl Scope {
    pub(super) fn local_pokemon(&self) -> bool {
        matches!(self.cobblemon, Pokemon::Nbt | Pokemon::Json)
    }
    pub(super) fn needs_notice(&self) -> bool {
        matches!(self.cobblemon, Pokemon::Unknown | Pokemon::Mongodb)
            || !matches!(self.beconomy, Economy::LocalJson | Economy::None)
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    pub world: bool,
    pub pokemon: bool,
    pub balance: bool,
}

pub(super) fn check_users(path: &Path) -> Result<()> {
    for e in fs::read_dir(path).map_err(err)? {
        let e = e.map_err(err)?;
        let file = e.file_name();
        let name = file.to_str().unwrap_or("");
        let uuid = name.strip_suffix(".json").unwrap_or("");
        if uuid.len() != 36
            || !uuid.bytes().enumerate().all(|(i, c)| {
                if [8, 13, 18, 23].contains(&i) {
                    c == b'-'
                } else {
                    c.is_ascii_hexdigit()
                }
            })
            || !inspect::plain(&e.path())?.is_file()
        {
            return Err("余额目录含非标准玩家文件，未读写该账本。".into());
        }
    }
    Ok(())
}
