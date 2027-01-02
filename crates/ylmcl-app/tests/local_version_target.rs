use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tempfile::TempDir;
use ylmcl_app::{AppConfig, AppService, JobOutcome, LaunchTestHook};
use ylmcl_contract::{
    AddVersionRootRequest, CreateInstanceRequest, DeleteLocalVersionRequest,
    ExportVersionZipRequest, InstallLocalModRequest, InstanceComponent, IsolationPolicy,
    LaunchRequest, LocalVersionDeletePreviewRequest, RenameInstanceRequest, SelectInstanceRequest,
    SetInstanceIsolationRequest, SetVersionSettingsRequest, VersionCategory, VersionCoverKind,
    VersionLogin, VersionSettingsOverrides,
};

fn test_root() -> TempDir {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/local-versions");
    fs::create_dir_all(&base).unwrap();
    tempfile::tempdir_in(fs::canonicalize(base).unwrap()).unwrap()
}

fn game_component(version: &str) -> InstanceComponent {
    InstanceComponent {
        id: "game".to_string(),
        version: version.to_string(),
        source: None,
    }
}

fn version(game: &Path, name: &str, document: Value) -> PathBuf {
    let dir = game.join("versions").join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{name}.json")), document.to_string()).unwrap();
    dir
}

fn config(data_dir: PathBuf) -> AppConfig {
    AppConfig {
        data_dir: Some(data_dir),
        ..AppConfig::default()
    }
}

#[test]
fn instance_launch_options_merge_without_clobbering_other_edits() {
    let temp = test_root();
    let game = temp.path().join("Game directory");
    version(
        &game,
        "1.20.1",
        json!({"id":"1.20.1","mainClass":"example.Main"}),
    );
    let data = temp.path().join("launcher");
    let svc = AppService::new(config(data.clone())).unwrap();
    let pool = svc
        .add_version_root(AddVersionRootRequest { path: game })
        .unwrap();
    let id = pool.versions[0].instance_id.as_deref().unwrap();
    let read = |app: &AppService| {
        app.version_settings(&ylmcl_contract::GetVersionSettingsRequest {
            instance_id: id.to_owned(),
        })
        .unwrap()
        .settings
    };
    let base = read(&svc);
    let mut draft = base.clone();
    draft.window_title = Some("当前实例".into());
    draft.window = Some(ylmcl_contract::GameWindow::Default);
    draft.pre_launch_file_check = Some(false);
    // The controls for login and notes live in separate editors.
    draft.play_note = Some("不属于启动设置".into());
    let other = AppService::new(config(data)).unwrap();
    other
        .set_play_note(id, None, Some("另一个窗口的便签".into()))
        .unwrap();
    other
        .save_instance_login_policy(id, None, Some(VersionLogin::Offline))
        .unwrap();
    let saved = svc
        .save_instance_launch_options(id, &base, &draft)
        .unwrap()
        .settings;
    assert_eq!(saved.play_note.as_deref(), Some("另一个窗口的便签"));
    assert_eq!(saved.login, Some(VersionLogin::Offline));
    assert_eq!(saved.window, Some(ylmcl_contract::GameWindow::Default));
    assert_eq!(saved.pre_launch_file_check, Some(false));
    let mut conflicting = base.clone();
    conflicting.auto_join_server = Some("test.invalid".into());
    conflicting.pre_launch_file_check = Some(false);
    conflicting.window_title = Some("过期草稿".into());
    assert!(other
        .save_instance_launch_options(id, &base, &conflicting)
        .is_err());
    assert_eq!(read(&svc), saved);
    let mut inherit = saved.clone();
    inherit.window = None;
    inherit.window_title = None;
    inherit.pre_launch_file_check = None;
    assert_eq!(
        other
            .save_instance_launch_options(id, &saved, &inherit)
            .unwrap()
            .settings,
        inherit
    );
}

#[test]
fn pcl_cover_and_personalization_share_the_registered_version_identity() {
    let temp = test_root();
    let game = temp.path().join("PCL sample");
    let dir = version(
        &game,
        "1.20.1",
        json!({"id":"1.20.1","mainClass":"example.Main"}),
    );
    let pcl = dir.join("PCL");
    fs::create_dir(&pcl).unwrap();
    let png = b"\x89PNG\r\n\x1a\nfixture";
    fs::write(pcl.join("Logo.png"), png).unwrap();
    fs::write(pcl.join("Setup.ini"), b"private setting").unwrap();
    let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
    let discovered = service
        .add_version_root(AddVersionRootRequest { path: game })
        .unwrap();
    let first = &discovered.versions[0];
    let id = first.instance_id.as_deref().unwrap();
    assert_eq!(first.cover.kind, VersionCoverKind::PlayerImage);
    let auto = first.cover.image_path.as_ref().unwrap();
    assert_eq!(service.read_version_cover(id, auto).unwrap(), png);
    assert!(service
        .read_version_cover(id, &pcl.join("Setup.ini"))
        .is_err());
    service.set_version_cover(id, Some(auto)).unwrap();
    service
        .set_version_settings(SetVersionSettingsRequest {
            instance_id: id.into(),
            settings: VersionSettingsOverrides {
                display_name: Some("收藏版本".into()),
                description: Some("玩家描述".into()),
                favorite: Some(true),
                category: Some(VersionCategory::ModCapable),
                ..VersionSettingsOverrides::default()
            },
        })
        .unwrap();
    let reread = service.list_version_pools().unwrap();
    let row = &reread.pools[0].versions[0];
    assert_eq!(row.category, VersionCategory::ModCapable);
    assert!(row.favorite);
    assert_eq!(row.description.as_deref(), Some("玩家描述"));
    assert_eq!(row.display_name, "收藏版本");
    assert_eq!(service.instance(id).unwrap().name, row.display_name);
    assert_eq!(row.cover.kind, VersionCoverKind::CustomImage);
    assert_eq!(
        service
            .read_version_cover(id, row.cover.image_path.as_ref().unwrap())
            .unwrap(),
        png
    );
    // A player may pick an author mark in another supported raster format.
    let picked = temp.path().join("chosen.gif");
    let gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x44\x01\x00\x3b";
    std::fs::write(&picked, gif).unwrap();
    service.set_version_cover(id, Some(&picked)).unwrap();
    let picked_cover = service.version_cover(id).unwrap();
    assert_eq!(picked_cover.kind, VersionCoverKind::CustomImage);
    assert_eq!(
        service
            .read_version_cover(id, &picked_cover.image_path.unwrap())
            .unwrap(),
        gif
    );
    service.set_version_cover(id, None).unwrap();
    assert_eq!(
        service.version_cover(id).unwrap().kind,
        VersionCoverKind::PlayerImage
    );
    assert_eq!(fs::read(auto).unwrap(), png);
}

