//! Explicitly enrolled NTFS deployment. The ledger authorizes a projection,
//! not a content hash, player edit, or use as a trusted material donor.
use crate::{
    instances::{self, LoadedInstance},
    runtime::{BusyOwner, GameWriteGuard, SessionScope, SharedCoordination},
    AppService,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};
use ylmcl_contract::{CommandError, ErrorCode};
use ylmcl_storage::{
    deployment::{self, CheckedFile, Identity},
    ExpectedSha1, FileLease, InstallTransaction, Integrity,
};

const POOL: &str = "managed-sharing";
const MARK: &str = ".ylmcl/managed-sharing.json";
const MARK_BYTES: &[u8] = br#"{"version":1}"#;
const BATCH: usize = 16;
const MAX_BYTES: u64 = 16 * 1024 * 1024;

pub enum SharingAction {
    Status,
    Enable,
    Disable,
    Drain,
    Deploy {
        left: String,
        right: String,
        archive: PathBuf,
    },
    Leave {
        instance: String,
    },
    Detach {
        instance: String,
        file: String,
        keep_changed: bool,
    },
    Repair {
        instance: String,
        file: String,
        archive: Option<PathBuf>,
    },
    Resume {
        instance: String,
    },
    Collect,
}

#[derive(Default, Serialize)]
pub struct SharingReport {
    pub audited: bool,
    pub enabled: bool,
    pub enrolled_instances: usize,
    pub projected: usize,
    pub detached: usize,
    pub reclaimed: usize,
    pub remaining: usize,
    pub pending_finalize: usize,
    pub remaining_copy_bytes: u64,
    pub free_bytes: Option<u64>,
    pub saved_file_allocation_bytes: u64,
    pub unused_anchor_allocation_bytes: u64,
    pub ledger_bytes: u64,
    pub issues: Vec<String>,
    pub instances: BTreeMap<String, InstanceSharing>,
}

#[derive(Default, Serialize)]
pub struct InstanceSharing {
    pub enabled: bool,
    pub remaining: usize,
    pub remaining_copy_bytes: u64,
    pub opted_out: usize,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    version: u32,
    enabled: bool,
    instances: BTreeMap<String, Enrollment>,
    objects: BTreeMap<String, Object>,
}

#[derive(Deserialize, Serialize)]
struct Enrollment {
    game: PathBuf,
    enabled: bool,
    files: BTreeMap<String, String>,
    opted_out: BTreeSet<String>,
}

#[derive(Deserialize, Serialize)]
struct Object {
    identity: Option<Identity>,
    size: u64,
    sha1: String,
    source: PathBuf,
    release: String,
}

struct Projection {
    name: String,
    key: String,
    paths: Vec<PathBuf>,
    inputs: Vec<(CheckedFile, deployment::FileState, String)>,
}

fn failure(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, format!("受管共享：{e}"))
}

pub(crate) fn member_path(s: &str) -> bool {
    s.strip_prefix("mods/").is_some_and(|name| {
        !name.contains('/')
            && name.to_ascii_lowercase().ends_with(".jar")
            && ylmcl_core::SafeRelativePath::parse(s).is_ok()
    })
}

