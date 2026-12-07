use super::{
    Layout, Shelf,
    store::{self, Config, Source},
};
use serde_json::json;

#[test]
fn old_layout_document_round_trips_and_shows_the_first_available_shelf() {
    let layout = store::decode(json!({
        "format": "ylmcl-home/1",
        "layout": {"library": true, "resources": true, "order": "resources", "note": "今晚修铁路"}
    }))
    .unwrap();
    assert_eq!(layout.note(), Some("今晚修铁路"));
    assert_eq!(
        layout.shelves(true, true).collect::<Vec<_>>(),
        [Shelf::Resources, Shelf::Library]
    );
    assert_eq!(
        layout.shelves(false, true).collect::<Vec<_>>(),
        [Shelf::Resources]
    );
    assert_eq!(
        layout.shelves(true, false).collect::<Vec<_>>(),
        [Shelf::Library]
    );
    assert_eq!(
        store::decode(serde_json::from_str(&store::encode(&layout).unwrap()).unwrap()).unwrap(),
        layout
    );
    let empty =
        serde_json::from_str::<serde_json::Value>(&store::encode(&Layout::default()).unwrap())
            .unwrap();
    assert_eq!(empty["layout"]["note"], "");
}

#[test]
fn invalid_layout_and_stale_update_keep_the_last_home_and_subscription() {
    let dir = tempfile::tempdir().unwrap();
    let url = "https://example.invalid/home.json";
    let saved = Config {
        layout: Layout::default(),
        source: Source::Subscription {
            address: url.into(),
        },
    };
    store::save(dir.path(), &Config::default(), &saved).unwrap();
    assert!(
        store::decode(json!({
            "format": "ylmcl-notices/1",
            "layout": {"library":false, "resources":false, "order":"library"}
        }))
        .is_err()
    );
    assert!(store::decode(json!({
        "format": "ylmcl-home/1",
        "layout": {"library":false, "resources":false, "order":"library", "note":"😀".repeat(121)}
    })).is_err());
    assert!(store::address("http://example.invalid/home.json").is_err());
    assert!(store::address("https://guest:pw@example.invalid/home.json").is_err());
    assert!(
        store::save(
            dir.path(),
            &Config::default(),
            &Config {
                layout: Layout {
                    library: false,
                    resources: false,
                    ..Layout::default()
                },
                source: Source::Local,
            }
        )
        .is_err()
    );
    assert_eq!(store::load(dir.path()).unwrap(), saved);
}

#[cfg(feature = "headless-ui")]
#[gpui_kit::test]
async fn draft_applies_and_local_import_replaces_only_the_home_layout(
    cx: &mut gpui_kit::TestAppContext,
) {
    use super::Panel;
    use crate::file_work::FileWork;
    use gpui_kit::{
        AppContext as _,
        component::Root,
        px, size,
        test::{TestAppContextExt, TestWindowExt},
    };
    use std::{fs, sync::Arc, time::Duration};
    use ylmcl_app::{AppConfig, AppService};
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("profile");
    let file = root.path().join("home.json");
    fs::write(
        &file,
        serde_json::to_vec(&json!({
            "format": "ylmcl-home/1",
            "layout": {"library": true, "resources": true, "order":"resources", "note":"旧版布局"}
        }))
        .unwrap(),
    )
    .unwrap();
    let svc = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    cx.update(|cx| gpui_kit::init(cx));
    let (window, panel) = {
        let mut entity = None;
        let window = cx.open_window(size(px(900.), px(750.)), |w, cx| {
            let files = FileWork::Headless(cx.background_executor().clone());
            let panel = cx.new(|_| Panel::new(data.clone(), files, svc, rt.handle().clone()));
            panel.update(cx, |s, cx| {
                s.prepare(w, cx);
                s.player_mode(true, cx);
            });
            entity = Some(panel.clone());
            Root::new(panel, w, cx)
        });
        (window, entity.unwrap())
    };
    let limit = Duration::from_secs(5);
    cx.update_window(window.into(), |_, w, cx| {
        w.simulate_next_frame(cx);
        w.click("home-layout-disclosure", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("home-layout-launch-only").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.simulate_next_frame(cx);
        w.click("home-layout-launch-only", cx);
    })
    .unwrap();
    assert_eq!(store::load(&data).unwrap(), Config::default());
    cx.update_window(window.into(), |_, w, cx| {
        w.simulate_next_frame(cx);
        w.click("home-layout-apply", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |_, cx| {
        panel.read(cx).layout().shelves(true, true).next().is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.simulate_next_frame(cx);
        w.click("home-layout-open", cx);
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![file.clone()]));
    cx.wait_for(window.into(), limit, |_, cx| {
        panel.read(cx).layout().note() == Some("旧版布局")
    })
    .await;
    let saved = store::load(&data).unwrap();
    assert_eq!(saved.source, Source::Local);
    assert_eq!(
        saved.layout.shelves(true, true).collect::<Vec<_>>(),
        [Shelf::Resources, Shelf::Library]
    );
    assert_eq!(store::read_local(&file).unwrap(), saved.layout);
}
