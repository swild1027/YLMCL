use crate::server::request;
use serde_json::json;
use std::{fs, net::TcpListener, path::PathBuf};

#[test]
#[ignore = "requires a QA-signed suite and the existing synthetic JVM server witness"]
fn prepare_local_detach_fixture() {
    let scratch = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_ROOT").unwrap());
    let package = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_SUITE").unwrap());
    let jdk = PathBuf::from(std::env::var_os("YLMCL_COMPAT_JDK").unwrap());
    let jar = scratch.join("join-witness-server.jar");
    let fixture = tempfile::tempdir_in(&scratch).unwrap();
    let data = fixture.path().join("profile");
    ylmcl_desktop_host::suite_install::install(&data, &package).unwrap();
    for (lane, side) in [("A", "南岸"), ("B", "北岸")] {
        let root = fixture.path().join(side).join("镜像试服");
        fs::create_dir_all(root.join("world")).unwrap();
        fs::copy(&jar, root.join("fixture-server.jar")).unwrap();
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        drop(socket);
        fs::write(
            root.join("server.properties"),
            format!("server-ip=127.0.0.1\nserver-port={port}\n"),
        )
        .unwrap();
        fs::write(
            root.join("world/level.dat"),
            format!("unmodified synthetic world {lane}"),
        )
        .unwrap();
        let row = request(&data, json!({"op":"register","root":root})).unwrap();
        let id = &row["id"];
        let mut prefs = request(&data, json!({"op":"preferences","id":id})).unwrap();
        prefs["java"] = json!(jdk.join("bin/java.exe"));
        prefs["jar"] = "fixture-server.jar".into();
        prefs["jvmArgs"] = "-Xmx128M".into();
        request(
            &data,
            json!({"op":"savePreferences","id":id,"preferences":prefs}),
        )
        .unwrap();
        if lane == "A" {
            ylmcl_storage::write_atomic_blocking(
                data.join("native-desktop/operator-selection.json"),
                &serde_json::to_vec(id).unwrap(),
            )
            .unwrap();
            request(&data, json!({"op":"backup","id":id,"requestId":uuid::Uuid::new_v4().simple().to_string()})).unwrap();
            let current = request(
                &data,
                json!({"op":"config","id":id,"target":"server.properties"}),
            )
            .unwrap();
            request(&data, json!({"op":"stageConfig","id":id,"target":"server.properties","baseline":current["baseline"],
                "text":format!("server-ip=127.0.0.1\nserver-port={port}\nmotd=preserved QA draft\n")})).unwrap();
        }
        println!("SERVER_{lane}={}", id.as_str().unwrap());
    }
    println!("QA_DATA={}", data.display());
    let _ = fixture.keep();
}

