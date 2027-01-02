use crate::{
    Desktop, Page,
    file_work::FileWork,
    player::{Row, Shelf},
    preferences,
};
use gpui_kit::{
    AppContext as _, Entity, ScrollDelta, SharedString, TestAppContext, WindowHandle,
    component::Root,
    point, px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use std::{sync::Arc, time::Duration};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::CreateInstanceRequest;

const WAIT: Duration = Duration::from_secs(4);

fn record(service: &Arc<AppService>, title: String) -> Row {
    let game = service
        .create_instance(CreateInstanceRequest::new(title, "1.20.1"))
        .unwrap();
    let mut issues = Vec::new();
    let row = Row::read(service, game, &mut issues);
    assert!(issues.is_empty());
    row
}

fn root(
    cx: &mut TestAppContext,
    app: Arc<AppService>,
    dir: std::path::PathBuf,
    handle: tokio::runtime::Handle,
    shelf: Shelf,
) -> (WindowHandle<Root>, Entity<Desktop>) {
    let (settings, preferences) = preferences::Panel::load(dir.clone(), handle.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        crate::session_window::init(cx);
        cx.set_global(preferences);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut desktop = None;
    let window = cx.open_window(size(px(1200.), px(840.)), |w, cx| {
        let settings = cx.new(|_| settings);
        let files = FileWork::Headless(cx.background_executor().clone());
        let entity = cx.new(|cx| {
            let mut app = Desktop::new(dir, app, handle, settings, files, w, cx);
            app.page = Page::Library;
            app.shelf = Some(shelf);
            app
        });
        desktop = Some(entity.clone());
        Root::new(entity, w, cx)
    });
    (window, desktop.unwrap())
}

#[test]
fn streamed_png_preserves_area_weights_and_non_png_fallback() {
    use gpui_kit::{Image, ImageFormat, SvgRenderer};
    use image::{DynamicImage, Rgba, RgbaImage};
    let decode = |bytes, format| {
        Image::from_bytes(format, bytes)
            .into_icon()
            .decode_for_element(SvgRenderer::new(Arc::new(())), true)
    };
    for (w, h) in [(513, 331), (3, 613), (641, 1), (259, 259), (256, 128)] {
        let rgba = RgbaImage::from_fn(w, h, |x, y| {
            Rgba([
                (x * 19) as u8,
                (y * 37) as u8,
                (x + y) as u8,
                (x * 27 + y) as u8,
            ])
        });
        let rgb = DynamicImage::ImageRgba8(rgba);
        for input in [
            rgb.clone(),
            DynamicImage::ImageRgb8(rgb.to_rgb8()),
            DynamicImage::ImageLuma8(rgb.to_luma8()),
            DynamicImage::ImageLumaA8(rgb.to_luma_alpha8()),
        ] {
            let mut png = std::io::Cursor::new(vec![]);
            input.write_to(&mut png, image::ImageFormat::Png).unwrap();
            let mut webp = std::io::Cursor::new(vec![]);
            input
                .to_rgba8()
                .write_to(&mut webp, image::ImageFormat::WebP)
                .unwrap();
            let bytes = png.into_inner();
            let a = decode(bytes.clone(), ImageFormat::Png).unwrap();
            let b = decode(webp.into_inner(), ImageFormat::Webp).unwrap();
            assert_eq!(a.size(0), b.size(0));
            assert!(
                a.as_bytes(0) == b.as_bytes(0),
                "poster mismatch for {w}x{h} {:?}",
                input.color()
            );
            assert!(decode(bytes[..bytes.len() / 2].to_vec(), ImageFormat::Png).is_err());
        }
    }
}

#[gpui_kit::test]
fn cover_posters_preserve_alpha_and_keep_full_images_independent(cx: &mut TestAppContext) {
    use gpui_kit::{Image, ImageFormat, SvgRenderer};
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_fn(512, 256, |x, _| {
        if x % 2 == 0 {
            image::Rgba([255, 0, 0, 255])
        } else {
            image::Rgba([0, 255, 0, 0])
        }
    })
    .write_to(&mut png, image::ImageFormat::Png)
    .unwrap();
    let source = Image::from_bytes(ImageFormat::Png, png.into_inner());
    let icon = Arc::new(source.clone().into_icon());
    let full = Arc::new(source);
    assert_ne!(icon.id(), full.id());
    assert_eq!(icon.bytes, full.bytes);
    let clipboard = icon.to_image_data(SvgRenderer::new(Arc::new(()))).unwrap();
    assert_eq!(clipboard.frame_buffer(0).unwrap().dimensions(), (512, 256));
    cx.update(|cx| {
        gpui_kit::init(cx);
        icon.prime_decode(cx);
        full.prime_decode(cx);
    });
    cx.run_until_parked();
    cx.add_empty_window().update(|w, cx| {
        let rendered = icon.clone().get_render_image(w, cx).unwrap();
        let pixels = rendered.frame_buffer(0).unwrap();
        assert_eq!(pixels.dimensions(), (256, 128));
        assert_eq!(pixels.get_pixel(0, 0).0, [0, 0, 255, 128]);
        assert_eq!(icon.cached_still_bytes(cx), Some(256 * 128 * 4));
        Image::evict_stills(std::slice::from_ref(&icon), cx);
        assert_eq!(icon.cached_still_bytes(cx), None);
        assert_eq!(full.cached_still_bytes(cx), Some(512 * 256 * 4));
    });
}

#[gpui_kit::test]
fn cold_cover_budget_preserves_home_tail_and_counts_shared_pixels_once(cx: &mut TestAppContext) {
    use gpui_kit::{Image, ImageFormat};
    let temp = tempfile::tempdir().unwrap();
    let service = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(temp.path().into()),
            ..Default::default()
        })
        .unwrap(),
    );
    let mut rows: Vec<_> = (0..8)
        .map(|i| record(&service, format!("游戏 {i}")))
        .collect();
    for (i, row) in rows.iter_mut().enumerate() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(64, 64, image::Rgba([i as u8, 123, 52, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        row.art = Arc::new(Image::from_bytes(ImageFormat::Png, png.into_inner()));
    }
    rows[3].art = rows[2].art.clone();
    let shelf = Shelf {
        selected: Some(rows[7].instance.id.clone()),
        rows: Arc::new(rows),
        accounts: service.accounts().map_err(|e| e.message),
        login: Ok(None),
        issues: Arc::default(),
        storage_attention: None,
    };
    cx.update(|cx| {
        gpui_kit::init(cx);
        for (i, row) in shelf.rows.iter().enumerate() {
            if i != 6 {
                row.art.prime_decode(cx);
            }
        }
    });
    cx.run_until_parked();
    const COST: usize = 64 * 64 * 4;
    cx.update(|cx| {
        assert_eq!(shelf.rows[5].art.cached_still_bytes(cx), Some(COST));
        shelf.trim_cover_cache(true, 2 * COST, cx);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        for (i, row) in shelf.rows.iter().enumerate() {
            let keep = matches!(i, 0..=4 | 7);
            assert_eq!(
                row.art.cached_still_bytes(cx),
                keep.then_some(COST),
                "game {i}"
            );
        }
        shelf.trim_cover_cache(false, 0, cx);
    });
    cx.update(|cx| {
        assert!(
            shelf
                .rows
                .iter()
                .all(|row| row.art.cached_still_bytes(cx).is_none())
        );
        shelf.rows[5].art.prime_decode(cx);
    });
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(shelf.rows[5].art.cached_still_bytes(cx), Some(COST)));
}

