//! Ordinary worlds and persistent playable copies. No trial receipts and no in-place merges.
use super::experiments::{copy_if, copy_runtime, stamp, tree, world_lock, world_stamp};
use super::*;
use crate::export_selection::{self, Plan, Preset, Review};
use std::collections::{BTreeMap, BTreeSet};
use ylmcl_contract::InstanceSummary;
use ylmcl_core::world::probe::{self, Level};
use ylmcl_storage::atomic::rename_noclobber_blocking;
mod history;
pub use history::RecoveryTarget;
mod incoming;
pub(crate) mod managed_copy;
pub use managed_copy::ManagedCopy;
mod transfer;
pub use incoming::Incoming;

#[derive(Clone, Debug)]
pub struct World {
    pub folder: String,
    pub path: PathBuf,
    pub level: std::result::Result<Level, String>,
}
fn leaf(name: &str) -> Result<&str> {
    if crate::resource_source::safe_file_name(name)? != name || name.starts_with('.') {
        return Err(invalid("需要普通的世界文件夹名称"));
    }
    segment(name)
}
fn normal(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path).map_err(error)?;
    if is_link(&m) || !m.is_dir() {
        return Err(invalid("请使用独立的普通目录"));
    }
    Ok(())
}
fn location(app: &AppService, id: &str) -> Result<PathBuf> {
    let dirs = export_selection::source_root(app, id)?;
    checked_under(&dirs.writable, Path::new("saves"))
}
fn folder(app: &AppService, id: &str, name: &str) -> Result<PathBuf> {
    in_saves(&location(app, id)?, name)
}

fn in_saves(saves: &Path, name: &str) -> Result<PathBuf> {
    let p = checked_under(saves, Path::new(leaf(name)?))?;
    normal(&p)?;
    Ok(p)
}
fn no_overlap(source: &Path, target: &Path) -> Result<()> {
    let src = source.canonicalize().map_err(error)?;
    let dest = target.canonicalize().map_err(error)?;
    if dest.starts_with(&src) {
        return Err(invalid("目标不能位于源资料之内"));
    }
    Ok(())
}
#[derive(Clone, Debug)]
pub enum Destination {
    World {
        folder: String,
        extras: BTreeSet<String>,
    },
    Playable {
        name: String,
        extras: BTreeSet<String>,
    },
}
pub const OPTIONAL: &[&str] = &[
    "options.txt",
    "optionsof.txt",
    "optionsshaders.txt",
    "hotbar.nbt",
    "servers.dat",
    "journeymap",
    "XaeroWorldMap",
    "XaeroMinimap",
    "xaero",
    "voxelmap",
    "ftbchunks",
    "patchouli_data.json",
];
pub const CONTENT: &[&str] = &[
    "mods",
    "config",
    "defaultconfigs",
    "kubejs",
    "scripts",
    "resourcepacks",
    "shaderpacks",
    "global_packs",
    "datapacks",
    "openloader",
    "patchouli_books",
    "configdefaults",
    "crafttweaker",
];

// Resolve the display identity and writable path from one registration.
// Selection is deliberately irrelevant to a reviewed, ID-bound operation.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ReviewedGame {
    row: Box<InstanceSummary>,
    writable: PathBuf,
}
impl ReviewedGame {
    fn read(instance: &instances::LoadedInstance) -> Result<Self> {
        let dirs =
            export_selection::checked_dirs(crate::game_files::GameDirs::for_instance(instance)?)?;
        Ok(Self {
            row: Box::new(instance.summary(false)),
            writable: dirs.writable,
        })
    }

    fn verify(&self, instance: &instances::LoadedInstance) -> Result<()> {
        if Self::read(instance)? != *self {
            return Err(invalid("游戏名称、环境或存档位置已改变，请重新预览"));
        }
        Ok(())
    }

    fn saves(&self) -> Result<PathBuf> {
        checked_under(&self.writable, Path::new("saves"))
    }
    fn reload(&self, app: &AppService) -> Result<instances::LoadedInstance> {
        let current = ordinary(app, &self.row.id)?;
        self.verify(&current)?;
        Ok(current)
    }
}

