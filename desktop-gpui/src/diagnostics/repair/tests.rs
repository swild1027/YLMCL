use super::{Plan, Scope};
use crate::{Desktop, Page, file_work::FileWork, preferences};
use gpui_kit::{
    AppContext as _, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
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
    AddVersionRootRequest, CreateInstanceRequest, JavaSelection, LaunchRequest,
    SelectInstanceRequest, SetVersionSettingsRequest,
};

fn compile(jdk: &Path, tool: &str, args: &[&std::ffi::OsStr]) {
    let output = Command::new(jdk.join("bin").join(tool))
        .creation_flags(0x0800_0000)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

struct Fixture {
    _temp: tempfile::TempDir,
    app: Arc<AppService>,
    runtime: tokio::runtime::Runtime,
    target: String,
    home: String,
    data: PathBuf,
    game: PathBuf,
    failure: ylmcl_contract::LaunchAttempt,
}

fn prepare(scope: Scope) -> Fixture {
    let temp = std::env::var_os("YLMCL_DIAGNOSTICS_QA_ROOT")
        .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
        .unwrap();
    let jdk = PathBuf::from(std::env::var_os("YLMCL_COMPAT_JDK").expect("JDK 17 required"));
    let data = temp.path().join("profile");
    let game = temp.path().join("game");
    let version = game.join("versions/probe");
    fs::create_dir_all(&version).unwrap();
    let source = temp.path().join("RepairWitness.java");
    fs::write(
        &source,
        r#"public class RepairWitness {
        public static void main(String[] args) throws Exception {
            java.nio.file.Files.writeString(java.nio.file.Path.of("repair-witness.txt"), "retry");
            var release = java.nio.file.Path.of("finish-witness");
            long deadline = System.nanoTime() + 15_000_000_000L;
            while (!java.nio.file.Files.exists(release)) {
                if (System.nanoTime() >= deadline) throw new IllegalStateException("fixture did not release JVM");
                Thread.sleep(20);
            }
        }
    }"#,
    )
    .unwrap();
    compile(
        &jdk,
        "javac.exe",
        &[
            "--release".as_ref(),
            "17".as_ref(),
            "-d".as_ref(),
            temp.path().as_os_str(),
            source.as_os_str(),
        ],
    );
    let jar = version.join("probe.jar");
    compile(
        &jdk,
        "jar.exe",
        &[
            "cf".as_ref(),
            jar.as_os_str(),
            "-C".as_ref(),
            temp.path().as_os_str(),
            "RepairWitness.class".as_ref(),
        ],
    );
    let bytes = fs::read(&jar).unwrap();
    fs::write(version.join("probe.json"), json!({
        "id": "probe", "clientVersion":"1.20.1", "mainClass":"RepairWitness",
        "javaVersion":{"majorVersion":17}, "minecraftArguments":"--username ${auth_player_name}",
        "libraries": [], "downloads": {"client": {
            "url": "http://127.0.0.1:1/unused.jar", "size": bytes.len(),
            "sha1": ylmcl_storage::sha1_hex(&bytes)
        }},
    }).to_string()).unwrap();

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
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
    let home = app
        .create_instance(CreateInstanceRequest::new("保持首页选择", "1.20.1"))
        .unwrap()
        .id;
    app.select_instance(SelectInstanceRequest {
        instance_id: home.clone(),
    })
    .unwrap();
    let mut settings = app.instance_presentation(&target).unwrap().0.settings;
    settings.java = JavaSelection::Path {
        path: jdk.join("bin/java.exe"),
    };
    settings.pre_launch_command = Some(
        match scope {
            Scope::Instance => "exit /b 9",
            Scope::Global => "exit /b 0",
        }
        .into(),
    );
    app.set_version_settings(SetVersionSettingsRequest {
        instance_id: target.clone(),
        settings,
    })
    .unwrap();
    let before = app.launch_defaults().unwrap();
    let mut defaults = before.clone();
    defaults.pre_launch_command = Some(
        match scope {
            Scope::Instance => "exit /b 0",
            Scope::Global => "exit /b 9",
        }
        .into(),
    );
    app.save_launch_defaults(defaults, before).unwrap();

    let mut request = LaunchRequest::for_instance(target.clone());
    request.wait = true;
    assert!(runtime.block_on(app.launch(request)).is_err());
    let failure = app
        .launch_attempts(&target)
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(Plan::from(&failure).unwrap().scope, scope);
    assert!(failure.error.is_some() && failure.session_id.is_none());
    assert!(!game.join("repair-witness.txt").exists());

    Fixture {
        _temp: temp,
        app,
        runtime,
        target,
        home,
        data,
        game,
        failure,
    }
}

#[test]
#[ignore = "prepare isolated data for a real-window diagnostic review"]
fn prepare_diagnostic_review_fixture() {
    let fixture = prepare(Scope::Instance);
    fs::write(
        fixture.data.join("version-scan.json"),
        r#"{"schema_version":1,"automatic_started_unix_ms":1}"#,
    )
    .unwrap();
    println!("VISUAL_PROFILE={}", fixture.data.display());
    let _ = fixture._temp.keep();
}

