use crate::{Desktop, Page, file_work::FileWork, preferences};
use gpui_kit::{
    AppContext as _, ElementId, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestQueryExt, TestWindowExt},
};
use serde_json::json;
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    AddVersionRootRequest, JavaSelection, SelectInstanceRequest, SetVersionSettingsRequest,
    player::{PlayerRequest as Request, PlayerResult as Reply, TrialChange, TrialSpec},
};

fn java_tool(bin: &Path, name: &str) -> Command {
    let mut cmd = Command::new(bin.join(format!("{name}.exe")));
    cmd.creation_flags(0x0800_0000);
    cmd
}

fn check(cmd: &mut Command) {
    let result = cmd.output().unwrap();
    assert!(
        result.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[gpui_kit::test]
#[ignore = "requires YLMCL_COMPAT_JDK (JDK 17); real synthetic JVM, no desktop window"]
async fn player_mod_trials_compare_real_exit_receipts_and_leave_original_intact(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let jdk = PathBuf::from(std::env::var_os("YLMCL_COMPAT_JDK").expect("JDK 17")).join("bin");
    let data = temp.path().join("profile");
    let game = temp.path().join("original");
    let version = game.join("versions/probe");
    fs::create_dir_all(&version).unwrap();
    fs::create_dir_all(game.join("mods")).unwrap();
    fs::create_dir_all(game.join("saves/untouched")).unwrap();
    fs::write(
        game.join("saves/untouched/level.dat"),
        b"private original world",
    )
    .unwrap();
    fs::create_dir_all(game.join("global_packs")).unwrap();
    fs::write(game.join("global_packs/fixture.txt"), b"required").unwrap();
    let source = temp.path().join("TrialProbe.java");
    fs::write(
        &source,
        r#"import java.nio.file.*;
public class TrialProbe {
    public static void main(String[] args) throws Exception {
        if (Files.exists(Path.of("saves/untouched/level.dat"))) System.exit(99);
        if (!Files.exists(Path.of("mods/z-library.jar"))) System.exit(98);
        Path actual = Path.of(args[java.util.List.of(args).indexOf("--gameDir")+1]);
        if (!Files.isSameFile(actual, Path.of("."))) System.exit(96);
        if (!Files.exists(actual.resolve("global_packs/fixture.txt"))) System.exit(95);
        Files.writeString(actual.resolve("trial-witness.txt"), "ran in private writable directory");
        if (Files.exists(Path.of("config/hold-observation"))) {
            long deadline = System.nanoTime() + 10_000_000_000L;
            while (!Files.exists(Path.of("release-observation"))) {
                if (System.nanoTime() > deadline) System.exit(97);
                Thread.sleep(20);
            }
        }
        System.exit(Files.exists(Path.of("mods/c-other.jar")) ? 17 : 23);
    }
}"#,
    )
    .unwrap();
    check(
        java_tool(&jdk, "javac")
            .args(["--release", "17", "-d"])
            .arg(temp.path())
            .arg(&source),
    );
    let client = version.join("probe.jar");
    check(
        java_tool(&jdk, "jar")
            .arg("cf")
            .arg(&client)
            .arg("-C")
            .arg(temp.path())
            .arg("TrialProbe.class"),
    );
    let bytes = fs::read(&client).unwrap();
    fs::write(version.join("probe.json"), json!({
        "id": "probe", "clientVersion": "1.20.1", "mainClass":"TrialProbe",
        "javaVersion": {"majorVersion":17}, "minecraftArguments":"--username ${auth_player_name}",
        "libraries": [], "downloads":{"client":{"url":"http://127.0.0.1:1/unused.jar",
            "size": bytes.len(), "sha1": ylmcl_storage::sha1_hex(&bytes)}}
    }).to_string()).unwrap();
    let mods = [
        ("a-feature", "feature", json!({"library": "*"})),
        ("b-other", "other_b", json!({})),
        ("c-other", "other_c", json!({})),
        ("z-library", "library", json!({})),
    ];
    let mut originals = vec![];
    for (file, id, depends) in mods {
        fs::write(
            temp.path().join("fabric.mod.json"),
            json!({"schemaVersion":1,"id": id, "version":"1.0.0","depends": depends}).to_string(),
        )
        .unwrap();
        let file = game.join("mods").join(format!("{file}.jar"));
        check(
            java_tool(&jdk, "jar")
                .arg("cf")
                .arg(&file)
                .arg("-C")
                .arg(temp.path())
                .arg("fabric.mod.json"),
        );
        originals.push((file.clone(), fs::read(&file).unwrap()));
    }

    let app = Arc::new(
        AppService::new(AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let target = app
        .add_version_root(AddVersionRootRequest { path: game.clone() })
        .unwrap()
        .versions[0]
        .instance_id
        .clone()
        .unwrap();
    let mut version_settings = app.instance_presentation(&target).unwrap().0.settings;
    version_settings.java = JavaSelection::Path {
        path: jdk.join("java.exe"),
    };
    app.set_version_settings(SetVersionSettingsRequest {
        instance_id: target.clone(),
        settings: version_settings,
    })
    .unwrap();
    app.select_instance(SelectInstanceRequest {
        instance_id: target.clone(),
    })
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let shelf = runtime
        .block_on(crate::player::shelf(app.clone(), None, None))
        .unwrap();
    let handle = runtime.handle().clone();
    let (settings, mut prefs) = preferences::Panel::load(data.clone(), handle.clone());
    prefs.reduce_motion = true;
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(prefs);
        preferences::apply_motion(cx);
        crate::navigation::init(cx);
        crate::session_window::init(cx);
        crate::view::install_theme(Page::Player, cx);
    });
    let window = cx.open_window(size(px(1460.), px(1080.)), |w, cx| {
        let settings = cx.new(|_| settings);
        let files = FileWork::Headless(cx.background_executor().clone());
        let desktop = cx.new(|cx| {
            let mut d = Desktop::new(data.clone(), app.clone(), handle, settings, files, w, cx);
            d.shelf = Some(shelf);
            d
        });
        desktop.update(cx, |d, cx| d.open_diagnostics(Some(target.clone()), w, cx));
        Root::new(desktop, w, cx)
    });
    let wait = Duration::from_secs(5);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("diagnostics-mod-trials").is_some()
    })
    .await;
    for id in ["diagnostics-mod-trials", "trial-plan"] {
        cx.update_window(window.into(), |_, w, cx| w.click(id, cx))
            .unwrap();
    }
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("trial-run-baseline").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("trial-run-baseline", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find_by_label("真实退出码：17").is_some()
    })
    .await;
    // Runtime drift leaves the grouping token unchanged.
    fs::create_dir_all(game.join("libraries")).unwrap();
    fs::write(game.join("libraries/drift.bin"), b"new runtime").unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.click(ElementId::from(("trial-group", 0_usize)), cx)
    })
    .unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.click(ElementId::from(("trial-run-group", 0_usize)), cx)
    })
    .unwrap();

    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("trial-error").is_some() && w.try_find_by_label("真实退出码：23").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("trial-restart", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("trial-run-baseline")
            .is_some_and(|e| e.disabled() != Some(true))
            && w.try_find_by_label("真实退出码：17").is_none()
            && w.try_find("trial-error").is_none()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("trial-run-baseline", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find_by_label("真实退出码：17").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click(ElementId::from(("trial-group", 0_usize)), cx)
    })
    .unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.click(ElementId::from(("trial-run-group", 0_usize)), cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find_by_label("真实退出码：23").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("trial-refresh", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("trial-refresh")
            .is_some_and(|e| e.disabled() != Some(true))
            && w.try_find_by_label("真实退出码：17").is_some()
            && w.try_find_by_label("真实退出码：23").is_some()
    })
    .await;

    let call = |request| runtime.block_on(app.player_tool(request)).unwrap();
    let Reply::Trials(trials) = call(Request::ListTrials {
        instance_id: target.clone(),
    }) else {
        panic!("expected real templates");
    };
    assert_eq!(trials.len(), 4);
    assert_ne!(trials[0].environment_digest, trials[1].environment_digest);
    assert_eq!(trials[2].environment_digest, trials[3].environment_digest);
    assert_eq!(trials[0].spec.change, trials[2].spec.change);
    assert_ne!(trials[0].spec.request_id, trials[2].spec.request_id);
    let current = trials[2].id.clone();
    let trials_id = current.clone();
    for trial in trials {
        let variant = matches!(
            trial.spec.change,
            Some(TrialChange::ModGroup { group: Some(0), .. })
        );
        assert!(trial.world_digest.is_none() && trial.spec.world.is_none());
        let Reply::Runs(runs) = call(Request::TrialRuns {
            trial_id: trial.id.clone(),
        }) else {
            panic!("expected recorded JVM run");
        };
        assert_eq!(runs.len(), 1);
        let run = &runs[0];
        assert_ne!(run.run_instance_id, trial.id);
        assert_eq!(run.exit_code, Some(if variant { 23 } else { 17 }));
        let copy = data
            .join("instances")
            .join(&run.run_instance_id)
            .join("game");
        assert!(copy.join("trial-witness.txt").is_file());
        assert!(!copy.join("saves/untouched").exists());
        assert!(copy.join("mods/z-library.jar").is_file());
        assert_eq!(copy.join("mods/c-other.jar.disabled").is_file(), variant);
        assert!(
            app.list_instance_sessions(&run.run_instance_id)
                .unwrap()
                .sessions
                .iter()
                .all(|s| s.process_alive != Some(true))
        );
    }
    // Recompute the same plan and retry the baseline. Reuse its template,
    // keeping both run receipts and the other group's result.
    cx.update_window(window.into(), |_, w, cx| w.click("trial-plan", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("trial-refresh")
            .is_some_and(|e| e.disabled() != Some(true))
            && w.try_find_by_label("真实退出码：23").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("trial-run-baseline", cx))
        .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("trial-refresh")
            .is_some_and(|e| e.disabled() != Some(true))
            && w.try_find_by_label("真实退出码：17").is_some()
    })
    .await;
    let Reply::Runs(retried) = call(Request::TrialRuns { trial_id: current }) else {
        panic!()
    };
    assert_eq!(retried.len(), 2);
    let Reply::Trials(all) = call(Request::ListTrials {
        instance_id: target.clone(),
    }) else {
        panic!()
    };
    assert_eq!(all.len(), 4);
    cx.update_window(window.into(), |_, w, cx| {
        w.click(ElementId::from(("trial-group", 0_usize)), cx)
    })
    .unwrap();
    for (path, bytes) in originals {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    assert_eq!(
        fs::read(game.join("saves/untouched/level.dat")).unwrap(),
        b"private original world"
    );
    assert!(!game.join("trial-witness.txt").exists());
    assert_eq!(
        runtime
            .block_on(app.open_instances())
            .unwrap()
            .selected_instance_id
            .as_deref(),
        Some(target.as_str())
    );
    cx.update_window(window.into(), |_, w, cx| {
        w.click(ElementId::from(("trial-refine-group", 0_usize)), cx)
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("trial-refined").is_some()
    })
    .await;

    // Use the same engine with a short observation interval; the production
    // button's 15-second interval is not required to prove it doesn't kill.
    fs::create_dir_all(game.join("config")).unwrap();
    fs::write(game.join("config/hold-observation"), []).unwrap();
    let Reply::Trial(template) = call(Request::CreateTrial {
        spec: TrialSpec {
            request_id: "observe-natural-exit".into(),
            instance_id: target.clone(),
            environment_id: None,
            extra_inputs: vec![],
            world: None,
            change: None,
        },
    }) else {
        panic!("expected template for observation boundary");
    };
    let Reply::Run(observed) = call(Request::RunTrial {
        trial_id: template.id.clone(),
        timeout_ms: 100,
    }) else {
        panic!("expected a running observation");
    };
    assert!(observed.runtime_digest.is_some());
    let release = data
        .join("instances")
        .join(&observed.run_instance_id)
        .join("game/release-observation");
    fs::write(release, []).unwrap();
    assert_eq!(observed.observation, "process_started");
    assert_eq!(observed.exit_code, None);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let Reply::Runs(refreshed) = call(Request::TrialRuns {
            trial_id: template.id.clone(),
        }) else {
            panic!("expected readback after observation boundary");
        };
        assert_eq!(refreshed[0].attempt_id, observed.attempt_id);
        if let Some(code) = refreshed[0].exit_code {
            assert_eq!(code, 17);
            assert_eq!(refreshed[0].observation, "exited_nonzero");
            break;
        }
        assert!(std::time::Instant::now() < deadline, "missing natural exit");
        std::thread::sleep(Duration::from_millis(25));
    }

    let base = app.launch_defaults().unwrap();
    let mut changed = base.clone();
    changed.jvm_arguments = Some(vec!["-Dylmcl.trial=changed".into()]);
    app.save_launch_defaults(changed.clone(), base.clone())
        .unwrap();
    let repeat = || {
        let Reply::Run(r) = call(Request::RunTrial {
            trial_id: trials_id.clone(),
            timeout_ms: 5000,
        }) else {
            panic!()
        };
        r
    };
    let changed_run = repeat();
    assert_eq!(changed_run.exit_code, Some(17));
    assert_ne!(retried[0].runtime_digest, changed_run.runtime_digest);
    let mut compare = super::Runs::default();
    compare
        .insert(None, "same".into(), retried[0].clone())
        .unwrap();
    assert!(compare.insert(Some(0), "same".into(), changed_run).is_err());
    let mut blocked = changed.clone();
    blocked.pre_launch_command = Some("exit 1".into());
    app.save_launch_defaults(blocked.clone(), changed).unwrap();
    let rejected = repeat();
    assert_eq!(rejected.observation, "launch_failed");
    assert!(rejected.pid.is_none());
    app.save_launch_defaults(base, blocked).unwrap();
    let bad = data
        .join("instances")
        .join(&trials_id)
        .join("game/versions/probe/probe.json");
    let mut metadata: serde_json::Value = serde_json::from_slice(&fs::read(&bad).unwrap()).unwrap();
    metadata["minecraftArguments"] = json!(format!("--gameDir \"{}\"", game.display()));
    fs::write(&bad, metadata.to_string()).unwrap();
    let refused = repeat();
    assert_eq!(refused.observation, "launch_failed");
    assert!(refused.pid.is_none() && !game.join("trial-witness.txt").exists());
    // A minimal real bundled runtime must reach both the template and its replica.
    if jdk.join("jlink.exe").is_file() {
        fs::remove_file(game.join("config/hold-observation")).unwrap();
        check(
            java_tool(&jdk, "jlink")
                .args([
                    "--add-modules",
                    "java.base",
                    "--no-header-files",
                    "--no-man-pages",
                    "--output",
                ])
                .arg(version.join("runtime")),
        );
        let mut settings = app.instance_presentation(&target).unwrap().0.settings;
        settings.java = JavaSelection::Bundled;
        app.set_version_settings(SetVersionSettingsRequest {
            instance_id: target.clone(),
            settings,
        })
        .unwrap();
        let Reply::Trial(bundled) = call(Request::CreateTrial {
            spec: TrialSpec {
                request_id: "bundled".into(),
                instance_id: target,
                environment_id: None,
                extra_inputs: vec![],
                world: None,
                change: None,
            },
        }) else {
            panic!()
        };
        fs::rename(version.join("runtime"), version.join("offline")).unwrap();
        let Reply::Run(run) = call(Request::RunTrial {
            trial_id: bundled.id,
            timeout_ms: 5000,
        }) else {
            panic!()
        };
        assert_eq!(run.exit_code, Some(17), "{run:?}");
        let copy = app.instance(&run.run_instance_id).unwrap().game_dir;
        assert!(copy.join("versions/probe/runtime/bin/java.exe").is_file());
        assert!(copy.join("trial-witness.txt").is_file());
    }
}