#[test]
fn checklist_uses_the_shared_active_inventory_even_without_mod_metadata() {
    use std::io::{Cursor, Write};
    let temp = test_root();
    let root = temp.path().join("pool");
    let dir = version(
        &root,
        "1.7.10",
        json!({"id":"1.7.10","mainClass":"fixture.Main"}),
    );
    fs::write(dir.join("1.7.10.jar"), b"test client").unwrap();
    let mods = dir.join("game/mods");
    fs::create_dir_all(&mods).unwrap();
    let make_jar = |entry: &str, data: &[u8]| {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(entry, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
        zip.finish().unwrap().into_inner()
    };
    fs::write(
        mods.join("legacy.jar"),
        make_jar("mcmod.info", br#"[{"modid":"legacy|core","version":"1"}]"#),
    )
    .unwrap();
    let opaque = make_jar("readme.txt", b"no descriptor");
    fs::write(mods.join("只有文件.jar"), &opaque).unwrap();
    fs::write(mods.join("ignored.jar.disabled"), b"not even an archive").unwrap();
    let app = AppService::new(config(temp.path().join("data"))).unwrap();
    let pool = app
        .add_version_root(AddVersionRootRequest { path: root })
        .unwrap();
    let list = app
        .play_checklist(pool.versions[0].instance_id.as_deref().unwrap())
        .unwrap();
    assert_eq!(list.format, 2);
    assert_eq!(list.unknown_files, 0);
    assert_eq!(list.mods.len(), 1);
    assert_eq!(list.mods[0].id, "legacy|core");
    assert_eq!(list.fingerprint_only.len(), 1);
    assert_eq!(
        list.fingerprint_only[0].file_name.as_deref(),
        Some("只有文件.jar")
    );
    assert_eq!(
        list.fingerprint_only[0].sha1,
        ylmcl_storage::sha1_hex(&opaque)
    );
    let doc = serde_json::to_string(&list).unwrap();
    assert!(!doc.contains("ignored") && !doc.contains(temp.path().to_string_lossy().as_ref()));
    assert_eq!(
        AppService::compare_play_checklists(&doc, &doc)
            .unwrap()
            .matching_files,
        2
    );
}

#[test]
fn flattened_pcl_profiles_use_original_game_and_exact_loader_versions() {
    let temp = test_root();
    let game = temp.path().join("Flattened game");
    let modern = version(
        &game,
        "NeoForge Pack",
        json!({
            "id":"NeoForge Pack", "clientVersion":"1.21.1",
            "mainClass":"cpw.mods.bootstraplauncher.BootstrapLauncher",
            "arguments":{"game":["--fml.neoForgeVersion","21.1.215","--fml.mcVersion","1.21.1","--launchTarget","forgeclient"]},
            "libraries":[{"name":"net.neoforged.fancymodloader:loader:4.0.42"}]
        }),
    );
    fs::write(modern.join("NeoForge Pack.jar"), b"client").unwrap();
    let legacy = game.join("versions/1.7.10");
    fs::create_dir(&legacy).unwrap();
    fs::write(legacy.join("1.7.10.jar"), b"client").unwrap();
    version(
        &game,
        "Old Forge Pack",
        json!({
            "id":"Old Forge Pack", "jar":"1.7.10", "mainClass":"net.minecraft.launchwrapper.Launch",
            "libraries":[{"name":"net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10:universal"}]
        }),
    );
    let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
    let pool = service
        .add_version_root(AddVersionRootRequest { path: game })
        .unwrap();
    for (name, base, loader) in [
        ("NeoForge Pack", "1.21.1", "21.1.215"),
        ("Old Forge Pack", "1.7.10", "10.13.4.1614"),
    ] {
        let row = pool
            .versions
            .iter()
            .find(|row| row.version_id == name)
            .unwrap();
        assert_eq!(row.minecraft_version.as_deref(), Some(base));
        assert_eq!(row.loader_version.as_deref(), Some(loader));
        assert!(row.client_jar_present);
        let registered = service
            .instance(row.instance_id.as_deref().unwrap())
            .unwrap();
        assert_eq!(registered.game_version(), Some(base));
        assert!(registered
            .components
            .iter()
            .any(|component| component.version == loader));
    }
}

#[test]
fn deletion_rechecks_player_files_and_active_worlds_before_removing_anything() {
    for managed in [false, true] {
        let temp = test_root();
        let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
        let (id, dir) = if managed {
            let row = service
                .create_instance(CreateInstanceRequest::new("managed", "1.20.1"))
                .unwrap();
            (row.id, row.game_dir)
        } else {
            let root = temp.path().join("pool");
            let folder = version(&root, "test", json!({"id":"test"}));
            let row = service
                .register_local_version(&root, "test", vec![game_component("1.20.1")])
                .unwrap();
            (row.id, folder)
        };
        let preview = || {
            service.local_version_delete_preview(&LocalVersionDeletePreviewRequest {
                instance_id: id.clone(),
            })
        };
        let remove = |p: ylmcl_contract::LocalVersionDeletePreview| {
            service.delete_local_version_confirmed(DeleteLocalVersionRequest {
                instance_id: id.clone(),
                confirmed_path: p.version_dir,
                confirmation: p.confirmation,
            })
        };
        let before = preview().unwrap();
        let world = dir.join("saves/我的世界");
        fs::create_dir_all(&world).unwrap();
        let save = world.join("level.dat");
        fs::write(&save, b"only copy").unwrap();
        assert!(
            remove(before).is_err(),
            "added save must invalidate deletion, managed={managed}"
        );
        let config = dir.join("options.txt");
        fs::write(&config, b"before").unwrap();
        let before = preview().unwrap();
        let timestamp = fs::metadata(&config).unwrap().modified().unwrap();
        fs::write(&config, b"edit!!").unwrap();
        fs::File::options()
            .write(true)
            .open(&config)
            .unwrap()
            .set_modified(timestamp)
            .unwrap();
        assert!(remove(before).is_err(), "configuration changed in place");
        let file = fs::File::create(world.join("session.lock")).unwrap();
        let before = preview().unwrap();
        file.try_lock().unwrap();
        assert!(
            remove(before).is_err(),
            "external game still owns the world"
        );
        assert_eq!(fs::read(&save).unwrap(), b"only copy");
        assert_eq!(fs::read(&config).unwrap(), b"edit!!");
        assert!(service.instance(&id).is_ok());
        drop(file);
        remove(preview().unwrap()).unwrap();
        assert!(!dir.exists());
    }
}

#[test]
fn registration_only_never_erases_unrelated_local_files() {
    let temp = test_root();
    let data = temp.path().join("launcher");
    let service = AppService::new(config(data.clone())).unwrap();
    let root = temp.path().join("pool");
    let folder = version(&root, "gone", json!({"id":"gone"}));
    let row = service
        .register_local_version(&root, "gone", vec![game_component("1.20.1")])
        .unwrap();
    fs::rename(&folder, temp.path().join("moved")).unwrap();
    let p = service
        .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
            instance_id: row.id.clone(),
        })
        .unwrap();
    assert!(!p.version_dir_exists);
    let foreign = data.join("instances").join(&row.id).join("my-backup.zip");
    fs::write(&foreign, b"keep").unwrap();
    let result = service.delete_local_version_confirmed(DeleteLocalVersionRequest {
        instance_id: row.id.clone(),
        confirmed_path: p.version_dir,
        confirmation: p.confirmation,
    });
    assert_eq!(fs::read(&foreign).unwrap(), b"keep");
    assert!(result.is_err());
    assert!(service.instance(&row.id).is_ok());
}

