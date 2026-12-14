use super::{scratch_game_dir, AppConfig, AppService};
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path, process::Command};
use ylmcl_contract::{DownloadTaskState, ImportModpackRequest, PackUpdateBinding};

fn service(data: &Path) -> AppService {
    AppService::new(AppConfig {
        data_dir: Some(data.into()),
        ..Default::default()
    })
    .unwrap()
}

fn package(path: &Path, version: &str) {
    let mut archive = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    archive.start_file("modrinth.index.json", options).unwrap();
    archive
        .write_all(
            json!({
                "formatVersion":1, "game":"minecraft", "versionId":version,
                "dependencies":{"minecraft":"1.20.1"}, "files":[]
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
    archive
        .start_file("overrides/config/local.txt", options)
        .unwrap();
    archive.write_all(b"upstream").unwrap();
    archive.finish().unwrap();
}

fn request(path: &Path, update_from: Option<PackUpdateBinding>) -> ImportModpackRequest {
    ImportModpackRequest {
        path: path.into(),
        keep_repair_materials: Some(false),
        update_from,
        name: None,
        java: None,
    }
}

#[tokio::test]
async fn pack_publication_child() {
    let Some(root) = std::env::var_os("YLMCL_PACK_LAB_ROOT").map(std::path::PathBuf::from) else {
        return;
    };
    let app = service(&root.join("data"));
    if let Ok(task) = std::env::var("YLMCL_PACK_LAB_RESTART") {
        app.retry_download(&task).unwrap();
        let done = app.wait_download(&task).await.unwrap();
        assert_eq!(done.state, DownloadTaskState::Succeeded, "{:?}", done.error);
    } else {
        let request =
            serde_json::from_slice(&fs::read(root.join("request.json")).unwrap()).unwrap();
        app.import_modpack(request).await.unwrap();
    }
}

#[tokio::test]
async fn pack_publication_recovers_without_modifying_its_predecessor() {
    for (point, interrupted_cleanup, inherit_addon) in [
        ("material", false, false),
        ("marker", false, false),
        ("committed", false, false),
        ("empty-staging", true, false),
        ("after-cleanup", false, false),
        ("committed", false, true),
    ] {
        let dir = scratch_game_dir();
        let root = dir.path();
        let data = root.join("data");
        let old = root.join("old.mrpack");
        let next = root.join("next.mrpack");
        package(&old, "old");
        package(&next, "next");
        let app = service(&data);
        let previous = app
            .import_modpack(request(&old, None))
            .await
            .unwrap()
            .instance;
        let player = previous.game_dir.join("config/local.txt");
        fs::write(&player, b"player override").unwrap();
        let world = previous.game_dir.join("saves/world/level.dat");
        fs::create_dir_all(world.parent().unwrap()).unwrap();
        fs::write(&world, b"source world").unwrap();
        if inherit_addon {
            use ylmcl_app::addons::{AddonEdit, AddonRequest, LocalAddonSource};
            let source = root.join("addon.txt");
            fs::write(&source, b"independent layer").unwrap();
            let request = AddonRequest {
                edit: AddonEdit::Install {
                    name: "Inherited in fault lab".into(),
                    source: LocalAddonSource {
                        path: source,
                        target: "resourcepacks/test-addon.zip".into(),
                        unpack_zip: false,
                    },
                },
                cover: false,
                together: false,
            };
            let plan = app
                .preview_addon(&previous.id, request.clone())
                .await
                .unwrap();
            app.apply_addon(&previous.id, request, plan.token.unwrap())
                .await
                .unwrap();
        }
        let review = app
            .pack_update_preview(&previous.id, next.clone())
            .await
            .unwrap();
        let mut binding = review.binding;
        binding.merge_token = Some(review.merge_token.unwrap());
        if inherit_addon {
            binding.addons = Some(ylmcl_contract::PackAddonSelection {
                offers: review.addon_offers,
                cover: false,
            });
        }
        fs::write(
            root.join("request.json"),
            serde_json::to_vec(&request(&next, Some(binding))).unwrap(),
        )
        .unwrap();
        let run = |fault: &str, task: Option<&str>, code| {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "pack_publication::pack_publication_child",
                    "--nocapture",
                ])
                .env("YLMCL_PACK_LAB_ROOT", root)
                .env("YLMCL_TXN_TEST_CRASH", fault)
                .env_remove("YLMCL_PACK_LAB_RESTART");
            if let Some(task) = task {
                command.env("YLMCL_PACK_LAB_RESTART", task);
            }
            let out = command.output().unwrap();
            assert_eq!(
                out.status.code(),
                Some(code),
                "{point}/{fault}: {} {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        };
        use ylmcl_app::storage_center::Area::Instances;
        let relocated = matches!(point, "material" | "marker");
        let original = if relocated {
            app.set_future_storage(Instances, Some(root)).unwrap()
        } else {
            data.join("instances")
        };
        run(point, None, 73);
        let candidate = fs::read_dir(&original)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.file_name().unwrap() != previous.id.as_str())
            .unwrap();
        let id = candidate.file_name().unwrap().to_str().unwrap();
        let metadata: Value =
            serde_json::from_slice(&fs::read(candidate.join("instance.json")).unwrap()).unwrap();
        let task = metadata["pack_candidate"]["task"].as_str().unwrap();
        let future = if relocated {
            let future = app.set_future_storage(Instances, Some(root)).unwrap();
            let record = data.join("acquisition/tasks").join(format!("{task}.json"));
            if point == "marker" {
                let mut legacy: Value =
                    serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
                assert!(legacy
                    .as_object_mut()
                    .unwrap()
                    .remove("pack_root")
                    .is_some());
                fs::write(&record, serde_json::to_vec(&legacy).unwrap()).unwrap();
            }
            let offline = root.join("offline");
            fs::rename(&original, &offline).unwrap();
            for replaced in [false, true] {
                if replaced {
                    fs::create_dir(&original).unwrap();
                }
                let retry = service(&data);
                retry.retry_download(task).unwrap();
                let result = retry.wait_download(task).await.unwrap();
                assert_eq!(result.state, DownloadTaskState::Failed);
                assert!(retry.dismiss_download(task).is_err());
                assert!(record.exists());
                assert_eq!(fs::read_dir(&future).unwrap().count(), 0);
                assert!(offline.join(id).join("instance.json").exists());
            }
            fs::remove_dir(&original).unwrap();
            fs::rename(&offline, &original).unwrap();
            Some(future)
        } else {
            None
        };
        // A completed inner addon transaction is still not a public pack.
        let committed =
            !inherit_addon && matches!(point, "committed" | "empty-staging" | "after-cleanup");
        if interrupted_cleanup {
            // Crash after the cleanup removed all artifacts and the manifest
            // last, but before it removed the empty staging directory. Only
            // this state is safe to auto-clean without the decision record.
            let dirs = ylmcl_storage::install::transaction_dirs(
                &ylmcl_storage::install::state_dir_for(&candidate),
            );
            assert_eq!(dirs.len(), 1);
            assert!(fs::read_dir(&dirs[0]).unwrap().next().is_none());
            assert!(service(&data).dismiss_download(task).is_err());
            assert!(candidate.join("instance.json").is_file());
        }
        let visible = committed && !interrupted_cleanup;
        assert_eq!(app.instance(id).is_ok(), visible, "{point}");
        assert_eq!(
            app.list_instances().unwrap().instances.len(),
            if visible { 2 } else { 1 }
        );
        let game = candidate.join("game");
        if committed {
            // Retry must not even require the original archive after commit.
            fs::rename(&next, root.join("source-unavailable.mrpack")).unwrap();
            fs::write(game.join("config/local.txt"), b"later player edit").unwrap();
        } else {
            fs::write(
                game.join("stale-private-attempt.txt"),
                b"not a published file",
            )
            .unwrap();
        }
        run("", Some(task), 0);
        if let Some(future) = future {
            assert_eq!(fs::read_dir(future).unwrap().count(), 0);
            assert!(candidate.join("instance.json").exists());
        }
        assert_eq!(app.list_instances().unwrap().instances.len(), 2);
        assert_eq!(
            app.instance(id).unwrap().install_revision,
            0,
            "preparation is not an installation"
        );
        assert!(!game.join("stale-private-attempt.txt").exists());
        assert!(!game.join("saves/world/level.dat").exists());
        if inherit_addon {
            assert_eq!(
                fs::read(game.join("resourcepacks/test-addon.zip")).unwrap(),
                b"independent layer"
            );
            assert_eq!(
                app.addons(id).await.unwrap()[0].identity,
                app.addons(&previous.id).await.unwrap()[0].identity
            );
        }
        assert_eq!(
            fs::read(game.join("config/local.txt")).unwrap(),
            if committed {
                b"later player edit".as_slice()
            } else {
                b"player override".as_slice()
            }
        );
        assert_eq!(fs::read(&player).unwrap(), b"player override");
        assert_eq!(fs::read(&world).unwrap(), b"source world");
        let reopened = service(&data);
        reopened.dismiss_download(task).unwrap();
        assert!(
            reopened.instance(id).is_ok(),
            "clearing history does not delete a published package"
        );
    }
}