#[derive(Clone, Debug)]
pub struct CopyReview {
    source: ReviewedGame,
    target: ReviewedGame,
    world: Option<String>,
    destination: Destination,
    new_game_root: Option<PathBuf>,
    digest: String,
    files: usize,
    bytes: u64,
    level: Option<Level>,
}
impl CopyReview {
    pub fn level(&self) -> Option<&Level> {
        self.level.as_ref()
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn files(&self) -> usize {
        self.files
    }
    pub fn destination(&self) -> &Destination {
        &self.destination
    }
    pub fn cross_instance(&self) -> bool {
        self.source.row.id != self.target.row.id
    }
    pub fn source(&self) -> &InstanceSummary {
        &self.source.row
    }
    pub fn target(&self) -> &InstanceSummary {
        &self.target.row
    }
    /// Writable locations used by the review, including per-version isolation.
    pub fn source_directory(&self) -> &Path {
        &self.source.writable
    }
    pub fn target_directory(&self) -> &Path {
        &self.target.writable
    }
    pub fn new_game_root(&self) -> Option<&Path> {
        self.new_game_root.as_deref()
    }
    fn check_new_root(&self, app: &AppService) -> Result<()> {
        if let Some(dir) = &self.new_game_root {
            if crate::storage_center::active(
                app.require_data_dir()?,
                crate::storage_center::Area::Instances,
            )? != *dir
            {
                return Err(invalid("新游戏的存储位置已改变，请重新预览"));
            }
        }
        Ok(())
    }
    fn check_registration(&self, app: &AppService) -> Result<()> {
        self.source.reload(app)?;
        if self.cross_instance() {
            self.target.reload(app)?;
        }
        self.check_new_root(app)
    }
}
#[derive(Debug)]
pub struct Published {
    pub instance_id: String,
    pub path: PathBuf,
    pub created: bool,
}
fn ordinary(app: &AppService, id: &str) -> Result<instances::LoadedInstance> {
    let instance = instances::load(app.require_data_dir()?, id)?;
    if id.starts_with("trial-")
        || instance
            .dir
            .join("trial.json")
            .try_exists()
            .map_err(error)?
    {
        return Err(invalid("诊断试跑不能作为长期副本或迁入目标。"));
    }
    Ok(instance)
}
fn new_world(saves: &Path, name: &str) -> Result<PathBuf> {
    let dest = saves.join(leaf(name)?);
    match fs::symlink_metadata(&dest) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(dest),
        Ok(_) => Err(invalid("已存在同名世界，换一个文件夹名后再试。")),
        Err(e) => Err(error(e)),
    }
}
// A Windows reader may briefly hold the completed directory without
// FILE_SHARE_DELETE. Retry only this final, non-replacing rename on a file worker.
fn publish_directory(
    from: &Path,
    to: &Path,
) -> std::result::Result<(), ylmcl_storage::StorageError> {
    #[cfg(windows)]
    {
        use ylmcl_storage::{directory_identity, StorageError};
        let identity = || {
            let dir = |path: &Path| directory_identity(path).ok().flatten();
            Some((dir(from)?, dir(from.parent()?)?, dir(to.parent()?)?))
        };
        let absent =
            || fs::symlink_metadata(to).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        let before = identity();
        for delay in [12, 30, 60, 120] {
            match rename_noclobber_blocking(from, to) {
                Err(StorageError::Io { ref source, .. })
                    if matches!(source.raw_os_error(), Some(5 | 32 | 33))
                        && before.is_some()
                        && absent() => {}
                result => return result,
            }
            std::thread::sleep(std::time::Duration::from_millis(delay));
            if !absent() || identity() != before {
                return Err(StorageError::PathConflict { path: to.into() });
            }
        }
    }
    rename_noclobber_blocking(from, to)
}

