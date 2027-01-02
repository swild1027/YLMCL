//! The desktop works from a displayed inventory. All inputs here are local,
//! generated, non-executable descriptors in a new disposable game.
use std::{fs, path::Path, time::Instant};
use ylmcl_app::{
    AppConfig, AppService, ModBatchReport, ModImportPreview, ModReview, ModToggleDecision,
};
use ylmcl_contract::CreateInstanceRequest;

fn fixture() -> (tempfile::TempDir, AppService, String, std::path::PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let app = AppService::new(AppConfig {
        data_dir: Some(temp.path().to_owned()),
        ..Default::default()
    })
    .unwrap();
    let id = app
        .create_instance(CreateInstanceRequest {
            name: "隔离测试".into(),
            version: "1.20.1".into(),
            components: vec![],
            source: None,
            java: None,
            player_name: None,
            memory_mb: None,
        })
        .unwrap()
        .id;
    let mods = app
        .instance_directories(&id)
        .unwrap()
        .writable_dir
        .join("mods");
    fs::create_dir_all(&mods).unwrap();
    (temp, app, id, mods)
}

fn jar(path: &Path, id: &str, requires: Option<&str>) {
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    zip.start_file("fabric.mod.json", options).unwrap();
    let mut deps = serde_json::json!({"minecraft": "*"});
    if let Some(key) = requires {
        deps[key] = "*".into();
    }
    let description = if std::env::var_os("YLMCL_PROFILE_COMPACT_MODS").is_some() {
        format!(
            "Provides a compact in-game map with waypoints, biome names and coordinates ({id})."
        )
    } else {
        "本地测试 Local descriptor".repeat(12)
    };
    serde_json::to_writer(
        &mut zip,
        &serde_json::json!({
            "schemaVersion":1,"id":id,"name":id,"version":"1.0.0",
            "depends":deps,"description":description
        }),
    )
    .unwrap();
    for i in 0..32 {
        zip.start_file(format!("assets/{id}/entry-{i}"), options)
            .unwrap();
    }
    zip.finish().unwrap();
}

fn decide(
    app: &AppService,
    review: &ModReview,
    selected: &[String],
    enabled: bool,
) -> ModBatchReport {
    match app
        .toggle_reviewed_mods(review, selected, enabled, None)
        .unwrap()
    {
        ModToggleDecision::Confirm(warnings) => app
            .toggle_reviewed_mods(review, selected, enabled, Some(&warnings))
            .unwrap()
            .into_report()
            .unwrap(),
        ModToggleDecision::Applied(report, _) => report,
    }
}

#[test]
fn dependent_changes_require_fresh_consent_and_undo_cannot_rename_new_files() {
    let (_tmp, app, id, mods) = fixture();
    jar(&mods.join("api.jar"), "engine", None);
    jar(&mods.join("map.jar"), "map", Some("engine"));
    jar(&mods.join("hud.jar"), "hud", None);
    let (inventory, review) = app.review_mod_inventory(&id).unwrap();
    let pick = |name: &str| {
        inventory
            .listing
            .rows
            .iter()
            .find(|row| row.file_name == name)
            .unwrap()
            .row_id
            .clone()
    };
    let selected = [pick("api.jar")];
    let ModToggleDecision::Confirm(first) = app
        .toggle_reviewed_mods(&review, &selected, false, None)
        .unwrap()
    else {
        panic!("must wait for the player")
    };
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].dependent, "map.jar");
    assert_eq!(first[0].provider, "api.jar");
    assert!(mods.join("api.jar").is_file());
    jar(&mods.join("hud.jar"), "hud", Some("engine"));
    let ModToggleDecision::Confirm(next) = app
        .toggle_reviewed_mods(&review, &selected, false, Some(&first))
        .unwrap()
    else {
        panic!("cannot reuse consent after a new dependency")
    };
    assert_eq!(next.len(), 2);
    assert!(mods.join("api.jar").is_file());
    let ModToggleDecision::Applied(report, Some(undo)) = app
        .toggle_reviewed_mods(&review, &selected, false, Some(&next))
        .unwrap()
    else {
        panic!("confirmed action should be reversible")
    };
    assert_eq!(report.outcomes[0].result.as_ref().unwrap().len(), 2);
    let disabled = mods.join("api.jar.disabled");
    assert!(disabled.is_file());
    fs::rename(&disabled, mods.join("saved")).unwrap();
    fs::write(&disabled, "personal copy").unwrap();
    assert!(decide(&app, &undo, &selected, true).outcomes[0]
        .result
        .is_err());
    assert_eq!(fs::read(&disabled).unwrap(), b"personal copy");
    assert!(!mods.join("api.jar").exists());
}