#[test]
fn unmanaged_nested_backup_cannot_be_deleted_with_a_version() {
    let temp = test_root();
    let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
    let row = service
        .create_instance(CreateInstanceRequest::new("managed", "1.20.1"))
        .unwrap();
    let backup = row.game_dir.join("backups/season-1");
    for name in ["keys", "snapshots", "data"] {
        fs::create_dir_all(backup.join(name)).unwrap();
    }
    fs::write(backup.join("config"), b"repository").unwrap();
    let result = service.local_version_delete_preview(&LocalVersionDeletePreviewRequest {
        instance_id: row.id,
    });
    assert!(
        result.is_err(),
        "an unregistered backup is still player data"
    );
}

#[test]
fn deleting_a_managed_version_removes_only_its_confirmed_directory() {
    let temp = test_root();
    let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
    let create = |name: &str| {
        service
            .create_instance(CreateInstanceRequest {
                name: name.into(),
                version: "1.20.1".into(),
                components: Vec::new(),
                source: None,
                java: None,
                player_name: None,
                memory_mb: None,
            })
            .unwrap()
    };
    let a = create("delete me");
    let b = create("keep me");
    for instance in [&a, &b] {
        let saves = instance.game_dir.join("saves");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("world.dat"), b"world").unwrap();
    }
    service
        .select_instance(SelectInstanceRequest {
            instance_id: a.id.clone(),
        })
        .unwrap();
    let target = service
        .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
            instance_id: a.id.clone(),
        })
        .unwrap();
    assert!(target.managed);
    assert!(service
        .delete_local_version_confirmed(DeleteLocalVersionRequest {
            instance_id: a.id.clone(),
            confirmed_path: b.game_dir.clone(),
            confirmation: target.confirmation.clone(),
        })
        .is_err());
    service
        .delete_local_version_confirmed(DeleteLocalVersionRequest {
            instance_id: a.id,
            confirmed_path: target.version_dir.clone(),
            confirmation: target.confirmation.clone(),
        })
        .unwrap();
    assert!(!target.version_dir.exists());
    assert_eq!(
        fs::read(b.game_dir.join("saves/world.dat")).unwrap(),
        b"world"
    );
    assert!(service
        .list_instances()
        .unwrap()
        .selected_instance_id
        .is_none());
}