fn publish(stage: tempfile::TempDir, dest: &Path) -> Result<()> {
    publish_directory(stage.path(), dest).map_err(error)?;
    let _ = stage.keep();
    Ok(())
}
fn inspect_files(
    root: &Path,
    world: Option<&str>,
    extras: &BTreeSet<String>,
    output: Option<&Path>,
) -> Result<(String, usize, u64, Option<Level>)> {
    let mut facts = BTreeMap::new();
    let mut total = 0u64;
    let mut level = None;
    let mut paths = vec![];
    if let Some(name) = world {
        let rel = Path::new("saves").join(leaf(name)?);
        let dir = checked_under(root, &rel)?;
        normal(&dir)?;
        level = Some(probe::level(&dir).map_err(invalid)?);
        paths.push(rel);
    }
    for name in extras {
        if !OPTIONAL.contains(&name.as_str()) {
            return Err(invalid("不支持的附带资料"));
        }
        paths.push(PathBuf::from(name));
    }
    for rel in paths {
        let path = checked_under(root, &rel)?;
        let dest = output.map(|out| out.join(&rel));
        if let Some(dst) = &dest {
            if dst.try_exists().map_err(error)? {
                return Err(invalid("资料与候选环境冲突，未覆盖"));
            }
            fs::create_dir_all(dst.parent().unwrap()).map_err(error)?;
        }
        tree(&path, dest.as_deref(), &rel, &mut facts)?;
    }
    for path in facts.keys() {
        total = total.saturating_add(
            fs::metadata(checked_under(root, path)?)
                .map_err(error)?
                .len(),
        );
    }
    Ok((stamp(&facts)?, facts.len(), total, level))
}
impl AppService {
    pub fn worlds(&self, id: &str) -> Result<Vec<World>> {
        self.world_listing(id).map(|(worlds, _)| worlds)
    }
    /// Keep the ownership decision from the same directory resolution as the list.
    /// Display-only data for the selected world. Opening the library does
    /// not decode every save icon. Missing or unusual artwork never blocks a save.
    pub fn world_icon_png(&self, id: &str, name: &str) -> Option<Vec<u8>> {
        use std::io::Read;
        const LIMIT: u64 = 256 * 1024;
        let dir = folder(self, id, name).ok()?;
        let path = checked_under(&dir, Path::new("icon.png")).ok()?;
        let acceptable = |meta: &fs::Metadata| {
            meta.is_file() && crate::version_pools::discovery::ordinary(meta) && meta.len() <= LIMIT
        };
        if !acceptable(&fs::symlink_metadata(&path).ok()?) {
            return None;
        }
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.custom_flags(0x0020_0000);
        }
        let file = options.open(path).ok()?;
        if !acceptable(&file.metadata().ok()?) {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > LIMIT || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
            return None;
        }
        let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
        let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
        (width == height && (1..=512).contains(&width)).then_some(bytes)
    }

    pub fn world_listing(&self, id: &str) -> Result<(Vec<World>, bool)> {
        let dirs = crate::game_files::GameDirs::load(self.require_data_dir()?, id)?;
        normal(&dirs.root)?;
        checked_under(
            &dirs.root,
            dirs.writable.strip_prefix(&dirs.root).map_err(error)?,
        )?;
        let saves = checked_under(&dirs.writable, Path::new("saves"))?;
        if !saves.try_exists().map_err(error)? {
            return Ok((vec![], dirs.shared));
        }
        let mut rows = Vec::new();
        for entry in fs::read_dir(saves).map_err(error)? {
            let e = entry.map_err(error)?;
            let path = e.path();
            if normal(&path).is_err() {
                continue;
            }
            let Some(folder) = e.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if leaf(&folder).is_err() || fs::symlink_metadata(path.join("level.dat")).is_err() {
                continue;
            }
            rows.push(World {
                folder,
                level: probe::level(&path),
                path,
            });
        }
        rows.sort_by(|a, b| {
            b.level
                .as_ref()
                .ok()
                .and_then(|v| v.last_played)
                .cmp(&a.level.as_ref().ok().and_then(|v| v.last_played))
                .then(a.folder.cmp(&b.folder))
        });
        Ok((rows, dirs.shared))
    }
    pub fn world_extras(&self, id: &str) -> Result<Vec<String>> {
        let root = export_selection::source_root(self, id)?.writable;
        let mut names = vec![];
        for name in OPTIONAL {
            if checked_under(&root, Path::new(name))?
                .try_exists()
                .map_err(error)?
            {
                names.push(name.to_string())
            }
        }
        Ok(names)
    }
    pub fn review_world_export(&self, id: &str, name: &str) -> Result<Review> {
        let path = folder(self, id, name)?;
        let prefix = format!("saves/{name}/");
        let catalog = self.export_world_catalog(id, name)?;
        let mut plan = Plan::new(&catalog, Preset::Custom);
        for i in catalog.items.iter().filter(|i| i.path.starts_with(&prefix)) {
            if i.path
                .eq_ignore_ascii_case(&format!("{prefix}session.lock"))
            {
                continue;
            }
            if let Some(reason) = i.blocked {
                return Err(invalid(format!("无法完整导出 {}：{reason}", i.path)));
            }
            plan.files.insert(i.path.clone());
        }
        if !path.join("level.dat").is_file() || !plan.files.contains(&format!("{prefix}level.dat"))
        {
            return Err(invalid("世界资料不完整"));
        }
        self.review_export(&catalog, &plan)
    }
    pub fn review_world_copy(
        &self,
        id: &str,
        world: Option<&str>,
        target: &str,
        destination: Destination,
    ) -> Result<CopyReview> {
        let source = ordinary(self, id)?;
        let _guard = self.stopped(&source)?;
        let source = ReviewedGame::read(&source)?;
        let base = if id == target {
            source.clone()
        } else {
            ReviewedGame::read(&ordinary(self, target)?)?
        };
        let origin = &source.writable;
        let root = &base.writable;
        if id != target
            && root.canonicalize().map_err(error)? == origin.canonicalize().map_err(error)?
        {
            return Err(invalid("两个实例指向同一资料目录，请使用独立的候选环境"));
        }
        let _lock = world
            .map(|name| world_lock(&in_saves(&source.saves()?, name)?))
            .transpose()?;

        let mut new_game_root = None;
        let extra = match &destination {
            Destination::World { folder, extras } => {
                if world.is_none() {
                    return Err(invalid("请选择世界"));
                }
                new_world(&base.saves()?, folder)?;
                if !extras.is_empty() {
                    transfer::check(root, extras)?;
                }
                extras
            }
            Destination::Playable { name, extras } => {
                if name.trim().is_empty() || !base.row.installed {
                    return Err(invalid("需要已安装的游戏和副本名称"));
                }
                new_game_root = Some(crate::storage_center::active(
                    self.require_data_dir()?,
                    crate::storage_center::Area::Instances,
                )?);
                extras
            }
        };
        let (digest, files, bytes, level) = inspect_files(origin, world, extra, None)?;
        Ok(CopyReview {
            source,
            target: base,
            world: world.map(str::to_owned),
            destination,
            new_game_root,
            digest,
            files,
            bytes,
            level,
        })
    }
    pub async fn apply_world_copy(
        &self,
        plan: &CopyReview,
        accept_cross: bool,
    ) -> Result<Published> {
        let service = self.clone();
        let reviewed = plan.clone();
        tokio::task::spawn_blocking(move || service.commit_world_copy(&reviewed, accept_cross))
            .await
            .map_err(error)?
    }
    fn commit_world_copy(&self, plan: &CopyReview, accept_cross: bool) -> Result<Published> {
        if plan.cross_instance() && !accept_cross {
            return Err(invalid("请自行核对游戏版本、加载器、模组与世界兼容性"));
        }
        let data = self.require_data_dir()?;
        plan.check_new_root(self)?;
        let source = plan.source.reload(self)?;
        let base = if plan.cross_instance() {
            plan.target.reload(self)?
        } else {
            source.clone()
        };
        let _source = self.stopped(&source)?;
        let _base = if source.game_dir().canonicalize().map_err(error)?
            != base.game_dir().canonicalize().map_err(error)?
        {
            Some(self.stopped(&base)?)
        } else {
            None
        };
        let origin = &plan.source.writable;
        let root = &plan.target.writable;
        let world = plan.world.as_deref();
        let original = world
            .map(|name| in_saves(&plan.source.saves()?, name))
            .transpose()?;
        let _world = original.as_deref().map(world_lock).transpose()?;
        match &plan.destination {
            Destination::World {
                folder: name,
                extras,
            } => {
                let saves = plan.target.saves()?;
                let dest = new_world(&saves, name)?;
                let parent = original.ok_or_else(|| invalid("未选择世界"))?;
                no_overlap(&parent, root)?;
                if !extras.is_empty() {
                    transfer::check(root, extras)?;
                    let mut facts = BTreeMap::new();
                    let rel = Path::new("saves").join(world.unwrap());
                    tree(&parent, None, &rel, &mut facts)?;
                    for extra in extras {
                        tree(
                            &checked_under(origin, Path::new(extra))?,
                            None,
                            Path::new(extra),
                            &mut facts,
                        )?;
                    }
                    if stamp(&facts)? != plan.digest {
                        return Err(invalid("世界或附带资料已更改"));
                    }
                    tokio::runtime::Handle::current()
                        .block_on(transfer::write(plan, self, &rel, name, extras, &facts))?;
                    return Ok(Published {
                        instance_id: plan.target.row.id.clone(),
                        path: dest,
                        created: false,
                    });
                }
                let stage = tempfile::tempdir_in(root).map_err(error)?;
                let mut facts = BTreeMap::new();
                let rel = Path::new("saves").join(world.unwrap());
                tree(&parent, Some(stage.path()), &rel, &mut facts)?;
                if stamp(&facts)? != plan.digest
                    || inspect_files(origin, world, &BTreeSet::new(), None)?.0 != plan.digest
                {
                    return Err(invalid("世界已改变，请重新预览"));
                }
                plan.check_registration(self)?;
                fs::create_dir_all(&saves).map_err(error)?;
                normal(&saves)?;
                publish(stage, &dest)?;
                Ok(Published {
                    instance_id: plan.target.row.id.clone(),
                    path: dest,
                    created: false,
                })
            }
            Destination::Playable { name, extras } => {
                if !base.is_installed() {
                    return Err(invalid("候选环境尚未安装"));
                }
                no_overlap(&base.game_dir(), data)?;
                no_overlap(origin, data)?;
                let parent = plan
                    .new_game_root()
                    .ok_or_else(|| invalid("缺少新游戏的存放位置"))?;
                fs::create_dir_all(parent).map_err(error)?;
                no_overlap(origin, parent)?;
                no_overlap(&base.game_dir(), parent)?;
                let stage = tempfile::tempdir_in(parent.parent().unwrap_or(data)).map_err(error)?;
                let (dst, version) = stage_environment(&base, root, stage.path())?;
                if inspect_files(origin, world, extras, Some(&dst))?.0 != plan.digest
                    || inspect_files(origin, world, extras, None)?.0 != plan.digest
                {
                    return Err(invalid("世界或附带资料已改变，请重新预览"));
                }

                let id = instances::new_instance_id(parent);
                instances::independent_document(
                    &base,
                    stage.path(),
                    &id,
                    &version,
                    Some((name.trim(), &source.document.identity)),
                )?;
                let dest = parent.join(&id);
                plan.check_registration(self)?;
                publish(stage, &dest)?;
                Ok(Published {
                    instance_id: id,
                    path: dest.join("game"),
                    created: true,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests;
fn stage_environment(
    base: &instances::LoadedInstance,
    root: &Path,
    stage: &Path,
) -> Result<(PathBuf, String)> {
    let dst = stage.join("game");
    fs::create_dir(&dst).map_err(error)?;
    let mut facts = BTreeMap::new();
    let version = copy_runtime(base, &dst, &mut facts)?;
    for dir in CONTENT {
        copy_if(root, &dst, Path::new(dir), &mut facts)?;
    }
    Ok((dst, version))
}