#[test]
fn a_second_provider_prevents_false_alarm_and_undo_only_covers_actual_changes() {
    let (_tmp, app, id, mods) = fixture();
    jar(&mods.join("api.jar"), "provider", None);
    jar(&mods.join("alt.jar"), "provider", None);
    jar(&mods.join("map.jar"), "map", Some("provider"));
    jar(&mods.join("other.jar.disabled"), "other", None);
    let (inventory, review) = app.review_mod_inventory(&id).unwrap();
    let pick = |name: &str| {
        inventory
            .listing
            .rows
            .iter()
            .find(|r| r.file_name == name)
            .unwrap()
            .row_id
            .clone()
    };
    let selected = [pick("api.jar"), pick("other.jar")];
    let ModToggleDecision::Applied(report, Some(undo)) = app
        .toggle_reviewed_mods(&review, &selected, false, None)
        .unwrap()
    else {
        panic!("the other provider stays enabled")
    };
    assert!(report
        .outcomes
        .iter()
        .all(|r| r.result.as_ref().unwrap().is_empty()));
    let keys: Vec<_> = undo.row_ids().map(str::to_owned).collect();
    assert_eq!(keys, selected[..1]);
    assert!(decide(&app, &undo, &keys, true).outcomes[0].result.is_ok());
    assert!(mods.join("api.jar").is_file());
    assert!(mods.join("other.jar.disabled").is_file());
    let (_, fresh) = app.review_mod_inventory(&id).unwrap();
    let group = [pick("api.jar"), pick("alt.jar"), pick("map.jar")];
    assert!(app
        .toggle_reviewed_mods(&fresh, &group, false, None)
        .unwrap()
        .into_report()
        .is_some());
}

#[test]
fn a_reused_name_is_not_the_old_selection_even_if_size_and_time_match() {
    let (_temp, app, id, mods) = fixture();
    let path = mods.join("a.jar");
    fs::write(&path, b"one").unwrap();
    fs::write(mods.join("b.jar"), b"other").unwrap();
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    let (shown, before) = app.review_mod_inventory(&id).unwrap();
    let rows: Vec<_> = shown
        .listing
        .rows
        .iter()
        .map(|r| r.row_id.clone())
        .collect();
    fs::rename(&path, mods.join("a.original")).unwrap();
    fs::write(&path, b"two").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(time)
        .unwrap();
    let (_, after) = app.review_mod_inventory(&id).unwrap();
    assert!(!before.same_row(&after, &rows[0]));
    assert!(before.same_row(&after, &rows[1]));
    assert!(app.reviewed_mod_location(&before, Some(&rows[0])).is_err());
    assert!(app.reviewed_mod_remove_preview(&before, &rows[0]).is_err());
    assert!(app.reviewed_mod_remove_preview(&after, &rows[0]).is_ok());
    let report = decide(&app, &before, &rows, false);
    assert_eq!(report.outcomes.len(), 2);
    for r in report.outcomes {
        assert_eq!(r.result.is_err(), r.row_id == rows[0]);
    }
    assert_eq!(fs::read(&path).unwrap(), b"two");
    assert_eq!(fs::read(mods.join("a.original")).unwrap(), b"one");
    assert!(!mods.join("a.jar.disabled").exists());
    assert_eq!(fs::read(mods.join("b.jar.disabled")).unwrap(), b"other");
    assert!(decide(&app, &after, &rows[..1], false).outcomes[0]
        .result
        .is_ok());
}

