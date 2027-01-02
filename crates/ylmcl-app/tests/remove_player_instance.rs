//! Manual, fully local end-to-end timing. Only the fresh temp profile is mutated.
use std::{cell::Cell, fs, time::Instant};
use ylmcl_app::{AppConfig, AppService, VersionRemovalProgress};
use ylmcl_contract::{
    CreateInstanceRequest, DeleteLocalVersionRequest, LocalVersionDeletePreviewRequest,
    SelectInstanceRequest,
};

#[test]
#[ignore = "real NTFS lifecycle measurement"]
fn remove_selected_instance() {
    let n = std::env::var("YLMCL_REMOVE_FILES")
        .unwrap_or_else(|_| "3652".into())
        .parse::<usize>()
        .unwrap();
    assert!((1..=100000).contains(&n));
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("profile");
    let app = AppService::new(AppConfig {
        data_dir: Some(data),
        ..Default::default()
    })
    .unwrap();
    let item = app
        .create_instance(CreateInstanceRequest::new("演示世界", "1.20.1"))
        .unwrap();
    let neighbor = app
        .create_instance(CreateInstanceRequest::new("另一份游戏", "1.20.1"))
        .unwrap();
    let keep = neighbor.game_dir.join("options.txt");
    fs::write(&keep, b"do not touch").unwrap();
    let world = item.game_dir.join("saves/test-world/region");
    fs::create_dir_all(&world).unwrap();
    fs::write(world.parent().unwrap().join("level.dat"), b"test-world").unwrap();
    fs::write(world.parent().unwrap().join("session.lock"), b"test").unwrap();
    for i in 0..n {
        let path = item.game_dir.join(if i % 19 == 0 {
            format!("libraries/org/sample/lib{}/1.0/lib-{}.jar", i % 211, i)
        } else if i % 31 == 0 {
            format!("saves/test-world/region/r.{}.1.mca", i)
        } else if i % 7 == 0 {
            format!("config/pack{:03}/part-{i}.json", i % 96)
        } else if i % 13 == 0 {
            format!("mods/module-{}-1.20.1.jar", i)
        } else {
            format!("assets/objects/{:02x}/{:040x}", i % 256, i)
        });
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, [i as u8; 384]).unwrap();
    }
    app.select_instance(SelectInstanceRequest {
        instance_id: item.id.clone(),
    })
    .unwrap();
    let id = item.id.clone();
    let start = Instant::now();
    let preview = app
        .local_version_delete_preview(&LocalVersionDeletePreviewRequest { instance_id: id })
        .unwrap();
    let seen = start.elapsed().as_micros();
    let submit = DeleteLocalVersionRequest {
        instance_id: item.id,
        confirmed_path: preview.version_dir.clone(),
        confirmation: preview.confirmation,
    };
    let check = Cell::new(None);
    let steps = Cell::new(0);
    let total = Cell::new(0);
    let deleted = app
        .delete_local_version_with_progress(submit, |progress| {
            if let VersionRemovalProgress::Removing {
                removed,
                total: count,
            } = progress
            {
                if removed == 0 {
                    check.set(Some(start.elapsed().as_micros()));
                    total.set(count);
                }
                assert_eq!(steps.get(), removed);
                steps.set(removed + 1);
            }
        })
        .unwrap();
    let end = start.elapsed().as_micros();
    let rows = app.list_instances().unwrap();
    let read = start.elapsed().as_micros();
    assert!(deleted.directory_deleted && !deleted.deleted_path.exists());
    assert_eq!(steps.get(), total.get() + 1);
    assert_eq!(fs::read(&keep).unwrap(), b"do not touch");
    std::hint::black_box(rows);
    let preflight = check.get().unwrap();
    println!(
        "REMOVE,{n},{},{seen},{},{},{end},{}",
        total.get(),
        preflight - seen,
        end - preflight,
        read - end
    );
}
