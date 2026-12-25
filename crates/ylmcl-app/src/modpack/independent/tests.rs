use super::*;
use crate::AppConfig;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use ylmcl_contract::{DownloadRecipe, DownloadTaskState, GameSearchRequest};

const COMPONENTS: &str = r#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.20.1"},{"uid":"net.fabricmc.fabric-loader","version":"0.16.14"}]}"#;
const PERSONAL: &[(&str, &str)] = &[
    ("saves/灯塔/level.dat", "level"),
    ("saves/灯塔/region/r.0.0.mca", "terrain"),
    ("config/地图/options.txt", "original"),
    ("mods/local.jar", "test bytes only"),
    ("resourcepacks/Snow.zip", "pack"),
    ("screenshots/memory.png", "pixels"),
    ("options.txt", "music:0.4"),
];

fn put(path: &Path, s: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, s).unwrap()
}
fn sample(base: &Path, game: &str) -> (AppService, PathBuf) {
    let root = base.join("Prism/instances/Light");
    put(&root.join("mmc-pack.json"), COMPONENTS);
    put(&root.join("instance.cfg"), "name=灯塔\n");
    for (name, value) in PERSONAL {
        put(&root.join(game).join(name), value);
    }
    for name in [
        "logs/latest.log",
        "launcher_accounts.json",
        "saves/灯塔/session.lock",
    ] {
        put(&root.join(game).join(name), "excluded");
    }
    let app = AppService::new(AppConfig {
        data_dir: Some(base.join("profile")),
        ..Default::default()
    })
    .unwrap();
    (app, root)
}

