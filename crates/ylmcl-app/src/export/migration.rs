//! Private move-out archive, distinct from the existing shareable version ZIP.
use super::{invalid_argument, publish_export, storage_error, zip_name, StoredArchive};
use crate::{instances, resource_install, runtime, AppService};
use serde_json::json;
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};
use ylmcl_contract::{CommandError, ExportVersionZipResponse};

#[path = "selection.rs"]
pub mod selection;
const MANIFEST: &str = "YLMCL-MIGRATION.json";
// The ZIP central directory is retained in memory. This is not the smaller
// sharing ZIP's byte limit; large worlds and files use ZIP64.
const MAX_ENTRIES: usize = 250_000;
const DIRECTORIES: &[&str] = &[
    "saves",
    "mods",
    "config",
    "defaultconfigs",
    "resourcepacks",
    "shaderpacks",
    "screenshots",
    "kubejs",
    "scripts",
];
const FILES: &[&str] = &[
    "options.txt",
    "optionsof.txt",
    "optionsshaders.txt",
    "servers.dat",
    "servers.dat_old",
    "hotbar.nbt",
];
const MANAGED_ROOTS: &[&str] = &[
    "assets",
    "libraries",
    "versions",
    "runtime",
    "runtimes",
    "java",
    "natives",
    "cache",
    "logs",
    "crash-reports",
    "server-suite",
    "accounts",
];

fn extra_directories(names: &[String]) -> Result<BTreeSet<String>, CommandError> {
    let mut requested = BTreeSet::new();
    for name in names {
        if name.starts_with('.')
            || !crate::resource_source::safe_file_name(name).is_ok_and(|valid| valid == *name)
            || MANAGED_ROOTS
                .iter()
                .chain(DIRECTORIES)
                .chain(FILES)
                .any(|blocked| blocked.eq_ignore_ascii_case(name))
        {
            return Err(invalid_argument(format!(
                "不能把 {name} 作为额外的玩家资料目录。"
            )));
        }
        if !requested.insert(name.clone()) {
            return Err(invalid_argument(format!("重复选择的额外资料目录：{name}")));
        }
    }
    Ok(requested)
}

fn plain(path: &Path) -> Result<fs::Metadata, CommandError> {
    let meta = fs::symlink_metadata(path).map_err(|e| storage_error(path, "inspect", e))?;
    #[cfg(windows)]
    let link = {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let link = meta.is_symlink();
    if link || !(meta.is_file() || meta.is_dir()) {
        return Err(invalid_argument(format!(
            "无法迁出链接或特殊文件：{}。请单独复制其实际内容。",
            path.display()
        )));
    }
    Ok(meta)
}

fn same_name(name: &OsStr, known: &str) -> bool {
    name.eq_ignore_ascii_case(known)
}

fn within(path: &Path, base: &Path) -> bool {
    #[cfg(windows)]
    let (path, base) = (
        PathBuf::from(path.to_string_lossy().to_lowercase()),
        PathBuf::from(base.to_string_lossy().to_lowercase()),
    );
    path.starts_with(base)
}

struct Collector<'a> {
    root: &'a Path,
    writer: &'a mut StoredArchive,
    entries: usize,
}

