use super::Panel;
use crate::{file_work::FileWork, home_scene::HomeScene, legacy_media, music::Music};
use gpui_kit::{
    AppContext as _, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use ylmcl_app::{AppConfig, AppService};

const IMAGE: &[u8] = include_bytes!("../../../../frontend/src/assets/covers/Grass.png");
const PICTURE: &str = "a0000000000040008000000000000001";
const TRACK: &str = "a0000000000040008000000000000002";

fn wave() -> Vec<u8> {
    let mut wave = b"RIFF\x34\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x40\x1f\x00\x00\x80\x3e\x00\x00\x02\x00\x10\x00data\x10\x00\x00\x00"
        .to_vec();
    wave.extend([0; 16]);
    wave
}

fn write_package(path: &Path) {
    write_package_with_scene(
        path,
        json!({
            "active": PICTURE, "unavailablePreset": false, "rotate": true,
            "framing": {"fit": "contain", "x": 31, "y": 62, "dim": 20, "blur": 3}
        }),
    );
}

fn write_package_with_scene(path: &Path, scene: Value) {
    let audio = wave();
    let manifest = serde_json::to_vec(&json!({
        "pictures": [
            {"id": PICTURE, "name": "旧首页.png", "bytes": IMAGE.len()},
            {"id": "a0000000000040008000000000000003", "name": "旧丢失.png", "bytes": 0},
        ],
        "tracks": [{"id": TRACK, "name": "静音.wav", "bytes": audio.len()}],
        "scene": scene,
        "music": {"volume": 0, "shuffle": true, "autoplay": true, "pauseInGame": true}
    }))
    .unwrap();
    let mut bundle = b"YLMCLMEDIA1\n".to_vec();
    bundle.extend((manifest.len() as u32).to_le_bytes());
    bundle.extend(manifest);
    bundle.extend(IMAGE);
    bundle.extend(audio);
    fs::write(path, bundle).unwrap();
}

#[gpui_kit::test]
async fn blue_camp_media_export_applies_only_when_selected(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("profile");
    let fallback = tmp.path().join("camp.ylmcl-media");
    write_package_with_scene(
        &fallback,
        json!({
            "active": "blue-camp", "unavailablePreset": false, "rotate": false,
            "framing": {"fit": "contain", "x": 60, "y": 58, "dim": 8, "blur": 0}
        }),
    );
    let path = std::env::var_os("YLMCL_QA_CAMP_PACKAGE").map_or(fallback, PathBuf::from);
    let original = fs::read(&path).unwrap();
    assert!(legacy_media::open(&path).unwrap().1.can_apply_scene());
    let service = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let scene_path = data.join("native-desktop/home-scene/scene.json");
    cx.update(|cx| gpui_kit::init(cx));
    let window = cx.open_window(size(px(900.), px(680.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let home = cx.new(|_| HomeScene::new(data.clone(), files.clone()));
        let music = cx.new(|_| Music::new(data.clone(), service, files.clone()));
        let panel = cx.new(|_| Panel::new(data.clone(), files, home, music));
        Root::new(panel, w, cx)
    });
    let wait = Duration::from_secs(5);
    let read = || crate::home_scene::storage::read(&data).unwrap();
    for apply_scene in [false, true] {
        cx.update_window(window.into(), |_, w, cx| {
            w.click("media-migration-choose", cx)
        })
        .unwrap();
        cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("media-migration-apply").is_some()
        })
        .await;
        assert!(read().active.is_none());
        cx.update_window(window.into(), |_, w, cx| {
            if apply_scene {
                w.click("media-migration-scene", cx);
            } else {
                assert!(!scene_path.is_file());
            }
            w.click("media-migration-apply", cx);
        })
        .unwrap();
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("media-migration-apply").is_none()
        })
        .await;
        assert_eq!(read().assets.len(), 1);
    }
    let applied = read();
    assert_eq!(applied.active.as_deref(), Some("blue-camp"));
    assert_eq!(
        applied.framing,
        crate::home_scene::Framing {
            fit: crate::home_scene::Fit::Contain,
            x: 60,
            y: 58,
            dim: 8,
            blur: 0,
        }
    );
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[gpui_kit::test]
async fn media_migration_previews_before_writing_and_merges_without_duplicates(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("native");
    let generated = temp.path().join("legacy.ylmcl-media");
    write_package(&generated);
    // An actual export from the WebView journey can additionally exercise
    // this same native product path with its original bytes.
    let path = std::env::var_os("YLMCL_QA_MEDIA_PACKAGE").map_or(generated, PathBuf::from);
    let source_before = fs::read(&path).unwrap();
    let (_, manifest) = legacy_media::open(&path).unwrap();
    let image_id = manifest.scene.active.as_ref().unwrap().clone();
    let track_id = manifest.tracks[0].id.clone();
    let svc = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );

    let scene_path = data.join("native-desktop/home-scene/scene.json");
    let music_path = data.join("native-desktop/music/library.json");
    cx.update(|cx| gpui_kit::init(cx));
    let window = cx.open_window(size(px(900.), px(630.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let home = cx.new(|_| HomeScene::new(data.clone(), files.clone()));
        let music = cx.new(|_| Music::new(data.clone(), svc, files.clone()));
        let panel = cx.new(|_| Panel::new(data.clone(), files, home, music));
        Root::new(panel, w, cx)
    });
    let limit = Duration::from_secs(5);
    for (index, action) in [
        "media-migration-cancel",
        "media-migration-apply",
        "media-migration-apply",
    ]
    .into_iter()
    .enumerate()
    {
        cx.update_window(window.into(), |_, w, cx| {
            w.simulate_next_frame(cx);
            w.click("media-migration-choose", cx);
        })
        .unwrap();
        cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
        cx.wait_for(window.into(), limit, |w, _| w.try_find(action).is_some())
            .await;
        if index <= 1 {
            assert!(
                !scene_path.exists() && !music_path.exists(),
                "preview may not create media stores"
            );
        }
        cx.update_window(window.into(), |_, w, cx| {
            w.simulate_next_frame(cx);
            if index == 1 {
                w.click("media-migration-scene", cx);
                w.click("media-migration-options", cx);
            }
            w.click(action, cx);
        })
        .unwrap();
        cx.wait_for(window.into(), limit, |w, _| w.try_find(action).is_none())
            .await;
        if index == 0 {
            assert!(
                !scene_path.exists() && !music_path.exists(),
                "cancel may not create media stores"
            );
        }
    }
    let read = |p| serde_json::from_slice::<Value>(&fs::read(p).unwrap()).unwrap();
    let scene = read(&scene_path);
    let music = read(&music_path);
    assert_eq!(scene["assets"].as_array().unwrap().len(), 1);
    assert_eq!(scene["active"], image_id);
    assert_eq!(scene["framing"]["x"], 31);
    assert_eq!(scene["framing"]["fit"], "contain");
    assert_eq!(scene["rotate"], true);
    assert_eq!(music["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(music["tracks"][0]["id"], track_id);
    assert_eq!(music["options"]["volume"], 0);
    assert_eq!(music["options"]["autoplay"], true);
    assert_eq!(fs::read(&path).unwrap(), source_before);
}

#[test]
fn truncated_or_overlong_package_is_not_a_preview() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("legacy.ylmcl-media");
    write_package(&file);
    let mut contents = fs::read(&file).unwrap();
    contents.push(0);
    fs::write(&file, &contents).unwrap();
    assert!(legacy_media::open(&file).is_err());
    contents.truncate(contents.len() - 2);
    fs::write(&file, &contents).unwrap();
    assert!(legacy_media::open(&file).is_err());
}

#[test]
fn native_media_round_trip_preserves_bytes_and_refuses_overwrite() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("first");
    let dst = tmp.path().join("second");
    let legacy = tmp.path().join("legacy");
    let package = tmp.path().join("native");
    write_package(&legacy);
    let import = |root: &Path, path: &Path| {
        let (mut file, b) = legacy_media::open(path).unwrap();
        HomeScene::migrate(root, &mut file, &b, true).unwrap();
        Music::migrate(root, &mut file, &b, true).unwrap();
    };
    import(&src, &legacy);
    legacy_media::export(&src, &package).unwrap();
    let bytes = fs::read(&package).unwrap();
    assert!(legacy_media::export(&src, &package).is_err());
    assert_eq!(bytes, fs::read(&package).unwrap());
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&bytes[16 + n..], [IMAGE, wave().as_slice()].concat());
    import(&dst, &package);
    let again = tmp.path().join("again");
    legacy_media::export(&dst, &again).unwrap();
    assert_eq!(bytes, fs::read(again).unwrap());
    let photo = fs::read_dir(src.join("native-desktop/home-scene/images"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::rename(photo, src.join("detached")).unwrap();
    let missing = tmp.path().join("missing");
    assert!(legacy_media::export(&src, &missing).is_err());
    assert!(!missing.exists());
}
