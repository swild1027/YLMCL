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

fn reuse(source: &InstanceSummary, ids: Vec<u64>, cover: bool) -> AddonRequest {
    edit(
        AddonEdit::Reuse {
            source_instance: source.id.clone(),
            ids,
        },
        cover,
    )
}

#[tokio::test]
async fn addon_reuse_and_plain_exports_copy_owned_members_and_preserve_target_pins() {
    let dir = tempfile::tempdir().unwrap();
    let service = app(&dir.path().join("data"));
    let from = instance(&service);
    let to = instance(&service);
    let a = dir.path().join("a.txt");
    let zip = dir.path().join("b.zip");
    fs::write(&a, b"A's own material").unwrap();
    package(
        &zip,
        &[
            ("config/common.txt", b"B's own material"),
            ("config/b-only.txt", b"B"),
        ],
    );
    let layer_a = &apply(
        &service,
        &from.id,
        edit(
            AddonEdit::Install {
                name: "A".into(),
                source: local(&a, "config/common.txt", false),
            },
            false,
        ),
    )
    .await[0];
    let layer_b = &apply(
        &service,
        &from.id,
        edit(
            AddonEdit::Install {
                name: "B".into(),
                source: local(&zip, "", true),
            },
            true,
        ),
    )
    .await[0];
    fs::write(
        from.game_dir.join("config/common.txt"),
        b"manual source edit",
    )
    .unwrap();
    let base = to.game_dir.join("config/common.txt");
    fs::create_dir_all(base.parent().unwrap()).unwrap();
    fs::write(&base, b"target defaults").unwrap();

    // Selecting only A does not carry the layer B that covers its path,
    // nor the manual live edit on the source.
    apply(&service, &to.id, reuse(&from, vec![layer_a.id], true)).await;
    assert_eq!(fs::read(&base).unwrap(), b"A's own material");
    let shared = apply(
        &service,
        &to.id,
        reuse(&from, vec![layer_b.id, layer_a.id], true),
    )
    .await;
    assert_eq!(shared.len(), 2);
    assert_eq!(shared[0].identity, layer_b.identity);
    assert_eq!(shared[1].identity, layer_a.identity);
    assert_eq!(fs::read(&base).unwrap(), b"B's own material");
    assert_eq!(
        fs::read(from.game_dir.join("config/common.txt")).unwrap(),
        b"manual source edit"
    );
    let export = dir.path().join("A-export.zip");
    service
        .export_addon(&from.id, layer_a.id, export.clone())
        .await
        .unwrap();
    let mut opened = ylmcl_orchestrator::zip::PackArchive::open(&export).unwrap();
    assert_eq!(opened.names().collect::<Vec<_>>(), ["config/common.txt"]);
    assert_eq!(
        opened.read("config/common.txt", 1_000).unwrap(),
        b"A's own material"
    );
    assert!(
        service
            .export_addon(&from.id, layer_a.id, export)
            .await
            .is_err(),
        "never overwrite an existing export"
    );
    // A's source form changes from a mapped single file to a ZIP by explicit
    // replacement, rather than an inferred relation from a filename.
    let next_zip = dir.path().join("a2.zip");
    package(
        &next_zip,
        &[("config/common.txt", b"A after replacing its source")],
    );
    let request = reuse(&from, vec![layer_a.id], true);
    let old_token = service
        .preview_addon(&to.id, request.clone())
        .await
        .unwrap()
        .token
        .unwrap();
    apply(
        &service,
        &from.id,
        edit(
            AddonEdit::Replace {
                id: layer_a.id,
                source: local(&next_zip, "", true),
            },
            false,
        ),
    )
    .await;
    assert!(service
        .apply_addon(&to.id, request.clone(), old_token)
        .await
        .is_err());
    let updated = apply(&service, &to.id, request.clone()).await;
    assert_eq!(
        updated[1].id, shared[1].id,
        "same logical set keeps its local identity and slot"
    );
    assert_eq!(fs::read(&base).unwrap(), b"B's own material");
    apply(
        &service,
        &to.id,
        edit(AddonEdit::Remove { id: updated[0].id }, false),
    )
    .await;
    assert_eq!(fs::read(&base).unwrap(), b"A after replacing its source");
    fs::write(&base, b"manual target edit").unwrap();
    apply(&service, &to.id, request).await;
    apply(
        &service,
        &to.id,
        edit(AddonEdit::Remove { id: updated[1].id }, false),
    )
    .await;
    assert_eq!(fs::read(&base).unwrap(), b"manual target edit");
}

