use super::{FileWork, Presentation, VersionCategory, VersionCoverKind};
use gpui_kit::{
    AppContext as _, ElementId, TestAppContext, WindowHandle,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use std::{path::PathBuf, sync::Arc, time::Duration};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    CreateInstanceRequest, InstanceSummary, SetVersionSettingsRequest, VersionSettingsOverrides,
};

const WAIT: Duration = Duration::from_secs(4);
const COVER: &[u8] = include_bytes!("../../../../../frontend/src/assets/covers/Fabric.png");

fn app(path: PathBuf) -> Arc<AppService> {
    Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(path),
            ..Default::default()
        })
        .unwrap(),
    )
}

fn create(app: &AppService, name: &str, version: &str) -> InstanceSummary {
    app.create_instance(CreateInstanceRequest {
        name: name.into(),
        version: version.into(),
        components: vec![],
        source: None,
        java: None,
        player_name: None,
        memory_mb: None,
    })
    .unwrap()
}

async fn open(
    cx: &mut TestAppContext,
    app: Arc<AppService>,
    instance: InstanceSummary,
) -> WindowHandle<Root> {
    cx.update(gpui_kit::init);
    let window = cx.open_window(size(px(900.), px(950.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let form = cx.new(|cx| Presentation::new(app, files, instance, w, cx));
        Root::new(form, w, cx)
    });
    cx.update_window(window.into(), |_, w, cx| {
        w.click("toggle-instance-presentation", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("presentation-save")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    window
}

#[gpui_kit::test]
async fn instance_presentation_edits_existing_data_and_preserves_other_editors(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let app = app(root.path().to_owned());
    let instance = create(&app, "原始名称", "1.20.1");
    let sibling = create(&app, "旁边的实例", "1.20.1");
    let id = instance.id.clone();
    let initial = VersionSettingsOverrides {
        display_name: Some("旧壳保存的名字".into()),
        description: Some("旧简介".into()),
        play_note: Some("旧便签".into()),
        ..Default::default()
    };
    app.set_version_settings(SetVersionSettingsRequest {
        instance_id: id.clone(),
        settings: initial,
    })
    .unwrap();
    let window = open(cx, app.clone(), instance).await;
    app.set_play_note(&id, Some("旧便签".into()), Some("另一处写入的便签".into()))
        .unwrap();

    cx.update_window(window.into(), |_, w, cx| {
        w.click("presentation-name", cx);
        w.press("ctrl-a", cx);
        w.input("新的显示名称", cx);
        w.click("presentation-description", cx);
        w.press("ctrl-a", cx);
        w.input("新的简介", cx);
        w.within("instance-category")
            .click(ElementId::Integer(1), cx);
        w.click("instance-favorite", cx);
        w.click("presentation-caption", cx);
        w.input("服友测试服", cx);
        w.click("presentation-save", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("presentation-notice").is_some()
    })
    .await;
    let (saved, name) = app.instance_presentation(&id).unwrap();
    assert_eq!(name, "新的显示名称");
    assert_eq!(saved.settings.description.as_deref(), Some("新的简介"));
    assert_eq!(saved.settings.category, Some(VersionCategory::ModCapable));
    assert_eq!(saved.settings.favorite, Some(true));
    assert_eq!(saved.settings.custom_info.as_deref(), Some("服友测试服"));
    assert_eq!(
        saved.settings.play_note.as_deref(),
        Some("另一处写入的便签")
    );
    // Pending installs don't yet have a discovered directory entry, but the
    // library must still use the persisted favorite and classification.
    let mut issues = Vec::new();
    let summary = app.instance(&id).unwrap();
    assert!(!summary.installed);
    let row = crate::player::Row::read(&app, summary, &mut issues);
    assert!(issues.is_empty());
    assert!(row.favorite);
    assert_eq!(row.category(), VersionCategory::ModCapable);

    let mut remote = saved.settings.clone();
    remote.description = Some("另一处保存的简介".into());
    app.save_instance_presentation(&id, &saved.settings, &remote)
        .unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.click("presentation-name", cx);
        w.press("ctrl-a", cx);
        w.press("backspace", cx);
        w.click("presentation-description", cx);
        w.press("ctrl-a", cx);
        w.input("冲突的简介", cx);
        w.click("presentation-save", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("presentation-error").is_some()
    })
    .await;
    let (after, name) = app.instance_presentation(&id).unwrap();
    assert_eq!(
        name, "新的显示名称",
        "a conflict refuses every field in the save"
    );
    assert_eq!(after.settings, remote);
    cx.update_window(window.into(), |_, w, cx| w.click("presentation-reload", cx))
        .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.find("presentation-save").disabled() != Some(true)
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("presentation-name", cx);
        w.press("ctrl-a", cx);
        w.press("backspace", cx);
        w.within("instance-category")
            .click(ElementId::Integer(0), cx);
        w.click("instance-favorite", cx);
        w.click("presentation-save", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("presentation-notice").is_some()
    })
    .await;
    let (after, name) = app.instance_presentation(&id).unwrap();
    assert_eq!(name, "原始名称");
    assert_eq!(after.settings.category, None);
    assert_eq!(after.settings.favorite, None);
    assert_eq!(after.settings.description, remote.description);
    assert_eq!(
        app.instance_presentation(&sibling.id).unwrap().0.settings,
        VersionSettingsOverrides::default()
    );
    assert!(app.instance(&id).unwrap().selected);
}

#[gpui_kit::test]
async fn instance_presentation_cover_picker_validates_and_restores_without_moving_files(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let app = app(root.path().join("data"));
    let instance = create(&app, "有封面的实例", "26.3");
    let id = instance.id.clone();
    let window = open(cx, app.clone(), instance).await;
    let cover = root.path().join("cover.png");
    std::fs::write(&cover, COVER).unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        assert!(w.try_find("presentation-caption").is_none());
        w.click("choose-instance-cover", cx);
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![cover.clone()]));
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("restore-instance-cover").is_some()
    })
    .await;
    let selected = app.version_cover(&id).unwrap();
    assert_eq!(selected.kind, VersionCoverKind::CustomImage);
    let stored = selected.image_path.unwrap();
    assert_eq!(app.read_version_cover(&id, &stored).unwrap(), COVER);
    let bad = root.path().join("broken.png");
    std::fs::write(&bad, b"no cover").unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.click("choose-instance-cover", cx)
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![bad.clone()]));
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("presentation-error").is_some()
    })
    .await;
    assert_eq!(app.read_version_cover(&id, &stored).unwrap(), COVER);
    cx.update_window(window.into(), |_, w, cx| {
        w.click("restore-instance-cover", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("presentation-notice").is_some()
            && w.try_find("restore-instance-cover").is_none()
    })
    .await;
    assert_eq!(
        app.version_cover(&id).unwrap().kind,
        VersionCoverKind::Vanilla
    );
    assert!(!stored.exists());
    assert_eq!(std::fs::read(cover).unwrap(), COVER);
}
