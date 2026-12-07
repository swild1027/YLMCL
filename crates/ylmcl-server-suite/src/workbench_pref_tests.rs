use super::*;

#[test]
fn workbench_reset_and_shortcuts_do_not_overwrite_unrelated_preferences() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("manager");
    let root = tmp.path().join("server");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(root.join("server.properties"), "server-port=25567\n").unwrap();
    let svc = Service::new(data);
    let row = svc.dispatch(json!({"op":"register","root":root})).unwrap();
    let id = &row["id"];
    let read = || svc.dispatch(json!({"op":"preferences","id":id})).unwrap();
    let baseline = json!({"java":tmp.path().join("java.exe"),"jar":"keep.jar","jvmArgs":"-Xmx768M",
        "clients":["keep-client"],"commands":["say before"],
        "order":["showMaintenance","showWorlds","showBackups"],
        "showWorlds":false,"showBackups":false,"showMaintenance":true});
    svc.dispatch(json!({"op":"savePreferences","id":id,"preferences":baseline}))
        .unwrap();
    svc.dispatch(
        json!({"op":"savePreferences","id":id,"resetOverviewDisplay":true,
        "preferences":{"jar":"not-the-saved-target.jar","clients":[],"commands":[]}}),
    )
    .unwrap();
    let restored = read();
    for key in ["java", "jar", "jvmArgs", "clients", "commands"] {
        assert_eq!(restored[key], baseline[key], "reset changed {key}");
    }
    assert_eq!(
        restored["order"],
        json!(["showWorlds", "showBackups", "showMaintenance"])
    );
    for key in ["showWorlds", "showBackups", "showMaintenance"] {
        assert_eq!(restored[key], true);
    }

    let save = |expected: Value, commands: Value| {
        svc.dispatch(json!({
            "op":"savePreferences","id":id,"expectedCommands":expected,
            "preferences":{"commands":commands,"showWorlds":false,"clients":[]}
        }))
    };
    assert!(save(json!(["wrong"]), json!(["list"])).is_err());
    assert!(save(restored["commands"].clone(), json!(["list\nstop"])).is_err());
    assert_eq!(read(), restored);
    let commands = json!(["tellraw @a a|b", "list"]);
    save(restored["commands"].clone(), commands.clone()).unwrap();
    let mut expected = restored.clone();
    expected["commands"] = commands;
    assert_eq!(read(), expected);
    save(expected["commands"].clone(), json!([])).unwrap();
    assert_eq!(read()["commands"], json!([]));
}
