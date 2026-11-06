//! Persistence-failure regression for the M1 one-confirmation create/install.
//!
//! The use case promises that a failed persistence never leaves a second
//! same-named instance behind. These are controlled filesystem faults, not
//! public-source evidence.

use std::path::Path;
use std::time::Duration;

use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{CreateAndInstallRequest, CreateInstanceRequest, ErrorCode};

fn service(data_dir: &Path) -> AppService {
    AppService::new(AppConfig {
        data_dir: Some(data_dir.to_path_buf()),
        // Nothing here needs a real source: the job is allowed to fail.
        manifest_url: "http://127.0.0.1:9/manifest.json".to_string(),
        http_timeout: Duration::from_secs(2),
        ..AppConfig::default()
    })
    .unwrap()
}

fn instance_count(data_dir: &Path) -> usize {
    std::fs::read_dir(data_dir.join("instances"))
        .map(|entries| entries.filter_map(Result::ok).count())
        .unwrap_or(0)
}

fn request() -> CreateAndInstallRequest {
    CreateAndInstallRequest {
        dedupe_key: "dedupe:durability-probe".to_string(),
        instance: CreateInstanceRequest::new("Durability", "1.20.1"),
        game_dir: None,
        source_mode: None,
    }
}

#[tokio::test]
async fn a_record_that_cannot_be_persisted_leaves_no_instance_behind() {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().join("data");
    // `acquisition/requests` is a file, so the record reads as absent while
    // writing it must fail.
    std::fs::create_dir_all(data_dir.join("acquisition")).unwrap();
    let blocked = data_dir.join("acquisition").join("requests");
    std::fs::write(&blocked, b"blocked").unwrap();
    let app = service(&data_dir);

    let error = app.create_and_install(request()).unwrap_err();
    assert_eq!(error.code, ErrorCode::InstallFailed);
    assert!(
        error.message.contains("persist"),
        "the failure must stay a persistence error: {}",
        error.message
    );
    assert_eq!(
        instance_count(&data_dir),
        0,
        "an instance without a dedupe record would let the retry duplicate it"
    );

    // Unblock and repeat the identical confirmation: exactly one instance.
    std::fs::remove_file(&blocked).unwrap();
    let response = app.create_and_install(request()).unwrap();
    assert!(response.created_now);
    assert_eq!(instance_count(&data_dir), 1);

    // A third identical confirmation must reuse, not create again.
    let again = app.create_and_install(request()).unwrap();
    assert!(!again.created_now);
    assert_eq!(again.instance_id, response.instance_id);
    assert_eq!(instance_count(&data_dir), 1);
}
