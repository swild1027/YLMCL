use super::*;
#[tokio::test]
#[ignore = "Requires a dedicated local 5C-1 QA profile with isolated game runtimes"]
async fn prepare_playable_world_witness() {
    let profile = PathBuf::from(std::env::var_os("YLMCL_PLAYABLE_QA").unwrap());
    assert!(profile.join("isolated-qa").is_file());
    let svc = AppService::new(crate::AppConfig {
        data_dir: Some(profile.clone()),
        ..Default::default()
    })
    .unwrap();
    let list = svc.list_instances().unwrap().instances;
    let get = |name: &str| list.iter().find(|i| i.name == name).unwrap();
    for (source, base, label) in [
        ("GTNH 2.9.0", "GTNH 2.9.2", "pack"),
        ("M1-20261101", "M1-20261101", "vanilla"),
    ] {
        if std::env::var("YLMCL_QA_CASE").is_ok_and(|s| s != label) {
            continue;
        }
        let a = get(source);
        let b = get(base);
        let w = svc.worlds(&a.id).unwrap().remove(0);
        println!("{label} level {:?}", w.level);
        let before = world_stamp(&w.path).unwrap();
        let review = svc
            .review_world_copy(
                &a.id,
                Some(&w.folder),
                &b.id,
                Destination::Playable {
                    name: format!("5C {label}"),
                    extras: BTreeSet::new(),
                },
            )
            .unwrap();
        if a.id != b.id {
            assert!(svc.apply_world_copy(&review, false).await.is_err())
        }
        let copy = svc.apply_world_copy(&review, true).await.unwrap();
        assert_eq!(svc.worlds(&copy.instance_id).unwrap().len(), 1);
        assert!(svc.instance(&copy.instance_id).unwrap().installed);
        let dest = copy.path.join("saves").join(&w.folder);
        assert_eq!(before, world_stamp(&dest).unwrap());
        assert_eq!(before, world_stamp(&w.path).unwrap());
        println!("{label} {} {} {before}", copy.instance_id, review.files());
        fs::write(profile.join(format!("{label}.json")),serde_json::to_vec_pretty(&serde_json::json!({"id":copy.instance_id,"original":w.path,"destination":dest,"sha256":before,"files":review.files()})).unwrap()).unwrap();
    }
}

