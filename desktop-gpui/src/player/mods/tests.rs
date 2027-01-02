use super::{FileWork, ModDesk, update_request};
use gpui_kit::{
    AppContext as _, SharedString, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::runtime::{Builder, Handle};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    CreateInstanceRequest, InstanceComponent, ListLocalModsRequest, LocalModRow,
    ModUpdateCandidate, ModUpdateRow, ModUpdateState, ResourceChecksum,
};

fn app(data: PathBuf) -> Arc<AppService> {
    Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data),
            ..Default::default()
        })
        .unwrap(),
    )
}
fn create(app: &AppService, name: &str) -> String {
    app.create_instance(CreateInstanceRequest {
        name: name.into(),
        version: "1.20.1".into(),
        components: Vec::new(),
        source: None,
        java: None,
        player_name: None,
        memory_mb: None,
    })
    .unwrap()
    .id
}
fn mods(app: &AppService, id: &str) -> PathBuf {
    app.instance_directories(id)
        .unwrap()
        .writable_dir
        .join("mods")
}
fn listing(app: &AppService, id: &str) -> Vec<LocalModRow> {
    app.list_local_mods(ListLocalModsRequest {
        instance_id: id.into(),
    })
    .unwrap()
    .rows
}
fn by_file(app: &AppService, id: &str, name: &str) -> LocalModRow {
    listing(app, id)
        .into_iter()
        .find(|r| r.file_name == name)
        .expect("expected fixture row")
}
fn open(
    cx: &mut TestAppContext,
    handle: Handle,
    app: Arc<AppService>,
    data: &Path,
    id: &str,
) -> gpui_kit::WindowHandle<Root> {
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(crate::preferences::Preferences::default());
    });
    let files = cx.update(|cx| FileWork::Headless(cx.background_executor().clone()));
    cx.open_window(size(px(1000.), px(860.)), |w, cx| {
        let desk = cx.new(|cx| ModDesk::new(id.into(), data.to_owned(), app, handle, files, w, cx));
        Root::new(desk, w, cx)
    })
}

#[gpui_kit::test]
async fn mod_desk_imports_filters_toggles_and_confirms_removal_in_the_selected_instance(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let runtime = Builder::new_current_thread().build().unwrap();
    let data = temp.path().join("data");
    let app = app(data.clone());
    let id = create(&app, "选中的实例");
    let sibling = create(&app, "另一实例");
    let first = mods(&app, &id);
    let other = mods(&app, &sibling);
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(first.join("kept.jar"), b"existing fixture").unwrap();
    fs::write(other.join("imported.jar"), b"other fixture").unwrap();
    let incoming = temp.path().join("imported.jar");
    fs::write(&incoming, b"player-selected file").unwrap();

    let window = open(cx, runtime.handle().clone(), app.clone(), &data, &id);
    cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
        w.try_find("import-local-mod")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("import-local-mod", cx))
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![incoming.clone()]));
    cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
        w.try_find("mods-notice").is_some()
    })
    .await;
    assert_eq!(
        fs::read(first.join("imported.jar")).unwrap(),
        b"player-selected file"
    );
    let imported = by_file(&app, &id, "imported.jar");
    let selected = SharedString::from(format!("select-mod:{}", imported.row_id));
    let details = SharedString::from(format!("details-mod:{}", imported.row_id));
    let kept = by_file(&app, &id, "kept.jar");
    let kept_details = SharedString::from(format!("details-mod:{}", kept.row_id));

    cx.update_window(window.into(), |_, w, cx| {
        w.click("local-mod-query", cx);
        w.input("imported", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
        w.try_find(kept_details.clone()).is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click(selected.clone(), cx);
        w.click("disable-selected-mods", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), Duration::from_secs(4), |_, _| {
        first.join("imported.jar.disabled").is_file()
    })
    .await;
    assert!(first.join("kept.jar").is_file());
    assert!(other.join("imported.jar").is_file());
    cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
        w.try_find(details.clone()).is_some_and(|b| b.visible())
            && w.try_find("refresh-mods")
                .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;

    cx.update_window(window.into(), |_, w, cx| w.click(details.clone(), cx))
        .unwrap();
    cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
        w.try_find("ask-remove-mod").is_some_and(|b| b.visible())
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("ask-remove-mod", cx))
        .unwrap();
    cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
        w.try_find("cancel-mod-removal")
            .is_some_and(|b| b.visible())
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("cancel-mod-removal", cx))
        .unwrap();
    cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
        w.try_find("cancel-mod-removal").is_none()
    })
    .await;
    assert!(first.join("imported.jar.disabled").is_file());

    let disabled = first.join("imported.jar.disabled");
    for stale in [true, false] {
        cx.update_window(window.into(), |_, w, cx| w.click(details.clone(), cx))
            .unwrap();
        cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
            w.try_find("ask-remove-mod").is_some_and(|b| b.visible())
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click("ask-remove-mod", cx))
            .unwrap();
        cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
            w.try_find("confirm-mod-removal")
                .is_some_and(|b| b.visible())
        })
        .await;
        if stale {
            let len = fs::metadata(&disabled).unwrap().len() as usize;
            fs::write(&disabled, vec![b'x'; len]).unwrap();
        }
        // The confirmation is opened by a background preview and is first
        // observed during its entry animation. Click its settled hit target.
        cx.executor().advance_clock(Duration::from_millis(350));
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("confirm-mod-removal", cx);
        })
        .unwrap();
        cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
            if stale {
                w.try_find("mods-error").is_some()
                    && w.try_find(details.clone())
                        .is_some_and(|b| b.disabled() != Some(true))
            } else {
                !disabled.exists()
            }
        })
        .await;
        if stale {
            assert!(
                disabled.is_file(),
                "old approval must not delete the new bytes"
            );
        }
    }
    assert_eq!(
        fs::read(other.join("imported.jar")).unwrap(),
        b"other fixture"
    );
    assert_eq!(
        fs::read(first.join("kept.jar")).unwrap(),
        b"existing fixture"
    );
}