fn inspect(app: &AppService, root: &Path) -> PrismCopyPreview {
    let search = app
        .start_game_search(GameSearchRequest::Folder {
            root: root.parent().unwrap().to_owned(),
        })
        .unwrap();
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        let snapshot = app.game_search_status(&search.scan_id).unwrap();
        if snapshot.scan.state.is_terminal() {
            assert_eq!(snapshot.report.locations.len(), 1);
            assert!(snapshot.scan.candidates.is_empty());
            assert!(app
                .accept_game_search_result(&search.scan_id, root.to_owned())
                .is_err());
            break;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(3));
    }
    app.preview_prism_copy(&search.scan_id, root, &AtomicBool::new(false))
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prism_preview_and_copy_report_only_enabled_setting_types() {
    let temp = TempDir::new().unwrap();
    let (app, root) = sample(temp.path(), "minecraft");
    let cfg = root.join("instance.cfg");
    let stale = "OverrideJavaArgs=false\nJvmArgs=-Dprivate=unused\nOverrideMemory=false\nMaxMemAlloc=6144\nOverrideJavaLocation=false\nJavaPath=not-a-java";
    put(&cfg, stale);
    assert!(inspect(&app, &root).warnings.is_empty());
    for (flags, expected) in [
        ("OverrideJava=true", "Java 路径、JVM 参数"),
        ("OverrideJavaLocation=true", "Java 路径"),
        ("OverrideJavaArgs=TRUE", "JVM 参数"),
        ("OverrideMemory=true", "内存"),
    ] {
        let source = format!("{stale}\n{flags}\n");
        put(&cfg, &source);
        let p = inspect(&app, &root);
        assert_eq!(
            p.warnings,
            [format!(
                "未沿用原实例的{expected}。首次启动前可在这份游戏的「启动设置」中核对。"
            )]
        );
        let task = app
            .start_download(DownloadRecipe::PreparePrismCopy(p.request.unwrap()))
            .unwrap();
        let reply = app
            .download_result::<ImportModpackResponse>(&task.task_id)
            .await
            .unwrap();
        assert_eq!(reply.launch_notice.as_ref(), p.warnings.first());
        let result = serde_json::to_string(&app.download_status(&task.task_id).unwrap()).unwrap();
        for private in ["not-a-java", "-Dprivate", "MaxMemAlloc"] {
            assert!(!result.contains(private));
        }
        assert_eq!(fs::read_to_string(&cfg).unwrap(), source);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prism_copy_is_reviewed_separate_and_exportable_without_either_launcher() {
    let temp = TempDir::new().unwrap();
    let (app, root) = sample(temp.path(), ".minecraft");
    let preview = inspect(&app, &root);
    assert!(preview.problem.is_none(), "{:?}", preview.problem);
    assert_eq!(preview.name, "灯塔");
    assert_eq!(preview.minecraft.as_deref(), Some("1.20.1"));
    assert_eq!(preview.loader.as_deref(), Some("fabric 0.16.14"));
    assert_eq!((preview.mods, preview.worlds, preview.excluded), (1, 1, 3));
    assert_eq!(preview.files, PERSONAL.len() as u64 + 2);
    assert!(preview.temporary_bytes > preview.bytes);
    assert!(app.list_instances().unwrap().instances.is_empty());
    assert!(app.list_downloads().tasks.is_empty());
    let mut request = preview.request.unwrap();
    request.name = "独立的灯塔".into();
    let recipe = DownloadRecipe::PreparePrismCopy(request);
    let task = app.start_download(recipe).unwrap();
    let reply = app
        .download_result::<ImportModpackResponse>(&task.task_id)
        .await
        .unwrap();
    let result = app.download_status(&task.task_id).unwrap();
    assert_eq!(result.state, DownloadTaskState::Succeeded);
    assert_eq!(result.network_bytes, 0);
    assert_eq!(result.instance_id.as_ref(), Some(&reply.instance.id));
    assert_eq!(
        preview.groups.values().map(|v| v.1).sum::<u64>(),
        preview.bytes
    );
    assert_eq!(reply.instance.name, "独立的灯塔");
    assert!(!reply.instance.installed);
    assert_eq!(app.list_instances().unwrap().instances.len(), 1);
    let clone = &reply.instance.game_dir;
    assert!(!clone.starts_with(&root));
    for (key, value) in PERSONAL {
        assert_eq!(fs::read_to_string(clone.join(key)).unwrap(), *value);
    }
    for omitted in [
        "logs/latest.log",
        "launcher_accounts.json",
        "saves/灯塔/session.lock",
    ] {
        assert!(!clone.join(omitted).exists());
        assert_eq!(
            fs::read_to_string(root.join(".minecraft").join(omitted)).unwrap(),
            "excluded"
        );
    }
    let zip = temp.path().join("player-files.zip");
    app.export_game_data(&reply.instance.id, &zip).unwrap();
    fs::write(clone.join("config/地图/options.txt"), "copy only").unwrap();
    assert_eq!(
        fs::read_to_string(root.join(".minecraft/config/地图/options.txt")).unwrap(),
        "original"
    );
    let dirs = temp.path().join("profile/instances");
    assert!(fs::read_dir(dirs)
        .unwrap()
        .all(|e| e.unwrap().file_type().unwrap().is_dir()));
    drop(app);
    fs::rename(&root, temp.path().join("source-offline")).unwrap();
    fs::rename(
        temp.path().join("profile"),
        temp.path().join("launcher-offline"),
    )
    .unwrap();
    let target = temp.path().join("restored");
    fs::create_dir(&target).unwrap();
    // Standard ZIP reader, without consulting launcher state or original files.
    zip::ZipArchive::new(File::open(&zip).unwrap())
        .unwrap()
        .extract(&target)
        .unwrap();
    for (key, value) in PERSONAL {
        assert_eq!(
            fs::read_to_string(target.join(key)).unwrap(),
            *value,
            "{key}"
        );
    }
    #[cfg(windows)]
    if std::env::var_os("YLMCL_VERIFY_PRISM_TAR").is_some() {
        use std::os::windows::process::CommandExt;
        let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/tar.exe");
        let dest = temp.path().join("outside");
        fs::create_dir(&dest).unwrap();
        let r = std::process::Command::new(tar)
            .current_dir(&dest)
            .creation_flags(0x0800_0000)
            .arg("-xf")
            .arg(&zip)
            .output()
            .unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        for (key, value) in PERSONAL {
            assert_eq!(fs::read_to_string(dest.join(key)).unwrap(), *value);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prism_copy_refuses_drift_until_a_fresh_review() {
    let temp = TempDir::new().unwrap();
    let (app, root) = sample(temp.path(), "minecraft");
    let plan = inspect(&app, &root).request.unwrap();
    let settings = root.join("minecraft/config/地图/options.txt");
    put(&settings, "modified");
    let task = app
        .start_download(DownloadRecipe::PreparePrismCopy(plan))
        .unwrap();
    let message = app
        .download_result::<ImportModpackResponse>(&task.task_id)
        .await
        .unwrap_err()
        .message;
    assert!(message.contains("重新预览"), "{message}");
    assert!(app.list_instances().unwrap().instances.is_empty());
    assert_eq!(fs::read_to_string(&settings).unwrap(), "modified");
    drop(app);
    let app = AppService::new(AppConfig {
        data_dir: Some(temp.path().join("profile")),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(
        app.download_status(&task.task_id).unwrap().state,
        DownloadTaskState::Failed
    );
    let retried = app.retry_download(&task.task_id).unwrap();
    assert!(app
        .download_result::<ImportModpackResponse>(&retried.task_id)
        .await
        .is_err());
    assert!(app.list_instances().unwrap().instances.is_empty());
    let plan = inspect(&app, &root).request.unwrap();
    let task = app
        .start_download(DownloadRecipe::PreparePrismCopy(plan))
        .unwrap();
    let reply = app
        .download_result::<ImportModpackResponse>(&task.task_id)
        .await
        .unwrap();
    assert_eq!(
        fs::read_to_string(reply.instance.game_dir.join("config/地图/options.txt")).unwrap(),
        "modified"
    );
}

#[test]
fn prism_copy_rejects_commands_ambiguous_layout_locks_and_changed_targets() {
    let temp = TempDir::new().unwrap();
    let (app, root) = sample(temp.path(), "minecraft");
    let cfg = root.join("instance.cfg");
    let marker = temp.path().join("must-never-run");
    put(
        &cfg,
        &format!(
            "OverrideCommands=true\nPreLaunchCommand=echo bad > {}\n",
            marker.display()
        ),
    );
    let blocked = inspect(&app, &root);
    assert!(blocked.request.is_none());
    assert!(blocked
        .problem
        .as_ref()
        .is_some_and(|m| m.contains("外部命令")));
    assert!(!marker.exists());
    let data = temp.path().join("profile");
    let stop = AtomicBool::new(false);
    put(&cfg, "name=灯塔");
    assert!(preview(&data, &root, &AtomicBool::new(true)).is_err());
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join("minecraft/saves/灯塔/session.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    assert!(preview(&data, &root, &stop).is_err());
    drop(lock);
    let request = preview(&data, &root, &stop).unwrap().request.unwrap();
    let other = temp.path().join("new-storage");
    fs::create_dir(&other).unwrap();
    app.set_future_storage(Area::Instances, Some(&other))
        .unwrap();
    assert!(validate(&data, &request).is_err());
    fs::create_dir(root.join(".minecraft")).unwrap();
    assert!(preview(&data, &root, &stop).is_err());
    assert!(app.list_downloads().tasks.is_empty());
    assert!(app.list_instances().unwrap().instances.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "uses a disposable 64 MiB file to pause and cancel active snapshot I/O"]
async fn prism_copy_pauses_and_cancels_without_leaving_archive_or_instance() {
    use ylmcl_contract::DownloadAction;
    let temp = TempDir::new().unwrap();
    let (app, root) = sample(temp.path(), ".minecraft");
    let big = root.join(".minecraft/saves/灯塔/region/large.mca");
    let size = 64 * 1024 * 1024;
    File::create(&big).unwrap().set_len(size).unwrap();
    let request = inspect(&app, &root).request.unwrap();
    let task = app
        .start_download(DownloadRecipe::PreparePrismCopy(request))
        .unwrap();
    let id = &task.task_id;
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let p = app.download_status(id).unwrap();
        if p.stages
            .iter()
            .any(|s| s.id == "reading_manifest" && s.completed.is_some_and(|n| n > 0 && n < size))
        {
            break;
        }
        assert!(
            Instant::now() < until && p.state == DownloadTaskState::Running,
            "{:?}",
            p.state
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert!(app.control_download(id, DownloadAction::Pause).unwrap());
    tokio::time::sleep(Duration::from_millis(65)).await;
    let p = app.download_status(id).unwrap();
    assert_eq!(p.state, DownloadTaskState::Paused);
    let at = p
        .stages
        .iter()
        .find(|s| s.id == "reading_manifest")
        .unwrap()
        .completed;
    tokio::time::sleep(Duration::from_millis(130)).await;
    assert_eq!(
        app.download_status(id)
            .unwrap()
            .stages
            .iter()
            .find(|s| s.id == "reading_manifest")
            .unwrap()
            .completed,
        at
    );
    assert!(app.control_download(id, DownloadAction::Cancel).unwrap());
    let end = tokio::time::timeout(Duration::from_secs(8), app.wait_download(id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(end.state, DownloadTaskState::Cancelled);
    assert_eq!(fs::metadata(&big).unwrap().len(), size);
    assert!(app.list_instances().unwrap().instances.is_empty());
    assert!(fs::read_dir(temp.path().join("profile/instances"))
        .unwrap()
        .next()
        .is_none());
}
