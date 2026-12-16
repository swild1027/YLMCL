use crate::{Desktop, Page, file_work::FileWork};
use gpui_kit::{
    App, AppContext as _, ExternalPaths, FileDropEvent, InputEvent as _, MouseButton, Pixels,
    Point, TestAppContext, Window,
    component::Root,
    point, px, size,
    test::{TestAppContextExt, TestEventExt, TestQueryExt, TestWindowExt},
};
use std::{fs, path::Path, sync::Arc, time::Duration};
use ylmcl_app::{AppConfig, AppService};

fn enter(w: &mut Window, files: &[&Path], cx: &mut App) {
    enter_at(w, files, point(px(600.), px(450.)), cx);
}

fn enter_at(w: &mut Window, files: &[&Path], position: Point<Pixels>, cx: &mut App) {
    w.dispatch_event(
        FileDropEvent::Entered {
            position,
            paths: ExternalPaths(files.iter().map(|p| p.to_path_buf()).collect()),
        }
        .to_platform_input(),
        cx,
    );
}

fn drop_here(w: &mut Window, cx: &mut App) {
    submit_at(w, point(px(600.), px(450.)), cx);
}

fn submit_at(w: &mut Window, position: Point<Pixels>, cx: &mut App) {
    w.dispatch_event(FileDropEvent::Submit { position }.to_platform_input(), cx);
}

#[gpui_kit::test]
async fn file_drop_requires_confirmation_and_replacing_path_keeps_the_draft(
    cx: &mut TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("profile");
    let archive = tmp.path().join("岛屿.json");
    let next = tmp.path().join("河谷.json");
    let unrelated = tmp.path().join("不可执行.exe");
    for file in [&archive, &next, &unrelated] {
        fs::write(file, b"synthetic").unwrap();
    }
    fs::write(&archive, r#"{"targets":[]}"#).unwrap();
    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let rt = tokio::runtime::Runtime::new().unwrap();
    let handle = rt.handle().clone();
    let (settings, preferences) = crate::preferences::Panel::load(data.clone(), handle.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        crate::session_window::init(cx);
        cx.set_global(preferences);
        cx.set_reduce_motion(true);
        crate::view::install_theme(Page::Player, cx);
    });
    let window = cx.open_window(size(px(1200.), px(900.)), |w, cx| {
        let settings = cx.new(|_| settings);
        let files = FileWork::Headless(cx.background_executor().clone());
        let desktop = cx.new(|cx| Desktop::new(data, app.clone(), handle, settings, files, w, cx));
        Root::new(desktop, w, cx)
    });
    let limit = Duration::from_secs(4);
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        enter(w, &[&archive], cx);
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("local-drop-hint")
            .is_some_and(|r| r.label() == Some("松开以识别内容"))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("local-drop-hint").is_none() && w.try_find("pack-install").is_none()
    })
    .await;

    cx.update_window(window.into(), |_, w, cx| enter(w, &[&unrelated], cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("local-drop-hint")
            .is_some_and(|r| r.label() == Some("无法导入这项内容"))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| drop_here(w, cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("local-drop-hint").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, _| {
        assert!(w.try_find("pack-install").is_none())
    })
    .unwrap();

    cx.update_window(window.into(), |_, w, cx| enter(w, &[&archive], cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("local-drop-hint").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| drop_here(w, cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("pack-recognized").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        assert_eq!(w.find("pack-recognized").label(), Some("FTB"));
        assert_eq!(
            w.find("pack-file-name").label(),
            archive.file_name().and_then(|n| n.to_str())
        );
        assert!(w.try_find_by_label("整合包文件路径").is_none());
        assert!(w.try_find("keep-material-estimate").is_none());
        w.click("keep-material", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("keep-material-estimate").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("keep-material", cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("keep-material-estimate").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("pack-edit-path", cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find_by_label("整合包文件路径").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        assert_eq!(w.find_by_label("整合包文件路径").value(), archive.to_str());
        let at = w.find_by_label("游戏名称（选填）").bounds().center();
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
        w.input("保留我的名称", cx);
    })
    .unwrap();
    let path_field = cx
        .update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            let target = w.find_by_label("整合包文件路径").bounds().center();
            enter_at(w, &[&next], target, cx);
            w.render_frame(cx);
            target
        })
        .unwrap();
    cx.update_window(window.into(), |_, w, cx| submit_at(w, path_field, cx))
        .unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find_by_label("整合包文件路径").value(), archive.to_str());
        w.click("pack-browse", cx);
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| None);
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("pack-browse")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        assert_eq!(w.find_by_label("整合包文件路径").value(), archive.to_str());
        w.click("pack-browse", cx);
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![next.clone()]));
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("pack-file-name")
            .is_some_and(|e| e.label() == next.file_name().and_then(|n| n.to_str()))
            && w.try_find_by_label("整合包文件路径").is_none()
            && w.try_find("pack-recognized").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        assert_eq!(
            w.find_by_label("游戏名称（选填）").value(),
            Some("保留我的名称")
        );
        w.click("pack-cancel", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("pack-install").is_none()
    })
    .await;
    assert!(app.active_downloads().tasks.is_empty());
    assert!(app.download_history(0, 10).tasks.is_empty());
}