#[gpui_kit::test]
async fn unreadable_files_have_one_entry_and_leave_the_first_rows_aligned(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let runtime = Builder::new_current_thread().build().unwrap();
    let data = temp.path().join("data");
    let app = app(data.clone());
    let id = create(&app, "异常列表");
    let dir = mods(&app, &id);
    fs::create_dir_all(&dir).unwrap();
    for i in 0..24 {
        fs::write(
            dir.join(format!("{i:02}-{}.jar", "x".repeat(i + 1))),
            b"not a zip",
        )
        .unwrap();
    }
    let rows = listing(&app, &id);
    let window = open(cx, runtime.handle().clone(), app, &data, &id);
    cx.wait_for(window.into(), Duration::from_secs(5), |w, _| {
        w.try_find("mod-read-issues").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        let a = w
            .find(SharedString::from(format!(
                "details-mod:{}",
                rows[0].row_id
            )))
            .bounds();
        let b = w
            .find(SharedString::from(format!(
                "details-mod:{}",
                rows[1].row_id
            )))
            .bounds();
        assert!(a.origin.x > px(800.) && a.origin.y < px(360.));
        assert_eq!(a.origin.x, b.origin.x);
        w.click("mod-read-issues", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
        w.try_find(("mod-issue", 0usize)).is_some_and(|item| {
            item.label()
                .is_some_and(|text| text.contains(".jar") && text.contains("无法读取"))
        })
    })
    .await;
}

#[gpui_kit::test]
async fn batch_disable_reports_only_the_rows_reaching_the_requested_state(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let runtime = Builder::new_current_thread().build().unwrap();
    let data = temp.path().join("data");
    let app = app(data.clone());
    let id = create(&app, "批量状态");
    let dir = mods(&app, &id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("plain.jar"), b"one real operation").unwrap();
    fs::write(dir.join("both.jar"), b"active").unwrap();
    fs::write(dir.join("both.jar.disabled"), b"other").unwrap();

    let window = open(cx, runtime.handle().clone(), app, &data, &id);
    let duration = Duration::from_secs(4);
    cx.wait_for(window.into(), duration, |w, _| {
        w.try_find("select-visible-mods")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("select-visible-mods", cx))
        .unwrap();
    cx.wait_for(window.into(), duration, |w, _| {
        w.try_find("disable-selected-mods")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("disable-selected-mods", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), duration, |w, _| {
        w.try_find("mods-error").is_some_and(|b| {
            b.label().is_some_and(|label| {
                label.contains("已停用 1 项，1 项未完成") && label.contains("both.jar")
            })
        })
    })
    .await;
    assert_eq!(
        fs::read(dir.join("plain.jar.disabled")).unwrap(),
        b"one real operation"
    );
    assert!(!dir.join("plain.jar").exists());
    assert_eq!(fs::read(dir.join("both.jar")).unwrap(), b"active");
    assert_eq!(fs::read(dir.join("both.jar.disabled")).unwrap(), b"other");
}

#[gpui_kit::test]
async fn shared_mod_directory_is_visible_but_cannot_be_edited_through_the_native_desk(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let runtime = Builder::new_current_thread().build().unwrap();
    let data = temp.path().join("data");
    let app = app(data.clone());
    let root = temp.path().join("external");
    let folder = root.join("versions").join("Shared");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("Shared.json"), r#"{"id":"Shared"}"#).unwrap();
    fs::create_dir_all(root.join("mods")).unwrap();
    fs::write(root.join("mods/shared.jar"), b"shared").unwrap();
    let registered = app
        .register_local_version(
            &root,
            "Shared",
            vec![InstanceComponent {
                id: "game".into(),
                version: "1.20.1".into(),
                source: None,
            }],
        )
        .unwrap();
    assert!(
        app.instance_directories(&registered.id)
            .unwrap()
            .shared_writable_dir
    );
    let id = registered.id;
    let row = by_file(&app, &id, "shared.jar");
    let toggle = SharedString::from(format!("mod-{}", row.row_id));
    let window = open(cx, runtime.handle().clone(), app.clone(), &data, &id);
    cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
        w.try_find("mods-shared").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        assert_eq!(w.find("import-local-mod").disabled(), Some(true));
        assert_eq!(w.find(toggle.clone()).disabled(), Some(true));
        w.click(toggle, cx);
    })
    .unwrap();
    assert!(root.join("mods/shared.jar").exists());
    assert!(!root.join("mods/shared.jar.disabled").exists());
}

#[test]
fn update_confirmation_freezes_the_exact_known_source_and_checked_checksum() {
    use ylmcl_contract::{LocalModMetadata, ModMetadataSource};
    let row = LocalModRow {
        row_id: "row-key".into(),
        file_name: "current.jar".into(),
        relative_path: "mods/current.jar".into(),
        disk_path: PathBuf::from("mods/current.jar"),
        enabled: true,
        size_bytes: 20,
        sha1: Some("b".repeat(40)),
        metadata: LocalModMetadata::from_file_name("Current"),
        managed: true,
        receipt_id: Some("receipt".into()),
        source_id: Some("modrinth-v2".into()),
        project_id: Some("project".into()),
        project_icon_url: None,
        version_id: Some("installed-release".into()),
        file_id: Some("installed-file".into()),
        issues: vec![],
        dependency_warnings: Vec::new(),
    };
    assert_eq!(row.metadata.source, ModMetadataSource::FileName);
    let mut update = ModUpdateRow {
        row_id: row.row_id.clone(),
        source_id: row.source_id.clone(),
        project_id: row.project_id.clone(),
        current_file_id: row.file_id.clone(),
        state: ModUpdateState::UpdateAvailable,
        candidate: Some(ModUpdateCandidate {
            file_id: "candidate-file".into(),
            version_id: "candidate-release".into(),
            version_number: "2.0".into(),
            file_name: "new.jar".into(),
            downloads: 0,
            checksum: Some(ResourceChecksum {
                algorithm: "sha1".into(),
                value: "a".repeat(40),
            }),
        }),
        message: None,
    };
    let req = update_request("id", &row, &update).expect("verified selection");
    assert_eq!(
        req.confirmed_from,
        Some(("installed-file".into(), "b".repeat(40)))
    );
    assert_eq!(req.version_id, "candidate-release");
    assert_eq!(req.file_id, "candidate-file");
    assert_eq!(req.expected_sha1, "a".repeat(40));
    update.current_file_id = Some("changed-installed-file".into());
    assert!(update_request("id", &row, &update).is_none());
    update.current_file_id = row.file_id.clone();
    update
        .candidate
        .as_mut()
        .unwrap()
        .checksum
        .as_mut()
        .unwrap()
        .value = "bad".into();
    assert!(update_request("id", &row, &update).is_none());
}
