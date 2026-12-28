use super::{Fit, Framing, HomeScene, Preset, next_picture, place, storage};
use crate::file_work::FileWork;
use gpui_kit::{
    AppContext as _, Bounds, TestAppContext,
    component::Root,
    point, px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use std::time::Duration;
use storage::Mode;

fn picture_at(path: &std::path::Path, rgb: [u8; 3]) {
    image::RgbImage::from_pixel(24, 16, image::Rgb(rgb))
        .save(path)
        .unwrap();
}

#[test]
fn repeated_cpu_filters_keep_exact_pixels_after_the_first_upload() {
    for noise in [false, true] {
        let mut seed = 41u32;
        let frame = image::RgbaImage::from_fn(913, 617, |x, y| {
            if noise {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                image::Rgba(seed.to_le_bytes())
            } else {
                image::Rgba([(x / 13) as u8, 0, (y / 5) as u8, 155])
            }
        });
        let cached = gpui_kit::RenderImage::from_prepared_pixels(frame.clone());
        for _ in 0..3 {
            assert!(cached.with_frame(|pixels| pixels == &frame).unwrap());
        }
        assert_eq!(cached.frame_buffer(0), Some(&frame));
        assert!(cached.with_frame(|pixels| pixels == &frame).unwrap());
    }
}

#[test]
fn imported_photo_reuses_its_original_frame_and_preserves_blur_pixels() {
    use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage, codecs::png::PngEncoder};
    use std::sync::Arc;

    for (width, height) in [(1, 1), (1, 19), (31, 1), (21, 37), (137, 87), (2048, 9)] {
        let rgba = RgbaImage::from_fn(width, height, |x, y| {
            Rgba([
                (x * 23 + y * 51) as u8,
                (x * 91 + y * 11) as u8,
                (x * 17 + y * 139 + 103) as u8,
                (x * 17 + y * 27) as u8,
            ])
        });
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(rgba.as_raw(), width, height, ExtendedColorType::Rgba8)
            .unwrap();
        let photo = storage::import_bytes("gradient.png".into(), png).unwrap();
        let original = photo.render(0);
        let saved = photo.clone().saved();
        assert!(Arc::ptr_eq(&original, &saved.render(0)));

        for blur in 0..=16 {
            // Previous order: blur decoded RGBA, then convert to GPUI BGRA.
            let mut reference = if blur == 0 {
                rgba.clone()
            } else {
                let scale = width.max(height) as f32 / 1600.;
                image::imageops::fast_blur(&rgba, f32::from(blur) * scale.max(0.5))
            }
            .into_raw();
            for pixel in reference.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }

            let frame = photo.render(blur);
            let dimensions = frame.size(0);
            assert_eq!(
                (dimensions.width.0 as u32, dimensions.height.0 as u32),
                (width, height)
            );
            assert_eq!(
                frame.as_bytes(0).unwrap(),
                reference,
                "{width}×{height}, blur {blur}"
            );
        }
        assert!(Arc::ptr_eq(&original, &photo.render(0)));
    }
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
async fn home_picture_modes_preserve_the_saved_selection_and_release_art_when_off(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("profile");
    let first = temp.path().join("first.png");
    let second = temp.path().join("second.png");
    picture_at(&first, [12, 34, 56]);
    picture_at(&second, [50, 70, 90]);
    let all = storage::collect(&root, Default::default(), &[first, second]).unwrap();
    let photo = storage::open(&root, &all.assets[0]).unwrap();
    let pin = storage::select(
        &root,
        all,
        Some(&photo),
        Framing {
            x: 23,
            blur: 4,
            ..Default::default()
        },
    )
    .unwrap();
    let saved = storage::set_rotation(&root, &pin, true).unwrap();
    assert_eq!(saved.display, None, "old-style scene without the new field");
    assert_eq!(saved.mode(), Mode::Custom);
    cx.update(gpui_kit::init);
    let mut model = None;
    let window = cx.open_window(size(px(1000.), px(760.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let view = cx.new(|cx| {
            let mut s = HomeScene::new(root.clone(), files);
            s.ensure_loaded(cx);
            s
        });
        model = Some(view.clone());
        Root::new(view, w, cx)
    });
    let view = model.unwrap();
    let wait = Duration::from_secs(4);
    cx.wait_for(window.into(), wait, |_, cx| view.read(cx).active.is_some())
        .await;
    for (index, label, mode) in [
        (2usize, "关闭", Mode::Off),
        (0, "默认", Mode::Default),
        (1, "自定义", Mode::Custom),
        (2, "关闭", Mode::Off),
    ] {
        cx.update_window(window.into(), |_, w, cx| {
            let mut choices = w.within("scene-display");
            assert_eq!(choices.find(index).label(), Some(label));
            choices.click(index, cx);
        })
        .unwrap();
        cx.wait_for(window.into(), wait, |_, cx| {
            let s = view.read(cx);
            !s.working && s.config.as_ref().is_some_and(|c| c.mode() == mode)
        })
        .await;
        let persisted = storage::read(&root).unwrap();
        assert_eq!(persisted.mode(), mode);
        assert_eq!(persisted.active, saved.active);
        assert_eq!(persisted.framing, saved.framing);
        assert_eq!(persisted.assets, saved.assets);
        assert!(persisted.rotate);
        cx.update(|cx| {
            let s = view.read(cx);
            assert_eq!(s.backdrop(px(124.)).is_some(), mode != Mode::Off);
            assert_eq!(s.active.is_some(), mode == Mode::Custom);
            if mode == Mode::Off {
                assert!(s.valley.is_none());
                assert_eq!(s.title_choices().count(), 2);
            }
        });
    }

    // Even if the saved source becomes unavailable while off, entering the
    // homepage must not read it, start rotation, or fall back to the valley.
    for asset in &saved.assets {
        std::fs::remove_file(root.join(format!(
            "native-desktop/home-scene/images/{}.image",
            asset.id
        )))
        .unwrap();
    }
    let mut reopened = None;
    let reopened_window = cx.open_window(size(px(1000.), px(760.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let view = cx.new(|cx| {
            let mut s = HomeScene::new(root.clone(), files);
            s.set_home_visible(true, cx);
            s
        });
        reopened = Some(view.clone());
        Root::new(view, w, cx)
    });
    let reopened = reopened.unwrap();
    cx.wait_for(reopened_window.into(), wait, |_, cx| {
        let s = reopened.read(cx);
        !s.working && s.config.as_ref().is_some_and(|c| c.mode() == Mode::Off)
    })
    .await;
    cx.update(|cx| {
        let s = reopened.read(cx);
        assert!(s.notice.is_none());
        assert!(s.active.is_none() && s.valley.is_none());
        assert!(s.backdrop(px(124.)).is_none());
    });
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

    cx.update_window(window.into(), |_, w, cx| {
        w.within("scene-display").click(0usize, cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        let s = scene.read(cx);
        !s.working && s.active.is_none()
    })
    .await;
    let restored = storage::read(&root).unwrap();
    assert_eq!(restored.mode(), Mode::Default);
    assert_eq!(restored.active, edited.active);
    assert_eq!(restored.assets, gallery.assets);
    assert_eq!(restored.framing, edited.framing);

    // Opening a default image must not silently edit the previously pinned camp.
    cx.update_window(window.into(), |_, w, cx| w.click("scene-adjust", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("scene-apply").is_some()
    })
    .await;
    assert_eq!(storage::read(&root).unwrap(), restored);
    cx.update_window(window.into(), |_, w, cx| {
        w.click("scene-contain", cx);
        w.click("scene-apply", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("scene-apply").is_none()
    })
    .await;
    let custom = storage::read(&root).unwrap();
    assert_eq!(custom.mode(), Mode::Custom);
    assert_eq!(custom.active.as_deref(), Some(Preset::Daybreak.id()));
    assert_eq!(custom.framing.fit, Fit::Contain);
    assert_eq!(custom.framing.dim, Preset::Daybreak.framing().dim);
    assert_eq!(custom.assets, gallery.assets);
}

#[test]
fn both_default_landscapes_reload_their_own_crop_without_collecting_a_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("profile");
    for preset in [Preset::Daybreak, Preset::Valley] {
        let photo = storage::open_preset(preset).unwrap();
        let frame = Framing {
            x: 72,
            y: 29,
            dim: 10,
            ..preset.framing()
        };
        let saved =
            storage::select(&root, storage::read(&root).unwrap(), Some(&photo), frame).unwrap();
        let config = storage::read(&root).unwrap();
        assert_eq!(config, saved);
        assert!(config.assets.is_empty());
        assert_eq!(config.framing, frame);
        assert_eq!(config.scene_name(), preset.name());
        let active = super::pinned(&root, &config).unwrap().unwrap();
        assert_eq!(active.photo.picture.id(), preset.id());
        assert_eq!(active.image.as_bytes(0), photo.render(0).as_bytes(0));
    }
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
