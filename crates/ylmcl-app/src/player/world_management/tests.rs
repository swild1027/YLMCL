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
    let other = tempfile::tempdir().unwrap();
    let new_root = app
        .set_future_storage(crate::storage_center::Area::Instances, Some(other.path()))
        .unwrap();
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
    assert!(result.path.starts_with(new_root));
    assert!(app.instance(&result.instance_id).unwrap().installed);
    let accounts = app.create_offline_account("OtherPlayer").unwrap();
    let other = &accounts.accounts[0];
    let copy = || instances::load(app.require_data_dir().unwrap(), &result.instance_id).unwrap();
    let login = copy().document.settings.login;
    assert!(login.is_none());
    for selected in [Some(other.account_id.as_str()), None] {
        let who = app
            .require_auth()
            .unwrap()
            .launch_identity(selected, login.as_ref())
            .await
            .unwrap();
        let actual = crate::runtime::resolved_player(copy(), who.as_ref());
        let expected = if selected.is_some() {
            (other.player_name.clone(), Some(other.player_uuid.clone()))
        } else {
            (a.identity.name.clone(), Some(a.identity.uuid.clone()))
        };
        assert_eq!(actual, expected);
    }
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
async fn reviews_bind_both_the_label_and_storage_location_before_publishing() {
    let (tmp, app, a, b) = fixture();
    let w = a.game_dir.join("saves/花园");
    let import = app.review_world_import(&b.id, &w).unwrap();
    let copy = app
        .review_world_copy(
            &a.id,
            Some("花园"),
            &b.id,
            Destination::World {
                folder: "不能写入".into(),
                extras: BTreeSet::new(),
            },
        )
        .unwrap();
    assert_eq!(import.saves_directory(), b.game_dir.join("saves"));
    assert_eq!(import.target().id, b.id);
    assert_eq!(copy.source().id, a.id);
    assert_eq!(copy.source_directory(), a.game_dir);
    assert_eq!(copy.target_directory(), b.game_dir);
    assert_eq!(copy.target(), import.target());
    assert!(copy.new_game_root().is_none());
    app.rename_instance(ylmcl_contract::RenameInstanceRequest {
        instance_id: b.id.clone(),
        name: "另一个名称".into(),
    })
    .unwrap();
    assert!(app.import_world(&import, "不能写入").is_err());
    assert!(app.apply_world_copy(&copy, true).await.is_err());
    assert!(!b.game_dir.join("saves/不能写入").exists());

    let preview = app
        .review_world_copy(
            &a.id,
            Some("花园"),
            &b.id,
            Destination::Playable {
                name: "已确认的副本".into(),
                extras: BTreeSet::new(),
            },
        )
        .unwrap();
    let alternate = tmp.path().join("new-location");
    fs::create_dir_all(&alternate).unwrap();
    let new = app
        .set_future_storage(crate::storage_center::Area::Instances, Some(&alternate))
        .unwrap();
    assert_ne!(preview.new_game_root(), Some(new.as_path()));
    let error = app.apply_world_copy(&preview, true).await.unwrap_err();
    assert!(error.message.contains("存储位置"));
    assert_eq!(app.list_instances().unwrap().instances.len(), 2);
    assert_eq!(fs::read(w.join("level.dat")).unwrap(), LEVEL);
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

#[test]
fn vaults_stay_outside_previous_storage_and_survive_instance_removal() {
    use crate::storage_center::Area;
    use ylmcl_contract::{
        CreateInstanceRequest, DeleteLocalVersionRequest, LocalVersionDeletePreviewRequest,
    };
    use ylmcl_history::{create, Store};
    let (tmp, app, source, _) = fixture();
    let root = app
        .set_future_storage(Area::Instances, Some(tmp.path()))
        .unwrap();
    let row = app
        .create_instance(CreateInstanceRequest::new("moved", "1.20.1"))
        .unwrap();
    app.set_future_storage(Area::Instances, None).unwrap();
    let registration = row.game_dir.parent().unwrap();
    assert!(registration.starts_with(root));
    let vault = registration.join("YLMCL-History");
    assert!(app.history_path(&vault, true).is_err());
    assert!(app
        .history_path(&registration.join("YLMCL-Portable"), true)
        .is_err());
    let request = LocalVersionDeletePreviewRequest {
        instance_id: row.id.clone(),
    };
    let preview = app.local_version_delete_preview(&request).unwrap();

    // Simulate a vault created by a previous build after deletion was reviewed.
    let pw = "test-only long passphrase";
    create(&vault, pw).unwrap();
    let store = Store::open(&app.history_path(&vault, false).unwrap(), pw).unwrap();
    app.remember_history_location(&store).unwrap();
    let point = app
        .capture_history(&store, &source.id, "花园", "", None)
        .unwrap()
        .points
        .remove(0);
    drop(store);
    assert!(app
        .delete_local_version_confirmed(DeleteLocalVersionRequest {
            instance_id: row.id.clone(),
            confirmed_path: preview.version_dir,
            confirmation: preview.confirmation,
        })
        .unwrap_err()
        .message
        .contains("备份库"));
    assert!(vault.join("snapshots").is_dir());
    assert!(app.local_version_delete_preview(&request).is_err());
    assert!(app.instance(&row.id).is_ok());
    let parent = app
        .set_future_storage(Area::History, Some(tmp.path()))
        .unwrap();
    let outside = app
        .history_path(&parent.join("YLMCL-History"), true)
        .unwrap();
    fs::rename(&vault, &outside).unwrap();
    let preview = app.local_version_delete_preview(&request).unwrap();
    app.delete_local_version_confirmed(DeleteLocalVersionRequest {
        instance_id: row.id,
        confirmed_path: preview.version_dir,
        confirmation: preview.confirmation,
    })
    .unwrap();
    let store = Store::open(&outside, pw).unwrap();
    let dest = tmp.path().join("independent");
    app.extract_history(&store, &point, &dest).unwrap();
    assert_eq!(fs::read(dest.join("region/r.0.0.mca")).unwrap(), b"old");
}

#[test]
fn history_roundtrip_after_source_removal() {
    use ylmcl_history::{create, Store};
    let (tmp, app, a, b) = fixture();
    let path = app.history_path(&tmp.path().join("history"), true).unwrap();
    let pw = "test-only long passphrase";
    assert!(app.history_path(&a.game_dir.join("history"), true).is_err());
    create(&path, pw).unwrap();
    assert!(Store::open(&path, "wrong").is_err());
    let store = Store::open(&path, pw).unwrap();
    let root = a.game_dir.join("saves/花园");
    assert!(Store::open(&path, pw).is_err());
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(root.join("session.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    assert!(app
        .capture_history(&store, &a.id, "花园", "busy", None)
        .is_err());
    assert!(store.catalog().unwrap().points.is_empty());
    drop(lock);
    fs::create_dir(root.join("empty")).unwrap();
    let source = app
        .world_listing(&a.id)
        .unwrap()
        .0
        .into_iter()
        .find(|w| w.folder == "花园")
        .unwrap();
    let mut stale = source.clone();
    stale.path = b.game_dir.join("saves/花园");
    assert!(app
        .backup_selected_world(&store, &a.id, &stale, "moved", None)
        .is_err());
    let mut changed = source.clone();
    changed.level.as_mut().unwrap().name.push_str(" changed");
    assert!(app
        .backup_selected_world(&store, &a.id, &changed, "replaced", None)
        .is_err());
    assert!(store.catalog().unwrap().points.is_empty());
    let (c, event) = app
        .backup_selected_world(&store, &a.id, &source, "before", None)
        .unwrap();
    let first = c
        .points
        .into_iter()
        .find(|p| p.record.event == event)
        .unwrap();
    fs::write(root.join("region/r.0.0.mca"), "new").unwrap();
    let list = app
        .capture_history(&store, &a.id, "花园", "after", Some(&first))
        .unwrap();
    assert_eq!(list.points.len(), 2);
    assert_eq!(
        list.points[0].record.origin.copy_id,
        first.record.origin.copy_id
    );
    let branch = app
        .capture_history(&store, &b.id, "花园", "branch", Some(&first))
        .unwrap()
        .points
        .remove(0);
    assert_eq!(branch.record.origin.world_id, first.record.origin.world_id);
    assert_ne!(branch.record.origin.copy_id, first.record.origin.copy_id);
    let catalog = store.catalog().unwrap();
    let count = |scope: ylmcl_history::Scope| {
        catalog
            .points
            .iter()
            .filter(|p| scope.includes(&first.record, &p.record))
            .count()
    };
    assert_eq!(count(ylmcl_history::Scope::World), 3);
    assert_eq!(count(ylmcl_history::Scope::Copy), 2);
    let mut rejected = branch.record.clone();
    rejected.event = ylmcl_history::uid().unwrap();
    assert!(store
        .capture(&b.game_dir.join("saves/花园"), rejected, || Err(
            "late conflict".into()
        ))
        .is_err());
    assert_eq!(store.catalog().unwrap().points.len(), 3);
    let copy = tmp.path().join("portable");
    let second = "separate test passphrase";
    store.export(&copy, second).unwrap();
    drop(store);
    fs::rename(&path, tmp.path().join("offline")).unwrap();
    fs::rename(a.game_dir.parent().unwrap(), tmp.path().join("removed")).unwrap();
    assert!(Store::open(&copy, pw).is_err());
    let blank = AppService::new(crate::AppConfig::default()).unwrap();
    let independent = blank.history_path(&copy, false).unwrap();
    let (other, browsed) = Store::browse(&independent, second).unwrap();
    assert_eq!(browsed.points.len(), 3);
    let point = other
        .catalog()
        .unwrap()
        .points
        .into_iter()
        .find(|p| p.record.event == first.record.event)
        .unwrap();
    let dest = tmp.path().join("restored");
    blank.extract_history(&other, &point, &dest).unwrap();
    assert_eq!(fs::read(dest.join("region/r.0.0.mca")).unwrap(), b"old");
    assert!(app.extract_history(&other, &point, &dest).is_err());
    let restored = app
        .recover_history(&other, &point, &b.id, "fresh", false)
        .unwrap();
    assert_eq!(
        ylmcl_history::inventory(&restored.path).unwrap().0,
        point.record.digest
    );
    assert!(app
        .recover_history(&other, &point, &b.id, "fresh", false)
        .is_err());
    let review = app.review_recovery_target(&b.id, false).unwrap();
    assert_eq!(review.destination(), b.game_dir.join("saves"));
    assert_eq!(
        review.preview_path("海岸").unwrap(),
        b.game_dir.join("saves/海岸")
    );
    for invalid in ["", "..", "../bad", "folder/child", ".hidden", r"C:\saves"] {
        assert!(review.preview_path(invalid).is_err(), "{invalid}");
    }
    app.rename_instance(ylmcl_contract::RenameInstanceRequest {
        instance_id: b.id.clone(),
        name: "renamed game".to_owned(),
    })
    .unwrap();
    assert!(app
        .restore_reviewed_world(&other, &point, &review, "stale")
        .is_err());
    assert!(!b.game_dir.join("saves/stale").exists());
    assert!(dest.join("level.dat").exists());
    let game = app
        .recover_history(&other, &point, &b.id, "history", true)
        .unwrap();
    assert!(app.instance(&game.instance_id).unwrap().installed);
    assert_eq!(
        ylmcl_history::inventory(&game.path.join("saves/花园"))
            .unwrap()
            .0,
        point.record.digest
    );
    assert!(dest.join("empty").is_dir());
    drop(other);
    fs::rename(copy.join("data"), tmp.path().join("missing-packs")).unwrap();
    let broken = Store::open(&copy, second).unwrap();
    let absent = tmp.path().join("unpublished");
    assert!(app.extract_history(&broken, &point, &absent).is_err());
    assert!(!absent.exists());
    assert!(broken.export(&absent, pw).is_err());
    assert!(!absent.exists());
    assert_eq!(fs::read(dest.join("region/r.0.0.mca")).unwrap(), b"old");
}

#[test]
#[ignore = "Requires explicit isolated input directories and a new output directory"]
fn history_storage_witness() {
    use ylmcl_history::{create, Store};
    let out = PathBuf::from(std::env::var_os("YLMCL_HISTORY_OUTPUT").unwrap());
    fs::create_dir(&out).unwrap();
    let password = std::env::var("RESTIC_PASSWORD").unwrap();
    let vault = out.join("repository");
    create(&vault, &password).unwrap();
    let repo = Store::open(&vault, &password).unwrap();
    let (_temp, app, row, _) = fixture();
    let mut prior = None;
    for (i, var) in ["YLMCL_FIRST_WORLD", "YLMCL_NEXT_WORLD"].iter().enumerate() {
        let input = PathBuf::from(std::env::var_os(var).unwrap());
        let path = row.game_dir.join("saves/sample");
        let mut facts = BTreeMap::new();
        tree(&input, Some(&path), Path::new("world"), &mut facts).unwrap();
        let start = std::time::Instant::now();
        let c = app
            .capture_history(&repo, &row.id, "sample", var, prior.as_ref())
            .unwrap();
        let p = &c.points[0];
        println!(
            "generation={i} logical={} packed={} total={} elapsed_ms={}",
            p.record.logical,
            p.packed,
            c.bytes,
            start.elapsed().as_millis()
        );
        assert_eq!(p.record.digest, ylmcl_history::inventory(&input).unwrap().0);
        prior = Some(p.clone());
        tree(
            &path,
            Some(&out.join(format!("source{i}"))),
            Path::new("world"),
            &mut BTreeMap::new(),
        )
        .unwrap();
        fs::rename(&path, row.game_dir.join(format!("done{i}"))).unwrap();
    }
    repo.check().unwrap();
    repo.export(&out.join("portable"), &password).unwrap();
}

#[test]
fn received_world_retains_sidecars_without_injecting_them_into_playable_copy() {
    use ylmcl_history::{create, external::Reference, Store};
    let (tmp, app, _, b) = fixture();
    let original = tmp.path().join("backup");
    fs::create_dir_all(original.join("world")).unwrap();
    fs::write(original.join("world/level.dat"), LEVEL).unwrap();
    fs::create_dir_all(original.join("world/region/empty")).unwrap();
    fs::create_dir_all(original.join("world-extra")).unwrap();
    fs::write(original.join("world-extra/notes"), "other").unwrap();
    fs::write(original.join("sidecar.txt"), b"outside").unwrap();
    let pw = "isolated test password";
    let vault = tmp.path().join("history");
    create(&vault, pw).unwrap();
    let store = Store::open(&vault, pw).unwrap();
    let verified = Reference::archive(&original).unwrap().inspect("").unwrap();
    let point = store.ingest(&verified, None).unwrap().points.remove(0);
    fs::rename(&original, tmp.path().join("removed")).unwrap();
    let dest = tmp.path().join("exported");
    app.extract_history(&store, &point, &dest).unwrap();
    assert_eq!(fs::read(dest.join("sidecar.txt")).unwrap(), b"outside");
    let saved = app
        .recover_history(&store, &point, &b.id, "received", false)
        .unwrap();
    assert_eq!(fs::read(saved.path.join("level.dat")).unwrap(), LEVEL);
    assert!(saved.path.join("region/empty").is_dir());
    assert!(!saved.path.join("world-extra").exists());
    assert!(store.restore_archive_world(&point, &saved.path).is_err());
    let mut wrong = point.clone();
    wrong.record.logical += 1;
    assert!(app
        .recover_history(&store, &wrong, &b.id, "invalid", false)
        .is_err());
    assert!(!b.game_dir.join("saves/invalid").exists());
    let game = app
        .recover_history(&store, &point, &b.id, "received copy", true)
        .unwrap();
    assert_eq!(
        fs::read(game.path.join("saves/world/level.dat")).unwrap(),
        LEVEL
    );
    assert!(!game.path.parent().unwrap().join("archive").exists());
    assert!(!game.path.join("saves/sidecar.txt").exists());
    fs::write(game.path.join("saves/world/level.dat"), b"changed").unwrap();
    assert_eq!(fs::read(saved.path.join("level.dat")).unwrap(), LEVEL);
    assert_eq!(fs::read(dest.join("world/level.dat")).unwrap(), LEVEL);
}

#[test]
fn selected_world_art_is_local_bounded_and_optional() {
    let (_t, app, a, b) = fixture();
    let dir = a.game_dir.join("saves/花园");
    let icon = dir.join("icon.png");
    let before = fs::read(dir.join("level.dat")).unwrap();
    assert!(app.world_icon_png(&a.id, "花园").is_none());
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, 64, 64);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[85; 64 * 64 * 3]).unwrap();
    }
    fs::write(&icon, &png).unwrap();
    assert_eq!(app.world_icon_png(&a.id, "花园"), Some(png.clone()));
    assert!(app.world_icon_png(&b.id, "花园").is_none());
    assert!(app.world_icon_png(&a.id, "../花园").is_none());
    png[16..20].copy_from_slice(&8192u32.to_be_bytes());
    assert!(fs::write(&icon, png).is_ok());
    assert!(app.world_icon_png(&a.id, "花园").is_none());
    fs::write(icon, vec![0u8; 256 * 1024 + 1]).unwrap();
    assert!(app.world_icon_png(&a.id, "花园").is_none());
    assert_eq!(fs::read(dir.join("level.dat")).unwrap(), before);
    assert_eq!(app.world_listing(&a.id).unwrap().0.len(), 1);
}

#[cfg(windows)]
#[test]
fn a_brief_windows_reader_can_release_the_staged_world_without_overwriting_a_rival() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    let temp = tempfile::tempdir().unwrap();
    for rival in [false, true] {
        let from = temp.path().join("unpublished");
        let dest = temp.path().join("restored");
        fs::create_dir(&from).unwrap();
        fs::write(from.join("level.dat"), b"backup").unwrap();
        let guard = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(&from)
            .unwrap();
        assert!(rename_noclobber_blocking(&from, &dest).is_err());
        let next = dest.clone();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(35));
            if rival {
                fs::create_dir(&next).unwrap();
                fs::write(next.join("level.dat"), b"player").unwrap();
            }
            drop(guard);
        });
        let result = publish_directory(&from, &dest);
        reader.join().unwrap();
        if rival {
            assert!(result.is_err());
            assert_eq!(fs::read(from.join("level.dat")).unwrap(), b"backup");
            assert_eq!(fs::read(dest.join("level.dat")).unwrap(), b"player");
        } else {
            result.unwrap();
            assert_eq!(fs::read(dest.join("level.dat")).unwrap(), b"backup");
            fs::remove_dir_all(dest).unwrap();
        }
    }
}
