use super::*;

#[test]
fn local_detach_preserves_files_and_saved_records_for_same_directory_reentry() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("manager");
    let one = tmp.path().join("one/server");
    let two = tmp.path().join("two/server");
    fs::create_dir(&data).unwrap();
    for root in [&one, &two] {
        fs::create_dir_all(root.join("world")).unwrap();
        fs::write(root.join("server.properties"), b"server-port=25566\n").unwrap();
        fs::write(root.join("world/level.dat"), b"unmodified world fixture").unwrap();
    }
    let svc = Service::new(data.clone());
    let register = |root: &Path| svc.dispatch(json!({"op":"register","root":root})).unwrap();
    let a = register(&one);
    let b = register(&two);
    assert_eq!(a["name"], b["name"]);
    assert_ne!(a["id"], b["id"]);
    let id = a["id"].as_str().unwrap();
    let server_record = data.join("servers").join(id);
    let rpc = |op: &str| svc.dispatch(json!({"op":op,"id":id}));
    let backup = svc
        .dispatch(json!({"op":"backup","id":id,"requestId":"ab".repeat(16)}))
        .unwrap();
    let before = svc
        .dispatch(json!({"op":"config","id":id,"target":"server.properties"}))
        .unwrap();
    svc.dispatch(json!({"op":"stageConfig","id":id,"target":"server.properties", "baseline":before["baseline"],
        "text":"server-port=25566\nmotd=keep this draft\n"})).unwrap();
    let draft = rpc("pending").unwrap();

    let scheduled = "12".repeat(32);
    store(
        &server_record.join("schedule.json"),
        &json!({"state":"waiting","at":now()+3600,"request":{"requestId":scheduled}}),
    )
    .unwrap();
    assert!(rpc("detach").unwrap_err().contains("计划"));
    assert_eq!(svc.dispatch(json!({"op":"list"})).unwrap(), json!([a, b]));
    svc.dispatch(json!({"op":"cancelSchedule","id":id,"scheduledRequest":scheduled}))
        .unwrap();
    let lease = FileLease::try_acquire(&server_record.join("registration.lease"), true)
        .unwrap()
        .unwrap();
    assert!(rpc("detach").unwrap_err().contains("准备副本"));
    drop(lease);

    rpc("detach").unwrap();
    assert_eq!(svc.dispatch(json!({"op":"list"})).unwrap(), json!([b]));
    assert_eq!(
        fs::read(one.join("server.properties")).unwrap(),
        b"server-port=25566\n"
    );
    assert_eq!(
        fs::read(one.join("world/level.dat")).unwrap(),
        b"unmodified world fixture"
    );
    assert_eq!(
        fs::read(two.join("world/level.dat")).unwrap(),
        b"unmodified world fixture"
    );
    assert!(server_record
        .join("backups")
        .join(backup["id"].as_str().unwrap())
        .is_dir());
    assert_eq!(register(&one), a);
    assert_eq!(rpc("pending").unwrap(), draft);
    assert_eq!(rpc("latestBackup").unwrap()["id"], backup["id"]);

    // A moved directory has no readable details, but its registration must
    // still be removable without discarding the old management archive.
    let moved = tmp.path().join("moved-server");
    fs::rename(&one, &moved).unwrap();
    assert!(rpc("details").is_err());
    assert_eq!(rpc("status").unwrap()["state"], "stopped");
    rpc("detach").unwrap();
    assert_eq!(
        fs::read(moved.join("world/level.dat")).unwrap(),
        b"unmodified world fixture"
    );
    assert!(server_record.join("maintenance/pending.json").is_file());
}