#[tokio::test]
async fn selected_addons_survive_consecutive_parallel_pack_upgrades() {
    use ylmcl_contract::{ImportModpackRequest, PackAddonSelection};
    let dir = tempfile::tempdir().unwrap();
    let service = app(&dir.path().join("data"));
    let release = |n: u8| {
        let p = dir.path().join(format!("release-{n}.mrpack"));
        let index = format!(
            r#"{{"formatVersion":1,"game":"minecraft","versionId":"{n}","name":"QA","dependencies":{{"minecraft":"1.7.10"}},"files":[]}}"#
        );
        package(
            &p,
            &[
                ("modrinth.index.json", index.as_bytes()),
                ("overrides/config/settings.txt", &[n]),
            ],
        );
        p
    };
    let request = |path| ImportModpackRequest {
        path,
        name: None,
        java: None,
        keep_repair_materials: Some(false),
        update_from: None,
    };
    let first = service
        .import_modpack(request(release(1)))
        .await
        .unwrap()
        .instance;
    let file = dir.path().join("addon.txt");
    fs::write(&file, b"addon1").unwrap();
    let first_layer = &apply(
        &service,
        &first.id,
        edit(
            AddonEdit::Install {
                name: "Chosen".into(),
                source: local(&file, "config/settings.txt", false),
            },
            true,
        ),
    )
    .await[0];
    apply(
        &service,
        &first.id,
        edit(
            AddonEdit::Install {
                name: "Do not inherit".into(),
                source: local(&file, "config/excluded.txt", false),
            },
            false,
        ),
    )
    .await;
    let mut previous = first;
    for n in [2, 3] {
        let path = release(n);
        let preview = service
            .pack_update_preview(&previous.id, path.clone())
            .await
            .unwrap();
        let selected = preview
            .addon_offers
            .into_iter()
            .find(|o| o.name == "Chosen")
            .unwrap();
        let mut binding = preview.binding;
        binding.addons = Some(PackAddonSelection {
            offers: vec![selected.clone()],
            cover: n == 3,
        });
        if n == 2 {
            // Mutating the source between preview and publication invalidates
            // the exact selected membership, not just the display name.
            fs::write(&file, b"addon2 after preview").unwrap();
            apply(
                &service,
                &previous.id,
                edit(
                    AddonEdit::Replace {
                        id: selected.id,
                        source: local(&file, "config/settings.txt", false),
                    },
                    false,
                ),
            )
            .await;
            assert!(service
                .import_modpack(ImportModpackRequest {
                    update_from: Some(binding.clone()),
                    ..request(path.clone())
                })
                .await
                .is_err());
            assert_eq!(service.list_instances().unwrap().instances.len(), 1);
            let offer = service
                .pack_update_preview(&previous.id, path.clone())
                .await
                .unwrap()
                .addon_offers
                .into_iter()
                .find(|o| o.name == "Chosen")
                .unwrap();
            binding.addons.as_mut().unwrap().offers = vec![offer];
        }
        let next = service
            .import_modpack(ImportModpackRequest {
                update_from: Some(binding),
                ..request(path)
            })
            .await
            .unwrap()
            .instance;
        let rows = service.addons(&next.id).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].identity, first_layer.identity);
        assert_eq!(rows[0].deployed, usize::from(n == 3));
        assert!(!next.game_dir.join("config/excluded.txt").exists());
        if n == 2 {
            assert_eq!(
                fs::read(next.game_dir.join("config/settings.txt")).unwrap(),
                &[2]
            );
        } else {
            assert_eq!(
                fs::read(next.game_dir.join("config/settings.txt")).unwrap(),
                b"addon2 after preview"
            );
            apply(
                &service,
                &next.id,
                edit(AddonEdit::Remove { id: rows[0].id }, false),
            )
            .await;
            assert_eq!(
                fs::read(next.game_dir.join("config/settings.txt")).unwrap(),
                &[3]
            );
        }
        previous = next;
    }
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
        .is_some_and(|note| note.contains("单独选择继承哪些集合")));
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

