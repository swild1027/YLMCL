//! No external data. Descriptors, dummy shader text, and level markers only.
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use ylmcl_app::{
    intake::{Compatibility::*, GameResource, Kind},
    AppConfig, AppService,
};
use ylmcl_contract::{CreateInstanceRequest, InstanceComponent, InstanceSummary};

fn fixture() -> (tempfile::TempDir, AppService) {
    let dir = tempfile::tempdir().unwrap();
    let app = AppService::new(AppConfig {
        data_dir: Some(dir.path().to_owned()),
        ..Default::default()
    })
    .unwrap();
    (dir, app)
}
fn game(app: &AppService, name: &str, version: &str, loader: Option<&str>) -> InstanceSummary {
    let mut req = CreateInstanceRequest::new(name, version);
    if let Some(loader) = loader {
        req.components.push(InstanceComponent {
            id: loader.into(),
            version: "0.16.10".into(),
            source: None,
        });
    }
    app.create_instance(req).unwrap()
}
fn archive(path: &Path, files: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, body) in files {
        writer
            .start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(body.as_bytes()).unwrap();
    }
    writer.finish().unwrap();
    fs::read(path).unwrap()
}
fn root(app: &AppService, g: &InstanceSummary) -> PathBuf {
    app.instance_directories(&g.id).unwrap().writable_dir
}

#[test]
fn a_real_declaration_beats_a_misleading_file_name_and_overrides_never_replace_files() {
    let (dir, app) = fixture();
    let path = dir.path().join("1.21-NeoForge.jar");
    let input = archive(
        &path,
        &[(
            "fabric.mod.json",
            r#"{"id":"demo","version":"2.0","depends":{"minecraft":[">=1.20 <1.21","1.19.4"]}}"#,
        )],
    );
    let item = GameResource::read(&path).unwrap();
    let v20 = game(&app, "同名游戏", "1.20.1", Some("fabric"));
    let v21 = game(&app, "同名游戏", "1.21.1", Some("fabric"));
    let plain = game(&app, "原版", "1.20.1", None);
    assert_eq!(item.kind(), Kind::Mod);
    assert_eq!(item.advice(Kind::Mod, &v20).compatibility, Match);
    assert_eq!(item.advice(Kind::Mod, &v21).compatibility, Mismatch);
    assert_eq!(item.advice(Kind::Mod, &plain).compatibility, Mismatch);
    let approved = app.review_game_drop(&v20, Kind::Mod, None).unwrap();
    let bad = app.review_game_drop(&v21, Kind::Mod, None).unwrap();
    let raw = app.install_game_drop(&item, &approved, false).unwrap();
    assert_eq!(raw, root(&app, &v20).join("mods/1.21-NeoForge.jar"));
    assert_eq!(fs::read(&raw).unwrap(), input);
    assert!(app.install_game_drop(&item, &bad, false).is_err());
    assert!(!root(&app, &v21).join("mods/1.21-NeoForge.jar").exists());
    let forced = app.install_game_drop(&item, &bad, true).unwrap();
    assert_eq!(fs::read(&forced).unwrap(), input);
    fs::write(&forced, b"edited").unwrap();
    let fresh = app.review_game_drop(&v21, Kind::Mod, None).unwrap();
    assert!(app.install_game_drop(&item, &fresh, true).is_err());
    assert_eq!(fs::read(&forced).unwrap(), b"edited");
    assert_eq!(fs::read(&path).unwrap(), input);
}

