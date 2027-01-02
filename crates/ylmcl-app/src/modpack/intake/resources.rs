//! One ordinary dropped game resource, explicitly bound to one instance.
//! The source remains untouched. Normal ZIPs keep their original bytes.
//! Folders and one-level wrappers become standalone, root-correct ZIPs.
use super::{compatibility::Rules, identify, Advice, Compatibility, Kind, PackArchive};
use crate::{
    addons::PackTree,
    game_files::GameDirs,
    instances,
    resource_install::{self, WorldWrite},
    resource_source, runtime, AppService, DataPackWorld, ModImportPreview,
};
use std::{
    fs,
    path::{Path, PathBuf},
};
use ylmcl_contract::{
    CommandError, InstallLocalModRequest, InstanceSummary, ResourceInstallTarget,
};
use ylmcl_storage::{
    atomic,
    deployment::{CheckedFile, Identity},
    directory_identity,
    jar_index::JarObservation,
};

const INVALID: &str = "无法核对拖入文件的内容，请检查文件后重新拖入。";

impl Kind {
    pub fn game_resource(self) -> bool {
        matches!(
            self,
            Self::Mod | Self::DataPack | Self::ResourcePack | Self::Shaders | Self::CombinedPack
        )
    }
    pub fn resource_name(self) -> &'static str {
        match self {
            Self::Mod => "模组",
            Self::DataPack => "数据包",
            Self::ResourcePack => "资源包",
            Self::Shaders => "光影包",
            Self::CombinedPack => "资源包和数据包",
            _ => "文件",
        }
    }
}

enum Source {
    File(ModImportPreview),
    Tree(PackTree),
}

pub struct GameResource {
    path: PathBuf,
    name: String,
    kind: Kind,
    rules: Rules,
    source: Source,
}

/// Keep the validated central directory only for this one file. A bulk drop
/// does not need to reopen it or keep archives open across the selection UI.
pub struct LocalInput<'a> {
    path: &'a Path,
    kind: Kind,
    zip: Option<(PackArchive, JarObservation)>,
}