impl Collector<'_> {
    fn add(&mut self, relative: &Path, is_dir: bool) -> Result<(), CommandError> {
        self.entries += 1;
        if self.entries >= MAX_ENTRIES {
            return Err(invalid_argument(
                "迁出文件太多，请关闭游戏后直接复制原生资料目录。",
            ));
        }
        // Keep names lossless. Backslash is a legal filename byte on some
        // filesystems, but an ambiguous path separator in ZIP readers.
        if relative
            .file_name()
            .and_then(OsStr::to_str)
            .is_none_or(|name| {
                name.trim_end() != name || crate::resource_source::safe_file_name(name).is_err()
            })
        {
            return Err(invalid_argument(format!(
                "无法安全写入 ZIP 的文件名：{}",
                relative.display()
            )));
        }
        let name = zip_name(relative);
        let source = self.root.join(relative);
        if is_dir {
            let save_root = relative.components().count() == 2
                && same_name(relative.iter().next().expect("a save directory"), "saves");
            let _world = if save_root {
                crate::player::world_lock(&source)?
            } else {
                None
            };
            self.writer
                .zip
                .add_directory(&name, zip::write::SimpleFileOptions::default())
                .map_err(|e| storage_error(relative, "write archive directory", e))?;
            let mut names = BTreeSet::new();
            for child in fs::read_dir(&source).map_err(|e| storage_error(&source, "list", e))? {
                let child = child.map_err(|e| storage_error(&source, "list", e))?;
                let name = child.file_name();
                if save_root && same_name(&name, "session.lock") {
                    continue;
                }
                if relative.components().count() == 1
                    && same_name(relative.as_os_str(), "mods")
                    && name
                        .to_str()
                        .is_some_and(crate::managed_sharing::is_deployment_stage)
                {
                    // An interrupted sharing deployment may leave another
                    // name for the same file, not another installed Mod.
                    continue;
                }
                if !names.insert(name.to_string_lossy().to_lowercase()) {
                    return Err(invalid_argument(format!(
                        "资料中有名称仅大小写不同的文件，无法安全迁出：{}",
                        child.path().display()
                    )));
                }
                let is_dir = plain(&child.path())?.is_dir();
                self.add(&relative.join(name), is_dir)?;
            }
        } else {
            self.writer.add_file_with_limit(&name, &source, u64::MAX)?;
        }
        Ok(())
    }
}

impl AppService {
    /// Export the instance's native player files without including the launcher's
    /// credentials, installation cache or another instance's shared saves.
    pub fn export_game_data(
        &self,
        instance_id: &str,
        target: &Path,
    ) -> Result<ExportVersionZipResponse, CommandError> {
        self.export_game_data_with_directories(instance_id, target, &[])
    }

    /// Explicit, exact names of extra top-level directories under the instance's
    /// effective game directory. Default exports never infer consent to export
    /// mod-specific data. No links, credentials or launcher/runtime roots.
    pub fn export_game_data_with_directories(
        &self,
        instance_id: &str,
        target: &Path,
        additional: &[String],
    ) -> Result<ExportVersionZipResponse, CommandError> {
        self.write_data_zip(instance_id, target, additional, None)
    }