#[test]
fn loader_and_side_and_unknown_versions_are_distinct() {
    let (dir, app) = fixture();
    let game = game(&app, "Forge", "1.20.1", Some("forge"));
    let source = dir.path().join("demo.jar");
    archive(
        &source,
        &[(
            "META-INF/mods.toml",
            r#"modLoader="javafml"
[[mods]]
modId="demo"
[[dependencies.demo]]
modId="minecraft"
versionRange="[1.20,1.21)"
"#,
        )],
    );
    assert_eq!(
        GameResource::read(&source)
            .unwrap()
            .advice(Kind::Mod, &game)
            .compatibility,
        Match
    );
    archive(&source, &[("other", "no declaration")]);
    let unknown = GameResource::read(&source).unwrap();
    assert_eq!(unknown.advice(Kind::Mod, &game).compatibility, Unknown);
    let target = app.review_game_drop(&game, Kind::Mod, None).unwrap();
    assert!(app.install_game_drop(&unknown, &target, false).is_err());
    archive(
        &source,
        &[(
            "fabric.mod.json",
            r#"{"id":"test","environment":"server","depends":{"minecraft":"*"}}"#,
        )],
    );
    let mut client = game.clone();
    client
        .components
        .iter_mut()
        .find(|c| c.id == "forge")
        .unwrap()
        .id = "fabric".into();
    assert_eq!(
        GameResource::read(&source)
            .unwrap()
            .advice(Kind::Mod, &client)
            .compatibility,
        Mismatch
    );
}

