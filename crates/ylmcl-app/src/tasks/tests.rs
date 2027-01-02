//! End-to-end invariants shared by admission, projection, journal and recovery.
use super::*;
use serde_json::json;

#[test]
fn archive_byte_counts_do_not_prove_a_stage_finished_or_invent_a_total() {
    let job = Job::new("pack".into(), PathBuf::new(), "preview".into());
    job.import_update(&PackImportUpdate::ResolvingSource);
    for total in [None, Some(1024)] {
        job.import_update(&PackImportUpdate::DownloadingArchive {
            name: "pack.zip".into(),
            downloaded: 1024,
            total,
        });
        let stages = job.stages.lock().unwrap();
        let archive = stages
            .iter()
            .find(|s| s.id == "downloading_archive")
            .unwrap();
        assert_eq!(archive.unit.as_deref(), Some("bytes"));
        assert_eq!((archive.completed, archive.total), (Some(1024), total));
        assert_eq!(archive.state, StageState::Active);
        assert_eq!(
            stages
                .iter()
                .find(|s| s.id == "resolving_source")
                .unwrap()
                .state,
            StageState::Done
        );
    }
    job.import_update(&PackImportUpdate::ReadingManifest);
    assert_eq!(
        job.stages
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.id == "downloading_archive")
            .unwrap()
            .state,
        StageState::Done
    );
}

#[test]
fn history_index_preserves_ties_and_tracks_replacement_and_dismissal() {
    let finished = |id: &str, created| TaskEntry::Succeeded {
        summary: DownloadTaskSummary {
            task_id: id.into(),
            execution_id: "attempt".into(),
            kind: "install".into(),
            title: id.into(),
            instance_id: None,
            created_unix_ms: created,
            state: State::Succeeded,
            phase: "done".into(),
        },
        path: PathBuf::from(id),
        completed_here: false,
    };
    let mut jobs = TaskIndex::default();
    for (id, stamp) in [("a", 4), ("b", 4), ("c", 2), ("d", 3)] {
        jobs.insert(id.into(), finished(id, stamp));
    }
    let filter = HistoryFilter::default();
    let (page, next) = jobs.page(0, 2, &filter);
    assert_eq!(
        page.iter().map(|t| t.task_id.as_str()).collect::<Vec<_>>(),
        ["b", "a"]
    );
    assert_eq!(next, Some(2));
    let (page, next) = jobs.page(2, 2, &filter);
    assert_eq!(
        page.iter().map(|t| t.task_id.as_str()).collect::<Vec<_>>(),
        ["d", "c"]
    );
    assert_eq!(next, None);
    jobs.insert("c".into(), finished("c", 5));
    jobs.remove("b");
    let (page, next) = jobs.page(0, 50, &filter);
    assert_eq!(
        page.iter().map(|t| t.task_id.as_str()).collect::<Vec<_>>(),
        ["c", "a", "d"]
    );
    assert_eq!(next, None);
    assert!(jobs.page(usize::MAX, 50, &filter).0.is_empty());
}

#[test]
fn history_filters_before_paging_without_loading_any_receipts() {
    let service = AppService::new(crate::AppConfig::default()).unwrap();
    {
        let mut jobs = service.tasks.jobs.lock().unwrap();
        for i in 0..125 {
            let id = format!("t-{i}");
            jobs.insert(
                id.clone(),
                TaskEntry::Succeeded {
                    summary: DownloadTaskSummary {
                        task_id: id,
                        execution_id: i.to_string(),
                        kind: "install".into(),
                        title: format!("SkyBlock {i}"),
                        instance_id: Some(format!("game-{i}")),
                        created_unix_ms: i,
                        state: State::Succeeded,
                        phase: "done".into(),
                    },
                    path: PathBuf::from("intentionally-missing-receipt"),
                    completed_here: false,
                },
            );
        }
    }
    let matching = ["game-1".to_owned(), "game-2".to_owned()];
    let query =
        |offset| service.search_download_history(offset, 1, &[State::Succeeded], "山谷", &matching);
    assert_eq!(query(0).tasks[0].task_id, "t-2");
    assert_eq!(query(0).next_offset, Some(1));
    assert_eq!(query(1).tasks[0].task_id, "t-1");
    assert_eq!(query(1).next_offset, None);
    assert!(service
        .search_download_history(0, 10, &[State::Failed], "", &[])
        .tasks
        .is_empty());
    let newest = service.search_download_history(0, 2, &[], " skyblock 12 ", &[]);
    assert_eq!(newest.tasks[0].task_id, "t-124");
    assert_eq!(newest.next_offset, Some(2));
}

