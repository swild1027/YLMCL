use super::store::{self, Align, Config, Nav};
use std::fs;

#[test]
fn title_policy_persists_and_refuses_stale_or_unsafe_updates() {
    let dir = tempfile::tempdir().unwrap();
    let mut current = Config {
        title: "铁路日记".into(),
        align: Align::Center,
        image: Some("94000000000040008000000000000001".into()),
        hidden: [Nav::Java, Nav::Settings].into(),
    };
    store::save(dir.path(), &Config::default(), &current).unwrap();
    assert_eq!(store::load(dir.path()).unwrap(), current);
    assert!(store::save(dir.path(), &Config::default(), &Config::default()).is_err());
    current.image = Some("../../local.png".into());
    assert!(current.validate().is_err());
    current.image = None;
    current.title = "😀".repeat(25);
    assert!(current.validate().is_err());
    assert_eq!(store::load(dir.path()).unwrap().title, "铁路日记");
}

#[cfg(feature = "headless-ui")]
#[gpui_kit::test]
async fn player_shell_reveals_hidden_routes_and_keeps_settings_reachable(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::{Desktop, Page, file_work::FileWork, preferences};
    use gpui_kit::{
        AppContext as _, Focusable,
        component::Root,
        px, size,
        test::{TestAppContextExt, TestWindowExt},
    };
    use std::{sync::Arc, time::Duration};
    use ylmcl_app::{AppConfig, AppService};
    let dir = tempfile::tempdir().unwrap();
    const ID: &str = "94000000000040008000000000000001";
    let scene = dir.path().join("native-desktop/home-scene");
    fs::create_dir_all(scene.join("images")).unwrap();
    fs::write(
        scene.join("scene.json"),
        format!(r#"{{"assets":[{{"id":"{ID}","name":"测试图片.png"}}]}}"#),
    )
    .unwrap();
    fs::write(
        scene.join("images").join(format!("{ID}.image")),
        include_bytes!("../../../frontend/src/assets/covers/Grass.png"),
    )
    .unwrap();
    let policy = Config {
        title: "铁路日记".into(),
        hidden: [Nav::Instances, Nav::Settings].into(),
        align: Align::Center,
        image: Some(ID.into()),
    };
    store::save(dir.path(), &Config::default(), &policy).unwrap();

    let service = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(dir.path().to_owned()),
            ..Default::default()
        })
        .unwrap(),
    );
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let path = dir.path().to_path_buf();
    let (settings, prefs) = preferences::Panel::load(path.clone(), rt.handle().clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        cx.set_global(prefs);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut desktop = None;
    let w = cx.open_window(size(px(1200.), px(820.)), |window, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let settings = cx.new(|_| settings);
        let entity = cx.new(|cx| {
            let d = Desktop::new(
                path,
                service,
                rt.handle().clone(),
                settings,
                files,
                window,
                cx,
            );
            d.player_focus.focus(window, cx);
            d.chrome.update(cx, |s, cx| s.load_if_needed(cx));
            d
        });
        desktop = Some(entity.clone());
        Root::new(entity, window, cx)
    });
    let desktop = desktop.unwrap();
    let timeout = Duration::from_secs(5);
    cx.wait_for(w.into(), timeout, |_, cx| {
        desktop.read(cx).chrome.read(cx).image().is_some()
    })
    .await;
    cx.update_window(w.into(), |_, window, cx| {
        window.simulate_next_frame(cx);
        assert!(window.try_find("player").is_some());
        assert!(window.try_find("instance-library").is_none());
        assert!(window.try_find("window-preferences").is_none());
        let bar = desktop.read(cx).chrome.read(cx);
        assert_eq!(bar.title(), "铁路日记");
        assert!(bar.centered());
    })
    .unwrap();
    cx.simulate_keystrokes(w.into(), "f12");
    cx.wait_for(w.into(), timeout, |w, _| {
        w.try_find("window-preferences").is_some()
    })
    .await;
    cx.simulate_keystrokes(w.into(), "f12");
    cx.wait_for(w.into(), timeout, |w, _| {
        w.try_find("window-preferences").is_none()
    })
    .await;
    cx.simulate_keystrokes(w.into(), "ctrl-,");
    cx.wait_for(w.into(), timeout, |_, cx| {
        desktop.read(cx).page == Page::Settings
    })
    .await;
    cx.update_window(w.into(), |_, _, cx| {
        let chrome = desktop.read(cx).chrome.clone();
        chrome.update(cx, |s, cx| {
            s.expanded = true;
            cx.notify();
        });
    })
    .unwrap();
    cx.update_window(w.into(), |_, w, cx| {
        w.simulate_next_frame(cx);
        let input = desktop
            .read(cx)
            .chrome
            .read(cx)
            .form
            .as_ref()
            .unwrap()
            .title
            .clone();
        input.read(cx).focus_handle(cx).focus(w, cx);
        w.click("player", cx);
    })
    .unwrap();
    cx.wait_for(w.into(), timeout, |_, cx| {
        desktop.read(cx).page == Page::Player
    })
    .await;
    cx.simulate_keystrokes(w.into(), "ctrl-,");
    cx.wait_for(w.into(), timeout, |_, cx| {
        desktop.read(cx).page == Page::Settings
    })
    .await;
    cx.update_window(w.into(), |_, w, cx| {
        w.simulate_next_frame(cx);
        w.click("nav-back", cx);
    })
    .unwrap();
    cx.wait_for(w.into(), timeout, |_, cx| {
        desktop.read(cx).page == Page::Player
    })
    .await;
    assert_eq!(
        store::load(dir.path()).unwrap(),
        policy,
        "F12 never writes persisted visibility"
    );
}