fn hex(s: &str, size: usize) -> bool {
    s.len() == size
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

// Never follow a redirected component below the canonical launcher root.
fn checked(root: &Path, path: &Path) -> Result<PathBuf, CommandError> {
    let mut out = root.to_owned();
    for part in path.components() {
        let std::path::Component::Normal(name) = part else {
            return Err(failure("路径越过受管根"));
        };
        out.push(name);
        match fs::symlink_metadata(&out) {
            Ok(m) => {
                #[cfg(windows)]
                let redirected =
                    std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0;
                #[cfg(not(windows))]
                let redirected = m.is_symlink();
                if redirected {
                    return Err(failure("路径含重解析点"));
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(failure(e)),
        }
    }
    Ok(out)
}

fn local(path: &Path) -> Result<PathBuf, CommandError> {
    let canonical = fs::canonicalize(path).map_err(failure)?;
    if cfg!(windows) && canonical.to_string_lossy().starts_with(r"\\?\UNC\") {
        return Err(failure("不支持网络目录"));
    }
    Ok(canonical)
}

struct Store {
    data: PathBuf,
    dir: PathBuf,
    ledger: Ledger,
    _lease: FileLease,
}

impl Store {
    fn open(data: &Path, create: bool) -> Result<Option<Self>, CommandError> {
        let data = local(data)?;
        let dir = checked(&data, Path::new(POOL))?;
        let state = checked(&dir, Path::new("ledger.json"))?;
        if !create && !state.try_exists().map_err(failure)? {
            return Ok(None);
        }
        let lock = checked(&dir, Path::new("lease"))?;
        let lease = FileLease::try_acquire(&lock, false)
            .map_err(failure)?
            .ok_or_else(|| failure("正在处理另一个共享操作，请稍后重试"))?;
        let ledger = match fs::File::open(state) {
            Ok(f) => {
                let mut bytes = Vec::new();
                f.take(MAX_BYTES + 1)
                    .read_to_end(&mut bytes)
                    .map_err(failure)?;
                if bytes.len() as u64 > MAX_BYTES {
                    return Err(failure("共享关系记录超出试点范围"));
                }
                let data: Ledger = serde_json::from_slice(&bytes).map_err(failure)?;
                if data.version != 1
                    || data
                        .objects
                        .iter()
                        .any(|(k, o)| !hex(k, 64) || !hex(&o.sha1, 40) || !hex(&o.release, 40))
                    || data.instances.values().any(|i| {
                        i.game.as_os_str().is_empty()
                            || i.game
                                .components()
                                .any(|c| !matches!(c, std::path::Component::Normal(_)))
                            || i.files
                                .iter()
                                .any(|(p, k)| !member_path(p) || !data.objects.contains_key(k))
                            || i.opted_out.iter().any(|p| !member_path(p))
                    })
                {
                    return Err(failure("共享关系记录无效或来自新版启动器"));
                }
                data
            }
            Err(e) if create && e.kind() == ErrorKind::NotFound => Ledger {
                version: 1,
                ..Default::default()
            },
            Err(e) => return Err(failure(e)),
        };
        Ok(Some(Self {
            data,
            dir,
            ledger,
            _lease: lease,
        }))
    }

    fn save(&self) -> Result<(), CommandError> {
        let bytes = serde_json::to_vec(&self.ledger).map_err(failure)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(failure("共享关系记录超出试点范围"));
        }
        ylmcl_storage::write_atomic_blocking(checked(&self.dir, Path::new("ledger.json"))?, &bytes)
            .map_err(failure)
    }

    fn anchor(&self, key: &str) -> Result<PathBuf, CommandError> {
        checked(&self.dir, &Path::new("objects").join(key))
    }

    fn mark(&self, game: &Path) -> Result<(), CommandError> {
        ylmcl_storage::write_atomic_blocking(checked(game, Path::new(MARK))?, MARK_BYTES)
            .map_err(failure)
    }

    fn finish_leave(&self, id: &str, game: &Path) -> Result<(), CommandError> {
        let row = &self.ledger.instances[id];
        if row.enabled || !row.files.is_empty() {
            return Ok(());
        }
        let marker = checked(game, Path::new(MARK))?;
        let mut proof = Vec::new();
        match fs::File::open(&marker) {
            Ok(f) => {
                f.take(64).read_to_end(&mut proof).map_err(failure)?;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(failure(e)),
        }
        if proof != MARK_BYTES {
            return Err(failure("退出标记不是本试点所写，已保留"));
        }
        check_unregistered_mods(game, &BTreeSet::new())?;
        fs::remove_file(marker).map_err(failure)
    }

    fn settle_stages(&self) -> Result<(), CommandError> {
        for enrollment in self.ledger.instances.values() {
            let game = checked(&self.data, &enrollment.game)?;
            for (name, key) in &enrollment.files {
                let path = stage_name(&game, name)?;
                match CheckedFile::open(&path) {
                    Ok(f)
                        if Some(f.state().map_err(failure)?.id)
                            == self.ledger.objects[key].identity =>
                    {
                        drop(f);
                        fs::remove_file(&path).map_err(failure)?;
                    }
                    Ok(_) => return Err(failure("存在不属于部署记录的暂存文件，已保留")),
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => return Err(failure(e)),
                }
            }
        }
        Ok(())
    }

    // Count actual aliases, not intended placements. A pending projection may
    // have been interrupted before its rename. A disable rename is not an exit.
    fn aliases(&self, key: &str, id: Identity) -> Result<u64, CommandError> {
        let mut names = 1;
        for enrollment in self.ledger.instances.values() {
            let game = checked(&self.data, &enrollment.game)?;
            for (name, k) in &enrollment.files {
                if k == key {
                    for (_, _, file) in names_for(&game, name)? {
                        if file.state().map_err(failure)?.id == id {
                            names += 1;
                        }
                    }
                }
            }
        }
        Ok(names)
    }

    fn verify(&self, key: &str) -> Result<Identity, CommandError> {
        let object = &self.ledger.objects[key];
        let anchor = self.anchor(key)?;
        if !deployment::protected(&anchor).map_err(failure)? {
            return Err(failure(format!(
                "共享对象 {key} 写保护已改变；请拆分或修复"
            )));
        }
        let mut file = CheckedFile::open(&anchor).map_err(failure)?;
        let seen = file.state().map_err(failure)?;
        if object.identity != Some(seen.id)
            || !file.eligible_volume()
            || object.size != seen.len
            || self.aliases(key, seen.id)? != seen.links
            || file.digest().map_err(failure)?.1 != key
        {
            return Err(failure(format!(
                "共享对象 {key} 的来源、链接数或内容不符；不会启动或继续复用"
            )));
        }
        Ok(seen.id)
    }

    fn report(&self, audit: bool) -> Result<SharingReport, CommandError> {
        let mut r = SharingReport {
            audited: audit,
            enabled: self.ledger.enabled,
            enrolled_instances: self.ledger.instances.len(),
            free_bytes: deployment::available_space(&self.dir).map_err(failure)?,
            ..Default::default()
        };
        r.ledger_bytes = fs::metadata(self.dir.join("ledger.json"))
            .map_err(failure)?
            .len();
        let mut active = BTreeMap::<&str, u64>::new();
        for (instance, enrollment) in &self.ledger.instances {
            let game = checked(&self.data, &enrollment.game)?;
            if (!self.ledger.enabled || !enrollment.enabled)
                && enrollment.files.is_empty()
                && checked(&game, Path::new(MARK))?
                    .try_exists()
                    .map_err(failure)?
            {
                r.pending_finalize += 1;
            }
            let mut row = InstanceSharing {
                enabled: enrollment.enabled,
                opted_out: enrollment.opted_out.len(),
                ..Default::default()
            };
            for (name, key) in &enrollment.files {
                match names_for(&game, name) {
                    Ok(names) => {
                        for (_, _, file) in names {
                            let state = file.state().map_err(failure)?;
                            if Some(state.id) == self.ledger.objects[key].identity {
                                r.remaining += 1;
                                r.remaining_copy_bytes += state.len;
                                row.remaining += 1;
                                row.remaining_copy_bytes += state.len;
                                *active.entry(key.as_str()).or_default() += 1;
                            } else if state.links > 1 {
                                r.issues.push(format!("{instance} / {name}：未知文件别名"));
                            }
                        }
                    }
                    Err(e) => r.issues.push(format!("{instance} / {name}：{}", e.message)),
                }
            }
            r.instances.insert(instance.clone(), row);
        }
        for (key, object) in &self.ledger.objects {
            let allocation = (|| {
                let seen = CheckedFile::open(&self.anchor(key)?)
                    .and_then(|f| f.state())
                    .map_err(failure)?;
                let names = active.get(key.as_str()).copied().unwrap_or(0);
                if object.identity != Some(seen.id)
                    || object.size != seen.len
                    || seen.links != names + 1
                {
                    return Err(failure(format!(
                        "共享对象 {key} 的文件身份、长度或链接数不符"
                    )));
                }
                if audit {
                    self.verify(key)?;
                }
                Ok(seen.allocated)
            })();
            if let Err(e) = allocation {
                let owners = self
                    .ledger
                    .instances
                    .iter()
                    .filter_map(|(id, row)| {
                        row.files.values().any(|k| k == key).then_some(id.as_str())
                    })
                    .collect::<Vec<_>>();
                r.issues.push(format!(
                    "{}；已知影响实例：{}",
                    e.message,
                    owners.join(", ")
                ));
            } else if let Ok(Some(allocated)) = allocation {
                match active.get(key.as_str()) {
                    Some(count) => {
                        r.saved_file_allocation_bytes += count.saturating_sub(1) * allocated
                    }
                    None => r.unused_anchor_allocation_bytes += allocated,
                }
            }
        }
        Ok(r)
    }
}

fn names_for(game: &Path, name: &str) -> Result<Vec<(String, PathBuf, CheckedFile)>, CommandError> {
    let mut files = Vec::new();
    for path in [name.to_owned(), format!("{name}.disabled")] {
        let target = checked(game, Path::new(&path))?;
        match CheckedFile::open(&target) {
            Ok(f) => files.push((path, target, f)),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(failure(e)),
        }
    }
    Ok(files)
}

fn stage_name(game: &Path, name: &str) -> Result<PathBuf, CommandError> {
    checked(
        game,
        &Path::new("mods").join(format!(
            ".ylmcl-deployment-{}",
            ylmcl_storage::sha1_hex(name.as_bytes())
        )),
    )
}

fn visible_game(
    store: &Store,
    instance: &LoadedInstance,
) -> Result<(PathBuf, PathBuf), CommandError> {
    if instance.preserves_existing_layout() {
        return Err(failure("试点只接受启动器管理的独立实例目录"));
    }
    let game = local(&instance.game_dir())?;
    let relative = game.strip_prefix(&store.data).map_err(failure)?.to_owned();
    if relative.as_os_str().is_empty() {
        return Err(failure("不能共享整个启动器数据目录"));
    }
    checked(&store.data, &relative)?;
    Ok((game, relative))
}

fn project_pair(
    store: &mut Store,
    left: LoadedInstance,
    right: LoadedInstance,
    archive: &Path,
) -> Result<SharingReport, CommandError> {
    if !cfg!(windows) || !store.ledger.enabled {
        return Err(failure("请先显式开启全局试点（仅本机 NTFS）"));
    }
    let (left_game, left_path) = visible_game(store, &left)?;
    let (right_game, right_path) = visible_game(store, &right)?;
    if left_game == right_game {
        return Err(failure("请选择两个独立实例"));
    }
    let (release, a) = crate::modpack::sharing_release(&left)?;
    let (edition, b) = crate::modpack::sharing_release(&right)?;
    if release != edition
        || crate::environment::profile(&left).components
            != crate::environment::profile(&right).components
    {
        return Err(failure("试点仅接受同一发行 ZIP 和游戏组件的实例"));
    }
    let archive = local(archive)?;
    let mut recovery = CheckedFile::open(&archive).map_err(failure)?;
    if archive.starts_with(&store.dir)
        || archive.starts_with(&left_game)
        || archive.starts_with(&right_game)
        || recovery.state().map_err(failure)?.links != 1
        || recovery.digest().map_err(failure)?.0 != release
    {
        return Err(failure(
            "需要原始且独立的同版发行 ZIP，不会额外复制或移动它",
        ));
    }
    let claims = [
        crate::addons::claims(&left_game)?.1,
        crate::addons::claims(&right_game)?.1,
    ];
    let roots = [
        (left.id(), left_game, left_path),
        (right.id(), right_game, right_path),
    ];
    store.settle_stages()?;
    for (id, _, relative) in &roots {
        let row = store
            .ledger
            .instances
            .entry((*id).into())
            .or_insert_with(|| Enrollment {
                game: relative.clone(),
                enabled: true,
                files: BTreeMap::new(),
                opted_out: BTreeSet::new(),
            });
        if row.game != *relative || !row.enabled {
            return Err(failure("该实例已经退出共享，请保留其选择"));
        }
    }
    store.save()?;
    for (_, game, _) in &roots {
        store.mark(game)?;
    }
    let pool_volume = CheckedFile::open(&store.dir.join("ledger.json"))
        .and_then(|f| f.state())
        .map_err(failure)?
        .id;
    fs::create_dir_all(checked(&store.dir, Path::new("objects"))?).map_err(failure)?;
    let mut projected = 0;
    let mut pending = Vec::new();
    for (name, (sha, size)) in a {
        if b.get(&name) != Some(&(sha.clone(), size))
            || claims
                .iter()
                .any(|paths| paths.contains(&name.to_ascii_lowercase()))
            || roots
                .iter()
                .any(|(id, _, _)| store.ledger.instances[*id].opted_out.contains(&name))
        {
            continue;
        }
        let paths = roots
            .iter()
            .map(|(_, game, _)| checked(game, Path::new(&name)))
            .collect::<Result<Vec<_>, _>>()?;
        let mut inputs = Vec::new();
        for path in &paths {
            let mut f = match CheckedFile::open(path) {
                Ok(f) => f,
                Err(e) if e.kind() == ErrorKind::NotFound => break,
                Err(e) => return Err(failure(e)),
            };
            let seen = f.state().map_err(failure)?;
            if !seen.id.same_volume(pool_volume) {
                return Err(failure("部署对象与两实例必须在同一 NTFS 卷"));
            }
            if seen.len != size || !f.eligible_volume() {
                break;
            }
            let (actual, key) = f.digest().map_err(failure)?;
            if actual != sha {
                break;
            }
            inputs.push((f, seen, key));
        }
        if inputs.len() != 2 || inputs[0].2 != inputs[1].2 {
            continue;
        }
        let key = inputs[0].2.clone();
        // A digest establishes common bytes, not another release's right to
        // this deployment or its recovery source. The pilot holds only one
        // release's recovery evidence per anchor. A same-digest file from
        // another edition stays independent until it has its own evidence.
        if store
            .ledger
            .objects
            .get(&key)
            .is_some_and(|object| object.release != release)
        {
            continue;
        }
        // Unknown links are never adopted, even if their contents match.
        let old_id = store.ledger.objects.get(&key).and_then(|o| o.identity);
        if inputs.iter().enumerate().any(|(i, (_, s, _))| {
            s.links != 1
                && (Some(s.id) != old_id
                    || store.ledger.instances[roots[i].0].files.get(&name) != Some(&key))
        }) {
            continue;
        }
        store
            .ledger
            .objects
            .entry(key.clone())
            .or_insert_with(|| Object {
                identity: None,
                size,
                sha1: sha,
                source: archive.clone(),
                release: release.clone(),
            });
        for ((id, _, _), (_, seen, _)) in roots.iter().zip(&inputs) {
            if Some(seen.id) == old_id {
                continue;
            }
            if store.ledger.instances[*id]
                .files
                .get(&name)
                .is_some_and(|k| k != &key)
            {
                return Err(failure("该文件已有其他部署记录，请先拆分"));
            }
            store
                .ledger
                .instances
                .get_mut(*id)
                .unwrap()
                .files
                .insert(name.clone(), key.clone());
        }
        if inputs.iter().any(|(_, seen, _)| Some(seen.id) != old_id) {
            pending.push(Projection {
                name,
                key,
                paths,
                inputs,
            });
        }
        if pending.len() == BATCH {
            projected += commit_batch(store, &mut pending, &[&roots[0].1, &roots[1].1])?;
        }
    }
    projected += commit_batch(store, &mut pending, &[&roots[0].1, &roots[1].1])?;
    let mut report = store.report(false)?;
    report.projected = projected;
    Ok(report)
}

fn commit_batch(
    store: &mut Store,
    pending: &mut Vec<Projection>,
    games: &[&Path; 2],
) -> Result<usize, CommandError> {
    if pending.is_empty() {
        return Ok(0);
    }
    // Two durable barriers per batch: first own the intended names and any
    // new anchor paths, then own every new file identity before publishing
    // aliases. A crash anywhere between these barriers is resumable.
    store.save()?;
    let mut newly_sealed = BTreeSet::new();
    for item in pending.iter_mut() {
        let key = &item.key;
        if store.ledger.objects[key].identity.is_some() {
            continue;
        }
        let anchor = store.anchor(key)?;
        let seen = if anchor.try_exists().map_err(failure)? {
            if !deployment::protected(&anchor).map_err(failure)? {
                return Err(failure("未完成的共享对象无写保护"));
            }
            let mut f = CheckedFile::open(&anchor).map_err(failure)?;
            let seen = f.state().map_err(failure)?;
            if seen.links != 1 || f.digest().map_err(failure)?.1 != *key {
                return Err(failure("未完成的共享对象状态有冲突"));
            }
            seen
        } else {
            deployment::seal(&mut item.inputs[0].0, &anchor, key).map_err(failure)?
        };
        store.ledger.objects.get_mut(key).unwrap().identity = Some(seen.id);
        newly_sealed.insert(key.clone());
    }
    if !newly_sealed.is_empty() {
        store.save()?;
    }
    let mut verified = BTreeMap::new();
    let mut count = 0;
    for item in pending.drain(..) {
        let physical = if let Some(id) = verified.get(&item.key) {
            *id
        } else {
            let id = store.verify(&item.key)?;
            verified.insert(item.key.clone(), id);
            id
        };
        let anchor = store.anchor(&item.key)?;
        for ((path, (_, state, _)), game) in item.paths.iter().zip(&item.inputs).zip(games) {
            if state.id != physical {
                deployment::project(
                    &anchor,
                    path,
                    &stage_name(game, &item.name)?,
                    physical,
                    state.id,
                )
                .map_err(failure)?;
                count += 1;
            }
        }
    }
    Ok(count)
}

fn collect(store: &mut Store) -> Result<SharingReport, CommandError> {
    store.settle_stages()?;
    let mut stale = Vec::new();
    for (instance, row) in &store.ledger.instances {
        let game = checked(&store.data, &row.game)?;
        for (name, key) in &row.files {
            let id = store.ledger.objects[key].identity;
            let observed = names_for(&game, name)?;
            let mut independent = true;
            for (_, _, file) in observed {
                let state = file.state().map_err(failure)?;
                independent &= state.links == 1 && Some(state.id) != id;
            }
            if independent {
                stale.push((instance.clone(), name.clone()));
            }
        }
    }
    for (id, name) in stale {
        store
            .ledger
            .instances
            .get_mut(&id)
            .unwrap()
            .files
            .remove(&name);
    }
    store.save()?;
    let used = store
        .ledger
        .instances
        .values()
        .flat_map(|row| row.files.values().cloned())
        .collect::<BTreeSet<_>>();
    let mut reclaimed = 0;
    let removable = store
        .ledger
        .objects
        .keys()
        .filter(|key| !used.contains(*key))
        .cloned()
        .collect::<Vec<_>>();
    for key in removable {
        let path = store.anchor(&key)?;
        match CheckedFile::open(&path) {
            Ok(f) => {
                let seen = f.state().map_err(failure)?;
                if seen.links != 1 || Some(seen.id) != store.ledger.objects[&key].identity {
                    continue;
                }
                drop(f);
                if store.verify(&key).is_err() {
                    continue;
                }
                // Open read-only with delete sharing; no write permission changes.
                fs::remove_file(&path).map_err(failure)?;
                reclaimed += 1;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(failure(e)),
        }
        store.ledger.objects.remove(&key);
    }
    store.save()?;
    let mut report = store.report(false)?;
    report.reclaimed = reclaimed;
    Ok(report)
}

async fn detach(
    data: &Path,
    coordination: &SharedCoordination,
    id: &str,
    one: Option<String>,
    keep_changed: bool,
) -> Result<SharingReport, CommandError> {
    let instance = instances::load(data, id)?;
    let _guard = GameWriteGuard::acquire(
        coordination,
        SessionScope::for_instance(&instance),
        BusyOwner::Install("解除共享".into()),
    )?;
    let Some(mut store) = Store::open(data, false)? else {
        return Ok(SharingReport::default());
    };
    let (game, relative) = visible_game(&store, &instance)?;
    let Some(row) = store.ledger.instances.get_mut(id) else {
        return Err(failure("此实例不在共享试点中"));
    };
    if row.game != relative {
        return Err(failure("实例位置已经改变"));
    }
    if let Some(name) = &one {
        if !member_path(name) {
            return Err(failure("请输入 mods/ 下的原始发行 JAR 路径"));
        }
        row.opted_out.insert(name.clone());
    } else {
        row.enabled = false;
    }
    let targets = row
        .files
        .iter()
        .filter(|(name, _)| one.as_ref().is_none_or(|s| s == *name))
        .take(BATCH)
        .map(|(a, b)| (a.clone(), b.clone()))
        .collect::<Vec<_>>();
    store.save()?;
    store.settle_stages()?;
    if targets.is_empty() {
        store.finish_leave(id, &game)?;
        return store.report(false);
    }
    let _install = ylmcl_orchestrator::lock_client_root(&game)
        .await
        .map_err(crate::install_events::install_error)?;
    let mut tx = InstallTransaction::begin(&game).await.map_err(failure)?;
    let mut clear = Vec::new();
    let mut detached = 0;
    for (name, key) in targets {
        let object = &store.ledger.objects[&key];
        let files = names_for(&game, &name)?;
        for (path, _, mut f) in files {
            let seen = f.state().map_err(failure)?;
            if Some(seen.id) != object.identity {
                if seen.links > 1 {
                    return Err(failure(format!("{path} 存在未知别名，未修改")));
                }
                continue;
            }
            let (sha, strong) = f.digest().map_err(failure)?;
            if (strong != key || sha != object.sha1) && !(keep_changed && one.is_some()) {
                return Err(failure(format!(
                    "{path} 已改变；若确认保留此改动，请对这个文件明确使用 --keep-changed"
                )));
            }
            tx.stage_independent(
                Path::new(&path),
                Integrity::Sha1(ExpectedSha1::new(sha, Some(seen.len)).map_err(failure)?),
            )
            .await
            .map_err(failure)?;
            detached += 1;
        }
        clear.push(name);
    }
    if detached > 0 {
        tx.stage_json(".ylmcl/sharing-detached.json", &clear)
            .await
            .map_err(failure)?;
        tx.commit_retained()
            .await
            .map_err(failure)?
            .cleanup()
            .await
            .map_err(failure)?;
    } else {
        tx.abort().await.map_err(failure)?;
    }
    let row = store.ledger.instances.get_mut(id).unwrap();
    for name in clear {
        row.files.remove(&name);
    }
    store.save()?;
    store.finish_leave(id, &game)?;
    let mut result = store.report(false)?;
    result.detached = detached;
    Ok(result)
}

async fn repair(
    data: &Path,
    coordination: &SharedCoordination,
    id: &str,
    name: String,
    archive: Option<PathBuf>,
) -> Result<SharingReport, CommandError> {
    if !member_path(&name) {
        return Err(failure("请输入发行 JAR 的相对路径"));
    }
    let instance = instances::load(data, id)?;
    let _guard = GameWriteGuard::acquire(
        coordination,
        SessionScope::for_instance(&instance),
        BusyOwner::Install("独立修复共享文件".into()),
    )?;
    let mut store = Store::open(data, false)?.ok_or_else(|| failure("缺少共享记录"))?;
    let (game, relative) = visible_game(&store, &instance)?;
    let row = store
        .ledger
        .instances
        .get(id)
        .filter(|row| row.game == relative)
        .ok_or_else(|| failure("实例不在试点记录中"))?;
    let key = row
        .files
        .get(&name)
        .ok_or_else(|| failure("该文件不是已登记的共享文件"))?
        .clone();
    if crate::addons::claims(&game)?
        .1
        .contains(&name.to_ascii_lowercase())
    {
        return Err(failure("附加内容正在管理此路径，请用原有附加内容流程"));
    }
    store.settle_stages()?;
    let object = &store.ledger.objects[&key];
    let entry = crate::modpack::sharing_member(
        &instance,
        &name,
        &object.release,
        &object.sha1,
        object.size,
    )?;
    let archive = local(archive.as_deref().unwrap_or(&object.source))?;
    if archive.starts_with(&store.dir)
        || archive.starts_with(&game)
        || CheckedFile::open(&archive)
            .and_then(|f| f.state())
            .map_err(failure)?
            .links
            != 1
    {
        return Err(failure("请选择独立的原发行 ZIP"));
    }
    let _install = ylmcl_orchestrator::lock_client_root(&game)
        .await
        .map_err(crate::install_events::install_error)?;
    let mut found = names_for(&game, &name)?;
    if found.len() != 1 {
        return Err(failure("原路径状态不唯一或已缺失，请使用整合包的缺件修复"));
    }
    let (relative, path, mut file) = found.pop().unwrap();
    let seen = file.state().map_err(failure)?;
    if Some(seen.id) != object.identity {
        return Err(failure("已有外部独立替换或未知别名，未覆盖玩家文件"));
    }
    let (current_sha, current_strong) = file.digest().map_err(failure)?;
    let edition = object.release.clone();
    let size = object.size;
    let sha = object.sha1.clone();
    // A crash after repairing the bytes must not silently re-enroll them.
    store
        .ledger
        .instances
        .get_mut(id)
        .unwrap()
        .opted_out
        .insert(name.clone());
    store.save()?;
    let mut tx = InstallTransaction::begin(&game).await.map_err(failure)?;
    let part = tx.scratch_dir().join("original-member");
    let strong = key.clone();
    let dest = part.clone();
    let material = tokio::task::spawn_blocking(move || {
        fs::create_dir_all(dest.parent().expect("private part parent")).map_err(failure)?;
        let source = CheckedFile::open(&archive).map_err(failure)?;
        if source.state().map_err(failure)?.links != 1 {
            return Err(failure("发行 ZIP 不是独立文件"));
        }
        let mut pack = ylmcl_orchestrator::zip::VerifiedPackSource::open(&archive, &edition)
            .map_err(failure)?
            .into_archive()
            .map_err(failure)?;
        pack.copy_member(&entry, &dest, size).map_err(failure)?;
        let mut file = CheckedFile::open(&dest).map_err(failure)?;
        if file.digest().map_err(failure)?.1 != strong {
            return Err(failure("独立修复材料与部署证据不同"));
        }
        Ok::<_, CommandError>(())
    })
    .await
    .map_err(failure)?;
    if let Err(e) = material {
        tx.abort().await.map_err(failure)?;
        return Err(e);
    }
    let saved = format!(
        ".ylmcl/sharing-preserved/{}/{}",
        tx.id(),
        name.strip_prefix("mods/").unwrap()
    );
    let transition = async {
        // Always keep the user's previous bytes, without trusting them as
        // recovery material for this or any other instance.
        tx.stage_path(
            Path::new(&saved),
            &path,
            Integrity::sha1(&current_sha, Some(seen.len)).map_err(failure)?,
            Some(&current_strong),
        )
        .await
        .map_err(failure)?;
        tx.stage_part(
            &relative,
            &part,
            Integrity::sha1(&sha, Some(size)).map_err(failure)?,
        )
        .await
        .map_err(failure)?;
        tx.require_current(Path::new(&relative), Some(current_sha))
            .map_err(failure)?;
        tx.require_observed_file(Path::new(&relative), seen.id)
            .map_err(failure)?;
        tx.stage_json(".ylmcl/sharing-detached.json", &[&relative, &saved])
            .await
            .map_err(failure)
    }
    .await;
    if let Err(e) = transition {
        tx.abort().await.map_err(failure)?;
        return Err(e);
    }
    tx.commit_retained()
        .await
        .map_err(failure)?
        .cleanup()
        .await
        .map_err(failure)?;
    let row = store.ledger.instances.get_mut(id).unwrap();
    row.files.remove(&name);
    store.save()?;
    let mut result = store.report(false)?;
    result.detached = 1;
    Ok(result)
}

/// Normal CLI and desktop launches share the same admission point. Use the
/// persisted marker to prohibit a raw-directory launch bypass in YLMCL.
pub(crate) fn validate_launch(
    data: Option<&Path>,
    instance: Option<&LoadedInstance>,
    game: &Path,
) -> Result<(), CommandError> {
    let marked = game.join(MARK).try_exists().map_err(failure)?;
    let (Some(data), Some(instance)) = (data, instance) else {
        return if marked {
            Err(failure("请使用已登记的实例入口启动，或先独立迁出"))
        } else {
            Ok(())
        };
    };
    if !marked
        && !data
            .join(POOL)
            .join("ledger.json")
            .try_exists()
            .map_err(failure)?
    {
        return Ok(());
    }
    let Some(store) = Store::open(data, false)? else {
        return if marked {
            Err(failure("找不到共享关系记录"))
        } else {
            Ok(())
        };
    };
    let Some(row) = store.ledger.instances.get(instance.id()) else {
        return if marked {
            Err(failure("找不到实例共享关系记录"))
        } else {
            Ok(())
        };
    };
    if !marked && row.files.is_empty() {
        return Ok(());
    }
    let actual = local(game)?;
    if actual != checked(&store.data, &row.game)? {
        return Err(failure("实例的运行目录已改变"));
    }
    store.settle_stages()?;
    let mut verified = BTreeSet::new();
    let mut known = BTreeSet::new();
    for (name, key) in &row.files {
        for (relative, _, f) in names_for(&actual, name)? {
            let seen = f.state().map_err(failure)?;
            if Some(seen.id) == store.ledger.objects[key].identity {
                known.insert(relative.to_ascii_lowercase());
                if verified.insert(key) {
                    store.verify(key)?;
                }
            } else if seen.links > 1 {
                return Err(failure(format!("{relative} 存在未知别名")));
            }
        }
    }
    check_unregistered_mods(&actual, &known)
}

fn check_unregistered_mods(game: &Path, known: &BTreeSet<String>) -> Result<(), CommandError> {
    let mods = checked(game, Path::new("mods"))?;
    if mods.try_exists().map_err(failure)? {
        for (count, entry) in fs::read_dir(mods).map_err(failure)?.enumerate() {
            if count == 4096 {
                return Err(failure("mods 目录超过试点可验证范围"));
            }
            let entry = entry.map_err(failure)?;
            let relative =
                format!("mods/{}", entry.file_name().to_string_lossy()).to_ascii_lowercase();
            if (relative.ends_with(".jar") || relative.ends_with(".jar.disabled"))
                && !known.contains(&relative)
                && CheckedFile::open(&entry.path())
                    .and_then(|f| f.state())
                    .map_err(failure)?
                    .links
                    > 1
            {
                return Err(failure(format!("{relative} 有未登记的共享关系")));
            }
        }
    }
    Ok(())
}

impl AppService {
    pub async fn managed_sharing(
        &self,
        action: SharingAction,
    ) -> Result<SharingReport, CommandError> {
        let data = self.require_data_dir()?.to_owned();
        let coordination = self.coordination.clone();
        // Do not release writer ownership merely because a caller dropped the response.
        tokio::spawn(async move {
            match action {
                SharingAction::Drain => {
                    let next = {
                        let Some(store) = Store::open(&data, false)? else {
                            return Ok(SharingReport::default());
                        };
                        if store.ledger.enabled {
                            return Err(failure("请先停用全局共享，再分批解除"));
                        }
                        let mut next = None;
                        for (id, row) in &store.ledger.instances {
                            let game = checked(&store.data, &row.game)?;
                            if !row.files.is_empty()
                                || checked(&game, Path::new(MARK))?
                                    .try_exists()
                                    .map_err(failure)?
                            {
                                next = Some(id.clone());
                                break;
                            }
                        }
                        next
                    };
                    if let Some(id) = next {
                        detach(&data, &coordination, &id, None, false).await
                    } else {
                        Store::open(&data, false)?
                            .map_or_else(|| Ok(SharingReport::default()), |s| s.report(false))
                    }
                }
                SharingAction::Leave { instance } => {
                    detach(&data, &coordination, &instance, None, false).await
                }
                SharingAction::Detach {
                    instance,
                    file,
                    keep_changed,
                } => detach(&data, &coordination, &instance, Some(file), keep_changed).await,
                SharingAction::Repair {
                    instance,
                    file,
                    archive,
                } => repair(&data, &coordination, &instance, file, archive).await,
                other => tokio::task::spawn_blocking(move || {
                    let create = matches!(other, SharingAction::Enable);
                    let Some(mut store) = Store::open(&data, create)? else {
                        return if matches!(
                            other,
                            SharingAction::Status | SharingAction::Disable | SharingAction::Collect
                        ) {
                            Ok(SharingReport::default())
                        } else {
                            Err(failure("尚未启用全局共享"))
                        };
                    };
                    match other {
                        SharingAction::Enable | SharingAction::Disable => {
                            if matches!(other, SharingAction::Enable) && !cfg!(windows) {
                                return Err(failure("共享试点仅支持 Windows NTFS"));
                            }
                            store.ledger.enabled = matches!(other, SharingAction::Enable);
                            store.save()?;
                            store.report(false)
                        }
                        SharingAction::Status => store.report(true),
                        SharingAction::Collect => collect(&mut store),
                        SharingAction::Resume { instance } => {
                            if !store.ledger.enabled {
                                return Err(failure("全局共享已停用"));
                            }
                            store
                                .ledger
                                .instances
                                .get_mut(&instance)
                                .ok_or_else(|| failure("实例不在共享试点中"))?
                                .enabled = true;
                            store.save()?;
                            store.report(false)
                        }
                        SharingAction::Deploy {
                            left,
                            right,
                            archive,
                        } => {
                            let left = instances::load(&data, &left)?;
                            let right = instances::load(&data, &right)?;
                            let _a = GameWriteGuard::acquire(
                                &coordination,
                                SessionScope::for_instance(&left),
                                BusyOwner::Install("共享部署".into()),
                            )?;
                            let _b = GameWriteGuard::acquire(
                                &coordination,
                                SessionScope::for_instance(&right),
                                BusyOwner::Install("共享部署".into()),
                            )?;
                            project_pair(&mut store, left, right, &archive)
                        }
                        _ => unreachable!("async actions handled before spawning"),
                    }
                })
                .await
                .map_err(failure)?,
            }
        })
        .await
        .map_err(failure)?
    }
}