#[test]
fn idle_activity_does_not_include_five_hundred_completed_tasks() {
    let service = AppService::new(crate::AppConfig::default()).unwrap();
    for index in 0..500 {
        let job = Arc::new(Job::new(
            format!("fixture-{index}"),
            PathBuf::new(),
            "fixture".into(),
        ));
        service
            .tasks
            .register(
                &job,
                DownloadRecipe::Install(StartInstallRequest::new("fixture", "game")),
                None,
                None,
            )
            .unwrap();
        job.finish(completed(json!({"fixture": "large result".repeat(200)})).unwrap());
    }
    let active = service.active_downloads();
    assert!(active.tasks.is_empty());
    assert!(serde_json::to_vec(&active).unwrap().len() < 512);
    let page = service.download_history(0, 20);
    assert_eq!(page.tasks.len(), 20);
    assert_eq!(page.next_offset, Some(20));
    let detail =
        serde_json::to_value(service.download_status(&page.tasks[0].task_id).unwrap()).unwrap();
    assert!(detail["result"]["fixture"].is_string());
    assert!(detail["execution"].get("outcome").is_none());
}

fn register(dir: &Path, tasks: &Tasks) -> Arc<Job> {
    let job = Arc::new(Job::new(
        crate::job::next_id(),
        PathBuf::new(),
        "Fixture".into(),
    ));
    tasks
        .register(
            &job,
            DownloadRecipe::Install(StartInstallRequest::new("fixture", dir.join("game"))),
            Some(dir),
            Some(dir.join("cache")),
        )
        .unwrap();
    job
}

#[test]
fn dismissing_a_stale_attempt_keeps_the_new_execution() {
    let dir = tempfile::tempdir().unwrap();
    let config = crate::AppConfig {
        data_dir: Some(dir.path().to_path_buf()),
        ..Default::default()
    };
    let first = AppService::new(config.clone()).unwrap();
    let job = register(dir.path(), &first.tasks);
    job.finish(JobOutcome::Failed(error("first attempt")));
    let second = AppService::new(config).unwrap();
    let (retried, _) = second.tasks.retry(&job.id, None).unwrap();
    retried.finish(completed(json!({"fixture": "second result"})).unwrap());
    assert!(first.dismiss_download(&job.id).is_err());
    let current = first.download_status(&job.id).unwrap();
    assert_eq!(current.attempt, 2);
    assert_eq!(current.state, State::Succeeded);
    first.dismiss_download(&job.id).unwrap();
}

#[tokio::test]
async fn stale_buttons_and_waiters_cannot_follow_a_retry_in_the_same_window() {
    use ylmcl_contract::DownloadAction;
    let dir = tempfile::tempdir().unwrap();
    let app = AppService::new(crate::AppConfig {
        data_dir: Some(dir.path().into()),
        ..Default::default()
    })
    .unwrap();
    let first = register(dir.path(), &app.tasks);
    let id = &first.id;
    first.finish(JobOutcome::Failed(error("attempt one")));
    let displayed = first.task_snapshot();
    let old = Some(displayed.execution_id.as_str());
    let (second, _) = app.tasks.retry(id, old).unwrap();
    let current = second.task_snapshot();
    assert_ne!(displayed.execution_id, current.execution_id);
    for action in [
        DownloadAction::Pause,
        DownloadAction::Resume,
        DownloadAction::Cancel,
    ] {
        assert!(app.control_download_attempt(id, old, action).is_err());
        assert_eq!(second.task_snapshot().state, State::Running);
    }
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        assert!(app.wait_download_attempt(id, old).await.is_err());
        assert!(app.download_result::<Value>(&displayed).await.is_err());
    })
    .await
    .expect("a waiter for a superseded attempt must not wait for the new job");
    second.finish(JobOutcome::Failed(error("attempt two")));
    assert!(app.retry_download_attempt(id, old).is_err());
    assert!(app.dismiss_download_attempt(id, old).is_err());
    let now = Some(current.execution_id.as_str());
    assert_eq!(app.wait_download_attempt(id, now).await.unwrap().attempt, 2);
    let reopened = AppService::new(crate::AppConfig {
        data_dir: Some(dir.path().into()),
        ..Default::default()
    })
    .unwrap();
    assert!(reopened.dismiss_download_attempt(id, old).is_err());
    assert_eq!(reopened.download_status(id).unwrap().attempt, 2);
    reopened.dismiss_download_attempt(id, now).unwrap();
    assert!(reopened.download_status(id).is_err());
}

#[tokio::test]
async fn an_old_button_does_not_retire_a_new_success_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let app = AppService::new(crate::AppConfig {
        data_dir: Some(dir.path().into()),
        ..Default::default()
    })
    .unwrap();
    let first = register(dir.path(), &app.tasks);
    let id = &first.id;
    first.finish(JobOutcome::Failed(error("attempt one")));
    let old = first.task_snapshot().execution_id;
    let (second, _) = app.tasks.retry(id, Some(&old)).unwrap();
    let current = second.task_snapshot();
    second.finish(completed(json!({"generation":2})).unwrap());
    app.tasks.release_completed_result(&second);
    assert!(app.dismiss_download_attempt(id, Some(&old)).is_err());
    assert_eq!(
        app.download_result::<Value>(&current).await.unwrap(),
        json!({"generation":2})
    );
    app.dismiss_download_attempt(id, Some(&current.execution_id))
        .unwrap();
}