    fn write_data_zip(
        &self,
        instance_id: &str,
        target: &Path,
        additional: &[String],
        review: Option<&selection::Review>,
    ) -> Result<ExportVersionZipResponse, CommandError> {
        let mut requested = extra_directories(additional)?;
        let data = self.require_data_dir()?;
        let instance = instances::load(data, instance_id)?;
        let dirs = resource_install::resource_root(data, instance_id)?;
        if dirs.shared {
            return Err(invalid_argument("此版本与其他版本共用游戏目录。请关闭游戏后按需手工复制共用目录中的存档和配置，迁出不会替你选择。"));
        }
        if !target.is_absolute() || !target.extension().is_some_and(|s| same_name(s, "zip")) {
            return Err(invalid_argument("请选择新的 ZIP 文件。"));
        }
        let display_path = target.to_path_buf();
        let parent = target
            .parent()
            .ok_or_else(|| invalid_argument("需要保存位置。"))?;
        let parent = parent
            .canonicalize()
            .map_err(|e| storage_error(parent, "resolve", e))?;
        let target = parent.join(
            target
                .file_name()
                .ok_or_else(|| invalid_argument("需要 ZIP 文件名。"))?,
        );
        match target.symlink_metadata() {
            Ok(_) => return Err(invalid_argument("目标已经存在，不会覆盖。")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(storage_error(&target, "inspect", e)),
        }
        plain(&dirs.root)?;
        let relative = dirs
            .writable
            .strip_prefix(&dirs.root)
            .map_err(|_| invalid_argument("实例资料路径不在已确认的游戏目录内。"))?;
        let mut source = dirs.root.clone();
        for component in relative.components() {
            source.push(component.as_os_str());
            plain(&source)?;
        }
        let absolute = |path: &Path| {
            path.canonicalize()
                .map_err(|e| storage_error(path, "resolve", e))
        };
        if within(&parent, &absolute(&dirs.root)?) || within(&parent, &absolute(data)?) {
            return Err(invalid_argument("请选择游戏和启动器资料目录以外的位置。"));
        }
        let scope = runtime::SessionScope::for_instance(&instance);
        // Same authority as installs and launch. Don't zip a changing world
        // while a game or a cooperating writer owns the instance.
        let _lease = runtime::GameWriteGuard::acquire(
            &self.coordination,
            scope,
            runtime::BusyOwner::Config("game-data-export".into()),
        )?;
        let current = resource_install::resource_root(data, instance_id)?;
        if current.shared || current.root != dirs.root || current.writable != dirs.writable {
            return Err(invalid_argument("实例目录已经改变，请重新选择迁出。"));
        }
        let info = self.instance(instance_id)?;
        let temp = tempfile::NamedTempFile::new_in(&parent)
            .map_err(|e| storage_error(&parent, "create temporary export", e))?;
        let mut writer = StoredArchive::new(
            temp.reopen()
                .map_err(|e| storage_error(&target, "open", e))?,
        );
        if let Some(review) = review {
            return selection::publish(review, &info, &source, writer, temp, &target, display_path);
        }
        let mut collector = Collector {
            root: &source,
            writer: &mut writer,
            entries: 0,
        };
        let mut included = Vec::new();
        let mut included_names = BTreeSet::new();
        let mut skipped = Vec::new();
        for entry in fs::read_dir(&source).map_err(|e| storage_error(&source, "list", e))? {
            let entry = entry.map_err(|e| storage_error(&source, "list", e))?;
            let name = entry.file_name();
            let extra = name.to_str().is_some_and(|s| requested.remove(s));
            let directory = extra || DIRECTORIES.iter().any(|item| same_name(&name, item));
            let file = FILES.iter().any(|item| same_name(&name, item));
            if !(file || directory) {
                skipped.push(name.to_string_lossy().into_owned());
                continue;
            }
            if !included_names.insert(name.to_string_lossy().to_lowercase()) {
                return Err(invalid_argument(
                    "游戏资料包含仅大小写不同的目录或文件，请先确认保留哪一份。",
                ));
            }
            let actual = plain(&entry.path())?;
            if actual.is_dir() != directory {
                return Err(invalid_argument(format!(
                    "资料类型不符合预期：{}",
                    entry.path().display()
                )));
            }
            collector.add(Path::new(&name), directory)?;
            included.push(name.to_string_lossy().into_owned());
        }
        if let Some(missing) = requested.first() {
            return Err(invalid_argument(format!(
                "选定资料目录已变化或找不到：{missing}。未发布迁出文件。"
            )));
        }
        if included.is_empty() {
            return Err(invalid_argument("此实例还没有可迁出的玩家资料。"));
        }
        let entries = collector.entries + 1;
        included.sort_unstable();
        skipped.sort_unstable();
        let mut manifest = json!({
            "format": "ylmcl-native-game-data",
            "version": 1,
            "components": info.components,
            "included": included,
            "explicit_additional_directories": additional,
            "other_top_level_items_not_included": skipped,
            "intended_use": "Create a compatible Minecraft and loader profile, close the game, then extract the native game files into a new game directory. The archive is for personal migration, not a shared modpack.",
            "excluded": ["launcher credentials and state", "game and Java runtimes", "world session.lock files", "unlisted top-level items"],
        });
        // An independent archive contains the current file bytes. Export is
        // also the escape route when the pool is lost, so don't read or lock it.
        if !matches!(crate::managed_sharing::sharing_marker(&source), Ok(false)) {
            manifest["sharing_note"] = json!(
                "The source sharing state was not verified. Files are exported as independent bytes; this archive does not repair or detach the source instance."
            );
        }
        writer.add_bytes(
            MANIFEST,
            &serde_json::to_vec_pretty(&manifest)
                .map_err(|e| storage_error(&target, "write manifest", e))?,
        )?;
        writer.finish()?;
        let bytes = temp
            .as_file()
            .metadata()
            .map_err(|e| storage_error(&target, "stat archive", e))?
            .len();
        publish_export(temp, &target, false)?;
        Ok(ExportVersionZipResponse {
            instance_id: instance_id.into(),
            path: display_path,
            entries,
            bytes,
            skipped,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppConfig;
    use std::io::Read;
    use tempfile::TempDir;
    use ylmcl_contract::CreateInstanceRequest;

    fn instance(tmp: &TempDir) -> (AppService, String, PathBuf) {
        let app = AppService::new(AppConfig {
            data_dir: Some(tmp.path().join("sender")),
            ..AppConfig::default()
        })
        .unwrap();
        let row = app
            .create_instance(CreateInstanceRequest::new("迁出", "1.21.1"))
            .unwrap();
        let games = app.instance_directories(&row.id).unwrap().writable_dir;
        (app, row.id, games)
    }

    #[test]
    fn game_data_export_preserves_user_files_without_the_launcher_or_runtime() {
        let temp = tempfile::tempdir().unwrap();
        let (app, id, game) = instance(&temp);
        fs::create_dir_all(game.join("saves/玩家的世界/data/empty")).unwrap();
        fs::create_dir_all(game.join("mods")).unwrap();
        fs::create_dir_all(game.join("config")).unwrap();
        fs::create_dir_all(game.join("custom-map-data")).unwrap();
        for (name, data) in [
            ("saves/玩家的世界/level.dat", "my world"),
            ("saves/玩家的世界/session.lock", "stale lock"),
            ("mods/local.jar.disabled", "local mod"),
            ("options.txt", "player options"),
            ("config/hand-edited.cfg", "manual change"),
            ("launcher_accounts.json", "not for export"),
            ("custom-map-data/map.bin", "not automatically selected"),
        ] {
            fs::write(game.join(name), data).unwrap();
        }
        let target = temp.path().join("migration.zip");
        let result = app.export_game_data(&id, &target).unwrap();
        assert!(result.skipped.iter().any(|s| s == "custom-map-data"));
        assert!(app.export_game_data(&id, &target).is_err());
        assert_eq!(
            fs::read(game.join("options.txt")).unwrap(),
            b"player options"
        );
        drop(app);
        fs::rename(temp.path().join("sender"), temp.path().join("offline")).unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(target).unwrap()).unwrap();
        for (name, value) in [
            ("saves/玩家的世界/level.dat", "my world"),
            ("mods/local.jar.disabled", "local mod"),
            ("options.txt", "player options"),
            ("config/hand-edited.cfg", "manual change"),
        ] {
            let mut data = String::new();
            archive
                .by_name(name)
                .unwrap()
                .read_to_string(&mut data)
                .unwrap();
            assert_eq!(data, value);
        }
        assert!(archive
            .by_name("saves/玩家的世界/data/empty/")
            .unwrap()
            .is_dir());
        assert!(archive.by_name("saves/玩家的世界/session.lock").is_err());
        assert!(archive.by_name("launcher_accounts.json").is_err());
        assert!(archive.by_name("custom-map-data/map.bin").is_err());
    }

    #[test]
    fn game_data_export_does_not_publish_a_locked_world_or_write_into_source() {
        let temp = tempfile::tempdir().unwrap();
        let (app, id, game) = instance(&temp);
        let world = game.join("saves/active");
        fs::create_dir_all(&world).unwrap();
        let lock = fs::File::create(world.join("session.lock")).unwrap();
        lock.try_lock().unwrap();
        let target = temp.path().join("migration.zip");
        assert!(app
            .export_game_data(&id, &target)
            .unwrap_err()
            .message
            .contains("世界正在使用"));
        assert!(!target.exists());
        assert!(app
            .export_game_data(&id, &game.join("not-here.zip"))
            .is_err());
        drop(lock);
        fs::write(world.join("level.dat"), b"stopped").unwrap();
        assert!(app.export_game_data(&id, &target).is_ok());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires an isolated Minecraft world and the Windows tar tool"]
    fn real_world_can_be_extracted_with_windows_tar() {
        fn files(
            root: &Path,
            relative: &Path,
            output: &mut std::collections::BTreeMap<PathBuf, String>,
        ) {
            for entry in fs::read_dir(root.join(relative)).unwrap() {
                let entry = entry.unwrap();
                let child = relative.join(entry.file_name());
                if entry.file_type().unwrap().is_dir() {
                    files(root, &child, output);
                } else if entry.file_name() != "session.lock" {
                    assert!(entry.file_type().unwrap().is_file());
                    output.insert(
                        child,
                        ylmcl_storage::copy_hash::sha256_file(&entry.path()).unwrap(),
                    );
                }
            }
        }
        let fixture = PathBuf::from(
            std::env::var_os("YLMCL_EXIT_DRILL_WORLD").expect("isolated world directory"),
        );
        let temp = tempfile::tempdir().unwrap();
        let (app, id, game) = instance(&temp);
        let mut expected = std::collections::BTreeMap::new();
        files(&fixture, Path::new(""), &mut expected);
        assert!(expected.contains_key(Path::new("level.dat")));
        assert!(expected
            .keys()
            .any(|name| name.extension().is_some_and(|ext| ext == "mca")));
        let root = game.join("saves/原生世界");
        for rel in expected.keys() {
            let target = root.join(rel);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(fixture.join(rel), target).unwrap();
        }
        let receiver = temp.path().join("receiver");
        fs::create_dir(&receiver).unwrap();
        let target = receiver.join("migration.zip");
        let legacy = receiver.join("legacy.zip");
        app.export_game_data(&id, &legacy).unwrap();
        let catalog = app.export_catalog(&id, &BTreeSet::new()).unwrap();
        let mut plan = selection::Plan::new(&catalog, selection::Preset::Custom);
        plan.files.extend(
            catalog
                .items
                .iter()
                .filter(|i| i.group == "世界" && i.blocked.is_none())
                .map(|i| i.path.clone()),
        );
        let review = app.review_export(&catalog, &plan).unwrap();
        app.write_reviewed_export(&review, &target, false).unwrap();
        drop(app);
        fs::rename(temp.path().join("sender"), temp.path().join("offline")).unwrap();
        for (package, folder) in [(&legacy, "old"), (&target, "selected")] {
            let dest = receiver.join(folder);
            selection::Restore::inspect(package)
                .unwrap()
                .extract(&dest)
                .unwrap();
            let mut native = std::collections::BTreeMap::new();
            files(&dest.join("saves/原生世界"), Path::new(""), &mut native);
            assert_eq!(native, expected);
        }
        let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/tar.exe");
        assert!(std::process::Command::new(tar)
            .current_dir(&receiver)
            .arg("-xf")
            .arg(&target)
            .status()
            .unwrap()
            .success());
        let mut recovered = std::collections::BTreeMap::new();
        files(
            &receiver.join("saves/原生世界"),
            Path::new(""),
            &mut recovered,
        );
        println!(
            "standalone Windows tar: {} Minecraft files matched SHA-256",
            recovered.len()
        );
        assert_eq!(recovered, expected);
    }

    #[test]
    fn nested_logs_are_player_content() {
        let temp = tempfile::tempdir().unwrap();
        let (app, id, game) = instance(&temp);
        let names = ["saves/Logs/level.dat", "config/Sample/logs/a.toml"];
        for path in names {
            fs::create_dir_all(game.join(path).parent().unwrap()).unwrap();
            fs::write(game.join(path), path).unwrap();
        }
        let target = temp.path().join("out.zip");
        app.export_game_data(&id, &target).unwrap();
        let dest = temp.path().join("recovered");
        selection::Restore::inspect(&target)
            .unwrap()
            .extract(&dest)
            .unwrap();
        for path in names {
            assert_eq!(fs::read_to_string(dest.join(path)).unwrap(), path);
        }
    }

    #[test]
    fn migration_includes_only_explicit_custom_directories_without_allowing_managed_or_missing_roots(
    ) {
        let temp = tempfile::tempdir().unwrap();
        let (app, id, game) = instance(&temp);
        for folder in ["journeymap", "serverutilities", "libraries", ".ylmcl"] {
            let dir = game.join(folder);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("data.txt"), folder.as_bytes()).unwrap();
        }
        let target = temp.path().join("migration.zip");
        for denied in ["Libraries", ".ylmcl", "../sender", "no-longer-here"] {
            assert!(app
                .export_game_data_with_directories(&id, &target, &[denied.into()])
                .is_err());
            assert!(!target.exists(), "{denied}");
        }
        let report = app
            .export_game_data_with_directories(&id, &target, &["journeymap".into()])
            .unwrap();
        assert!(report.skipped.iter().any(|name| name == "serverutilities"));
        let mut archive = zip::ZipArchive::new(fs::File::open(target).unwrap()).unwrap();
        assert!(archive.by_name("journeymap/data.txt").is_ok());
        assert!(archive.by_name("serverutilities/data.txt").is_err());
        assert!(archive.by_name("libraries/data.txt").is_err());
        assert!(archive.by_name(".ylmcl/data.txt").is_err());
    }
}