#[test]
fn local_registration_preserves_selection_and_settings_across_rescans() {
    let temp = test_root();
    let data = temp.path().join("launcher");
    let root_a = temp.path().join("Pool A");
    let root_b = temp.path().join("Pool B");
    let folder = "同名版本";
    for root in [&root_a, &root_b] {
        version(
            root,
            folder,
            json!({"id": "1.20.1", "mainClass": "example.Main"}),
        );
    }

    let service = AppService::new(config(data.clone())).unwrap();
    let a = service
        .register_local_version(&root_a, folder, vec![game_component("1.20.1")])
        .unwrap();
    let b = service
        .register_local_version(&root_b, folder, vec![game_component("1.20.1")])
        .unwrap();
    assert_ne!(a.id, b.id);
    service
        .select_instance(SelectInstanceRequest {
            instance_id: b.id.clone(),
        })
        .unwrap();
    service
        .rename_instance(RenameInstanceRequest {
            instance_id: b.id.clone(),
            name: "我的收藏".into(),
        })
        .unwrap();

    // Refresh the discovered metadata after a launcher replaced the version.
    version(
        &root_b,
        folder,
        json!({"id": "1.20.2", "mainClass": "example.Main"}),
    );
    let restarted = AppService::new(config(data)).unwrap();
    let refreshed = restarted
        .register_local_version(&root_b.join("."), folder, vec![game_component("1.20.2")])
        .unwrap();
    assert_eq!(refreshed.id, b.id);
    assert_eq!(refreshed.name, "我的收藏");
    assert_eq!(refreshed.game_version(), Some("1.20.2"));
    assert!(refreshed.selected);
    let listed = restarted.list_instances().unwrap();
    assert_eq!(listed.instances.len(), 2);
    assert_eq!(listed.selected_instance_id.as_deref(), Some(b.id.as_str()));
    for root in [&root_a, &root_b] {
        let names = fs::read_dir(root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        assert_eq!(names, ["versions"]);
    }
}

#[test]
fn local_directory_resolution_distinguishes_shared_direct_and_nested_layouts() {
    let temp = test_root();
    let game = temp.path().join("pool");
    let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
    for (folder, owned_data) in [
        ("Shared", None),
        ("Direct", Some("saves")),
        ("Nested", Some("game/mods")),
    ] {
        let dir = version(&game, folder, json!({"id": folder}));
        if let Some(relative) = owned_data {
            fs::create_dir_all(dir.join(relative)).unwrap();
        }
        let registered = service
            .register_local_version(&game, folder, vec![game_component("1.20.1")])
            .unwrap();
        let dirs = service.instance_directories(&registered.id).unwrap();
        let expected = match folder {
            "Direct" => dir.clone(),
            "Nested" => dir.join("game"),
            _ => game.clone(),
        };
        assert_eq!(dirs.game_root, game);
        assert_eq!(dirs.version_dir, dir);
        assert_eq!(dirs.writable_dir, expected);
        assert_eq!(dirs.shared_writable_dir, folder == "Shared");
    }

    let shared = service
        .register_local_version(&game, "Shared", vec![game_component("1.20.1")])
        .unwrap();
    fs::create_dir_all(game.join("mods")).unwrap();
    fs::write(game.join("mods").join("existing.jar"), "shared file").unwrap();
    service
        .set_instance_isolation(SetInstanceIsolationRequest {
            instance_id: shared.id.clone(),
            policy: Some(IsolationPolicy::All),
        })
        .unwrap();
    let dirs = service.instance_directories(&shared.id).unwrap();
    assert_eq!(
        dirs.writable_dir,
        game.join("versions").join("Shared").join("game")
    );
    assert!(!dirs.shared_writable_dir);
    assert!(game.join("mods").join("existing.jar").is_file());
}

#[test]
fn print_child_directory() {
    println!(
        "local-child-dir={}",
        std::env::current_dir().unwrap().display()
    );
}

#[tokio::test]
async fn version_settings_isolate_launch_mods_and_export_and_select_the_login_mode() {
    let temp = test_root();
    let game = temp.path().join("pool");
    let a = version(
        &game,
        "A",
        json!({"id": "A", "mainClass": "example.Client"}),
    );
    fs::write(a.join("A.jar"), b"client").unwrap();
    version(&game, "B", json!({"id": "B"}));
    fs::create_dir_all(game.join("mods")).unwrap();
    fs::write(game.join("mods/shared.jar"), b"shared mod").unwrap();

    let service = AppService::new(AppConfig {
        launch_test_hook: Some(LaunchTestHook {
            program: std::env::current_exe().unwrap(),
            args: vec!["--exact".into(), "print_child_directory".into()],
        }),
        ..config(temp.path().join("launcher"))
    })
    .unwrap();
    let isolated = service
        .register_local_version(&game, "A", vec![game_component("1.20.1")])
        .unwrap();
    let shared = service
        .register_local_version(&game, "B", vec![game_component("1.20.1")])
        .unwrap();
    let settings = |isolation, login| SetVersionSettingsRequest {
        instance_id: isolated.id.clone(),
        settings: VersionSettingsOverrides {
            isolation_policy: Some(if isolation {
                ylmcl_core::IsolationPolicy::All
            } else {
                ylmcl_core::IsolationPolicy::Off
            }),
            login: Some(login),
            ..Default::default()
        },
    };
    service
        .set_version_settings(settings(true, VersionLogin::Online { account_id: None }))
        .unwrap();
    let mut launch = LaunchRequest::for_instance(&isolated.id);
    launch.wait = true;
    let error = service.launch(launch.clone()).await.unwrap_err();
    assert_eq!(error.code, ylmcl_contract::ErrorCode::InvalidArgument);
    assert!(
        error.message.contains("select an online account"),
        "{error}"
    );

    service
        .set_version_settings(settings(true, VersionLogin::Offline))
        .unwrap();
    let owned = a.join("game");
    let dirs = service.instance_directories(&isolated.id).unwrap();
    assert_eq!(dirs.writable_dir, owned);
    assert!(!dirs.shared_writable_dir);
    assert_eq!(
        service
            .instance_directories(&shared.id)
            .unwrap()
            .writable_dir,
        game
    );

    launch.account_id = Some("shell-selected-account".into());
    let report = service.launch(launch).await.unwrap();
    assert_eq!(report.exit_code, Some(0));
    assert_eq!(report.game_dir, owned);
    let jar = temp.path().join("owned.jar");
    fs::write(&jar, b"isolated mod").unwrap();
    let row = service
        .install_local_mod(InstallLocalModRequest {
            instance_id: isolated.id.clone(),
            path: jar,
            overwrite: false,
        })
        .unwrap();
    assert_eq!(row.disk_path, owned.join("mods/owned.jar"));
    assert!(!game.join("mods/owned.jar").exists());

    let archive = temp.path().join("export.zip");
    service
        .export_version_zip(ExportVersionZipRequest {
            instance_id: isolated.id.clone(),
            target_path: archive.clone(),
            overwrite: false,
        })
        .unwrap();
    let bytes = fs::read(archive).unwrap();
    let read = |entry| ylmcl_orchestrator::zip::read_zip_entry(&bytes, entry, usize::MAX);
    assert_eq!(read("mods/owned.jar").unwrap(), b"isolated mod");
    assert!(read("mods/shared.jar").is_err());

    let error = service
        .set_version_settings(settings(false, VersionLogin::Offline))
        .unwrap_err();
    assert!(
        error.message.contains("keep its current isolation"),
        "{error}"
    );
    assert_eq!(
        service
            .instance_directories(&isolated.id)
            .unwrap()
            .writable_dir,
        owned
    );
    assert!(game.join("mods/shared.jar").is_file());
}

#[tokio::test]
async fn selected_local_version_launches_with_its_inherited_jar_and_existing_directory() {
    let temp = test_root();
    let game = temp.path().join("pool");
    let base = version(
        &game,
        "1.20.1",
        json!({"id": "1.20.1", "mainClass": "example.Base", "javaVersion": {"majorVersion": 17}}),
    );
    fs::write(base.join("1.20.1.jar"), "client").unwrap();
    let folder = "自定义 Fabric";
    let dir = version(
        &game,
        folder,
        json!({"id": "fabric-loader-0.18.4-1.20.1", "inheritsFrom": "1.20.1", "mainClass": "example.Loader"}),
    );
    fs::create_dir_all(dir.join("mods")).unwrap();
    let service = AppService::new(AppConfig {
        launch_test_hook: Some(LaunchTestHook {
            program: std::env::current_exe().unwrap(),
            args: vec![
                "--exact".into(),
                "print_child_directory".into(),
                "--nocapture".into(),
            ],
        }),
        ..config(temp.path().join("launcher"))
    })
    .unwrap();
    let registered = service
        .register_local_version(
            &game,
            folder,
            vec![
                game_component("1.20.1"),
                InstanceComponent {
                    id: "fabric".into(),
                    version: "0.18.4".into(),
                    source: None,
                },
            ],
        )
        .unwrap();
    service
        .select_instance(SelectInstanceRequest {
            instance_id: registered.id.clone(),
        })
        .unwrap();
    let mut launch = LaunchRequest::for_instance(registered.id.clone());
    launch.wait = true;
    service
        .set_version_settings(SetVersionSettingsRequest {
            instance_id: registered.id.clone(),
            settings: VersionSettingsOverrides {
                pre_launch_command: Some("echo prepared > before-launch.txt".into()),
                ..Default::default()
            },
        })
        .unwrap();
    let report = service.launch(launch.clone()).await.unwrap();
    assert_eq!(report.instance_id.as_deref(), Some(registered.id.as_str()));
    assert_eq!(report.main_class, "example.Loader");
    assert_eq!(report.exit_code, Some(0));
    assert_eq!(report.game_dir, dir);
    let log = fs::read_to_string(report.log_path.unwrap()).unwrap();
    let child = log
        .lines()
        .find_map(|line| {
            line.split_once("local-child-dir=")
                .map(|(_, path)| path.trim())
        })
        .unwrap();
    assert_eq!(
        fs::canonicalize(child).unwrap(),
        fs::canonicalize(&dir).unwrap()
    );
    assert_eq!(
        fs::read_to_string(dir.join("before-launch.txt"))
            .unwrap()
            .trim(),
        "prepared"
    );
    assert!(!game.join("before-launch.txt").exists());

    service
        .set_version_settings(SetVersionSettingsRequest {
            instance_id: registered.id,
            settings: VersionSettingsOverrides {
                pre_launch_command: Some("exit 7".into()),
                ..Default::default()
            },
        })
        .unwrap();
    let error = service.launch(launch).await.unwrap_err();
    assert!(
        error.message.contains("pre-launch command failed"),
        "{error}"
    );
    assert!(error.message.contains('7'), "{error}");

    let bad = "Missing parent";
    version(
        &game,
        bad,
        json!({"id": bad, "inheritsFrom": "not-installed"}),
    );
    let bad = service
        .register_local_version(&game, bad, Vec::new())
        .unwrap();
    assert!(!bad.installed);
    let error = service
        .launch(LaunchRequest::for_instance(bad.id))
        .await
        .unwrap_err();
    assert!(error.message.contains("not-installed"), "{error}");
}

#[test]
fn local_delete_protects_inheritance_and_jar_references_then_removes_only_confirmed_version() {
    let temp = test_root();
    let root = temp.path().join("pool");
    let parent = version(&root, "parent", json!({"id": "parent"}));
    let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
    let registered = service
        .register_local_version(&root, "parent", vec![game_component("1.20.1")])
        .unwrap();
    service
        .select_instance(SelectInstanceRequest {
            instance_id: registered.id.clone(),
        })
        .unwrap();
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::write(root.join("assets").join("keep"), b"shared").unwrap();
    fs::create_dir_all(parent.join("saves")).unwrap();
    fs::write(parent.join("saves").join("owned"), b"isolated").unwrap();
    assert_eq!(
        service.local_version_delete_path(&registered.id).unwrap(),
        parent
    );
    let preview = service
        .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
            instance_id: registered.id.clone(),
        })
        .unwrap();
    let confirm = |path: &std::path::Path| {
        service.delete_local_version_confirmed(DeleteLocalVersionRequest {
            instance_id: registered.id.clone(),
            confirmed_path: path.to_owned(),
            confirmation: preview.confirmation.clone(),
        })
    };
    assert!(confirm(&root).is_err());

    for key in ["inheritsFrom", "jar"] {
        version(&root, "child", json!({"id": "child", (key): "parent"}));
        let error = confirm(&parent).unwrap_err();
        assert!(
            error.message.contains("child") && error.message.contains(key),
            "{error}"
        );
        assert!(parent.join("saves").join("owned").is_file());
    }
    let sibling = version(&root, "child", json!({"id": "child"}));
    confirm(&parent).unwrap();
    assert!(!parent.exists());
    assert!(sibling.join("child.json").is_file());
    assert_eq!(
        fs::read(root.join("assets").join("keep")).unwrap(),
        b"shared"
    );
    assert!(service.instance(&registered.id).is_err());
    assert!(service
        .launcher_state()
        .unwrap()
        .selected_instance_id
        .is_none());
}

