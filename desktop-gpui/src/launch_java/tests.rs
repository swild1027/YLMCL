use crate::{Desktop, Page, file_work::FileWork};
use gpui_kit::{
    AppContext as _, MouseButton, SharedString, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestEventExt, TestQueryExt, TestWindowExt},
};
use serde_json::json;
use std::{
    fs, os::windows::process::CommandExt, path::PathBuf, process::Command, sync::Arc,
    time::Duration,
};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    AddVersionRootRequest, CreateInstanceRequest, ErrorCode, SelectInstanceRequest,
};

#[gpui_kit::test]
#[ignore = "requires YLMCL_COMPAT_JDK (JDK 17); launches only a headless synthetic JVM"]
async fn failed_java_download_keeps_recovery_bound_to_the_original_instance(
    cx: &mut TestAppContext,
) {
    run_recovery(cx, false).await
}

#[gpui_kit::test]
#[ignore = "requires an isolated Windows QA desktop and YLMCL_COMPAT_JDK (JDK 17)"]
async fn a_confirmed_java_window_becomes_the_home_game(cx: &mut TestAppContext) {
    assert_eq!(std::env::var("YLMCL_GAME_WINDOW_QA").as_deref(), Ok("1"));
    run_recovery(cx, true).await
}

async fn run_recovery(cx: &mut TestAppContext, with_window: bool) {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("profile");
    let target_dir = temp.path().join("test-game");
    let version = target_dir.join("versions/witness");
    let jdk = PathBuf::from(std::env::var_os("YLMCL_COMPAT_JDK").unwrap()).join("bin");
    fs::create_dir_all(&version).unwrap();
    let java_source = temp.path().join("JavaRecoveryWitness.java");
    let jar = version.join("witness.jar");
    fs::write(&java_source, r#"public class JavaRecoveryWitness {
        public static void main(String[] args) throws Exception {
            java.nio.file.Files.writeString(java.nio.file.Path.of("launch-proof"), "original target");
            if (java.lang.management.ManagementFactory.getRuntimeMXBean().getInputArguments().contains("-Xmx768M"))
                java.nio.file.Files.writeString(java.nio.file.Path.of("temporary-heap"), System.getProperty("java.home"));
            var save = java.nio.file.Path.of("qa-save");
            if (java.nio.file.Files.isRegularFile(save)) {
                var dir = java.nio.file.Files.createDirectories(java.nio.file.Path.of("saves", "AfterExit"));
                java.nio.file.Files.copy(save, dir.resolve("level.dat"));
            }
            if (java.nio.file.Files.isRegularFile(java.nio.file.Path.of("qa-window"))) {
                var frame = new java.awt.Frame("YLMCL window witness");
                java.awt.EventQueue.invokeAndWait(() -> {
                    frame.setType(java.awt.Window.Type.UTILITY);
                    frame.setAutoRequestFocus(false);
                    frame.setFocusableWindowState(false);
                    frame.setBounds(-30000, -30000, 420, 290);
                    frame.setVisible(true);
                });
                Thread.sleep(2300);
                java.awt.EventQueue.invokeAndWait(frame::dispose);
                if (java.nio.file.Files.isRegularFile(java.nio.file.Path.of("qa-fail"))) throw new IllegalStateException("after-window-witness");
            }
        }
    }"#).unwrap();
    let compile = |tool: &str, args: &[&std::ffi::OsStr]| {
        let result = Command::new(jdk.join(tool))
            .creation_flags(0x0800_0000)
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{tool}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    compile(
        "javac.exe",
        &["--release".as_ref(), "17".as_ref(), java_source.as_os_str()],
    );
    compile(
        "jar.exe",
        &[
            "cf".as_ref(),
            jar.as_os_str(),
            "-C".as_ref(),
            temp.path().as_os_str(),
            "JavaRecoveryWitness.class".as_ref(),
        ],
    );
    let rt = tokio::runtime::Runtime::new().unwrap();
    let service = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            java_api_url: "http://127.0.0.1:1".into(),
            ..Default::default()
        })
        .unwrap(),
    );
    let java = jdk.join("java.exe");
    rt.block_on(service.add_java(java.clone())).unwrap();
    let inventory = rt.block_on(service.java_inventory(true)).unwrap();
    let missing_major = [19, 20, 22, 23, 24, 26]
        .into_iter()
        .find(|major| {
            !inventory
                .runtimes
                .iter()
                .any(|r| r.available && r.major == Some(*major))
        })
        .expect("at least one fixture Java major is absent");
    let bytes = fs::read(&jar).unwrap();
    fs::write(version.join("witness.json"), json!({
        "id":"witness","clientVersion":"1.20.1","mainClass":"JavaRecoveryWitness",
        "type":"release","javaVersion":{"majorVersion":missing_major},"libraries":[],
        "downloads":{"client":{"url":"http://127.0.0.1:1/cache-only.jar","size":bytes.len(),"sha1":ylmcl_storage::sha1_hex(&bytes)}}
    }).to_string()).unwrap();
    let pool = service
        .add_version_root(AddVersionRootRequest {
            path: target_dir.clone(),
        })
        .unwrap();
    let target = pool.versions[0].instance_id.clone().unwrap();
    let other = service
        .create_instance(CreateInstanceRequest::new("不要重试这份游戏", "1.20.1"))
        .unwrap()
        .id;
    service
        .select_instance(SelectInstanceRequest {
            instance_id: other.clone(),
        })
        .unwrap();
    let before = service
        .instance_presentation(&target)
        .unwrap()
        .0
        .settings
        .java;
    let shelf = rt
        .block_on(crate::player::shelf(service.clone(), None, None))
        .unwrap();
    let handle = rt.handle().clone();
    let (settings, prefs) = crate::preferences::Panel::load(data.clone(), handle.clone());
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        crate::session_window::init(cx);
        cx.set_global(prefs);
        cx.set_reduce_motion(true);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut observed = None;
    let window = cx.open_window(size(px(1180.), px(980.)), |w, cx| {
        let settings = cx.new(|_| settings);
        let files = FileWork::Headless(cx.background_executor().clone());
        let desktop = cx.new(|cx| {
            let mut d = Desktop::new(data.clone(), service.clone(), handle, settings, files, w, cx);
            d.shelf = Some(shelf);
            d.open_diagnostics(Some(target.clone()), w, cx);
            d
        });
        observed = Some(desktop.clone());
        Root::new(desktop, w, cx)
    });
    let desktop = observed.unwrap();
    let wait = Duration::from_secs(12);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("diagnostics-launch")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("diagnostics-launch", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("cancel-java-launch").is_some()
    })
    .await;
    let first = service.launch_attempts(&target).unwrap().remove(0);
    assert_eq!(first.error.as_ref().unwrap().code, ErrorCode::JavaNotFound);
    cx.update_window(window.into(), |_, w, cx| w.click("cancel-java-launch", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("cancel-java-launch").is_none()
    })
    .await;
    assert_eq!(service.launch_attempts(&target).unwrap().len(), 1);
    assert!(!target_dir.join("launch-proof").exists());
    assert!(service.launch_attempts(&other).unwrap().is_empty());
    cx.update_window(window.into(), |_, w, cx| {
        w.click("diagnostic-prepare-java", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("download-launch-java")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("download-launch-java", cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, cx| {
        w.try_find("cancel-java-launch").is_some()
            && desktop
                .read(cx)
                .game_launch.missing()
                .is_some_and(|m| !m.may_resume_attempt)
    })
    .await;
    let failed = service.launch_attempts(&target).unwrap().remove(0);
    assert_eq!(failed.id, first.id);
    assert!(
        failed
            .error
            .as_ref()
            .is_some_and(|e| e.code != ErrorCode::JavaNotFound)
    );
    assert!(failed.java_task_id.is_some());
    let expected = java.canonicalize().unwrap();
    let option = cx
        .update_window(window.into(), |_, w, cx| {
            let r = desktop.read(cx).game_launch.missing().unwrap();
            assert_eq!(r.intent.instance, target);
            let i = r
                .runtimes
                .iter()
                .position(|r| r.path.canonicalize().ok().as_ref() == Some(&expected))
                .unwrap();
            let at = w.find_by_label("本次使用其他本机 Java").bounds().center();
            w.pointer_down(at, MouseButton::Left, cx);
            w.pointer_up(at, MouseButton::Left, cx);
            SharedString::from(format!("option-{i}"))
        })
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find(option.clone()).is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click(option.clone(), cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("force-java")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("force-java", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| {
        target_dir.join("launch-proof").is_file() && !desktop.read(cx).game_launch.active()
    })
    .await;
    let attempts = service.launch_attempts(&target).unwrap();
    assert_eq!(attempts.len(), 2);
    let success = attempts.iter().find(|a| a.session_id.is_some()).unwrap();
    cx.update_window(window.into(), |_, _, cx| {
        let d = desktop.read(cx);
        assert_eq!(d.game_launch.attempt(), Some(&success.id));
        let panel = d.diagnostics.as_ref().unwrap().read(cx);
        assert_eq!(
            panel.location(),
            (Some(target.clone()), Some(success.id.clone()))
        );
    })
    .unwrap();
    assert!(
        attempts
            .iter()
            .any(|a| a.id != failed.id && a.session_id.is_some() && a.error.is_none())
    );
    assert!(
        attempts
            .iter()
            .any(|a| a.id == failed.id && a.error.is_some())
    );
    assert_eq!(
        fs::read_to_string(target_dir.join("launch-proof")).unwrap(),
        "original target"
    );
    assert!(service.launch_attempts(&other).unwrap().is_empty());
    assert_eq!(
        service
            .instance_presentation(&target)
            .unwrap()
            .0
            .settings
            .java,
        before
    );
    assert_eq!(
        rt.block_on(service.open_instances())
            .unwrap()
            .selected_instance_id
            .as_deref(),
        Some(other.as_str())
    );

    let metadata = version.join("witness.json");
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&metadata).unwrap()).unwrap();
    doc["javaVersion"]["majorVersion"] = json!(17);
    fs::write(metadata, doc.to_string()).unwrap();
    let saved = service.instance_presentation(&target).unwrap().0.settings;
    assert!(!target_dir.join("temporary-heap").exists());
    if with_window {
        fs::write(target_dir.join("qa-window"), b"synthetic").unwrap();
    }
    cx.update_window(window.into(), |_, w, cx| {
        desktop.update(cx, |d, cx| {
            d.dispatch_once(
                target.clone(),
                crate::preferences::LaunchWindow::KeepOpen,
                super::Once {
                    java: Some(java.clone()),
                    memory: Some(768),
                },
                w,
            )
            .unwrap();
            cx.notify();
        });
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |_, cx| !desktop.read(cx).game_launch.active())
        .await;
    let expected = if with_window { &target } else { &other };
    let attempts = service.launch_attempts(&target).unwrap();
    assert_eq!(
        attempts.iter().any(|a| a
            .observations
            .iter()
            .any(|o| o.stage == ylmcl_contract::LaunchStage::WindowReady)),
        with_window
    );
    assert_eq!(
        service
            .launcher_state()
            .unwrap()
            .selected_instance_id
            .as_ref(),
        Some(expected)
    );
    cx.wait_for(window.into(), wait, |_, cx| {
        let d = desktop.read(cx);
        !d.home_selection.is_reading() && d.shelf.as_ref().and_then(|s| s.selected.as_ref()) == Some(expected)
    })
    .await;
    let actual = fs::read_to_string(target_dir.join("temporary-heap")).unwrap();
    assert_eq!(
        PathBuf::from(actual).canonicalize().unwrap(),
        jdk.parent().unwrap().canonicalize().unwrap()
    );
    assert_eq!(
        service.instance_presentation(&target).unwrap().0.settings,
        saved
    );

    if !with_window {
        // Launch a real, headless Java process from the empty save prompt.
        // The fixture writes a valid level.dat only in the isolated game
        // directory. No UI refresh or GameDone injection is allowed here.
        service.set_instance_isolation(ylmcl_contract::SetInstanceIsolationRequest {
            instance_id: target.clone(),
            policy: Some(ylmcl_contract::IsolationPolicy::All),
        }).unwrap();
        let dirs = service.instance_directories(&target).unwrap();
        assert!(!dirs.shared_writable_dir && dirs.writable_dir.starts_with(temp.path()));
        let sample = crate::player::library::HISTORY_LEVEL;
        fs::create_dir_all(&dirs.writable_dir).unwrap();
        fs::write(dirs.writable_dir.join("qa-save"),sample).unwrap();
        let fresh = rt.block_on(crate::player::shelf(service.clone(),None,None)).unwrap();
        cx.update_window(window.into(),|_,w,cx|{
            desktop.update(cx,|d,cx|{
                d.shelf=Some(fresh);
                d.manage_saves(&target,w,cx);
            })
        }).unwrap();
        cx.wait_for(window.into(),wait,|w,_|w.try_find("world-start-game")
            .is_some_and(|e|e.disabled()!=Some(true))).await;
        cx.update_window(window.into(),|_,w,cx|{
            assert!(w.try_find("world-selected").is_none());
            w.click("world-start-game",cx)
        }).unwrap();
        cx.wait_for(window.into(),wait,|w,cx| {
            let state=desktop.read(cx);
            !state.game_launch.active() && (w.try_find("world-row:AfterExit").is_some()
                || w.try_find("copy-launch-problem").is_some()
                || w.try_find("world-error").is_some())
        }).await;
        cx.update_window(window.into(),|_,w,cx|{
            let state=desktop.read(cx);
            assert!(w.try_find("world-row:AfterExit").is_some(),"{}",state.game_launch.message());
            assert!(w.try_find("backup-world").is_some());
            assert!(w.try_find("world-start-game").is_none());
        }).unwrap();
        assert_eq!(fs::read(dirs.writable_dir.join("saves/AfterExit/level.dat")).unwrap(),sample);
        assert!(!target_dir.join("saves/AfterExit").exists());
        assert_eq!(rt.block_on(service.open_instances()).unwrap().selected_instance_id.as_ref(), Some(&other));
    }

    if with_window {
        // Repeat after a confirmed window, then fail after it closes. The
        // prompt must stay bound to this session and not the first run.
        fs::write(target_dir.join("qa-fail"), b"witness").unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            assert!(w.try_find("copy-launch-problem").is_none());
            desktop.update(cx, |d, cx| {
                d.dispatch_once(
                    target.clone(),
                    crate::preferences::LaunchWindow::KeepOpen,
                    super::Once {
                        java: Some(java.clone()),
                        memory: Some(768),
                    },
                    w,
                )
                .unwrap();
                cx.notify();
            });
        })
        .unwrap();
        cx.wait_for(window.into(), wait, |w, cx| {
            !desktop.read(cx).game_launch.active()
                && w.try_find("copy-launch-problem")
                    .is_some_and(|b| b.disabled() != Some(true))
        })
        .await;
        let attempt = service.launch_attempts(&target).unwrap().remove(0);
        assert!(
            attempt
                .observations
                .iter()
                .any(|o| o.stage == ylmcl_contract::LaunchStage::WindowReady)
        );
        let session = attempt.session_id.unwrap();
        assert!(
            service
                .failed_session_log(&target, &session)
                .unwrap()
                .contains("after-window-witness")
        );
        assert!(service.failed_session_log(&other, &session).is_err());
        cx.update_window(window.into(), |_, w, cx| {
            assert!(desktop.read(cx).game_launch.message().contains("游戏异常退出"));
            w.click("dismiss-launch-problem", cx);
        })
        .unwrap();
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("copy-launch-problem").is_none()
        })
        .await;
        let notice = ylmcl_session::ExitNotice {
            instance: target.clone(),
            session: session.clone(),
        };
        notice.publish(&data).unwrap();
        cx.update_window(window.into(), |_, _, cx| {
            desktop.read(cx).read_exit_notices(Some(session.clone()))
        })
        .unwrap();
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("copy-launch-problem")
                .is_some_and(|b| b.disabled() != Some(true))
        })
        .await;
        assert!(!ylmcl_session::ExitNotice::exists(&data, &session));
        let records = service.list_instance_sessions(&target).unwrap().sessions;
        let log = &records
            .iter()
            .find(|r| r.session_id == session)
            .unwrap()
            .log_path;
        fs::write(log, b"session: someone-else\nunrelated private text").unwrap();
        assert!(service.failed_session_log(&target, &session).is_err());
    }
}
