use serde_json::{json, Value};
use std::{fs, path::Path};
use tempfile::TempDir;
use ylmcl_app::{AppConfig, AppService, LaunchTestHook};
use ylmcl_contract::CreateInstanceRequest;

async fn tool(service: &AppService, req: Value) -> Value {
    let req = serde_json::from_value(req).unwrap();
    serde_json::to_value(service.player_tool(req).await.unwrap()).unwrap()["value"].clone()
}
fn setup() -> (TempDir, AppService, String, std::path::PathBuf) {
    setup_with_memory(None)
}

fn setup_with_memory(memory_mb: Option<i32>) -> (TempDir, AppService, String, std::path::PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let hook = if cfg!(windows) {
        LaunchTestHook {
            program: "cmd.exe".into(),
            args: vec![
                "/d".into(),
                "/c".into(),
                "if exist mods\\suspect.jar (exit /b 7) else (exit /b 0)".into(),
            ],
        }
    } else {
        LaunchTestHook {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "test ! -f mods/suspect.jar".into()],
        }
    };
    let service = AppService::new(AppConfig {
        data_dir: Some(temp.path().into()),
        launch_test_hook: Some(hook),
        ..Default::default()
    })
    .unwrap();
    let mut request = CreateInstanceRequest::new("原始游戏", "1.20.1");
    request.memory_mb = memory_mb;
    let i = service.create_instance(request).unwrap();
    let dir = i.game_dir.join("versions/1.20.1");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("1.20.1.json"),
        serde_json::to_vec(
            &json!({"id":"1.20.1","mainClass":"test.Main","assets":"legacy","type":"release"}),
        )
        .unwrap(),
    )
    .unwrap();
    fs::write(dir.join("1.20.1.jar"), b"fixture client").unwrap();
    fs::create_dir_all(i.game_dir.join("mods")).unwrap();
    let mut jar =
        zip::ZipWriter::new(fs::File::create(i.game_dir.join("mods/suspect.jar")).unwrap());
    jar.start_file(
        "fabric.mod.json",
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )
    .unwrap();
    std::io::Write::write_all(&mut jar,br#"{"schemaVersion":1,"id":"suspect","name":"Suspect","version":"1.0","environment":"client"}"#).unwrap();
    jar.finish().unwrap();
    (temp, service, i.id, i.game_dir)
}
// Independent Anvil fixture: raw compound, negative X in the last location slot of r.-1.0.mca.
fn chest(root: &Path, count: u8) {
    fn name(out: &mut Vec<u8>, tag: u8, key: &str) {
        out.push(tag);
        out.extend_from_slice(&(key.len() as u16).to_be_bytes());
        out.extend_from_slice(key.as_bytes());
    }
    fn string(out: &mut Vec<u8>, key: &str, value: &str) {
        name(out, 8, key);
        out.extend_from_slice(&(value.len() as u16).to_be_bytes());
        out.extend_from_slice(value.as_bytes());
    }
    let mut nbt = vec![10, 0, 0];
    name(&mut nbt, 9, "block_entities");
    nbt.extend_from_slice(&[10, 0, 0, 0, 1]);
    for (key, v) in [("x", -1i32), ("y", 70), ("z", 1)] {
        name(&mut nbt, 3, key);
        nbt.extend_from_slice(&v.to_be_bytes());
    }
    string(&mut nbt, "id", "minecraft:chest");
    name(&mut nbt, 9, "Items");
    nbt.extend_from_slice(&[10, 0, 0, 0, 1]);
    string(&mut nbt, "id", "minecraft:diamond");
    name(&mut nbt, 1, "Count");
    nbt.extend_from_slice(&[count, 0, 0, 0]);
    let mut region = vec![0; 12288];
    region[31 * 4..32 * 4].copy_from_slice(&[0, 0, 2, 1]);
    region[8192..8196].copy_from_slice(&(nbt.len() as u32 + 1).to_be_bytes());
    region[8196] = 3;
    region[8197..8197 + nbt.len()].copy_from_slice(&nbt);
    fs::create_dir_all(root.join("region")).unwrap();
    fs::write(root.join("region/r.-1.0.mca"), region).unwrap();
}
#[tokio::test]
async fn trial_card_and_minimal_report_never_write_through_to_original() {
    // This compares Mod behavior. An auto-sized heap can legitimately
    // change between launches when other test jobs are using memory.
    let (temp, service, id, game) = setup_with_memory(Some(2048));
    let world = game.join("saves/old");
    chest(&world, 7);
    let point = json!({"dimension":"minecraft:overworld","x":-1,"y":70,"z":1});
    let card=tool(&service,json!({"op":"save_card","instance_id":id,"world":"old","id":"factory","title":"开服检查","checks":[{"kind":"container","point":point},{"kind":"manual","point":point,"description":"传送带在动"}]})).await;
    assert_eq!(card["expected"][0]["items"]["minecraft:diamond"], 7);
    let row = service
        .list_local_mods(ylmcl_contract::ListLocalModsRequest {
            instance_id: id.clone(),
        })
        .unwrap()
        .rows
        .remove(0);
    let make = |key: &str, change: Value| json!({"op":"create_trial","spec":{"request_id":key,"instance_id":id,"world":"old","change":change}});
    let a = tool(&service, make("base", Value::Null)).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let changed = make(
        "candidate",
        json!({"action":"disable_mod","row_id":row.row_id}),
    );
    let b = tool(&service, changed.clone()).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(tool(&service, changed).await["id"], b);
    assert!(game.join("mods/suspect.jar").is_file());
    let compare = json!({"op":"check_world","instance_id":id,"card_id":"factory","trial_id":b});
    let check = tool(&service, compare.clone()).await;
    assert_eq!(check["results"][0]["state"], "passed");
    assert_eq!(check["results"][1]["state"], "manual");
    tool(&service,json!({"op":"review_world","trial_id":b,"card_id":"factory","index":1,"passed":true,"note":"人工记录"})).await;
    assert_eq!(
        tool(&service, compare.clone()).await["results"][1]["state"],
        "player_confirmed"
    );
    let copy = service.instance(&b).unwrap();
    chest(&copy.game_dir.join("saves/old"), 9);
    let check = tool(&service, compare.clone()).await;
    assert_eq!(check["results"][0]["state"], "changed");
    assert_eq!(check["results"][1]["state"], "manual");
    assert_eq!(
        tool(
            &service,
            json!({"op":"check_world","instance_id":id,"card_id":"factory","trial_id":a})
        )
        .await["results"][0]["observed"]["items"]["minecraft:diamond"],
        7
    );
    chest(&copy.game_dir.join("saves/old"), 7); // Restore the deliberate edit to the template before measuring.
    let report = json!({"op":"trial_report","baseline_id":a,"variant_id":b});
    for trial in [&a, &b] {
        for i in 0..2 {
            let run = tool(
                &service,
                json!({"op":"run_trial","trial_id":trial,"timeout_ms":3000}),
            )
            .await;
            assert_eq!(run["exit_code"], if trial == &a { 7 } else { 0 }, "{run}");
            assert_ne!(run["run_instance_id"], trial.as_str());
            // Each sampling run is writable; a changed world must not become the next run's initial condition.
            let actual = service
                .instance(run["run_instance_id"].as_str().unwrap())
                .unwrap();
            chest(&actual.game_dir.join("saves/old"), 19);
            let profiles = actual.game_dir.join("debug/profiling");
            fs::create_dir_all(&profiles).unwrap();
            let mut zip =
                zip::ZipWriter::new(fs::File::create(profiles.join("recording.zip")).unwrap());
            zip.start_file(
                "server/metrics/ticking.csv",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            std::io::Write::write_all(&mut zip, b"@tick,ticktime\n1,2000000\n2,10500000\n")
                .unwrap();
            zip.finish().unwrap();
            let sample=tool(&service,json!({"op":"capture_metric","trial_id":trial,"run":run["attempt_id"],"scenario":"factory","warm":true,"metric":"server_tick"})).await;
            assert_eq!(sample["stats"]["p99_ms"], 10.5);
            let csv = temp.path().join(format!("run-{trial}-{i}.csv"));
            fs::write(
                &csv,
                format!(
                    "ProcessID,MsBetweenPresents\n99999999,999\n{},12\n{},{}\n",
                    run["pid"],
                    run["pid"],
                    if trial == &a { 29 + i } else { 16 + i }
                ),
            )
            .unwrap();
            tool(&service,json!({"op":"capture_metric","trial_id":trial,"run":run["attempt_id"],"scenario":"factory","warm":true,"metric":"frame_time","csv":csv})).await;
        }
    }
    let outcome = tool(&service, report).await;
    assert_eq!(outcome["baseline"].as_array().unwrap().len(), 2);
    assert!(
        outcome["conclusion"].as_str().unwrap().contains("正常退出"),
        "{outcome}"
    );
    let measured=tool(&service,json!({"op":"compare_metrics","baseline_id":a,"variant_id":b,"scenario":"factory","metric":"frame_time","warm":true})).await;
    assert_eq!(measured["median_run_p99_delta_ms"], -13.0);
    chest(&copy.game_dir.join("saves/old"), 10);
    tool(
        &service,
        json!({"op":"run_trial","trial_id":b,"timeout_ms":3000}),
    )
    .await;
    let drift = tool(
        &service,
        json!({"op":"trial_report","baseline_id":a,"variant_id":b}),
    )
    .await;
    assert!(drift["conclusion"].as_str().unwrap().contains("漂移"));
}

#[tokio::test]
async fn undo_must_not_delete_a_new_games_identical_shader_preferences() {
    let (_temp, service, id, game) = setup();
    let cfg = game.join("optionsshaders.txt");
    let request = |op: &str| json!({"op":op,"id":"shader-owner","instance_id":id});
    let mut begin = request("begin_environment_edit");
    begin["target"] = json!("optifine_selection");
    tool(&service, begin).await;
    fs::write(&cfg, b"shaderPack=aurora").unwrap();
    tool(&service, request("seal_environment_edit")).await;
    let original = game.with_file_name("original-tree");
    fs::rename(&game, &original).unwrap();
    fs::create_dir_all(game.join("mods")).unwrap();
    fs::copy(
        original.join("mods/suspect.jar"),
        game.join("mods/suspect.jar"),
    )
    .unwrap();
    fs::write(&cfg, b"shaderPack=aurora").unwrap();
    let mut undo = request("undo_environment_edit");
    undo["apply"] = json!(true);
    let result = service
        .player_tool(serde_json::from_value(undo.clone()).unwrap())
        .await;
    assert_eq!(
        fs::read(&cfg).ok().as_deref(),
        Some(b"shaderPack=aurora".as_slice())
    );
    assert!(result.is_err());
    fs::rename(&game, game.with_file_name("replacement")).unwrap();
    fs::rename(&original, &game).unwrap();
    assert_eq!(tool(&service, undo).await["state"], "undone");
    assert!(!cfg.exists());
}

#[tokio::test]
async fn environment_undo_preserves_world_and_rejects_unrelated_rewrites() {
    let (_temp, service, id, game) = setup();
    let cfg = game.join("optionsshaders.txt");
    fs::write(&cfg, b"shaderPack=off").unwrap();
    let ask = |op: &str, apply: bool| {
        let mut q = json!({"op":op,"id":"before-shader","instance_id":id});
        if op == "undo_environment_edit" {
            q["apply"] = json!(apply);
        }
        q
    };
    tool(&service,json!({"op":"begin_environment_edit","id":"before-shader","instance_id":id,"target":"optifine_selection"})).await;
    fs::write(&cfg, b"shaderPack=aurora").unwrap();
    tool(&service, ask("seal_environment_edit", false)).await;
    chest(&game.join("saves/old"), 9);
    fs::write(&cfg, b"shaderPack=someone-else").unwrap();
    assert_eq!(
        tool(&service, ask("undo_environment_edit", true)).await["state"],
        "conflict"
    );
    assert_eq!(fs::read(&cfg).unwrap(), b"shaderPack=someone-else");
    fs::write(&cfg, b"shaderPack=aurora").unwrap();
    assert_eq!(
        tool(&service, ask("undo_environment_edit", true)).await["state"],
        "undone"
    );
    assert_eq!(fs::read(cfg).unwrap(), b"shaderPack=off");
    assert!(game.join("saves/old/region/r.-1.0.mca").is_file());
}
#[tokio::test]
async fn mod_undo_uses_existing_toggle_and_requires_a_trial_if_the_world_moved_on() {
    let (_temp, service, id, root) = setup();
    let row = service
        .list_local_mods(ylmcl_contract::ListLocalModsRequest {
            instance_id: id.clone(),
        })
        .unwrap()
        .rows
        .remove(0);
    let enable = |enabled| ylmcl_contract::SetLocalModEnabledRequest {
        instance_id: id.clone(),
        row_id: row.row_id.clone(),
        enabled,
    };
    for (key, change_world) in [("same-world", false), ("changed-world", true)] {
        let begin = json!({"op":"begin_environment_edit","instance_id":id,"id":key,"target":{"mod_enabled":{"row_id":row.row_id}}});
        tool(&service, begin.clone()).await;
        service.set_local_mod_enabled(enable(false)).unwrap();
        tool(
            &service,
            json!({"op":"seal_environment_edit","instance_id":id,"id":key}),
        )
        .await;
        assert_eq!(tool(&service, begin).await["state"], "sealed");
        if change_world {
            chest(&root.join("saves/new"), 7);
        }
        let undo = tool(
            &service,
            json!({"op":"undo_environment_edit","instance_id":id,"id":key,"apply":true}),
        )
        .await;
        assert_eq!(
            undo["state"],
            if change_world {
                "trial_required"
            } else {
                "undone"
            }
        );
        assert_eq!(root.join("mods/suspect.jar").is_file(), !change_world);
    }
}
#[tokio::test]
async fn pin_and_server_requirements_follow_instance_and_evidence() {
    let (temp, service, id, _) = setup();
    let image = temp.path().join("frame.png");
    {
        let mut encoder = png::Encoder::new(fs::File::create(&image).unwrap(), 1, 1);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[3, 47, 128])
            .unwrap();
    }
    let q = json!({"op":"pin_moment","instance_id":id,"id":"bridge","note":"桥接好了","screenshot":image});
    assert!(tool(&service, q.clone()).await["image_digest"].is_string());
    assert_eq!(tool(&service, q).await["note"], "桥接好了");
    fs::remove_file(image).unwrap();
    assert!(
        tool(
            &service,
            json!({"op":"moment_image","instance_id":id,"id":"bridge"})
        )
        .await
        .as_array()
        .unwrap()
        .len()
            > 16
    );
    let local = service.play_checklist(&id).unwrap();
    let text = serde_json::to_string(&local).unwrap();
    let join=tool(&service,json!({"op":"compare_for_server","local":text,"friend":text,"requirements":[{"mod_id":"suspect","version":"1.0"},{"mod_id":"missing"}]})).await;
    assert_eq!(join["declarations_satisfied"], json!(["suspect"]));
    assert_eq!(join["required_changes"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn dependency_groups_test_the_combination_and_leave_the_original_alone() {
    let (tmp, _, id, root) = setup();
    fs::rename(
        root.join("mods/suspect.jar"),
        root.join("mods/suspect.jar.disabled"),
    )
    .unwrap();
    let hook = if cfg!(windows) {
        LaunchTestHook {
            program: "cmd.exe".into(),
            args: vec![
                "/d".into(),
                "/c".into(),
                "if exist mods\\a.jar (if exist mods\\b.jar (exit /b 7)) & exit /b 0".into(),
            ],
        }
    } else {
        LaunchTestHook {
            program: "/bin/sh".into(),
            args: vec![
                "-c".into(),
                "if test -f mods/a.jar && test -f mods/b.jar; then exit 7; fi".into(),
            ],
        }
    };
    let app = AppService::new(AppConfig {
        data_dir: Some(tmp.path().into()),
        launch_test_hook: Some(hook),
        ..Default::default()
    })
    .unwrap();
    for (name, deps) in [
        ("a", json!({"support":"*"})),
        ("b", json!({})),
        ("support", json!({})),
    ] {
        let mut jar =
            zip::ZipWriter::new(fs::File::create(root.join(format!("mods/{name}.jar"))).unwrap());
        jar.start_file(
            "fabric.mod.json",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        serde_json::to_writer(
            &mut jar,
            &json!({"schemaVersion":1,"id":name,"name":name,"version":"1","depends":deps}),
        )
        .unwrap();
        jar.finish().unwrap();
    }
    let rows = app
        .list_local_mods(ylmcl_contract::ListLocalModsRequest {
            instance_id: id.clone(),
        })
        .unwrap()
        .rows;
    let keys: Vec<_> = ["support.jar", "a.jar"]
        .iter()
        .map(|name| {
            rows.iter()
                .find(|r| r.file_name == *name)
                .unwrap()
                .row_id
                .clone()
        })
        .collect();
    let result = app
        .set_local_mods_enabled(&id, None, &keys[..1], false)
        .unwrap();
    assert!(result.outcomes[0]
        .result
        .as_ref()
        .unwrap()
        .iter()
        .any(|m| m.contains("a.jar") && m.contains("support")));
    app.set_local_mods_enabled(&id, None, &keys, true).unwrap();
    let result = app.set_local_mods_enabled(&id, None, &keys, false).unwrap();
    assert!(result
        .outcomes
        .iter()
        .all(|r| r.result.as_ref().unwrap().is_empty()));
    app.set_local_mods_enabled(&id, None, &keys, true).unwrap();
    fs::create_dir_all(root.join("global_packs")).unwrap();
    fs::write(root.join("global_packs/required.json"), "fixture").unwrap();
    let remove = || app.local_mod_remove_preview(&id, &keys[0]).unwrap();
    assert!(remove()
        .dependency_warnings
        .iter()
        .any(|m| m.contains("support")));
    let candidates = json!(["a.jar", "b.jar"]);
    let plan = tool(
        &app,
        json!({"op":"plan_mod_trials","instance_id":id,"candidates":candidates}),
    )
    .await;
    assert_eq!(
        plan["plan"]["groups"][0]["active"],
        json!(["a.jar", "support.jar"])
    );
    for (tag, idx, code) in [
        ("full", None, 7),
        ("half-a", Some(0), 0),
        ("half-b", Some(1), 0),
    ] {
        let t=tool(&app,json!({"op":"create_trial","spec":{"instance_id":id,"request_id":tag,"change":{"action":"mod_group","candidates":candidates,"token":plan["token"],"group":idx}}})).await;
        let r = tool(
            &app,
            json!({"op":"run_trial","trial_id":t["id"],"timeout_ms":5000}),
        )
        .await;
        assert_eq!(r["exit_code"], code, "{r}");
    }
    assert!(root.join("mods/b.jar").is_file());
    fs::create_dir_all(root.join("config")).unwrap();
    fs::write(root.join("config/drift.toml"), "changed=true").unwrap();
    let updated = tool(
        &app,
        json!({"op":"plan_mod_trials","instance_id":id,"candidates":candidates}),
    )
    .await;
    assert_ne!(updated["token"], plan["token"]);
    fs::remove_file(root.join("config/drift.toml")).unwrap();
    fs::copy(root.join("mods/a.jar"), root.join("mods/new.jar")).unwrap();
    let stale=serde_json::from_value(json!({"op":"create_trial","spec":{"instance_id":id,"request_id":"stale","change":{"action":"mod_group","candidates":candidates,"token":plan["token"],"group":0}}})).unwrap();
    assert!(app.player_tool(stale).await.is_err());
    let preview = remove();
    let removed = app
        .remove_local_mod(ylmcl_contract::RemoveLocalModRequest {
            instance_id: id.clone(),
            row_id: keys[0].clone(),
            confirmation: preview.confirmation,
        })
        .unwrap();
    assert_eq!(preview.dependency_warnings, removed.dependency_warnings);
}

#[tokio::test]
async fn an_unattributed_mod_is_never_bundled_or_turned_into_a_guessed_download() {
    let (dir, app, id, _) = setup();
    let preview = app.environment_recipe(&id).await.unwrap();
    assert!(preview.index["files"].as_array().unwrap().is_empty());
    assert_eq!(preview.manual.len(), 1);
    let file = dir.path().join("friends.mrpack");
    app.export_environment_recipe(&id, &preview.token, &file)
        .await
        .unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&file).unwrap()).unwrap();
    assert_eq!(zip.len(), 2);
    let notice = AppService::pack_manual_notice(&file).unwrap();
    assert!(notice.contains("手动取得 1"));
    let receiver = tempfile::tempdir().unwrap();
    let second = AppService::new(AppConfig {
        data_dir: Some(receiver.path().into()),
        ..Default::default()
    })
    .unwrap();
    let imported = second
        .import_modpack(ylmcl_contract::ImportModpackRequest {
            path: file.clone(),
            name: None,
            java: None,
            keep_repair_materials: Some(false),
            update_from: None,
        })
        .await
        .unwrap();
    assert_eq!(imported.manual_notice.as_ref(), Some(&notice));
    assert_eq!(imported.managed_files, 0);
    let index: Value =
        serde_json::from_reader(zip.by_name("modrinth.index.json").unwrap()).unwrap();
    assert!(ylmcl_core::parse_index(&index).unwrap().files.is_empty());
    assert!(!serde_json::to_string(&preview)
        .unwrap()
        .contains("suspect.jar"));
    assert!(app
        .export_environment_recipe(&id, &preview.token, &file)
        .await
        .is_err());
}
