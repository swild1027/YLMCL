use super::*;
use std::{fs, net::TcpListener};
use ylmcl_contract::{AddVersionRootRequest, GetVersionSettingsRequest, JavaSelection};

#[test]
#[ignore = "requires a QA-signed suite and the synthetic server/client JVM witnesses, never a Minecraft distribution"]
fn prepare_local_client_join_fixture() {
    let scratch = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_ROOT").unwrap());
    let package = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_SUITE").unwrap());
    let jdk = PathBuf::from(std::env::var_os("YLMCL_COMPAT_JDK").unwrap());
    let server_jar = scratch.join("join-witness-server.jar");
    let client_jar = scratch.join("join-witness-client.jar");
    let java = jdk.join("bin/java.exe");
    let fixture = tempfile::tempdir_in(scratch.clone()).unwrap();
    let data = fixture.path().join("profile");
    let server = fixture.path().join("本机联动测试服");
    let game = fixture.path().join("本机客户端库");
    let endpoint = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = endpoint.local_addr().unwrap().port();
    drop(endpoint);
    fs::create_dir_all(&server).unwrap();
    fs::copy(server_jar, server.join("fixture-server.jar")).unwrap();
    fs::write(
        server.join("server.properties"),
        format!("server-ip=127.0.0.1\nserver-port={port}\n"),
    )
    .unwrap();
    ylmcl_desktop_host::suite_install::install(&data, &package).unwrap();
    let row = request(&data, json!({"op":"register","root":server})).unwrap();
    let id = &row["id"];
    let mut prefs = request(&data, json!({"op":"preferences","id":id})).unwrap();
    prefs["java"] = json!(java);
    prefs["jar"] = "fixture-server.jar".into();
    prefs["jvmArgs"] = "-Xmx128M".into();
    request(
        &data,
        json!({"op":"savePreferences","id":id,"preferences":prefs}),
    )
    .unwrap();
    ylmcl_storage::write_atomic_blocking(
        data.join("native-desktop/operator-selection.json"),
        &serde_json::to_vec(id).unwrap(),
    )
    .unwrap();

    fs::create_dir_all(game.join("assets/indexes")).unwrap();
    fs::write(
        game.join("assets/indexes/witness.json"),
        r#"{"objects":{}}"#,
    )
    .unwrap();
    for version in ["1.20.1", "1.21.1"] {
        let version_dir = game.join("versions").join(version);
        fs::create_dir_all(&version_dir).unwrap();
        fs::copy(&client_jar, version_dir.join(format!("{version}.jar"))).unwrap();
        let meta = json!({"id":version,"type":"release","mainClass":"JoinWitness","javaVersion":{"majorVersion":17},
            "assetIndex":{"id":"witness","url":"https://fixture.invalid/index.json"},"libraries":[],
            "arguments":{"game":["--gameDir","${game_directory}"],"jvm":["-cp","${classpath}"]}});
        fs::write(
            version_dir.join(format!("{version}.json")),
            meta.to_string(),
        )
        .unwrap();
    }
    let app = AppService::new(ylmcl_app::AppConfig {
        data_dir: Some(data.clone()),
        ..Default::default()
    })
    .unwrap();
    let pool = app
        .add_version_root(AddVersionRootRequest { path: game })
        .unwrap();
    for discovered in pool.versions {
        let id = discovered.instance_id.unwrap();
        let item = app.instance(&id).unwrap();
        assert!(item.installed, "{:?}", item);
        let base = app
            .version_settings(&GetVersionSettingsRequest {
                instance_id: id.clone(),
            })
            .unwrap()
            .settings;
        let mut draft = base.clone();
        draft.java = JavaSelection::Path { path: java.clone() };
        draft.auto_join_server = Some("normal-play.invalid:25565".into());
        app.set_version_settings(ylmcl_contract::SetVersionSettingsRequest {
            instance_id: id.clone(),
            settings: draft.clone(),
        })
        .unwrap();
        assert_eq!(
            app.version_settings(&GetVersionSettingsRequest {
                instance_id: id.clone()
            })
            .unwrap()
            .settings
            .java,
            draft.java
        );
        println!(
            "CLIENT_CASE={} {} {}",
            item.game_version().unwrap(),
            id,
            item.game_dir.display()
        );
    }
    println!("QA_DATA={}", data.display());
    println!("QA_SERVER={}", id.as_str().unwrap());
    println!("QA_PORT={port}");
    let _ = fixture.keep();
}

