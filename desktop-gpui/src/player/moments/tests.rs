use crate::{
    Desktop, Page,
    file_work::FileWork,
    home_scene::{Fit, storage},
    player::{Row, Shelf},
};
use gpui_kit::{
    AppContext as _, MouseButton, SharedString, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestEventExt, TestQueryExt, TestWindowExt},
};
use std::{fs, sync::Arc, time::Duration};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    CreateInstanceRequest,
    player::{PlayerRequest, PlayerResult},
};

#[gpui_kit::test]
async fn player_moments_saves_and_frames_only_on_explicit_apply(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("profile");
    let photo = tmp.path().join("landscape.png");
    image::RgbaImage::from_pixel(120, 68, image::Rgba([33, 85, 133, 255]))
        .save(&photo)
        .unwrap();
    let original = fs::read(&photo).unwrap();
    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let instance = app
        .create_instance(CreateInstanceRequest::new("测试日记", "1.20.1"))
        .unwrap();
    let id = instance.id.clone();
    let other = app
        .create_instance(CreateInstanceRequest::new("另一份游戏", "1.20.1"))
        .unwrap()
        .id;
    let rt = tokio::runtime::Runtime::new().unwrap();
    let handle = rt.handle().clone();
    let (settings, preferences) = crate::preferences::Panel::load(data.clone(), handle.clone());
    let mut issues = Vec::new();
    let shelf = Shelf {
        rows: Arc::new(vec![Row::read(&app, instance, &mut issues)]),
        selected: Some(id.clone()),
        accounts: app.accounts().map_err(|e| e.message),
        login: Ok(None),
        issues: issues.into(),
        storage_attention: None,
    };
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        crate::session_window::init(cx);
        cx.set_global(preferences);
        cx.set_reduce_motion(true);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut opened = None;
    let window = cx.open_window(size(px(1200.), px(980.)), |w, cx| {
        let settings = cx.new(|_| settings);
        let files = FileWork::Headless(cx.background_executor().clone());
        let desktop = cx.new(|cx| {
            let mut desktop =
                Desktop::new(data.clone(), app.clone(), handle, settings, files, w, cx);
            desktop.page = Page::Library;
            desktop.shelf = Some(shelf);
            desktop
        });
        opened = Some(desktop.clone());
        Root::new(desktop, w, cx)
    });
    let desktop = opened.unwrap();
    let wait = Duration::from_secs(8);
    cx.update_window(window.into(), |_, w, cx| {
        desktop.update(cx, |s, cx| s.manage(&id, false, w, cx))
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("open-instance-moments").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("open-instance-moments", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("moment-compose").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        assert_eq!(w.find("save-moment").disabled(), Some(true));
        w.click("attach-moment-image", cx);
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| None);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("attach-moment-image")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        assert!(w.try_find("moment-attachment").is_none());
        let focus = w.find_by_label("记下这一刻").bounds().center();
        w.pointer_down(focus, MouseButton::Left, cx);
        w.pointer_up(focus, MouseButton::Left, cx);
        w.input("找到了一片海", cx);
        w.click("save-moment", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("moment-note").is_some()
    })
    .await;

    cx.update_window(window.into(), |_, w, cx| w.click("compose-moment", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("attach-moment-image").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("attach-moment-image", cx))
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![photo.clone()]));
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("moment-attachment").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("remove-moment-image", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("save-moment")
            .is_some_and(|e| e.disabled() == Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("return-to-moments", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("moment-note").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("compose-moment", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("attach-moment-image").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("attach-moment-image", cx))
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![photo.clone()]));
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("moment-attachment").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("save-moment", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("moment-photo").is_some()
    })
    .await;

    // Removing the user's original file must not break the saved screenshot
    // or subsequent framing: both read the engine's verified album copy.
    fs::remove_file(&photo).unwrap();
    for action in ["scene-cancel", "scene-apply"] {
        cx.update_window(window.into(), |_, w, cx| w.click("frame-moment", cx))
            .unwrap();
        cx.wait_for(window.into(), wait, |w, _| w.try_find(action).is_some())
            .await;
        assert!(storage::read(&data).unwrap().active.is_none());
        assert!(storage::read(&data).unwrap().assets.is_empty());
        cx.update_window(window.into(), |_, w, cx| {
            w.simulate_next_frame(cx);
            w.click("scene-contain", cx);
            w.click(action, cx);
        })
        .unwrap();
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find(action).is_none() && w.try_find("moment-photo").is_some()
        })
        .await;
    }
    let scene = storage::read(&data).unwrap();
    assert_eq!(scene.assets.len(), 1);
    assert!(scene.active.is_some());
    assert_eq!(scene.framing.fit, Fit::Contain);

    let list = |instance_id| {
        let PlayerResult::Moments(records) = rt
            .block_on(app.player_tool(PlayerRequest::ListMoments { instance_id }))
            .unwrap()
        else {
            panic!("expected album")
        };
        records
    };
    let records = list(id.clone());
    assert_eq!(records.len(), 2);
    let note = records.iter().find(|m| !m.note.is_empty()).unwrap();
    assert_eq!(note.note, "找到了一片海");
    assert!(note.image_digest.is_none());
    let image = records.iter().find(|m| m.image_digest.is_some()).unwrap();
    assert!(image.note.is_empty());
    assert_eq!(app.moment_image(&id, &image.id).unwrap(), original);
    assert!(list(other).is_empty());

    // Reopen the album and select the older, text-only record.
    cx.update_window(window.into(), |_, w, cx| {
        w.within("dialog-close").click("close", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("frame-moment").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("open-instance-moments", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find_by_label("我的时刻").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        let focus = w.find_by_label("我的时刻").bounds().center();
        w.pointer_down(focus, MouseButton::Left, cx);
        w.pointer_up(focus, MouseButton::Left, cx);
    })
    .unwrap();
    let choice = SharedString::from(format!("option-{}", note.id));
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find(choice.clone()).is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click(choice.clone(), cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("moment-note").is_some() && w.try_find("frame-moment").is_none()
    })
    .await;
}
