use crate::{
    Page,
    file_work::FileWork,
    modules::Modules,
    server::{AppService, request, workspace::Workspace},
};
use gpui_kit::{
    AppContext as _, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use serde_json::{Value, json};
use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use ylmcl_desktop_host::suite_install;

struct Retire<'a>(&'a Path);
impl Drop for Retire<'_> {
    fn drop(&mut self) {
        let _ = suite_install::deactivate(self.0);
    }
}

fn copy_fixture_tree(source: &Path, target: &Path) {
    assert!(source.symlink_metadata().unwrap().file_type().is_dir());
    fs::create_dir_all(target).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let file_type = entry.file_type().unwrap();
        let output = target.join(entry.file_name());
        if file_type.is_dir() {
            copy_fixture_tree(&entry.path(), &output);
        } else if file_type.is_file() && entry.file_name() != "session.lock" {
            fs::copy(entry.path(), output).unwrap();
        } else if !file_type.is_file() {
            panic!("fixture contains a non-ordinary file: {:?}", entry.path());
        }
    }
}

fn rpc(profile: &Path, id: &str, op: &str, mut args: Value) -> Result<Value, String> {
    args["id"] = id.into();
    args["op"] = op.into();
    request(profile, args)
}

struct StopOnline<'a> {
    profile: &'a Path,
    id: &'a str,
    armed: bool,
}
impl StopOnline<'_> {
    fn retire(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(45);
        while self.armed {
            let (p, id) = (self.profile, self.id);
            let status = rpc(p, id, "status", json!({}))?;
            match status["state"].as_str() {
                Some("running") => {
                    let _ = rpc(
                        p,
                        id,
                        "stop",
                        json!({"requestId":uuid::Uuid::new_v4().simple().to_string()}),
                    );
                }
                Some("stopped" | "failed") => {
                    suite_install::deactivate(p)?;
                    self.armed = false;
                    break;
                }
                _ => (),
            }
            if Instant::now() >= deadline {
                return Err("隔离服务器未在退出窗口内停止".into());
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        Ok(())
    }
}
impl Drop for StopOnline<'_> {
    fn drop(&mut self) {
        if let Err(e) = self.retire() {
            eprintln!("isolation cleanup: {e}");
        }
    }
}

