use super::*;
use ylmcl_contract::{CreateInstanceRequest, ImportModpackRequest};
fn fixture() -> (tempfile::TempDir, AppService, String, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let svc = AppService::new(crate::AppConfig {
        data_dir: Some(tmp.path().join("data")),
        ..Default::default()
    })
    .unwrap();
    let id = svc
        .create_instance(CreateInstanceRequest::new("test", "1.20.1"))
        .unwrap()
        .id;
    let root = svc.instance_directories(&id).unwrap().writable_dir;
    for name in [
        "mods/local.jar.disabled",
        "mods/local.jar",
        "config/cfg.txt",
        "config/jei/bookmarks.ini",
        "scripts/player.zs",
        "kubejs/data/example.json",
        "options.txt",
        "screenshots/pic.png",
        "saves/世界/level.dat",
        "saves/世界/session.lock",
        "servers.dat",
        "journeymap/data/test",
        "resourcepacks/r.zip",
        "shaderpacks/s.zip",
        "私有地图/waypoints.dat",
        "config/tokens.json",
        "logs/latest.log",
    ] {
        let p = root.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, name).unwrap();
    }
    (tmp, svc, id, root)
}
#[test]
fn private_exact_selection_restores_into_fresh_directory_only() {
    let (tmp, svc, id, root) = fixture();
    let extra = BTreeSet::from(["私有地图".to_string()]);
    let catalog = svc.export_catalog(&id, &extra).unwrap();
    let mut plan = Plan::new(&catalog, Preset::Private);
    assert!(plan.files.contains("私有地图/waypoints.dat"));
    assert!(!plan.files.contains("saves/世界/session.lock"));
    assert!(!plan.files.contains("config/tokens.json"));
    assert!(plan.files.remove("mods/local.jar"));
    let json = tmp.path().join("方案.json");
    plan.save(&json).unwrap();
    assert_eq!(Plan::load(&json).unwrap(), plan);
    assert!(plan.save(&json).is_err());
    let review = svc.review_export(&catalog, &plan).unwrap();
    let zip = tmp.path().join("private.zip");
    svc.write_reviewed_export(&review, &zip, false).unwrap();
    let restore = Restore::inspect(&zip).unwrap();
    let dest = tmp.path().join("restored");
    restore.extract(&dest).unwrap();
    for name in &plan.files {
        assert_eq!(
            fs::read(dest.join(name)).unwrap(),
            fs::read(root.join(name)).unwrap()
        );
    }
    assert!(!dest.join("mods/local.jar").exists());
    assert!(!dest.join("config/tokens.json").exists());
    assert!(restore.extract(&dest).is_err());
    assert!(svc.write_reviewed_export(&review, &zip, false).is_err());
    fs::write(&zip, b"changed").unwrap();
    assert!(restore.extract(&tmp.path().join("stale")).is_err());
}
#[test]
fn stale_preview_unsafe_extra_and_private_leaks_are_rejected() {
    let (tmp, svc, id, root) = fixture();
    for dir in ["../data", "versions", "logs", ".ylmcl", "accounts"] {
        assert!(svc
            .export_catalog(&id, &BTreeSet::from([dir.to_string()]))
            .is_err());
    }
    let c = svc.export_catalog(&id, &BTreeSet::new()).unwrap();
    let mut p = Plan::new(&c, Preset::Share);
    assert!(p.files.is_empty());
    p.files.insert("servers.dat".into());
    assert!(svc.review_export(&c, &p).is_err());
    p.files = BTreeSet::from(["scripts/player.zs".into()]);
    let review = svc.review_export(&c, &p).unwrap();
    let out = tmp.path().join("out.zip");
    assert!(svc.write_reviewed_export(&review, &out, false).is_err());
    fs::write(
        root.join("scripts/player.zs"),
        vec![0; "scripts/player.zs".len()],
    )
    .unwrap();
    assert!(svc.write_reviewed_export(&review, &out, true).is_err());
    assert!(!out.exists());
    assert!(c.items.iter().any(|i| i.matches("mods/* *.jar !disabled")));
}
#[tokio::test]
async fn prism_roundtrip_and_verified_origins() {
    use crate::addons::{AddonEdit, AddonRequest, LocalAddonSource};
    let (tmp, svc, id, _) = fixture();
    let c = svc.export_catalog(&id, &BTreeSet::new()).unwrap();
    let mut p = Plan::new(&c, Preset::Share);
    p.files = BTreeSet::from([
        "config/cfg.txt".into(),
        "scripts/player.zs".into(),
        "mods/local.jar.disabled".into(),
        "resourcepacks/r.zip".into(),
    ]);
    let review = svc.review_export(&c, &p).unwrap();
    let out = tmp.path().join("prism.zip");
    svc.write_reviewed_export(&review, &out, true).unwrap();
    let instance = svc
        .import_modpack(ImportModpackRequest {
            path: out,
            java: None,
            name: None,
            keep_repair_materials: Some(false),
            update_from: None,
        })
        .await
        .unwrap()
        .instance;
    for name in &p.files {
        assert_eq!(
            fs::read_to_string(instance.game_dir.join(name)).unwrap(),
            *name
        )
    }
    assert!(!instance.game_dir.join("servers.dat").exists());
    let cfg = instance.game_dir.join("config/cfg.txt");
    let first = svc.export_catalog(&instance.id, &BTreeSet::new()).unwrap();
    assert!(Plan::new(&first, Preset::Share)
        .files
        .contains("config/cfg.txt"));
    fs::write(&cfg, "local").unwrap();
    fs::write(instance.game_dir.join("config/not-recorded"), "??").unwrap();
    let local = tmp.path().join("my.txt");
    fs::write(&local, "mine").unwrap();
    let request = AddonRequest {
        edit: AddonEdit::Install {
            name: "my".into(),
            source: LocalAddonSource {
                path: local,
                target: "config/own.txt".into(),
                unpack_zip: false,
            },
        },
        cover: false,
        together: false,
    };
    let token = svc
        .preview_addon(&instance.id, request.clone())
        .await
        .unwrap()
        .token
        .unwrap();
    svc.apply_addon(&instance.id, request, token).await.unwrap();
    let current = svc.export_catalog(&instance.id, &BTreeSet::new()).unwrap();
    for (path, origin) in [
        ("config/cfg.txt", Origin::Modified),
        ("config/not-recorded", Origin::Unknown),
        ("config/own.txt", Origin::Added),
    ] {
        assert_eq!(
            current
                .items
                .iter()
                .find(|i| i.path == path)
                .unwrap()
                .origin,
            origin
        );
    }
}