// Gzip-compressed NBT { Data: { LevelName: "Demo", DataVersion: 3465 } }.
const LEVEL: &[u8] = &[
    31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 227, 98, 96, 224, 98, 96, 113, 73, 44, 73, 228, 96, 224,
    244, 73, 45, 75, 205, 241, 75, 204, 77, 5, 138, 164, 230, 230, 51, 51, 112, 131, 36, 194, 82,
    139, 138, 51, 243, 243, 24, 24, 120, 59, 25, 24, 0, 27, 218, 114, 145, 48, 0, 0, 0,
];
fn fixture() -> (
    tempfile::TempDir,
    AppService,
    ylmcl_contract::InstanceSummary,
    ylmcl_contract::InstanceSummary,
) {
    let t = tempfile::tempdir().unwrap();
    let app = AppService::new(crate::AppConfig {
        data_dir: Some(t.path().join("profile")),
        ..Default::default()
    })
    .unwrap();
    let create = |name: &str| {
        let row = app
            .create_instance(ylmcl_contract::CreateInstanceRequest::new(name, "1.20.1"))
            .unwrap();
        let version = row.game_dir.join("versions/1.20.1");
        fs::create_dir_all(&version).unwrap();
        fs::write(
            version.join("1.20.1.json"),
            br#"{"id":"1.20.1","type":"release","mainClass":"demo"}"#,
        )
        .unwrap();
        fs::write(version.join("1.20.1.jar"), name).unwrap();
        let world = row.game_dir.join("saves/花园");
        fs::create_dir_all(world.join("region")).unwrap();
        fs::write(world.join("level.dat"), LEVEL).unwrap();
        fs::write(world.join("region/r.0.0.mca"), name).unwrap();
        fs::write(world.join("session.lock"), "lock").unwrap();
        fs::create_dir_all(row.game_dir.join("mods")).unwrap();
        fs::write(row.game_dir.join("mods/m.jar"), name).unwrap();
        fs::write(row.game_dir.join("options.txt"), name).unwrap();
        fs::write(row.game_dir.join("servers.dat"), name).unwrap();
        row
    };
    let a = create("old");
    let b = create("next");
    (t, app, a, b)
}
#[tokio::test]
async fn persistent_candidate_is_independent_selected_and_launchable() {
    let (_t, app, a, b) = fixture();
    let rows = app.worlds(&a.id).unwrap();
    assert_eq!(rows[0].level.as_ref().unwrap().name, "Demo");
    let dest = Destination::Playable {
        name: "长期测试".into(),
        extras: BTreeSet::from(["options.txt".into()]),
    };
    let p = app
        .review_world_copy(&a.id, Some("花园"), &b.id, dest)
        .unwrap();
    assert!(app.apply_world_copy(&p, false).await.is_err());
    let result = app.apply_world_copy(&p, true).await.unwrap();
    assert!(app.instance(&result.instance_id).unwrap().installed);
    assert!(!result.path.parent().unwrap().join("trial.json").exists());
    for (name, v) in [
        ("options.txt", "old"),
        ("mods/m.jar", "next"),
        ("saves/花园/region/r.0.0.mca", "old"),
        ("versions/1.20.1/1.20.1.jar", "next"),
    ] {
        let path = result.path.join(name);
        assert_eq!(fs::read_to_string(&path).unwrap(), v);
        fs::write(path, "changed").unwrap();
        assert_eq!(fs::read_to_string(a.game_dir.join(name)).unwrap(), "old");
        assert_eq!(fs::read_to_string(b.game_dir.join(name)).unwrap(), "next");
    }
    assert!(!result.path.join("servers.dat").exists());
    assert!(!result.path.join("saves/花园/session.lock").exists());
    let p = app
        .review_world_copy(
            &a.id,
            None,
            &a.id,
            Destination::Playable {
                name: "纯环境".into(),
                extras: BTreeSet::new(),
            },
        )
        .unwrap();
    assert!(!app
        .apply_world_copy(&p, false)
        .await
        .unwrap()
        .path
        .join("saves")
        .exists());
}
#[tokio::test]
async fn world_copy_rechecks_activity_changes_and_conflicts() {
    let (_t, app, a, b) = fixture();
    let preview = || {
        app.review_world_copy(
            &a.id,
            Some("花园"),
            &b.id,
            Destination::World {
                extras: BTreeSet::new(),
                folder: "副本".into(),
            },
        )
    };
    let plan = preview().unwrap();
    let w = a.game_dir.join("saves/花园");
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(w.join("session.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    assert!(app.apply_world_copy(&plan, true).await.is_err());
    drop(lock);
    let guard = app
        .stopped(&instances::load(app.require_data_dir().unwrap(), &b.id).unwrap())
        .unwrap();
    assert!(app.apply_world_copy(&plan, true).await.is_err());
    drop(guard);
    fs::write(w.join("more.dat"), "new").unwrap();
    assert!(app.apply_world_copy(&plan, true).await.is_err());
    assert!(!b.game_dir.join("saves/副本").exists());
    let ready = preview().unwrap();
    let copied = app.apply_world_copy(&ready, true).await.unwrap();
    assert_eq!(world_stamp(&w).unwrap(), world_stamp(&copied.path).unwrap());
    assert!(app.apply_world_copy(&ready, true).await.is_err());
    assert!(app
        .review_world_copy(
            &a.id,
            Some("花园"),
            &a.id,
            Destination::World {
                extras: BTreeSet::new(),
                folder: "../out".into()
            }
        )
        .is_err());
}
#[tokio::test]
async fn world_zip_and_directory_restore_keep_edited_original() {
    let (tmp, app, a, b) = fixture();
    let review = app.review_world_export(&a.id, "花园").unwrap();
    let zip = tmp.path().join("demo.zip");
    app.write_reviewed_export(&review, &zip, false).unwrap();
    let w = a.game_dir.join("saves/花园");
    for (source, name) in [(&zip, "from-zip"), (&w, "from-folder")] {
        let incoming = app.review_world_import(&b.id, source).unwrap();
        let copied = app.import_world(&incoming, name).unwrap();
        assert_eq!(world_stamp(&copied.path).unwrap(), world_stamp(&w).unwrap());
        assert!(!copied.path.join("session.lock").exists());
        assert!(app.import_world(&incoming, name).is_err());
    }
    let original = app.review_world_import(&b.id, &w).unwrap();
    fs::write(w.join("level.dat"), "bad").unwrap();
    assert!(app.import_world(&original, "stale").is_err());
    assert!(app.worlds(&a.id).unwrap()[0].level.is_err());
    assert!(app.review_world_import(&b.id, &w).is_err());
    assert_eq!(fs::read(w.join("level.dat")).unwrap(), b"bad");
}

#[tokio::test]
async fn transfer_companions_together_without_clobbering() {
    let (_t, app, a, b) = fixture();
    let make = || {
        app.review_world_copy(
            &a.id,
            Some("花园"),
            &b.id,
            Destination::World {
                folder: "试玩".into(),
                extras: BTreeSet::from(["options.txt".into()]),
            },
        )
    };
    assert!(make().is_err());
    let options = b.game_dir.join("options.txt");
    fs::rename(&options, b.game_dir.join("prior.txt")).unwrap();
    let p = make().unwrap();
    fs::write(&options, "independent edit").unwrap();
    assert!(app.apply_world_copy(&p, true).await.is_err());
    assert_eq!(fs::read_to_string(&options).unwrap(), "independent edit");
    assert!(!b.game_dir.join("saves/试玩").exists());
    fs::rename(&options, b.game_dir.join("edit.txt")).unwrap();
    let result = app.apply_world_copy(&make().unwrap(), true).await.unwrap();
    assert_eq!(fs::read_to_string(&options).unwrap(), "old");
    fs::write(&options, "new settings").unwrap();
    assert_eq!(
        fs::read_to_string(a.game_dir.join("options.txt")).unwrap(),
        "old"
    );
    assert_eq!(
        world_stamp(&result.path).unwrap(),
        world_stamp(&a.game_dir.join("saves/花园")).unwrap()
    );
    assert!(!result.path.join("session.lock").exists());
}

#[test]
fn world_zip_refuses_unreviewed_files_and_ambiguous_archives() {
    use std::io::Write;
    let (tmp, app, a, b) = fixture();
    let plan = app.review_world_export(&a.id, "花园").unwrap();
    let target = tmp.path().join("world.zip");
    fs::write(a.game_dir.join("saves/花园/new.dat"), "added").unwrap();
    assert!(app.write_reviewed_export(&plan, &target, false).is_err());
    assert!(!target.exists());
    for names in [
        vec!["a/level.dat", "b/level.dat"],
        vec!["../bad/level.dat"],
        vec!["level.dat", "region/../x"],
    ] {
        let mut zip = zip::ZipWriter::new(fs::File::create(&target).unwrap());
        for name in names {
            zip.start_file(
                name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(LEVEL).unwrap();
        }
        zip.finish().unwrap();
        assert!(app.review_world_import(&b.id, &target).is_err());
    }
}