async fn journey(cx: &mut TestAppContext, scope: Scope) {
    let Fixture {
        _temp,
        app,
        runtime,
        target,
        home,
        data,
        game,
        failure,
    } = prepare(scope);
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
        crate::session_window::init(cx);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut desktop = None;
    let window = cx.open_window(size(px(1050.), px(900.)), |w, cx| {
        let settings = cx.new(|_| settings);
        let files = FileWork::Headless(cx.background_executor().clone());
        let view = cx.new(|cx| {
            let mut d = Desktop::new(data, app.clone(), handle, settings, files, w, cx);
            d.shelf = Some(shelf);
            d.open_diagnostics(Some(target.clone()), w, cx);
            d.diagnostics.as_ref().unwrap().update(cx, |d, cx| {
                d.restore_location(Some(target.clone()), Some(failure.id.clone()), w, cx)
            });
            d
        });
        desktop = Some(view.clone());
        Root::new(view, w, cx)
    });
    let desktop = desktop.unwrap();
    let wait = Duration::from_secs(4);
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("diagnostic-command-repair").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("diagnostic-command-repair", cx)
    })
    .unwrap();
    let field = match scope {
        Scope::Instance => "实例启动前命令",
        Scope::Global => "全局启动前命令",
    };
    cx.wait_for(window.into(), wait, |w, _| w.try_find(field).is_some())
        .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.simulate_next_frame(cx);
        w.click(field, cx);
        w.press("ctrl-a", cx);
        w.press("backspace", cx);
    })
    .unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert_ne!(w.find("保存并返回诊断").disabled(), Some(true));
        w.click("保存并返回诊断", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), wait, |w, _| {
        w.try_find("diagnostic-repair-saved").is_some() && w.try_find("保存并返回诊断").is_none()
    })
    .await;

    let local = app
        .instance_presentation(&target)
        .unwrap()
        .0
        .settings
        .pre_launch_command;
    let global = app.launch_defaults().unwrap().pre_launch_command;
    match scope {
        Scope::Instance => {
            assert_eq!(local, None);
            assert_eq!(global.as_deref(), Some("exit /b 0"));
        }
        Scope::Global => {
            assert_eq!(global, None);
            assert_eq!(local.as_deref(), Some("exit /b 0"));
        }
    }
    assert_eq!(app.launch_attempts(&target).unwrap().len(), 1);
    assert!(!game.join("repair-witness.txt").exists());
    cx.update(|cx| {
        assert_eq!(
            desktop
                .read(cx)
                .diagnostics
                .as_ref()
                .unwrap()
                .read(cx)
                .location(),
            (Some(target.clone()), Some(failure.id.clone()))
        )
    });

    cx.update_window(window.into(), |_, w, cx| w.click("diagnostics-launch", cx))
        .unwrap();
    let retry = cx.update(|cx| {
        desktop
            .read(cx)
            .diagnostics
            .as_ref()
            .unwrap()
            .read(cx)
            .location()
            .1
            .unwrap()
    });
    assert_ne!(retry, failure.id);
    // Pump the native launch controller on the same OS thread as the GPUI
    // test. It launches a real windowless JVM without cross-thread wakes to
    // the GPUI test scheduler.
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(12), async {
            while !game.join("repair-witness.txt").exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    });
    cx.wait_for(window.into(), wait, |w, _| {
        let b = w.find("diagnostics-launch");
        b.label() == Some("游戏正在运行") && b.disabled() == Some(true)
    })
    .await;
    fs::write(game.join("finish-witness"), "").unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let records = app.launch_attempts(&target).unwrap();
                if records.iter().any(|a| a.id == retry && a.finished)
                    && app
                        .list_instance_sessions(&target)
                        .unwrap()
                        .sessions
                        .iter()
                        .any(|s| s.exit_code == Some(0))
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    });
    cx.wait_for(window.into(), wait, |w, _| {
        let b = w.find("diagnostics-launch");
        b.label() == Some("启动游戏") && b.disabled() != Some(true)
    })
    .await;
    assert_eq!(
        fs::read_to_string(game.join("repair-witness.txt")).unwrap(),
        "retry"
    );
    let records = app.launch_attempts(&target).unwrap();
    assert!(
        records
            .iter()
            .any(|r| r.id == failure.id && r.error.is_some() && r.session_id.is_none())
    );
    assert!(
        records
            .iter()
            .any(|r| r.id == retry && r.error.is_none() && r.session_id.is_some())
    );
    assert!(app.launch_attempts(&home).unwrap().is_empty());
    assert_eq!(
        app.launcher_state().unwrap().selected_instance_id,
        Some(home)
    );
}

#[gpui_kit::test]
#[ignore = "requires YLMCL_COMPAT_JDK (JDK 17) and real Windows JVM; no foreground window"]
async fn diagnostic_repair_instance_preserves_the_failure_and_retries(cx: &mut TestAppContext) {
    journey(cx, Scope::Instance).await;
}

#[gpui_kit::test]
#[ignore = "requires YLMCL_COMPAT_JDK (JDK 17) and real Windows JVM; no foreground window"]
async fn diagnostic_repair_global_preserves_the_failure_and_retries(cx: &mut TestAppContext) {
    journey(cx, Scope::Global).await;
}
