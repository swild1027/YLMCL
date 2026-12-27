//! Manual selection. Keep ownership, evidence and capacity accounting separate
//! for the managed data pool and for each registered external root.
use super::*;
use sha2::{Digest, Sha512};
use std::sync::Arc;
use tokio::sync::watch;

/// One operation owns a stop flag and a single replaceable progress snapshot.
#[derive(Clone)]
pub struct SharingControl {
    stop: watch::Sender<bool>,
    progress: watch::Sender<SharingProgress>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharingProgress {
    Scanning(usize),
    Sources,
    Verifying { done: usize, total: usize },
    Checking { done: usize, total: usize },
    Linking { done: usize, total: usize },
}
impl Default for SharingControl {
    fn default() -> Self {
        Self {
            stop: watch::channel(false).0,
            progress: watch::channel(SharingProgress::Scanning(0)).0,
        }
    }
}
impl SharingControl {
    pub fn cancel(&self) {
        self.stop.send_replace(true);
    }
    pub fn cancelled(&self) -> bool {
        *self.stop.borrow()
    }
    pub fn subscribe(&self) -> watch::Receiver<SharingProgress> {
        self.progress.subscribe()
    }
    pub(super) fn report(&self, value: SharingProgress) {
        self.progress.send_replace(value);
    }
    pub(super) fn check(&self) -> Result<()> {
        if self.cancelled() {
            Err(failure("已取消，未开始本批写入。"))
        } else {
            Ok(())
        }
    }
    pub(super) async fn stopped(&self) {
        let mut rx = self.stop.subscribe();
        let _ = rx.wait_for(|stop| *stop).await;
    }
}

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
    sha512: Option<[u8; 64]>,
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
    sources: Option<BTreeMap<String, in_place::Source>>,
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
    control: &SharingControl,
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
    check_unregistered_during(&game, &names, true, Some(control))?;
    let mut material = if pool.external {
        let mut files = Materials::new();
        for dir in ["mods", "resourcepacks", "shaderpacks"] {
            let folder = checked(&game, Path::new(dir))?;
            if !folder.try_exists().map_err(failure)? {
                continue;
            }
            for entry in fs::read_dir(folder).map_err(failure)? {
                control.check()?;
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
    control: &SharingControl,
    extra: Option<&mut Sha512>,
    owner: &Owner,
    path: &str,
    size: u64,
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
    let mut extra = extra;
    let (weak, strong) = f
        .digest_observing(|block| {
            if control.cancelled() {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            if let Some(hash) = extra.as_mut() {
                hash.update(block);
            }
            Ok(())
        })
        .map_err(failure)?;
    if !owner.pool.external && sha != &weak {
        return Ok(None);
    }
    Ok(Some((f, st, weak, strong)))
}

type Batches = BTreeMap<Vec<usize>, Vec<usize>>;
struct BatchProgress<'a> {
    control: &'a SharingControl,
    total: usize,
}

impl AppService {
    /// Read only. No directory registration, network request, or publication.
    pub fn scan_sharing_selection(&self, ids: BTreeSet<String>) -> Result<SharingScan> {
        self.scan_sharing_controlled(ids, &SharingControl::default())
    }
    pub fn scan_sharing_controlled(
        &self,
        ids: BTreeSet<String>,
        control: &SharingControl,
    ) -> Result<SharingScan> {
        control.check()?;
        let mut examined = 0usize;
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
                control.check()?;
                let item = match owner(
                    &data,
                    inst,
                    store.as_ref(),
                    pool.clone(),
                    Some(&claims),
                    control,
                ) {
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
                    control.check()?;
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
                let mut by_digest = BTreeMap::<
                    (String, String),
                    (Vec<(usize, Identity, String)>, Option<[u8; 64]>),
                >::new();
                // A group must contain two different games, so its first
                // copy can never belong to the final owner in this bucket.
                let last_owner = owners.last().unwrap().0;
                for (j, path) in owners {
                    control.check()?;
                    let mut extra = (pool.external && j != last_owner).then(Sha512::new);
                    if let Some((_, st, weak, key)) =
                        evidence(control, extra.as_mut(), &result.owners[j], &path, size)?
                    {
                        by_digest
                            .entry((weak, key))
                            .or_insert_with(|| (Vec::new(), extra.map(|h| h.finalize().into())))
                            .0
                            .push((j, st.id, path));
                    }
                    examined += 1;
                    if examined.is_multiple_of(16) {
                        control.report(SharingProgress::Scanning(examined));
                    }
                }
                for ((sha, key), (mut copies, sha512)) in by_digest {
                    // Never merge two files belonging to one game.
                    copies.dedup_by_key(|(j, _, _)| *j);
                    if copies.len() >= 2
                        && copies.iter().all(|(_, id, _)| id.same_volume(copies[0].1))
                        // All managed participants in this group have the same
                        // relative name and content. Check their independent
                        // recovery object once, and again at guarded admission.
                        && recoverable(cache.as_deref(),&copies[0].2,&sha,size,&key)
                    {
                        result.rows.push(Group {
                            sha512,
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
        self.check_sources_controlled(plan, &SharingControl::default())
            .await
    }
    pub async fn check_sources_controlled(
        &self,
        plan: &mut SharingScan,
        control: &SharingControl,
    ) -> Result<()> {
        control.report(SharingProgress::Sources);
        let query = plan
            .rows
            .iter()
            .filter(|g| g.external)
            .map(|g| (g.sha.clone(), g.size))
            .collect();
        plan.sources = Some(tokio::select! {
            biased;
            _=control.stopped()=>return control.check(),
            result=in_place::lookup_sources(self,&query)=>result?,
        });
        Ok(())
    }
    pub async fn apply_sharing_selection(
        &self,
        plan: Arc<SharingScan>,
        selected: BTreeSet<usize>,
    ) -> Result<usize> {
        self.apply_sharing_controlled(plan, selected, SharingControl::default())
            .await
    }
    /// An explicit stop returns only fully committed groups. Errors during a
    /// commit still propagate even if cancellation was requested meanwhile.
    pub async fn apply_sharing_controlled(
        &self,
        plan: Arc<SharingScan>,
        selected: BTreeSet<usize>,
        control: SharingControl,
    ) -> Result<usize> {
        let total = selected.len();
        if selected.is_empty()
            || selected
                .iter()
                .any(|i| *i >= plan.count() || !plan.verified(*i))
        {
            return Err(failure("请选择已核验的重复文件"));
        }
        let mut pools: BTreeMap<Pool, Batches> = BTreeMap::new();
        let mut downloads = BTreeSet::new();
        let mut sources = Vec::new();
        for idx in selected {
            if control.cancelled() {
                return Ok(0);
            }
            let row = &plan.rows[idx];
            if row.external && downloads.insert(&row.key) {
                let url = plan
                    .sources
                    .as_ref()
                    .and_then(|v| v.get(&row.sha))
                    .ok_or_else(stale_pair)?;
                if !in_place::cdn(in_place::source(self)?, &url.url) {
                    return Err(stale_pair());
                }
                sources.push((url.clone(), row.sha512, row.key.clone(), row.size));
            }
            pools
                .entry(plan.owners[row.copies[0].0].pool.clone())
                .or_default()
                .entry(row.copies.iter().map(|(owner, _, _)| *owner).collect())
                .or_default()
                .push(idx);
        }
        if !sources.is_empty() {
            use futures_util::{stream, StreamExt};
            let api = in_place::client()?;
            let count = sources.len();
            control.report(SharingProgress::Verifying {
                done: 0,
                total: count,
            });
            // All source checks finish before taking any writer lease. Dropping
            // this stream cancels in-flight HTTP requests, including body reads.
            let mut checks = stream::iter(sources)
                .map(move |(source, digest, key, size)| {
                    let client = api.clone();
                    async move {
                        in_place::check_source(&client, &source, digest.as_ref(), &key, size).await
                    }
                })
                .buffer_unordered(4);
            for done in 1..=count {
                tokio::select! {
                    biased;
                    _=control.stopped()=>return Ok(0),
                    result=checks.next()=>result.ok_or_else(stale_pair)??,
                }
                control.report(SharingProgress::Verifying { done, total: count });
            }
        }
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut done = 0;

            let progress = BatchProgress {
                control: &control,
                total,
            };
            for (pool, batches) in pools {
                if control.cancelled() {
                    break;
                }
                control.report(SharingProgress::Checking { done, total });
                if let Err(e) = svc.apply_pool(&plan, pool, batches, &mut done, &progress) {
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

    fn apply_pool(
        &self,
        plan: &SharingScan,
        pool: Pool,
        batches: Batches,
        done: &mut usize,
        progress: &BatchProgress<'_>,
    ) -> Result<()> {
        let data = local(self.require_data_dir()?)?;
        // Many overlapping game combinations can share one physical pool.
        // Admit only selected games, once, under the same writer leases.
        let owners: BTreeSet<usize> = batches.keys().flatten().copied().collect();
        let cache = self.configured_file_cache(None).ok().flatten();
        let mut guards = BTreeMap::new();
        for idx in &owners {
            if progress.control.cancelled() {
                return Ok(());
            }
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
        if progress.control.cancelled() {
            return Ok(());
        }
        let mut store = Store::open_scoped(pool.root.clone(), true, false, pool.external)?
            .ok_or_else(stale_pair)?;
        let mut live = BTreeMap::new();
        let claims = PoolClaims::new();
        for idx in &owners {
            let before = &plan.owners[*idx];
            let i = instances::load(&data, &before.game.id)?;
            let item = owner(
                &data,
                &i,
                Some(&store),
                pool.clone(),
                Some(&claims),
                progress.control,
            );
            if progress.control.cancelled() {
                return Ok(());
            }
            let item = item?;
            if !guards
                .get(&local(&i.game_dir())?)
                .is_some_and(|g| g.owns(&SessionScope::for_instance(&i)))
                || item.game != before.game
                || item.rel != before.rel
                || item.pool != before.pool
                || item.enabled != before.enabled
            {
                return Err(stale_pair());
            }
            live.insert(*idx, item);
        }
        let volume = deployment::observe_usage(&store.dir.join("lease"))
            .map_err(failure)?
            .id;
        for (participants, rows) in batches {
            if progress.control.cancelled() {
                break;
            }
            let live: Vec<_> = participants.iter().map(|idx| &live[idx]).collect();
            let roots: Vec<_> = live
                .iter()
                .map(|o| (o.game.id.as_str(), o.game.directory.clone(), o.rel.clone()))
                .collect();
            let control = progress.control;
            let total = progress.total;
            let mut started = false;
            let mut rest = rows.as_slice();
            while !rest.is_empty() {
                if control.cancelled() {
                    return Ok(());
                }
                // Limit the uninterruptible write interval for large packs.
                let mut bytes = 0u64;
                let mut len = 0;
                for i in rest.iter().take(BATCH) {
                    let next = bytes.saturating_add(plan.rows[*i].size);
                    if len > 0 && next > 32 * 1024 * 1024 {
                        break;
                    }
                    bytes = next;
                    len += 1;
                }
                let chunk = &rest[..len];
                rest = &rest[len..];
                control.report(SharingProgress::Checking { done: *done, total });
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
                        if control.cancelled() {
                            return Ok(());
                        }
                        let evidence = evidence(control, None, game, name, g.size);
                        if control.cancelled() {
                            return Ok(());
                        }
                        let (file, st, sha, key) = evidence?.ok_or_else(stale_pair)?;
                        if st.id != *id
                            || !st.id.same_volume(volume)
                            || sha != g.sha
                            || key != g.key
                        {
                            return Err(stale_pair());
                        }
                        item.paths
                            .push(checked(&game.game.directory, Path::new(name))?);
                        item.inputs.push((file, st, key));
                    }
                    if !recoverable(cache.as_deref(), &g.path, &g.sha, g.size, &g.key) {
                        return Err(stale_pair());
                    }
                    pending.push(item);
                }
                if control.cancelled() {
                    return Ok(());
                }
                // From here through the ledger barriers and publication, finish
                // this batch even if the user asks to stop.
                if !started {
                    start_pair(&mut store, &roots, None, false)?;
                    started = true;
                } else {
                    for (_, game, _) in &roots {
                        if !sharing_marker(game)? {
                            return Err(stale_pair());
                        }
                    }
                }
                control.report(SharingProgress::Linking { done: *done, total });
                if commit_batch(&mut store, &mut pending, &roots)? != roots.len() * chunk.len() {
                    return Err(stale_pair());
                }
                if !store.ledger.enabled {
                    store.ledger.enabled = true;
                    store.save()?;
                }
                *done += chunk.len();
            }
        }
        Ok(())
    }
}
