use super::{ALL, Discovery, FileWork};
use gpui_kit::{
    AppContext as _, Entity, SharedString, TestAppContext, WindowHandle,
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
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{VersionScanScope, VersionScanState, VersionScanStatus};

const WAIT: Duration = Duration::from_secs(4);

fn fixture(path: &Path) -> PathBuf {
    let version = path.join("versions/1.20.1");
    fs::create_dir_all(&version).unwrap();
    let document = version.join("1.20.1.json");
    fs::write(&document, br#"{"id":"1.20.1","mainClass":"fixture.Main"}"#).unwrap();
    document
}

fn open(cx: &mut TestAppContext, app: Arc<AppService>) -> (WindowHandle<Root>, Entity<Discovery>) {
    cx.update(gpui_kit::init);
    let mut panel = None;
    let window = cx.open_window(size(px(940.), px(780.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let d = cx.new(|cx| {
            let mut panel = Discovery::new(app, files, w, cx);
            panel.refresh(cx);
            panel
        });
        panel = Some(d.clone());
        Root::new(d, w, cx)
    });
    (window, panel.unwrap())
}

fn app(data: PathBuf) -> Arc<AppService> {
    Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data),
            ..Default::default()
        })
        .unwrap(),
    )
}

#[gpui_kit::test]
async fn library_discovery_manually_adds_a_root_and_excludes_it_reversibly(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let game = root.path().join("Local worlds");
    let document = fixture(&game);
    let bytes = fs::read(&document).unwrap();
    let app = app(root.path().join("isolated-data"));
    let (window, panel) = open(cx, app.clone());
    cx.update_window(window.into(), |_, w, cx| {
        w.click("add-library-root", cx);
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![game.clone()]));
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("library-directory-notice").is_some()
    })
    .await;
    let pool = app
        .list_version_pools()
        .unwrap()
        .pools
        .into_iter()
        .find(|p| p.pool.root == game)
        .unwrap();
    let id = pool.versions[0].instance_id.clone().unwrap();
    cx.update(|cx| {
        assert_eq!(panel.read(cx).source_id(), pool.pool.pool_id);
        assert!(panel.read(cx).members.contains(&id));
    });

    cx.update_window(window.into(), |_, w, cx| w.click("library-scan-tools", cx))
        .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.find("edit-library-exclusions").disabled() != Some(true)
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("edit-library-exclusions", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("library-exclusion-draft").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("library-exclusion-draft", cx);
        w.input("relative/path", cx);
        w.click("save-library-exclusions", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("library-exclusion-error").is_some()
    })
    .await;
    assert!(app.list_version_pools().unwrap().excluded_roots.is_empty());

    cx.update_window(window.into(), |_, w, cx| {
        w.click("library-exclusion-draft", cx);
        w.press("ctrl-a", cx);
        w.press("backspace", cx);
        w.click("pick-library-exclusion", cx);
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![game.clone()]));
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.find("save-library-exclusions").disabled() != Some(true)
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("save-library-exclusions", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("save-library-exclusions").is_none()
            && w.try_find("edit-library-exclusions")
                .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    let excluded = app.list_version_pools().unwrap();
    assert_eq!(excluded.excluded_roots, vec![game.clone()]);
    assert!(!excluded.pools.iter().any(|p| p.pool.root == game));
    assert!(
        !app.list_instances()
            .unwrap()
            .instances
            .iter()
            .any(|row| row.id == id)
    );
    assert_eq!(app.instance(&id).unwrap().id, id);
    assert_eq!(fs::read(&document).unwrap(), bytes);
    cx.update(|cx| assert_eq!(panel.read(cx).source_id(), ALL));

    cx.update_window(window.into(), |_, w, cx| {
        w.click("edit-library-exclusions", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("library-exclusion-draft").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("library-exclusion-draft", cx);
        w.press("ctrl-a", cx);
        w.press("backspace", cx);
        w.click("save-library-exclusions", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("save-library-exclusions").is_none()
    })
    .await;
    let restored = app.list_version_pools().unwrap();
    assert!(restored.excluded_roots.is_empty());
    let restored = restored
        .pools
        .into_iter()
        .find(|p| p.pool.root == game)
        .unwrap();
    assert_eq!(
        restored.versions[0].instance_id.as_deref(),
        Some(id.as_str())
    );
    assert!(
        app.list_instances()
            .unwrap()
            .instances
            .iter()
            .any(|row| row.id == id)
    );
    assert_eq!(fs::read(document).unwrap(), bytes);
}

#[gpui_kit::test]
async fn library_discovery_deep_scan_confirmation_and_candidate_consent_are_separate(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let candidate = root
        .path()
        .join("backup")
        .join("A real but not yet registered game directory");
    fixture(&candidate);
    let app = app(root.path().join("isolated-data"));
    let (window, panel) = open(cx, app.clone());
    cx.update_window(window.into(), |_, w, cx| {
        w.click("library-scan-tools", cx);
        w.click("scan-fixed-disks", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("dismiss-deep-version-scan").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("dismiss-deep-version-scan", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("dismiss-deep-version-scan").is_none()
    })
    .await;

    assert!(app.list_version_pools().unwrap().active_scan.is_none());

    // Feed a completed candidate observation, not a disk-wide scan of the
    // user's machine. Accepting the row still invokes the real engine.
    cx.update(|cx| {
        panel.update(cx, |s, cx| {
            s.scan = Some(VersionScanStatus {
                scan_id: "fixture-candidates".into(),
                scope: VersionScanScope::FixedVolumes,
                state: VersionScanState::Completed,
                started_unix_ms: 0,
                finished_unix_ms: Some(1),
                current: None,
                directories_visited: 12,
                pools: vec![],
                issues: vec![],
                error: None,
                candidates: vec![candidate.clone(), candidate.clone()],
            });
            s.rebuild_candidates(cx);
            assert_eq!(s.candidates.len(), 1);
            cx.notify();
        })
    });
    assert!(app.list_version_pools().unwrap().pools.is_empty());
    let button: SharedString = format!("accept-library-candidate:{}", candidate.display()).into();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find(button.clone())
            .is_some_and(|b| b.visible() && b.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        let bounds = w.find(button.clone()).bounds();
        let panel = w.find("library-candidates-panel").bounds();
        assert!(panel.contains(&bounds.center()));
        w.click(button.clone(), cx);
    })
    .unwrap();
    // Always exercise the extra confirmation for a possible backup,
    // regardless of whether the test runner itself lives under target/.
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("confirm-found-game").is_some()
    })
    .await;
    assert!(app.list_version_pools().unwrap().pools.is_empty());
    cx.update_window(window.into(), |_, w, cx| w.click("dismiss-found-game", cx))
        .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("confirm-found-game").is_none()
    })
    .await;
    assert!(app.list_version_pools().unwrap().pools.is_empty());
    cx.update_window(window.into(), |_, w, cx| w.click(button.clone(), cx))
        .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find("confirm-found-game").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("confirm-found-game", cx))
        .unwrap();
    cx.wait_for(window.into(), WAIT, |w, _| {
        w.try_find(button.clone()).is_none() && w.try_find("library-directory-notice").is_some()
    })
    .await;
    assert!(
        app.list_version_pools()
            .unwrap()
            .pools
            .iter()
            .any(|p| p.pool.root == candidate && p.versions[0].instance_id.is_some())
    );
}
