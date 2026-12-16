//! End-to-end coverage at the real instance, add-on and sharing seam.
#![cfg(windows)]

use std::{fs, io::Write, path::Path};
use ylmcl_app::{
    addons::{AddonEdit, AddonRequest, LocalAddonSource},
    AppConfig, AppService, SharingAction,
};
use ylmcl_contract::{ImportModpackRequest, InstallLocalModRequest};
use ylmcl_storage::deployment::CheckedFile;

fn archive(path: &Path) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("modrinth.index.json", options).unwrap();
    zip.write_all(br#"{"formatVersion":1,"game":"minecraft","versionId":"sharing","name":"Sharing fixture","dependencies":{"minecraft":"1.20.1","fabric-loader":"0.16.9"},"files":[]}"#).unwrap();
    for i in 0..20 {
        zip.start_file(format!("overrides/mods/{i:02}.jar"), options)
            .unwrap();
        zip.write_all(&[i; 8192]).unwrap();
    }
    zip.finish().unwrap();
}

#[tokio::test]
async fn shared_addon_replacement_batch_exit_and_player_override_do_not_touch_the_peer() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let app = AppService::new(AppConfig {
        data_dir: Some(data.clone()),
        ..Default::default()
    })
    .unwrap();
    let pack = temp.path().join("pack.mrpack");
    archive(&pack);
    let import = |name: &str| ImportModpackRequest {
        path: pack.clone(),
        name: Some(name.to_owned()),
        java: None,
        keep_repair_materials: Some(false),
        update_from: None,
    };
    let a = app
        .import_modpack(import("Sharing A"))
        .await
        .unwrap()
        .instance;
    let b = app
        .import_modpack(import("Sharing B"))
        .await
        .unwrap()
        .instance;
    let c = app
        .import_modpack(import("Sharing C"))
        .await
        .unwrap()
        .instance;
    let state = |path: &Path| CheckedFile::open(path).unwrap().state().unwrap();
    let path = |root: &Path, i: u8| root.join(format!("mods/{i:02}.jar"));
    let enable = || SharingAction::Deploy {
        left: a.id.clone(),
        right: b.id.clone(),
        archive: None,
    };
    let leave = || SharingAction::Leave {
        instance: a.id.clone(),
    };
    app.managed_sharing(SharingAction::Enable).await.unwrap();
    assert_eq!(app.managed_sharing(enable()).await.unwrap().projected, 40);
    let a0 = path(&a.game_dir, 0);
    let b0 = path(&b.game_dir, 0);
    let before = state(&b0);
    assert_eq!(state(&a0).id, before.id);

    // A toggle renames the one directory entry and does not change shared bytes.
    let original = state(&path(&b.game_dir, 3));
    let listed = app
        .list_local_mods(ylmcl_contract::ListLocalModsRequest {
            instance_id: a.id.clone(),
        })
        .unwrap();
    let entry = listed
        .rows
        .iter()
        .find(|r| r.file_name == "03.jar")
        .unwrap();
    let toggle = |row_id, enabled| {
        app.set_local_mod_enabled(ylmcl_contract::SetLocalModEnabledRequest {
            instance_id: a.id.clone(),
            row_id,
            enabled,
        })
        .unwrap()
    };
    let disabled = toggle(entry.row_id.clone(), false);
    assert_eq!(
        state(&a.game_dir.join("mods/03.jar.disabled")).id,
        original.id
    );
    assert_eq!(state(&path(&b.game_dir, 3)).id, original.id);
    assert!(!b.game_dir.join("mods/03.jar.disabled").exists());
    assert!(toggle(disabled.row_id, true).enabled);
    assert_eq!(state(&path(&a.game_dir, 3)).id, original.id);

    let user = temp.path().join("override.jar");
    fs::write(&user, b"player-approved replacement").unwrap();
    let install = AddonRequest {
        cover: true,
        together: false,
        edit: AddonEdit::Install {
            name: "Local patch".into(),
            source: LocalAddonSource {
                path: user,
                target: "mods/00.jar".into(),
                unpack_zip: false,
            },
        },
    };
    let plan = app.preview_addon(&a.id, install.clone()).await.unwrap();
    let layers = app
        .apply_addon(&a.id, install, plan.token.unwrap())
        .await
        .unwrap();
    assert_eq!(fs::read(&a0).unwrap(), b"player-approved replacement");
    assert_eq!(state(&a0).links, 1);
    assert_eq!(state(&b0).id, before.id);
    assert_eq!(fs::read(&b0).unwrap(), vec![0; 8192]);

    let remove = AddonRequest {
        cover: false,
        together: false,
        edit: AddonEdit::Remove { id: layers[0].id },
    };
    let plan = app.preview_addon(&a.id, remove.clone()).await.unwrap();
    app.apply_addon(&a.id, remove, plan.token.unwrap())
        .await
        .unwrap();
    assert_eq!(state(&a0).links, 1);
    assert_eq!(fs::read(&a0).unwrap(), fs::read(&b0).unwrap());

    // Explicit local replacement with equal bytes still publishes a new
    // independent directory entry and must stay detached on re-projection.
    let own = temp.path().join("01.jar");
    fs::write(&own, vec![1; 8192]).unwrap();
    let a1 = path(&a.game_dir, 1);
    let b1 = path(&b.game_dir, 1);
    app.install_local_mod(InstallLocalModRequest {
        instance_id: a.id.clone(),
        path: own,
        overwrite: true,
    })
    .unwrap();
    assert_ne!(state(&a1).id, state(&b1).id);
    assert_eq!(app.managed_sharing(enable()).await.unwrap().projected, 1);
    assert_ne!(state(&a1).id, state(&b1).id);

    let full = app.sharing_overview(&a.id).await.unwrap().report;
    assert_eq!(full.instances[&a.id].remaining, 19);
    assert_eq!(full.instances[&a.id].next_batch_peak_bytes, 15 * 8192 * 2);
    let first = app.managed_sharing(leave()).await.unwrap();
    assert_eq!(first.detached, 15);
    assert_eq!(first.instances[&a.id].remaining, 4);
    assert!(!first.instances[&a.id].enabled);
    assert!(a.game_dir.join(".ylmcl/managed-sharing.json").is_file());

    // Reopen the service to show this is a durable pause, not an in-memory queue.
    drop(app);
    let reopened = AppService::new(AppConfig {
        data_dir: Some(data),
        ..Default::default()
    })
    .unwrap();
    let second = reopened.managed_sharing(leave()).await.unwrap();
    assert_eq!(second.detached, 4);
    assert_eq!(second.instances[&a.id].pending_paths, 0);
    assert_eq!(second.instances[&b.id].remaining, 20);
    assert!(!a.game_dir.join(".ylmcl/managed-sharing.json").exists());

    // Independent repair is also a persistent choice in an enrolled instance.
    let fixed = reopened
        .managed_sharing(SharingAction::Repair {
            instance: b.id.clone(),
            file: "mods/02.jar".into(),
            archive: Some(pack),
            keep_changed: false,
        })
        .await
        .unwrap();
    assert_eq!(fixed.instances[&b.id].opted_out, 1);
    assert_eq!(state(&path(&b.game_dir, 2)).links, 1);
    let preview = reopened.preview_sharing(&b.id, &c.id).await.unwrap();
    assert_eq!(preview.candidates, 19, "repair cannot rejoin implicitly");
}

