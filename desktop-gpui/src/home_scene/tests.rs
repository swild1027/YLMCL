use super::{Fit, Framing, HomeScene, place, storage};
use crate::file_work::FileWork;
use gpui_kit::{
    AppContext as _, Bounds, TestAppContext,
    component::Root,
    point, px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use std::time::Duration;

#[test]
fn image_fit_uses_signed_free_space_for_both_crop_and_letterbox() {
    let frame = Bounds {
        origin: point(px(10.), px(15.)),
        size: size(px(100.), px(50.)),
    };
    let image = size(px(50.), px(50.));
    let photo = Framing {
        x: 80,
        y: 60,
        ..Default::default()
    };
    let crop = place(frame, image, photo);
    assert_eq!(crop.size, size(px(100.), px(100.)));
    assert_eq!(crop.origin.x, px(10.));
    assert!((crop.origin.y + px(15.)).abs() < px(0.01));
    let contain = place(
        frame,
        image,
        Framing {
            fit: Fit::Contain,
            ..photo
        },
    );
    assert_eq!(contain.size, size(px(50.), px(50.)));
    assert_eq!(contain.origin, point(px(50.), px(15.)));
}

#[gpui_kit::test]
async fn home_framing_compare_is_transient_and_apply_uses_a_managed_copy(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("profile");
    let source = t.path().join("合成取景图.png");
    let unchanged = image::RgbImage::from_fn(960, 540, |x, y| {
        image::Rgb([(x / 4 % 256) as u8, (y / 3 % 256) as u8, 120])
    });
    unchanged.save(&source).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(true);
    });
    let window = cx.open_window(size(px(1100.), px(800.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let view = cx.new(|cx| {
            let mut model = HomeScene::new(root.clone(), files);
            model.ensure_loaded(cx);
            model
        });
        Root::new(view, w, cx)
    });
    let wait = Duration::from_secs(4);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("scene-choose")
            .is_some_and(|r| r.disabled() != Some(true))
    })
    .await;
    for action in ["scene-cancel", "scene-apply"] {
        cx.update_window(window.into(), |_, w, cx| w.click("scene-choose", cx))
            .unwrap();
        cx.simulate_path_prompt_response(|_| Some(vec![source.clone()]));
        cx.wait_for(window.into(), wait, |w, _| w.try_find(action).is_some())
            .await;
        cx.update_window(window.into(), |_, w, cx| {
            w.simulate_next_frame(cx);
            let photo = w.find("scene-drag-preview").bounds();
            let start = photo.origin + point(photo.size.width * 0.45, photo.size.height * 0.40);
            let end = photo.origin + point(photo.size.width * 0.76, photo.size.height * 0.32);
            w.drag(start, end, cx);
        })
        .unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            w.click("scene-contain", cx);
            w.click("scene-compare", cx);
        })
        .unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("scene-compare").label(), Some("返回效果预览"));
        })
        .unwrap();
        assert!(storage::read(&root).unwrap().assets.is_empty());
        cx.update_window(window.into(), |_, w, cx| w.click(action, cx))
            .unwrap();
        cx.wait_for(window.into(), wait, |w, _| w.try_find(action).is_none())
            .await;
    }
    let config = storage::read(&root).unwrap();
    assert_eq!(config.assets.len(), 1);
    assert_eq!(config.framing.fit, Fit::Contain);
    assert!(config.framing.x >= 65);
    assert!(config.framing.y <= 45);
    assert_eq!(config.framing.dim, Framing::default().dim);
    assert!(storage::open(&root, config.selected().unwrap()).is_ok());
    assert_eq!(image::open(&source).unwrap().into_rgb8(), unchanged);

    cx.update_window(window.into(), |_, w, cx| w.click("scene-add-library", cx))
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![source.clone()]));
    cx.wait_for(window.into(), wait, |_, _| {
        storage::read(&root).unwrap().assets.len() == 2
    })
    .await;
    let with_library = storage::read(&root).unwrap();
    assert_eq!(with_library.active, config.active);
    assert_eq!(with_library.framing, config.framing);
}
