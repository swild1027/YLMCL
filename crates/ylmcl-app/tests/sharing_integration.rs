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
#[ignore = "fills only a freshly mounted and marked runner NTFS VHDX"]
async fn real_volume_space_pressure_has_a_durable_stop_and_resume() {
    use ylmcl_storage::deployment::available_space;
    let volume = std::path::PathBuf::from(std::env::var_os("YLMCL_NTFS_SPACE_LAB").unwrap());
    assert!(volume.is_absolute() && volume.parent().is_none());
    assert_eq!(
        fs::read(volume.join("ylmcl-space-lab.marker")).unwrap(),
        b"disposable GitHub VHDX"
    );
    let initial = available_space(&volume).unwrap().unwrap();
    assert!((800 * 1024 * 1024..=1024 * 1024 * 1024).contains(&initial));
    let temp = tempfile::tempdir_in(&volume).unwrap();
    let data = temp.path().join("data");
    let app = AppService::new(AppConfig {
        data_dir: Some(data.clone()),
        ..Default::default()
    })
    .unwrap();
    let pack = temp.path().join("lab.mrpack");
    let mut zip = zip::ZipWriter::new(fs::File::create(&pack).unwrap());
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("modrinth.index.json", options).unwrap();
    zip.write_all(br#"{"formatVersion":1,"game":"minecraft","versionId":"space-lab","name":"Space lab","dependencies":{"minecraft":"1.20.1","fabric-loader":"0.16.9"},"files":[]}"#).unwrap();
    let mut payload = vec![0u8; 8 * 1024 * 1024];
    for i in 0..18 {
        zip.start_file(format!("overrides/mods/{i:02}.jar"), options)
            .unwrap();
        payload[0] = i;
        zip.write_all(&payload).unwrap();
    }
    zip.finish().unwrap();
    let import = |name: &str| ImportModpackRequest {
        path: pack.clone(),
        name: Some(name.to_owned()),
        java: None,
        keep_repair_materials: Some(false),
        update_from: None,
    };
    let a = app
        .import_modpack(import("Space lab A"))
        .await
        .unwrap()
        .instance;
    let b = app
        .import_modpack(import("Space lab B"))
        .await
        .unwrap()
        .instance;
    app.managed_sharing(SharingAction::Enable).await.unwrap();
    let deployed = app
        .managed_sharing(SharingAction::Deploy {
            left: a.id.clone(),
            right: b.id.clone(),
            archive: None,
        })
        .await
        .unwrap();
    assert_eq!(deployed.projected, 36);
    let leave = || SharingAction::Leave {
        instance: a.id.clone(),
    };
    let first = a.game_dir.join("mods/00.jar");
    let linked = CheckedFile::open(&first).unwrap().state().unwrap().id;
    let filler_path = temp.path().join("only-in-this-lab-fill.bin");
    let mut filler = fs::File::create_new(&filler_path).unwrap();
    let free = available_space(&volume).unwrap().unwrap();
    let reserve_path = temp.path().join("release-30-mib.bin");
    let mut release = fs::File::create_new(&reserve_path).unwrap();
    let write = |file: &mut fs::File, mut left: u64| {
        while left != 0 {
            let len = left.min(payload.len() as u64) as usize;
            file.write_all(&payload[..len]).unwrap();
            left -= len as u64;
        }
        file.sync_all().unwrap();
    };
    write(&mut release, 30 * 1024 * 1024);
    drop(release);
    write(&mut filler, free - 40 * 1024 * 1024);
    drop(filler);
    let exhausted = available_space(&volume).unwrap().unwrap();
    assert!(
        (1024 * 1024..16 * 1024 * 1024).contains(&exhausted),
        "actual free: {exhausted}"
    );
    let blocked = app.managed_sharing(leave()).await.err().unwrap();
    assert!(blocked.message.contains("本卷空间不足"), "{blocked:?}");
    let stalled = app.sharing_overview(&a.id).await.unwrap().report;
    assert!(!stalled.instances[&a.id].enabled);
    assert_eq!(stalled.instances[&a.id].remaining, 18);
    assert_eq!(
        CheckedFile::open(&first).unwrap().state().unwrap().id,
        linked
    );
    fs::remove_file(&reserve_path).unwrap();
    let resumed_free = available_space(&volume).unwrap().unwrap();
    let partial = app.managed_sharing(leave()).await.unwrap();
    assert!(partial.detached > 0 && partial.detached < 16);
    assert_eq!(partial.instances[&a.id].remaining, 18 - partial.detached);
    assert_eq!(partial.instances[&b.id].remaining, 18);
    fs::remove_file(filler_path).unwrap();
    let mut finished = app.managed_sharing(leave()).await.unwrap();
    while finished.instances[&a.id].pending_paths != 0 {
        finished = app.managed_sharing(leave()).await.unwrap();
    }
    assert!(!a.game_dir.join(".ylmcl/managed-sharing.json").exists());
    assert_eq!(finished.instances[&b.id].remaining, 18);
    assert_eq!(
        CheckedFile::open(&b.game_dir.join("mods/00.jar"))
            .unwrap()
            .state()
            .unwrap()
            .id,
        linked
    );
    eprintln!("ntfs-space-proof free_at_stop={exhausted} resumed_free={resumed_free} first_batch_detached={} peer_remaining={}", partial.detached, finished.instances[&b.id].remaining);
}