#[gpui_kit::test]
fn only_painted_game_rows_subscribe_to_local_files(cx: &mut TestAppContext) {
    use crate::player::covers::Cover;

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("data");
    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(dir.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    for i in 0..48 {
        let instance = app
            .create_instance(CreateInstanceRequest::new(format!("Demo {i:02}"), "1.20.1"))
            .unwrap();
        let path = dir
            .join("instances")
            .join(instance.id)
            .join("pack-cover.png");
        image::RgbaImage::from_pixel(12, 12, image::Rgba([i, 11, 50, 255]))
            .save(path)
            .unwrap();
    }
    let shelf = rt
        .block_on(crate::player::shelf(app.clone(), None, None))
        .unwrap();
    let rows = shelf.rows.clone();
    let (window, _desktop) = root(cx, app.clone(), dir, rt.handle().clone(), shelf);
    cx.update_window(window.into(), |_, w, cx| w.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let waiting: Vec<_> = rows
            .iter()
            .filter_map(|r| r.cover.as_ref())
            .filter(|c| cx.has_asset::<Cover>(c))
            .collect();
        assert!((1..20).contains(&waiting.len()), "{}", waiting.len());
        for source in waiting {
            let loaded = cx.fetch_asset::<Cover>(source).unwrap().unwrap();
            assert_eq!(loaded.frame_buffer(0).unwrap().dimensions(), (12, 12));
        }
        crate::player::covers::budget(cx, (0, 0), true);
        assert!(
            rows.iter()
                .all(|r| !cx.has_asset::<Cover>(r.cover.as_ref().unwrap()))
        );
    });
}

