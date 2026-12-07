use super::{Fit, Framing, HomeScene, Preset, next_picture, place, storage};
use crate::file_work::FileWork;
use gpui_kit::{
    AppContext as _, Bounds, TestAppContext,
    component::Root,
    point, px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use std::time::Duration;

fn picture_at(path: &std::path::Path, rgb: [u8; 3]) {
    image::RgbImage::from_pixel(24, 16, image::Rgb(rgb))
        .save(path)
        .unwrap();
}

#[test]
fn folder_relink_and_remove_do_not_retarget_or_touch_originals() {
    let t = tempfile::tempdir().unwrap();
    let profile = t.path().join("profile");
    let source = t.path().join("pictures");
    std::fs::create_dir_all(source.join("nested")).unwrap();
    let a = source.join("a.png");
    let b = source.join("nested/b.PNG");
    let replacement = t.path().join("replacement.png");
    picture_at(&a, [12, 23, 34]);
    picture_at(&b, [77, 43, 23]);
    picture_at(&replacement, [92, 43, 23]);
    std::fs::write(source.join("not-a-picture.txt"), "ignored").unwrap();

    let collected = storage::collect_folder(&profile, Default::default(), &source).unwrap();
    assert_eq!(
        collected
            .assets
            .iter()
            .map(|p| &*p.name)
            .collect::<Vec<_>>(),
        ["a.png", "b.PNG"]
    );
    assert!(collected.active.is_none());
    let original = collected.assets[0].clone();
    let photo = storage::open(&profile, &original).unwrap();
    let framing = Framing {
        x: 77,
        blur: 5,
        ..Default::default()
    };
    let applied = storage::select(&profile, collected, Some(&photo), framing).unwrap();
    let (relocated, _, warning) =
        storage::relink(&profile, &applied, &original.id, &replacement).unwrap();
    assert!(warning.is_none());
    assert_eq!(relocated.active, applied.active);
    assert_eq!(relocated.framing, framing);
    assert_eq!(relocated.selected().unwrap().name, "replacement.png");
    assert!(storage::open(&profile, &original).is_err());
    assert!(
        storage::remove(&profile, &applied, &original.id).is_err(),
        "old snapshot must not remove the new copy"
    );
    let (removed, warning) = storage::remove(&profile, &relocated, &original.id).unwrap();
    assert!(warning.is_none());
    assert_eq!(removed.assets.len(), 1);
    assert!(removed.active.is_none());
    assert!(storage::open(&profile, relocated.selected().unwrap()).is_err());
    assert_eq!(
        image::open(&a).unwrap().into_rgb8().get_pixel(0, 0).0,
        [12, 23, 34]
    );
    assert_eq!(
        image::open(&replacement)
            .unwrap()
            .into_rgb8()
            .get_pixel(0, 0)
            .0,
        [92, 43, 23]
    );
}

#[gpui_kit::test]
async fn home_rotation_advances_only_on_entry_without_rewriting_the_pin(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("profile");
    let a = t.path().join("a.png");
    let b = t.path().join("b.png");
    let c = t.path().join("c.png");
    picture_at(&a, [10, 20, 30]);
    picture_at(&b, [20, 30, 40]);
    picture_at(&c, [30, 40, 50]);
    let collected = storage::collect(&root, Default::default(), &[a, b, c]).unwrap();
    let first = collected.assets[0].id.clone();
    let missing = &collected.assets[1].id;
    let third = collected.assets[2].id.clone();
    let photo = storage::open(&root, &collected.assets[0]).unwrap();
    let pin = storage::select(&root, collected.clone(), Some(&photo), Default::default()).unwrap();
    let configured = storage::set_rotation(&root, &pin, true).unwrap();
    std::fs::remove_file(root.join(format!("native-desktop/home-scene/images/{missing}.image")))
        .unwrap();

    let alternate = next_picture(&root, &configured, Some(&first), None)
        .unwrap()
        .unwrap();
    assert_eq!(alternate.photo.picture.id(), third);
    let mut entity = None;
    cx.update(|cx| {
        gpui_kit::init(cx);
    });
    let window = cx.open_window(size(px(950.), px(720.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let view = cx.new(|cx| {
            let mut model = HomeScene::new(root.clone(), files);
            model.set_home_visible(true, cx);
            model
        });
        entity = Some(view.clone());
        Root::new(view, w, cx)
    });
    let view = entity.unwrap();
    let shown = |app: &gpui_kit::App, want: &str| view.read(app).displayed_id() == Some(want);
    let wait = Duration::from_secs(4);
    cx.wait_for(window.into(), wait, |_, app| shown(app, &third))
        .await;
    cx.update(|app| {
        view.update(app, |s, cx| {
            s.set_home_visible(true, cx);
            assert!(!s.working);
        })
    });
    cx.update(|app| assert!(shown(app, &third)));
    cx.update(|app| {
        view.update(app, |s, cx| {
            s.set_home_visible(false, cx);
            s.set_home_visible(true, cx);
        })
    });
    cx.wait_for(window.into(), wait, |_, app| shown(app, &first))
        .await;
    assert_eq!(storage::read(&root).unwrap(), configured);
}

#[gpui_kit::test]
async fn blue_camp_uses_builtin_art_and_retains_framing_without_gallery_copy(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("profile");
    let a = temp.path().join("a.png");
    let b = temp.path().join("b.png");
    picture_at(&a, [12, 34, 56]);
    picture_at(&b, [34, 56, 78]);
    let gallery = storage::collect(&root, Default::default(), &[a, b]).unwrap();
    let mut scene = None;
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(true);
    });
    let window = cx.open_window(size(px(1120.), px(860.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let view = cx.new(|cx| {
            let mut model = HomeScene::new(root.clone(), files);
            model.ensure_loaded(cx);
            model
        });
        scene = Some(view.clone());
        Root::new(view, w, cx)
    });
    let scene = scene.unwrap();
    let wait = Duration::from_secs(4);
    let camp = Preset::BLUE_CAMP_ID;
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("scene-blue-camp")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("scene-blue-camp", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        scene
            .read(cx)
            .active
            .as_ref()
            .is_some_and(|s| s.photo.picture.id() == camp)
    })
    .await;
    let chosen = storage::read(&root).unwrap();
    assert_eq!(chosen.scene_name(), "蓝夜营地");
    assert_eq!(chosen.framing, Preset::BlueCamp.framing());
    assert!(!chosen.rotate);
    assert_eq!(chosen.assets, gallery.assets);
    cx.update(|cx| {
        let art = &scene.read(cx).active.as_ref().unwrap().image;
        assert_eq!((art.size(0).width.0, art.size(0).height.0), (2880, 960));
        let bgra = art.as_bytes(0).unwrap();
        assert_eq!(bgra[3], 255);
        assert_ne!(&bgra[..4], &bgra[bgra.len() - 4..]);
    });

    for (action, fit) in [("scene-cancel", Fit::Cover), ("scene-apply", Fit::Contain)] {
        cx.update_window(window.into(), |_, w, cx| w.click("scene-adjust", cx))
            .unwrap();
        cx.wait_for(window.into(), wait, |w, _| w.try_find(action).is_some())
            .await;
        cx.update_window(window.into(), |_, w, cx| {
            w.click("scene-contain", cx);
            w.click(action, cx);
        })
        .unwrap();
        cx.wait_for(window.into(), wait, |w, _| w.try_find(action).is_none())
            .await;
        let config = storage::read(&root).unwrap();
        assert_eq!(config.active.as_deref(), Some(camp));
        assert_eq!(config.framing.fit, fit);
        assert_eq!(config.assets, gallery.assets);
    }
    let edited = storage::read(&root).unwrap();
    assert_eq!(
        edited.framing,
        Framing {
            fit: Fit::Contain,
            ..chosen.framing
        }
    );

    // Reload the same preset and frame without any user file.
    cx.update(|cx| scene.update(cx, |s, cx| s.load(cx)));
    cx.wait_for(window.into(), wait, |_, cx| {
        let s = scene.read(cx);
        !s.working
            && s.active
                .as_ref()
                .is_some_and(|a| a.photo.picture.id() == camp)
    })
    .await;
    assert_eq!(storage::read(&root).unwrap(), edited);

    cx.update_window(window.into(), |_, w, cx| w.click("scene-default", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        let s = scene.read(cx);
        !s.working && s.active.is_none()
    })
    .await;
    let restored = storage::read(&root).unwrap();
    assert!(restored.active.is_none());
    assert_eq!(restored.assets, gallery.assets);
    assert_eq!(restored.framing, Framing::default());
}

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
