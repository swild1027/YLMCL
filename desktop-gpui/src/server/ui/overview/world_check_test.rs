use super::super::super::Workspace;
use crate::{Page, file_work::FileWork, modules::Modules, server::request};
use gpui_kit::{
    AppContext as _, MouseButton, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestEventExt, TestQueryExt, TestWindowExt},
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};
use ylmcl_app::{AppConfig, AppService};

#[gpui_kit::test]
#[ignore = "requires an isolated registered trial fixture with a signed manager and synthetic readiness evidence"]
async fn trial_world_check_uses_the_production_dialog_and_signed_manager(cx: &mut TestAppContext) {
    // This test deliberately crosses the external manager and Tokio runtime,
    // unlike GPUI's deterministic in-process component tests.
    cx.executor().allow_parking();
    let profile = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_PROFILE").unwrap());
    let id: String = serde_json::from_slice(
        &std::fs::read(profile.join("native-desktop/operator-selection.json")).unwrap(),
    )
    .unwrap();
    let read = || request(&profile, json!({"op":"runEvidence","id":id})).unwrap();
    let initial = read();
    assert_eq!(initial["jar"], "fixture-no-jvm.jar", "never write to a real run");
    let generation = initial["generation"].as_str().unwrap();
    assert!(initial["readyAt"].is_u64());
    assert!(initial["checkedInGame"].is_null());
    let config = AppConfig {
        data_dir: Some(profile.clone()),
        ..Default::default()
    };
    let app = Arc::new(AppService::new(config).unwrap());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let handle = rt.handle().clone();
    let (_, preferences) = crate::preferences::Panel::load(profile.clone(), handle.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        cx.set_global(preferences);
        crate::view::install_theme(Page::Player, cx);
    });
    let window = cx.open_window(size(px(1200.), px(1380.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let modules = cx.new(|cx| Modules::new(profile.clone(), files, cx));
        let workspace = cx.new(|cx| Workspace::new(profile.clone(), app, handle, modules, w, cx));
        workspace.update(cx, |s, cx| s.enter(w, cx));
        Root::new(workspace, w, cx)
    });
    let wait = Duration::from_secs(8);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("open-trial-world-check").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("open-trial-world-check", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("cancel-trial-world-check").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("cancel-trial-world-check", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("save-trial-world-check").is_none()
    })
    .await;
    assert!(read()["checkedInGame"].is_null());

    cx.update_window(window.into(), |_, w, cx| {
        w.click("open-trial-world-check", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find_by_label("在游戏里实际核对了什么").is_some()
    })
    .await;
    let note = "测试夹具：核对记录，不代表实际进入游戏。";
    cx.update_window(window.into(), |_, w, cx| {
        let point = w.find_by_label("在游戏里实际核对了什么").bounds().center();
        w.pointer_down(point, MouseButton::Left, cx);
        w.pointer_up(point, MouseButton::Left, cx);
        w.input(note, cx);
        w.click("save-trial-world-check", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("save-trial-world-check").is_none()
            && w.try_find("open-trial-world-check").is_none()
    })
    .await;
    let record: Value = read();
    assert_eq!(record["generation"], generation);
    assert_eq!(record["checkedInGame"]["note"], note);
}
