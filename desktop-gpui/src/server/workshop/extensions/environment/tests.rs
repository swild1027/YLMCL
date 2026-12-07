use crate::{Desktop, Page, file_work::FileWork, server::request};
use gpui_kit::{
    AppContext as _, MouseButton, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestEventExt, TestQueryExt, TestWindowExt},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, sync::Arc, time::Duration};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::player::ServerRequirementDeclaration;

#[gpui_kit::test]
#[ignore = "requires the isolated QA-signed operator/client fixture with two synthetic plugin descriptors"]
async fn native_environment_tools_keep_disk_evidence_separate_and_share_to_player(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let data = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_PROFILE").unwrap());
    let server: String = serde_json::from_slice(
        &fs::read(data.join("native-desktop/operator-selection.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        request(&data, json!({"op":"preferences","id":server})).unwrap()["jar"],
        "fixture-server.jar"
    );
    assert!(
        request(&data, json!({"op":"serverRequirements","id":server}))
            .unwrap()
            .is_null()
    );
    let studio = data.parent().unwrap().join("本机联动测试服");
    let addon = studio.join("plugins/private-addon.jar");
    let disk = fs::read(&addon).unwrap();
    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let clients = app.list_instances().unwrap().instances;
    let player = clients
        .iter()
        .find(|i| i.game_version() == Some("1.20.1") && i.installed)
        .unwrap();
    let id = player.id.clone();
    let mod_files = || {
        fs::read_dir(player.game_dir.join("mods"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let before_mods = mod_files();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let handle = runtime.handle().clone();
    let (settings, preferences) = crate::preferences::Panel::load(data.clone(), handle.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        crate::session_window::init(cx);
        cx.set_global(preferences);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut opened = None;
    let window = cx.open_window(size(px(1240.), px(1350.)), |w, cx| {
        let settings = cx.new(|_| settings);
        let work = FileWork::Headless(cx.background_executor().clone());
        let desktop =
            cx.new(|cx| Desktop::new(data.clone(), app.clone(), handle, settings, work, w, cx));
        desktop.update(cx, |s, cx| s.open_operator(w, cx));
        opened = Some(desktop.clone());
        Root::new(desktop, w, cx)
    });
    let desktop = opened.unwrap();
    let wait = Duration::from_secs(15);
    let input = |w: &mut gpui_kit::Window, cx: &mut gpui_kit::App, label: &str, text: &str| {
        let at = w.find_by_label(label).bounds().center();
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
        w.press("secondary-a", cx);
        w.input(text, cx);
    };
    cx.wait_for(window.into(), wait, |_, cx| {
        desktop
            .read(cx)
            .operator
            .as_ref()
            .is_some_and(|s| s.read(cx).details.is_some())
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("config-space", cx);
        w.click("installed-extensions", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("open-server-environment").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("open-server-environment", cx);
        w.click("read-server-environment", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("server-env-scan-status")
            .is_some_and(|e| e.label() == Some("已核对 2 个启用文件"))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("view-server-public-evidence", cx);
        w.click("copy-env-evidence", cx);
    })
    .unwrap();
    let public = cx.read_from_clipboard().unwrap().text().unwrap();
    let fields: Value = serde_json::from_str(&public).unwrap();
    assert_eq!(fields["scope"], "server_disk_not_client_requirements");
    assert_eq!(fields["entries"].as_array().unwrap().len(), 2);
    assert!(!public.contains("private-addon.jar") && !public.contains("本机联动测试服"));
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("copy-env-evidence").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("view-server-local-evidence", cx);
        w.click("copy-env-evidence", cx);
    })
    .unwrap();
    let local = cx.read_from_clipboard().unwrap().text().unwrap();
    let mut next: Value = serde_json::from_str(&local).unwrap();
    assert!(next["files"]["plugins/private-addon.jar"].is_string());
    next["files"]["plugins/private-addon.jar"] = "00".repeat(20).into();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("copy-env-evidence").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        input(w, cx, "原版快照", &local);
        input(w, cx, "候选快照", &next.to_string());
        w.click("compare-server-environments", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("server-env-diff-status")
            .is_some_and(|e| e.label() == Some("文件差异 · 1 项"))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("server-env-trials", cx);
        assert!(w.try_find(("show-server-trial-group", 0usize)).is_some());
        w.click(("show-server-trial-group", 0usize), cx);
        w.click("server-env-rules", cx);
        w.click("read-server-client-rules", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("server-client-rule-status")
            .is_some_and(|e| e.label() == Some("0 项必需 Mod"))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        input(w, cx, "Mod 标识", "required_qa_mod");
        w.click("add-server-client-rule", cx);
        w.click("server-env-files", cx);
        w.click("server-env-rules", cx);
        assert_eq!(
            w.find("server-client-rule-status").label(),
            Some("1 项 · 有未保存的改动")
        );
        w.click("save-server-client-rules", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("view-server-client-declaration").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("view-server-client-declaration", cx);
        w.click("copy-env-evidence", cx);
    })
    .unwrap();
    let share = cx.read_from_clipboard().unwrap().text().unwrap();
    let doc = ServerRequirementDeclaration::parse(&share).unwrap();
    assert_eq!(doc.requirements.len(), 1);
    assert_eq!(doc.requirements[0].mod_id, "required_qa_mod");
    assert!(!share.contains("serverId") && !share.contains("QAAddon"));
    assert_eq!(
        request(&data, json!({"op":"serverRequirements","id":server})).unwrap()["requirements"],
        json!(doc.requirements)
    );
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("copy-env-evidence").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("switch-player", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        desktop
            .read(cx)
            .shelf
            .as_ref()
            .is_some_and(|s| s.rows.iter().any(|r| r.instance.id == id))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        desktop.update(cx, |s, cx| s.manage(&id, true, w, cx))
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("open-player-server-declaration").is_some()
            && w.try_find("local-mod-query").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("open-player-server-declaration", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find_by_label("粘贴服主入服声明").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        input(w, cx, "粘贴服主入服声明", &public);
        w.click("compare-player-server-rules", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("player-server-rule-error").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        input(w, cx, "粘贴服主入服声明", &share);
        w.click("compare-player-server-rules", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("player-server-rule-changes-count")
            .is_some_and(|e| e.label() == Some("需要变更 · 1"))
    })
    .await;
    assert_eq!(
        fs::read(addon).unwrap(),
        disk,
        "no environment action may change a server JAR"
    );
    assert_eq!(
        mod_files(),
        before_mods,
        "player comparison must not install or remove any Mod"
    );
}
