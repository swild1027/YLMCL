//! Manual selection. Keep ownership, evidence and capacity accounting separate
//! for the managed data pool and for each registered external root.
use super::*;
use std::sync::Arc;
type Result<T> = std::result::Result<T, CommandError>;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Pool {
    external: bool,
    root: PathBuf,
}
struct Owner {
    game: ReviewedGame,
    rel: PathBuf,
    pool: Pool,
    enabled: bool,
    material: Materials,
}
struct Group {
    path: String,
    sha: String,
    key: String,
    size: u64,
    copies: Vec<(usize, Identity, String)>,
    external: bool,
}
#[derive(Default)]
pub struct SharingScan {
    owners: Vec<Owner>,
    rows: Vec<Group>,
    pub skipped: Vec<(String, String)>,
    pub common_roots: usize,
    pub linked: usize,
    sources: Option<BTreeMap<String, String>>,
}
impl SharingScan {
    pub fn count(&self) -> usize {
        self.rows.len()
    }
    pub fn category(&self, i: usize) -> &'static str {
        let row = &self.rows[i];
        if row.path.starts_with("assets/") {
            "游戏资源"
        } else if runtime_path(&row.path) {
            "游戏程序与依赖"
        } else if row.path.starts_with("resourcepacks/") {
            "资源包"
        } else if row.path.starts_with("shaderpacks/") {
            "光影"
        } else {
            "模组"
        }
    }
    pub fn path(&self, i: usize) -> &str {
        &self.rows[i].path
    }
    pub fn savings(&self, i: usize) -> u64 {
        let r = &self.rows[i];
        r.size * (r.copies.len() - 1) as u64
    }
    pub fn participants(&self, i: usize) -> impl Iterator<Item = &str> {
        self.rows[i]
            .copies
            .iter()
            .map(|(j, _, _)| self.owners[*j].game.id.as_str())
    }
    pub fn filenames(&self, i: usize) -> impl Iterator<Item = &str> {
        self.rows[i].copies.iter().map(|(_, _, name)| name.as_str())
    }
    pub fn external(&self, i: usize) -> bool {
        self.rows[i].external
    }
    pub fn verified(&self, i: usize) -> bool {
        let r = &self.rows[i];
        !r.external
            || self
                .sources
                .as_ref()
                .is_some_and(|s| s.contains_key(&r.sha))
    }
    pub fn checked_online(&self) -> bool {
        self.sources.is_some()
    }
}

type PoolClaims = std::cell::OnceCell<Result<BTreeSet<String>>>;
fn owner(
    data: &Path,
    inst: &LoadedInstance,
    store: Option<&Store>,
    pool: Pool,
    scan_claims: Option<&PoolClaims>,
) -> Result<Owner> {
    let (game, rel) = in_place::location(data, inst)?;
    if game != checked(&pool.root, &rel)? || inst.is_local() != pool.external {
        return Err(stale_pair());
    }
    if pool.external && !inst.is_installed() {
        return Err(failure("缺少版本说明，请先补全游戏"));
    }
    let row = enrollment(store, inst.id(), &game, sharing_marker(&game)?)?;
    if row.is_some_and(|r| !r.enabled) {
        return Err(failure("已退出共享，可在管理已有链接中恢复"));
    }
    let names = row
        .into_iter()
        .flat_map(|r| r.files.keys().map(|p| p.to_ascii_lowercase()))
        .collect();
    check_unregistered_mods(&game, &names, true)?;
    let mut material = if pool.external {
        let mut files = Materials::new();
        for dir in ["mods", "resourcepacks", "shaderpacks"] {
            let folder = checked(&game, Path::new(dir))?;
            if !folder.try_exists().map_err(failure)? {
                continue;
            }
            for entry in fs::read_dir(folder).map_err(failure)? {
                let entry = entry.map_err(failure)?;
                let Some(file) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                let name = format!("{dir}/{file}");
                if in_place::member(&name) && entry.file_type().map_err(failure)?.is_file() {
                    files.insert(name, (String::new(), 0));
                }
            }
        }
        files
    } else {
        if !has_receipt(inst) {
            return Err(failure("缺少可核对的安装记录"));
        }
        issued(inst, &game)?.1
    };
    // A read-only preview can share the root ledger. The guarded write
    // path always reloads claims, owner identity and content independently.
    let owned;
    let claims = if let Some(shared) = scan_claims.filter(|_| pool.external) {
        shared
            .get_or_init(|| crate::addons::claims(&pool.root).map(|r| r.1))
            .as_ref()
            .map_err(Clone::clone)?
    } else {
        owned = crate::addons::claims(if pool.external { &pool.root } else { &game })?.1;
        &owned
    };
    material.retain(|path, _| {
        let key = if pool.external {
            rel.join(path).to_string_lossy().replace('\\', "/")
        } else {
            path.clone()
        };
        member_path(path)
            && !claims.contains(&key.to_ascii_lowercase())
            && !row.is_some_and(|r| r.opted_out.contains(path) || r.files.contains_key(path))
    });
    Ok(Owner {
        game: ReviewedGame::from_game(inst, &game),
        rel,
        pool,
        material,
        enabled: store.is_some_and(|s| s.ledger.enabled),
    })
}