impl<'a> LocalInput<'a> {
    pub fn probe(path: &'a Path) -> Result<Self, String> {
        let mut zip = None;
        let kind = super::classify(path, |jar| {
            let before = JarObservation::read(path);
            let mut opened = super::open_zip(path)?;
            let kind = super::archive(&mut opened, jar)?;
            if kind.game_resource() {
                zip = Some((opened, before.ok_or(INVALID)?));
            }
            Ok(kind)
        })?;
        Ok(Self { path, kind, zip })
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn into_game_resource(self) -> Result<GameResource, String> {
        let Self { path, kind, zip } = self;
        if !kind.game_resource() {
            return Err("这不是可添加到游戏的资源。".into());
        }
        let leaf = path.file_name().and_then(|p| p.to_str()).ok_or(INVALID)?;
        if resource_source::checked_file_name(leaf).map_err(|_| INVALID)? != leaf
            || leaf.starts_with('.')
        {
            return Err("请先为资源使用普通文件名。".into());
        }
        let mut name = leaf.to_owned();
        let (source, rules) = if let Some((mut z, before)) = zip {
            let file =
                ModImportPreview::read_observed(path.into(), before).map_err(|e| e.message)?;
            let (wrapped, rules) = if kind == Kind::Mod {
                (String::new(), Rules::jar(&mut z)?)
            } else {
                if !leaf.to_ascii_lowercase().ends_with(".zip") {
                    return Err("资源压缩包需要使用 .zip 扩展名。".into());
                }
                pack_header(kind, &mut z)?
            };
            let packed = if wrapped.is_empty() {
                None
            } else {
                Some(PackTree::inspect(path, &wrapped).map_err(|e| e.message)?.0)
            };
            if !file.unchanged() {
                return Err(INVALID.into());
            }
            (
                packed.map(Source::Tree).unwrap_or(Source::File(file)),
                rules,
            )
        } else {
            name.push_str(".zip");
            let (tree, meta) = PackTree::inspect(path, "").map_err(|e| e.message)?;
            let rules = if kind == Kind::Shaders {
                Rules::Shader
            } else {
                Rules::pack(&meta.ok_or(INVALID)?)
            };
            (Source::Tree(tree), rules)
        };
        Ok(GameResource {
            path: path.into(),
            name,
            kind,
            rules,
            source,
        })
    }
}

fn pack_header(kind: Kind, z: &mut PackArchive) -> Result<(String, Rules), String> {
    if kind == Kind::Shaders {
        let root = z
            .entry_names()
            .find_map(|n| {
                if n.starts_with("shaders/") {
                    return Some(String::new());
                }
                let (wrapper, rest) = n.split_once('/')?;
                rest.starts_with("shaders/").then(|| format!("{wrapper}/"))
            })
            .ok_or(INVALID)?;
        Ok((root, Rules::Shader))
    } else {
        let prefix = z
            .entry_names()
            .find_map(|n| {
                n.strip_suffix("pack.mcmeta")
                    .filter(|p| p.is_empty() || (p.ends_with('/') && p.matches('/').count() == 1))
            })
            .ok_or(INVALID)?
            .to_owned();
        let meta = z.read(&format!("{prefix}pack.mcmeta"), 1 << 20)?;
        Ok((prefix, Rules::pack(&meta)))
    }
}

impl GameResource {
    /// Reading never creates an instance, runs Java or enables a resource.
    pub fn read(path: &Path) -> Result<Self, String> {
        LocalInput::probe(path)?.into_game_resource()
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn file_name(&self) -> &str {
        &self.name
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn description(&self, kind: Kind) -> String {
        self.rules.description(kind)
    }
    pub fn advice(&self, kind: Kind, game: &InstanceSummary) -> Advice {
        self.rules.evaluate(kind, game)
    }
    pub fn needs_confirmation(&self, kind: Kind, game: &InstanceSummary) -> bool {
        kind != Kind::Shaders && self.advice(kind, game).compatibility != Compatibility::Match
    }
}

fn invalid(msg: impl Into<String>) -> CommandError {
    CommandError::invalid_argument(msg)
}
fn changed() -> CommandError {
    invalid("目标游戏、版本或目录已变化，请核对当前选择。")
}
fn disk(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        ylmcl_contract::ErrorCode::InstallFailed,
        format!("无法读写资源文件。{e}"),
    )
}

pub struct DropDestination {
    game: InstanceSummary,
    kind: Kind,
    world: Option<DataPackWorld>,
    folder: PathBuf,
    writable: PathBuf,
    root_id: Option<Identity>,
    base_id: Option<Identity>,
    folder_id: Option<Identity>,
    created: std::sync::OnceLock<(Identity, Identity)>,
}

impl DropDestination {
    /// The custom collection editor writes relative to the game root and
    /// expects the ZIP as-is. It must never escape a version's isolated path.
    pub fn can_customize(&self, item: &GameResource) -> bool {
        item.kind == Kind::ResourcePack
            && self.kind == item.kind
            && self.writable == self.game.game_dir
            && matches!(item.source, Source::File(_))
    }

    fn check_game(&self, app: &AppService, dirs: &GameDirs) -> Result<(), CommandError> {
        let live = instances::load(app.require_data_dir()?, &self.game.id)?;
        let now = GameDirs::for_instance(&live)?;
        now.require_isolation()?;
        let shown = &self.game;
        if live.document.created_unix_ms != shown.created_unix_ms
            || live.document.install_revision != shown.install_revision
            || live.document.components != shown.components
            || live.display_name() != shown.name
            || live.document.settings.isolation_policy != shown.isolation_policy
            || now.root != shown.game_dir
            || dirs.root != now.root
            || now.writable != self.writable
            || dirs.writable != now.writable
            || (self.root_id.is_some()
                && directory_identity(&now.root).map_err(disk)? != self.root_id)
        {
            return Err(changed());
        }
        Ok(())
    }