#[cfg(windows)]
#[tokio::test]
#[ignore = "requires two official GTNH client ZIPs"]
async fn gtnh_inherits_owned_layers_and_previews_its_large_txloader_tree() {
    use ylmcl_contract::{ImportModpackRequest, PackAddonSelection};
    let temp = tempfile::tempdir_in(std::env::var_os("YLMCL_ADDON_LAB").unwrap()).unwrap();
    let zip = |key: &str| PathBuf::from(std::env::var_os(key).expect(key));
    let old_zip = zip("YLMCL_GTNH_OLD");
    let new_zip = zip("YLMCL_GTNH_NEW");
    let service = app(&temp.path().join("data"));
    let request = |path| ImportModpackRequest {
        path,
        name: None,
        java: None,
        keep_repair_materials: Some(false),
        update_from: None,
    };
    let old = service
        .import_modpack(request(old_zip))
        .await
        .unwrap()
        .instance;
    let config = "config/txloader/load/extrautils/lang/ru_Ru.lang";
    let independent = "resourcepacks/ylmcl-inherited-test.zip";
    let locale = temp.path().join("locale.zip");
    package(
        &locale,
        &[
            (config, b"separate translation"),
            (independent, b"lower test resource"),
        ],
    );
    let a = &apply(
        &service,
        &old.id,
        edit(
            AddonEdit::Install {
                name: "GTNH test translation".into(),
                source: local(&locale, "", true),
            },
            true,
        ),
    )
    .await[0];
    let patch = temp.path().join("override.zip");
    package(
        &patch,
        &[(
            "pack.mcmeta",
            br#"{"pack":{"pack_format":1,"description":"YLMCL test"}}"#,
        )],
    );
    let b = &apply(
        &service,
        &old.id,
        edit(
            AddonEdit::Install {
                name: "GTNH test resource".into(),
                source: local(&patch, independent, false),
            },
            true,
        ),
    )
    .await[0];
    let upstream_b = fs::read(&patch).unwrap();
    fs::write(old.game_dir.join(independent), b"private outside change").unwrap();
    let preview = service
        .pack_update_preview(&old.id, new_zip.clone())
        .await
        .unwrap();
    let mut binding = preview.binding;
    binding.addons = Some(PackAddonSelection {
        offers: preview.addon_offers,
        cover: false,
    });
    let finish = service
        .import_modpack(ImportModpackRequest {
            update_from: Some(binding),
            ..request(new_zip)
        })
        .await
        .unwrap()
        .instance;
    let actual = service.addons(&finish.id).await.unwrap();
    assert_eq!(
        actual.iter().map(|x| &x.identity).collect::<Vec<_>>(),
        [&b.identity, &a.identity]
    );
    assert_eq!(actual[1].deployed, 0);
    assert_eq!(
        fs::read(finish.game_dir.join(independent)).unwrap(),
        upstream_b
    );
    assert_ne!(
        fs::read(finish.game_dir.join(config)).unwrap(),
        b"separate translation"
    );
    assert_eq!(
        fs::read(old.game_dir.join(independent)).unwrap(),
        b"private outside change"
    );
    apply(
        &service,
        &finish.id,
        edit(AddonEdit::Remove { id: actual[0].id }, false),
    )
    .await;
    assert_eq!(
        fs::read(finish.game_dir.join(independent)).unwrap(),
        b"lower test resource"
    );

    let review = service
        .preview_addon(
            &finish.id,
            edit(
                AddonEdit::Install {
                    name: "Large real tree, preview only".into(),
                    source: local(
                        &finish.game_dir.join("config/txloader"),
                        "qa-large-preview",
                        false,
                    ),
                },
                false,
            ),
        )
        .await
        .unwrap();
    assert!(review.token.is_some());
    assert!(review.write.len() > 9_000);
    assert!(!finish.game_dir.join("qa-large-preview").exists());
    println!("real_gtnh_large_preview_paths={}", review.write.len());
}