#[test]
fn minecraft_matches_but_the_loader_can_be_too_old_or_unreadable() {
    let (dir, app) = fixture();
    let path = dir.path().join("同一版本.jar");
    let mut target = game(&app, "Fabric 旧版", "1.20.1", Some("fabric"));
    let mod_file = |metadata: &str| {
        archive(&path, &[("fabric.mod.json", metadata)]);
        GameResource::read(&path).unwrap()
    };
    let newer = mod_file(
        r#"{"id":"sample","version":"1","depends":{"minecraft":"1.20.x","fabricloader":">=0.17"}}"#,
    );
    let reason = newer.advice(Kind::Mod, &target);
    assert_eq!(reason.compatibility, Mismatch);
    assert!(reason.reason.contains("0.16.10") && reason.reason.contains("0.17"));
    assert!(newer.needs_confirmation(Kind::Mod, &target));
    let checked = app.review_game_drop(&target, Kind::Mod, None).unwrap();
    assert!(app.install_game_drop(&newer, &checked, false).is_err());
    assert!(!root(&app, &target).join("mods/同一版本.jar").exists());
    let invalid = mod_file(
        r#"{"id":"sample","version":"1","depends":{"minecraft":"1.20.x","fabricloader":[null,"*"]}}"#,
    );
    assert_eq!(invalid.advice(Kind::Mod, &target).compatibility, Unknown);
    let missing = mod_file(r#"{"id":"sample","depends":{"minecraft":"1.20.x"}}"#);
    assert_eq!(missing.advice(Kind::Mod, &target).compatibility, Unknown);
    let index = target
        .components
        .iter()
        .position(|c| c.id == "fabric")
        .unwrap();
    target.components[index].version = "0.17.2".into();
    assert_eq!(newer.advice(Kind::Mod, &target).compatibility, Match);
    target.components[index].id = "forge".into();
    archive(
        &path,
        &[(
            "META-INF/mods.toml",
            r#"
        modLoader="javafml"
        [[mods]]
        modId="demo"
        [[dependencies.demo]]
        modId="minecraft"
        versionRange="[1.20.1]"
        [[dependencies.demo]]
        modId="forge"
        versionRange="[47.2,)"
        [[dependencies.demo]]
        modId="forge"
        side="SERVER"
        versionRange="[48,)"
    "#,
        )],
    );
    let forge = GameResource::read(&path).unwrap();
    for (installed, expected) in [
        ("47.1.9", Mismatch),
        ("1.20.1-47.2.0", Match),
        ("未知", Unknown),
    ] {
        target.components[index].version = installed.into();
        assert_eq!(forge.advice(Kind::Mod, &target).compatibility, expected);
    }
}

#[test]
fn direct_texture_and_shader_drops_preserve_the_standard_archives_and_disabled_names() {
    let (dir, app) = fixture();
    let g = game(&app, "漂流", "1.21.1", None);
    let root = root(&app, &g);
    for (name, entries, kind, folder, fit) in [
        (
            "晨光.zip",
            vec![("shaders/composite.fsh", "demo")],
            Kind::Shaders,
            "shaderpacks",
            Unknown,
        ),
        (
            "材质.zip",
            vec![
                (
                    "pack.mcmeta",
                    r#"{"pack":{"pack_format":34,"description":"test"}}"#,
                ),
                ("assets/minecraft/demo", "x"),
            ],
            Kind::ResourcePack,
            "resourcepacks",
            Match,
        ),
    ] {
        let source = dir.path().join(name);
        let bytes = archive(&source, &entries);
        let item = GameResource::read(&source).unwrap();
        assert_eq!(item.kind(), kind);
        assert_eq!(item.advice(kind, &g).compatibility, fit);
        let review = app.review_game_drop(&g, kind, None).unwrap();
        let published = app.install_game_drop(&item, &review, false).unwrap();
        assert_eq!(published, root.join(folder).join(name));
        assert_eq!(fs::read(&published).unwrap(), bytes);
        let off = root.join(folder).join(format!("{name}.disabled"));
        fs::rename(&published, &off).unwrap();
        let current = app.review_game_drop(&g, kind, None).unwrap();
        assert!(app.install_game_drop(&item, &current, true).is_err());
        assert_eq!(fs::read(off).unwrap(), bytes);
        assert!(!published.exists());
        assert_eq!(fs::read(source).unwrap(), bytes);
    }
}

#[test]
fn data_pack_goes_only_to_the_confirmed_physical_save_and_never_follows_replacement() {
    let (dir, app) = fixture();
    let g = game(&app, "漂流", "1.21.1", None);
    let saves = root(&app, &g).join("saves");
    for name in ["A", "B"] {
        fs::create_dir_all(saves.join(name)).unwrap();
        fs::write(saves.join(name).join("level.dat"), name).unwrap();
    }
    let source = dir.path().join("进度.zip");
    let bytes = archive(
        &source,
        &[
            (
                "pack.mcmeta",
                r#"{"pack":{"pack_format":48,"description":"test"}}"#,
            ),
            ("data/demo/function/day.mcfunction", "# no-op"),
        ],
    );
    let item = GameResource::read(&source).unwrap();
    assert_eq!(item.kind(), Kind::DataPack);
    let worlds = app.review_resource_worlds(&g.id).unwrap();
    assert_eq!(worlds.len(), 2);
    assert!(app.review_game_drop(&g, item.kind(), None).is_err());
    let a = app
        .review_game_drop(&g, item.kind(), Some(worlds[0].clone()))
        .unwrap();
    let b = app
        .review_game_drop(&g, item.kind(), Some(worlds[1].clone()))
        .unwrap();
    fs::rename(saves.join("A"), saves.join("kept")).unwrap();
    fs::create_dir(saves.join("A")).unwrap();
    fs::write(saves.join("A/level.dat"), "A").unwrap();
    assert!(app.install_game_drop(&item, &a, true).is_err());
    assert!(!saves.join("A/datapacks/进度.zip").exists());
    assert!(!saves.join("kept/datapacks/进度.zip").exists());
    let done = app.install_game_drop(&item, &b, false).unwrap();
    assert_eq!(done, saves.join("B/datapacks/进度.zip"));
    assert_eq!(fs::read(&done).unwrap(), bytes);
    assert_eq!(fs::read(saves.join("B/level.dat")).unwrap(), b"B");
    assert!(!root(&app, &g).join("resourcepacks/进度.zip").exists());
}

#[test]
fn packed_folder_and_wrapped_zip_recover_without_the_launcher() {
    let (dir, app) = fixture();
    let g = game(&app, "漂流", "1.21.1", None);
    let meta = r#"{"pack":{"pack_format":34,"description":"test"}}"#;
    let folder = dir.path().join("本地材质");
    fs::create_dir_all(folder.join("assets/demo")).unwrap();
    fs::write(folder.join("assets/demo/raw.txt"), "body").unwrap();
    fs::write(folder.join("pack.mcmeta"), meta).unwrap();
    let source = dir.path().join("外层目录.zip");
    archive(
        &source,
        &[
            ("wrapper/pack.mcmeta", meta),
            ("wrapper/assets/demo/raw.txt", "body"),
        ],
    );
    for path in [&source, &folder] {
        let drop = GameResource::read(path).unwrap();
        let target = app.review_game_drop(&g, Kind::ResourcePack, None).unwrap();
        let done = app.install_game_drop(&drop, &target, false).unwrap();
        let mut z = zip::ZipArchive::new(fs::File::open(done).unwrap()).unwrap();
        assert_eq!(z.len(), 2);
        assert_eq!(
            std::io::read_to_string(z.by_name("pack.mcmeta").unwrap()).unwrap(),
            meta
        );
        assert_eq!(
            std::io::read_to_string(z.by_name("assets/demo/raw.txt").unwrap()).unwrap(),
            "body"
        );
    }
    assert_eq!(
        fs::read_to_string(folder.join("assets/demo/raw.txt")).unwrap(),
        "body"
    );
}

#[test]
fn changed_pack_tree_cannot_publish_partial_content() {
    let (dir, app) = fixture();
    let g = game(&app, "Test", "1.20.1", None);
    for wrapped in [false, true] {
        let path = dir
            .path()
            .join(if wrapped { "outer.zip" } else { "folder" });
        let source = |body: &str| {
            let meta = r#"{"pack":{"pack_format":15,"description":"test"}}"#;
            if wrapped {
                archive(
                    &path,
                    &[
                        ("wrapper/pack.mcmeta", meta),
                        ("wrapper/assets/demo/last", body),
                    ],
                );
            } else {
                fs::create_dir_all(path.join("assets/demo")).unwrap();
                fs::write(path.join("pack.mcmeta"), meta).unwrap();
                fs::write(path.join("assets/demo/last"), body).unwrap();
            }
        };
        source("original");
        let pack = GameResource::read(&path).unwrap();
        let target = app.review_game_drop(&g, Kind::ResourcePack, None).unwrap();
        source("modified");
        assert!(app.install_game_drop(&pack, &target, true).is_err());
        let folder = root(&app, &g).join("resourcepacks");
        assert!(!folder.exists() || fs::read_dir(folder).unwrap().next().is_none());
        assert!(path.exists());
    }
}

#[test]
fn compatibility_exceptions_never_transfer_to_changed_sources_targets_or_different_kinds() {
    let (dir, app) = fixture();
    let g = game(&app, "漂流", "1.21.1", None);
    let path = dir.path().join("双用途.zip");
    let write = |s| {
        archive(
            &path,
            &[
                ("pack.mcmeta", r#"{"pack":{"pack_format":15}}"#),
                ("assets/demo/entry", s),
                ("data/demo/entry", "a"),
            ],
        )
    };
    write("before");
    let item = GameResource::read(&path).unwrap();
    assert_eq!(item.kind(), Kind::CombinedPack);
    let target = app.review_game_drop(&g, Kind::ResourcePack, None).unwrap();
    assert!(app.install_game_drop(&item, &target, false).is_err());
    let shader = app.review_game_drop(&g, Kind::Shaders, None).unwrap();
    assert!(app.install_game_drop(&item, &shader, true).is_err());
    write("after!");
    assert!(app.install_game_drop(&item, &target, true).is_err());
    assert!(!root(&app, &g).join("resourcepacks/双用途.zip").exists());
    let mut stale = g.clone();
    stale.components[0].version = "1.20.1".into();
    assert!(app
        .review_game_drop(&stale, Kind::ResourcePack, None)
        .is_err());
}
