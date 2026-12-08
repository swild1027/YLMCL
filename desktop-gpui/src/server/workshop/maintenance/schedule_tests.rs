use crate::{
    Page,
    file_work::FileWork,
    modules::Modules,
    server::{AppService, request, workspace::Workspace},
};
use chrono::Local;
use gpui_kit::{
    App, AppContext as _, MouseButton, TestAppContext, Window,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestEventExt, TestQueryExt, TestWindowExt},
};
use serde_json::{Value, json};
use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use ylmcl_desktop_host::suite_install;

fn intent() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn send(profile: &Path, id: &str, op: &str, mut args: Value) -> Result<Value, String> {
    args["id"] = id.into();
    args["op"] = op.into();
    request(profile, args)
}

struct Server<'a> {
    profile: &'a Path,
    id: String,
    running: bool,
}

impl Server<'_> {
    fn call(&self, op: &str, args: Value) -> Value {
        send(self.profile, &self.id, op, args).expect(op)
    }

    fn clean_up(&mut self) -> Result<(), String> {
        if self.running {
            let send = |op, args| send(self.profile, &self.id, op, args);
            let at = Instant::now();
            loop {
                let sc = send("scheduleInfo", json!({}))?;
                if sc["state"] == "waiting" {
                    let _ = send(
                        "cancelSchedule",
                        json!({"scheduledRequest":sc["request"]["requestId"]}),
                    );
                }
                let state = send("status", json!({}))?;
                match state["state"].as_str() {
                    Some("stopped" | "failed") => {
                        if let Ok(()) = suite_install::deactivate(self.profile) {
                            self.running = false;
                            return Ok(());
                        }
                    }
                    Some("running") => {
                        let _ = send("stop", json!({"requestId":intent()}));
                    }
                    _ => {}
                }
                if at.elapsed() > Duration::from_secs(15) {
                    return Err("等待隔离管理器退出超时".into());
                }
                std::thread::sleep(Duration::from_millis(80));
            }
        }
        Ok(())
    }
}

impl Drop for Server<'_> {
    fn drop(&mut self) {
        let _ = self.clean_up();
    }
}

fn fill(w: &mut Window, label: &str, value: &str, cx: &mut App) {
    let p = w.find_by_label(label).bounds().center();
    w.pointer_down(p, MouseButton::Left, cx);
    w.pointer_up(p, MouseButton::Left, cx);
    w.press("secondary-a", cx);
    w.input(value, cx);
}

