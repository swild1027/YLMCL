//! A reset is an explicit one-group change, not an import of a fully default
//! document. Game defaults use their full existing CAS, not the portable DTO.
use super::{Plan, Target, read, workbench};
use std::path::Path;
use ylmcl_app::AppService;
use ylmcl_contract::{LaunchDefaults, LauncherSettings};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ResetGroup {
    Appearance,
    MusicWindowNav,
    Community,
    Notices,
    Launch,
    Transfers,
    Isolation,
}

impl ResetGroup {
    pub(crate) const ALL: [Self; 7] = [
        Self::Appearance,
        Self::MusicWindowNav,
        Self::Community,
        Self::Notices,
        Self::Launch,
        Self::Transfers,
        Self::Isolation,
    ];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Appearance => "reset-appearance",
            Self::MusicWindowNav => "reset-music-window-nav",
            Self::Community => "reset-community",
            Self::Notices => "reset-notices",
            Self::Launch => "reset-launch-defaults",
            Self::Transfers => "reset-transfers",
            Self::Isolation => "reset-isolation",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Appearance => "外观与首页",
            Self::MusicWindowNav => "音乐、窗口与导航",
            Self::Community => "社区资源",
            Self::Notices => "通知订阅",
            Self::Launch => "游戏默认值",
            Self::Transfers => "下载偏好",
            Self::Isolation => "默认游戏隔离",
        }
    }

    pub(crate) fn scope(self) -> &'static str {
        match self {
            Self::Appearance => {
                "恢复主题、动效、首页画面与栏目，并清除首页布局的订阅地址；不改图库。"
            }
            Self::MusicWindowNav => {
                "暂停背景音乐，恢复播放偏好、标题栏、导航和游戏打开后的启动器窗口行为。"
            }
            Self::Community => {
                "恢复社区目录筛选偏好和文件命名、Mod 名称显示；保留凭据和已安装的资源。"
            }
            Self::Notices => "关闭更新与公告提醒，清除发行者通知源；不改变首页订阅。",
            Self::Launch => {
                "恢复全局 Java、内存、游戏窗口和 GC，并移除全局自定义参数、启动前命令；实例例外不变。"
            }
            Self::Transfers => {
                "恢复下载来源、并发、限速及下载目录偏好。不会更改默认隔离或搬动文件。"
            }
            Self::Isolation => {
                "只恢复默认游戏隔离。继承默认值的游戏可能改用其他存档和 Mod 目录。已有文件不会移动，单独设置过的游戏不变。"
            }
        }
    }
}