#[test]
fn old_version_zip_is_recoverable_and_untrusted_plans_cannot_add_protected_roots() {
    let (tmp, app, id, game) = fixture();
    fs::remove_file(game.join("config/tokens.json")).unwrap();
    let target = tmp.path().join("old.zip");
    app.export_version_zip(ylmcl_contract::ExportVersionZipRequest {
        instance_id: id,
        target_path: target.clone(),
        overwrite: false,
    })
    .unwrap();
    let proof = Restore::inspect(&target).unwrap();
    assert!(proof.legacy());
    let dest = tmp.path().join("fresh");
    proof.extract(&dest).unwrap();
    assert_eq!(
        fs::read(dest.join("config/cfg.txt")).unwrap(),
        b"config/cfg.txt"
    );
    let path = tmp.path().join("bad.json");
    for (file, extra) in [
        ("../other", vec![]),
        ("mods/game.jar", vec!["accounts"]),
        ("config/x", vec!["../relative"]),
    ] {
        fs::write(&path,serde_json::to_vec(&json!({"format":"ylmcl-selection/1","plan":{"preset":"private","files":[file],"extra":extra}})).unwrap()).unwrap();
        assert!(Plan::load(&path).is_err());
    }
}
#[test]
fn permissions_do_not_follow_saved_presets_and_world_locks_veto_publication() {
    let (tmp, svc, id, root) = fixture();
    let catalog = svc.export_catalog(&id, &BTreeSet::new()).unwrap();
    let plan = Plan::new(&catalog, Preset::Personal);
    let review = svc.review_export(&catalog, &plan).unwrap();
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(root.join("saves/世界/session.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    let target = tmp.path().join("busy.zip");
    assert!(svc.write_reviewed_export(&review, &target, false).is_err());
    assert!(!target.exists());
    drop(lock);
    svc.write_reviewed_export(&review, &target, false).unwrap();
}

#[test]
fn catalog_selection_and_multiword_filter_agree_with_individual_checks() {
    let mut c = Catalog::default();
    let mut plan = Plan::new(&c, Preset::Custom);
    for n in 0..257 {
        let path = format!("mods/Pack-{n:04}.JAR");
        if n % 3 == 0 {
            plan.files.insert(path.clone());
        }
        c.items.push(Item {
            path,
            group: "Mod",
            section: String::new(),
            size: n,
            origin: Origin::Unknown,
            private: false,
            blocked: None,
            directory: false,
            modified: None,
        });
    }
    plan.files.insert("config/no-longer-here".into());
    plan.files.insert("mods/Pack-0011-old".into());
    plan.files.insert("zzz".into());
    let mut filter = path_filter("MODS/* *.jar !-001");
    for (item, on) in c.selections(&plan) {
        assert_eq!(on, plan.files.contains(&item.path));
        assert_eq!(filter(item), !item.path.contains("-001"));
    }
    c.items[0].path = "模组/Été.Jar".into();
    assert!(c.items[0].matches("  été  *.JAR !-old  "));
    assert!(c.items[0].matches("模组/*"));
    assert!(!c.items[0].matches("!ÉTÉ"));
    assert!(c.items[0].matches(" "));
}

#[test]
fn recheck_compares_every_path_even_if_not_selected_and_detects_renames() {
    let (_tmp, svc, id, root) = fixture();
    let extra = BTreeSet::new();
    let catalog = svc.export_catalog(&id, &extra).unwrap();
    let mut plan = Plan::new(&catalog, Preset::Custom);
    plan.files.insert("config/cfg.txt".into());
    let source = root.join("scripts/player.zs");
    let moved = root.join("scripts/other.zs");
    assert!(svc.review_export(&catalog, &plan).is_ok());
    fs::rename(&source, &moved).unwrap();
    assert!(svc.review_export(&catalog, &plan).is_err());
    fs::rename(&moved, &source).unwrap();
    assert!(svc.review_export(&catalog, &plan).is_ok());
    fs::write(&source, "extra bytes that change its length").unwrap();
    assert!(svc.review_export(&catalog, &plan).is_err());
}
#[test]
fn same_leaf_in_separate_directories_is_independent() {
    let (_tmp, svc, id, root) = fixture();
    let extra = BTreeSet::new();
    for parent in ["one", "two"] {
        let path = root.join("config").join(parent);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("same.cfg"), parent).unwrap();
    }
    let catalog = svc.export_catalog(&id, &extra).unwrap();
    let plan = Plan::new(&catalog, Preset::Private);
    assert!(
        plan.files.contains("config/one/same.cfg") && plan.files.contains("config/two/same.cfg")
    );
    assert!(svc.review_export(&catalog, &plan).is_ok());
}

#[test]
fn a_hard_link_edit_or_parent_swap_cannot_publish_a_stale_export() {
    let (tmp, svc, id, root) = fixture();
    let path = root.join("config/cfg.txt");
    let alias = tmp.path().join("other-name");
    fs::hard_link(&path, &alias).unwrap();
    let catalog = svc.export_catalog(&id, &BTreeSet::new()).unwrap();
    let mut plan = Plan::new(&catalog, Preset::Custom);
    plan.files.insert("config/cfg.txt".into());
    let review = svc.review_export(&catalog, &plan).unwrap();
    let target = tmp.path().join("export.zip");
    let original = fs::read(&path).unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&alias, vec![1u8; original.len()]).unwrap();
    fs::File::options()
        .write(true)
        .open(&alias)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert!(svc.write_reviewed_export(&review, &target, false).is_err());
    assert!(!target.exists());
    fs::write(&alias, b"new length and new data").unwrap();
    assert!(svc.review_export(&catalog, &plan).is_err());
    fs::rename(root.join("config"), root.join("original")).unwrap();
    fs::write(root.join("config"), b"not a directory").unwrap();
    assert!(svc.write_reviewed_export(&review, &target, false).is_err());
    assert!(!target.exists());
    assert_eq!(
        fs::read(root.join("original/cfg.txt")).unwrap(),
        b"new length and new data"
    );
}
