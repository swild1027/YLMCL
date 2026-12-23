use super::*;
use std::io::Write;
use ylmcl_contract::CreateInstanceRequest;
struct Pair {
    _temp: tempfile::TempDir,
    app: AppService,
    from: String,
    to: String,
    a: PathBuf,
    b: PathBuf,
}
impl Pair {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let app = AppService::new(crate::AppConfig {
            data_dir: Some(tmp.path().to_owned()),
            ..Default::default()
        })
        .unwrap();
        let make = |version: &str| {
            let i = app
                .create_instance(CreateInstanceRequest::new("同名游戏", version))
                .unwrap();
            let p = i.game_dir;
            fs::create_dir_all(p.join("config")).unwrap();
            fs::create_dir_all(p.join("mods")).unwrap();
            for id in [
                "malilib",
                "litematica",
                "tweakeroo",
                "minihud",
                "itemscroller",
            ] {
                let mut z = zip::ZipWriter::new(
                    fs::File::create_new(p.join(format!("mods/{id}.jar"))).unwrap(),
                );
                z.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
                    .unwrap();
                write!(z,"{}",serde_json::json!({"schemaVersion":1,"id":id,"name":id,"version":"1.0","environment":"client"})).unwrap();
                z.finish().unwrap();
            }
            (i.id, p)
        };
        let (from, a) = make("1.21.4");
        let (to, b) = make("26.3");
        fs::write(a.join("options.txt"),"key_key.jump:key.keyboard.j\nkey_key.inventory:key.keyboard.k\nkey_key.unknown:key.keyboard.f\n").unwrap();
        fs::write(b.join("options.txt"),"lang:zh_cn\r\nkey_key.jump:key.keyboard.space\r\nkey_key.inventory:key.keyboard.e\r\ncustom:foo:bar\r\n").unwrap();
        Self {
            _temp: tmp,
            app,
            from,
            to,
            a,
            b,
        }
    }
    fn preview(&self) -> Review {
        self.app.preview_keys(&self.from, &self.to).unwrap()
    }
    fn apply(&self, r: &Review) -> Result<()> {
        self.app.apply_keys(r, &(0..r.rows().len()).collect(), true)
    }
}
#[test]
fn migration_is_atomic_preserves_bytes_and_undo_survives_restart() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _enter = rt.enter();
    let p = Pair::new();
    let configs = [
        (
            "litematica",
            r#"{"Hotkeys":{"openGuiMainMenu":{"keys":"H"},"easyPlaceUseKey":{"keys":"LEFT_ALT,BUTTON_2"}}}"#,
            r#"{ "Hotkeys": {"openGuiMainMenu": { "keys":"M", "settings":{"context":"GUI"} }, "easyPlaceUseKey":{"keys":"X"}},"unknown":1.230000000000000000007 }"#,
        ),
        (
            "tweakeroo",
            r#"{"TweakHotkeys":{"tweakFreeCamera":{"keys":"V"}},"Generic":{"example":{"hotkey":{"keys":"H"},"enabled":true}}}"#,
            r#"{"TweakHotkeys":{"tweakFreeCamera":{"keys":"B"}},"Generic":{"example":{"hotkey":{"keys":"G"},"enabled":false}},"TweakToggles":{"tweakFreeCamera":false}}"#,
        ),
        (
            "itemscroller",
            r#"{"Hotkeys":{"move":"V"}}"#,
            r#"{"Hotkeys":{"move":"X"}}"#,
        ),
        (
            "minihud",
            r#"{"InfoHotkeys":{"x":{"keys":"K"}}}"#,
            r#"{"InfoHotkeys":{"x":{"keys":"Z"}}}"#,
        ),
        (
            "malilib",
            r#"{"Generic":{"openGuiConfigs":{"keys":"B,C"}}}"#,
            r#"{"Generic":{"openGuiConfigs":{"keys":"A,C"}}}"#,
        ),
    ];
    for (name, left, right) in configs {
        let path = format!("config/{name}.json");
        fs::write(p.a.join(&path), left).unwrap();
        fs::write(p.b.join(&path), right).unwrap();
    }
    let old = fs::read(p.b.join("options.txt")).unwrap();
    let save = p.b.join("saves/岛/level.dat");
    fs::create_dir_all(save.parent().unwrap()).unwrap();
    fs::write(&save, "player").unwrap();
    let r = p.preview();
    assert_eq!(r.rows.len(), 9);
    assert_eq!(r.skipped(), 1);
    assert!(p
        .app
        .apply_keys(&r, &(0..r.rows.len()).collect(), false)
        .is_err());
    p.apply(&r).unwrap();
    assert_eq!(fs::read_to_string(p.b.join("options.txt")).unwrap(), "lang:zh_cn\r\nkey_key.jump:key.keyboard.j\r\nkey_key.inventory:key.keyboard.k\r\ncustom:foo:bar\r\n");
    let lit = fs::read_to_string(p.b.join("config/litematica.json")).unwrap();
    assert_eq!(
        lit,
        configs[0]
            .2
            .replace("\"M\"", "\"H\"")
            .replace("\"X\"", "\"LEFT_ALT,MOUSE_RIGHT\"")
    );
    let tw = fs::read_to_string(p.b.join("config/tweakeroo.json")).unwrap();
    assert_eq!(
        tw,
        configs[1]
            .2
            .replace("\"G\"", "\"H\"")
            .replace("\"B\"", "\"V\"")
    );
    assert!(p.apply(&r).is_err());
    let fresh = AppService::new(crate::AppConfig {
        data_dir: Some(p._temp.path().to_owned()),
        ..Default::default()
    })
    .unwrap();
    let undo = fresh.key_undo(&p.to).unwrap().unwrap();
    assert_eq!(undo.count(), 9);
    fs::write(p.b.join("config/litematica.json"), "{}").unwrap();
    assert!(fresh.undo_keys(&undo).is_err());
    assert_ne!(fs::read(p.b.join("options.txt")).unwrap(), old);
    fs::write(p.b.join("config/litematica.json"), lit).unwrap();
    fresh.undo_keys(&undo).unwrap();
    assert!(fresh.key_undo(&p.to).unwrap().is_none());
    assert_eq!(fs::read(p.b.join("options.txt")).unwrap(), old);
    for (name, left, right) in configs {
        let path = format!("config/{name}.json");
        assert_eq!(fs::read_to_string(p.a.join(&path)).unwrap(), left);
        assert_eq!(fs::read_to_string(p.b.join(&path)).unwrap(), right);
    }
    assert_eq!(fs::read_to_string(save).unwrap(), "player");
}