#[test]
fn an_old_review_does_not_follow_a_directory_or_slot_change() {
    let (temp, app, id, mods) = fixture();
    let path = mods.join("item.jar");
    fs::write(&path, "kept").unwrap();
    let (shown, before) = app.review_mod_inventory(&id).unwrap();
    let ids = [shown.listing.rows[0].row_id.clone()];
    fs::rename(&path, mods.join("item.jar.disabled")).unwrap();
    assert!(decide(&app, &before, &ids, false).outcomes[0]
        .result
        .is_err());
    assert!(app.reviewed_mod_remove_preview(&before, &ids[0]).is_err());
    fs::rename(&mods, temp.path().join("previous")).unwrap();
    fs::create_dir(&mods).unwrap();
    fs::write(&path, "kept").unwrap();
    let src = temp.path().join("second.jar");
    fs::write(&src, "incoming").unwrap();
    assert!(app.install_reviewed_local_mod(&before, src, None).is_err());
    assert!(app
        .toggle_reviewed_mods(&before, &ids, false, None)
        .is_err());
    assert!(app.reviewed_mod_location(&before, None).is_err());
    assert_eq!(fs::read(path).unwrap(), b"kept");
    assert!(!mods.join("second.jar").exists());
    assert_eq!(
        fs::read(temp.path().join("previous/item.jar.disabled")).unwrap(),
        b"kept"
    );
}

#[test]
fn a_missing_mods_directory_is_not_an_invitation_to_write_into_a_new_game() {
    let (temp, app, id, mods) = fixture();
    let game = mods.parent().unwrap();
    fs::remove_dir(&mods).unwrap();
    let (_, before) = app.review_mod_inventory(&id).unwrap();
    fs::rename(game, temp.path().join("old-game")).unwrap();
    fs::create_dir(game).unwrap();
    let source = temp.path().join("selected.jar");
    fs::write(&source, b"selected").unwrap();
    assert!(app
        .install_reviewed_local_mod(&before, source.clone(), None)
        .is_err());
    assert!(!mods.exists());
    let (_, fresh) = app.review_mod_inventory(&id).unwrap();
    assert!(app.install_reviewed_local_mod(&fresh, source, None).is_ok());
    assert_eq!(fs::read(mods.join("selected.jar")).unwrap(), b"selected");
}

#[test]
fn resolving_a_double_slot_still_requires_a_new_selection() {
    let (_temp, app, id, mods) = fixture();
    fs::write(mods.join("item.jar"), b"one").unwrap();
    fs::write(mods.join("item.jar.disabled"), b"two").unwrap();
    let (listing, before) = app.review_mod_inventory(&id).unwrap();
    let ids = [listing.listing.rows[0].row_id.clone()];
    fs::rename(mods.join("item.jar.disabled"), mods.join("saved")).unwrap();
    assert!(decide(&app, &before, &ids, false).outcomes[0]
        .result
        .is_err());
    assert_eq!(fs::read(mods.join("item.jar")).unwrap(), b"one");
    assert_eq!(fs::read(mods.join("saved")).unwrap(), b"two");
}

