//! Projection of the shared settings backup format for the native shell.
//! Only restore fields that actually have an owner in this shell.
use super::*;
use serde_json::{Map, Value};
use std::io::{Read, Write};
use ylmcl_app::AppService;
use ylmcl_contract::{LaunchDefaults, MemorySetting, PortableSettings};
mod reset;
mod workbench;
pub(crate) use reset::ResetGroup;
pub(crate) use workbench::Group;

const FORMAT: &str = "ylmcl-preferences/1";
const MAX_BYTES: u64 = 256 * 1024;

#[derive(Serialize, Deserialize)]
struct Appearance {
    theme: ColorMode,
    biome: Biome,
    #[serde(rename = "reduceMotion")]
    reduce_motion: bool,
    #[serde(default)]
    effects: Option<Effects>,
    #[serde(default, rename = "classicValley")]
    classic_valley: Option<bool>,
}

#[derive(Serialize, Deserialize)]
struct Backup {
    format: String,
    appearance: Appearance,
    #[serde(rename = "windowPolicy")]
    window_policy: LaunchWindow,
    workspace: Map<String, Value>,
    game: PortableSettings,
}

#[derive(Default, Deserialize)]
struct Community {
    sources: Option<crate::catalog_selection::Selections>,
    #[serde(rename = "resourceMode")]
    resources: Option<Mode>,
    catalog: Option<BackupSource>,
    naming: Option<Naming>,
    #[serde(rename = "modTitle")]
    mod_title: Option<ModTitle>,
}

