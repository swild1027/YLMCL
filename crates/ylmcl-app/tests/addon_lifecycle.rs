use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use ylmcl_app::{
    addons::{AddonEdit, AddonRequest, AddonSummary, LocalAddonSource},
    AppConfig, AppService,
};
use ylmcl_contract::{CreateInstanceRequest, InstanceSummary};

fn app(path: &Path) -> AppService {
    AppService::new(AppConfig {
        data_dir: Some(path.to_owned()),
        ..Default::default()
    })
    .unwrap()
}

fn instance(service: &AppService) -> InstanceSummary {
    service
        .create_instance(CreateInstanceRequest::new("Addon lifecycle QA", "1.7.10"))
        .unwrap()
}

fn local(path: &Path, target: &str, unpack_zip: bool) -> LocalAddonSource {
    LocalAddonSource {
        path: path.to_owned(),
        target: target.to_owned(),
        unpack_zip,
    }
}

fn edit(edit: AddonEdit, cover: bool) -> AddonRequest {
    AddonRequest {
        edit,
        cover,
        together: false,
    }
}

async fn apply(service: &AppService, id: &str, request: AddonRequest) -> Vec<AddonSummary> {
    let preview = service.preview_addon(id, request.clone()).await.unwrap();
    service
        .apply_addon(
            id,
            request,
            preview.token.expect("plan should be applicable"),
        )
        .await
        .unwrap()
}

fn package(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, data) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

#[tokio::test]
async fn addon_layers_reveal_the_latest_lower_content_and_preserve_external_edits() {
    let temp = tempfile::tempdir().unwrap();
    let service = app(&temp.path().join("data"));
    let game = instance(&service);
    let id = &game.id;
    let live = game.game_dir.join("config/a.txt");
    fs::create_dir_all(live.parent().unwrap()).unwrap();
    fs::write(&live, b"base").unwrap();
    let folder = temp.path().join("A");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("a.txt"), b"A1").unwrap();
    fs::write(folder.join("unique.txt"), b"initial unique").unwrap();
    let request = edit(
        AddonEdit::Install {
            name: "Local fixes".into(),
            source: local(&folder, "config", false),
        },
        false,
    );
    let cover = service.preview_addon(id, request.clone()).await.unwrap();
    assert_eq!(cover.overlap, ["config/a.txt"]);
    assert!(cover.token.is_none());
    let a = apply(
        &service,
        id,
        AddonRequest {
            cover: true,
            ..request
        },
    )
    .await[0]
        .id;
    let zip = temp.path().join("B.zip");
    package(&zip, &[("a.txt", b"B1"), ("other.txt", b"extra")]);
    let b = apply(
        &service,
        id,
        edit(
            AddonEdit::Install {
                name: "Second layer".into(),
                source: local(&zip, "config", true),
            },
            true,
        ),
    )
    .await[0]
        .id;
    assert_eq!(fs::read(&live).unwrap(), b"B1");

    let revised = temp.path().join("edit.txt");
    fs::write(&revised, b"A2").unwrap();
    let request = edit(
        AddonEdit::Revise {
            id: a,
            incoming: Some(local(&revised, "config/a.txt", false)),
            withdraw: vec![],
        },
        false,
    );
    let approval = service
        .preview_addon(id, request.clone())
        .await
        .unwrap()
        .token
        .unwrap();
    fs::write(&revised, b"A2 different after review").unwrap();
    assert!(service
        .apply_addon(id, request.clone(), approval)
        .await
        .is_err());
    assert_eq!(fs::read(&live).unwrap(), b"B1");
    apply(&service, id, request).await;
    let request = edit(
        AddonEdit::Revise {
            id: b,
            incoming: None,
            withdraw: vec!["config/a.txt".into()],
        },
        false,
    );
    apply(&service, id, request).await;
    assert_eq!(fs::read(&live).unwrap(), b"A2 different after review");
    assert_eq!(
        fs::read(game.game_dir.join("config/other.txt")).unwrap(),
        b"extra"
    );
    fs::write(game.game_dir.join("config/unique.txt"), b"personal choice").unwrap();
    fs::write(folder.join("a.txt"), b"A3").unwrap();
    fs::write(folder.join("unique.txt"), b"upstream another change").unwrap();
    let request = edit(
        AddonEdit::Replace {
            id: a,
            source: local(&folder, "config", false),
        },
        false,
    );
    let grouped = service
        .preview_addon(
            id,
            AddonRequest {
                together: true,
                ..request.clone()
            },
        )
        .await
        .unwrap();
    assert!(grouped.group_blocked && grouped.token.is_none());
    let stale = service
        .preview_addon(id, request.clone())
        .await
        .unwrap()
        .token
        .unwrap();
    fs::remove_file(&live).unwrap();
    assert!(service
        .apply_addon(id, request.clone(), stale)
        .await
        .is_err());
    assert!(
        !live.exists(),
        "external deletion is an observation, not permission to recreate"
    );
    let review = service.preview_addon(id, request.clone()).await.unwrap();
    assert_eq!(review.preserved, ["config/a.txt", "config/unique.txt"]);
    apply(&service, id, request).await;
    apply(&service, id, edit(AddonEdit::Remove { id: a }, false)).await;
    assert!(!live.exists());
    assert_eq!(
        fs::read(game.game_dir.join("config/unique.txt")).unwrap(),
        b"personal choice"
    );
    apply(&service, id, edit(AddonEdit::Remove { id: b }, false)).await;
    assert!(!game.game_dir.join("config/other.txt").exists());
    assert!(service.addons(id).await.unwrap().is_empty());
}