#[test]
fn history_summary_validates_discarded_results_before_showing_a_success() {
    let dir = tempfile::tempdir().unwrap();
    let tasks = Tasks::default();
    let job = register(dir.path(), &tasks);
    job.finish(completed(json!("payload-marker")).unwrap());
    let path = dir
        .path()
        .join("acquisition/tasks")
        .join(format!("{}.json", job.id));
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("\"payload-marker\""));
    for payload in [
        r#"{"child":[true,null,-1,2.5,"ok"]}"#.to_owned(),
        r#"{"child":[1e999]}"#.to_owned(),
        r#"{"\uD800":1}"#.to_owned(),
        format!("{}0{}", "[".repeat(140), "]".repeat(140)),
    ] {
        let bytes = saved.replace("\"payload-marker\"", &payload);
        let entry = history_entry(bytes.as_bytes(), path.clone());
        assert_eq!(entry.is_ok(), decode_record(bytes.as_bytes()).is_ok());
        if let Ok(entry) = entry {
            assert!(matches!(entry, TaskEntry::Succeeded { .. }));
        }
    }
}

#[tokio::test]
async fn completed_receipts_are_released_and_can_still_be_read_or_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let config = crate::AppConfig {
        data_dir: Some(dir.path().into()),
        ..Default::default()
    };
    let service = AppService::new(config.clone()).unwrap();
    let job = register(dir.path(), &service.tasks);
    let id = job.id.clone();
    let weak_job = Arc::downgrade(&job);
    let receipt = json!({ "content": "abc".repeat(90_000) });
    let outcome = completed(receipt.clone()).unwrap();
    job.finish(outcome.clone());
    let expected = serde_json::to_value(service.download_status(&id).unwrap()).unwrap();
    let status = service.status(&id).unwrap();
    service.tasks.release_completed_result(&job);
    drop(job);
    assert!(weak_job.upgrade().is_none());
    assert_eq!(service.wait(&id).await.unwrap(), outcome);
    assert_eq!(
        service
            .download_result::<Value>(&service.download_status(&id).unwrap())
            .await
            .unwrap(),
        receipt
    );
    assert_eq!(
        serde_json::to_value(service.wait_download(&id).await.unwrap()).unwrap(),
        expected
    );
    assert_eq!(
        serde_json::to_value(service.list_downloads().tasks.remove(0)).unwrap(),
        expected
    );
    assert_eq!(service.status(&id).unwrap(), status);
    let reopened = AppService::new(config).unwrap();
    assert_eq!(
        serde_json::to_value(reopened.download_status(&id).unwrap()).unwrap(),
        expected
    );
    assert!(reopened.wait(&id).await.is_err());
    assert!(matches!(
        reopened.tasks.jobs.lock().unwrap().get(&id),
        Some(TaskEntry::Succeeded { .. })
    ));
    reopened.dismiss_download(&id).unwrap();
    assert_eq!(service.download_history(0, 1).tasks[0].task_id, id);
    assert!(service.download_status(&id).is_err());
    assert_eq!(service.list_downloads().issues.len(), 1);
    service.dismiss_download(&id).unwrap();
    assert!(service.download_history(0, 1).tasks.is_empty());
}