#[tokio::test]
async fn local_repair_downloads_inherited_client_without_rewriting_the_profile() {
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let temp = test_root();
    let root = temp.path().join("pool");
    let client = b"verified client";
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/client.jar", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0; 4096];
        let count = stream.read(&mut request).await.unwrap();
        assert!(request[..count].starts_with(b"GET /client.jar "));
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            client.len()
        );
        stream.write_all(header.as_bytes()).await.unwrap();
        stream.write_all(client).await.unwrap();
    });
    let base = version(
        &root,
        "1.20.1",
        json!({
            "id": "1.20.1", "mainClass": "example.Base",
            "downloads": {"client": {"url": url, "size": client.len(), "sha1": ylmcl_storage::sha1_hex(client)}}
        }),
    );
    let folder = "Local Fabric";
    let profile = version(
        &root,
        folder,
        json!({
            "id": "fabric-loader-0.18.4-1.20.1", "inheritsFrom": "1.20.1",
            "mainClass": "example.Loader", "custom": "keep"
        }),
    )
    .join(format!("{folder}.json"));
    let original = fs::read(&profile).unwrap();
    let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
    let registered = service
        .register_local_version(&root, folder, vec![game_component("1.20.1")])
        .unwrap();
    let job = service.start_instance_install(&registered.id).unwrap();
    let outcome = tokio::time::timeout(Duration::from_secs(15), service.wait(&job.job_id))
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(outcome, JobOutcome::Succeeded(_)), "{outcome:?}");
    assert_eq!(fs::read(base.join("1.20.1.jar")).unwrap(), client);
    assert_eq!(fs::read(profile).unwrap(), original);
    assert!(!root.join("versions/fabric-loader-0.18.4-1.20.1").exists());
    server.await.unwrap();
}