pub(super) fn preview(svc: &AppService, dir: &Path, group: ResetGroup) -> Result<Plan, String> {
    let old_shell = read(dir)?;
    let old_game = svc.portable_settings().map_err(|e| e.message)?;
    let defaults = super::Preferences::default();
    let mut shell = old_shell;
    let mut game = old_game.clone();
    let mut old_launch = None;
    match group {
        ResetGroup::Appearance => {
            shell.color = defaults.color;
            shell.biome = defaults.biome;
            shell.reduce_motion = defaults.reduce_motion;
            shell.effects = defaults.effects;
            shell.classic_valley = defaults.classic_valley;
        }
        ResetGroup::MusicWindowNav => {
            shell.launch_window = defaults.launch_window;
            shell.resources = defaults.resources;
        }
        ResetGroup::Community => {
            shell.catalog = defaults.catalog;
            shell.naming = defaults.naming;
            shell.mod_file_first = defaults.mod_file_first;
        }
        ResetGroup::Notices => (),
        ResetGroup::Launch => {
            let previous = svc.launch_defaults().map_err(|e| e.message)?;
            // The preview must compare against exactly the full baseline
            // that will be checked at commit, including non-portable fields.
            let default_launch = LaunchDefaults::default();
            if previous.memory != old_game.memory
                || previous.window != old_game.window
                || previous.window_title != old_game.window_title
                || previous.gc != old_game.gc
            {
                return Err("启动默认值正在改变，请重新预览。".into());
            }
            old_launch = Some(previous);
            game.memory = default_launch.memory;
            game.window = default_launch.window;
            game.window_title = default_launch.window_title;
            game.gc = default_launch.gc;
            game.jvm_policy = Some(default_launch.jvm_policy);
        }
        ResetGroup::Transfers => {
            game.transfers = LauncherSettings::default();
        }
        ResetGroup::Isolation => {
            game.isolation = Default::default();
        }
    }
    Ok(Plan {
        source: Target::Defaults(group),
        old_shell,
        shell,
        old_game,
        game,
        notes: Vec::new(),
        workbench: workbench::reset(dir, group)?,
        old_launch,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        home_layout::store as layout,
        home_scene::storage as scene,
        music::storage as music,
        notices::store as notices,
        player_chrome::store as chrome,
        preferences::{
            Biome, CatalogSource, ColorMode, LaunchWindow, Naming, Preferences, write_preferences,
        },
    };
    use serde_json::json;
    use std::fs;
    use ylmcl_app::AppConfig;
    use ylmcl_contract::{
        ConcurrencyLimit, CreateInstanceRequest, GameWindow, IsolationPolicy, JavaSelection,
        SourcePreference, SpeedLimit,
    };

    fn write(root: &Path, relative: &str, payload: serde_json::Value) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, serde_json::to_vec(&payload).unwrap()).unwrap();
    }

    #[test]
    fn resetting_downloads_preserves_isolation_and_all_seven_groups_are_independent() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let svc = AppService::new(AppConfig {
            data_dir: Some(root.into()),
            ..Default::default()
        })
        .unwrap();
        let instance = svc
            .create_instance(CreateInstanceRequest::new("保留的实例", "1.20.1"))
            .unwrap();
        let custom = Preferences {
            color: ColorMode::Light,
            biome: Biome::Cherry,
            reduce_motion: true,
            effects: crate::preferences::Effects::Rich,
            classic_valley: true,
            launch_window: LaunchWindow::KeepOpen,
            catalog: CatalogSource::CurseForge,
            naming: Naming::Suffix,
            mod_file_first: true,
            resources: crate::resource_policy::Mode::Performance,
            sources: Default::default(),
        };
        write_preferences(root, custom).unwrap();
        let mut launch = svc.launch_defaults().unwrap();
        launch.java = JavaSelection::GameDefault;
        launch.window = GameWindow::Fullscreen;
        launch.jvm_arguments = Some(vec!["-Dfixture=unchanged".into()]);
        launch.game_arguments = Some(vec!["--fixture".into()]);
        launch.pre_launch_command = Some("fixture command is not executed".into());
        launch.pre_launch_wait = Some(true);
        svc.save_launch_defaults(launch.clone(), LaunchDefaults::default())
            .unwrap();
        let old = svc.portable_settings().unwrap();
        let mut transfers = old.clone();
        transfers.transfers.sources.file_downloads = SourcePreference::MirrorFirst;
        transfers.transfers.sources.version_list = SourcePreference::OfficialOnly;
        transfers.transfers.download.concurrency = ConcurrencyLimit::Fixed { level: 3 };
        transfers.transfers.download.speed_limit = SpeedLimit::BytesPerSecond {
            bytes_per_second: 2000,
        };
        let cache = root.join("retained-cache");
        fs::create_dir(&cache).unwrap();
        let witness = cache.join("retain.bin");
        fs::write(&witness, b"already downloaded").unwrap();
        transfers.transfers.download.cache_dir = Some(cache);
        transfers.isolation = IsolationPolicy::All;
        svc.restore_portable_settings(transfers.clone(), old)
            .unwrap();

        let picture = "a0000000000040008000000000000001";
        let track = "a0000000000040008000000000000002";
        let copy = "a0000000000040008000000000000003";
        write(
            root,
            "native-desktop/home-scene/scene.json",
            json!({
                "assets":[{"id":picture,"name":"图库.png"}], "active":picture, "rotate":true
            }),
        );
        write(
            root,
            "native-desktop/home-layout.json",
            json!({
                "layout":{"library":false,"resources":false,"order":"resources"},
                "source":{"kind":"subscription","address":"https://layouts.invalid/home"}
            }),
        );
        write(
            root,
            "native-desktop/player-chrome.json",
            json!({"title":"保留标题","hidden":["java"]}),
        );
        write(
            root,
            "native-desktop/music/library.json",
            json!({
                "tracks":[{"id":track,"copy":copy,"name":"曲目.wav"}], "options":{"autoplay":true,"volume":23}
            }),
        );
        let scene_bytes = include_bytes!("../../../../frontend/src/assets/covers/Grass.png");
        let picture_dir = root.join("native-desktop/home-scene/images");
        fs::create_dir(&picture_dir).unwrap();
        let picture_path = picture_dir.join(format!("{picture}.image"));
        fs::write(&picture_path, scene_bytes).unwrap();
        let audio_dir = root.join("native-desktop/music/tracks");
        fs::create_dir(&audio_dir).unwrap();
        let audio_path = audio_dir.join(format!("{copy}.audio"));
        fs::write(&audio_path, b"local asset fixture, never played").unwrap();
        write(
            root,
            "native-desktop/notices.json",
            json!({
                "settings":{"feed":"https://notices.invalid/release","releases":true,"updates":true},
                "seen":[["release","26.3"],["announcement","old-publisher"]]
            }),
        );
        let old_music = music::read(root).unwrap();
        let old_notices = notices::load(root).unwrap();
        let old_chrome = chrome::load(root).unwrap();
        let apply = |group| {
            let plan = preview(&svc, root, group).unwrap();
            assert!(plan.changed(), "should be non-default: {group:?}");
            plan.apply(&svc, root).unwrap()
        };

        let appearance = preview(&svc, root, ResetGroup::Appearance).unwrap();
        assert_eq!(scene::read(root).unwrap().active.as_deref(), Some(picture));
        let p = appearance.apply(&svc, root).unwrap();
        assert_eq!(p.color, ColorMode::Dark);
        assert_eq!(p.effects, crate::preferences::Effects::Automatic);
        assert!(!p.classic_valley);
        assert_eq!(p.catalog, custom.catalog);
        assert_eq!(p.launch_window, custom.launch_window);
        assert_eq!(layout::load(root).unwrap(), layout::Config::default());
        let reset_scene = scene::read(root).unwrap();
        assert!(
            reset_scene.active.is_none() && !reset_scene.rotate && reset_scene.assets.len() == 1
        );
        assert_eq!(music::read(root).unwrap(), old_music);
        assert_eq!(notices::load(root).unwrap(), old_notices);
        assert_eq!(chrome::load(root).unwrap(), old_chrome);
        assert_eq!(svc.portable_settings().unwrap(), transfers);

        let p = apply(ResetGroup::MusicWindowNav);
        assert_eq!(p.launch_window, LaunchWindow::KeepOpen);
        assert_eq!(p.resources, crate::resource_policy::Mode::Balanced);
        assert_eq!(p.catalog, custom.catalog);
        assert_eq!(chrome::load(root).unwrap(), chrome::Config::default());
        assert_eq!(
            music::read(root).unwrap().options,
            music::Options::default()
        );
        assert_eq!(notices::load(root).unwrap(), old_notices);
        assert_eq!(svc.launch_defaults().unwrap(), launch);
        let p = apply(ResetGroup::Community);
        assert_eq!(p.catalog, CatalogSource::All);
        assert_eq!(p.naming, Naming::Original);
        assert!(!p.mod_file_first);
        assert_eq!(svc.portable_settings().unwrap(), transfers);

        apply(ResetGroup::Notices);
        assert_eq!(notices::load(root).unwrap(), notices::Settings::default());
        let n: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("native-desktop/notices.json")).unwrap())
                .unwrap();
        assert_eq!(n["seen"], json!([["release", "26.3"]]));
        let before = preview(&svc, root, ResetGroup::Launch).unwrap();
        let mut concurrent = launch.clone();
        concurrent.pre_launch_command = Some("different window's edit".into());
        svc.save_launch_defaults(concurrent.clone(), launch)
            .unwrap();
        assert!(before.apply(&svc, root).is_err());
        assert_eq!(svc.launch_defaults().unwrap(), concurrent);
        apply(ResetGroup::Launch);
        assert_eq!(svc.launch_defaults().unwrap(), LaunchDefaults::default());
        assert_eq!(
            svc.portable_settings().unwrap().transfers,
            transfers.transfers
        );
        assert_eq!(
            svc.portable_settings().unwrap().isolation,
            IsolationPolicy::All
        );
        let isolation = preview(&svc, root, ResetGroup::Isolation).unwrap();
        assert_eq!(isolation.game.transfers, transfers.transfers);
        apply(ResetGroup::Transfers);
        let downloads = svc.portable_settings().unwrap();
        assert_eq!(downloads.isolation, IsolationPolicy::All);
        assert_eq!(downloads.transfers, LauncherSettings::default());
        assert!(
            isolation.apply(&svc, root).is_err(),
            "stale reset cannot restore old transfer paths"
        );
        assert_eq!(svc.portable_settings().unwrap(), downloads);
        apply(ResetGroup::Isolation);
        assert_eq!(svc.portable_settings().unwrap(), Default::default());
        assert_eq!(fs::read(witness).unwrap(), b"already downloaded");
        assert_eq!(fs::read(picture_path).unwrap(), scene_bytes);
        assert_eq!(
            fs::read(audio_path).unwrap(),
            b"local asset fixture, never played"
        );
        assert!(
            svc.list_instances()
                .unwrap()
                .instances
                .iter()
                .any(|i| i.id == instance.id)
        );
        for group in ResetGroup::ALL {
            assert!(!preview(&svc, root, group).unwrap().changed(), "{group:?}");
        }
    }
}