#[test]
fn changed_source_target_lease_and_directory_are_rechecked() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _enter = rt.enter();
    let p = Pair::new();
    let r = p.preview();
    let a = p.a.join("options.txt");
    let b = p.b.join("options.txt");
    let original = fs::read(&b).unwrap();
    let source = fs::read(&a).unwrap();
    fs::write(&a, b"changed").unwrap();
    assert!(p.apply(&r).is_err());
    fs::write(&a, &source).unwrap();
    fs::write(&b, b"edited").unwrap();
    assert!(p.apply(&r).is_err());
    assert_eq!(fs::read(&b).unwrap(), b"edited");
    fs::write(&b, &original).unwrap();
    let game = instances::load(p._temp.path(), &p.to).unwrap();
    let lock = runtime::GameWriteGuard::acquire(
        &p.app.coordination,
        runtime::SessionScope::for_instance(&game),
        runtime::BusyOwner::Config("busy".into()),
    )
    .unwrap();
    assert!(p.apply(&r).is_err());
    drop(lock);
    let other = p.b.with_file_name("held");
    fs::rename(&p.b, &other).unwrap();
    fs::create_dir(&p.b).unwrap();
    fs::write(&b, &original).unwrap();
    assert!(p.apply(&r).is_err());
    assert_eq!(fs::read(&b).unwrap(), original);
    fs::hard_link(&b, p.b.join("another")).unwrap();
    assert!(p.app.preview_keys(&p.from, &p.to).is_err());
}
#[test]
fn unknown_chords_and_duplicate_keys_fail_closed() {
    assert!(logic::normalize(File::Litematica, "V,UNRECOGNIZED").is_none());
    assert!(logic::normalize(File::Litematica, "V,").is_none());
    assert!(logic::normalize(File::Options, "key.keyboard.j:SHIFT").is_none());
    assert!(parse::read(File::Options, "key_test:a\nkey_test:b").is_err());
    assert!(parse::read(
        File::Tweakeroo,
        r#"{"TweakHotkeys":{"a":{"keys":"A","keys":"B"}}}"#
    )
    .is_err());
    let p = Pair::new();
    fs::remove_file(p.b.join("options.txt")).unwrap();
    assert!(p.preview().rows.is_empty());
    assert!(!p.b.join("options.txt").exists());
}