#[test]
fn a_compacted_history_observation_rejects_replacement_without_recovering_it() {
    let dir = tempfile::tempdir().unwrap();
    let tasks = Tasks::default();
    let job = register(dir.path(), &tasks);
    job.finish(completed(json!({"fixture":"prior result"})).unwrap());
    tasks.release_completed_result(&job);
    let mut replacement = job.task_record.lock().unwrap().as_ref().unwrap().clone();
    let path = replacement.path.clone().unwrap();
    let entry = tasks.entry(&job.id).unwrap();
    let previous_execution = replacement.facts.execution_id.clone();

    replacement.facts.execution_id = "another-execution".into();
    let bytes = serde_json::to_vec(&replacement).unwrap();
    ylmcl_storage::write_atomic_blocking(&path, &bytes).unwrap();
    assert!(entry.snapshot().is_err());

    // The same ID is not evidence of the indexed terminal state either.
    // Restore/retry can recover active records; this read must not do so.
    replacement.facts.execution_id = previous_execution;
    replacement.facts.state = State::Running;
    let bytes = serde_json::to_vec(&replacement).unwrap();
    ylmcl_storage::write_atomic_blocking(&path, &bytes).unwrap();
    assert!(entry.snapshot().is_err());
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
#[ignore = "controlled compacted-receipt observation comparison"]
fn compacted_observation_experiment() {
    use std::{hint::black_box, time::Instant};

    let root = PathBuf::from(std::env::var_os("YLMCL_TASK_OBSERVATION_DIR").unwrap())
        .join("isolated-history");
    let mode = std::env::var("YLMCL_TASK_OBSERVATION_MODE").unwrap();
    let id_file = root.join("fixture-id.txt");
    if mode == "prepare" {
        if !id_file.exists() {
            std::fs::create_dir_all(&root).unwrap();
            let tasks = Tasks::default();
            let job = register(&root, &tasks);
            let members = (0..8000)
                .map(|id| {
                    json!({"file":format!("test/archive/member-{id}.jar"),
                    "sha1":"0000000000000000000000000000000000000000",
                    "source":"synthetic", "size":123_456, "warnings":[]})
                })
                .collect::<Vec<_>>();
            job.finish(completed(json!({"members":members})).unwrap());
            tasks.release_completed_result(&job);
            std::fs::write(id_file, &job.id).unwrap();
        }
        return;
    }
    assert!(matches!(mode.as_str(), "legacy" | "direct"));
    let id = std::fs::read_to_string(id_file).unwrap();
    let tasks = Tasks::load(Some(&root)).unwrap();
    let entry = tasks.entry(&id).unwrap();
    let TaskEntry::Succeeded { path, .. } = &entry else {
        panic!("fixture expected to be compacted");
    };
    let bytes = std::fs::metadata(path).unwrap().len();
    let query = || {
        if mode == "legacy" {
            entry.job().unwrap().task_snapshot()
        } else {
            entry.snapshot().unwrap()
        }
    };
    assert_eq!(
        query().result.unwrap()["members"].as_array().unwrap().len(),
        8000
    );
    let count = 64;
    let start = Instant::now();
    for _ in 0..count {
        black_box(query());
    }
    let elapsed = start.elapsed().as_secs_f64() * 1000.0;
    println!("task_probe,{mode},{bytes},{count},{elapsed:.3}");
}

#[tokio::test]
async fn a_failed_checkpoint_keeps_the_completed_result_available() {
    let dir = tempfile::tempdir().unwrap();
    let tasks = Tasks::default();
    let job = register(dir.path(), &tasks);
    let id = job.id.clone();
    // A directory cannot be replaced by the atomic task file.
    let occupied = dir.path().join("occupied");
    std::fs::create_dir(&occupied).unwrap();
    job.task_record.lock().unwrap().as_mut().unwrap().path = Some(occupied);
    let outcome = completed(json!({ "content": "kept in memory" })).unwrap();
    job.finish(outcome.clone());
    tasks.release_completed_result(&job);
    drop(job);
    let retained = tasks.live_job(&id).unwrap();
    assert!(retained.task_snapshot().persistence_error.is_some());
    assert_eq!(retained.wait().await, outcome);
}

#[test]
fn retry_rechecks_the_terminal_decision_even_with_the_same_execution_id() {
    let dir = tempfile::tempdir().unwrap();
    let tasks = Tasks::default();
    let job = register(dir.path(), &tasks);
    job.finish(JobOutcome::Failed(error("initial view")));
    let observer = Tasks::load(Some(dir.path())).unwrap();
    let mut record = job.task_record.lock().unwrap().as_ref().unwrap().clone();
    let path = record.path.clone().unwrap();
    {
        let _lease = acquire_path_lease(Some(&path)).unwrap();
        record.facts.state = State::Succeeded;
        record.facts.result = Some(Arc::new(json!({"authoritative":true})));
        ylmcl_storage::write_atomic_blocking(path, &serde_json::to_vec(&record).unwrap()).unwrap();
    }
    assert!(observer.retry(&job.id, None).is_err());
    let current = observer.get(&job.id).unwrap().task_snapshot();
    assert_eq!(current.state, State::Succeeded);
    assert_eq!(current.execution_id, record.facts.execution_id);
    assert_eq!(current.result.unwrap()["authoritative"], true);
}

#[test]
fn stale_retry_refreshes_the_stored_history_before_another_request() {
    let dir = tempfile::tempdir().unwrap();
    let owner = Tasks::default();
    let job = register(dir.path(), &owner);
    job.finish(JobOutcome::Failed(error("first")));
    let observer = Tasks::load(Some(dir.path())).unwrap();
    let (retry, _) = owner.retry(&job.id, None).unwrap();
    retry.finish(JobOutcome::Failed(error("second")));
    assert!(observer.retry(&job.id, None).is_err());
    assert_eq!(observer.get(&job.id).unwrap().task_snapshot().attempt, 2);
    assert_eq!(
        observer
            .retry(&job.id, None)
            .unwrap()
            .0
            .task_snapshot()
            .attempt,
        3
    );
}

#[test]
fn a_second_service_cannot_resume_or_discard_an_active_writer() {
    let dir = tempfile::tempdir().unwrap();
    let owner = Tasks::default();
    let job = register(dir.path(), &owner);
    let observer = Tasks::load(Some(dir.path())).unwrap();
    let observed = observer.get(&job.id).unwrap();
    assert_eq!(observed.task_snapshot().state, State::Running);
    assert!(!observed.task_snapshot().can_retry);
    assert!(observer.retry(&job.id, None).is_err());
    assert!(acquire_record_lease(&observed).is_err());
    job.finish(JobOutcome::Failed(error("owner settled")));
    assert_eq!(observed.task_snapshot().state, State::Failed);
    let (retry, _) = observer.retry(&job.id, None).unwrap();
    assert_eq!(retry.task_snapshot().attempt, 2);
    assert!(acquire_record_lease(&job).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_waits_for_a_terminal_task_to_finish_writing() {
    let dir = tempfile::tempdir().unwrap();
    let tasks = Arc::new(Tasks::default());
    let job = register(dir.path(), &tasks);
    let (blocked, blocked_rx) = tokio::sync::oneshot::channel();
    let (release, release_rx) = tokio::sync::oneshot::channel();
    let blocked_job = Arc::clone(&job);
    let blocker = tokio::task::spawn_blocking(move || {
        let _saving = blocked_job.saving.lock().unwrap();
        blocked.send(()).unwrap();
        let _ = release_rx.blocking_recv();
    });
    blocked_rx.await.unwrap();

    let finishing_job = Arc::clone(&job);
    let finisher = std::thread::spawn(move || {
        finishing_job.finish(completed(json!({"verified": true})).unwrap());
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !job.is_finished() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    let closing = Arc::clone(&tasks);
    let mut shutdown = tokio::spawn(async move { closing.shutdown().await });
    let early = tokio::time::timeout(std::time::Duration::from_millis(100), &mut shutdown).await;
    release.send(()).unwrap();
    blocker.await.unwrap();
    finisher.join().unwrap();
    assert!(early.is_err(), "shutdown returned before the checkpoint");
    shutdown.await.unwrap();

    let recovered = Tasks::load(Some(dir.path())).unwrap();
    let snapshot = recovered.get(&job.id).unwrap().task_snapshot();
    assert_eq!(snapshot.state, State::Succeeded);
    assert_eq!(snapshot.result.unwrap()["verified"], true);
    assert!(tasks.active.jobs().is_empty());
}

#[test]
fn waiting_for_a_checkpoint_yields_the_executor_before_the_writer_finishes() {
    use std::{
        future::{poll_fn, Future},
        sync::mpsc,
        task::Poll,
        time::{Duration, Instant},
    };

    let dir = tempfile::tempdir().unwrap();
    let tasks = Tasks::default();
    let job = register(dir.path(), &tasks);
    let saving = job.saving.lock().unwrap();
    let outcome = completed(json!({"verified":true})).unwrap();
    let finisher = std::thread::spawn({
        let job = job.clone();
        let outcome = outcome.clone();
        move || job.finish(outcome)
    });
    let until = Instant::now() + Duration::from_secs(5);
    while !job.is_finished() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
    let observed_result = job.is_finished();
    let (start, started) = mpsc::channel();
    let (send, returned) = mpsc::channel();
    let waiting_job = Arc::clone(&job);
    let waiter = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async {
            let wait = waiting_job.wait();
            tokio::pin!(wait);
            start.send(()).unwrap();
            let first = poll_fn(|cx| Poll::Ready(wait.as_mut().poll(cx))).await;
            send.send(first.is_pending()).unwrap();
            match first {
                Poll::Ready(result) => result,
                Poll::Pending => wait.await,
            }
        })
    });
    let start_result = started.recv_timeout(Duration::from_secs(5));
    let polled_while_checkpoint_was_held = returned.recv_timeout(Duration::from_secs(1));
    drop(saving);
    finisher.join().unwrap();
    assert_eq!(waiter.join().unwrap(), outcome);
    assert!(observed_result && start_result.is_ok());
    assert_eq!(polled_while_checkpoint_was_held, Ok(true));
}

#[test]
fn interrupted_recipes_create_a_new_execution_and_keep_the_visible_identity() {
    for recipe in [
        json!({"kind":"install","request":{"target":{"kind":"directory","version":"fixture","game_dir":"game"}}}),
        json!({"kind":"install","request":{"target":{"kind":"instance","instance_id":"fixture"}}}),
        json!({"kind":"import_pack","request":{"pack":{"path":"pack.mrpack"},"installer_java":null}}),
        json!({"kind":"online_pack","request":{"pack":{"project_id":"project","file_id":"file"},"installer_java":null}}),
        json!({"kind":"resource","request":{"instance_id":"instance","project_id":"project","game_version":"fixture","file_id":"file"}}),
        json!({"kind":"mod_update","request":{"instance_id":"instance","row_id":"row","source_id":"modrinth-v2","project_id":"project","version_id":"version","file_id":"file","expected_sha1":"0000000000000000000000000000000000000000","file_name":"mod.jar"}}),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let tasks = Tasks::default();
        let job = Arc::new(Job::new(
            crate::job::next_id(),
            PathBuf::new(),
            "Fixture".into(),
        ));
        let recipe: DownloadRecipe = serde_json::from_value(recipe).unwrap();
        tasks
            .register(
                &job,
                recipe.clone(),
                Some(dir.path()),
                Some(dir.path().join("cache")),
            )
            .unwrap();
        let before = job.task_snapshot();
        job.task_lease.lock().unwrap().take();
        let recovered = Tasks::load(Some(dir.path())).unwrap();
        let pending = recovered.get(&job.id).unwrap().task_snapshot();
        assert_eq!(pending.state, State::RequiresResume);
        let install =
            matches!(&recipe,DownloadRecipe::Install(r) if r.instance_id()==Some("fixture"));
        assert_eq!(
            recovered.interrupted_install("fixture"),
            install.then(|| job.id.clone())
        );
        assert_eq!(recovered.interrupted_install("a-different-copy"), None);
        let (retried, restored_recipe) = recovered.retry(&job.id, None).unwrap();
        assert!(recovered.interrupted_install("fixture").is_none());
        let after = retried.task_snapshot();
        assert_eq!(
            serde_json::to_value(restored_recipe).unwrap(),
            serde_json::to_value(recipe).unwrap()
        );
        assert_eq!(after.task_id, before.task_id);
        assert_ne!(after.execution_id, before.execution_id);
        assert_eq!(after.attempt, 2);
        assert_eq!(after.previous_attempts[0].state, State::RequiresResume);
        assert!(after.result.is_none());
    }
}

#[test]
fn explicit_cancel_exit_and_a_late_cancel_keep_their_distinct_results() {
    let dir = tempfile::tempdir().unwrap();
    let tasks = Tasks::default();
    let cancelled = register(dir.path(), &tasks);
    cancelled.request_cancel();
    let interrupted = register(dir.path(), &tasks);
    interrupted.interrupt();
    interrupted.finish(JobOutcome::Cancelled);
    let success = register(dir.path(), &tasks);
    success.finish(completed(json!({"verified":true})).unwrap());
    assert!(!success.request_cancel());
    success.interrupt();
    cancelled.task_lease.lock().unwrap().take();
    let recovered = Tasks::load(Some(dir.path())).unwrap();
    assert_eq!(
        recovered.get(&cancelled.id).unwrap().task_snapshot().state,
        State::Cancelled
    );
    assert!(
        !recovered
            .get(&cancelled.id)
            .unwrap()
            .task_snapshot()
            .can_retry
    );
    assert_eq!(
        recovered
            .get(&interrupted.id)
            .unwrap()
            .task_snapshot()
            .state,
        State::RequiresResume
    );
    assert_eq!(
        recovered.get(&success.id).unwrap().task_snapshot().state,
        State::Succeeded
    );
}

#[tokio::test]
async fn shutdown_cannot_claim_it_interrupted_an_admitted_publication() {
    let dir = tempfile::tempdir().unwrap();
    let tasks = Tasks::default();
    let job = register(dir.path(), &tasks);
    job.begin_file_commit().await.unwrap();
    job.interrupt();
    assert!(!job.cancel.is_cancelled());
    assert!(!job.request_cancel());
    assert!(
        !job.preserve_for_exit(),
        "shutdown did not win the publication gate"
    );
    job.finish(JobOutcome::Failed(error("fixture publication error")));
    assert_eq!(job.task_snapshot().state, State::Failed);
}

#[tokio::test]
async fn a_display_event_does_not_seal_publication_or_override_user_cancellation() {
    let dir = tempfile::tempdir().unwrap();
    let tasks = Tasks::default();
    let job = register(dir.path(), &tasks);
    job.record(&InstallEvent::StateChanged(InstallState::Committing));
    assert_eq!(job.control_mode(), ControlMode::Open);
    job.interrupt();
    assert!(job.preserve_for_exit());
    assert!(job.request_cancel());
    job.interrupt();
    assert!(!job.preserve_for_exit());
    assert!(job.admit_publication().await.is_err());
    job.finish(JobOutcome::Cancelled);
    assert_eq!(job.task_snapshot().state, State::Cancelled);
}

#[test]
fn old_attempts_cannot_overwrite_a_retry_and_full_progress_is_not_commit() {
    let dir = tempfile::tempdir().unwrap();
    let tasks = Tasks::default();
    let failed = register(dir.path(), &tasks);
    failed.finish(JobOutcome::Failed(error("fixture failure")));
    let (retry, _) = tasks.retry(&failed.id, None).unwrap();
    let current = retry.task_snapshot();
    failed.finish(completed(json!({"late":true})).unwrap());
    retry.record(&InstallEvent::Planned {
        files: 1,
        bytes: 5,
        asset_objects: 0,
    });
    retry.record(&InstallEvent::FileStaged {
        id: 1,
        target: dir.path().join("game/client.jar"),
    });
    retry.persist();
    retry.task_lease.lock().unwrap().take();
    let loaded = Tasks::load(Some(dir.path()))
        .unwrap()
        .get(&failed.id)
        .unwrap();
    let snapshot = loaded.task_snapshot();
    assert_eq!(snapshot.execution_id, current.execution_id);
    assert_eq!(snapshot.state, State::RequiresResume);
    assert_eq!(
        snapshot.previous_attempts[0]
            .error
            .as_ref()
            .unwrap()
            .message,
        "fixture failure"
    );
    assert!(snapshot.result.is_none());
}

#[tokio::test]
async fn checkpoint_failure_rejects_work_before_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(
        AppService::new(crate::AppConfig {
            data_dir: Some(dir.path().into()),
            ..Default::default()
        })
        .unwrap(),
    );
    std::fs::create_dir_all(dir.path().join("acquisition")).unwrap();
    std::fs::write(
        dir.path().join("acquisition/tasks"),
        b"blocks checkpoint directory",
    )
    .unwrap();
    assert!(service
        .start_download(DownloadRecipe::Install(StartInstallRequest::new(
            "fixture",
            dir.path().join("game")
        )))
        .is_err());
    assert!(service.list_downloads().tasks.is_empty());
    assert!(service.lifecycle.admit().unwrap().busy_install().is_none());
}

#[test]
fn cold_history_is_shared_without_replacing_active_jobs_or_notifying_the_badge() {
    let dir = tempfile::tempdir().unwrap();
    let old = register(dir.path(), &Tasks::default());
    old.finish(completed(json!("old result")).unwrap());
    let service = AppService::new(crate::AppConfig {
        data_dir: Some(dir.path().into()),
        ..Default::default()
    })
    .unwrap();
    let live = register(dir.path(), &service.tasks);
    assert_eq!(service.active_downloads().tasks.len(), 1);
    assert!(service.download_status(&live.id).is_ok());
    assert!(service.tasks.history_issues.get().is_none());
    let revision = service.active_downloads().revision;
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let page = service.download_history(0, 10);
                assert_eq!(page.tasks.len(), 1);
                assert_eq!(page.tasks[0].task_id, old.id);
                assert!(page.issues.is_empty());
            });
        }
    });
    assert!(Arc::ptr_eq(&service.tasks.get(&live.id).unwrap(), &live));
    assert_eq!(service.active_downloads().revision, revision);
    assert_eq!(service.download_success_cursor(), 0);
    live.finish(completed(json!("new result")).unwrap());
    assert_eq!(service.download_history(0, 10).tasks.len(), 2);
}