#[tokio::test]
async fn addon_zip_aliases_protected_locations_and_unknown_sources_do_not_publish() {
    let temp = tempfile::tempdir().unwrap();
    let service = app(&temp.path().join("data"));
    let game = instance(&service);
    let zip = temp.path().join("candidate.zip");
    for entries in [
        vec![
            ("config/a.cfg", b"safe".as_slice()),
            ("config/A.cfg", b"alias"),
        ],
        vec![("saves/world/level.dat", b"unsupported".as_slice())],
        vec![("../unrelated.txt", b"escape".as_slice())],
    ] {
        package(&zip, &entries);
        let request = edit(
            AddonEdit::Install {
                name: "Unsafe mapping".into(),
                source: local(&zip, "", true),
            },
            true,
        );
        assert!(service.preview_addon(&game.id, request).await.is_err());
    }
    assert!(service.addons(&game.id).await.unwrap().is_empty());
}

#[tokio::test]
async fn edition_update_preserves_addon_ownership_instead_of_flattening_it_into_the_candidate() {
    let temp = tempfile::tempdir().unwrap();
    let service = app(&temp.path().join("data"));
    let edition = |filename: &str, config: &[u8]| {
        let path = temp.path().join(filename);
        package(&path, &[
            ("modrinth.index.json", br#"{"formatVersion":1,"game":"minecraft","versionId":"1","name":"QA","dependencies":{"minecraft":"1.20.1"},"files":[]}"#),
            ("overrides/config/settings.cfg", config),
        ]);
        path
    };
    let request = |path| ylmcl_contract::ImportModpackRequest {
        path,
        name: None,
        update_from: None,
        keep_repair_materials: Some(false),
        java: None,
    };
    let previous = service
        .import_modpack(request(edition("old.mrpack", b"old defaults")))
        .await
        .unwrap()
        .instance;
    let covered = temp.path().join("addon.txt");
    fs::write(&covered, b"not part of the edition").unwrap();
    apply(
        &service,
        &previous.id,
        edit(
            AddonEdit::Install {
                name: "Independent settings".into(),
                source: local(&covered, "config/settings.cfg", false),
            },
            true,
        ),
    )
    .await;
    let other = previous.game_dir.join("resourcepacks/my-own.zip");
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    fs::write(&other, b"ordinary local change").unwrap();
    let next = edition("next.mrpack", b"next defaults");
    let preview = service
        .pack_update_preview(&previous.id, next.clone())
        .await
        .unwrap();
    assert!(preview
        .merge_note
        .as_deref()
        .is_some_and(|note| note.contains("附加集合留在原实例")));
    let mut binding = preview.binding;
    binding.merge_token = Some(preview.merge_token.unwrap());
    let candidate = service
        .import_modpack(ylmcl_contract::ImportModpackRequest {
            update_from: Some(binding),
            ..request(next)
        })
        .await
        .unwrap()
        .instance;
    assert_eq!(
        fs::read(candidate.game_dir.join("config/settings.cfg")).unwrap(),
        b"next defaults"
    );
    assert_eq!(
        fs::read(candidate.game_dir.join("resourcepacks/my-own.zip")).unwrap(),
        b"ordinary local change"
    );
    assert_eq!(
        fs::read(previous.game_dir.join("config/settings.cfg")).unwrap(),
        b"not part of the edition"
    );
    assert!(service.addons(&candidate.id).await.unwrap().is_empty());
    assert_eq!(service.addons(&previous.id).await.unwrap().len(), 1);
}

#[cfg(all(feature = "fault-lab", debug_assertions))]
#[tokio::test]
async fn addon_removal_child() {
    let Some(data) = std::env::var_os("YLMCL_QA_ADDON_DATA") else {
        return;
    };
    let service = app(Path::new(&data));
    let id = std::env::var("YLMCL_QA_ADDON_INSTANCE").unwrap();
    let addon = service.addons(&id).await.unwrap()[0].id;
    apply(&service, &id, edit(AddonEdit::Remove { id: addon }, false)).await;
    panic!("fault point must kill the transaction");
}

#[cfg(all(feature = "fault-lab", debug_assertions))]
#[tokio::test]
async fn addon_removal_recovers_files_and_layer_receipt_at_each_commit_boundary() {
    for point in ["material", "marker", "committed"] {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let service = app(&data);
        let game = instance(&service);
        let file = temp.path().join("foo.txt");
        fs::write(&file, b"value").unwrap();
        apply(
            &service,
            &game.id,
            edit(
                AddonEdit::Install {
                    name: "QA".into(),
                    source: local(&file, "config/foo.txt", false),
                },
                false,
            ),
        )
        .await;
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["addon_removal_child", "--exact"])
            .env("YLMCL_QA_ADDON_DATA", &data)
            .env("YLMCL_QA_ADDON_INSTANCE", &game.id)
            .env("YLMCL_TXN_TEST_CRASH", point)
            .status()
            .unwrap();
        assert_eq!(child.code(), Some(73));
        let recovered = service.addons(&game.id).await.unwrap();
        let live = game.game_dir.join("config/foo.txt");
        if point == "committed" {
            assert!(recovered.is_empty());
            assert!(!live.exists());
        } else {
            let addon = recovered[0].id;
            assert_eq!(fs::read(&live).unwrap(), b"value");
            apply(
                &service,
                &game.id,
                edit(AddonEdit::Remove { id: addon }, false),
            )
            .await;
            assert!(!live.exists());
        }
    }
}