#[derive(Deserialize, Serialize)]
enum BackupSource {
    #[serde(rename = "all")]
    All,
    #[serde(rename = "modrinth-v2")]
    Modrinth,
    #[serde(rename = "curseforge-v1")]
    CurseForge,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ModTitle {
    Metadata,
    File,
}

#[derive(Clone)]
pub(crate) enum Target {
    File(PathBuf),
    Defaults(ResetGroup),
}

impl Target {
    pub(crate) fn reset_group(&self) -> Option<ResetGroup> {
        match self {
            Self::File(_) => None,
            Self::Defaults(group) => Some(*group),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Plan {
    pub(crate) source: Target,
    pub(crate) old_shell: Preferences,
    pub(crate) shell: Preferences,
    pub(crate) old_game: PortableSettings,
    pub(crate) game: PortableSettings,
    pub(crate) notes: Vec<&'static str>,
    workbench: workbench::Changes,
    old_launch: Option<LaunchDefaults>,
}

fn read_backup(path: &Path) -> Result<Backup, String> {
    let file = fs::File::open(path).map_err(|e| format!("读取设置文件失败：{e}"))?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("请选择一个 JSON 设置文件。".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("读取设置文件失败：{e}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("设置文件超过 256 KiB。".into());
    }
    let b: Backup = serde_json::from_slice(&bytes).map_err(|e| format!("设置文件格式无效：{e}"))?;
    if b.format != FORMAT {
        return Err("不是受支持的 YLMCL 设置备份。".into());
    }
    Ok(b)
}

// Do not probe remote/device paths read out of an untrusted backup. Existing
// local, absolute locations can still be previewed as in the old shell.
fn local_absolute(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        matches!(
            path.components().next(),
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        )
    }
    #[cfg(not(windows))]
    true
}

pub(crate) fn preview(svc: &AppService, dir: &Path, source: PathBuf) -> Result<Plan, String> {
    let mut backup = read_backup(&source)?;
    let old_shell = read(dir)?;
    let old_game = svc.portable_settings().map_err(|e| e.message)?;
    let mut notes = Vec::new();
    let workbench = workbench::preview(dir, &backup.workspace, &mut notes)?;
    let community: Community = serde_json::from_value(Value::Object(backup.workspace))
        .map_err(|e| format!("社区资源偏好无效：{e}"))?;
    let shell = Preferences {
        color: backup.appearance.theme,
        biome: backup.appearance.biome,
        reduce_motion: backup.appearance.reduce_motion,
        effects: backup.appearance.effects.unwrap_or(old_shell.effects),
        classic_valley: backup.appearance.classic_valley.unwrap_or(old_shell.classic_valley),
        launch_window: backup.window_policy,
        resources: community.resources.unwrap_or(old_shell.resources),
        catalog: community.catalog.map_or(old_shell.catalog, |v| match v {
            BackupSource::All => CatalogSource::All,
            BackupSource::Modrinth => CatalogSource::Modrinth,
            BackupSource::CurseForge => CatalogSource::CurseForge,
        }),
        naming: community.naming.unwrap_or(old_shell.naming),
        sources: community.sources.unwrap_or(old_shell.sources),
        mod_file_first: community
            .mod_title
            .map_or(old_shell.mod_file_first, |v| v == ModTitle::File),
    };
    let game = &mut backup.game;
    game.jvm_policy = game.jvm_policy.or(old_game.jvm_policy);
    game.transfers.validate().map_err(|e| e.message)?;
    for (target, previous, note) in [
        (
            &mut game.transfers.download.target_dir,
            &old_game.transfers.download.target_dir,
            "备份中的安装目录在本机不可用，保留本机位置。",
        ),
        (
            &mut game.transfers.download.cache_dir,
            &old_game.transfers.download.cache_dir,
            "备份中的缓存目录在本机不可用，保留本机位置。",
        ),
    ] {
        if target != previous
            && target
                .as_ref()
                .is_some_and(|p| !local_absolute(p) || !p.is_dir())
        {
            *target = previous.clone();
            notes.push(note);
        }
    }
    if let Some(MemorySetting::Fixed { megabytes }) = game.memory
        && game.memory != old_game.memory
        && megabytes
            > svc
                .host_memory_capacity()
                .map_err(|e| e.message)?
                .max_fixed_mb
    {
        game.memory = old_game.memory;
        notes.push("备份内存超过本机上限，保留本机内存。");
    }
    LaunchDefaults {
        memory: game.memory,
        window: game.window,
        window_title: game.window_title.clone(),
        gc: game.gc,
        ..Default::default()
    }
    .validate()
    .map_err(|e| e.message)?;
    Ok(Plan {
        source: Target::File(source),
        old_shell,
        shell,
        old_game,
        game: backup.game,
        notes,
        workbench,
        old_launch: None,
    })
}

pub(crate) fn preview_target(svc: &AppService, dir: &Path, target: Target) -> Result<Plan, String> {
    match target {
        Target::File(path) => preview(svc, dir, path),
        Target::Defaults(group) => reset::preview(svc, dir, group),
    }
}

impl Plan {
    pub(crate) fn changed(&self) -> bool {
        self.shell != self.old_shell
            || self.game != self.old_game
            || self.groups().next().is_some()
            || self
                .old_launch
                .as_ref()
                .is_some_and(|old| *old != LaunchDefaults::default())
    }

    pub(crate) fn launch_reset(&self) -> Option<&LaunchDefaults> {
        self.old_launch.as_ref()
    }

    pub(crate) fn groups(&self) -> impl Iterator<Item = Group> + '_ {
        self.workbench.groups()
    }

    pub(crate) fn workbench_comparisons(
        &self,
    ) -> impl Iterator<Item = (&'static str, String, String)> + '_ {
        self.workbench.comparisons()
    }

    pub(crate) fn apply(&self, svc: &AppService, dir: &Path) -> Result<Preferences, String> {
        let _lease = FileLease::acquire_exclusive(&dir.join("native-desktop/workspace.lease"))
            .map_err(|e| e.to_string())?;
        if read(dir)? != self.old_shell
            || svc.portable_settings().map_err(|e| e.message)? != self.old_game
        {
            return Err("本机设置已改变，请重新预览。".into());
        }
        self.workbench.preflight(dir)?;
        if let Some(expected) = &self.old_launch {
            // Portable settings cannot clear global Java, arguments or
            // local launch commands; do it through the full owner only.
            let defaults = LaunchDefaults::default();
            if *expected != defaults {
                svc.save_launch_defaults(defaults, expected.clone())
                    .map_err(|e| e.message)?;
            } else if svc.launch_defaults().map_err(|e| e.message)? != *expected {
                return Err("本机启动默认值已改变，请重新预览。".into());
            }
            return Ok(self.old_shell);
        }
        let game_changed = self.game != self.old_game;
        let rollback = |error: String| -> String {
            // An engine error can arrive after durable settings were written
            // (e.g. if applying the live budget fails). Undo only our snapshot.
            match svc.portable_settings() {
                Ok(actual) if actual == self.old_game => error,
                Ok(actual) if actual == self.game => {
                    match svc.restore_portable_settings(self.old_game.clone(), actual) {
                        Ok(()) => format!("{error} 游戏与下载偏好已恢复。"),
                        Err(e) => format!(
                            "{error} 无法恢复游戏与下载偏好，请重新核对本机设置：{}",
                            e.message
                        ),
                    }
                }
                _ => format!("{error} 无法确认游戏与下载偏好，请重新核对本机设置。"),
            }
        };
        if game_changed {
            svc.restore_portable_settings(self.game.clone(), self.old_game.clone())
                .map_err(|e| {
                    if e.code == ylmcl_contract::ErrorCode::InstallFailed {
                        rollback(e.message)
                    } else {
                        e.message
                    }
                })?;
        }
        if self.shell != self.old_shell {
            write_preferences(dir, self.shell).map_err(|e| {
                let message = format!("无法保存外观和窗口偏好：{e}");
                if game_changed {
                    rollback(message)
                } else {
                    message
                }
            })?;
        }
        if let Err(mut e) = self.workbench.apply(dir) {
            if self.shell != self.old_shell
                && let Err(error) = write_preferences(dir, self.old_shell)
            {
                e.push_str(&format!("；外观和窗口偏好未能恢复，请重新核对：{error}"));
            }
            return Err(if game_changed { rollback(e) } else { e });
        }
        Ok(self.shell)
    }
}

pub(crate) fn export(svc: &AppService, dir: &Path, target: &Path) -> Result<(), String> {
    let p = read(dir)?;
    let catalog = match p.catalog {
        CatalogSource::All => BackupSource::All,
        CatalogSource::Modrinth => BackupSource::Modrinth,
        CatalogSource::CurseForge => BackupSource::CurseForge,
    };
    let title = if p.mod_file_first {
        ModTitle::File
    } else {
        ModTitle::Metadata
    };
    let mut workspace = workbench::export(dir)?;
    workspace.extend([
        (
            "sources".into(),
            serde_json::to_value(p.sources).map_err(|e| e.to_string())?,
        ),
        (
            "resourceMode".into(),
            serde_json::to_value(p.resources).map_err(|e| e.to_string())?,
        ),
        (
            "catalog".into(),
            serde_json::to_value(catalog).map_err(|e| e.to_string())?,
        ),
        (
            "naming".into(),
            serde_json::to_value(p.naming).map_err(|e| e.to_string())?,
        ),
        (
            "modTitle".into(),
            serde_json::to_value(title).map_err(|e| e.to_string())?,
        ),
    ]);
    let backup = Backup {
        format: FORMAT.into(),
        appearance: Appearance {
            theme: p.color,
            biome: p.biome,
            reduce_motion: p.reduce_motion,
            effects: Some(p.effects),
            classic_valley: Some(p.classic_valley),
        },
        window_policy: p.launch_window,
        workspace,
        game: svc.portable_settings().map_err(|e| e.message)?,
    };
    let bytes = serde_json::to_vec_pretty(&backup).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("设置文件超过 256 KiB。".into());
    }
    let parent = target.parent().ok_or("请选择导出文件夹。")?;
    let mut output = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    output
        .write_all(&bytes)
        .and_then(|()| output.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    ylmcl_storage::atomic::publish_new_file(output, target).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            "选定的文件已存在。请另取一个备份名称。".into()
        } else {
            format!("导出设置失败：{e}")
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Effects;
    use super::{FORMAT, Mode, export, preview};
    use crate::preferences::{Change, ColorMode, Preferences, persist, read};
    use serde_json::json;
    use std::fs;
    use ylmcl_app::{AppConfig, AppService};

    #[test]
    fn portable_preview_applies_only_reviewed_fields_and_exports_a_new_file() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path();
        let svc = AppService::new(AppConfig {
            data_dir: Some(dir.into()),
            ..Default::default()
        })
        .unwrap();
        let old = svc.launch_defaults().unwrap();
        let mut initial = old.clone();
        initial.jvm_policy.smart = true;
        initial.pre_launch_command = Some("untouched by settings backup".into());
        svc.save_launch_defaults(initial.clone(), old).unwrap();
        let game = svc.portable_settings().unwrap();
        let path = dir.join("旧版备份.json");
        fs::write(&path, serde_json::to_vec(&json!({
            "format": FORMAT,
            "appearance": {"theme": "light", "biome": "cherry", "reduceMotion": true},
            "windowPolicy": "keep_open",
            "workspace": {"naming": "suffix", "catalog": "modrinth-v2", "pictures": [{"id":"fake","name":"旧图"}]},
            "game": {
                "window": {"mode":"fullscreen"},
                "isolation": game.isolation,
                "transfers": game.transfers,
            }
        })).unwrap()).unwrap();
        let plan = preview(&svc, dir, path.clone()).unwrap();
        assert!(plan.notes.iter().any(|n| n.contains("旧版首页")));
        assert_eq!(svc.launch_defaults().unwrap(), initial);
        assert_eq!(read(dir).unwrap(), Preferences::default());

        // Retain a simultaneous independent shell edit instead of silently
        // restoring the values from a stale confirmation dialog.
        persist(dir, Change::Theme(ColorMode::System)).unwrap();
        assert!(plan.apply(&svc, dir).is_err());
        assert_eq!(svc.launch_defaults().unwrap(), initial);

        persist(dir, Change::Resources(Mode::Performance)).unwrap();
        persist(dir, Change::Effects(Effects::Simple)).unwrap();
        persist(dir, Change::ClassicValley(true)).unwrap();
        let applied = preview(&svc, dir, path).unwrap().apply(&svc, dir).unwrap();
        assert_eq!(applied.resources, Mode::Performance);
        assert_eq!(applied.effects, Effects::Simple);
        assert_eq!(applied.color, ColorMode::Light);
        assert_eq!(read(dir).unwrap(), applied);
        let saved = svc.launch_defaults().unwrap();
        assert_eq!(saved.window, ylmcl_contract::GameWindow::Fullscreen);
        assert_eq!(saved.pre_launch_command, initial.pre_launch_command);
        assert!(saved.jvm_policy.smart);
        let mut with_sources = applied;
        with_sources.sources.set(
            crate::catalog_selection::Scope::ServerPlugin,
            crate::catalog_selection::Choice::All,
        );
        super::write_preferences(dir, with_sources).unwrap();

        let output = dir.join("新备份.json");
        export(&svc, dir, &output).unwrap();
        let first = fs::read(&output).unwrap();
        let fresh = tempfile::tempdir().unwrap();
        let other = AppService::new(AppConfig {
            data_dir: Some(fresh.path().into()),
            ..Default::default()
        })
        .unwrap();
        let imported = preview(&other, fresh.path(), output.clone())
            .unwrap()
            .apply(&other, fresh.path())
            .unwrap();
        assert_eq!(imported.sources, with_sources.sources);
        assert_eq!(imported.effects, Effects::Simple);
        assert!(imported.classic_valley);
        let launch = other.launch_defaults().unwrap();
        assert!(launch.jvm_policy.smart);
        assert!(launch.pre_launch_command.is_none());
        assert!(!String::from_utf8_lossy(&first).contains("untouched"));
        assert!(export(&svc, dir, &output).is_err());
        assert_eq!(fs::read(&output).unwrap(), first);
        assert!(!preview(&svc, dir, output.clone()).unwrap().changed());
        persist(dir, Change::Resources(Mode::Economy)).unwrap();
        let plan = preview(&svc, dir, output).unwrap();
        assert!(plan.changed());
        assert_eq!(plan.apply(&svc, dir).unwrap().resources, Mode::Performance);
    }
}
