use crate::{
    Page,
    file_work::FileWork,
    modules::Modules,
    server::{AppService, request, workspace::Workspace},
};
use gpui_kit::{
    AppContext as _, SharedString, TestAppContext,
    component::Root,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::runtime::Handle;
use ylmcl_desktop_host::{suite_creation, suite_install};

const SERVER_SHA1: &str = "84194a2f286ef7c14ed7ce0090dba59902951553";

struct Tasks<'a> {
    profile: &'a Path,
    job: &'a str,
    app: Arc<AppService>,
    runtime: Handle,
    retired: bool,
}
impl Tasks<'_> {
    fn call(&self, req: Value) -> Result<Value, String> {
        self.runtime.block_on(suite_creation::handle(
            self.app.clone(),
            self.profile.to_owned(),
            req,
        ))
    }

    fn row(&self) -> Result<Value, String> {
        let rows = self.call(json!({"op":"creationList"}))?;
        rows.as_array()
            .and_then(|rows| rows.iter().find(|r| r["id"] == self.job))
            .cloned()
            .ok_or_else(|| "隔离建服任务未找到".into())
    }
}
impl Drop for Tasks<'_> {
    fn drop(&mut self) {
        if self.retired {
            return;
        }
        let deadline = Instant::now() + Duration::from_secs(25);
        loop {
            if let Ok(row) = self.row() {
                if row["actions"]
                    .as_array()
                    .is_some_and(|v| v.iter().any(|a| a == "stop"))
                {
                    let _ = self.call(json!({
                        "op":"creationControl","job":self.job,"attempt":row["attempt"],"action":"stop"
                    }));
                }
            }
            if suite_install::deactivate(self.profile).is_ok() {
                break;
            }
            if Instant::now() >= deadline {
                eprintln!("isolation manager did not retire before the test deadline");
                break;
            }
            std::thread::sleep(Duration::from_millis(125));
        }
    }
}

#[gpui_kit::test]
#[ignore = "requires the host's isolated signed download fixture, not a user profile"]
async fn fresh_vanilla_download_is_registered_and_opened_from_native_tasks_without_eula(
    cx: &mut TestAppContext,
) {
    let manifest = PathBuf::from(std::env::var_os("YLMCL_CREATION_QA_FIXTURE").unwrap());
    let m: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    assert_eq!(m["acceptEula"], false);
    let data = PathBuf::from(m["profile"].as_str().unwrap());
    let root = manifest.parent().unwrap().canonicalize().unwrap();
    assert!(
        data.canonicalize().unwrap().starts_with(&root) && data.file_name().unwrap() == "profile"
    );
    let id = m["job"].as_str().unwrap();
    let app = Arc::new(
        AppService::new(ylmcl_app::AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap(),
    );
    let rt = tokio::runtime::Runtime::new().unwrap();
    let handle = rt.handle().clone();
    let mut tasks = Tasks {
        profile: &data,
        job: id,
        app: app.clone(),
        runtime: handle.clone(),
        retired: false,
    };
    let rejected = tasks.call(json!({"op":"creationStart","input":{
        "kind":"Vanilla","version":"1.20.1","requestId":uuid::Uuid::new_v4().simple().to_string(),
        "acceptEula":false
    }})).unwrap_err();
    assert!(rejected.contains("EULA"));
    let (_, pref) = crate::preferences::Panel::load(data.clone(), handle.clone());
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::navigation::init(cx);
        cx.set_global(pref);
        cx.set_reduce_motion(true);
        crate::view::install_theme(Page::Player, cx);
    });
    let mut observed = None;
    let window = cx.open_window(size(px(1260.), px(1020.)), |w, cx| {
        let files = FileWork::Headless(cx.background_executor().clone());
        let modules = cx.new(|cx| Modules::new(data.clone(), files, cx));
        let workspace = cx.new(|cx| Workspace::new(data.clone(), app, handle, modules, w, cx));
        workspace.update(cx, |s, cx| s.enter(w, cx));
        observed = Some(workspace.clone());
        Root::new(workspace, w, cx)
    });
    let workspace = observed.unwrap();
    let limit = Duration::from_secs(15);
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("new-server").is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click("new-server", cx))
        .unwrap();
    cx.wait_for(window.into(), Duration::from_secs(35), |w, _| {
        w.try_find("server-eula").is_some()
            && w.try_find("create-server-submit")
                .is_some_and(|e| e.disabled() == Some(true))
    })
    .await;
    let all = tasks.call(json!({"op":"creationList"})).unwrap();
    assert_eq!(all.as_array().unwrap().len(), 1);
    assert_eq!(all[0]["id"], id);
    cx.update_window(window.into(), |_, w, cx| w.click("create-check-tasks", cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find("refresh-builds").is_some()
    })
    .await;

    // The host fixture has already returned after the signed manager's
    // detached acknowledgement. The installed suite owns the transfer.
    let deadline = Instant::now() + Duration::from_secs(420);
    let finished = loop {
        let row = tasks.row().unwrap();
        if row["status"] == "done" {
            break row;
        }
        assert!(
            matches!(
                row["status"].as_str(),
                Some("running" | "pausing" | "paused" | "stopping")
            ),
            "creation ended: {row}"
        );
        if Instant::now() >= deadline {
            // Observation timed out, not the manager's job. Do not let
            // test cleanup cancel a confirmed live transfer.
            tasks.retired = true;
            panic!("still observing the same official download: {row}");
        }
        std::thread::sleep(Duration::from_millis(180));
    };
    assert_eq!(finished["attempt"], 1);
    let expected = finished["result"]["id"].as_str().unwrap().to_owned();
    let server_dir = data
        .join("server-suite/instances")
        .join(format!("server-{id}"));
    assert_eq!(
        fs::read_to_string(server_dir.join("eula.txt"))
            .unwrap()
            .trim(),
        "eula=false"
    );
    let file = server_dir.join("server.jar");
    assert_eq!(fs::metadata(&file).unwrap().len(), 47_791_053);
    assert_eq!(
        ylmcl_storage::sha1_file_blocking(&file).unwrap(),
        SERVER_SHA1
    );
    let rows = request(&data, json!({"op":"list"})).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["id"], expected);
    assert_eq!(
        request(&data, json!({"op":"status","id":expected})).unwrap()["state"],
        "stopped"
    );

    let result_button = SharedString::from(format!("open-created-server:{expected}"));
    cx.wait_for(window.into(), limit, |w, _| {
        w.try_find(result_button.clone()).is_some()
    })
    .await;
    cx.update_window(window.into(), |_, w, cx| w.click(result_button.clone(), cx))
        .unwrap();
    cx.wait_for(window.into(), limit, |w, cx| {
        workspace.read(cx).selected.as_deref() == Some(expected.as_str())
            && w.try_find("power").is_some()
    })
    .await;
    suite_install::deactivate(&data).unwrap();
    tasks.retired = true;
}