#[tokio::test]
async fn unavailable_sharing_records_preserve_both_aliases_and_allow_independent_migration() {
    use std::io::Read;
    use ylmcl_app::SharingState;

    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let app = AppService::new(AppConfig {
        data_dir: Some(data.clone()),
        ..Default::default()
    })
    .unwrap();
    let pack = temp.path().join("pack.mrpack");
    archive(&pack);
    let import = |name: &str| ImportModpackRequest {
        path: pack.clone(),
        name: Some(name.to_owned()),
        java: None,
        keep_repair_materials: Some(false),
        update_from: None,
    };
    let a = app
        .import_modpack(import("Sharing A"))
        .await
        .unwrap()
        .instance;
    let b = app
        .import_modpack(import("Sharing B"))
        .await
        .unwrap()
        .instance;
    app.managed_sharing(SharingAction::Enable).await.unwrap();
    app.managed_sharing(SharingAction::Deploy {
        left: a.id.clone(),
        right: b.id.clone(),
        archive: None,
    })
    .await
    .unwrap();
    let pool = data.join("managed-sharing/ledger.json");
    let original = fs::read(&pool).unwrap();
    let mut incomplete: serde_json::Value = serde_json::from_slice(&original).unwrap();
    incomplete["instances"]
        .as_object_mut()
        .unwrap()
        .remove(&a.id);
    let mark = a.game_dir.join(".ylmcl/managed-sharing.json");
    let left = a.game_dir.join("mods/00.jar");
    let peer = b.game_dir.join("mods/00.jar");
    let state = |path: &Path| CheckedFile::open(path).unwrap().state().unwrap();
    let identity = state(&peer).id;
    let bytes = fs::read(&peer).unwrap();
    assert_eq!(state(&left).id, identity);
    assert_eq!(
        app.sharing_overview(&a.id).await.unwrap().state,
        SharingState::Enrolled
    );

    for (label, ledger) in [
        ("missing", None),
        ("invalid", Some(b"not a sharing ledger".to_vec())),
        (
            "missing-row",
            Some(serde_json::to_vec(&incomplete).unwrap()),
        ),
    ] {
        fs::remove_file(&pool).unwrap();
        if let Some(ledger) = &ledger {
            fs::write(&pool, ledger).unwrap();
        }
        assert!(matches!(
            app.sharing_overview(&a.id).await.unwrap().state,
            SharingState::Unverified(_)
        ));
        assert!(app
            .managed_sharing(SharingAction::Leave {
                instance: a.id.clone(),
            })
            .await
            .is_err());
        assert!(app.managed_sharing(SharingAction::Status).await.is_err());
        assert!(app.preview_sharing(&a.id, &b.id).await.is_err());
        if ledger.is_none() {
            assert!(app.managed_sharing(SharingAction::Enable).await.is_err());
            assert!(
                !pool.exists(),
                "a new ledger must not replace missing evidence"
            );
        }
        let staged_name = format!(
            ".ylmcl-deployment-{}",
            ylmcl_storage::sha1_hex(b"mods/00.jar")
        );
        let staged = a.game_dir.join("mods").join(&staged_name);
        fs::hard_link(&left, &staged).unwrap();
        let archive = temp.path().join(format!("migration-{label}.zip"));
        app.export_game_data(&a.id, &archive).unwrap();
        let mut zip = zip::ZipArchive::new(fs::File::open(&archive).unwrap()).unwrap();
        let mut recovered = Vec::new();
        zip.by_name("mods/00.jar")
            .unwrap()
            .read_to_end(&mut recovered)
            .unwrap();
        assert_eq!(recovered, bytes);
        let extracted = temp.path().join(format!("extracted-{label}.jar"));
        fs::write(&extracted, &recovered).unwrap();
        assert_eq!(state(&extracted).links, 1);
        assert_ne!(state(&extracted).id, identity);
        assert!(zip.by_name(&format!("mods/{staged_name}")).is_err());
        assert!(zip.by_name(".ylmcl/managed-sharing.json").is_err());
        let manifest: serde_json::Value =
            serde_json::from_reader(zip.by_name("YLMCL-MIGRATION.json").unwrap()).unwrap();
        assert!(manifest["sharing_note"].is_string());
        assert!(mark.is_file());
        assert_eq!(state(&peer).id, identity);
        assert_eq!(state(&left).id, identity);
        assert_eq!(fs::read(&peer).unwrap(), bytes);
        fs::remove_file(&staged).unwrap();
        if let Some(ledger) = ledger {
            assert_eq!(fs::read(&pool).unwrap(), ledger);
        }
        fs::write(&pool, &original).unwrap();
    }
    let leave = || SharingAction::Leave {
        instance: a.id.clone(),
    };
    for remaining in [4, 0] {
        assert_eq!(
            app.managed_sharing(leave()).await.unwrap().instances[&a.id].pending_paths,
            remaining
        );
    }
    assert_eq!(
        app.sharing_overview(&a.id).await.unwrap().state,
        SharingState::Independent
    );
    assert!(!mark.exists());
    assert_eq!(state(&left).links, 1);
    assert_eq!(state(&peer).id, identity);
    assert_eq!(fs::read(&peer).unwrap(), bytes);
}

