use crate::{Desktop, Page, file_work::FileWork};
use gpui_kit::{
    AppContext as _, MouseButton, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestEventExt, TestQueryExt, TestWindowExt},
};
use serde_json::{Value, json};
use std::{fs, sync::Arc, time::Duration};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::AddVersionRootRequest;

#[gpui_kit::test]
async fn player_checklist_compares_and_exports_without_overwriting_or_bundling(
    cx: &mut TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("profile");
    let game = tmp.path().join("synthetic-private-game");
    let version = game.join("versions/1.20.1");
    fs::create_dir_all(&version).unwrap();
    fs::write(
        version.join("1.20.1.jar"),
        b"synthetic non-Minecraft payload",
    )
    .unwrap();
    fs::write(
        version.join("1.20.1.json"),
        json!({"id":"1.20.1","type":"release","mainClass":"qa.NoLaunch",
        "libraries":[],"javaVersion":{"majorVersion":17}})
        .to_string(),
    )
    .unwrap();
    fs::create_dir_all(game.join("mods")).unwrap();
    let opaque = b"fixture-private-unattributed-mod-body";
    let jar = game.join("mods/renamed-private.jar");
    fs::write(&jar, opaque).unwrap();
    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let pool = app
        .add_version_root(AddVersionRootRequest { path: game })
        .unwrap();
    let id = pool.versions[0].instance_id.clone().unwrap();

    let rt = tokio::runtime::Runtime::new().unwrap();
    let handle = rt.handle().clone();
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
    let window = cx.open_window(size(px(1200.), px(980.)), |w, cx| {
        let settings = cx.new(|_| settings);
        let files = FileWork::Headless(cx.background_executor().clone());
        let desktop =
            cx.new(|cx| Desktop::new(data.clone(), app.clone(), handle, settings, files, w, cx));
        desktop.update(cx, |s, _| s.refresh_player(None));
        opened = Some(desktop.clone());
        Root::new(desktop, w, cx)
    });
    let desktop = opened.unwrap();
    let wait = Duration::from_secs(8);
    cx.wait_for(window.into(), wait, |_, cx| {
        desktop
            .read(cx)
            .shelf
            .as_ref()
            .is_some_and(|s| s.rows.iter().any(|r| r.instance.id == id))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        desktop.update(cx, |s, cx| s.manage(&id, false, w, cx))
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("open-play-checklist").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("open-play-checklist", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("checklist-local-summary").is_some()
    })
    .await;

    // Closing the simulated system picker must return to the same workflow.
    cx.update_window(window.into(), |_, w, cx| w.click("save-my-checklist", cx))
        .unwrap();
    cx.simulate_new_path_selection(|_| None);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("save-my-checklist")
            .is_some_and(|e| e.label() == Some("保存我的清单…"))
    })
    .await;
    let target = tmp.path().join("my-checklist");
    cx.update_window(window.into(), |_, w, cx| w.click("save-my-checklist", cx))
        .unwrap();
    cx.simulate_new_path_selection(|_| Some(target.clone()));
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("checklist-saved").is_some()
    })
    .await;
    let my_json = fs::read_to_string(target.with_extension("json")).unwrap();
    assert!(
        !my_json.contains("synthetic-private-game")
            && !my_json.contains("fixture-private-unattributed-mod-body")
    );

    let mut peer: Value = serde_json::from_str(&my_json).unwrap();
    peer["game"] = "1.21.1".into();
    let peer_path = tmp.path().join("friend.json");
    fs::write(&peer_path, format!("\u{feff}{peer}")).unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.click("choose-friend-checklist", cx)
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![peer_path.clone()]));
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("friend-checklist-result").is_some_and(|e| {
            e.label().is_some_and(|text| {
                text.contains("发现需要核对的差异") && text.contains("friend.json")
            })
        })
    })
    .await;

    let occupied = tmp.path().join("preserve.json");
    fs::write(&occupied, b"do not replace this fixture").unwrap();
    cx.update_window(window.into(), |_, w, cx| w.click("save-my-checklist", cx))
        .unwrap();
    cx.simulate_new_path_selection(|_| Some(occupied.clone()));
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("checklist-friends-error").is_some()
    })
    .await;
    assert_eq!(fs::read(occupied).unwrap(), b"do not replace this fixture");

    cx.update_window(window.into(), |_, w, cx| {
        w.click("checklist-recipe", cx);
        w.click("find-checklist-download-sources", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("checklist-recipe-summary").is_some_and(|e| {
            e.label().is_some_and(|text| {
                text.contains("可下载 0 项") && text.contains("需手动取得 1 项")
            })
        })
    })
    .await;
    let recipe = tmp.path().join("recipe.mrpack");
    cx.update_window(window.into(), |_, w, cx| {
        w.click("save-checklist-recipe", cx)
    })
    .unwrap();
    cx.simulate_new_path_selection(|_| Some(recipe.clone()));
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("checklist-recipe-saved").is_some()
    })
    .await;
    let bytes = fs::read(recipe).unwrap();
    assert!(
        bytes
            .windows(b"modrinth.index.json".len())
            .any(|window| window == b"modrinth.index.json")
    );
    assert!(
        bytes
            .windows(b"ylmcl-manual.json".len())
            .any(|window| window == b"ylmcl-manual.json")
    );
    assert!(!bytes.windows(opaque.len()).any(|window| window == opaque));
    assert!(
        !bytes
            .windows(b"renamed-private.jar".len())
            .any(|window| window == b"renamed-private.jar")
    );
    assert_eq!(fs::read(jar).unwrap(), opaque);
    cx.update_window(window.into(), |_, w, cx| {
        w.click("checklist-declaration", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find_by_label("粘贴服主入服声明").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        let at = w.find_by_label("粘贴服主入服声明").bounds().center();
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
        w.input(
            &json!({"format":1,"source":"operator_declaration","requirements":[]}).to_string(),
            cx,
        );
        w.click("compare-player-server-rules", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("player-server-rule-summary").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("checklist-friends", cx);
        assert!(
            w.try_find("friend-checklist-result").is_some(),
            "switching tools must keep comparison"
        );
    })
    .unwrap();
}