    pub(crate) fn check(&self, app: &AppService, dirs: &GameDirs) -> Result<(), CommandError> {
        self.check_game(app, dirs)?;
        let (base, folder) = self
            .created
            .get()
            .map(|(a, b)| (Some(*a), Some(*b)))
            .unwrap_or((self.base_id, self.folder_id));
        if directory_identity(&dirs.writable).map_err(disk)? != base
            || directory_identity(&dirs.checked_path(&self.folder)?).map_err(disk)? != folder
        {
            return Err(changed());
        }
        Ok(())
    }
    pub(crate) fn check_after_creation(
        &self,
        app: &AppService,
        dirs: &GameDirs,
    ) -> Result<(), CommandError> {
        self.check_game(app, dirs)?;
        // Later files in this same drop may use the directory the first file
        // just created, but never a different directory at the same path.
        let base = directory_identity(&dirs.writable)
            .map_err(disk)?
            .ok_or_else(changed)?;
        let folder = directory_identity(&dirs.checked_path(&self.folder)?)
            .map_err(disk)?
            .ok_or_else(changed)?;
        if self.base_id.is_some_and(|a| a != base)
            || self.folder_id.is_some_and(|b| b != folder)
            || *self.created.get_or_init(|| (base, folder)) != (base, folder)
        {
            return Err(changed());
        }
        Ok(())
    }
}

impl AppService {
    pub fn check_custom_drop(
        &self,
        item: &GameResource,
        target: &DropDestination,
    ) -> Result<(), CommandError> {
        if !target.can_customize(item)
            || !matches!(&item.source, Source::File(input) if input.unchanged())
        {
            return Err(invalid(INVALID));
        }
        let dirs = GameDirs::load(self.require_data_dir()?, &target.game.id)?;
        target.check(self, &dirs)
    }

    pub fn review_game_drop(
        &self,
        shown: &InstanceSummary,
        kind: Kind,
        world: Option<DataPackWorld>,
    ) -> Result<DropDestination, CommandError> {
        let dirs = GameDirs::load(self.require_data_dir()?, &shown.id)?;
        dirs.require_isolation()?;
        let folder: PathBuf = match (kind, world.as_ref()) {
            (Kind::Mod, None) => "mods".into(),
            (Kind::ResourcePack, None) => "resourcepacks".into(),
            (Kind::Shaders, None) => "shaderpacks".into(),
            (Kind::DataPack, Some(w)) => {
                let resource = ResourceInstallTarget::DataPacks {
                    instance_id: shown.id.clone(),
                    world_id: w.folder().into(),
                };
                DataPackWorld::bind(self, &resource, Some(w.clone()))?;
                Path::new("saves").join(w.folder()).join("datapacks")
            }
            _ => return Err(invalid("请选择与资源对应的游戏或存档。")),
        };
        let target = DropDestination {
            game: shown.clone(),
            kind,
            world,
            root_id: directory_identity(&dirs.root).map_err(disk)?,
            base_id: directory_identity(&dirs.writable).map_err(disk)?,
            folder_id: directory_identity(&dirs.checked_path(&folder)?).map_err(disk)?,
            created: Default::default(),
            folder,
            writable: dirs.writable.clone(),
        };
        target.check_game(self, &dirs)?;
        Ok(target)
    }