#[cfg(windows)]
#[test]
fn a_file_in_use_blocks_deletion_before_any_world_is_lost() {
    use std::os::windows::fs::OpenOptionsExt;
    let temp = test_root();
    let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
    let row = service
        .create_instance(CreateInstanceRequest::new("managed", "1.20.1"))
        .unwrap();
    let world = row.game_dir.join("saves/Main/level.dat");
    fs::create_dir_all(world.parent().unwrap()).unwrap();
    fs::write(&world, b"survive").unwrap();
    let options = row.game_dir.join("options.txt");
    fs::write(&options, b"config").unwrap();
    let p = service
        .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
            instance_id: row.id.clone(),
        })
        .unwrap();
    // An external program can also pin the directory while allowing
    // individual file removal. Detect that before reaching the first leaf.
    {
        let _folder = fs::File::options()
            .read(true)
            .share_mode(3)
            .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS)
            .open(world.parent().unwrap())
            .unwrap();
        assert!(service
            .delete_local_version_confirmed(DeleteLocalVersionRequest {
                instance_id: row.id.clone(),
                confirmed_path: p.version_dir.clone(),
                confirmation: p.confirmation.clone()
            })
            .is_err());
        assert_eq!(fs::read(&world).unwrap(), b"survive");
        assert_eq!(fs::read(&options).unwrap(), b"config");
    }
    let _held = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(&options)
        .unwrap();
    assert!(service
        .delete_local_version_confirmed(DeleteLocalVersionRequest {
            instance_id: row.id,
            confirmed_path: p.version_dir,
            confirmation: p.confirmation
        })
        .is_err());
    assert_eq!(fs::read(world).unwrap(), b"survive");
    assert_eq!(fs::read(options).unwrap(), b"config");
}

#[test]
fn deletion_rejects_a_changed_profile_instead_of_failing_after_erasing_the_world() {
    let temp = test_root();
    let data = temp.path().join("profile");
    let service = AppService::new(config(data.clone())).unwrap();
    let row = service
        .create_instance(CreateInstanceRequest::new("one", "1.20.1"))
        .unwrap();
    let world = row.game_dir.join("saves/Main/level.dat");
    fs::create_dir_all(world.parent().unwrap()).unwrap();
    fs::write(&world, b"keep").unwrap();
    let p = service
        .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
            instance_id: row.id.clone(),
        })
        .unwrap();
    fs::write(data.join("launcher.json"), b"interrupted edit").unwrap();
    assert!(service
        .delete_local_version_confirmed(DeleteLocalVersionRequest {
            instance_id: row.id,
            confirmed_path: p.version_dir,
            confirmation: p.confirmation
        })
        .is_err());
    assert_eq!(fs::read(world).unwrap(), b"keep");
    assert_eq!(
        fs::read(data.join("launcher.json")).unwrap(),
        b"interrupted edit"
    );
}

