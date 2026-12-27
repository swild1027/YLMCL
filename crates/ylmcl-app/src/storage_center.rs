//! Machine-local placement rules. Never import authority from a pack or a settings backup.
use crate::{instances, AppService};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use ylmcl_contract::CommandError;
use ylmcl_storage::{deployment::Identity, directory_identity, FileLease};
type Result<T> = std::result::Result<T, CommandError>;
fn err(e: impl std::fmt::Display) -> CommandError {
    CommandError::invalid_argument(e.to_string())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum Area {
    Instances,
    Trials,
    Java,
    Transport,
    Cache,
    Target,
    History,
}
use Area::*;
mod history_places;
pub use history_places::{HistoryPlace, HistoryPlaces};
impl Area {
    fn default_path(self, data: &Path) -> Option<PathBuf> {
        Some(match self {
            Instances | Trials => instances::instances_root(data),
            Java => crate::java::root(data),
            Transport => data.join("acquisition/downloads"),
            Cache => data.join("cache"),
            Target | History => return None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            Instances => "游戏实例",
            Trials => "诊断试跑",
            Java => "受管 Java",
            Transport => "整合包传输暂存",
            Cache => "共享下载缓存",
            Target => "独立安装目录",
            History => "世界备份库",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Instances => {
                "新实例及长期副本。存档、日志、配置与主动保留的修复材料随实例保存，缓存清理不触及。"
            }
            Trials => "试验模板和运行副本。保留对照记录，不作为下载缓存清理。",
            Java => "运行环境与安装暂存。卸载请用 Java 管理，先检查游戏引用。",
            Transport => "在线整合包的临时容器。任务完成后释放，不含主动保留的原包。",
            Cache => "按摘要复用。清理后可能需要重新下载，进行中的任务仍使用受理时的位置。",
            History => "新建世界备份库时优先使用这里。已保存的备份不会随位置设置移动，可在游戏库的「世界备份」中打开。",
            Target => "未指定目录的独立安装使用。已有游戏不会移动或重新登记。",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Location {
    path: PathBuf,
    id: Identity,
}
impl Location {
    fn valid(&self, kind: Area) -> bool {
        self.path.is_absolute()
            && self
                .path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with(&format!("YLMCL-{kind:?}-")))
            && directory_identity(&self.path).ok().flatten() == Some(self.id)
            && self.path.canonicalize().is_ok_and(|real| real == self.path)
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    current: BTreeMap<Area, Location>,
    prior: BTreeMap<Area, Vec<Location>>,
    legacy: BTreeMap<Area, Vec<PathBuf>>,
}
fn load(data: &Path) -> Result<Layout> {
    let path = data.join("storage-locations.json");
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && m.len() < 1024 * 1024 => {
            serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Layout::default()),
        _ => Err(err("本机存储位置记录不可读，已保留原件")),
    }
}
impl Layout {
    fn registered(&self, kind: Area) -> impl Iterator<Item = &Location> {
        self.current
            .get(&kind)
            .into_iter()
            .chain(self.prior.get(&kind).into_iter().flatten())
    }
}
/// The ordinary download settings remain authoritative. A dedicated
/// directory selected here must still be the same directory on retry.
pub(crate) fn check_path(data: Option<&Path>, kind: Area, path: &Path) -> Result<()> {
    if let Some(data) = data.filter(|_| {
        path.file_name().is_some_and(|name| {
            name.to_string_lossy()
                .get(..6)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("YLMCL-"))
        })
    }) {
        let key = crate::java::literal_key(path);
        if let Some(loc) = load(data)?
            .registered(kind)
            .find(|l| crate::java::literal_key(&l.path) == key)
        {
            if !loc.valid(kind) {
                return Err(err("存储目录离线或身份已改变，请核对原位置。"));
            }
        }
    }
    Ok(())
}

pub(crate) fn active(data: &Path, kind: Area) -> Result<PathBuf> {
    match load(data)?.current.get(&kind) {
        Some(loc) if loc.valid(kind) => Ok(loc.path.clone()),
        Some(loc) => Err(err(format!(
            "{} 已离线或目录身份改变，请检查存储中心",
            loc.path.display()
        ))),
        None => kind.default_path(data).ok_or_else(|| err("未指定位置")),
    }
}
pub(crate) fn roots(data: &Path, kind: Area) -> Result<Vec<PathBuf>> {
    roots_with_status(data, kind, |_, _| {})
}

pub(crate) fn roots_with_status(
    data: &Path,
    kind: Area,
    mut unavailable: impl FnMut(Area, &Path),
) -> Result<Vec<PathBuf>> {
    let layout = load(data)?;
    let mut list: Vec<_> = kind.default_path(data).into_iter().collect();
    for area in [kind]
        .into_iter()
        .chain((kind == Instances).then_some(Trials))
    {
        for location in layout.registered(area) {
            if location.valid(area) {
                list.push(location.path.clone());
            } else {
                unavailable(area, &location.path);
            }
        }
    }
    Ok(list)
}
/// A vault may outlive any instance, trial or runtime. Check previous as
/// well as current locations, even if a directory was replaced in place.
pub(crate) fn check_new_history(data: &Path, repo: &Path) -> Result<()> {
    let layout = load(data)?;
    let repo = crate::java::literal_key(repo);
    for area in [Instances, Trials, Java, Transport, Cache, Target] {
        for location in layout.registered(area) {
            let root = crate::java::literal_key(&location.path);
            if repo.starts_with(&root) || root.starts_with(&repo) {
                return Err(err(format!("请在{}的存储位置之外新建备份库", area.label())));
            }
        }
    }
    Ok(())
}

/// A reviewed directory must not absorb another data area. Check both
/// current and retained locations. Old addresses may be absent after a move.
pub(crate) fn protect_removal(data: &Path, directory: &Path) -> Result<()> {
    let layout = load(data)?;
    let root = crate::java::literal_key(&directory.canonicalize().map_err(err)?);
    let nested = |path: &Path| -> Result<bool> {
        Ok(crate::java::literal_key(path).starts_with(&root) && path.try_exists().map_err(err)?)
    };
    if crate::java::key(data).starts_with(&root) {
        return Err(err("此目录包含启动器资料，不能一并移除。"));
    }
    for path in crate::version_pools::registered_paths(data)? {
        if nested(&path)? {
            return Err(err(format!(
                "此目录内还有已登记的游戏，请先移出并核对：{}",
                path.display()
            )));
        }
    }
    for area in [Instances, Trials, Java, Transport, Cache, Target] {
        for location in layout.registered(area) {
            if nested(&location.path)? {
                return Err(err(format!(
                    "此目录包含{}的存储位置，请先移出并核对。",
                    area.label()
                )));
            }
        }
    }
    let known = layout
        .legacy
        .get(&History)
        .into_iter()
        .flatten()
        .chain(layout.registered(History).map(|loc| &loc.path));
    let message = "此目录内有备份库。请先把备份库移到游戏目录外并核对，再删除这份游戏。";
    for path in known {
        if nested(path)? {
            return Err(err(message));
        }
    }
    for name in ["YLMCL-History", "YLMCL-Portable"] {
        let child = directory.join(name);
        if child.join("keys").is_dir() && child.join("snapshots").is_dir() {
            return Err(err(message));
        }
    }
    Ok(())
}

/// A job may use only its original, still registered root. Task JSON
/// alone never authorizes a filesystem location.
impl Location {
    pub(crate) fn pack_root(&self, data: &Path) -> Result<&Path> {
        let registered = self.path == instances::instances_root(data)
            || load(data)?
                .registered(Instances)
                .any(|loc| loc.path == self.path && loc.id == self.id && loc.valid(Instances));
        if !registered || directory_identity(&self.path).map_err(err)? != Some(self.id) {
            return Err(err(
                "整合包原实例目录离线或身份已改变，请恢复原位置再继续。",
            ));
        }
        Ok(&self.path)
    }
}

/// Only older records can own a candidate without a binding. Resolve
/// their exact ID, including private candidates. Never guess from a
/// partial view of the registry, or allocate in today's default root.
pub(crate) fn bind_pack_root(data: &Path, legacy: Option<&str>) -> Result<Location> {
    let default = instances::instances_root(data);
    let path = if let Some(id) = legacy {
        if !instances::valid_instance_id(id) {
            return Err(err("旧任务的候选实例 ID 无效"));
        }
        let layout = load(data)?;
        let mut found = None;
        let mut roots = vec![default.clone()];
        for loc in layout.registered(Instances) {
            if !loc.valid(Instances) {
                return Err(err("旧任务的实例位置无法确认，请先恢复离线目录。"));
            }
            roots.push(loc.path.clone());
        }
        for root in &roots {
            match fs::symlink_metadata(root.join(id)) {
                Ok(_) if found.is_some() => return Err(err("候选实例 ID 重复，请先核对原位置。")),
                Ok(_) => found = Some(root.clone()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(err(e)),
            }
        }
        match found {
            Some(root) => root,
            None if roots.len() == 1 => default.clone(),
            None => return Err(err("旧任务没有可确认的候选位置，未新建同名实例。")),
        }
    } else {
        active(data, Instances)?
    };
    if path == default && legacy.is_none() {
        fs::create_dir_all(&path).map_err(err)?;
    }
    let id = directory_identity(&path)
        .map_err(err)?
        .ok_or_else(|| err("整合包实例根目录不可用"))?;
    let loc = Location { path, id };
    loc.pack_root(data)?;
    Ok(loc)
}

pub(crate) fn instance_dir(data: &Path, id: &str) -> PathBuf {
    let default = instances::instances_root(data).join(id);
    if default.exists() {
        return default;
    }
    roots(data, Instances)
        .unwrap_or_default()
        .into_iter()
        .skip(1)
        .map(|root| root.join(id))
        .find(|path| path.exists())
        .unwrap_or(default)
}

impl AppService {
    /// Keep locally opened vault paths, never passwords or
    /// permission to restore, subscribe or clean them.
    pub fn remember_history_location(&self, store: &ylmcl_history::Store) -> Result<()> {
        let data = self.require_data_dir()?;
        let path = store.path().canonicalize().map_err(err)?;
        let _lease = FileLease::try_acquire(&data.join("storage-locations.lock"), false)
            .map_err(err)?
            .ok_or_else(|| err("正在设置存储位置"))?;
        let mut layout = load(data)?;
        if layout
            .registered(History)
            .any(|l| path.starts_with(&l.path))
        {
            return Ok(());
        }
        let history = layout.legacy.entry(History).or_default();
        if history.contains(&path) {
            return Ok(());
        }
        history.push(path);
        let bytes = serde_json::to_vec_pretty(&layout).map_err(err)?;
        if bytes.len() >= 1024 * 1024 {
            return Err(err("位置记录已达上限"));
        }
        ylmcl_storage::write_atomic_blocking(data.join("storage-locations.json"), &bytes)
            .map_err(err)
    }
    pub fn history_destination(&self) -> Result<Option<PathBuf>> {
        let data = self.require_data_dir()?;
        let layout = load(data)?;
        Ok(layout
            .current
            .get(&History)
            .filter(|l| l.valid(History))
            .map(|l| l.path.clone()))
    }
    /// Reserve a new dedicated child only. The selected parent and all prior
    /// roots keep their contents and their ownership.
    pub fn set_future_storage(&self, kind: Area, parent: Option<&Path>) -> Result<PathBuf> {
        self.apply_future_storage(kind, parent, None)
    }

    /// Use the placement that was actually shown to the player, not whichever
    /// directory happens to be active when the dialog is finally confirmed.
    pub fn set_reviewed_storage(
        &self,
        shown: &StorageLocation,
        parent: Option<&Path>,
    ) -> Result<PathBuf> {
        let kind = shown
            .area
            .filter(|_| !shown.previous)
            .ok_or_else(|| err("只能调整当前位置"))?;
        self.apply_future_storage(kind, parent, Some(shown))
    }

    fn apply_future_storage(
        &self,
        kind: Area,
        parent: Option<&Path>,
        shown: Option<&StorageLocation>,
    ) -> Result<PathBuf> {
        let data = self.require_data_dir()?;
        fs::create_dir_all(data).map_err(err)?;
        let _lease = FileLease::try_acquire(&data.join("storage-locations.lock"), false)
            .map_err(err)?
            .ok_or_else(|| err("存储位置正在修改"))?;
        let mut layout = load(data)?;
        let old = instances::launcher_settings(data)?;
        if let Some(shown) = shown {
            let current = self.current_storage(kind, data, &layout, &old.download);
            let bound = layout.registered(kind).find(|v| v.path == current);
            if shown.path != current
                || shown.registered_id != bound.map(|v| v.id)
                || shown.availability
                    != availability(
                        &current,
                        Some(kind),
                        bound,
                        current.starts_with(data) && current == shown.reset_path,
                    )
            {
                return Err(err("位置已变化，原文件未移动。请刷新位置后重新选择。"));
            }
        }
        let mut next = old.clone();
        let prior = match kind {
            Cache => old.download.cache_dir.clone(),
            Target => old.download.target_dir.clone(),
            _ => None,
        };
        if let Some(path) = prior {
            let paths = layout.legacy.entry(kind).or_default();
            if !paths.contains(&path) {
                paths.push(path)
            }
        }
        let loc = if let Some(base) = parent {
            if !base.is_absolute() {
                return Err(err("请选择已有的绝对目录"));
            }
            let base = base.canonicalize().map_err(err)?;
            if layout
                .legacy
                .get(&History)
                .into_iter()
                .flatten()
                .any(|p| base.starts_with(p))
            {
                return Err(err("不能在备份库内建立其他存储区"));
            }
            let profile = data.canonicalize().map_err(err)?;
            if base.starts_with(&profile)
                || [Instances, Trials, Java, Cache, Target, Transport, History]
                    .into_iter()
                    .any(|area| layout.registered(area).any(|l| base.starts_with(&l.path)))
            {
                return Err(err("请选择资料区和受管目录以外的位置"));
            }
            if crate::version_pools::registered_paths(data)?
                .iter()
                .any(|root| root.canonicalize().is_ok_and(|r| base.starts_with(r)))
                || base.ancestors().any(|dir| {
                    dir.join("level.dat").is_file()
                        || dir.join("server.properties").is_file()
                        || dir.join("snapshots").is_dir() && dir.join("keys").is_dir()
                })
            {
                return Err(err("不能在游戏、世界、服务器或备份库内建立存储区"));
            }
            let dir = tempfile::Builder::new()
                .prefix(&format!("YLMCL-{kind:?}-"))
                .tempdir_in(base)
                .map_err(err)?;
            let path = dir.path().canonicalize().map_err(err)?;
            let id = directory_identity(&path)
                .map_err(err)?
                .ok_or_else(|| err("无法识别目标目录"))?;
            let _ = dir.keep();
            Some(Location { path, id })
        } else {
            None
        };
        let path = loc.as_ref().map(|l| l.path.clone());
        if let Some(prev) = layout.current.remove(&kind) {
            layout.prior.entry(kind).or_default().push(prev)
        }
        if let Some(loc) = loc {
            layout.current.insert(kind, loc);
        }
        let bytes = serde_json::to_vec_pretty(&layout).map_err(err)?;
        if bytes.len() >= 1024 * 1024 {
            return Err(err("位置记录已达上限"));
        }
        ylmcl_storage::write_atomic_blocking(data.join("storage-locations.json"), &bytes)
            .map_err(err)?;
        if matches!(kind, Cache | Target) {
            if kind == Cache {
                next.download.cache_dir = path.clone()
            } else {
                next.download.target_dir = path.clone()
            }
            self.set_launcher_settings_if_unchanged(
                ylmcl_contract::SetLauncherSettingsRequest { settings: next },
                Some(&old),
            )?;
        }
        Ok(path.or_else(|| kind.default_path(data)).unwrap_or_default())
    }
}

/// This is an observation for the UI, not a capability to read or delete.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Availability {
    Online,
    Choose,
    Uncreated,
    Unavailable,
    Changed,
}

fn availability(
    path: &Path,
    area: Option<Area>,
    bound: Option<&Location>,
    default: bool,
) -> Availability {
    use Availability::*;
    if path.as_os_str().is_empty() {
        return Choose;
    }
    match fs::metadata(path) {
        Ok(m) if !m.is_dir() => Changed,
        Ok(_) if bound.zip(area).is_some_and(|(loc, kind)| !loc.valid(kind)) => Changed,
        Ok(_) => Online,
        Err(e) if default && bound.is_none() && e.kind() == std::io::ErrorKind::NotFound => {
            Uncreated
        }
        Err(_) => Unavailable,
    }
}

#[derive(Clone)]
pub struct StorageLocation {
    pub area: Option<Area>,
    pub label: String,
    pub path: PathBuf,
    pub detail: &'static str,
    pub previous: bool,
    pub online: bool,
    pub availability: Availability,
    pub reset_path: PathBuf,
    registered_id: Option<Identity>,
    filter: Filter,
}
#[derive(Clone, Copy)]
enum Filter {
    All,
    Cache,
    Games,
    Trials,
}
#[derive(Default, Debug)]
pub struct Usage {
    pub files: u64,
    pub logical: u64,
    pub allocated: Option<u64>,
    pub shared: u64,
    pub skipped: u64,
}
impl StorageLocation {
    /// Explicit, per-location inventory; never enumerate the profile or an entire volume.
    pub fn measure(&self) -> Result<Usage> {
        if let Some(id) = self.registered_id {
            if directory_identity(&self.path).ok().flatten() != Some(id) {
                return Err(err("这个位置已经变化。请刷新位置，未统计同名替代目录。"));
            }
        }
        if !self.online || self.path.parent().is_none() {
            return Err(err("此位置不能直接统计"));
        }
        let mut stats = Usage {
            allocated: Some(0),
            ..Default::default()
        };
        let mut linked = std::collections::HashSet::new();
        let mut todo = vec![self.path.clone()];
        while let Some(dir) = todo.pop() {
            if directory_identity(&dir).ok().flatten().is_none() {
                stats.skipped += 1;
                continue;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                stats.skipped += 1;
                continue;
            };
            for item in entries {
                let Ok(entry) = item else {
                    stats.skipped += 1;
                    continue;
                };
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if dir == self.path {
                    match self.filter {
                        Filter::Games if name.starts_with("trial-") => continue,
                        Filter::Trials if !name.starts_with("trial-") => continue,
                        Filter::Cache
                            if !name.split_once('.').is_some_and(|(key, ext)| {
                                key.len() == 40
                                    && key.bytes().all(|b| b.is_ascii_hexdigit())
                                    && matches!(
                                        ext,
                                        "blob"
                                            | "blob.part"
                                            | "blob.part.meta"
                                            | "part"
                                            | "part.meta"
                                    )
                            }) =>
                        {
                            continue
                        }
                        _ => {}
                    }
                }
                let path = entry.path();
                #[cfg(windows)]
                if let Some((len, allocated)) = ylmcl_storage::single_file_usage(&path) {
                    stats.files += 1;
                    stats.logical = stats.logical.saturating_add(len);
                    stats.allocated = stats.allocated.map(|sum| sum.saturating_add(allocated));
                    continue;
                }
                let Ok(m) = fs::symlink_metadata(&path) else {
                    stats.skipped += 1;
                    continue;
                };
                if crate::player::is_link(&m) {
                    stats.skipped += 1;
                    continue;
                }
                if m.is_dir() {
                    if !matches!(self.filter, Filter::Cache) {
                        todo.push(path)
                    }
                    continue;
                }
                if !m.is_file() {
                    stats.skipped += 1;
                    continue;
                }
                stats.files += 1;
                stats.logical = stats.logical.saturating_add(m.len());
                if let Ok(state) = ylmcl_storage::deployment::observe_usage(&path) {
                    if state.links > 1 {
                        stats.shared += 1;
                        if !linked.insert(state.id) {
                            continue;
                        }
                    }
                    stats.allocated = stats
                        .allocated
                        .zip(state.allocated)
                        .and_then(|(a, b)| a.checked_add(b));
                } else {
                    stats.allocated = None
                }
            }
        }
        Ok(stats)
    }
}
impl AppService {
    fn reset_storage_path(&self, area: Area, data: &Path) -> PathBuf {
        match area {
            Cache => self
                .config
                .cache
                .clone()
                .or_else(|| area.default_path(data)),
            _ => area.default_path(data),
        }
        .unwrap_or_default()
    }
    fn current_storage(
        &self,
        area: Area,
        data: &Path,
        layout: &Layout,
        download: &ylmcl_contract::DownloadSettings,
    ) -> PathBuf {
        match area {
            Cache => download.cache_dir.clone(),
            Target => download.target_dir.clone(),
            _ => layout.current.get(&area).map(|l| l.path.clone()),
        }
        .unwrap_or_else(|| self.reset_storage_path(area, data))
    }

    pub fn storage_locations(&self) -> Result<Vec<StorageLocation>> {
        let data = self.require_data_dir()?;
        let layout = load(data)?;
        let download = instances::launcher_settings(data)?.download;
        let mut rows = vec![];
        for area in [Cache, Instances, Trials, Java, Transport, Target, History] {
            let default = area.default_path(data);
            let reset_path = self.reset_storage_path(area, data);
            let chosen = self.current_storage(area, data, &layout, &download);
            let mut seen = std::collections::BTreeSet::new();
            for path in std::iter::once(chosen.clone())
                .chain(default)
                .chain(layout.registered(area).map(|l| l.path.clone()))
                .chain(layout.legacy.get(&area).into_iter().flatten().cloned())
            {
                if !seen.insert(path.clone()) {
                    continue;
                }
                let previous = path != chosen;
                let bound = layout.registered(area).find(|l| l.path == path);
                let availability = availability(
                    &path,
                    Some(area),
                    bound,
                    path.starts_with(data) && path == reset_path,
                );
                let online = availability == Availability::Online;
                let registered_id = bound.map(|l| l.id);
                let filter = match area {
                    Cache => Filter::Cache,
                    Trials => Filter::Trials,
                    Instances => Filter::Games,
                    _ => Filter::All,
                };
                rows.push(StorageLocation {
                    area: Some(area),
                    label: area.label().into(),
                    path,
                    detail: area.detail(),
                    previous,
                    online,
                    availability,
                    registered_id,
                    reset_path: reset_path.clone(),
                    filter,
                });
            }
        }
        let mut add = |label: &str, path: PathBuf, detail: &'static str| {
            let availability = availability(&path, None, None, path.starts_with(data));
            rows.push(StorageLocation {
                area: None,
                label: label.into(),
                online: availability == Availability::Online,
                availability,
                registered_id: None,
                reset_path: PathBuf::new(),
                path,
                detail,
                previous: false,
                filter: Filter::All,
            });
        };
        for (name, rel, reason) in [
            (
                "受管共享池",
                "managed-sharing",
                "仅显式授权的共享。锚点与实例可能引用同一文件，请在实例共享管理中解除。",
            ),
            (
                "下载任务记录",
                "acquisition/tasks",
                "用于恢复任务，保留任务受理时的缓存位置。",
            ),
            (
                "资源收据",
                "acquisition/receipts",
                "用于识别来源、依赖和玩家选择，不随缓存回收。",
            ),
            (
                "图像缓存",
                "cache/rasters",
                "界面素材，独立于发行文件缓存。",
            ),
            (
                "Mod 解析索引",
                "cache/jars",
                "按需重建的描述信息，不含原始 Mod。",
            ),
            (
                "历史来源设置",
                "history-sources",
                "只含本机的自动收录设置。可在游戏库的「世界备份」中选择和管理备份库。",
            ),
            (
                "服主套件资料",
                "server-suite/data",
                "包含服主登记及备份。服务目录和外部数据库由服主独立管理。",
            ),
        ] {
            add(name, data.join(rel), reason)
        }
        // The following paths are parts of an instance, never extra cache occupancy.
        if let Ok(registry) = instances::load_registry(data) {
            for i in registry
                .instances
                .iter()
                .filter(|i| !i.is_local() && !i.id().starts_with("trial-"))
            {
                let materials = i.dir.join("pack-materials");
                if materials.is_dir() {
                    add(
                        &format!("{} · 修复材料", i.document.name),
                        materials,
                        "已计入游戏实例。含发行清单及按选择留存的原包和材料，下载缓存清理不触及。",
                    )
                }
                let logs = i.game_dir().join(".ylmcl/logs");
                if logs.is_dir() {
                    add(
                        &format!("{} · 启动日志", i.document.name),
                        logs,
                        "已计入游戏实例。随实例保存，用于回看运行记录。",
                    )
                }
            }
        }
        for path in crate::version_pools::registered_paths(data)? {
            add(
                "外部版本根",
                path,
                "由玩家管理，修改登记不会迁移游戏或回收空间。",
            )
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_distinguishes_offline_replacement_and_a_new_selection() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("profile");
        let service = AppService::new(crate::AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap();
        let current = |area| {
            service
                .storage_locations()
                .unwrap()
                .into_iter()
                .find(|r| r.area == Some(area) && !r.previous)
                .unwrap()
        };
        assert_eq!(current(History).availability, Availability::Choose);
        assert_eq!(
            availability(&data.join("absent"), Some(Transport), None, true),
            Availability::Uncreated
        );
        let initial = current(Instances);
        let chosen = service
            .set_reviewed_storage(&initial, Some(dir.path()))
            .unwrap();
        let snapshot = current(Instances);
        assert_eq!(snapshot.path, chosen);
        assert_eq!(snapshot.availability, Availability::Online);
        assert!(service.set_reviewed_storage(&initial, None).is_err());
        let moved = dir.path().join("different-name");
        fs::rename(&chosen, &moved).unwrap();
        assert_eq!(current(Instances).availability, Availability::Unavailable);
        fs::create_dir(&chosen).unwrap();
        let untouched = chosen.join("player-file");
        fs::write(&untouched, b"retained").unwrap();
        assert_eq!(current(Instances).availability, Availability::Changed);
        assert!(snapshot.measure().is_err());
        assert!(service.set_reviewed_storage(&snapshot, None).is_err());
        let reviewed = current(Instances);
        assert_eq!(
            service.set_reviewed_storage(&reviewed, None).unwrap(),
            initial.path
        );
        assert_eq!(fs::read(untouched).unwrap(), b"retained");
        assert!(moved.is_dir());
        let prior = service
            .storage_locations()
            .unwrap()
            .into_iter()
            .find(|r| r.previous && r.path == chosen)
            .unwrap();
        assert!(service.set_reviewed_storage(&prior, None).is_err());
    }

    #[test]
    fn measure_distinguishes_logical_bytes_and_aliases() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("payload");
        fs::write(&file, vec![1; 32768]).unwrap();
        let row = StorageLocation {
            area: None,
            label: "sample".into(),
            path: dir.path().into(),
            detail: "",
            previous: false,
            online: true,
            availability: Availability::Online,
            registered_id: None,
            reset_path: PathBuf::new(),
            filter: Filter::All,
        };
        let one = row.measure().unwrap();
        fs::hard_link(&file, dir.path().join("alias")).unwrap();
        let two = row.measure().unwrap();
        assert_eq!(two.logical, 65536);
        assert_eq!(two.shared, 2);
        assert_eq!(one.allocated, two.allocated);
        println!(
            "same file: logical={} allocated={:?}",
            two.logical, two.allocated
        );
    }
    #[tokio::test]
    async fn library_and_actions_resolve_the_same_registration_across_roots() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("profile");
        let svc = AppService::new(crate::AppConfig {
            data_dir: Some(data),
            ..Default::default()
        })
        .unwrap();
        let select = |name| {
            let base = temp.path().join(name);
            fs::create_dir(&base).unwrap();
            svc.set_future_storage(Instances, Some(&base)).unwrap()
        };
        let old = select("a");
        let row = svc
            .create_instance(ylmcl_contract::CreateInstanceRequest::new("one", "1.20.1"))
            .unwrap();
        // A manual copy retains its ID. Lexical order differs from the
        // storage resolver's order, even when both names are canonical.
        let current = select("z");
        let copy = current.join(&row.id);
        fs::create_dir_all(copy.join("game")).unwrap();
        fs::copy(
            old.join(&row.id).join("instance.json"),
            copy.join("instance.json"),
        )
        .unwrap();
        let list = svc.list_instances().unwrap();
        assert_eq!(list.instances.len(), 1);
        assert_eq!(
            list.instances[0].game_dir,
            svc.instance(&row.id).unwrap().game_dir
        );
        assert_eq!(list.instances[0].game_dir, copy.join("game"));
        assert_eq!(list.issues.len(), 1);
        let previous = old.join(&row.id).join("instance.json");
        let saved = fs::read(&previous).unwrap();
        let changed = svc
            .rename_instance(ylmcl_contract::RenameInstanceRequest {
                instance_id: row.id.clone(),
                name: "selected copy".into(),
            })
            .unwrap();
        assert_eq!(changed.game_dir, copy.join("game"));
        assert_eq!(
            svc.list_instances().unwrap().instances[0].name,
            "selected copy"
        );
        assert_eq!(fs::read(previous).unwrap(), saved);
        fs::rename(&current, temp.path().join("unplugged")).unwrap();
        let (list, attention) = svc.open_instances_with_storage().await.unwrap();
        assert_eq!(attention, Some(Instances));
        assert_eq!(list.instances[0].game_dir, row.game_dir);
        assert!(list
            .issues
            .iter()
            .any(|i| i.path == current && i.message.contains("离线")));
    }

    #[test]
    fn new_roots_preserve_old_instances_and_reject_replaced_directories() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("profile");
        let svc = AppService::new(crate::AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap();
        let new = |name: &str| {
            svc.create_instance(ylmcl_contract::CreateInstanceRequest::new(name, "1.20.1"))
        };
        let old = new("old").unwrap();
        fs::write(old.game_dir.join("proof"), "old").unwrap();
        assert!(svc
            .set_future_storage(Instances, Some(&old.game_dir))
            .is_err());
        let first = svc
            .set_future_storage(Instances, Some(temp.path()))
            .unwrap();
        let middle = new("middle").unwrap();
        assert!(middle.game_dir.starts_with(&first));
        fs::write(middle.game_dir.join("proof"), "middle").unwrap();
        let second = svc
            .set_future_storage(Instances, Some(temp.path()))
            .unwrap();
        assert!(new("new").unwrap().game_dir.starts_with(&second));
        assert_eq!(svc.list_instances().unwrap().instances.len(), 3);
        for i in [&old, &middle] {
            assert_eq!(svc.instance(&i.id).unwrap().game_dir, i.game_dir);
            assert_eq!(
                fs::read_to_string(i.game_dir.join("proof")).unwrap(),
                i.name
            );
        }
        let rows = svc.storage_locations().unwrap();
        assert!(rows
            .iter()
            .any(|r| r.previous && r.path == first && r.measure().unwrap().logical > 0));
        fs::rename(&second, temp.path().join("offline")).unwrap();
        fs::create_dir(&second).unwrap();
        assert!(new("must stop").is_err());
        assert_eq!(fs::read_dir(&second).unwrap().count(), 0);
        svc.set_future_storage(Instances, None).unwrap();
        assert!(new("default")
            .unwrap()
            .game_dir
            .starts_with(data.join("instances")));
        for kind in [Cache, Java, Transport, Trials, Target, History] {
            let location = svc.set_future_storage(kind, Some(temp.path())).unwrap();
            assert!(svc
                .storage_locations()
                .unwrap()
                .iter()
                .any(|r| r.area == Some(kind) && !r.previous && r.path == location));
            svc.set_future_storage(kind, None).unwrap();
            assert!(svc
                .storage_locations()
                .unwrap()
                .iter()
                .any(|r| r.previous && r.path == location));
        }
    }
}