#[tokio::test]
async fn confirmed_pair_rejects_new_physical_inputs_and_stale_pool_authority() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("profile");
    let app = AppService::new(AppConfig {
        data_dir: Some(data.clone()),
        ..Default::default()
    })
    .unwrap();
    let pack = temp.path().join("one.mrpack");
    archive(&pack);
    let req = || ImportModpackRequest {
        path: pack.clone(),
        name: Some("同名".into()),
        java: None,
        keep_repair_materials: Some(false),
        update_from: None,
    };
    let a = app.import_modpack(req()).await.unwrap().instance;
    let b = app.import_modpack(req()).await.unwrap().instance;
    let l = a.game_dir.join("mods/00.jar");
    let r = b.game_dir.join("mods/00.jar");
    let initial = fs::read(&l).unwrap();
    let state = |p: &Path| CheckedFile::open(p).unwrap().state().unwrap();
    let ledger = data.join("managed-sharing/ledger.json");
    let preview = || app.preview_sharing(&a.id, &b.id);
    let review = preview().await.unwrap();
    assert!(review.enables_pool());
    assert_eq!(review.candidates, 20);
    fs::write(&l, vec![99; initial.len()]).unwrap();
    assert!(app.confirm_sharing(review).await.is_err());
    assert!(!ledger.exists(), "no new policy before verification");
    assert!(!a.game_dir.join(".ylmcl/managed-sharing.json").exists());
    assert!(!b.game_dir.join(".ylmcl/managed-sharing.json").exists());
    assert_ne!(state(&l).id, state(&r).id);
    fs::write(&l, &initial).unwrap();

    let review = preview().await.unwrap();
    fs::rename(&l, a.game_dir.join("source-aside")).unwrap();
    fs::write(&l, &initial).unwrap();
    assert!(
        app.confirm_sharing(review).await.is_err(),
        "same bytes do not authorize a different file"
    );
    assert!(!ledger.exists());
    let review = preview().await.unwrap();
    app.managed_sharing(SharingAction::Enable).await.unwrap();
    assert!(app.confirm_sharing(review).await.is_err());
    let approved = preview().await.unwrap();
    app.managed_sharing(SharingAction::Disable).await.unwrap();
    let original = fs::read(&ledger).unwrap();
    assert!(app.confirm_sharing(approved).await.is_err());
    assert_eq!(
        fs::read(&ledger).unwrap(),
        original,
        "another window stopped sharing"
    );
    // A later batch can fail after the first batch is durable. It must
    // remain discoverable, protected, and independently resumable.
    let approval = preview().await.unwrap();
    let tail = a.game_dir.join("mods/19.jar");
    let last = fs::read(&tail).unwrap();
    fs::write(&tail, vec![73; last.len()]).unwrap();
    assert!(app.confirm_sharing(approval).await.is_err());
    let reopened = AppService::new(AppConfig {
        data_dir: Some(data.clone()),
        ..Default::default()
    })
    .unwrap();
    let remaining = reopened
        .managed_sharing(SharingAction::Status)
        .await
        .unwrap();
    assert!(!remaining.enabled);
    assert!(remaining.issues.is_empty());
    assert_eq!(remaining.instances[&a.id].remaining, 16);
    assert_eq!(remaining.instances[&b.id].remaining, 16);
    assert_eq!(state(&tail).links, 1);
    assert_eq!(fs::read(&tail).unwrap(), vec![73; last.len()]);
    assert_eq!(fs::read(b.game_dir.join("mods/19.jar")).unwrap(), last);
    fs::write(&tail, last).unwrap();
    let retry = reopened.preview_sharing(&a.id, &b.id).await.unwrap();
    assert!(retry.enables_pool());
    assert_eq!(retry.candidates, 4);
    let report = reopened.confirm_sharing(retry).await.unwrap();
    assert!(report.enabled);
    assert_eq!(report.projected, 8);
    assert_eq!(state(&l).id, state(&r).id);
    assert_eq!(state(&r).links, 3);
    assert!(report.issues.is_empty());
}