#[cfg(feature = "headless-ui")]
#[gpui_kit::test]
#[ignore = "requires the isolated signed local-client fixture; opens a loopback connection between two synthetic JVMs"]
async fn local_client_join_goes_through_the_real_workspace_and_launch_observer(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::{Desktop, Page, file_work::FileWork};
    use gpui_kit::{
        AppContext as _,
        component::Root,
        px, size,
        test::{TestAppContextExt, TestWindowExt},
    };
    use std::time::Duration;

    let data = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_PROFILE").unwrap());
    let id: String = serde_json::from_slice(
        &fs::read(data.join("native-desktop/operator-selection.json")).unwrap(),
    )
    .unwrap();
    let prefs: Value = request(&data, json!({"op":"preferences","id":id})).unwrap();
    assert_eq!(prefs["jar"], "fixture-server.jar", "test fixture only");
    assert_eq!(prefs["clients"], json!([]));
    let app = Arc::new(
        AppService::new(ylmcl_app::AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let items = app.list_instances().unwrap().instances;
    let matched = items
        .iter()
        .find(|i| i.game_version() == Some("1.20.1"))
        .unwrap();
    let wrong = items
        .iter()
        .find(|i| i.game_version() == Some("1.21.1"))
        .unwrap();
    let okay_id = gpui_kit::SharedString::from(format!("join-client-{}", matched.id));
    let wrong_id = gpui_kit::SharedString::from(format!("join-client-{}", wrong.id));
    let link = |id: &str| gpui_kit::SharedString::from(format!("link-client-{id}"));
    let witness = matched.game_dir.join("join-observation.txt");
    let configured_port = request(&data, json!({"op":"details","id":id})).unwrap()["port"]
        .as_u64()
        .unwrap();
    let config = GetVersionSettingsRequest {
        instance_id: matched.id.clone(),
    };
    let settings_before = app.version_settings(&config).unwrap().settings;
    let server_props = fs::read(
        data.parent()
            .unwrap()
            .join("本机联动测试服/server.properties"),
    )
    .unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    // The manager can authorize only one loopback endpoint. Literal
    // metadata, quick-play entries and appended options may not supersede it.
    let doc = matched.game_dir.join("versions/1.20.1/1.20.1.json");
    let original = fs::read(&doc).unwrap();
    let launch = || {
        let mut req = ylmcl_contract::LaunchRequest::for_instance(matched.id.clone());
        req.local_server_port = Some(configured_port as u16);
        runtime.block_on(app.launch(req))
    };
    for fixed in [
        json!(["--server", "other.invalid", "--port", "25565"]),
        json!(["--quickPlayMultiplayer", "other.invalid:25565"]),
    ] {
        let mut meta: Value = serde_json::from_slice(&original).unwrap();
        meta["arguments"]["game"] = fixed;
        fs::write(&doc, meta.to_string()).unwrap();
        assert!(launch().unwrap_err().message.contains("直连目标"));
    }
    let mut meta: Value = serde_json::from_slice(&original).unwrap();
    meta["arguments"]["game"] = json!([
        "--gameDir",
        "${game_directory}",
        "--quickPlayMultiplayer",
        "${quickPlayMultiplayer}"
    ]);
    fs::write(&doc, meta.to_string()).unwrap();
    let mut conflict = settings_before.clone();
    conflict.game_arguments = Some(vec!["--server=other.invalid".into()]);
    app.save_instance_launch_options(&matched.id, &settings_before, &conflict)
        .unwrap();
    assert!(launch().unwrap_err().message.contains("直连目标"));
    app.save_instance_launch_options(&matched.id, &conflict, &settings_before)
        .unwrap();
    assert!(
        app.list_instance_sessions(&matched.id)
            .unwrap()
            .sessions
            .is_empty()
    );
    let handle = runtime.handle().clone();
    let (settings, preferences) = crate::preferences::Panel::load(data.clone(), handle.clone());
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        crate::session_window::init(cx);
        cx.set_global(preferences);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut opened = None;
    let window = cx.open_window(size(px(1240.), px(1280.)), |w, cx| {
        let settings = cx.new(|_| settings);
        let work = FileWork::Headless(cx.background_executor().clone());
        let desktop =
            cx.new(|cx| Desktop::new(data.clone(), app.clone(), handle, settings, work, w, cx));
        desktop.update(cx, |s, cx| s.open_operator(w, cx));
        opened = Some(desktop.clone());
        Root::new(desktop, w, cx)
    });
    let desktop = opened.unwrap();

    // Do not strand the synthetic JVM even if an assertion aborts UI navigation.
    struct Cleanup<'a>(&'a Path, &'a str);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = request(
                self.0,
                json!({"op":"stop","id":self.1,"requestId":uuid::Uuid::new_v4().simple().to_string()}),
            );
            for _ in 0..30 {
                let idle = request(self.0, json!({"op":"status","id":self.1}))
                    .is_ok_and(|s| s["state"] == "stopped" || s["state"] == "failed");
                if idle {
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        }
    }
    let wait = Duration::from_secs(20);
    let finished =
        || request(&data, json!({"op":"status","id":id})).is_ok_and(|v| v["state"] == "stopped");
    let _cleanup = Cleanup(&data, &id);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("manage-client-links").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("manage-client-links", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find(link(&matched.id)).is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click(link(&matched.id), cx);
        w.click(link(&wrong.id), cx);
        w.click("save-client-links", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("save-client-links").is_none()
    })
    .await;
    let linked = request(&data, json!({"op":"preferences","id":id})).unwrap();
    let rules = json!([{"mod_id":"qa_required","version":"3","sha1":null}]);
    request(&data,json!({"op":"saveServerRequirements","id":id,"requestId":"a1".repeat(16),"requirements":rules,"expected":[]})).unwrap();
    assert_eq!(linked["clients"], json!([matched.id, wrong.id]));
    cx.update_window(window.into(), |_, w, cx| w.click("overview", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find(okay_id.clone()).is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click(okay_id.clone(), cx);
        assert!(
            w.try_find("close-task-launch").is_none(),
            "offline button must not open the launch flow"
        );
        w.click(
            gpui_kit::SharedString::from(format!("check-client-{}", matched.id)),
            cx,
        );
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("share-join-rules").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        assert!(
            w.find("local-review-summary")
                .label()
                .unwrap()
                .contains("需要变更 1")
        );
        assert!(w.try_find("join-despite-difference").is_none());
        w.click("share-join-rules", cx);
        w.click("close-task-launch", cx);
    })
    .unwrap();
    let portable = cx.read_from_clipboard().unwrap().text().unwrap();
    assert!(!portable.contains(&id));
    assert_eq!(
        serde_json::from_str::<Value>(&portable).unwrap(),
        json!({"format":1,"source":"operator_declaration","requirements":rules})
    );
    assert_eq!(
        app.check_server_declaration(&matched.id, &portable)
            .unwrap()
            .required_changes
            .len(),
        1
    );
    assert!(!witness.exists() && finished());
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("close-task-launch").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("power", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        desktop.read(cx).operator.as_ref().is_some_and(|s| {
            s.read(cx)
                .status
                .as_ref()
                .is_some_and(|s| s.state == "running")
        })
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click(wrong_id, cx);
        assert!(
            w.try_find("close-task-launch").is_none(),
            "mismatched client must not open the launch flow"
        );
        w.click(okay_id.clone(), cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("join-despite-difference").is_some()
    })
    .await;
    assert!(!witness.exists());
    request(&data,json!({"op":"saveServerRequirements","id":id,"requestId":"a2".repeat(16),"requirements":[{"mod_id":"other_rule"}],"expected":rules})).unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.click("join-despite-difference", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, cx| {
        let d = desktop.read(cx);
        !d.game_launch.active()
            && d.game_launch.message().contains("重新核对")
            && w.try_find("dismiss-launch-problem").is_some()
            && w.try_find("copy-launch-problem").is_some()
    })
    .await;
    assert!(!witness.exists());
    // The refusal now opens the same failure prompt as a player launch.
    // A click on the status panel underneath would be intercepted.
    cx.update_window(window.into(), |_, w, cx| w.click("dismiss-launch-problem", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("dismiss-launch-problem").is_none()
            && w.try_find("close-task-launch").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("close-task-launch", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("close-task-launch").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click(okay_id.clone(), cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("join-despite-difference").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("join-despite-difference", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        witness.is_file() || w.try_find("task-launch-java").is_some()
    })
    .await;
    assert_eq!(
        fs::read_to_string(witness).unwrap(),
        format!("127.0.0.1:{configured_port}")
    );
    assert_eq!(
        app.version_settings(&config).unwrap().settings,
        settings_before
    );
    assert_eq!(
        fs::read(
            data.parent()
                .unwrap()
                .join("本机联动测试服/server.properties")
        )
        .unwrap(),
        server_props
    );
    cx.update_window(window.into(), |_, w, cx| {
        if w.try_find("close-task-launch").is_some() {
            w.click("close-task-launch", cx);
        }
        w.click("power", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.find("power").label() == Some("启动服务器")
    })
    .await;
    assert!(finished());
}
