use super::Workspace;
use crate::{
    Page,
    file_work::FileWork,
    modules::Modules,
    server::{AppService, request},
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
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

#[gpui_kit::test]
#[ignore = "requires the isolated signed local-client fixture with the synthetic stdin-recording server"]
async fn operator_workbench_keeps_reset_shortcuts_and_terminal_history_separate(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let data = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_PROFILE").unwrap());
    let id: String = serde_json::from_slice(
        &fs::read(data.join("native-desktop/operator-selection.json")).unwrap(),
    )
    .unwrap();
    let rpc = |op| request(&data, json!({"op":op,"id":id})).unwrap();
    let mut original = rpc("preferences");
    assert_eq!(original["jar"], "fixture-server.jar", "test fixture only");
    let observed = data
        .parent()
        .unwrap()
        .join("本机联动测试服/terminal-commands.txt");
    assert!(!observed.exists());
    original["showBackups"] = false.into();
    original["order"] = json!(["showMaintenance", "showWorlds", "showBackups"]);
    original["clients"] = json!(["untouched-local-registration"]);
    original["commands"] = json!(["say before", "list"]);
    request(
        &data,
        json!({"op":"savePreferences","id":id,"preferences":original}),
    )
    .unwrap();

    let app = Arc::new(
        AppService::new(ylmcl_app::AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let handle = runtime.handle().clone();
    let (_, preferences) = crate::preferences::Panel::load(data.clone(), handle.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        cx.set_global(preferences);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut opened = None;
    let window = cx.open_window(size(px(1240.), px(1260.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let modules = cx.new(|cx| Modules::new(data.clone(), files, cx));
        let workspace = cx.new(|cx| Workspace::new(data.clone(), app, handle, modules, w, cx));
        workspace.update(cx, |s, cx| s.enter(w, cx));
        opened = Some(workspace.clone());
        Root::new(workspace, w, cx)
    });
    let workspace = opened.unwrap();
    let wait = Duration::from_secs(15);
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
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("workspace-preferences").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("workspace-preferences", cx)
    })
    .unwrap();
    let label = "终端快捷命令（每行一条）";
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find_by_label(label).is_some()
    })
    .await;
    let customized = "say test|shortcut";
    cx.update_window(window.into(), |_, w, cx| {
        let at = w.find_by_label(label).bounds().center();
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
        w.press("secondary-a", cx);
        w.input(&format!("{customized}\nlist"), cx);
        w.click("restore-default-overview", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        workspace
            .read(cx)
            .details
            .as_ref()
            .is_some_and(|i| i.sections.len() == 3)
    })
    .await;
    let reset = rpc("preferences");
    assert_eq!(
        reset["order"],
        json!(["showWorlds", "showBackups", "showMaintenance"])
    );
    for key in ["java", "jar", "jvmArgs", "commands", "clients"] {
        assert_eq!(reset[key], original[key]);
    }
    cx.update_window(window.into(), |_, w, cx| {
        let editor = workspace.read(cx).command_shortcuts.as_ref().unwrap();
        assert_eq!(
            editor.input.read(cx).value().as_str(),
            format!("{customized}\nlist")
        );
        w.click("save-terminal-shortcuts", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        workspace
            .read(cx)
            .details
            .as_ref()
            .is_some_and(|i| i.commands.first().is_some_and(|line| line == customized))
    })
    .await;
    assert_eq!(rpc("preferences")["commands"], json!([customized, "list"]));
    cx.update_window(window.into(), |_, w, cx| {
        w.click("overview", cx);
        w.click("power", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        workspace
            .read(cx)
            .status
            .as_ref()
            .is_some_and(|s| s.state == "running")
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("terminal", cx);
        w.click(("terminal-command-shortcut", 0usize), cx);
        assert_eq!(
            workspace.read(cx).command.read(cx).value().as_str(),
            customized
        );
        assert!(!observed.exists(), "opening a shortcut must not send it");
        w.click("send-command", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        observed.exists() && workspace.read(cx).command.read(cx).value().is_empty()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        let at = w
            .find_by_label("输入服务器指令，例如 list")
            .bounds()
            .center();
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
        w.input("unsent scratch", cx);
        w.press("up", cx);
        assert_eq!(
            workspace.read(cx).command.read(cx).value().as_str(),
            customized
        );
        w.press("down", cx);
        assert_eq!(
            workspace.read(cx).command.read(cx).value().as_str(),
            "unsent scratch"
        );
    })
    .unwrap();
    assert_eq!(
        fs::read_to_string(observed).unwrap(),
        format!("{customized}\n")
    );
}