// An actual installation transaction records the two independently published
// games. Neither gameplay data nor the cache itself may become a deployment.
#[tokio::test]
async fn reviewed_runtime_links_have_separate_recovery_material_and_respect_edits() {
    use std::collections::BTreeMap;
    use ylmcl_storage::{revision, sha1_hex, InstallTransaction, Integrity};
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let cache = tmp.path().join("cache");
    fs::create_dir_all(&cache).unwrap();
    let svc = AppService::new(AppConfig {
        data_dir: Some(data.clone()),
        cache: Some(cache.clone()),
        ..Default::default()
    })
    .unwrap();
    let create = |name: &str| {
        svc.create_instance(ylmcl_contract::CreateInstanceRequest::new(name, "1.20.1"))
            .unwrap()
    };
    let a = create("A");
    let b = create("B");
    let sha = sha1_hex(b"sound");
    let sound = format!("assets/objects/{}/{sha}", &sha[..2]);
    let library = "libraries/org/sample/lib/1/lib-1.jar";
    let client = "versions/1.20.1/1.20.1.jar";
    let items = [
        (sound.as_str(), "sound", true),
        (library, "lib", true),
        (client, "main", true),
        ("libraries/org/edit.jar", "edit", true),
        ("libraries/org/unowned.jar", "other", false),
        ("libraries/org/no-cache.jar", "uncached", true),
        ("saves/w/level.dat", "save", true),
        ("config/preferences.json", "config", true),
        ("versions/1.20.1/other.jar", "unknown", true),
        ("mods/no-origin.jar", "user", true),
        ("libraries/org/natives/file.dll", "native", true),
    ];
    for row in [&a, &b] {
        let mut tx = InstallTransaction::begin(&row.game_dir).await.unwrap();
        let mut materials = BTreeMap::new();
        for (name, payload, owned) in items {
            let bytes = payload.as_bytes();
            let hash = sha1_hex(bytes);
            tx.stage_file(
                name,
                &mut &bytes[..],
                Integrity::sha1(&hash, Some(bytes.len() as u64)).unwrap(),
            )
            .await
            .unwrap();
            if payload != "uncached" {
                fs::write(cache.join(format!("{hash}.blob")), bytes).unwrap();
            }
            materials.insert(name.to_owned(), revision::Material { sha1: hash, owned });
        }
        let head = revision::RevisionHead {
            instance: row.id.clone(),
            publication: tx.id().into(),
            previous: None,
            registry_baseline: None,
            number: 1,
            marker: "versions/1.20.1/1.20.1.json".into(),
            isolated: false,
            written: items.len(),
            reused: 0,
            network_bytes: 0,
            unix_ms: 0,
        };
        let record = revision::Revision {
            head: head.clone(),
            documents: vec![],
            materials,
        };
        tx.stage_metadata(&revision::manifest_path(&row.id, tx.id()).unwrap(), &record)
            .await
            .unwrap();
        tx.stage_metadata(&revision::head_path(&row.id), &head)
            .await
            .unwrap();
        tx.stage_json(&head.marker, &serde_json::json!({"id":"1.20.1"}))
            .await
            .unwrap();
        tx.commit_retained().await.unwrap().cleanup().await.unwrap();
    }
    svc.open_instances().await.unwrap();
    let state = |p: &Path| CheckedFile::open(p).unwrap().state().unwrap();
    fs::write(a.game_dir.join("libraries/org/edit.jar"), "mine").unwrap();
    let view = svc.sharing_overview(&a.id).await.unwrap();
    assert!(view.choices.iter().any(|r| r.id == b.id));
    let review = svc.preview_sharing(&a.id, &b.id).await.unwrap();
    assert_eq!(
        (review.assets, review.game_files, review.mods, review.packs),
        (1, 2, 0, 0)
    );
    let cache_lib = cache.join(format!("{}.blob", sha1_hex(b"lib")));
    fs::write(&cache_lib, "bad").unwrap();
    assert!(svc.confirm_sharing(review).await.is_err());
    assert!(!data.join("managed-sharing/ledger.json").exists());
    fs::write(&cache_lib, "lib").unwrap();
    let review = svc.preview_sharing(&a.id, &b.id).await.unwrap();
    assert_eq!(svc.confirm_sharing(review).await.unwrap().projected, 6);
    for (idx, (name, payload, _)) in items.iter().enumerate() {
        let sa = state(&a.game_dir.join(name));
        let sb = state(&b.game_dir.join(name));
        assert_eq!(sa.id == sb.id, idx < 3, "{name}");
        if idx < 3 {
            assert_eq!(sa.links, 3);
            assert_eq!(
                state(&cache.join(format!("{}.blob", sha1_hex(payload.as_bytes())))).links,
                1
            );
        }
    }
    let repair = |name: &str, archive| SharingAction::Repair {
        instance: a.id.clone(),
        file: name.into(),
        archive,
        keep_changed: false,
    };
    svc.managed_sharing(repair(library, None)).await.unwrap();
    assert_ne!(
        state(&a.game_dir.join(library)).id,
        state(&b.game_dir.join(library)).id
    );
    let original = tmp.path().join("client.jar");
    fs::write(&original, b"nope").unwrap();
    assert!(svc
        .managed_sharing(repair(client, Some(original.clone())))
        .await
        .is_err());
    assert_eq!(
        state(&a.game_dir.join(client)).id,
        state(&b.game_dir.join(client)).id
    );
    fs::write(&original, b"main").unwrap();
    svc.managed_sharing(repair(client, Some(original)))
        .await
        .unwrap();
    fs::write(a.game_dir.join(client), b"mine").unwrap();
    assert_eq!(fs::read(b.game_dir.join(client)).unwrap(), b"main");
    svc.managed_sharing(SharingAction::Leave {
        instance: a.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(state(&a.game_dir.join(&sound)).links, 1);
    assert_eq!(
        fs::read(a.game_dir.join("libraries/org/edit.jar")).unwrap(),
        b"mine"
    );
}

#[tokio::test]
async fn issued_resource_and_shader_packs_can_be_shared_and_repaired() {
    let temp = tempfile::tempdir().unwrap();
    let app = AppService::new(AppConfig {
        data_dir: Some(temp.path().join("data")),
        ..Default::default()
    })
    .unwrap();
    let pack = temp.path().join("resource.mrpack");
    let mut zip = zip::ZipWriter::new(fs::File::create(&pack).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    zip.start_file("modrinth.index.json", opts).unwrap();
    zip.write_all(br#"{"formatVersion":1,"game":"minecraft","versionId":"resource","name":"Resource test","dependencies":{"minecraft":"1.20.1"},"files":[]}"#).unwrap();
    let resources = [
        "resourcepacks/paint.zip",
        "shaderpacks/light.zip",
        "config/skip.zip",
        "saves/skip.zip",
    ];
    for name in resources {
        zip.start_file(format!("overrides/{name}"), opts).unwrap();
        zip.write_all(name.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let import = |name: &str| ImportModpackRequest {
        path: pack.clone(),
        name: Some(name.into()),
        java: None,
        keep_repair_materials: Some(false),
        update_from: None,
    };
    let a = app.import_modpack(import("one")).await.unwrap().instance;
    let b = app.import_modpack(import("two")).await.unwrap().instance;
    let r = app.preview_sharing(&a.id, &b.id).await.unwrap();
    assert_eq!(r.packs, 2);
    assert_eq!(app.confirm_sharing(r).await.unwrap().projected, 4);
    let state = |p: &Path| CheckedFile::open(p).unwrap().state().unwrap();
    for (idx, name) in resources.iter().enumerate() {
        assert_eq!(
            state(&a.game_dir.join(name)).id == state(&b.game_dir.join(name)).id,
            idx < 2
        )
    }
    app.managed_sharing(SharingAction::Repair {
        instance: a.id.clone(),
        file: resources[0].into(),
        archive: Some(pack),
        keep_changed: false,
    })
    .await
    .unwrap();
    assert_eq!(state(&a.game_dir.join(resources[0])).links, 1);
    assert_eq!(state(&b.game_dir.join(resources[0])).links, 2);
}