#[cfg(feature = "headless-ui")]
#[gpui_kit::test]
#[ignore = "requires the isolated signed same-name server fixture; starts one non-Minecraft test JVM"]
async fn local_detach_checks_gates_and_reopens_the_original_registration(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::{Page, file_work::FileWork, modules::Modules, server::workspace::Workspace};
    use gpui_kit::{
        AppContext as _,
        component::Root,
        px, size,
        test::{TestAppContextExt, TestWindowExt},
    };
    use std::{
        path::Path,
        sync::Arc,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    use ylmcl_app::{AppConfig, AppService};

    let data = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_PROFILE").unwrap());
    let id: String = serde_json::from_slice(
        &fs::read(data.join("native-desktop/operator-selection.json")).unwrap(),
    )
    .unwrap();
    let rpc = |op| request(&data, json!({"op":op,"id":id})).unwrap();
    assert_eq!(rpc("preferences")["jar"], "fixture-server.jar", "test only");
    let fleet = request(&data, json!({"op":"list"})).unwrap();
    let rows = fleet.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let a = rows.iter().find(|r| r["id"] == id).unwrap();
    let b = rows.iter().find(|r| r["id"] != id).unwrap();
    assert_eq!(a["name"], b["name"]);
    let root = PathBuf::from(a["root"].as_str().unwrap());
    assert!(root.ends_with("南岸/镜像试服"), "test only");
    let worlds = fs::read(root.join("world/level.dat")).unwrap();
    let properties = fs::read(root.join("server.properties")).unwrap();
    let draft = rpc("pending");
    let backup = rpc("latestBackup");
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600;
    ylmcl_storage::write_atomic_blocking(
        data.join(format!("server-suite/data/servers/{id}/schedule.json")),
        &serde_json::to_vec(
            &json!({"state":"waiting","at":at,"request":{"requestId":"02".repeat(16)}}),
        )
        .unwrap(),
    )
    .unwrap();

    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let handle = runtime.handle().clone();
    let (_, preferences) = crate::preferences::Panel::load(data.clone(), handle.clone());
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        cx.set_global(preferences);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut opened = None;
    let window = cx.open_window(size(px(1250.), px(1350.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let modules = cx.new(|cx| Modules::new(data.clone(), files, cx));
        let workspace = cx.new(|cx| Workspace::new(data.clone(), app, handle, modules, w, cx));
        workspace.update(cx, |s, cx| s.enter(w, cx));
        opened = Some(workspace.clone());
        Root::new(workspace, w, cx)
    });
    let workspace = opened.unwrap();
    let wait = Duration::from_secs(12);
    struct Cleanup<'a>(&'a Path, &'a str);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = request(
                self.0,
                json!({"op":"stop","id":self.1,"requestId":uuid::Uuid::new_v4().simple().to_string()}),
            );
            for _ in 0..30 {
                if request(self.0, json!({"op":"status","id":self.1}))
                    .is_ok_and(|s| s["state"] == "stopped" || s["state"] == "failed")
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        }
    }
    let _cleanup = Cleanup(&data, &id);
    cx.wait_for(window.into(), wait, |w, _| w.try_find("power").is_some())
        .await;
    cx.update_window(window.into(), |_, w, cx| w.click("power", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        workspace
            .read(cx)
            .status
            .as_ref()
            .is_some_and(|s| s.state == "running")
    })
    .await;
    assert!(request(&data, json!({"op":"detach","id":id})).is_err());
    cx.update_window(window.into(), |_, w, cx| {
        w.click("workspace-preferences", cx);
        w.click("remove-local-registration", cx);
        assert!(w.try_find("confirm-local-detach").is_none());
        w.click("overview", cx);
        w.click("power", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        workspace
            .read(cx)
            .status
            .as_ref()
            .is_some_and(|s| s.stopped())
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("workspace-preferences", cx);
        w.click("remove-local-registration", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("view-detach-schedule").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("confirm-local-detach", cx);
        assert!(
            w.try_find("view-detach-schedule").is_some(),
            "blocking reservation must keep the registration"
        );
        w.click("view-detach-schedule", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("cancel-schedule").is_some()
            && w.try_find("confirm-local-detach").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("cancel-schedule", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("cancel-schedule").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("operations", cx);
        w.click("workspace-preferences", cx);
        w.click("remove-local-registration", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("local-detach-status")
            .is_some_and(|e| e.label() == Some("这台服当前离线，且没有待执行的预约。"))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("cancel-local-detach", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("confirm-local-detach").is_none()
    })
    .await;
    assert_eq!(request(&data, json!({"op":"list"})).unwrap(), fleet);
    cx.update_window(window.into(), |_, w, cx| {
        w.click("remove-local-registration", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("local-detach-status")
            .is_some_and(|e| e.label() == Some("这台服当前离线，且没有待执行的预约。"))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("confirm-local-detach", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, cx| {
        w.try_find("review-detached-path").is_some() && workspace.read(cx).selected.is_none()
    })
    .await;
    assert_eq!(request(&data, json!({"op":"list"})).unwrap(), json!([b]));
    assert_eq!(fs::read(root.join("world/level.dat")).unwrap(), worlds);
    assert_eq!(
        fs::read(root.join("server.properties")).unwrap(),
        properties
    );
    cx.update_window(window.into(), |_, w, cx| {
        w.click("review-detached-path", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("register-server").is_some()
    })
    .await;
    assert_eq!(
        request(&data, json!({"op":"list"})).unwrap(),
        json!([b]),
        "preview alone must not register"
    );
    cx.update_window(window.into(), |_, w, cx| w.click("register-server", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        workspace.read(cx).selected.as_deref() == Some(id.as_str())
    })
    .await;
    assert_eq!(rpc("pending"), draft);
    assert_eq!(rpc("latestBackup")["id"], backup["id"]);
    assert_eq!(
        fs::read(root.join("server.properties")).unwrap(),
        properties
    );
    assert_eq!(rpc("status")["state"], "stopped");
}