#[gpui_kit::test]
async fn virtual_library_keeps_the_tail_anchor_and_focus_through_the_real_details(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("isolated");
    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(dir.clone()),
            ..AppConfig::default()
        })
        .unwrap(),
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let rows: Vec<_> = (0..300)
        .map(|i| {
            let title = if i == 1 {
                "带有明显更长名称的整合包 · Extra Long Modpack Name".to_owned()
            } else {
                format!("实例 {i:03}")
            };
            record(&app, title)
        })
        .collect();
    let ids: Vec<_> = rows.iter().map(|row| row.instance.id.clone()).collect();
    let first = &ids[0];
    let last = &ids[299];
    let tail_button: SharedString = format!("choose-{last}").into();
    let shelf = Shelf {
        rows: Arc::new(rows),
        selected: Some(first.clone()),
        accounts: app.accounts().map_err(|e| e.message),
        login: Ok(None),
        issues: Arc::default(),
        storage_attention: None,
    };
    let (window, desktop) = root(cx, app.clone(), dir, runtime.handle().clone(), shelf);
    let initial = cx
        .update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            let header = w.find("library-header").bounds();
            let first_row = w
                .find(SharedString::from(format!("library-row:{first}")))
                .bounds();
            let long_row = w
                .find(SharedString::from(format!("library-row:{}", ids[1])))
                .bounds();
            assert_eq!(first_row.origin.x, header.origin.x);
            assert_eq!(first_row.size.width, header.size.width);
            assert_eq!(long_row.size.width, first_row.size.width);
            let more_x = |id: &str| {
                w.find(SharedString::from(format!("library-more:{id}")))
                    .bounds()
                    .origin
                    .x
            };
            assert_eq!(more_x(first), more_x(&ids[1]));
            ids.iter()
                .filter(|id| {
                    w.try_find(SharedString::from(format!("library-row:{id}")))
                        .is_some()
                })
                .count()
        })
        .unwrap();
    eprintln!("300 registered rows: {initial} initial GPUI row elements at 1200 × 840");
    assert!((1..=20).contains(&initial));

    cx.update_window(window.into(), |_, w, cx| {
        let focused = desktop
            .read(cx)
            .library_rows
            .instance_focus(first)
            .unwrap()
            .clone();
        focused.focus(w, cx);
        for _ in 0..220 {
            if w.try_find(tail_button.clone()).is_some_and(|r| r.visible()) {
                break;
            }
            w.scroll(
                "library-scroll",
                ScrollDelta::Pixels(point(px(0.), px(-520.))),
                cx,
            );
        }
        let state = &desktop.read(cx).library_rows.state;
        assert!(
            w.try_find(tail_button.clone()).is_some_and(|r| r.visible()),
            "tail should become visible after scrolling, at item {} of {}, scroll range: {:?}",
            state.logical_scroll_top().item_ix,
            state.item_count(),
            state.max_offset_for_scrollbar()
        );
        assert!(
            focused.is_focused(w),
            "scroll must retain the focused row, even offscreen"
        );
    })
    .unwrap();
    let old_y = cx
        .update_window(window.into(), |_, w, cx| {
            let b = w.find(tail_button.clone()).bounds();
            w.click(tail_button.clone(), cx);
            b.origin.y
        })
        .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("back-instance").is_some()
    })
    .await;
    cx.wait_for(window.into(), WAIT, |_, cx| {
        desktop
            .read(cx)
            .manager
            .as_ref()
            .is_some_and(|m| m.read(cx).can_bookmark(cx))
    })
    .await;
    cx.update(|cx| {
        assert_eq!(
            desktop
                .read(cx)
                .manager
                .as_ref()
                .unwrap()
                .read(cx)
                .instance_id(),
            last
        );
    });

    // The registry can append or insert while the details are visible.
    let inserted = record(&app, "扫描中新增的行".into());
    cx.update(|cx| {
        desktop.update(cx, |d, cx| {
            Arc::make_mut(&mut d.shelf.as_mut().unwrap().rows).insert(0, inserted);
            d.library_rows.invalidate();
            cx.notify();
        })
    });
    cx.update_window(window.into(), |_, w, cx| w.click("back-instance", cx))
        .unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        w.simulate_next_frame(cx);
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, cx| {
        let d = desktop.read(cx);
        d.page == Page::Library
            && d.library_rows
                .instance_focus(last)
                .is_some_and(|f| f.is_focused(w))
            && w.try_find(tail_button.clone()).is_some_and(|r| r.visible())
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        let new_y = w.find(tail_button.clone()).bounds().origin.y;
        assert!(
            (new_y - old_y).abs() <= px(3.),
            "return keeps the row relative to the viewport"
        );
        assert!(
            desktop.read(cx).manager.is_none(),
            "a pristine history entry must not retain the live editor"
        );
        w.click("nav-forward", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("back-instance").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        let editor = desktop.read(cx).manager.as_ref().unwrap().read(cx);
        assert_eq!(editor.instance_id(), last);
        assert!(
            editor.can_bookmark(cx),
            "restoring a pristine overview does not re-fetch its readback"
        );
        w.click("toggle-instance-presentation", cx);
    })
    .unwrap();
    cx.update_window(window.into(), |_, w, cx| w.press("alt-left", cx))
        .unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        w.simulate_next_frame(cx);
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, cx| {
        desktop
            .read(cx)
            .library_rows
            .instance_focus(last)
            .is_some_and(|f| f.is_focused(w))
            && w.try_find(tail_button.clone()).is_some_and(|r| r.visible())
    })
    .await;
    assert_eq!(
        app.list_instances()
            .unwrap()
            .selected_instance_id
            .as_deref(),
        Some(first.as_str())
    );

    // Pointer scrolls normally back through the single reading surface.
    cx.update_window(window.into(), |_, w, cx| {
        for _ in 0..220 {
            if w.try_find("library-search").is_some_and(|r| r.visible()) {
                break;
            }
            w.scroll(
                "library-scroll",
                ScrollDelta::Pixels(point(px(0.), px(520.))),
                cx,
            );
        }
        w.click("library-search", cx);
        w.input("实例 120", cx);
    })
    .unwrap();
    let middle: SharedString = format!("choose-{}", ids[120]).into();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find(middle.clone()).is_some_and(|r| r.visible())
    })
    .await;
    cx.update(|cx| {
        assert_eq!(
            desktop
                .read(cx)
                .library_rows
                .items
                .iter()
                .filter(|r| matches!(r, super::Item::Instance(..)))
                .count(),
            1
        );
    });
}

