use super::*;

fn plugin(path: &Path, version: u8) {
    let mut jar = zip::ZipWriter::new(fs::File::create(path).unwrap());
    jar.start_file("plugin.yml", zip::write::SimpleFileOptions::default())
        .unwrap();
    write!(jar, "name: Trial\nmain: test.Trial\nversion: '{version}'\n").unwrap();
    jar.finish().unwrap();
}

#[test]
fn reviewed_trial_promotion_stages_one_file_and_preserves_live_files_and_competing_drafts() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("manager");
    let live = tmp.path().join("live");
    let trial = tmp.path().join("trial");
    let rel = "plugins/Trial/config.yml";
    let jar = "plugins/Trial.jar";
    fs::create_dir(&data).unwrap();
    fs::create_dir_all(live.join("plugins/Trial")).unwrap();
    fs::write(live.join("server.properties"), "server-port=25565\n").unwrap();
    fs::write(live.join(rel), "colour: green\n").unwrap();
    plugin(&live.join(jar), 1);
    let original_jar = fs::read(live.join(jar)).unwrap();

    let service = Service::new(data);
    let row = service
        .dispatch(json!({"op":"register","root":live}))
        .unwrap();
    let id = row["id"].as_str().unwrap();
    let backup = service
        .dispatch(json!({"op":"backup","id":id,"requestId":"01".repeat(16)}))
        .unwrap();
    service.dispatch(json!({"op":"savePreferences","id":id,"expectedClients":[],"preferences":{"clients":["paired"]}})).unwrap();
    service.dispatch(json!({"op":"saveServerRequirements","id":id,"requestId":"ea".repeat(16),"requirements":[{"mod_id":"original"}]})).unwrap();
    let clone = service.dispatch(json!({
        "op":"clone", "id":id, "backupId":backup["id"], "destination":trial, "requestId":"02".repeat(16)
    })).unwrap();
    let review = |server: &Value| {
        service
            .dispatch(json!({"op":"clientReview","id":server,"client":"paired"}))
            .unwrap()
    };
    let copy = review(&clone["id"]);
    assert_eq!(copy["trial"], true);
    assert_eq!(copy["declaration"]["requirements"][0]["mod_id"], "original");
    assert!(copy["declaration"].get("serverId").is_none());
    service.dispatch(json!({"op":"saveServerRequirements","id":clone["id"],"requestId":"eb".repeat(16),"requirements":[{"mod_id":"testonly"}]})).unwrap();
    assert_eq!(
        review(&row["id"])["declaration"]["requirements"][0]["mod_id"],
        "original"
    );
    assert!(service
        .dispatch(json!({"op":"clientReview","id":id,"client":"unrelated"}))
        .is_err());
    let revision = || {
        service
            .dispatch(json!({"op":"promotionDraft","id":id}))
            .unwrap()["revision"]
            .clone()
    };
    let promote = |target: &str, draft: Value, run: u8| {
        service.dispatch(json!({
            "op":"promote", "id":id, "cloneId":clone["id"], "target":target,
            "draftRevision":draft, "requestId":format!("{run:02x}").repeat(16)
        }))
    };

    fs::write(trial.join(rel), "colour: blue\n").unwrap();
    plugin(&trial.join(jar), 2);
    let before = revision();
    let staged = promote(rel, before.clone(), 3).unwrap();
    assert_eq!(staged.as_array().unwrap().len(), 1);
    assert_eq!(staged[0]["after"], "colour: blue\n");
    assert_eq!(
        promote(rel, before.clone(), 3).unwrap(),
        staged,
        "lost replies can repeat the same intent"
    );

    fs::write(trial.join(rel), "colour: red\n").unwrap();
    assert!(promote(jar, before, 4).unwrap_err().contains("草稿已变化"));
    assert!(promote(rel, revision(), 5)
        .unwrap_err()
        .contains("不会覆盖"));
    assert!(promote("server.properties", revision(), 6)
        .unwrap_err()
        .contains("端口"));
    let lease = FileLease::try_acquire(&trial.join(".ylmcl-server.lease"), false)
        .unwrap()
        .unwrap();
    assert!(promote(jar, revision(), 7)
        .unwrap_err()
        .contains("停止测试副本"));
    drop(lease);

    let staged = promote(jar, revision(), 8).unwrap();
    assert_eq!(staged.as_array().unwrap().len(), 2);
    let snapshot = review(&row["id"]);
    assert_eq!(snapshot["changes"], 2);
    assert_eq!(
        snapshot["declaration"]["requirements"][0]["mod_id"],
        "original"
    );
    assert!(!snapshot.to_string().contains("colour"));
    assert_eq!(
        review(&clone["id"])["declaration"]["requirements"][0]["mod_id"],
        "testonly"
    );
    assert_eq!(staged[0]["after"], "colour: blue\n");
    assert_eq!(staged[1]["version"], "2");
    assert_eq!(fs::read(live.join(jar)).unwrap(), original_jar);
    assert_eq!(fs::read(live.join(rel)).unwrap(), b"colour: green\n");
    assert_eq!(fs::read(trial.join(rel)).unwrap(), b"colour: red\n");
}