#[test]
fn first_complete_list_transfers_results_but_later_reads_revalidate_them() {
    let dir = tempfile::tempdir().unwrap();
    let old = register(dir.path(), &Tasks::default());
    old.finish(completed(json!({"ok": true})).unwrap());
    let service = AppService::new(crate::AppConfig {
        data_dir: Some(dir.path().into()),
        ..Default::default()
    })
    .unwrap();
    let first = service.list_downloads();
    assert_eq!(first.tasks[0].result, Some(json!({"ok":true})));
    let path = old
        .task_record
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .path
        .clone()
        .unwrap();
    std::fs::write(&path, b"changed").unwrap();
    assert_eq!(service.list_downloads().issues.len(), 1);
    assert_eq!(std::fs::read(path).unwrap(), b"changed");
}

#[test]
fn unreadable_history_keeps_instances_available_and_preserves_the_evidence() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("acquisition/tasks")).unwrap();
    let broken = dir.path().join("acquisition/tasks/broken.json");
    std::fs::write(&broken, b"{broken task").unwrap();
    let service = AppService::new(crate::AppConfig {
        data_dir: Some(dir.path().into()),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(service.list_downloads().issues.len(), 1);
    assert!(service.list_instances().unwrap().instances.is_empty());
    assert_eq!(std::fs::read(broken).unwrap(), b"{broken task");
}

#[tokio::test]
async fn releasing_a_handoff_cannot_reopen_a_shut_down_launcher() {
    let app = AppService::new(Default::default()).unwrap();
    let reversible = app.wait_for_idle_exit().await.unwrap();
    assert!(app.wait_for_idle_exit().await.is_err());
    drop(reversible);
    let pending = app.wait_for_idle_exit().await.unwrap();
    app.shutdown().await;
    drop(pending);
    assert!(
        app.wait_for_idle_exit().await.is_err(),
        "terminal shutdown must win"
    );
}

#[tokio::test]
async fn committed_handoff_keeps_new_admission_closed() {
    let app = AppService::new(Default::default()).unwrap();
    app.wait_for_idle_exit().await.unwrap().commit();
    assert!(app.wait_for_idle_exit().await.is_err());
}

#[test]
fn loader_cache_transfer_and_install_receipts_remain_distinct() {
    use ylmcl_core::FileRole;
    use ylmcl_orchestrator::LoaderCacheProgress;
    let task = Job::new("fixture".into(), PathBuf::new(), "install".into());
    task.record_loader_cache(LoaderCacheProgress {
        role: FileRole::AssetObject,
        available: 3,
        candidates: 7,
        settled: false,
    });
    task.record_loader_cache(LoaderCacheProgress {
        role: FileRole::Library,
        available: 4,
        candidates: 4,
        settled: true,
    });
    {
        let stages = task.stages.lock().unwrap();
        assert_eq!(stages[0].state, StageState::Active);
        assert_eq!((stages[0].completed, stages[0].total), (Some(3), Some(7)));
        assert_eq!(stages[1].state, StageState::Done);
    }
    task.record_loader_cache(LoaderCacheProgress {
        role: FileRole::AssetObject,
        available: 5,
        candidates: 7,
        settled: true,
    });
    let stages = task.stages.lock().unwrap();
    assert_eq!((stages[0].completed, stages[0].total), (Some(5), None));
    assert_eq!(stages[0].state, StageState::Incomplete);
    assert!(task.progress().is_none());
    assert!(task.activity().file_groups.is_empty());
}

#[test]
fn only_complete_install_evidence_can_reconcile_unpaired_processor_groups() {
    use ylmcl_contract::{InstallFileGroup, JobProgress};
    let dir = tempfile::tempdir().unwrap();
    let job = register(dir.path(), &Tasks::default());
    let mut facts = job
        .task_record
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .facts
        .clone();
    facts.state = State::Succeeded;
    facts.phase = "succeeded".into();
    facts.execution.progress = Some(JobProgress {
        completed: 115,
        total: Some(115),
    });
    let mut view = job.activity();
    for (role, total, completed) in [("client", 1, 0), ("library", 114, 69)] {
        view.file_groups.push(InstallFileGroup {
            role: role.into(),
            total,
            completed,
            in_progress: 0,
        });
        facts.stages.push(DownloadStage {
            id: role.into(),
            total: Some(total as u64),
            completed: Some(completed as u64),
            unit: Some("files".into()),
            state: StageState::Waiting,
        });
    }
    facts.execution.activity = Some(view);
    for id in ["installing_loader", "committing"] {
        facts.stages.push(DownloadStage {
            id: id.into(),
            total: None,
            completed: None,
            unit: None,
            state: StageState::Done,
        });
    }
    let exact = facts.clone().into_snapshot();
    let counts = |view: &DownloadTaskSnapshot| {
        ["client", "library"].map(|id| view.stages.iter().find(|s| s.id == id).unwrap().completed)
    };
    assert_eq!(counts(&exact), [Some(1), Some(114)]);
    assert!(exact
        .execution
        .activity
        .unwrap()
        .file_groups
        .iter()
        .all(|g| g.completed == g.total));
    for problem in 0..5 {
        let mut partial = facts.clone();
        match problem {
            0 => partial.state = State::Failed,
            1 => partial.stages.last_mut().unwrap().state = StageState::Active,
            2 => partial.execution.progress.as_mut().unwrap().completed = 114,
            3 => {
                partial
                    .execution
                    .activity
                    .as_mut()
                    .unwrap()
                    .files_in_progress = 1
            }
            _ => partial.execution.failed_files_dropped = 1,
        }
        let status = partial.into_snapshot();
        assert_eq!(counts(&status), [Some(0), Some(69)]);
    }
}

#[tokio::test]
async fn a_preparation_pause_holds_the_processor_gate_and_cancel_breaks_it() {
    for cancelled in [false, true] {
        let job = Job::new("loader".into(), PathBuf::new(), "Forge".into());
        job.set_phase("preparing_loader");
        assert!(job.activity().can_pause);
        assert!(job.set_paused(true));
        let entering = job.begin_processors(6);
        tokio::pin!(entering);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(25), &mut entering)
                .await
                .is_err()
        );
        assert_eq!(job.phase(), "preparing_loader");
        if cancelled {
            job.cancel.cancel_by_user();
            assert!(entering.await.is_err());
            assert_ne!(job.phase(), "installing_loader");
        } else {
            assert!(job.set_paused(false));
            entering.await.unwrap();
            assert_eq!(job.phase(), "installing_loader");
            assert!(!job.set_paused(true));
            assert!(!job.activity().can_pause);
            assert_eq!(job.control_mode(), crate::job::ControlMode::Open);
        }
    }
}