#[test]
fn dropped_input_is_checked_again_and_never_replaces_a_disabled_copy() {
    let (temp, app, id, mods) = fixture();
    let path = temp.path().join("incoming.jar");
    fs::write(&path, b"old").unwrap();
    let preview = ModImportPreview::read(path.clone()).unwrap();
    let (_, review) = app.review_mod_inventory(&id).unwrap();
    fs::write(&path, b"new").unwrap();
    assert!(app
        .install_reviewed_local_mod(&review, path.clone(), Some(&preview))
        .is_err());
    assert_eq!(fs::read_dir(&mods).unwrap().count(), 0);
    let current = ModImportPreview::read(path.clone()).unwrap();
    fs::write(mods.join("incoming.jar.disabled"), b"mine").unwrap();
    assert!(app
        .install_reviewed_local_mod(&review, path.clone(), Some(&current))
        .is_err());
    assert_eq!(
        fs::read(mods.join("incoming.jar.disabled")).unwrap(),
        b"mine"
    );
    assert!(!mods.join("incoming.jar").exists());
    fs::rename(
        mods.join("incoming.jar.disabled"),
        mods.join("mine.jar.disabled"),
    )
    .unwrap();
    let row = app
        .install_reviewed_local_mod(&review, path.clone(), Some(&current))
        .unwrap();
    assert!(row.enabled);
    assert_eq!(fs::read(row.disk_path).unwrap(), b"new");
    assert_eq!(fs::read(path).unwrap(), b"new");
}

#[test]
fn warm_warnings_follow_a_changed_dependent_and_survive_an_unavailable_index() {
    let (temp, app, id, mods) = fixture();
    for i in 0..72 {
        let name = format!("item{i:03}");
        jar(
            &mods.join(format!("{name}.jar")),
            &name,
            (i == 1).then_some("item000"),
        );
    }
    let toggle = |enabled| {
        let (shown, review) = app.review_mod_inventory(&id).unwrap();
        let key = &shown.listing.rows[0].row_id;
        decide(&app, &review, std::slice::from_ref(key), enabled)
            .outcomes
            .remove(0)
            .result
            .unwrap()
    };
    assert_eq!(toggle(false).len(), 1);
    assert!(toggle(true).is_empty());
    let dependent = mods.join("item001.jar");
    let old = fs::metadata(&dependent).unwrap();
    jar(&dependent, "item001", Some("item002"));
    assert_eq!(fs::metadata(&dependent).unwrap().len(), old.len());
    fs::File::options()
        .write(true)
        .open(&dependent)
        .unwrap()
        .set_modified(old.modified().unwrap())
        .unwrap();
    assert!(toggle(false).is_empty());
    assert!(toggle(true).is_empty());
    let _index = ylmcl_storage::jar_index::JarIndex::open(&temp.path().join("cache/jars")).unwrap();
    jar(&dependent, "item001", Some("item000"));
    assert_eq!(toggle(false).len(), 1);
}

#[test]
#[ignore = "local release timing with synthetic JARs and a verified dependency warning"]
fn time_mod_desk() {
    let n: usize = std::env::var("YLMCL_PROFILE_MODS")
        .unwrap_or_else(|_| "480".into())
        .parse()
        .unwrap();
    assert!((4..=2000).contains(&n));
    let (_temp, app, id, mods) = fixture();
    for i in 0..n {
        let name = format!("item{i:04}");
        jar(
            &mods.join(format!("{name}.jar")),
            &name,
            (i == 1).then_some("item0000"),
        );
    }
    let start = Instant::now();
    let (mut shown, mut review) = app.review_mod_inventory(&id).unwrap();
    let opened = start.elapsed().as_micros();
    let selected = [shown.listing.rows[0].row_id.clone()];
    println!("open,{n},{opened}");
    for round in 0..14 {
        for enabled in [false, true] {
            let start = Instant::now();
            let report = decide(&app, &review, &selected, enabled);
            let changed = start.elapsed().as_micros();
            let refreshed = Instant::now();
            (shown, review) = app.review_mod_inventory(&id).unwrap();
            let listed = refreshed.elapsed().as_micros();
            assert_eq!(shown.listing.rows.len(), n);
            assert_eq!(shown.listing.rows[0].enabled, enabled);
            assert_eq!(report.outcomes.len(), 1);
            assert!(report.intent_error.is_none());
            let notes = report.outcomes[0].result.as_ref().unwrap();
            assert_eq!(notes.len(), usize::from(!enabled));
            if !enabled {
                assert!(notes[0].contains("item0001.jar") && notes[0].contains("item0000"));
            }
            println!("toggle,{n},{round},{enabled},{changed},{listed}");
        }
    }
}