#[gpui_kit::test]
async fn virtual_library_delete_confirms_the_exact_directory_and_preserves_its_neighbors(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("isolated");
    let game = temp.path().join("external-fixture");
    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(dir.clone()),
            ..AppConfig::default()
        })
        .unwrap(),
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let version = |name: &str| {
        let folder = game.join("versions").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join(format!("{name}.json")),
            format!(r#"{{"id":"{name}","mainClass":"sample.Main"}}"#),
        )
        .unwrap();
        folder
    };
    let target_path = version("1.20.1");
    let sibling_path = version("1.20.2");
    let saves = game.join("saves");
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(saves.join("world.sentinel"), b"do not remove").unwrap();
    let pool = app
        .add_version_root(ylmcl_contract::AddVersionRootRequest { path: game.clone() })
        .unwrap();
    let root_id = |version: &str| {
        pool.versions
            .iter()
            .find(|v| v.version_id == version)
            .unwrap()
            .instance_id
            .clone()
            .unwrap()
    };
    let target = root_id("1.20.1");
    let sibling = root_id("1.20.2");
    for id in [&target, &sibling] {
        let settings = app.instance_presentation(id).unwrap().0.settings;
        let mut edited = settings.clone();
        edited.display_name = Some("同名版本".into());
        app.save_instance_presentation(id, &settings, &edited)
            .unwrap();
    }
    let rows = [&target, &sibling]
        .into_iter()
        .map(|id| Row::read(&app, app.instance(id).unwrap(), &mut vec![]))
        .collect();
    let shelf = Shelf {
        rows: Arc::new(rows),
        selected: Some(sibling.clone()),
        accounts: app.accounts().map_err(|e| e.message),
        login: Ok(None),
        issues: Arc::default(),
        storage_attention: None,
    };
    let (window, desktop) = root(cx, app.clone(), dir, runtime.handle().clone(), shelf);
    let actions: SharedString = format!("library-more:{target}").into();
    for confirm in [false, true] {
        cx.update_window(window.into(), |_, w, cx| {
            w.click(actions.clone(), cx);
            // Up wraps to the last action, “删除游戏…”.
            w.press("up", cx);
            w.press("enter", cx);
        })
        .unwrap();
        cx.wait_for(window.into(), WAIT, |w, _| {
            w.try_find("library-delete-path").is_some()
                && w.try_find("confirm-library-delete")
                    .is_some_and(|e| e.disabled() != Some(true))
        })
        .await;
        assert!(target_path.is_dir(), "inspection alone must not delete");
        if confirm {
            let original = game.join("test-original");
            let returned = game.join("test-returned");
            std::fs::rename(&target_path, &original).unwrap();
            std::fs::create_dir_all(target_path.join("saves")).unwrap();
            std::fs::write(target_path.join("saves/new.world"), b"keep").unwrap();
            cx.update_window(window.into(), |_, w, cx| {
                w.click("confirm-library-delete", cx)
            })
            .unwrap();
            cx.wait_for(window.into(), WAIT, |w, _| {
                w.try_find("library-delete-error").is_some()
                    && w.try_find("confirm-library-delete").is_none()
            })
            .await;
            assert_eq!(
                std::fs::read(target_path.join("saves/new.world")).unwrap(),
                b"keep"
            );
            assert!(app.instance(&target).is_ok());
            std::fs::rename(&target_path, &returned).unwrap();
            std::fs::rename(&original, &target_path).unwrap();
            cx.update_window(window.into(), |_, w, cx| {
                w.click("retry-library-delete", cx)
            })
            .unwrap();
            cx.wait_for(window.into(), WAIT, |w, _| {
                w.try_find("confirm-library-delete")
                    .is_some_and(|e| e.disabled() != Some(true))
            })
            .await;
        }
        cx.update_window(window.into(), |_, w, cx| {
            if confirm {
                w.click("confirm-library-delete", cx);
            } else {
                // Initial Enter must cancel, even when the preview finished.
                w.press("enter", cx);
            }
        })
        .unwrap();
        cx.wait_for(window.into(), WAIT, |w, cx| {
            w.try_find("confirm-library-delete").is_none()
                && (!confirm
                    || desktop
                        .read(cx)
                        .shelf
                        .as_ref()
                        .is_some_and(|s| s.rows.iter().all(|row| row.instance.id != target)))
        })
        .await;
        assert_eq!(target_path.exists(), !confirm);
        assert!(sibling_path.is_dir());
        assert_eq!(
            std::fs::read(saves.join("world.sentinel")).unwrap(),
            b"do not remove"
        );
    }
    assert!(app.instance(&target).is_err());
    assert!(app.instance(&sibling).is_ok());
}

