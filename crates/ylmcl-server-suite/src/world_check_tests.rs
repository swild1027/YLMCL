use super::*;

#[test]
fn trial_world_check_requires_readiness_and_keeps_other_runs_and_notes_separate() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("manager");
    let root = tmp.path().join("test-world");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(root.join("server.properties"), "server-port=25565\n").unwrap();
    let service = Service::new(data.clone());
    let row = service
        .dispatch(json!({"op":"register","root":root}))
        .unwrap();
    let id = row["id"].as_str().unwrap();
    let dir = data.join("servers").join(id);
    let output = dir.join("output");
    fs::create_dir_all(&output).unwrap();
    let seed_run =
        |generation: &str| {
            store(&dir.join("launch-evidence.json"), &json!({
            "generation": generation, "startedAt": 1_700_000_000, "java":"private-fixture.exe"
        })).unwrap();
        };
    let ready = |generation: &str| {
        store(
            &output.join(format!("{generation}-ready.json")),
            &json!(1_700_000_001),
        )
        .unwrap();
    };
    let record = |generation: &str, note: &str| {
        service.dispatch(json!({
            "op":"confirmWorldCheck", "id":id, "generation":generation, "note":note,
            "expectUnchecked":true
        }))
    };
    let status = |include: bool| {
        service
            .dispatch(json!({
                "op":"status", "id":id, "includeTrialEvidence":include
            }))
            .unwrap()
    };

    seed_run("1700000000000000");
    ready("1700000000000000");
    assert!(
        record("1700000000000000", "仅在本机测试").is_err(),
        "not a test copy yet"
    );
    store(
        &dir.join("clone.json"),
        &json!({"source":"test-fixture","backupId":"backup-1"}),
    )
    .unwrap();
    seed_run("1700000000000001");
    assert!(
        record("1700000000000001", "仅在本机测试").is_err(),
        "launch is not readiness"
    );
    assert!(status(false).get("trialEvidence").is_none());
    ready("1700000000000001");
    let before = status(true);
    assert_eq!(before["state"], "stopped");
    let projected = &before["trialEvidence"]["Ok"];
    assert_eq!(projected["readyAt"], 1_700_000_001);
    assert!(projected["checkedInGame"].is_null());
    assert!(projected.get("java").is_none());
    assert!(record("1700000000000001", " ").is_err());

    let note = record("1700000000000001", "  核对出生点\n核对建筑  ").unwrap();
    assert_eq!(note["note"], "核对出生点\n核对建筑");
    assert_eq!(
        record("1700000000000001", "核对出生点\n核对建筑").unwrap(),
        note
    );
    assert!(
        record("1700000000000001", "不应覆盖")
            .unwrap_err()
            .contains("保留原记录")
    );
    assert_eq!(status(true)["trialEvidence"]["Ok"]["checkedInGame"], note);

    seed_run("1700000000000002");
    ready("1700000000000002");
    assert!(record("1700000000000001", "不应跨运行写入").is_err());
    let later = status(true);
    assert_eq!(
        later["trialEvidence"]["Ok"]["generation"],
        "1700000000000002"
    );
    assert!(later["trialEvidence"]["Ok"]["checkedInGame"].is_null());
    assert_eq!(
        read_optional(&output.join("1700000000000001-checked.json")).unwrap(),
        note
    );
}