#[test]
fn conflict_scope_unbinding_and_unknown_combos_are_not_silent() {
    let p = Pair::new();
    let left = r#"{"Hotkeys":{"openGuiMainMenu":{"keys":"J"},"openGuiSettings":{"keys":""},"pickBlockFirst":{"keys":"SHIFT_OLD,X"},"openGuiMaterialList":{"keys":"G","settings":{"context":"GUI"}},"layerNext":{"keys":"G","settings":{"context":"INGAME"}},"newName":{"keys":"P"}}}"#;
    let right = r#"{"Hotkeys":{"openGuiMainMenu":{"keys":"M"},"openGuiSettings":{"keys":"M,C"},"pickBlockFirst":{"keys":"V"},"openGuiMaterialList":{"keys":"M,L","settings":{"context":"GUI"}},"layerNext":{"keys":"PAGE_UP","settings":{"context":"INGAME"}},"onlyTarget":{"keys":"Z"}}}"#;
    fs::write(p.a.join("config/litematica.json"), left).unwrap();
    fs::write(p.b.join("config/litematica.json"), right).unwrap();
    let r = p.preview();
    let ix = |name: &str| r.rows().iter().position(|a| a.action.2 == name).unwrap();
    let chosen = r.suggested();
    assert!(!chosen.contains(&ix("openGuiSettings")));
    assert!(!chosen.contains(&ix("openGuiMainMenu")));
    assert!(!chosen.contains(&ix("key_key.jump")));
    assert!(chosen.contains(&ix("openGuiMaterialList")));
    assert!(chosen.contains(&ix("layerNext")));
    let all = (0..r.rows().len()).collect();
    assert_eq!(r.conflicts(&all).len(), 2);
    assert_eq!(r.skipped(), 3);
    assert_eq!(r.retained(), 1);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _enter = rt.enter();
    let unbind = BTreeSet::from([ix("openGuiSettings")]);
    assert!(p.app.apply_keys(&r, &unbind, false).is_err());
    p.app.apply_keys(&r, &unbind, true).unwrap();
    assert_eq!(
        fs::read_to_string(p.b.join("config/litematica.json")).unwrap(),
        right.replace("M,C", "")
    );
}
#[test]
fn remember_only_selects_a_source_and_never_seeds_missing_files() {
    let p = Pair::new();
    fs::remove_file(p.b.join("options.txt")).unwrap();
    let r = p.preview();
    assert!(r.initialize());
    p.app.remember_key_source(&p.to, Some(&p.from)).unwrap();
    assert_eq!(p.app.key_source(&p.to).unwrap().as_ref(), Some(&p.from));
    assert!(!p.b.join("options.txt").exists());
    p.app.remember_key_source(&p.to, None).unwrap();
    assert_eq!(p.app.key_source(&p.to).unwrap(), None);
}
#[test]
fn disabled_jar_and_legacy_mouse_names() {
    let p = Pair::new();
    let a = p.a.join("config/litematica.json");
    let b = p.b.join("config/litematica.json");
    fs::write(
        &a,
        r#"{"Hotkeys":{"openGuiMainMenu":"M,BUTTON_3","easyPlaceUseKey":"BUTTON_2"}}"#,
    )
    .unwrap();
    fs::write(
        &b,
        r#"{"Hotkeys":{"openGuiMainMenu":{"keys":"H"},"easyPlaceUseKey":{"keys":"MOUSE_RIGHT"}}}"#,
    )
    .unwrap();
    let r = p.preview();
    assert_eq!(r.same(), 1);
    assert!(r.rows.iter().any(|x| x.encoded == "M,MOUSE_MIDDLE"));
    let r = p.app.preview_keys(&p.to, &p.from).unwrap();
    assert_eq!(r.same(), 1);
    fs::rename(
        p.b.join("mods/litematica.jar"),
        p.b.join("mods/litematica.jar.disabled"),
    )
    .unwrap();
    let r = p.preview();
    assert!(!r.rows.iter().any(|x| x.action.0 == File::Litematica));
    assert!(r.notes().iter().any(|n| n.contains("Litematica")));
}