#[gpui_kit::test]
async fn history_dialog_creates_captures_and_recovers_without_overwrite(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("profile");
    let service = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(dir.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let sample = record(&service, "历史测试".into());
    let instance = sample.instance.clone();
    let world = instance.game_dir.join("saves/Demo");
    std::fs::create_dir_all(&world).unwrap();
    std::fs::write(world.join("level.dat"), HISTORY_LEVEL).unwrap();
    let world_record = service.world_listing(&instance.id).unwrap().0.remove(0);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let shelf = Shelf {
        rows: Arc::new(vec![sample]),
        selected: Some(instance.id.clone()),
        accounts: service.accounts().map_err(|e| e.message),
        login: Ok(None),
        issues: Arc::default(),
        storage_attention: None,
    };
    let (window, desktop) = root(cx, service.clone(), dir, runtime.handle().clone(), shelf);
    cx.update_window(window.into(), |_, w, cx| {
        crate::player::history::open(
            service,
            FileWork::Headless(cx.background_executor().clone()),
            desktop.downgrade(),
            Some(crate::player::history::WorldContext {
                game: instance,
                source: Some(world_record),
                icon: None,
                landmark: 0,
                shared: false,
                intent: crate::player::history::Intent::Recover,
            }),
            w,
            cx,
        );
    })
    .unwrap();
    let timeout = Duration::from_secs(180);
    // Manual open is path-first. Cancelling the dialog must not request or
    // persist a password. A retry shows the chosen path before unlocking.
    for picked in [None, Some(vec![tmp.path().to_owned()])] {
        cx.wait_for(window.into(), timeout, |w, _| {
            w.try_find("history-existing")
                .is_some_and(|b| b.disabled() != Some(true))
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| {
            assert!(w.try_find("history-secret").is_none());
            w.click("history-existing", cx);
        })
        .unwrap();
        cx.simulate_path_prompt_response(|_| picked);
        cx.run_until_parked();
    }
    for key in ["skip-archive", "history-return"] {
        cx.wait_for(window.into(), timeout, |w, _| w.try_find(key).is_some())
            .await;
        cx.update_window(window.into(), |_, w, cx| {
            assert!(w.try_find("history-secret").is_some());
            w.click(key, cx);
        })
        .unwrap();
    }
    for key in [
        "新建仓库…",
        "history-secret",
        "history-repeat",
        "history-confirm",
    ] {
        cx.wait_for(window.into(), timeout, |w, _| {
            w.try_find(key).is_some_and(|b| b.disabled() != Some(true))
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| {
            w.click(key, cx);
            if matches!(key, "history-secret" | "history-repeat") {
                w.input("isolated fixture password", cx);
            }
        })
        .unwrap();
    }
    cx.simulate_path_prompt_response(|_| Some(vec![tmp.path().to_owned()]));
    for key in ["新建独立历史", "history-confirm", "取回普通目录…"] {
        cx.wait_for(window.into(), timeout, |w, _| {
            w.try_find(key).is_some_and(|b| b.disabled() != Some(true))
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click(key, cx))
            .unwrap();
    }
    cx.simulate_path_prompt_response(|_| Some(vec![tmp.path().to_owned()]));
    let target = tmp.path().join("Recovered-World/level.dat");
    cx.wait_for(window.into(), timeout, |_, _| target.exists())
        .await;
    assert_eq!(
        std::fs::read(target).unwrap(),
        std::fs::read(world.join("level.dat")).unwrap()
    );

    for key in [
        "history-tools",
        "history-management",
        "cycle-three",
        "cycle-back",
        "cycle-only",
        "cycle-back",
        "cycle-back",
        "外部来源",
        "选择备份目录…",
        "验证所选记录",
        "confirm-source",
        "独立收录",
        "取回普通目录…",
    ] {
        cx.wait_for(window.into(), timeout, |w, _| {
            w.try_find(key).is_some_and(|b| b.disabled() != Some(true))
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click(key, cx))
            .unwrap();
        if matches!(key, "cycle-three" | "cycle-only") {
            cx.wait_for(window.into(), timeout, |w, _| {
                w.try_find("cycle-back").is_some() && w.try_find("cycle-three").is_none()
            })
            .await;
            cx.update_window(window.into(), |_, w, _| {
                assert_eq!(w.try_find("cycle-apply").is_some(), key == "cycle-only");
            })
            .unwrap();
        }
        if key == "选择备份目录…" {
            cx.simulate_path_prompt_response(|_| Some(vec![tmp.path().join("Recovered-World")]));
        }
    }
    let output = tmp.path().join("detached");
    std::fs::create_dir(&output).unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![output.clone()]));
    let file = output.join("Recovered-World/level.dat");
    cx.wait_for(window.into(), timeout, |_, _| file.exists())
        .await;
    assert_eq!(
        std::fs::read(file).unwrap(),
        std::fs::read(world.join("level.dat")).unwrap()
    );
}

use super::HISTORY_LEVEL;

#[gpui_kit::test]
async fn game_exit_updates_only_the_current_saves_and_never_resets_a_review(
    cx: &mut TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("profile");
    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(dir.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let sample = record(&app, "游玩中".into());
    let other = record(&app, "另一个游戏".into());
    let other_id = other.instance.id.clone();
    let game = sample.instance.clone();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let shelf = Shelf {
        rows: Arc::new(vec![sample, other]),
        selected: Some(game.id.clone()),
        accounts: app.accounts().map_err(|e| e.message),
        login: Ok(None),
        issues: Arc::default(),
        storage_attention: None,
    };
    let (window, desktop) = root(cx, app, dir, runtime.handle().clone(), shelf);
    let choose = SharedString::from(format!("choose-{}", game.id));
    for id in [choose, "instance-worlds".into()] {
        cx.wait_for(window.into(), WAIT, |w, _| {
            w.try_find(id.clone())
                .is_some_and(|b| b.disabled() != Some(true))
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click(id, cx))
            .unwrap();
    }
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("world-import").is_some() && w.try_find("world-busy").is_none()
    })
    .await;
    let new_world = game.game_dir.join("saves/Latest");
    std::fs::create_dir_all(&new_world).unwrap();
    std::fs::write(new_world.join("level.dat"), HISTORY_LEVEL).unwrap();
    let finish = |id: &str, cx: &mut TestAppContext| {
        cx.update(|cx| {
            desktop.update(cx, |d, _| {
                assert!(d.game_launch.begin(id.into(), "fixture".into()));
                d.send
                    .send(crate::Event::GameDone(Ok("已退出游戏".into())))
                    .unwrap()
            })
        });
        cx.run_until_parked();
    };
    finish(&other_id, cx);
    cx.update_window(window.into(), |_, w, cx| {
        assert!(!desktop.read(cx).game_launch.active());
        assert!(w.try_find("world-selected").is_none());
    })
    .unwrap();
    finish(&game.id, cx);
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("world-row:Latest").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("world-import", cx))
        .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("import-world-folder").is_some()
    })
    .await;
    let incoming = tmp.path().join("another-world");
    std::fs::create_dir(&incoming).unwrap();
    std::fs::write(incoming.join("level.dat"), HISTORY_LEVEL).unwrap();
    cx.update_window(window.into(), |_, w, cx| w.click("import-world-folder", cx))
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![incoming]));
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("incoming-world-name").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("incoming-world-name", cx);
        w.input("留着我的输入", cx);
        w.click("accept-world-version", cx);
    })
    .unwrap();
    finish(&game.id, cx);
    cx.update_window(window.into(), |_, w, cx| {
        assert!(!desktop.read(cx).game_launch.active());
        assert!(w.try_find("world-busy").is_none());
        assert_ne!(w.find("commit-world").disabled(), Some(true));
        w.click("commit-world", cx);
    })
    .unwrap();
    let copied = game.game_dir.join("saves/留着我的输入/level.dat");
    cx.wait_for(window.into(), WAIT, |w, _| {
        copied.exists() && w.try_find("world-busy").is_none()
    })
    .await;
    assert_eq!(std::fs::read(copied).unwrap(), HISTORY_LEVEL);
    assert_eq!(
        std::fs::read(new_world.join("level.dat")).unwrap(),
        HISTORY_LEVEL
    );
}