#[test]
fn deleting_a_game_with_duplicate_links_leaves_other_games_untouched() {
    let temp = test_root();
    let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
    let instance = service
        .create_instance(CreateInstanceRequest::new("shared", "1.20.1"))
        .unwrap();
    let original = temp.path().join("outside.jar");
    fs::write(&original, b"keep").unwrap();
    for name in ["a.jar", "b.jar"] {
        fs::hard_link(&original, instance.game_dir.join(name)).unwrap();
    }
    let p = service
        .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
            instance_id: instance.id.clone(),
        })
        .unwrap();
    service
        .delete_local_version_confirmed(DeleteLocalVersionRequest {
            instance_id: instance.id,
            confirmed_path: p.version_dir,
            confirmation: p.confirmation,
        })
        .unwrap();
    assert!(!instance.game_dir.exists());
    assert_eq!(fs::read(&original).unwrap(), b"keep");
}

#[test]
fn a_pending_game_transaction_must_be_settled_before_removal() {
    let temp = test_root();
    let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
    let instance = service
        .create_instance(CreateInstanceRequest::new("transaction", "1.20.1"))
        .unwrap();
    let backup = instance.game_dir.join(".ylmcl/.ylmcl-txn-1-2-3/backup");
    fs::create_dir_all(&backup).unwrap();
    fs::write(backup.join("options.txt"), b"last remaining copy").unwrap();
    assert!(service
        .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
            instance_id: instance.id
        })
        .is_err());
}

#[test]
fn deleting_a_container_must_not_remove_a_separately_registered_game() {
    let temp = test_root();
    let service = AppService::new(config(temp.path().join("launcher"))).unwrap();
    let row = service
        .create_instance(CreateInstanceRequest::new("one", "1.20.1"))
        .unwrap();
    let other = row.game_dir.join("archive/other/.minecraft");
    let nested = version(&other, "nested", json!({"id":"nested","type":"release"}));
    fs::write(nested.join("nested.jar"), b"other").unwrap();
    let world = other.join("saves/Main/level.dat");
    fs::create_dir_all(world.parent().unwrap()).unwrap();
    fs::write(&world, b"keep").unwrap();
    let registration = service
        .add_version_root(AddVersionRootRequest { path: other })
        .unwrap();
    assert_eq!(registration.versions.len(), 1);
    assert!(service
        .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
            instance_id: row.id
        })
        .is_err());
    assert_eq!(fs::read(world).unwrap(), b"keep");
}

#[test]
fn busy_launcher_settings_prevent_partial_deletion_of_the_selected_game() {
    let temp = test_root();
    let data = temp.path().join("data");
    let service = AppService::new(config(data.clone())).unwrap();
    let row = service
        .create_instance(CreateInstanceRequest::new("selected", "1.21"))
        .unwrap();
    let config = row.game_dir.join("options.txt");
    fs::write(&config, b"personal").unwrap();
    let p = service
        .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
            instance_id: row.id.clone(),
        })
        .unwrap();
    let _other_editor = ylmcl_storage::FileLease::try_acquire(&data.join("launcher.lock"), false)
        .unwrap()
        .unwrap();
    assert!(service
        .delete_local_version_confirmed(DeleteLocalVersionRequest {
            instance_id: row.id.clone(),
            confirmed_path: p.version_dir,
            confirmation: p.confirmation
        })
        .is_err());
    assert_eq!(fs::read(config).unwrap(), b"personal");
    assert_eq!(
        service.launcher_state().unwrap().selected_instance_id,
        Some(row.id)
    );
}

#[test]
fn cancellation_releases_the_walk_without_issuing_a_token_or_changing_player_files() {
    let temp = test_root();
    let app = AppService::new(config(temp.path().join("profile"))).unwrap();
    let row = app
        .create_instance(CreateInstanceRequest::new("Large", "1.20.1"))
        .unwrap();
    let dir = row.game_dir.join("saves/测试/region");
    fs::create_dir_all(&dir).unwrap();
    let lock = dir.parent().unwrap().join("session.lock");
    fs::write(&lock, b"").unwrap();
    for n in 0..540 {
        fs::write(dir.join(format!("r.{}.0.mca", n)), b"preserve").unwrap();
    }
    let q = LocalVersionDeletePreviewRequest {
        instance_id: row.id.clone(),
    };
    let stopped = std::cell::Cell::new(false);
    let partial = app.review_local_version_delete(&q, |target, seen| {
        assert_eq!(target.instance_id, row.id);
        assert!(target.confirmation.is_empty());
        stopped.set(seen >= 64);
        !stopped.get()
    });
    assert!(partial.is_err() && stopped.get());
    fs::File::open(&lock).unwrap().try_lock().unwrap();
    let ready = app.local_version_delete_preview(&q).unwrap();
    assert_eq!(
        ready,
        app.review_local_version_delete(&q, |_, _| true).unwrap()
    );
    let last = dir.join("r.539.0.mca");
    fs::write(&last, b"changed!").unwrap();
    assert!(app
        .delete_local_version_confirmed(DeleteLocalVersionRequest {
            instance_id: row.id,
            confirmed_path: ready.version_dir,
            confirmation: ready.confirmation,
        })
        .is_err());
    assert_eq!(fs::read(&last).unwrap(), b"changed!");
    assert_eq!(fs::read(dir.join("r.0.0.mca")).unwrap(), b"preserve");
    assert_eq!(fs::read_dir(dir).unwrap().count(), 540);
}

