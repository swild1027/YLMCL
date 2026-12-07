use crate::{
    Page,
    file_work::FileWork,
    modules::Modules,
    server::{AppService, request, workspace::Workspace},
};
use gpui_kit::{
    AppContext as _, MouseButton, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestEventExt, TestQueryExt, TestWindowExt},
};
use serde_json::json;
use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use ylmcl_desktop_host::suite_install;

#[gpui_kit::test]
#[ignore = "requires the locally signed QA server suite and an isolated synthetic server JAR"]
async fn operator_handoff_diagnostics_export_only_reviewed_text(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    let profile = t.path().join("profile");
    let server = t.path().join("operator-report-server");
    fs::create_dir_all(&server).unwrap();
    let fixture = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_SERVER_JAR").unwrap());
    let java = PathBuf::from(std::env::var_os("YLMCL_COMPAT_JDK").unwrap()).join("bin/java.exe");
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    fs::copy(fixture, server.join("fixture-server.jar")).unwrap();
    fs::write(
        server.join("server.properties"),
        format!("server-ip=127.0.0.1\nserver-port={port}\n"),
    )
    .unwrap();
    let suite = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_SUITE").unwrap());
    suite_install::install(&profile, &suite).unwrap();
    let row = request(&profile, json!({"op":"register","root":server})).unwrap();
    let id = row["id"].as_str().unwrap().to_owned();
    struct StopManager<'a>(&'a Path, &'a str);
    impl Drop for StopManager<'_> {
        fn drop(&mut self) {
            let _ = request(
                self.0,
                json!({
                    "op":"stop","id":self.1,"requestId":uuid::Uuid::new_v4().simple().to_string()
                }),
            );
            for _ in 0..45 {
                if request(self.0, json!({"op":"status","id":self.1})).is_ok_and(|status| {
                    matches!(status["state"].as_str(), Some("stopped" | "failed"))
                }) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = suite_install::deactivate(self.0);
        }
    }
    let manager = StopManager(&profile, &id);
    let mut preferences = request(&profile, json!({"op":"preferences","id":id})).unwrap();
    preferences["java"] = json!(java);
    preferences["jar"] = "fixture-server.jar".into();
    preferences["jvmArgs"] = "-Xmx128M".into();
    request(
        &profile,
        json!({"op":"savePreferences","id":id,"preferences":preferences}),
    )
    .unwrap();
    ylmcl_storage::write_atomic_blocking(
        profile.join("native-desktop/operator-selection.json"),
        &serde_json::to_vec(&id).unwrap(),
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
    let (_, pref) = crate::preferences::Panel::load(profile.clone(), handle.clone());
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        cx.set_global(pref);
        cx.set_reduce_motion(true);
        crate::view::install_theme(Page::Player, cx);
    });
    let window = cx.open_window(size(px(1230.), px(1080.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let modules = cx.new(|cx| Modules::new(profile.clone(), files, cx));
        let order = cx.new(|cx| Workspace::new(profile.clone(), app, handle, modules, w, cx));
        order.update(cx, |s, cx| s.enter(w, cx));
        Root::new(order, w, cx)
    });
    let wait = Duration::from_secs(12);
    cx.wait_for(window.into(), wait, |w, _| w.try_find("duty").is_some())
        .await;
    cx.update_window(window.into(), |_, w, cx| w.click("duty", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("save-operator-note")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        let at = w.find_by_label("服主备注").bounds().center();
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
        w.input("本机备注，不随本次交接发出", cx);
        w.click("save-operator-note", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("save-operator-note")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    let history = request(&profile, json!({"op":"history","id":id})).unwrap();
    assert!(
        history.as_array().unwrap().iter().any(|h| {
            h["op"] == "note" && h["text"] == "本机备注，不随本次交接发出"
        })
    );
    let preview = request(&profile, json!({"op":"previewHandoff","id":id})).unwrap();
    assert!(
        preview
            .as_str()
            .unwrap()
            .contains("本机备注，不随本次交接发出")
    );
    cx.update_window(window.into(), |_, w, cx| {
        w.click("sample-operator-diagnostics", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("operator-diagnostic-sample")
            .is_some_and(|e| e.label() == Some("尚无正常停服基线，以下是本次警告和错误"))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("preview-operator-handoff", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find_by_label("可删减交接正文").is_some()
    })
    .await;
    let edited = "交接：只保留复核记录。";
    cx.update_window(window.into(), |_, w, cx| {
        let at = w.find_by_label("可删减交接正文").bounds().center();
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
        w.press("secondary-a", cx);
        w.input(edited, cx);
        w.click("export-operator-handoff", cx);
    })
    .unwrap();
    cx.simulate_new_path_selection(|_| None);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("export-operator-handoff")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    let existing = t.path().join("already-there.txt");
    fs::write(&existing, "不能覆盖").unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.click("export-operator-handoff", cx)
    })
    .unwrap();
    cx.simulate_new_path_selection(|_| Some(existing.clone()));
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("operator-report-feedback")
            .is_some_and(|e| e.label() == Some("目标目录已存在"))
    })
    .await;
    assert_eq!(fs::read_to_string(&existing).unwrap(), "不能覆盖");
    let result = t.path().join("reviewed.txt");
    cx.update_window(window.into(), |_, w, cx| {
        w.click("export-operator-handoff", cx)
    })
    .unwrap();
    cx.simulate_new_path_selection(|_| Some(result.clone()));
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("operator-report-feedback")
            .and_then(|e| e.label().map(str::to_owned))
            .is_some_and(|text| text.starts_with("已保存到 "))
    })
    .await;
    assert_eq!(fs::read_to_string(&result).unwrap(), edited);
    cx.update_window(window.into(), |_, w, cx| {
        w.click("close-operator-handoff", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("export-operator-handoff").is_none()
    })
    .await;
    // Real signed manager, real stdin and a synthetic loopback JVM only.
    request(
        &profile,
        json!({"op":"start","id":id,"jar":"fixture-server.jar","java":java,
            "requestId":uuid::Uuid::new_v4().simple().to_string()}),
    )
    .unwrap();
    let status_is = |state: &str| {
        request(&profile, json!({"op":"status","id":id}))
            .is_ok_and(|status| status["state"] == state)
    };
    let deadline = std::time::Instant::now() + wait;
    while !status_is("running") {
        assert!(
            std::time::Instant::now() < deadline,
            "fixture never became ready"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let stdin = server.join("terminal-commands.txt");
    cx.update_window(window.into(), |_, w, cx| w.click("operator-spark", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("query-spark-status").is_some()
    })
    .await;
    assert!(
        !stdin.exists(),
        "opening the disclosure must not send a command"
    );
    cx.update_window(window.into(), |_, w, cx| w.click("query-spark-status", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        stdin.is_file()
            && w.try_find("operator-report-feedback").is_some_and(|e| {
                e.label() == Some("已发送状态查询。插件是否可用，请看本次终端回执。")
            })
    })
    .await;
    assert_eq!(fs::read_to_string(stdin).unwrap(), "spark profiler info\n");
    request(
        &profile,
        json!({"op":"stop","id":id,"requestId":uuid::Uuid::new_v4().simple().to_string()}),
    )
    .unwrap();
    let deadline = std::time::Instant::now() + wait;
    while !status_is("stopped") {
        assert!(std::time::Instant::now() < deadline, "fixture did not stop");
        std::thread::sleep(Duration::from_millis(50));
    }
    cx.update_window(window.into(), |_, w, cx| {
        w.click("sample-operator-diagnostics", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("operator-diagnostic-sample")
            .is_some_and(|e| e.label() == Some("与上次正常运行相比新增的警告和错误"))
    })
    .await;
    suite_install::deactivate(&profile).unwrap();
    std::mem::forget(manager);
}
