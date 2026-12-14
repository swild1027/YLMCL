use super::storage::{self, Change, Config};
use std::{fs, path::Path};
#[cfg(feature = "headless-ui")]
use {
    super::{Gate, Music, Output},
    crate::file_work::FileWork,
    gpui_kit::AppContext as _,
    std::{sync::Arc, time::Duration},
    ylmcl_app::AppService,
};

pub(super) fn waveform(path: &Path) {
    let samples = 48000u32 * 4;
    let bytes = samples * 2;
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(48000u32.to_le_bytes());
    wav.extend(96000u32.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    wav.resize(wav.len() + bytes as usize, 0);
    fs::write(path, wav).unwrap();
}

#[test]
fn library_checks_decoding_and_updates_only_its_managed_copies() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join("profile");
    let original = dir.path().join("夜色.wav");
    let replacement = dir.path().join("新曲.wav");
    let invalid = dir.path().join("不是音频.wav");
    waveform(&original);
    waveform(&replacement);
    fs::write(&invalid, b"not an audio track").unwrap();
    assert!(
        storage::change(
            &profile,
            Config::default(),
            Change::Collect(vec![original.clone(), invalid])
        )
        .is_err()
    );
    assert!(storage::read(&profile).unwrap().tracks.is_empty());
    let import = storage::change(
        &profile,
        Config::default(),
        Change::Collect(vec![original.clone()]),
    )
    .unwrap();
    let track = import.config.tracks[0].clone();
    let stale = import.config.clone();
    let edit = storage::change(
        &profile,
        import.config,
        Change::Replace(track.id.clone(), replacement.clone()),
    )
    .unwrap();
    assert_eq!(edit.config.tracks[0].id, track.id);
    assert_eq!(edit.config.tracks[0].name, "新曲.wav");
    assert!(storage::change(&profile, stale, Change::Remove(track.id.clone())).is_err());
    assert!(!storage::path(&profile, &track).exists());
    let current_path = storage::path(&profile, &edit.config.tracks[0]);
    assert_eq!(
        fs::read(&current_path).unwrap(),
        fs::read(&replacement).unwrap()
    );
    let result = storage::change(&profile, edit.config, Change::Remove(track.id)).unwrap();
    assert!(result.config.tracks.is_empty());
    assert!(!current_path.exists());
    assert_eq!(
        fs::read(&original).unwrap(),
        fs::read(&replacement).unwrap()
    );
}

#[cfg(feature = "headless-ui")]
#[gpui_kit::test]
async fn player_event_pause_returns_to_play_only_when_requested(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::{
        component::Root,
        px, size,
        test::{TestAppContextExt, TestWindowExt},
    };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("profile");
    let wav = dir.path().join("session.wav");
    waveform(&wav);
    storage::change(&root, Config::default(), Change::Collect(vec![wav])).unwrap();
    let service = Arc::new(
        AppService::new(ylmcl_app::AppConfig {
            data_dir: Some(root.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let instance = service
        .create_instance(ylmcl_contract::CreateInstanceRequest::new(
            "测试实例",
            "1.20.1",
        ))
        .unwrap()
        .id;
    cx.update(gpui_kit::init);
    let mut music = None;
    let window = cx.open_window(size(px(1000.), px(750.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let view = cx.new(|cx| {
            let mut music = Music::new(root, service, files);
            music.player_mode(true, cx);
            music
        });
        music = Some(view.clone());
        Root::new(view, w, cx)
    });
    let music = music.unwrap();
    let wait = Duration::from_secs(7);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("music-play-pause").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("music-play-pause", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |_, app| {
        music.read(app).output == Output::Playing
    })
    .await;
    cx.update(|app| music.update(app, |s, cx| s.session_started(&instance, cx)));
    cx.update(|app| {
        assert!(music.read(app).wanted);
        assert!(music.read(app).output == Output::Paused);
        assert_eq!(music.read(app).gate, Gate::Running);
        assert!(music.read(app).probe.is_none());
    });
    cx.update(|app| music.update(app, |s, cx| s.session_finished(cx)));
    cx.wait_for(window.into(), wait, |_, app| {
        music.read(app).output == Output::Playing
    })
    .await;
    cx.update(|app| music.update(app, |s, cx| s.session_started(&instance, cx)));
    cx.update_window(window.into(), |_, w, cx| w.click("music-play-pause", cx))
        .unwrap();
    cx.update(|app| music.update(app, |s, cx| s.session_finished(cx)));
    cx.update(|app| {
        assert!(!music.read(app).wanted);
        assert!(music.read(app).output == Output::Paused);
        assert!(music.read(app).probe.is_none());
    });
}
