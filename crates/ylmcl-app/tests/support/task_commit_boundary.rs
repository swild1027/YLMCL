use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn install_child() {
    let Some(path) = std::env::var_os("YLMCL_MANAGED_COMMIT_FIXTURE") else {
        return;
    };
    let data = std::path::PathBuf::from(path);
    let server = MockServer::start().await;
    serve_install(&server, "/client");
    let service = AppService::new(instance_config(&server, &data, false, true)).unwrap();
    if std::env::var_os("YLMCL_TEST_PACK_RESULT").is_some() {
        use std::io::Write;
        let path = data.join("fixture.mrpack");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        zip.start_file(
            "modrinth.index.json",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(serde_json::to_string(&json!({"formatVersion":1,"game":"minecraft","name":"fixture","versionId":"v1","files":[],"dependencies":{"minecraft":VERSION}})).unwrap().as_bytes()).unwrap();
        drop(zip.finish().unwrap());
        let row = service
            .start_download(ylmcl_contract::DownloadRecipe::ImportPack(
                ylmcl_contract::LocalPackDownloadRequest {
                    pack: ylmcl_contract::ImportModpackRequest {
                        path,
                        name: Some("commit fixture".into()),
                        java: None,
                        keep_repair_materials: None,
                        update_from: None,
                    },
                    installer_java: None,
                },
            ))
            .unwrap();
        let _ = service.wait_download(&row.task_id).await.unwrap();
    } else {
        let instance = service
            .create_instance(CreateInstanceRequest::new("commit witness", VERSION))
            .unwrap();
        let run = service.start_instance_install(&instance.id).unwrap();
        let _ = service.wait(&run.job_id).await.unwrap();
    }
    panic!("storage fault point did not interrupt the install");
}

#[tokio::test]
async fn process_death_between_storage_commit_and_task_checkpoint() {
    for (point, committed, pack, late_failure) in [
        ("committed", true, false, false),
        ("after-cleanup", true, false, false),
        ("after-cleanup", true, false, true),
        ("after-cleanup", true, true, false),
        ("marker", false, false, false),
    ] {
        let dir = scratch_game_dir();
        let mut child = Command::new(std::env::current_exe().unwrap());
        if pack {
            // The first cleanup publishes only the prepared candidate.
            child
                .env("YLMCL_TEST_PACK_RESULT", "1")
                .env("YLMCL_TXN_TEST_NTH", "2");
        } else {
            child
                .env_remove("YLMCL_TEST_PACK_RESULT")
                .env_remove("YLMCL_TXN_TEST_NTH");
        }
        let s = child
            .args([
                "--exact",
                "task_commit_boundary::install_child",
                "--nocapture",
            ])
            .env("YLMCL_MANAGED_COMMIT_FIXTURE", dir.path())
            .env("YLMCL_TXN_TEST_CRASH", point)
            .status()
            .unwrap();
        assert_eq!(s.code(), Some(73), "{point}");
        if late_failure {
            // Model a failed task projection left by a post-commit worker.
            // The independent on-disk publication remains the authority.
            let file = std::fs::read_dir(dir.path().join("acquisition/tasks"))
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "json"))
                .unwrap();
            let mut record: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            record["facts"]["state"] = json!("failed");
            ylmcl_storage::write_atomic_blocking(file, &serde_json::to_vec(&record).unwrap())
                .unwrap();
        }
        let server = MockServer::start().await;
        serve_install(&server, "/client");
        let config = instance_config(&server, dir.path(), false, true);
        let service = AppService::new(config.clone()).unwrap();
        let page = service.download_history(0, 8);
        let rows = &page.tasks;
        assert_eq!(rows.len(), 1, "{point}: {page:?}");
        let row = service.download_status(&rows[0].task_id).unwrap();
        let expected = if committed {
            ylmcl_contract::DownloadTaskState::Succeeded
        } else {
            ylmcl_contract::DownloadTaskState::RequiresResume
        };
        assert_eq!(row.state, expected, "{point}");
        let opened = service.open_instances().await.unwrap();
        assert!(opened.issues.is_empty(), "{point}: {:?}", opened.issues);
        assert_eq!(opened.instances.len(), 1);
        assert_eq!(opened.instances[0].installed, committed, "{point}");
        assert_eq!(opened.instances[0].install_revision, u64::from(committed));
        assert_eq!(row.can_retry, !committed);
        let second = AppService::new(config).unwrap();
        assert_eq!(
            second.download_status(&row.task_id).unwrap().state,
            expected
        );
        if committed {
            assert_eq!(
                service.status(&row.task_id).unwrap().state,
                JobStatus::Committed
            );
            let result = row.result.unwrap();
            if pack {
                assert_eq!(result["task_id"], row.task_id);
                assert_eq!(result["imported"]["instance"]["id"], opened.instances[0].id);
            } else {
                assert!(result["transaction_id"].is_string());
            }
            assert!(service.retry_download(&row.task_id).is_err());
        } else {
            let retry = second.retry_download(&row.task_id).unwrap();
            assert_ne!(retry.execution_id, row.execution_id);
            let finished = second.wait_download(&row.task_id).await.unwrap();
            assert_eq!(
                finished.state,
                ylmcl_contract::DownloadTaskState::Succeeded,
                "{finished:?}"
            );
            assert_eq!(
                second.open_instances().await.unwrap().instances[0].install_revision,
                1
            );
        }
    }
}
