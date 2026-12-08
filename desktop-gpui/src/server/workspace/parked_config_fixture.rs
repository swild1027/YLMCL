use super::{Tab, Workspace, request};
use crate::{Page, file_work::FileWork, modules::Modules};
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
use ylmcl_app::{AppConfig, AppService};

#[gpui_kit::test]
#[ignore = "requires a QA-signed suite for two isolated stopped server registrations; does not start Java"]
async fn parked_config_keeps_the_draft_and_rehydrates_untouched_fields(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let scratch = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_ROOT").unwrap());
    let package = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_SUITE").unwrap());
    let fixture = tempfile::tempdir_in(&scratch).unwrap();
    let profile = fixture.path().join("isolated-profile");
    let original_a = "motd=Fixture A\ndifficulty=normal\nserver-port=25585\n";
    let original_b = "motd=Fixture B\ndifficulty=hard\nserver-port=25586\n";
    let draft_a = "motd=Unsaved Fixture A\ndifficulty=easy\nserver-port=25585\n";
    struct Cleanup<'a>(&'a Path);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = ylmcl_desktop_host::suite_install::deactivate(self.0);
        }
    }
    ylmcl_desktop_host::suite_install::install(&profile, &package).unwrap();
    let cleanup = Cleanup(&profile);
    let register = |name: &str, config: &str| {
        let server = fixture.path().join(name);
        fs::create_dir_all(&server).unwrap();
        fs::write(server.join("server.properties"), config).unwrap();
        // The manager may inspect this fixture but never starts it.
        fs::copy(
            scratch.join("join-witness-server.jar"),
            server.join("fixture-server.jar"),
        )
        .unwrap();
        let row = request(&profile, json!({"op":"register", "root":server})).unwrap();
        (server, row["id"].as_str().unwrap().to_owned())
    };
    let (a_path, a) = register("Synthetic A", original_a);
    let (b_path, b) = register("Synthetic B", original_b);

    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(profile.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let handle = runtime.handle().clone();
    let (_, preferences) = crate::preferences::Panel::load(profile.clone(), handle.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        cx.set_global(preferences);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut entity = None;
    let window = cx.open_window(size(px(1220.), px(939.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let modules = cx.new(|cx| Modules::new(profile.clone(), files, cx));
        let view = cx.new(|cx| Workspace::new(profile.clone(), app, handle, modules, w, cx));
        view.update(cx, |s, cx| s.enter(w, cx));
        entity = Some(view.clone());
        Root::new(view, w, cx)
    });
    let workspace = entity.unwrap();
    let wait = Duration::from_secs(12);
    cx.wait_for(window.into(), wait, |_, cx| {
        workspace.read(cx).rows.len() == 2
    })
    .await;
    for (id, expected) in [
        (&a, original_a),
        (&b, original_b),
        (&a, draft_a),
        (&b, original_b),
    ] {
        cx.update(|cx| workspace.update(cx, |s, cx| s.open_server(id.clone(), cx)));
        cx.wait_for(window.into(), wait, |_, cx| {
            let w = workspace.read(cx);
            w.selected.as_ref() == Some(id) && w.details.is_some()
        })
        .await;
        cx.update(|cx| workspace.update(cx, |s, cx| s.goto(Tab::Config, cx)));
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find_by_label("server.properties").is_some_and(|e| {
                e.value() == Some(expected.trim_end()) || e.value() == Some(expected)
            }) && w.try_find("stage-config").is_some()
        })
        .await;
        if id == &a && expected == original_a {
            cx.update_window(window.into(), |_, w, cx| {
                w.render_frame(cx);
                let point = w.find_by_label("server.properties").bounds().center();
                w.pointer_down(point, MouseButton::Left, cx);
                w.pointer_up(point, MouseButton::Left, cx);
                w.press("ctrl-a", cx);
                w.input(draft_a, cx);
            })
            .unwrap();
            cx.wait_for(window.into(), wait, |w, _| {
                w.find("stage-config").disabled() != Some(true)
            })
            .await;
        }
    }
    assert_eq!(
        fs::read_to_string(a_path.join("server.properties")).unwrap(),
        original_a
    );
    assert_eq!(
        fs::read_to_string(b_path.join("server.properties")).unwrap(),
        original_b
    );
    cx.update(|cx| workspace.update(cx, |s, cx| s.leave(cx)));
    drop(cleanup);
}
