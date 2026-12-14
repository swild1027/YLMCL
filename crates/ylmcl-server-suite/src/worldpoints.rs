//! One private rustic repository per registered server. A point becomes visible only
//! after all of its worlds have been captured. Full maintenance snapshots stay separate.
use crate::{inspect, service::field};
use rustic_core::{
    repofile::MasterKey, BackupOptions, ConfigOptions, Credentials, KeyOptions, LsOptions,
    OpenStatus, PathList, PruneOptions, Repository, SnapshotOptions,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use ylmcl_history::local_repository;
use ylmcl_storage::FileLease;

pub(crate) use assets::is_beconomy_ledger;
pub(crate) use portable::export_history;
pub(crate) use recovery::{add_recovery_key, recovery_keys, remove_recovery_key};

type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
const TAG: &str = "ylmcl-worldpoint:";
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Point {
    id: String,
    name: String,
    created_at: u64,
    created_at_ms: u64,
    worlds: BTreeMap<String, String>,
    logical_bytes: u64,
    added_packed_bytes: u64,
    file_count: u64,
    #[serde(default)]
    asset_scope: Option<assets::Scope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asset_scope_source: Option<assets::ScopeSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pokemon_world: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ledger_snapshot: Option<String>,
    // Partial points never masquerade as worlds, including for older readers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asset_only: Option<assets::Selection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pokemon_snapshot: Option<String>,
    // Historical points remain readable, but cannot impersonate a new live save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    save_proof: Option<String>,
}

struct Member<'a> {
    source: &'a str,
    target: std::borrow::Cow<'a, str>,
    snapshot: &'a str,
    asset: bool,
}