#[gpui_kit::test]
#[ignore = "requires a QA-signed manager and cached isolated Fabric server reference inputs"]
async fn online_point_publishes_a_frozen_world_and_copies_it_while_server_runs(
    cx: &mut TestAppContext,
) {
    let t = tempfile::tempdir().unwrap();
    let profile = t.path().join("profile");
    let server = t.path().join("online-world-point-fixture");
    let copies = t.path().join("restores");
    let fabric = PathBuf::from(std::env::var_os("YLMCL_QA_FABRIC_RUNTIME").unwrap());
    let world = PathBuf::from(std::env::var_os("YLMCL_QA_FABRIC_WORLD").unwrap());
    let eula = PathBuf::from(std::env::var_os("YLMCL_QA_FABRIC_EULA").unwrap());
    let java = PathBuf::from(std::env::var_os("YLMCL_COMPAT_JDK").unwrap()).join("bin/java.exe");
    let zip = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_SUITE").unwrap());
    assert_eq!(fs::read_to_string(&eula).unwrap().trim(), "eula=true");
    fs::create_dir_all(&server).unwrap();
    fs::create_dir_all(&copies).unwrap();
    for filename in ["server.jar", "fabric-server-launch.jar"] {
        fs::copy(fabric.join(filename), server.join(filename)).unwrap();
    }
    copy_fixture_tree(&fabric.join("libraries"), &server.join("libraries"));
    copy_fixture_tree(&world, &server.join("world"));
    fs::copy(eula, server.join("eula.txt")).unwrap();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    fs::write(server.join("server.properties"), format!(
        "server-ip=127.0.0.1\nserver-port={port}\nonline-mode=false\nenable-query=false\nenable-rcon=false\nview-distance=2\nsimulation-distance=3\n"
    )).unwrap();
    let marker = server.join("world/native-qa-witness.txt");
    fs::write(&marker, b"before online point").unwrap();
    suite_install::install(&profile, &zip).unwrap();
    let row = request(&profile, json!({"op":"register","root":server})).unwrap();
    let id = row["id"].as_str().unwrap();
    let mut guard = StopOnline {
        profile: &profile,
        id,
        armed: true,
    };
    let call = |op: &str, args: Value| rpc(&profile, id, op, args).expect(op);
    let mut prefs = call("preferences", json!({}));
    prefs["java"] = json!(java);
    prefs["jar"] = "fabric-server-launch.jar".into();
    prefs["jvmArgs"] = "-Xmx1100M -XX:ActiveProcessorCount=2".into();
    call("savePreferences", json!({"preferences":prefs}));

    ylmcl_storage::write_atomic_blocking(
        profile.join("native-desktop/operator-selection.json"),
        &serde_json::to_vec(id).unwrap(),
    )
    .unwrap();
    let app = Arc::new(
        AppService::new(ylmcl_app::AppConfig {
            data_dir: Some(profile.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let handle = runtime.handle().clone();
    let (_, preferences) = crate::preferences::Panel::load(profile.clone(), handle.clone());
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        cx.set_global(preferences);
        cx.set_reduce_motion(true);
        crate::view::install_theme(Page::Player, cx);
    });
    let window = cx.open_window(size(px(1240.), px(1080.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let modules = cx.new(|cx| Modules::new(profile.clone(), files, cx));
        let workspace = cx.new(|cx| Workspace::new(profile.clone(), app, handle, modules, w, cx));
        workspace.update(cx, |s, cx| s.enter(w, cx));
        Root::new(workspace, w, cx)
    });
    let wait = Duration::from_secs(20);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("backup-space")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("backup-space", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("set-online")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("set-online", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("point-confirm").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("point-confirm", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("set-online")
            .is_some_and(|e| e.label() == Some("关闭在线取点…"))
    })
    .await;

    cx.update_window(window.into(), |_, w, cx| {
        w.click("operations", cx);
        w.click("power", cx);
    })
    .unwrap();
    // Wait on the actual server's capability receipt before asking the UI to
    // offer an online capture. Never treat a JVM PID as readiness.
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let status = call("status", json!({}));
        assert_ne!(status["state"], "failed", "{status}");
        let mode = call("onlinePointMode", json!({}));
        if mode["active"] == true {
            assert_eq!(mode["platform"], "Fabric");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Fabric did not confirm online capability: {mode}"
        );
        std::thread::sleep(Duration::from_millis(110));
    }
    cx.update_window(window.into(), |_, w, cx| w.click("backup-space", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("create-point")
            .is_some_and(|e| e.label() == Some("创建在线回退点") && e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("create-point", cx))
        .unwrap();
    cx.wait_for(window.into(), Duration::from_secs(60), |w, _| {
        w.try_find("copy-world")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    let listing = call("worldPoints", json!({}));
    let point = &listing["points"][0];
    assert_eq!(listing["points"].as_array().unwrap().len(), 1);
    assert_eq!(point["assetScopeSource"], "runtime");
    let prefix: String = point["id"].as_str().unwrap().chars().take(12).collect();
    let recovered = copies.join(format!("世界副本-{prefix}/world/native-qa-witness.txt"));
    fs::write(&marker, b"after online point").unwrap();
    cx.update_window(window.into(), |_, w, cx| w.click("copy-world", cx))
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![copies.clone()]));
    cx.wait_for(window.into(), wait, |w, _| {
        recovered.is_file()
            && w.try_find("copy-world")
                .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    assert_eq!(fs::read(&recovered).unwrap(), b"before online point");
    assert_eq!(fs::read(&marker).unwrap(), b"after online point");
    assert_eq!(call("status", json!({}))["state"], "running");
    cx.update_window(window.into(), |_, w, _| {
        assert_eq!(w.find("rollback-point").disabled(), Some(true));
    })
    .unwrap();
    guard.retire().unwrap();
}

#[gpui_kit::test]
#[ignore = "requires a QA-signed manager; writes only an isolated stopped world-point fixture"]
async fn asset_drift_is_visible_before_restore_and_fresh_confirmation_rechecks_it(
    cx: &mut TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let profile = tmp.path().join("profile");
    let server = tmp.path().join("world-point-scope-qa");
    let put = |relative: &str, text: &str| {
        let target = server.join(relative);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, text).unwrap();
    };
    const WORLD: &str = "island/level.dat";
    const POKEMON: &str = "island/pokemon/pcstore/member.dat";
    const BALANCE: &str = "config/beconomy/user/00000000-0000-0000-0000-000000000001.json";
    put("server.properties", "level-name=island\n");
    put("config/cobblemon/main.json", r#"{"storageFormat":"nbt"}"#);
    put(
        "config/beconomy/config.json",
        r#"{"localSave":true,"databaseSave":false}"#,
    );
    for p in [WORLD, POKEMON, BALANCE] {
        put(p, "at first capture");
    }
    let package = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_SUITE").unwrap());
    suite_install::install(&profile, &package).unwrap();
    let guard = Retire(&profile);
    let info = request(&profile, json!({"op":"register","root":server})).unwrap();
    let id = info["id"].as_str().unwrap();
    let call = |op: &str, mut data: Value| {
        data["id"] = id.into();
        data["op"] = op.into();
        request(&profile, data).expect(op)
    };
    let before = call(
        "createWorldPoint",
        json!({
            "name":"取点时是本地存储","requestId":uuid::Uuid::new_v4().simple().to_string()
        }),
    );
    assert_eq!(before["assetScopeSource"], "stoppedConfig");
    assert_eq!(
        before["assetScope"],
        json!({"cobblemon":"nbt","beconomy":"localJson"})
    );
    put("config/cobblemon/main.json", r#"{"storageFormat":"json"}"#);
    put(
        "config/beconomy/config.json",
        r#"{"localSave":false,"databaseSave":true,"database":{"type":"sqlite"}}"#,
    );
    for p in [WORLD, POKEMON, BALANCE] {
        put(p, "must remain current");
    }

    ylmcl_storage::write_atomic_blocking(
        profile.join("native-desktop/operator-selection.json"),
        &serde_json::to_vec(id).unwrap(),
    )
    .unwrap();
    let app = Arc::new(
        AppService::new(ylmcl_app::AppConfig {
            data_dir: Some(profile.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let rt = tokio::runtime::Runtime::new().unwrap();
    let handle = rt.handle().clone();
    let (_, prefs) = crate::preferences::Panel::load(profile.clone(), handle.clone());
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        cx.set_global(prefs);
        cx.set_reduce_motion(true);
        crate::view::install_theme(Page::Player, cx);
    });
    let window = cx.open_window(size(px(1240.), px(1080.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let modules = cx.new(|cx| Modules::new(profile.clone(), files, cx));
        let workspace = cx.new(|cx| Workspace::new(profile.clone(), app, handle, modules, w, cx));
        workspace.update(cx, |s, cx| s.enter(w, cx));
        Root::new(workspace, w, cx)
    });
    let wait = Duration::from_secs(12);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("backup-space")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("backup-space", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("world-point-asset-drift").is_some_and(|e| {
            e.label() == Some("宝可梦存储、余额存储与取点时不同，恢复前将重新核对可恢复范围。")
        })
    })
    .await;

    // Deliberately change one setting after the page's read. The confirmation
    // must be based on a new manager request, not on the advisory page summary.
    put("config/cobblemon/main.json", r#"{"storageFormat":"nbt"}"#);
    cx.update_window(window.into(), |_, w, cx| w.click("rollback-point", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("point-confirm").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        assert_ne!(w.find(("point-part", 1_usize)).disabled(), Some(true));
        assert_eq!(w.find(("point-part", 2_usize)).disabled(), Some(true));
        w.click("cancel-point-confirm", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("point-confirm").is_none()
    })
    .await;
    for p in [WORLD, POKEMON, BALANCE] {
        assert_eq!(
            fs::read_to_string(server.join(p)).unwrap(),
            "must remain current"
        );
    }
    assert_eq!(
        call("worldPoints", json!({}))["points"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Confirm only the Pokémon store. The newly selected safety point
    // must be restorable but must never offer a world rollback.
    cx.update_window(window.into(), |_, w, cx| w.click("rollback-point", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("point-confirm").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click(("point-part", 0_usize), cx);
        w.click("point-confirm", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find(("choose-point", 1_usize)).is_some()
    })
    .await;
    assert_eq!(
        fs::read_to_string(server.join(POKEMON)).unwrap(),
        "at first capture"
    );
    for path in [WORLD, BALANCE] {
        assert_eq!(
            fs::read_to_string(server.join(path)).unwrap(),
            "must remain current"
        );
    }
    cx.update_window(window.into(), |_, w, cx| {
        w.click(("choose-point", 0_usize), cx)
    })
    .unwrap();
    cx.update_window(window.into(), |_, w, cx| w.click("rollback-point", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("point-confirm").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        assert_eq!(w.find(("point-part", 0_usize)).disabled(), Some(true));
        assert_ne!(w.find(("point-part", 1_usize)).disabled(), Some(true));
        assert_eq!(w.find(("point-part", 2_usize)).disabled(), Some(true));
        w.click("point-confirm", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find(("choose-point", 2_usize)).is_some()
    })
    .await;
    for path in [WORLD, POKEMON, BALANCE] {
        assert_eq!(
            fs::read_to_string(server.join(path)).unwrap(),
            "must remain current"
        );
    }
    suite_install::deactivate(&profile).unwrap();
    std::mem::forget(guard);
}