#[gpui_kit::test]
async fn local_server_history_reads_archives_outside_the_live_tree(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let server = tmp.path().join("server");
    let backup = server.join("backups/snapshot");
    std::fs::create_dir_all(&backup).unwrap();
    std::fs::write(backup.join("level.dat"), HISTORY_LEVEL).unwrap();
    std::fs::create_dir(server.join("world")).unwrap();
    std::fs::write(server.join("world/level.dat"), b"live").unwrap();
    let dir = tmp.path().join("profile");
    let service = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(dir.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let shelf = Shelf {
        rows: Arc::default(),
        selected: None,
        accounts: service.accounts().map_err(|e| e.message),
        login: Ok(None),
        issues: Arc::default(),
        storage_attention: None,
    };
    let (window, _desktop) = root(cx, service.clone(), dir, runtime.handle().clone(), shelf);
    cx.update_window(window.into(), |_, w, cx| {
        crate::player::history::open_server(
            service,
            FileWork::Headless(cx.background_executor().clone()),
            server.clone(),
            w,
            cx,
        );
    })
    .unwrap();
    for key in ["查找当前环境", "验证所选记录", "独立提取…"] {
        cx.wait_for(window.into(), WAIT, |w, _| {
            w.try_find(key).is_some_and(|b| b.disabled() != Some(true))
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click(key, cx))
            .unwrap();
    }
    cx.simulate_path_prompt_response(|_| Some(vec![tmp.path().to_owned()]));
    let result = tmp.path().join("Recovered-Archive/level.dat");
    cx.wait_for(window.into(), WAIT, |_, _| result.exists())
        .await;
    assert_eq!(std::fs::read(result).unwrap(), HISTORY_LEVEL);
    assert_eq!(
        std::fs::read(server.join("world/level.dat")).unwrap(),
        b"live"
    );
}

#[cfg(windows)]
#[gpui_kit::test]
fn idle_release_cancels_on_focus_and_runs_only_once_after_work(cx: &mut TestAppContext) {
    use gpui_kit::WindowVisibility::{Hidden, Visible};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("idle");
    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(dir.clone()),
            ..AppConfig::default()
        })
        .unwrap(),
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let row = record(&app, "Demo".into());
    let selected = row.instance.id.clone();
    let neighbor = record(&app, "Other".into());
    let other = neighbor.instance.id.clone();
    let shelf = Shelf {
        rows: Arc::new(vec![row, neighbor]),
        selected: Some(selected.clone()),
        accounts: app.accounts().map_err(|e| e.message),
        login: Ok(None),
        issues: Arc::default(),
        storage_attention: None,
    };
    let (window, desktop) = root(cx, app, dir, runtime.handle().clone(), shelf);
    cx.update_window(window.into(), |_, w, _| w.activate_window())
        .unwrap();
    cx.run_until_parked();
    let advance = |cx: &mut TestAppContext, seconds, expected| {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(seconds));
        cx.run_until_parked();
        cx.update(|cx| {
            let s = desktop.read(cx);
            assert_eq!(s.idle_status(), expected);
            assert_eq!(s.shelf.as_ref().unwrap().selected.as_ref(), Some(&selected));
        });
    };
    cx.simulate_window_visibility_change(window.into(), Hidden);
    advance(cx, 15, (false, 0, false));
    cx.simulate_window_visibility_change(window.into(), Visible);
    advance(cx, 200, (false, 0, false));
    cx.simulate_window_visibility_change(window.into(), Hidden);
    advance(cx, 31, (true, 0, false));
    desktop.update(cx, |s, _| s.starting_install = true);
    advance(cx, 150, (true, 0, false));
    desktop.update(cx, |s, _| s.starting_install = false);
    advance(cx, 61, (true, 1, false));
    advance(cx, 600, (true, 1, false));
    cx.simulate_window_visibility_change(window.into(), Visible);
    advance(cx, 1, (false, 1, false));
    // Waiting for a window remains a real launch. Only the observed
    // WindowReady transition can put a retained launcher in game standby.
    use ylmcl_contract::LaunchStage::{WaitingForWindow, WindowReady};
    desktop.update(cx, |s, _| {
        assert!(s.game_launch.begin(selected.clone(), "retained".into()));
        s.game_launch.progress(WaitingForWindow);
    });
    cx.simulate_window_visibility_change(window.into(), Hidden);
    advance(cx, 31, (true, 1, false));
    advance(cx, 150, (true, 1, false));
    desktop.update(cx, |s, cx| {
        s.game_launch.progress(WindowReady);
        s.game_idle_changed(cx);
    });
    advance(cx, 5, (true, 1, true));
    advance(cx, 9, (true, 2, true));
    cx.simulate_window_visibility_change(window.into(), Visible);
    advance(cx, 1, (false, 2, false));
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        let target: SharedString = format!("choose-{selected}").into();
        let next: SharedString = format!("choose-{other}").into();
        let launch: SharedString = format!("library-play:{other}").into();
        assert_eq!(w.find(target).disabled(), Some(true));
        assert_ne!(w.find(next).disabled(), Some(true));
        assert_eq!(w.find(launch).disabled(), Some(true));
    })
    .unwrap();
    cx.simulate_window_visibility_change(window.into(), Hidden);
    advance(cx, 2, (false, 2, false));
    cx.simulate_window_visibility_change(window.into(), Visible);
    advance(cx, 40, (false, 2, false));
    cx.simulate_window_visibility_change(window.into(), Hidden);
    advance(cx, 5, (true, 2, true));
    desktop.update(cx, |s, _| s.starting_install = true);
    advance(cx, 9, (true, 2, true));
    desktop.update(cx, |s, _| s.starting_install = false);
    advance(cx, 11, (true, 3, true));
    desktop.update(cx, |s, cx| {
        assert!(s.game_launch.active());
        s.game_launch.finish("已退出".into());
        s.game_idle_changed(cx);
    });
    advance(cx, 601, (true, 3, true));
    cx.simulate_window_visibility_change(window.into(), Visible);
    advance(cx, 1, (false, 3, false));
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("library-header").visible());
    })
    .unwrap();
}