#[gpui_kit::test]
#[ignore = "requires a locally signed QA suite and an isolated synthetic JVM; no real game distribution"]
async fn maintenance_template_and_appointment_stay_draft_until_due(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("profile");
    let root = tmp.path().join("maintenance-schedule-fixture");
    fs::create_dir_all(root.join("world")).unwrap();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let base = format!("server-ip=127.0.0.1\nserver-port={port}\nmotd=before\n");
    let changed = base.replace("motd=before", "motd=after");
    let config_path = root.join("server.properties");
    fs::write(&config_path, &base).unwrap();
    fs::write(root.join("world/level.dat"), b"untouched isolated world").unwrap();
    let source = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_SERVER_JAR").unwrap());
    let java = PathBuf::from(std::env::var_os("YLMCL_COMPAT_JDK").unwrap()).join("bin/java.exe");
    let package = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_SUITE").unwrap());
    fs::copy(source, root.join("fixture-server.jar")).unwrap();
    suite_install::install(&data, &package).unwrap();
    let row = request(&data, json!({"op":"register","root":root})).unwrap();
    let mut server = Server {
        profile: &data,
        id: row["id"].as_str().unwrap().to_owned(),
        running: true,
    };
    let call = |op, args| server.call(op, args);
    let mut prefs = call("preferences", json!({}));
    prefs["java"] = json!(java);
    prefs["jar"] = "fixture-server.jar".into();
    prefs["jvmArgs"] = "-Xmx128M".into();
    call("savePreferences", json!({"preferences":prefs}));
    let configured = call("config", json!({"target":"server.properties"}));
    call(
        "stageConfig",
        json!({
            "target":"server.properties","baseline":configured["baseline"],"text":changed
        }),
    );
    let original_plan = call("pending", json!({}));
    ylmcl_storage::write_atomic_blocking(
        data.join("native-desktop/operator-selection.json"),
        &serde_json::to_vec(&server.id).unwrap(),
    )
    .unwrap();
    let app = Arc::new(
        AppService::new(ylmcl_app::AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let rt = tokio::runtime::Runtime::new().unwrap();
    let handle = rt.handle().clone();
    let (_, prefs) = crate::preferences::Panel::load(data.clone(), handle.clone());
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        cx.set_global(prefs);
        cx.set_reduce_motion(true);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut opened = None;
    let window = cx.open_window(size(px(1360.), px(1280.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let modules = cx.new(|cx| Modules::new(data.clone(), files, cx));
        let workspace = cx.new(|cx| Workspace::new(data.clone(), app, handle, modules, w, cx));
        workspace.update(cx, |s, cx| s.enter(w, cx));
        opened = Some(workspace.clone());
        Root::new(workspace, w, cx)
    });
    let workspace = opened.unwrap();
    let limit = Duration::from_secs(16);
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("config-space")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    for id in ["config-space", "maintenance-plan"] {
        cx.update_window(window.into(), |_, w, cx| w.click(id, cx))
            .unwrap();
    }
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("plan-templates").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| {
        w.click("plan-templates", cx);
        fill(w, "模板名称", "公告变更", cx);
        w.click("save-template", cx);
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find(("use-template", 0_usize))
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    assert_eq!(call("templates", json!({})), json!(["公告变更"]));
    assert_eq!(fs::read_to_string(&config_path).unwrap(), base);
    cx.update_window(window.into(), |_, w, cx| w.click(("discard", 0_usize), cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("empty-plan-extensions").is_some()
    })
    .await;
    assert_eq!(call("pending", json!({}))["changes"], json!([]));
    cx.update_window(window.into(), |_, w, cx| {
        w.click(("use-template", 0_usize), cx)
    })
    .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find(("discard", 0_usize)).is_some()
    })
    .await;
    let reloaded_plan = call("pending", json!({}));
    assert_eq!(reloaded_plan["changes"], original_plan["changes"]);
    assert_ne!(reloaded_plan["revision"], original_plan["revision"]);
    assert_eq!(fs::read_to_string(&config_path).unwrap(), base);
    assert!(call("backups", json!({})).as_array().unwrap().is_empty());
    eprintln!("template restored to a new revision");

    let at = (Local::now() + chrono::Duration::minutes(3))
        .format("%Y-%m-%d %H:%M")
        .to_string();
    cx.update_window(window.into(), |_, w, cx| {
        w.click("show-schedule", cx);
        fill(w, "执行时间（本机时间）", &at, cx);
        let plan = workspace
            .read(cx)
            .workshop
            .as_ref()
            .unwrap()
            .maintenance
            .as_ref()
            .expect("maintenance page opened")
            .read(cx);
        assert_eq!(plan.at.read(cx).value().as_str(), at);
        assert!(plan.conditions(true, cx).is_ok());
    })
    .unwrap();
    // Flush the field's change event before the separate user's click.
    cx.update_window(window.into(), |_, w, cx| w.click("review-schedule", cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, cx| {
        let plan = workspace
            .read(cx)
            .workshop
            .as_ref()
            .unwrap()
            .maintenance
            .as_ref()
            .expect("maintenance page reopened")
            .read(cx);
        if let Some(Err(error)) = &plan.notice {
            panic!("schedule preview failed: {error}");
        }
        w.try_find("confirm-plan").is_some()
    })
    .await;
    eprintln!("opened the first appointment preview");
    cx.update_window(window.into(), |_, w, cx| w.click("cancel-plan-preview", cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("confirm-plan").is_none()
    })
    .await;
    assert!(call("scheduleInfo", json!({})).is_null());
    eprintln!("cancelled the read-only preview");
    cx.update_window(window.into(), |_, w, cx| w.click("review-schedule", cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("confirm-plan").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("confirm-plan", cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("cancel-schedule")
            .is_some_and(|e| e.disabled() != Some(true))
    })
    .await;
    let scheduled = call("scheduleInfo", json!({}));
    assert_eq!(scheduled["state"], "waiting");
    assert_eq!(scheduled["request"]["revision"], reloaded_plan["revision"]);
    assert_eq!(fs::read_to_string(&config_path).unwrap(), base);
    cx.update_window(window.into(), |_, w, cx| w.click("cancel-schedule", cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("cancel-schedule").is_none()
    })
    .await;
    assert!(call("scheduleInfo", json!({})).is_null());
    assert_eq!(call("pending", json!({})), reloaded_plan);
    eprintln!("cancelled the saved appointment without changing the draft");

    // The UI purposefully has minute precision. Exercise the same signed
    // scheduling protocol with a short deadline, and observe completion in
    // the production page without refreshing after it comes due.
    let mut conditions = json!({"java":java,"jar":"fixture-server.jar",
        "revision":reloaded_plan["revision"],"reviewedExternal":false});
    let p = call("previewMaintenance", conditions.clone());
    conditions["settingsToken"] = p["settingsToken"].clone();
    conditions["requestId"] = intent().into();
    conditions["at"] = (Local::now().timestamp() + 6).into();
    let due = call("schedule", conditions);
    eprintln!("registered the short-deadline fixture appointment");
    cx.update_window(window.into(), |_, w, cx| w.click("reload-plan", cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("maintenance-schedule-state")
            .is_some_and(|e| e.label() == Some("等待管理器执行回执"))
    })
    .await;
    assert_eq!(fs::read_to_string(&config_path).unwrap(), base);
    let deadline = Instant::now() + Duration::from_secs(35);
    loop {
        let state = call("scheduleInfo", json!({}));
        if state["state"] == "done" {
            break;
        }
        assert_eq!(state["state"], "waiting", "{state}");
        assert!(
            Instant::now() < deadline,
            "manager never completed the appointment"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("manager completed the real appointment");
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("maintenance-schedule-state")
            .is_some_and(|e| e.label() == Some("已完成"))
            && w.try_find("empty-plan-extensions").is_some()
    })
    .await;
    let receipt = call(
        "maintenanceRecord",
        json!({"recordId":due["request"]["requestId"]}),
    );
    assert_eq!(receipt["state"], "complete");
    assert_eq!(
        receipt["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|step| step["step"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "validated",
            "stopped",
            "backup",
            "onDisk",
            "launched",
            "ready"
        ],
    );
    assert_eq!(fs::read_to_string(&config_path).unwrap(), changed);
    assert_eq!(
        fs::read(root.join("world/level.dat")).unwrap(),
        b"untouched isolated world"
    );
    assert_eq!(call("status", json!({}))["state"], "running");
    assert_eq!(call("backups", json!({})).as_array().unwrap().len(), 1);
    server.clean_up().unwrap();
}