    /// Compatibility may be overridden explicitly. Identity, isolation, world
    /// locks and non-overwriting publication remain mandatory on every path.
    pub fn install_game_drop(
        &self,
        resource: &GameResource,
        target: &DropDestination,
        allow_unconfirmed: bool,
    ) -> Result<PathBuf, CommandError> {
        let kind = target.kind;
        if resource.kind != kind
            && !(resource.kind == Kind::CombinedPack
                && matches!(kind, Kind::DataPack | Kind::ResourcePack))
        {
            return Err(invalid("拖入内容与所选类型不同，请重新选择。"));
        }
        if !allow_unconfirmed && resource.needs_confirmation(kind, &target.game) {
            return Err(invalid("版本或加载器尚未匹配，请先核对风险。"));
        }
        if identify(resource.path()).map_err(invalid)? != resource.kind {
            return Err(invalid(INVALID));
        }
        let id = &target.game.id;
        if kind == Kind::Mod {
            let Source::File(file) = &resource.source else {
                return Err(invalid(INVALID));
            };
            let request = InstallLocalModRequest {
                instance_id: id.clone(),
                path: resource.path.clone(),
                overwrite: false,
            };
            return self
                .install_local_mod_at(request, None, Some(file), Some(target))
                .map(|r| r.disk_path);
        }
        let data = self.require_data_dir()?;
        let guard = runtime::GameWriteGuard::acquire(
            &self.coordination,
            runtime::SessionScope::for_game_dir(&target.game.game_dir),
            runtime::BusyOwner::Config("game-resource".into()),
        )?;
        let dirs = GameDirs::for_write(data, id, &guard)?;
        target.check(self, &dirs)?;
        let world = if let Some(w) = &target.world {
            let location = ResourceInstallTarget::DataPacks {
                instance_id: id.clone(),
                world_id: w.folder().into(),
            };
            WorldWrite::begin(&dirs, &location, Some(w.clone()))?
        } else {
            None
        };
        let folder = dirs.checked_path(&target.folder)?;
        let active = dirs.checked_path(&target.folder.join(&resource.name))?;
        let disabled = active.with_file_name(format!("{}.disabled", resource.name));
        let free = || {
            if resource_install::observe_resource_slot(&active, &disabled)?.is_some() {
                Err(invalid(format!(
                    "已有同名文件“{}”，未覆盖。请核对后重命名再拖入。",
                    resource.name
                )))
            } else {
                Ok(())
            }
        };
        free()?;
        // Existing managed placements retain their identity even when a file
        // is missing. A loose local ZIP must never inherit that receipt.
        let relative = active
            .strip_prefix(&dirs.root)
            .map_err(|_| changed())?
            .to_str()
            .ok_or_else(changed)?
            .replace('\\', "/");
        if resource_install::instance_receipts(data, id, &dirs.root)
            .iter()
            .any(|r| r.relative_path.eq_ignore_ascii_case(&relative))
            || crate::addons::claims(&dirs.root)?
                .1
                .contains(&relative.to_lowercase())
        {
            return Err(invalid(
                "同名资源已经由启动器管理。请先核对原来的安装记录，或换个文件名。",
            ));
        }
        fs::create_dir_all(&folder).map_err(disk)?;
        let pin = dirs.checked_path(&target.folder)?;
        #[cfg(windows)]
        let (_hold, identity) = ylmcl_storage::pin_directory(&pin, false).map_err(disk)?;
        #[cfg(not(windows))]
        let identity = directory_identity(&pin)
            .map_err(disk)?
            .ok_or_else(changed)?;
        if target.folder_id.is_some_and(|seen| seen != identity) {
            return Err(changed());
        }
        let mut staged = tempfile::NamedTempFile::new_in(&folder).map_err(disk)?;
        match &resource.source {
            Source::File(file) => file.copy_checked(&resource.path, staged.as_file_mut())?,
            Source::Tree(tree) => tree.write_zip(staged.as_file_mut())?,
        }
        staged.as_file().sync_all().map_err(disk)?;
        let staged = staged.into_temp_path();
        let held = CheckedFile::open(&staged).map_err(disk)?;
        let file_id = held.state().map_err(disk)?.id;
        let recheck = || {
            target.check_after_creation(self, &dirs)?;
            if directory_identity(&dirs.checked_path(&target.folder)?).map_err(disk)?
                != Some(identity)
            {
                return Err(changed());
            }
            if let Some(lock) = &world {
                lock.recheck(&dirs)?;
            }
            Ok(())
        };
        recheck()?;
        free()?;
        atomic::publish_new_path(staged, &active).map_err(disk)?;
        crate::game_files::verify_published_import(|| {
            recheck()?;
            if resource_install::observe_resource_slot(&active, &disabled)? != Some(true)
                || CheckedFile::open(&active)
                    .and_then(|f| f.state())
                    .map_err(disk)?
                    .id
                    != file_id
            {
                return Err(invalid("目标资源又发生了变化。"));
            }
            Ok(())
        })?;
        Ok(active)
    }
}