fn evidence(
    owner: &Owner,
    path: &str,
    size: u64,
    cache: Option<&Path>,
) -> Result<Option<(CheckedFile, deployment::FileState, String, String)>> {
    let Some((sha, len)) = owner.material.get(path) else {
        return Ok(None);
    };
    let mut files = names_for(&owner.game.directory, path)?;
    if files.len() != 1 {
        return Ok(None);
    }
    let (name, _, mut f) = files.pop().unwrap();
    let st = f.state().map_err(failure)?;
    if name != path
        || st.links != 1
        || !f.eligible_volume()
        || st.len != size
        || (*len != 0 && *len != size)
    {
        return Ok(None);
    }
    let (weak, strong) = f.digest().map_err(failure)?;
    if (!owner.pool.external && sha != &weak) || !recoverable(cache, path, &weak, size, &strong) {
        return Ok(None);
    }
    Ok(Some((f, st, weak, strong)))
}

impl AppService {
    /// Read only. No directory registration, network request, or publication.
    pub fn scan_sharing_selection(&self, ids: BTreeSet<String>) -> Result<SharingScan> {
        if ids.len() < 2 {
            return Err(failure("请至少选择两份游戏"));
        }
        let data = local(self.require_data_dir()?)?;
        let registry = instances::load_registry(&data)?;
        let cache = self.configured_file_cache(None).ok().flatten();
        let mut result = SharingScan::default();
        let mut pools: BTreeMap<Pool, Vec<&LoadedInstance>> = BTreeMap::new();
        for id in &ids {
            let i = registry.find(id).ok_or_else(stale_pair)?;
            let pool = Pool {
                external: i.is_local(),
                root: if i.is_local() {
                    match local(&i.game_dir()) {
                        Ok(p) => p,
                        Err(_) => {
                            result
                                .skipped
                                .push((i.id().to_owned(), "原游戏目录不可用".to_owned()));
                            continue;
                        }
                    }
                } else {
                    data.clone()
                },
            };
            pools.entry(pool).or_default().push(i);
        }
        for (pool, games) in pools {
            if pool.external && games.len() > 1 {
                result.common_roots += 1;
            }
            let store = Store::open_scoped(pool.root.clone(), false, true, pool.external)?;
            let mut files: BTreeMap<(String, u64), Vec<(usize, String)>> = BTreeMap::new();
            let mut directories = BTreeSet::new();
            let claims = PoolClaims::new();
            for inst in games {
                let item = match owner(&data, inst, store.as_ref(), pool.clone(), Some(&claims)) {
                    Ok(i) => i,
                    Err(e) => {
                        result.skipped.push((inst.id().into(), e.message));
                        continue;
                    }
                };
                if !directories.insert(item.game.directory.clone()) {
                    continue;
                }
                if let Some(row) = store
                    .as_ref()
                    .and_then(|s| s.ledger.instances.get(inst.id()))
                {
                    result.linked += row.files.len();
                }
                let j = result.owners.len();
                for name in item.material.keys() {
                    let (_, meta) = checked_metadata(&item.game.directory, Path::new(name))?;
                    match meta {
                        Some(m) if m.is_file() && m.len() > 0 => files
                            .entry((
                                if pool.external {
                                    name.split_once('/').ok_or_else(stale_pair)?.0.to_string()
                                } else {
                                    name.clone()
                                },
                                m.len(),
                            ))
                            .or_default()
                            .push((j, name.clone())),
                        _ => {}
                    }
                }
                result.owners.push(item);
            }
            for ((_, size), owners) in files {
                if owners.len() < 2 {
                    continue;
                }
                let mut by_digest =
                    BTreeMap::<(String, String), Vec<(usize, Identity, String)>>::new();
                for (j, path) in owners {
                    if let Some((_, st, weak, key)) =
                        evidence(&result.owners[j], &path, size, cache.as_deref())?
                    {
                        by_digest
                            .entry((weak, key))
                            .or_default()
                            .push((j, st.id, path));
                    }
                }
                for ((sha, key), mut copies) in by_digest {
                    // Never merge two files belonging to one game.
                    copies.dedup_by_key(|(j, _, _)| *j);
                    if copies.len() >= 2
                        && copies.iter().all(|(_, id, _)| id.same_volume(copies[0].1))
                    {
                        result.rows.push(Group {
                            external: pool.external,
                            path: copies[0].2.clone(),
                            sha,
                            key,
                            size,
                            copies,
                        });
                    }
                }
            }
        }
        for o in &mut result.owners {
            o.material.clear()
        }
        result
            .rows
            .sort_by_key(|g| std::cmp::Reverse(g.size * (g.copies.len() - 1) as u64));
        Ok(result)
    }
    pub async fn check_selection_sources(&self, plan: &mut SharingScan) -> Result<()> {
        let query = plan
            .rows
            .iter()
            .filter(|g| g.external)
            .map(|g| (g.sha.clone(), g.size))
            .collect();
        plan.sources = Some(in_place::lookup(self, &query).await?);
        Ok(())
    }
    pub async fn apply_sharing_selection(
        &self,
        plan: Arc<SharingScan>,
        selected: BTreeSet<usize>,
    ) -> Result<usize> {
        if selected.is_empty()
            || selected
                .iter()
                .any(|i| *i >= plan.count() || !plan.verified(*i))
        {
            return Err(failure("请选择已核验的重复文件"));
        }
        let mut batches: BTreeMap<Vec<usize>, Vec<usize>> = BTreeMap::new();
        let mut downloads = BTreeSet::new();
        let mut sources = Vec::new();
        for idx in selected {
            let row = &plan.rows[idx];
            if row.external && downloads.insert(&row.key) {
                let url = plan
                    .sources
                    .as_ref()
                    .and_then(|v| v.get(&row.sha))
                    .ok_or_else(stale_pair)?;
                if !in_place::cdn(in_place::source(self)?, url) {
                    return Err(stale_pair());
                }
                sources.push((url.clone(), row.key.clone(), row.size));
            }
            batches
                .entry(row.copies.iter().map(|(owner, _, _)| *owner).collect())
                .or_default()
                .push(idx);
        }
        if !sources.is_empty() {
            use futures_util::{stream, StreamExt, TryStreamExt};
            let api = in_place::client()?;
            // Reuse connections without retaining full downloads. No aliases
            // have been published if a transfer or checksum fails.
            stream::iter(sources)
                .map(move |(url, key, size)| {
                    let client = api.clone();
                    async move { in_place::verify(&client, &url, &key, size, None).await }
                })
                .buffer_unordered(4)
                .try_collect::<Vec<_>>()
                .await?;
        }
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut done = 0;
            let mut activated = BTreeSet::new();
            for (owners, rows) in batches {
                if let Err(e) = svc.apply_group(&plan, owners, rows, &mut done, &mut activated) {
                    return Err(failure(format!(
                        "已完成 {done} 组，其余请重新检查。中断的一组请在管理已有链接中核对。{}",
                        e.message
                    )));
                }
            }
            Ok(done)
        })
        .await
        .map_err(failure)?
    }

    fn apply_group(
        &self,
        plan: &SharingScan,
        owners: Vec<usize>,
        rows: Vec<usize>,
        done: &mut usize,
        activated: &mut BTreeSet<Pool>,
    ) -> Result<()> {
        let data = local(self.require_data_dir()?)?;
        let pool = &plan.owners[owners[0]].pool;
        let cache = self.configured_file_cache(None).ok().flatten();
        let mut guards = BTreeMap::new();
        for idx in &owners {
            let o = &plan.owners[*idx];
            let i = instances::load(&data, &o.game.id)?;
            let root = local(&i.game_dir())?;
            if let std::collections::btree_map::Entry::Vacant(slot) = guards.entry(root) {
                let guard = GameWriteGuard::acquire(
                    &self.coordination,
                    SessionScope::for_instance(&i),
                    BusyOwner::Install("多份游戏去重".into()),
                )?;
                slot.insert(guard);
            }
        }
        let mut store = Store::open_scoped(pool.root.clone(), true, false, pool.external)?
            .ok_or_else(stale_pair)?;
        let mut live = Vec::new();
        for idx in &owners {
            let before = &plan.owners[*idx];
            let i = instances::load(&data, &before.game.id)?;
            let item = owner(&data, &i, Some(&store), pool.clone(), None)?;
            if !guards
                .get(&local(&i.game_dir())?)
                .is_some_and(|g| g.owns(&SessionScope::for_instance(&i)))
                || item.game != before.game
                || item.rel != before.rel
                || item.pool != before.pool
                || item.enabled != (before.enabled || activated.contains(pool))
            {
                return Err(stale_pair());
            }
            live.push(item);
        }
        let roots: Vec<_> = live
            .iter()
            .map(|o| (o.game.id.as_str(), o.game.directory.clone(), o.rel.clone()))
            .collect();
        let volume = deployment::observe_usage(&store.dir.join("lease"))
            .map_err(failure)?
            .id;
        for chunk in rows.chunks(BATCH) {
            let mut pending = Vec::new();
            for idx in chunk {
                let g = &plan.rows[*idx];
                let mut item = Projection {
                    names: g.copies.iter().map(|(_, _, name)| name.clone()).collect(),
                    key: g.key.clone(),
                    sha1: g.sha.clone(),
                    size: g.size,
                    paths: Vec::new(),
                    inputs: Vec::new(),
                };
                for (game, (_, id, name)) in live.iter().zip(&g.copies) {
                    let (file, st, sha, key) =
                        evidence(game, name, g.size, cache.as_deref())?.ok_or_else(stale_pair)?;
                    if st.id != *id || !st.id.same_volume(volume) || sha != g.sha || key != g.key {
                        return Err(stale_pair());
                    }
                    item.paths
                        .push(checked(&game.game.directory, Path::new(name))?);
                    item.inputs.push((file, st, key));
                }
                pending.push(item);
            }
            start_pair(&mut store, &roots, None, false)?;
            if commit_batch(&mut store, &mut pending, &roots)? != roots.len() * chunk.len() {
                return Err(stale_pair());
            }
            store.ledger.enabled = true;
            store.save()?;
            activated.insert(pool.clone());
            *done += chunk.len();
        }
        Ok(())
    }
}