impl Point {
    fn members(&self) -> impl Iterator<Item = Member<'_>> {
        self.worlds
            .iter()
            .map(|(name, snapshot)| Member {
                source: name,
                target: name.as_str().into(),
                snapshot,
                asset: false,
            })
            .chain(self.pokemon_snapshot.iter().zip(&self.pokemon_world).map(
                |(snapshot, world)| Member {
                    source: "pokemon",
                    target: format!("{world}/pokemon").into(),
                    snapshot,
                    asset: true,
                },
            ))
            .chain(self.ledger_snapshot.iter().map(|snapshot| Member {
                source: assets::STAGED,
                target: assets::LEDGER.into(),
                snapshot,
                asset: true,
            }))
    }
}
fn valid_id(id: &str, n: usize) -> bool {
    id.len() == n && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn lock(dir: &Path, shared: bool) -> Result<FileLease> {
    FileLease::try_acquire(&dir.join("worldpoints.lease"), shared)
        .map_err(err)?
        .ok_or_else(|| "回退点仓库正在使用，请稍后再试。".into())
}
#[cfg(windows)]
fn seal(v: &[u8]) -> Result<Vec<u8>> {
    ylmcl_storage::user_secret::protect(v)
}
#[cfg(windows)]
fn unseal(v: &[u8]) -> Result<Vec<u8>> {
    ylmcl_storage::user_secret::unprotect(v)
}
// The shipped manager is Windows-only. On other platforms no plaintext key is created.
#[cfg(not(windows))]
fn seal(_: &[u8]) -> Result<Vec<u8>> {
    Err("当前平台没有受保护的回退点密钥存储".into())
}
#[cfg(not(windows))]
fn unseal(_: &[u8]) -> Result<Vec<u8>> {
    Err("当前平台没有受保护的回退点密钥存储".into())
}

fn repo_at(dir: &Path, init: bool) -> Result<Repository<OpenStatus>> {
    let repo = local_repository(&dir.join("chunks"))?;
    let keyfile = dir.join("repository.key");
    if init {
        let key = MasterKey::new();
        let mut f = fs::File::create_new(keyfile).map_err(err)?;
        f.write_all(&seal(&serde_json::to_vec(&key).map_err(err)?)?)
            .and_then(|()| f.sync_all())
            .map_err(err)?;
        repo.init(
            &Credentials::Masterkey(key),
            &KeyOptions::default(),
            &ConfigOptions::default(),
        )
        .map_err(err)
    } else {
        inspect::plain(&keyfile)?;
        let key =
            serde_json::from_slice(&unseal(&fs::read(keyfile).map_err(err)?)?).map_err(err)?;
        repo.open(&Credentials::Masterkey(key)).map_err(err)
    }
}
fn vault(dir: &Path) -> PathBuf {
    dir.join("worldpoints")
}
fn ensure(dir: &Path) -> Result<PathBuf> {
    let vault = vault(dir);
    if !vault.try_exists().map_err(err)? {
        let stage = tempfile::tempdir_in(dir).map_err(err)?;
        fs::create_dir(stage.path().join("points")).map_err(err)?;
        drop(repo_at(stage.path(), true)?);
        fs::rename(stage.path(), &vault).map_err(err)?;
    }
    inspect::plain(&vault)?;
    Ok(vault)
}
fn bytes(dir: &Path) -> Result<u64> {
    inspect::plain(dir)?;
    let mut total = 0;
    for item in fs::read_dir(dir).map_err(err)? {
        let p = item.map_err(err)?.path();
        let m = inspect::plain(&p)?;
        total += if m.is_dir() { bytes(&p)? } else { m.len() };
    }
    Ok(total)
}
fn point_file(vault: &Path, id: &str) -> Result<PathBuf> {
    if !valid_id(id, 32) {
        return Err("回退点编号无效".into());
    }
    Ok(vault.join("points").join(format!("{id}.json")))
}
fn read_point(vault: &Path, id: &str) -> Result<Point> {
    let file = point_file(vault, id)?;
    inspect::plain(&file)?;
    let p: Point = serde_json::from_slice(&fs::read(file).map_err(err)?).map_err(err)?;
    let valid_scope = match p.asset_only {
        None => {
            !p.worlds.is_empty()
                && p.pokemon_snapshot.is_none()
                && p.pokemon_world
                    .as_ref()
                    .is_none_or(|name| p.worlds.contains_key(name))
        }
        Some(parts) => {
            !parts.world
                && (parts.pokemon || parts.balance)
                && p.worlds.is_empty()
                && parts.pokemon == p.pokemon_snapshot.is_some()
                && parts.pokemon == p.pokemon_world.is_some()
                && p.pokemon_world
                    .as_deref()
                    .is_none_or(|w| inspect::filename(w) && !w.eq_ignore_ascii_case("config"))
                && p.pokemon_snapshot
                    .as_deref()
                    .is_none_or(|v| valid_id(v, 64))
                && (!parts.pokemon
                    || p.asset_scope
                        .as_ref()
                        .is_some_and(assets::Scope::local_pokemon))
                && parts.balance == p.ledger_snapshot.is_some()
        }
    };
    if p.id != id
        || !valid_scope
        || has_ledger(&p) != p.ledger_snapshot.is_some()
        || p.ledger_snapshot
            .as_ref()
            .is_some_and(|s| !valid_id(s, 64) || !has_ledger(&p))
        || (has_ledger(&p)
            && p.worlds.keys().any(|k| {
                k.eq_ignore_ascii_case("config") || k.eq_ignore_ascii_case(assets::STAGED)
            }))
        || p.worlds
            .iter()
            .any(|(k, v)| !inspect::filename(k) || !valid_id(v, 64))
    {
        return Err("回退点记录不完整".into());
    }
    Ok(p)
}
fn points(vault: &Path) -> Result<Vec<Point>> {
    let mut rows = Vec::new();
    for item in fs::read_dir(vault.join("points")).map_err(err)? {
        let p = item.map_err(err)?.path();
        if p.extension().is_some_and(|e| e == "json") {
            rows.push(read_point(
                vault,
                p.file_stem().and_then(|s| s.to_str()).ok_or("无效记录")?,
            )?);
        }
    }
    rows.sort_by_cached_key(|p| std::cmp::Reverse((p.created_at_ms, p.id.clone())));
    Ok(rows)
}
pub fn list(dir: &Path) -> Result<Value> {
    let _lock = lock(dir, true)?;
    let vault = vault(dir);
    if !vault.try_exists().map_err(err)? {
        return Ok(
            json!({"points":[],"repositoryBytes":0,"historyExport":true,"historyRecoveryKeys":true}),
        );
    }
    Ok(
        json!({"points":points(&vault)?,"repositoryBytes":bytes(&vault)?,"historyExport":true,"historyRecoveryKeys":true}),
    )
}
// Disallow junctions and non-regular sources explicitly rather than restoring links later.
fn validate_source(path: &Path) -> Result<()> {
    let meta = inspect::plain(path)?;
    if meta.is_file() {
        return Ok(());
    }
    if !meta.is_dir() {
        return Err(format!("不能保存特殊文件 {}", path.display()));
    }
    for child in fs::read_dir(path).map_err(err)? {
        let child = child.map_err(err)?;
        if !child.file_name().to_str().is_some_and(inspect::filename) {
            return Err("无法安全保存世界中的文件名".into());
        }
        validate_source(&child.path())?;
    }
    Ok(())
}
pub fn capture(dir: &Path, root: &Path, req: &Value) -> Result<Value> {
    let _lock = lock(dir, false)?;
    capture_scoped(
        dir,
        root,
        req,
        None,
        Some(assets::configured(root)),
        None,
        None,
    )
}
fn has_ledger(p: &Point) -> bool {
    p.asset_only.is_none_or(|parts| parts.balance)
        && p.asset_scope
            .as_ref()
            .is_some_and(|s| s.beconomy == assets::Economy::LocalJson)
}
fn capture_scoped(
    dir: &Path,
    root: &Path,
    req: &Value,
    cut: Option<seal::Cut>,
    scope: Option<assets::Scope>,
    primary: Option<&str>,
    asset_only: Option<assets::Selection>,
) -> Result<Value> {
    let captured_ms = cut.as_ref().map(|view| view.at);
    let id = field(req, "requestId")?;
    if !valid_id(id, 32) {
        return Err("回退点编号无效".into());
    }
    let name = req["name"].as_str().unwrap_or("").trim();
    if name.chars().count() > 80 {
        return Err("回退点名称最多 80 个字符".into());
    }
    let facts = inspect::inspect(root)?;
    let worlds: Vec<String> = serde_json::from_value(facts["worlds"].clone()).map_err(err)?;
    let pokemon_world = if asset_only.is_none_or(|p| p.pokemon)
        && scope.as_ref().is_some_and(|s| s.local_pokemon())
    {
        let primary = primary.unwrap_or(field(&facts, "levelName")?);
        if !worlds.iter().any(|s| s == primary) {
            return Err("无法确认宝可梦所属世界，未创建回退点。".into());
        }
        Some(primary.to_owned())
    } else {
        None
    };
    if worlds.is_empty() && asset_only.is_none() {
        return Err("还没有可识别的世界目录；没有创建空回退点。".into());
    }
    let worlds = if asset_only.is_some() {
        Vec::new()
    } else {
        worlds
    };
    for world in &worlds {
        if !inspect::filename(world) {
            return Err("世界目录无效".into());
        }
        validate_source(&root.join(world))?;
    }
    let vault = ensure(dir)?;
    let record = point_file(&vault, id)?;
    if record.exists() {
        return serde_json::to_value(read_point(&vault, id)?).map_err(err);
    }
    let at = captured_ms.unwrap_or(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(err)?
            .as_millis() as u64,
    );
    let mut point = Point {
        id: id.into(),
        name: name.into(),
        created_at: at / 1000,
        created_at_ms: at,
        worlds: BTreeMap::new(),
        logical_bytes: 0,
        added_packed_bytes: 0,
        file_count: 0,
        asset_scope_source: scope.as_ref().map(|_| {
            if captured_ms.is_some() {
                assets::ScopeSource::Runtime
            } else {
                assets::ScopeSource::StoppedConfig
            }
        }),
        asset_scope: scope,
        pokemon_world,
        ledger_snapshot: None,
        asset_only,
        pokemon_snapshot: None,
        save_proof: None,
    };
    let mut sources: Vec<_> = worlds
        .into_iter()
        .map(|w| (root.join(&w), w, false))
        .collect();
    let mut absent = BTreeSet::new();
    let empty_pokemon;
    if let Some(world) = point
        .pokemon_world
        .as_ref()
        .filter(|_| asset_only.is_some())
    {
        if world.eq_ignore_ascii_case("config") || !inspect::filename(world) {
            return Err("资产世界路径无效".into());
        }
        let rel = Path::new(world).join("pokemon");
        let path = match crate::rollback::item(root, &rel)? {
            Some(m) if m.is_dir() => {
                let path = root.join(&rel);
                validate_source(&path)?;
                path
            }
            Some(_) => return Err("宝可梦数据不是普通目录".into()),
            None => {
                absent.insert("pokemon");
                empty_pokemon = tempfile::tempdir_in(dir).map_err(err)?;
                empty_pokemon.path().to_owned()
            }
        };
        sources.push((path, "pokemon".into(), false));
    }
    let empty_ledger;
    if has_ledger(&point) {
        if sources.iter().any(|(_, w, _)| {
            w.eq_ignore_ascii_case("config") || w.eq_ignore_ascii_case(assets::STAGED)
        }) {
            return Err("世界名与账本还原目录冲突，未发布回退点".into());
        }
        let rel = if captured_ms.is_some() {
            assets::STAGED
        } else {
            assets::LEDGER
        };
        match crate::rollback::item(root, Path::new(rel))? {
            Some(meta) if meta.is_dir() => {
                let path = root.join(rel);
                assets::check_users(&path)?;
                validate_source(&path)?;
                sources.push((path, assets::STAGED.into(), true));
            }
            None => {
                // Even an empty ledger gets a snapshot ID; a missing reference is not a zero balance.
                absent.insert(assets::STAGED);
                empty_ledger = tempfile::tempdir_in(dir).map_err(err)?;
                sources.push((
                    empty_ledger.path().to_path_buf(),
                    assets::STAGED.into(),
                    true,
                ));
            }
            _ => return Err("BEconomy 账本目录不完整，未发布回退点".into()),
        }
    }
    for (path, world, ledger) in sources {
        // Reindex between worlds so identical blobs in different dimensions also share storage.
        let repo = repo_at(&vault, false)?.to_indexed_ids().map_err(err)?;
        let presence = if ledger || asset_only.is_some() {
            Some(if absent.contains(world.as_str()) {
                assets::ABSENT
            } else if fs::read_dir(&path)
                .map_err(err)?
                .next()
                .transpose()
                .map_err(err)?
                .is_none()
            {
                assets::EMPTY
            } else {
                assets::PRESENT
            })
        } else {
            None
        };
        let source: PathList = std::iter::once(path).collect();
        let mut opts = BackupOptions::default().as_path(PathBuf::from(&world));
        // A new staged view is not a continuation of the previous directory.
        // Hash the frozen bytes; rustic still reuses matching repository chunks.
        opts.parent_opts.force = captured_ms.is_some() || ledger || asset_only.is_some();
        opts.parent_opts.group_by = Some("paths".parse().map_err(err)?);
        if captured_ms.is_none() && !ledger && asset_only.is_none() {
            opts.excludes.globs.push("!session.lock".into());
        }
        let mut seed = SnapshotOptions::default()
            .label(format!("{TAG}{id}"))
            .to_snapshot()
            .map_err(err)?;
        if let Some(tag) = presence {
            seed.tags.add(tag.to_owned());
        }
        let snap = if let Some(cut) = cut.as_ref().filter(|_| !absent.contains(world.as_str())) {
            let paths = source.paths();
            let observed = cut.source(&opts, &paths, root)?;
            repo.archive(&opts, &observed, seed, &paths)
        } else {
            repo.backup(&opts, &source, seed)
        }
        .map_err(err)?;
        let stat = snap.summary.as_ref().ok_or("备份引擎未返回统计")?;
        if stat.error_count != 0 {
            return Err(format!(
                "世界 {world} 有 {} 处无法读取，未发布回退点",
                stat.error_count
            ));
        }
        point.logical_bytes += stat.total_bytes_processed;
        point.added_packed_bytes += stat.data_added_packed;
        point.file_count += stat.total_files_processed;
        if ledger {
            point.ledger_snapshot = Some(snap.id.to_hex().to_string());
        } else if asset_only.is_some() {
            point.pokemon_snapshot = Some(snap.id.to_hex().to_string());
        } else {
            point.worlds.insert(world, snap.id.to_hex().to_string());
        }
    }
    if let Some(cut) = cut {
        point.save_proof = Some(cut.verify()?);
    }
    // Never authorize replacement with an unusable safety point. Check the
    // actual stored member (including the zero-node case), not just backup stats.
    if point.pokemon_snapshot.is_some() || point.ledger_snapshot.is_some() {
        let repo = repo_at(&vault, false)?.to_indexed().map_err(err)?;
        for member in point.members().filter(|m| m.asset) {
            let snap = repo
                .get_snapshot_from_str(member.snapshot, |_| true)
                .map_err(err)?;
            member.read(&repo, &snap, &point.id)?;
        }
    }
    let row = serde_json::to_value(&point).map_err(err)?;
    crate::service::store(&record, &row)?;
    Ok(row)
}
pub fn restore(dir: &Path, req: &Value, dest: &Path) -> Result<Value> {
    let _lock = lock(dir, true)?;
    restore_locked(dir, req, dest, None)
}
fn restore_locked(
    dir: &Path,
    req: &Value,
    dest: &Path,
    selection: Option<assets::Selection>,
) -> Result<Value> {
    if dest.try_exists().map_err(err)? {
        return Err("恢复目标已经存在，不会覆盖。".into());
    }
    let vault = vault(dir);
    let point = read_point(&vault, field(req, "point")?)?;
    let repo = repo_at(&vault, false)?.to_indexed().map_err(err)?;
    let tmp = tempfile::tempdir_in(dest.parent().ok_or("请选择新目录")?).map_err(err)?;
    let balance = selection.is_none_or(|parts| parts.balance);
    let map = selection.is_none_or(|parts| parts.world);
    let members = point.members().filter(|member| {
        if member.target == assets::LEDGER {
            balance
        } else {
            map || (point.asset_only.is_some() && selection.is_some_and(|s| s.pokemon))
                || (selection.is_some_and(|s| s.pokemon)
                    && point.pokemon_world.as_deref() == Some(member.source))
        }
    });
    for member in members {
        let snap = repo
            .get_snapshot_from_str(member.snapshot, |_| true)
            .map_err(err)?;
        let entry = member.read(&repo, &snap, &point.id)?;
        let mut output = tmp.path().join(member.target.as_ref());
        if matches!(entry, assets::Entry::Absent) {
            continue;
        }
        if member.asset {
            fs::create_dir_all(&output).map_err(err)?;
        }
        let assets::Entry::Tree(mut node) = entry else {
            continue;
        };
        if !map && !member.asset {
            let mut pokemon = None;
            for entry in repo
                .ls(&node, &LsOptions::default().recursive(false))
                .map_err(err)?
            {
                let (path, child) = entry.map_err(err)?;
                if path == Path::new("pokemon") {
                    pokemon = Some(child);
                    break;
                }
            }
            let Some(child) = pokemon else { continue }; // empty at capture; remove only the selected store
            *node = child;
            fs::create_dir_all(&output).map_err(err)?;
            output.push("pokemon");
        }
        if !node.is_dir() {
            return Err("快照不含所选世界目录".into());
        }
        ylmcl_history::restore_new_tree(&repo, &node, &output, |p| {
            crate::rollback::components(p).map(|_| ())
        })?;
    }
    fs::rename(tmp.path(), dest).map_err(err)?;
    Ok(json!({"destination":dest,"point":point.id}))
}
fn available_parts(point: &Point, live: &assets::Scope, primary: &str) -> assets::Selection {
    assets::Selection {
        world: point.asset_only.is_none(),
        pokemon: live.local_pokemon()
            && point
                .asset_scope
                .as_ref()
                .is_some_and(|s| s.cobblemon == live.cobblemon)
            && point.pokemon_world.as_deref() == Some(primary),
        balance: has_ledger(point) && live.beconomy == assets::Economy::LocalJson,
    }
}
pub fn restore_options(dir: &Path, root: &Path, req: &Value) -> Result<Value> {
    let _lock = lock(dir, true)?;
    let point = read_point(&vault(dir), field(req, "point")?)?;
    let live = assets::configured(root);
    let facts = inspect::inspect(root)?;
    Ok(json!({"current":live,"available":available_parts(&point,&live,field(&facts,"levelName")?)}))
}
pub fn apply(dir: &Path, root: &Path, req: &Value) -> Result<Value> {
    let _lock = lock(dir, false)?;
    let point = read_point(&vault(dir), field(req, "point")?)?;
    let live = assets::configured(root);
    if let Some(reviewed) = req.get("reviewedAssetSettings") {
        if reviewed != &serde_json::to_value(&live).map_err(err)? {
            return Err("当前资产设置已变更，请重新打开恢复确认。".into());
        }
    }
    if (point
        .asset_scope
        .as_ref()
        .is_some_and(|s| s != &live || s.needs_notice())
        || (point.asset_scope.is_none() && live != assets::Scope::default()))
        && req.get("reviewedAssetSettings") != Some(&serde_json::to_value(&live).map_err(err)?)
    {
        return Err("资产存储未同步或设置已改变，请重新核对回退范围。".into());
    }
    let facts = inspect::inspect(root)?;
    let primary = field(&facts, "levelName")?;
    let available = available_parts(&point, &live, primary);
    let selection: assets::Selection = match req.get("restoreParts") {
        Some(parts) => serde_json::from_value(parts.clone()).map_err(|_| "还原范围无效")?,
        None => available,
    };
    if (selection.world && !available.world)
        || !(selection.world || selection.pokemon || selection.balance)
        || (selection.pokemon && !available.pokemon)
        || (selection.balance && !available.balance)
    {
        return Err("所选资产不在这个点中，或当前存储方式已改变；未改动原服。".into());
    }
    let current: Vec<String> = serde_json::from_value(facts["worlds"].clone()).map_err(err)?;
    if selection.pokemon && !current.iter().any(|s| s == primary) && !selection.world {
        return Err("不能把宝可梦单独写入不存在的世界。".into());
    }
    for name in point.worlds.keys().filter(|_| selection.world) {
        if root.join(name).try_exists().map_err(err)? && !current.contains(name) {
            return Err(format!("目标 {name} 不再是已识别的世界，未修改原服"));
        }
    }
    let stage = tempfile::Builder::new()
        .prefix(".ylmcl-rollback-")
        .tempdir_in(root.parent().ok_or("服务端没有父目录")?)
        .map_err(err)?;
    restore_locked(dir, req, &stage.path().join("next"), Some(selection))?;
    // A prior safety point cannot witness the state immediately before a
    // second write. Never alias a new restore to the old request.
    let id = field(req, "requestId")?;
    if point_file(&vault(dir), id)?.try_exists().map_err(err)? {
        return Err("本次留底编号已经使用，请重新打开恢复确认，当前数据未改动。".into());
    }
    let name = match (selection.world, selection.pokemon, selection.balance) {
        (true, _, _) => "回退前 · 自动留底",
        (_, true, true) => "回退前 · 宝可梦和余额",
        (_, true, _) => "回退前 · 宝可梦",
        _ => "回退前 · 玩家余额",
    };
    let safety = capture_scoped(
        dir,
        root,
        &json!({"requestId":id,"name":name}),
        None,
        Some(live.clone()),
        Some(primary),
        (!selection.world).then_some(selection),
    )?;
    let mut keep = BTreeSet::new();
    if !selection.pokemon {
        if let Some(saved) = &point.pokemon_world {
            keep.insert(Path::new(saved).join("pokemon"));
        }
        if live.local_pokemon() {
            keep.insert(Path::new(primary).join("pokemon"));
        }
    }
    let mut extra = Vec::new();
    if selection.pokemon && !selection.world {
        extra.push(Path::new(primary).join("pokemon"));
    }
    if selection.balance {
        extra.push(PathBuf::from(assets::LEDGER));
    }
    let worlds = if selection.world {
        point.worlds.into_keys().collect()
    } else {
        Vec::new()
    };
    let count = crate::rollback::publish_worlds(root, dir, stage, &worlds, &keep, &extra)?;
    Ok(json!({"point":point.id,"safety":safety["id"],"count":count,"restoredParts":selection}))
}

pub(crate) mod activity;
mod assets;
pub mod forge_preview;
pub mod online;
mod portable;
mod recovery;
mod seal;
pub fn current_asset_settings(root: &Path) -> Result<Value> {
    serde_json::to_value(assets::configured(root)).map_err(err)
}

pub fn forget(dir: &Path, req: &Value) -> Result<Value> {
    let _lock = lock(dir, false)?;
    let vault = vault(dir);
    let id = field(req, "point")?;
    read_point(&vault, id)?;
    fs::remove_file(point_file(&vault, id)?).map_err(err)?;
    Ok(json!({"removed":id}))
}
pub fn compact(dir: &Path) -> Result<Value> {
    let _lock = lock(dir, false)?;
    let vault = vault(dir);
    if !vault.try_exists().map_err(err)? {
        return Ok(json!({"releasedBytes":0,"repositoryBytes":0}));
    }
    let before = bytes(&vault)?;
    // An incomplete record aborts collection. Only collect this application's own snapshots.
    let keep: BTreeSet<_> = points(&vault)?
        .into_iter()
        .flat_map(|p| {
            p.worlds
                .into_values()
                .chain(p.ledger_snapshot)
                .chain(p.pokemon_snapshot)
        })
        .collect();
    let repo = repo_at(&vault, false)?;
    let snapshots = repo.get_all_snapshots().map_err(err)?;
    let present: BTreeSet<_> = snapshots
        .iter()
        .map(|s| s.id.to_hex().to_string())
        .collect();
    if !keep.is_subset(&present) {
        return Err("有回退点缺少内部快照；未整理仓库，请保留现场。".into());
    }
    let retired: Vec<_> = snapshots
        .into_iter()
        .filter(|s| {
            s.label.strip_prefix(TAG).is_some_and(|id| valid_id(id, 32))
                && !keep.contains(&s.id.to_hex().to_string())
        })
        .map(|s| s.id)
        .collect();
    repo.delete_snapshots(&retired).map_err(err)?;
    let opts = PruneOptions::default().instant_delete(true);
    let plan = repo.prune_plan(&opts).map_err(err)?;
    repo.prune(&opts, plan).map_err(err)?;
    let after = bytes(&vault)?;
    Ok(json!({"releasedBytes":before.saturating_sub(after),"repositoryBytes":after}))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    /// Test-only access to the same capture engine. The external Paper lab coordinates saving.
    /// No RPC and no release binary can use this hook to bypass the stopped-server check.
    #[test]
    #[ignore]
    fn coordinated_online_lab() {
        let job = std::env::var_os("YLMCL_HOT_LAB_JOB").expect("explicit isolated lab job");
        let v: Value = serde_json::from_slice(&fs::read(job).unwrap()).unwrap();
        let dir = Path::new(v["repository"].as_str().unwrap());
        fs::create_dir_all(dir).unwrap();
        let result = if let Some(destination) = v["restore"].as_str() {
            restore(dir, &v, Path::new(destination))
        } else {
            capture(dir, Path::new(v["source"].as_str().unwrap()), &v)
        };
        let result = result.unwrap();
        fs::write(
            v["reply"].as_str().unwrap(),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
    }
    #[test]
    fn old_worlds_restore_without_locks_or_server_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let data = tmp.path().join("mgr");
        fs::create_dir(&data).unwrap();
        for w in ["world", "world_nether"] {
            fs::create_dir_all(root.join(w)).unwrap();
            fs::write(root.join(w).join("level.dat"), w).unwrap();
        }
        fs::write(root.join("world/session.lock"), "lock").unwrap();
        fs::write(root.join("server.properties"), "motd=skip").unwrap();
        let token = "1".repeat(32);
        let row = capture(&data, &root, &json!({"requestId":token,"name":"first"})).unwrap();
        assert_eq!(row["fileCount"], 2);
        fs::write(root.join("world/level.dat"), "another day").unwrap();
        capture(&data, &root, &json!({"requestId":"2".repeat(32)})).unwrap();
        let dest = tmp.path().join("restored");
        restore(&data, &json!({"point":token}), &dest).unwrap();
        assert_eq!(fs::read(dest.join("world/level.dat")).unwrap(), b"world");
        assert_eq!(
            fs::read(dest.join("world_nether/level.dat")).unwrap(),
            b"world_nether"
        );
        assert!(
            !dest.join("world/session.lock").exists() && !dest.join("server.properties").exists()
        );
        fs::write(root.join("world/after.dat"), "new player data").unwrap();
        let safety = "3".repeat(32);
        apply(&data, &root, &json!({"point":token,"requestId":safety})).unwrap();
        assert_eq!(fs::read(root.join("world/level.dat")).unwrap(), b"world");
        assert!(!root.join("world/after.dat").exists());
        assert_eq!(fs::read(root.join("world/session.lock")).unwrap(), b"lock");
        assert_eq!(
            fs::read(root.join("server.properties")).unwrap(),
            b"motd=skip"
        );
        restore(&data, &json!({"point":safety}), &tmp.path().join("safety")).unwrap();
        assert_eq!(
            fs::read(tmp.path().join("safety/world/after.dat")).unwrap(),
            b"new player data"
        );
        forget(&data, &json!({"point":token})).unwrap();
        compact(&data).unwrap();
        restore(
            &data,
            &json!({"point":"2".repeat(32)}),
            &tmp.path().join("second"),
        )
        .unwrap();
        assert_eq!(
            fs::read(tmp.path().join("second/world/level.dat")).unwrap(),
            b"another day"
        );
    }
    #[test]
    fn restore_keeps_multi_chunk_content_empty_entries_and_times() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let data = tmp.path().join("manager");
        fs::create_dir(&data).unwrap();
        let world = root.join("world");
        fs::create_dir_all(world.join("region/empty")).unwrap();
        fs::write(world.join("level.dat"), "level").unwrap();
        fs::write(world.join("zero.dat"), []).unwrap();
        let file = world.join("region/r.0.0.mca");
        // Cross the default chunker's maximum. The partial tail must not
        // be lost, duplicated, or padded to the previous blob's length.
        let mut bytes = vec![0x42; 9 * 1024 * 1024];
        bytes.extend_from_slice(b"last region");
        fs::write(&file, &bytes).unwrap();
        let stamp =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let times = fs::FileTimes::new().set_modified(stamp);
        fs::set_times(&file, times).unwrap();
        fs::set_times(world.join("region"), times).unwrap();
        let point = "a".repeat(32);
        capture(&data, &root, &json!({"requestId":point})).unwrap();
        let dest = tmp.path().join("copy");
        restore(&data, &json!({"point":point}), &dest).unwrap();
        let copy = dest.join("world");
        assert!(copy.join("region/empty").is_dir());
        assert!(fs::read(copy.join("zero.dat")).unwrap().is_empty());
        assert_eq!(
            fs::read(copy.join("region/r.0.0.mca")).unwrap().as_slice(),
            bytes.as_slice()
        );
        for path in ["region", "region/r.0.0.mca"] {
            assert_eq!(
                fs::metadata(copy.join(path)).unwrap().modified().unwrap(),
                stamp
            );
        }
    }

    #[test]
    fn missing_pack_cannot_publish_an_incomplete_restore() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let data = tmp.path().join("manager");
        fs::create_dir_all(root.join("world")).unwrap();
        fs::create_dir(&data).unwrap();
        fs::write(root.join("world/level.dat"), vec![5u8; 128 * 1024]).unwrap();
        let id = "e".repeat(32);
        capture(&data, &root, &json!({"requestId":id})).unwrap();
        let packs = vault(&data).join("chunks/data");
        let mut damaged = 0;
        for sub in fs::read_dir(packs).unwrap() {
            for p in fs::read_dir(sub.unwrap().path()).unwrap() {
                fs::write(p.unwrap().path(), b"broken").unwrap();
                damaged += 1;
            }
        }
        assert!(damaged > 0);
        let dest = tmp.path().join("must-not-exist");
        assert!(restore(&data, &json!({"point":id}), &dest).is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn asset_presence_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let dir = tmp.path().join("repository");
        fs::create_dir(&dir).unwrap();
        let stores = ["world/pokemon", assets::LEDGER];
        let files = ["team.dat", "00000000-0000-0000-0000-000000000001.json"];
        for path in stores.into_iter().chain(["config/cobblemon"]) {
            fs::create_dir_all(root.join(path)).unwrap();
        }
        fs::write(root.join("world/level.dat"), "world").unwrap();
        fs::write(
            root.join("config/cobblemon/main.json"),
            r#"{"storageFormat":"nbt"}"#,
        )
        .unwrap();
        fs::write(
            root.join("config/beconomy/config.json"),
            r#"{"localSave":true,"databaseSave":false}"#,
        )
        .unwrap();
        for (s, f) in stores.iter().zip(files) {
            fs::write(root.join(s).join(f), "original").unwrap();
        }
        let id = "b".repeat(32);
        capture(&dir, &root, &json!({"requestId":id})).unwrap();
        let mut seq = 0;
        for present in [false, true] {
            for mask in [1, 2, 3] {
                seq += 1;
                for (i, s) in stores.iter().enumerate() {
                    if mask & (1 << i) != 0 {
                        let folder = root.join(s);
                        if folder.exists() {
                            fs::remove_dir_all(&folder).unwrap();
                        }
                        if present {
                            fs::create_dir(&folder).unwrap();
                        }
                    }
                }
                let safety = format!("{seq:032x}");
                let parts = json!({"world":false,"pokemon":mask&1!=0,"balance":mask&2!=0});
                apply(
                    &dir,
                    &root,
                    &json!({"requestId":safety,"point":id,"restoreParts":parts}),
                )
                .unwrap();
                let dest = tmp.path().join(format!("partial-{seq}"));
                restore(&dir, &json!({"point":safety}), &dest).unwrap();
                apply(
                    &dir,
                    &root,
                    &json!({"requestId":format!("{:032x}",seq+100),"point":safety}),
                )
                .unwrap();
                for (i, s) in stores.iter().enumerate() {
                    let selected = mask & (1 << i) != 0;
                    assert_eq!(dest.join(s).exists(), selected && present);
                    if selected {
                        assert_eq!(root.join(s).exists(), present);
                        assert!(!root.join(s).join(files[i]).exists());
                    }
                }
            }
        }
        compact(&dir).unwrap();
        export_history(
            &dir,
            &tmp.path().join("export"),
            "disposable test passphrase",
        )
        .unwrap();
    }

    #[test]
    fn partial_choices_replace_only_selected_state_and_pin_the_local_ledger() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let dir = tmp.path().join("repository");
        fs::create_dir(&dir).unwrap();
        let paths = [
            "island/level.dat",
            "island/pokemon/pcstore/member.dat",
            "config/beconomy/user/00000000-0000-0000-0000-000000000001.json",
        ];
        let put = |path: &str, data: &str| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, data).unwrap();
        };
        put("server.properties", "level-name=island");
        put("config/cobblemon/main.json", r#"{"storageFormat":"nbt"}"#);
        put(
            "config/beconomy/config.json",
            r#"{"localSave":true,"databaseSave":false}"#,
        );
        for p in paths {
            put(p, "A");
        }
        let id = "a".repeat(32);
        let req = |n: usize| json!({"requestId":format!("{n:032x}"),"point":id});
        capture(&dir, &root, &json!({"requestId":id})).unwrap();
        compact(&dir).unwrap();
        for mask in 0..8 {
            for p in paths {
                put(p, "B");
            }
            let mut args = req(mask + 1);
            args["restoreParts"] =
                json!({"world":mask&1!=0,"pokemon":mask&2!=0,"balance":mask&4!=0});
            let result = apply(&dir, &root, &args);
            assert_eq!(result.is_ok(), mask != 0, "{mask}: {result:?}");
            for (i, p) in paths.iter().enumerate() {
                assert_eq!(
                    fs::read_to_string(root.join(p)).unwrap(),
                    if mask & (1 << i) != 0 { "A" } else { "B" },
                    "mask {mask}: {p}"
                );
            }
        }
        // Local safety points remain usable after compaction and cannot
        // authorize a world replacement, even if a caller forges the mask.
        compact(&dir).unwrap();
        for mask in [2, 4, 6] {
            let safety = format!("{:032x}", mask + 1);
            let options = restore_options(&dir, &root, &json!({"point":safety})).unwrap();
            assert_eq!(
                options["available"],
                json!({"world":false,"pokemon":mask&2!=0,"balance":mask&4!=0})
            );
            let dest = tmp.path().join(format!("partial-{mask}"));
            restore(&dir, &json!({"point":safety}), &dest).unwrap();
            assert!(!dest.join(paths[0]).exists());
            for (i, path) in paths.iter().enumerate().skip(1) {
                assert_eq!(dest.join(path).is_file(), mask & (1 << i) != 0);
            }
            let mut request = json!({"requestId":format!("{:032x}",mask+100),"point":safety,
                "restoreParts":{"world":true,"pokemon":false,"balance":false}});
            assert!(apply(&dir, &root, &request).is_err());
            request["restoreParts"] = options["available"].clone();
            put(paths[0], "new world");
            put(paths[1], "after");
            put(paths[2], "after");
            apply(&dir, &root, &request).unwrap();
            assert_eq!(
                fs::read_to_string(root.join(paths[0])).unwrap(),
                "new world"
            );
            assert_eq!(
                fs::read_to_string(root.join(paths[1])).unwrap(),
                if mask & 2 != 0 { "B" } else { "after" }
            );
            assert_eq!(
                fs::read_to_string(root.join(paths[2])).unwrap(),
                if mask & 4 != 0 { "B" } else { "after" }
            );
            assert!(apply(&dir, &root, &request).is_err());
        }
        put(
            "config/beconomy/config.json",
            r#"{"databaseSave":true,"localSave":false,"database":{"type":"mysql","password":"DO_NOT_SERIALIZE"}}"#,
        );
        let mut drift = req(20);
        assert!(apply(&dir, &root, &drift).is_err());
        let options = restore_options(&dir, &root, &drift).unwrap();
        assert_eq!(options["available"]["balance"], false);
        assert!(!options.to_string().contains("DO_NOT_SERIALIZE"));
        drift["reviewedAssetSettings"] = options["current"].clone();
        drift["restoreParts"] = json!({"world":false,"pokemon":false,"balance":true});
        assert!(apply(&dir, &root, &drift).is_err());
        put(paths[2], "balance stays");
        drift["restoreParts"] = json!({"world":true,"pokemon":false,"balance":false});
        apply(&dir, &root, &drift).unwrap();
        assert_eq!(
            fs::read_to_string(root.join(paths[2])).unwrap(),
            "balance stays"
        );
    }
}