#[tokio::test]
#[ignore = "uses a locally prepared official GTNH client ZIP"]
async fn gtnh_addon_layers_are_independent_of_the_release_and_world() {
    let archive = PathBuf::from(std::env::var_os("YLMCL_ADDON_TEST_GTNH").unwrap());
    let temp = tempfile::tempdir_in(std::env::var_os("YLMCL_ADDON_LAB").unwrap()).unwrap();
    let service = app(&temp.path().join("data"));
    let game = service
        .import_modpack(ylmcl_contract::ImportModpackRequest {
            path: archive,
            name: Some("GTNH addon QA".into()),
            keep_repair_materials: Some(false),
            update_from: None,
            java: None,
        })
        .await
        .unwrap()
        .instance;
    let config = "config/txloader/load/extrautils/lang/ru_Ru.lang";
    let file = game.game_dir.join(config);
    let original = fs::read(&file).unwrap();
    fs::create_dir_all(game.game_dir.join("saves/witness")).unwrap();
    fs::write(
        game.game_dir.join("saves/witness/level.dat"),
        b"untouched isolated witness",
    )
    .unwrap();
    let zip = temp.path().join("translation.zip");
    package(&zip, &[("ru_Ru.lang", b"locale overlay")]);
    let a = apply(
        &service,
        &game.id,
        edit(
            AddonEdit::Install {
                name: "Locale".into(),
                source: local(&zip, "config/txloader/load/extrautils/lang", true),
            },
            true,
        ),
    )
    .await[0]
        .id;
    let plain = temp.path().join("patch.lang");
    fs::write(&plain, b"temporary second overlay").unwrap();
    let b = apply(
        &service,
        &game.id,
        edit(
            AddonEdit::Install {
                name: "Personal test".into(),
                source: local(&plain, config, false),
            },
            true,
        ),
    )
    .await[0]
        .id;
    package(&zip, &[("ru_Ru.lang", b"updated while covered")]);
    apply(
        &service,
        &game.id,
        edit(
            AddonEdit::Replace {
                id: a,
                source: local(&zip, "config/txloader/load/extrautils/lang", true),
            },
            false,
        ),
    )
    .await;
    assert_eq!(fs::read(&file).unwrap(), b"temporary second overlay");
    apply(&service, &game.id, edit(AddonEdit::Remove { id: b }, false)).await;
    assert_eq!(fs::read(&file).unwrap(), b"updated while covered");
    let review = service
        .pack_repair_preview(&game.id)
        .await
        .unwrap()
        .unwrap();
    assert!(review
        .changed
        .iter()
        .any(|path| path.eq_ignore_ascii_case(config)));
    apply(&service, &game.id, edit(AddonEdit::Remove { id: a }, false)).await;
    assert_eq!(fs::read(&file).unwrap(), original);
    assert_eq!(
        fs::read(game.game_dir.join("saves/witness/level.dat")).unwrap(),
        b"untouched isolated witness"
    );
}