#[test]
fn preflight_refusal_never_emits_removal_and_unlinks_advance_one_at_a_time() {
    use std::cell::RefCell;
    use ylmcl_app::VersionRemovalProgress::{Checking, Removing};
    let temp = test_root();
    let app = AppService::new(config(temp.path().join("profile"))).unwrap();
    let row = app
        .create_instance(CreateInstanceRequest::new("Counting", "1.20.1"))
        .unwrap();
    let world = row.game_dir.join("saves/old");
    fs::create_dir_all(&world).unwrap();
    fs::write(world.join("level.dat"), b"test").unwrap();
    let preview = || {
        let p = app
            .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
                instance_id: row.id.clone(),
            })
            .unwrap();
        DeleteLocalVersionRequest {
            instance_id: p.instance_id,
            confirmed_path: p.version_dir,
            confirmation: p.confirmation,
        }
    };
    let stale = preview();
    fs::write(world.join("new"), b"late").unwrap();
    let events = RefCell::new(Vec::new());
    assert!(app
        .delete_local_version_with_progress(stale, |event| events.borrow_mut().push(event))
        .is_err());
    assert!(events.borrow().iter().all(|e| matches!(e, Checking(_))));
    assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"test");
    events.borrow_mut().clear();
    app.delete_local_version_with_progress(preview(), |event| events.borrow_mut().push(event))
        .unwrap();
    let mut begun = false;
    let mut counts = vec![];
    for e in events.into_inner() {
        match e {
            Checking(_) => assert!(!begun),
            Removing { removed, total } => {
                begun = true;
                counts.push((removed, total));
            }
        }
    }
    assert_eq!(counts, vec![(0, 4), (1, 4), (2, 4), (3, 4), (4, 4)]);
    assert!(!row.game_dir.exists());
}

fn reviewed_removal(app: &AppService, id: &str) -> DeleteLocalVersionRequest {
    let preview = app
        .local_version_delete_preview(&LocalVersionDeletePreviewRequest {
            instance_id: id.to_owned(),
        })
        .unwrap();
    DeleteLocalVersionRequest {
        instance_id: preview.instance_id,
        confirmed_path: preview.version_dir,
        confirmation: preview.confirmation,
    }
}

#[test]
fn cleaning_one_game_does_not_lock_or_revert_a_new_choice() {
    use ylmcl_app::VersionRemovalProgress::Removing;
    let temp = test_root();
    let app = AppService::new(config(temp.path().join("profile"))).unwrap();
    let old = app
        .create_instance(CreateInstanceRequest::new("old", "1.20.1"))
        .unwrap();
    let next = app
        .create_instance(CreateInstanceRequest::new("next", "1.20.1"))
        .unwrap();
    fs::write(old.game_dir.join("options.txt"), b"old").unwrap();
    fs::write(next.game_dir.join("options.txt"), b"new").unwrap();
    assert_eq!(
        app.launcher_state().unwrap().selected_instance_id.as_ref(),
        Some(&old.id)
    );
    app.delete_local_version_with_progress(reviewed_removal(&app, &old.id), |event| {
        if matches!(event, Removing { removed: 0, .. }) {
            let state = app
                .select_instance(SelectInstanceRequest {
                    instance_id: next.id.clone(),
                })
                .unwrap();
            assert_eq!(state.selected_instance_id.as_ref(), Some(&next.id));
        }
    })
    .unwrap();
    assert!(!old.game_dir.exists());
    assert_eq!(
        app.launcher_state().unwrap().selected_instance_id,
        Some(next.id)
    );
    assert_eq!(fs::read(next.game_dir.join("options.txt")).unwrap(), b"new");
}

#[test]
fn changing_settings_during_deletion_keeps_the_edit_and_finishes_unregistering() {
    use ylmcl_app::VersionRemovalProgress::Removing;
    use ylmcl_contract::SetLauncherIsolationRequest;
    let temp = test_root();
    let app = AppService::new(config(temp.path().join("profile"))).unwrap();
    let old = app
        .create_instance(CreateInstanceRequest::new("old", "1.20.1"))
        .unwrap();
    fs::write(old.game_dir.join("options.txt"), b"old").unwrap();
    let request = reviewed_removal(&app, &old.id);
    app.delete_local_version_with_progress(request, |event| {
        if matches!(event, Removing { removed: 0, .. }) {
            let current = app
                .set_launcher_isolation_policy(SetLauncherIsolationRequest {
                    policy: IsolationPolicy::ModCapable,
                })
                .unwrap();
            assert_eq!(current.selected_instance_id.as_ref(), Some(&old.id));
        }
    })
    .unwrap();
    assert!(!old.game_dir.parent().unwrap().exists());
    let latest = app.launcher_state().unwrap();
    assert_eq!(latest.isolation_policy, IsolationPolicy::ModCapable);
    assert!(latest.selected_instance_id.is_none());
}

#[test]
fn cleaning_rechecks_replaced_and_late_files_before_forgetting_the_game() {
    use ylmcl_app::VersionRemovalProgress::Removing;
    for (file, at) in [
        ("options.txt", 0),
        ("instance.json", 1),
        ("new-world", 1),
        ("new-note", 1),
    ] {
        let temp = test_root();
        let app = AppService::new(config(temp.path().join("profile"))).unwrap();
        let game = app
            .create_instance(CreateInstanceRequest::new("personal", "1.20.1"))
            .unwrap();
        let dir = game.game_dir.parent().unwrap();
        let manifest = dir.join("instance.json");
        let data = fs::read(&manifest).unwrap();
        let original = game.game_dir.join("options.txt");
        fs::write(&original, b"old").unwrap();
        let target = if matches!(file, "instance.json" | "new-note") {
            dir
        } else {
            &game.game_dir
        }
        .join(file);
        let new = if file == "instance.json" {
            data.as_slice()
        } else {
            b"new"
        };
        let request = reviewed_removal(&app, &game.id);
        let result = app.delete_local_version_with_progress(request, |event| {
            if matches!(event, Removing { removed,.. } if removed==at) {
                if target.exists() {
                    fs::rename(&target, temp.path().join("previous")).unwrap();
                }
                fs::write(&target, new).unwrap();
            }
        });
        assert!(result.is_err(), "{file}");
        assert_eq!(fs::read(&target).unwrap(), new);
        assert_eq!(fs::read(&manifest).unwrap(), data);
        assert_eq!(
            app.launcher_state().unwrap().selected_instance_id,
            Some(game.id)
        );
    }
}
