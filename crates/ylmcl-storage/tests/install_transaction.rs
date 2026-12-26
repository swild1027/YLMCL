use std::path::Path;

use serde_json::json;
use tempfile::{tempdir_in, TempDir};
use tokio::fs;
use ylmcl_storage::checksum::{sha1_hex, ExpectedSha1};
use ylmcl_storage::error::StorageError;
use ylmcl_storage::install::{
    transaction_dirs, InstallTransaction, RecoveryOutcome, MANIFEST_FILE_NAME,
    STAGED_FILES_DIR_NAME,
};
use ylmcl_storage::Integrity;

const PART_SUFFIX: &str = ".part";

fn test_dir() -> TempDir {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
    std::fs::create_dir_all(&base).unwrap();
    tempdir_in(base).unwrap()
}

fn integrity(bytes: &[u8]) -> Integrity {
    Integrity::Sha1(ExpectedSha1::new(sha1_hex(bytes), Some(bytes.len() as u64)).unwrap())
}

#[tokio::test]
async fn commit_publishes_artifacts_and_the_json_marker() {
    let dir = test_dir();
    let versions = dir.path().join("versions");
    let instance = versions.join("1.20.1");
    let mut tx = InstallTransaction::begin(&instance).await.unwrap();

    let mut client = &b"client-bytes"[..];
    tx.stage_file("client.jar", &mut client, integrity(b"client-bytes"))
        .await
        .unwrap();
    let mut library = &b"library-bytes"[..];
    tx.stage_file(
        "libraries/example/lib.jar",
        &mut library,
        integrity(b"library-bytes"),
    )
    .await
    .unwrap();
    tx.stage_json("1.20.1.json", &json!({"id": "1.20.1"}))
        .await
        .unwrap();
    tx.commit_retained().await.unwrap().cleanup().await.unwrap();

    assert_eq!(
        fs::read(instance.join("client.jar")).await.unwrap(),
        b"client-bytes"
    );
    assert_eq!(
        fs::read(instance.join("libraries/example/lib.jar"))
            .await
            .unwrap(),
        b"library-bytes"
    );
    let marker: serde_json::Value =
        serde_json::from_slice(&fs::read(instance.join("1.20.1.json")).await.unwrap()).unwrap();
    assert_eq!(marker, json!({"id": "1.20.1"}));
    assert!(transaction_dirs(&instance.join(".ylmcl")).is_empty());
}

#[tokio::test]
async fn abort_leaves_no_files_and_removes_staging() {
    let dir = test_dir();
    let versions = dir.path().join("versions");
    let instance = versions.join("1.20.1");
    let mut tx = InstallTransaction::begin(&instance).await.unwrap();
    let mut client = &b"client-bytes"[..];
    tx.stage_file("client.jar", &mut client, integrity(b"client-bytes"))
        .await
        .unwrap();
    tx.abort().await.unwrap();

    assert!(!instance.join("client.jar").exists());
    assert!(transaction_dirs(&instance.join(".ylmcl")).is_empty());
}

#[tokio::test]
async fn stage_file_rejects_missing_sha1() {
    let dir = test_dir();
    let instance = dir.path().join("versions/1.20.1");
    let mut tx = InstallTransaction::begin(&instance).await.unwrap();
    let mut client = &b"client-bytes"[..];
    let error = tx
        .stage_file("client.jar", &mut client, Integrity::None)
        .await
        .unwrap_err();

    assert!(matches!(error, StorageError::MissingChecksum { .. }));
}

#[tokio::test]
async fn stage_file_rejects_path_traversal() {
    let dir = test_dir();
    let instance = dir.path().join("versions/1.20.1");
    let mut tx = InstallTransaction::begin(&instance).await.unwrap();
    let mut client = &b"client-bytes"[..];
    let error = tx
        .stage_file("../escape.jar", &mut client, integrity(b"client-bytes"))
        .await
        .unwrap_err();

    assert!(matches!(error, StorageError::InvalidPath { .. }));
}

#[tokio::test]
async fn a_failed_commit_rolls_back_already_applied_files() {
    let dir = test_dir();
    let versions = dir.path().join("versions");
    let instance = std::path::absolute(versions.join("1.20.1")).unwrap();
    fs::create_dir_all(instance.join("libraries"))
        .await
        .unwrap();
    fs::write(instance.join("libraries/a.jar"), b"old")
        .await
        .unwrap();
    fs::create_dir_all(instance.join("libraries/b.jar"))
        .await
        .unwrap();

    let mut tx = InstallTransaction::begin(&instance).await.unwrap();
    let mut first = &b"new-a"[..];
    tx.stage_file("libraries/a.jar", &mut first, integrity(b"new-a"))
        .await
        .unwrap();
    let mut second = &b"new-b"[..];
    tx.stage_file("libraries/b.jar", &mut second, integrity(b"new-b"))
        .await
        .unwrap();
    tx.stage_json("1.20.1.json", &json!({"id": "1.20.1"}))
        .await
        .unwrap();

    let error = match tx.commit_retained().await {
        Ok(_) => panic!("the commit must fail"),
        Err(error) => error,
    };
    assert!(matches!(
        error,
        StorageError::Io { .. } | StorageError::AtomicReplace { .. }
    ));
    assert_eq!(
        fs::read(instance.join("libraries/a.jar")).await.unwrap(),
        b"old"
    );
    assert!(!instance.join("1.20.1.json").exists());
    assert_eq!(
        transaction_dirs(&instance.join(".ylmcl")).len(),
        1,
        "a failed commit keeps its evidence until recovery settles it"
    );
    InstallTransaction::recover(&instance.join(".ylmcl"))
        .await
        .unwrap();
    assert!(transaction_dirs(&instance.join(".ylmcl")).is_empty());
    assert_eq!(
        fs::read(instance.join("libraries/a.jar")).await.unwrap(),
        b"old"
    );
}

#[tokio::test]
async fn recover_removes_an_uncommitted_transaction() {
    let dir = test_dir();
    let versions = dir.path().join("versions");
    let instance = versions.join("1.20.1");
    let mut tx = InstallTransaction::begin(&instance).await.unwrap();
    let mut client = &b"client-bytes"[..];
    tx.stage_file("client.jar", &mut client, integrity(b"client-bytes"))
        .await
        .unwrap();
    tx.stage_json("1.20.1.json", &json!({"id": "1.20.1"}))
        .await
        .unwrap();
    drop(tx);

    let state_dir = instance.join(".ylmcl");
    let report = InstallTransaction::recover(&state_dir).await.unwrap();
    assert_eq!(report.cleaned, 1);
    assert!(transaction_dirs(&instance.join(".ylmcl")).is_empty());
    assert!(!instance.join("client.jar").exists());
    assert!(!instance.join("1.20.1.json").exists());
}

#[tokio::test]
async fn marker_must_be_unique() {
    let dir = test_dir();
    let instance = dir.path().join("versions/1.20.1");
    let mut tx = InstallTransaction::begin(&instance).await.unwrap();
    tx.stage_json("one.json", &json!({"id": 1})).await.unwrap();
    let error = tx
        .stage_json("two.json", &json!({"id": 2}))
        .await
        .unwrap_err();
    assert!(matches!(error, StorageError::TransactionState { .. }));
}

#[tokio::test]
async fn recover_preserves_a_legacy_backup_without_recorded_identity_or_digest() {
    let dir = test_dir();
    let versions = dir.path().join("versions");
    let instance = std::path::absolute(versions.join("1.20.1")).unwrap();
    fs::create_dir_all(instance.join("libraries"))
        .await
        .unwrap();
    fs::write(instance.join("libraries/a.jar"), b"new-a")
        .await
        .unwrap();

    let state_dir = instance.join(".ylmcl");
    fs::create_dir_all(&state_dir).await.unwrap();
    let staging = state_dir.join(".ylmcl-txn-crash");
    fs::create_dir_all(staging.join("backup/libraries"))
        .await
        .unwrap();
    fs::create_dir_all(staging.join(".applied/libraries"))
        .await
        .unwrap();
    fs::write(
        staging.join(".applied/libraries/a.jar"),
        serde_json::to_vec(&json!({"sha1": sha1_hex(b"new-a"), "existed": true})).unwrap(),
    )
    .await
    .unwrap();
    fs::write(staging.join("backup/libraries/a.jar"), b"old")
        .await
        .unwrap();
    let manifest = json!({
        "version": 1,
        "id": "crash",
        "target_root": instance,
        "marker": "1.20.1.json",
        "entries": [
            {"relative": "libraries/a.jar", "sha1": sha1_hex(b"new-a"), "size": 5, "is_marker": false},
            {"relative": "1.20.1.json", "sha1": sha1_hex(b"{}"), "size": 2, "is_marker": true}
        ],
        "state": "Applying"
    });
    fs::write(
        staging.join(MANIFEST_FILE_NAME),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .await
    .unwrap();

    let report = InstallTransaction::recover(&state_dir).await.unwrap();
    assert_eq!(report.rolled_back, 0);
    assert_eq!(report.skipped, 1);
    assert_eq!(
        fs::read(instance.join("libraries/a.jar")).await.unwrap(),
        b"new-a"
    );
    assert!(!instance.join("1.20.1.json").exists());
    assert_eq!(
        transaction_dirs(&instance.join(".ylmcl")),
        vec![staging.clone()]
    );
    assert_eq!(
        fs::read(staging.join("backup/libraries/a.jar"))
            .await
            .unwrap(),
        b"old"
    );
}

#[tokio::test]
async fn recover_leaves_a_correct_target_that_was_never_applied() {
    let dir = test_dir();
    let versions = dir.path().join("versions");
    let instance = std::path::absolute(versions.join("1.20.1")).unwrap();
    fs::create_dir_all(&instance).await.unwrap();
    fs::write(instance.join("client.jar"), b"already-correct")
        .await
        .unwrap();

    let state_dir = instance.join(".ylmcl");
    fs::create_dir_all(&state_dir).await.unwrap();
    let staging = state_dir.join(".ylmcl-txn-never-applied");
    fs::create_dir_all(staging.join(STAGED_FILES_DIR_NAME))
        .await
        .unwrap();
    let manifest = json!({
        "version": 1,
        "id": "never-applied",
        "target_root": instance,
        "marker": null,
        "entries": [
            {"relative": "client.jar", "sha1": sha1_hex(b"already-correct"), "size": 15, "is_marker": false}
        ],
        "state": "Applying"
    });
    fs::write(
        staging.join(MANIFEST_FILE_NAME),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .await
    .unwrap();

    let report = InstallTransaction::recover(&state_dir).await.unwrap();
    assert_eq!(report.cleaned, 1);
    assert_eq!(report.rolled_back, 0);
    assert_eq!(
        fs::read(instance.join("client.jar")).await.unwrap(),
        b"already-correct"
    );
    assert!(transaction_dirs(&instance.join(".ylmcl")).is_empty());
}

#[tokio::test]
async fn recover_skips_manifest_path_traversal_without_touching_anything() {
    let dir = test_dir();
    let versions = dir.path().join("versions");
    let instance = std::path::absolute(versions.join("1.20.1")).unwrap();
    let state_dir = instance.join(".ylmcl");
    fs::create_dir_all(&state_dir).await.unwrap();
    let staging = state_dir.join(".ylmcl-txn-traversal");
    fs::create_dir_all(&staging).await.unwrap();
    let manifest = json!({
        "version": 1,
        "id": "traversal",
        "target_root": instance,
        "marker": null,
        "entries": [
            {"relative": "../../evil.txt", "sha1": sha1_hex(b"evil"), "size": 4, "is_marker": false}
        ],
        "state": "Applying"
    });
    fs::write(
        staging.join(MANIFEST_FILE_NAME),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .await
    .unwrap();

    let report = InstallTransaction::recover(&state_dir).await.unwrap();
    assert_eq!(report.skipped, 1);
    assert!(matches!(
        &report.outcomes[0],
        RecoveryOutcome::Skipped { reason, .. } if reason.contains("unsafe entry")
    ));
    assert!(!dir.path().join("evil.txt").exists());
    assert!(!instance.join("evil.txt").exists());
    assert!(
        staging.exists(),
        "the unusable transaction is kept for quarantine, not deleted"
    );
}

#[tokio::test]
async fn recover_skips_a_manifest_whose_target_root_is_outside_the_parent() {
    let dir = test_dir();
    let versions = dir.path().join("versions");
    let instance = std::path::absolute(versions.join("1.20.1")).unwrap();
    let state_dir = instance.join(".ylmcl");
    fs::create_dir_all(&state_dir).await.unwrap();
    let staging = state_dir.join(".ylmcl-txn-escape");
    fs::create_dir_all(&staging).await.unwrap();
    let manifest = json!({
        "version": 1,
        "id": "escape",
        "target_root": dir.path().join("elsewhere"),
        "marker": null,
        "entries": [],
        "state": "Applying"
    });
    fs::write(
        staging.join(MANIFEST_FILE_NAME),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .await
    .unwrap();

    let report = InstallTransaction::recover(&state_dir).await.unwrap();
    assert_eq!(report.skipped, 1);
    assert!(staging.exists());
}

#[tokio::test]
async fn stage_part_renames_the_part_into_staging_and_commits() {
    let dir = test_dir();
    let versions = dir.path().join("versions");
    let instance = versions.join("1.20.1");
    let part = dir.path().join(format!("client.jar{PART_SUFFIX}"));
    fs::write(&part, b"part-bytes").await.unwrap();

    let mut tx = InstallTransaction::begin(&instance).await.unwrap();
    tx.stage_part("client.jar", &part, integrity(b"part-bytes"))
        .await
        .unwrap();

    assert!(!part.exists());
    assert!(!instance.join("client.jar").exists());
    tx.stage_json("1.20.1.json", &json!({"id": "1.20.1"}))
        .await
        .unwrap();
    tx.commit_retained().await.unwrap().cleanup().await.unwrap();
    assert_eq!(
        fs::read(instance.join("client.jar")).await.unwrap(),
        b"part-bytes"
    );
    assert!(transaction_dirs(&instance.join(".ylmcl")).is_empty());
}

#[tokio::test]
async fn stage_part_discards_a_part_with_a_bad_checksum() {
    let dir = test_dir();
    let instance = dir.path().join("versions/1.20.1");
    let part = dir.path().join(format!("client.jar{PART_SUFFIX}"));
    fs::write(&part, b"tampered").await.unwrap();

    let mut tx = InstallTransaction::begin(&instance).await.unwrap();
    let error = tx
        .stage_part("client.jar", &part, integrity(b"expected"))
        .await
        .unwrap_err();

    assert!(matches!(error, StorageError::ChecksumMismatch { .. }));
    assert!(!part.exists());
    assert!(!instance.join("client.jar").exists());
}

#[tokio::test]
async fn stage_part_discards_a_part_with_a_bad_size() {
    let dir = test_dir();
    let instance = dir.path().join("versions/1.20.1");
    let part = dir.path().join(format!("client.jar{PART_SUFFIX}"));
    fs::write(&part, b"short").await.unwrap();

    let mut tx = InstallTransaction::begin(&instance).await.unwrap();
    let error = tx
        .stage_part("client.jar", &part, integrity(b"longer"))
        .await
        .unwrap_err();

    assert!(matches!(error, StorageError::SizeMismatch { .. }));
    assert!(!part.exists());
    assert!(!instance.join("client.jar").exists());
}

#[tokio::test]
async fn stage_part_requires_a_checksum_and_keeps_the_part_for_a_retry() {
    let dir = test_dir();
    let instance = dir.path().join("versions/1.20.1");
    let part = dir.path().join(format!("client.jar{PART_SUFFIX}"));
    fs::write(&part, b"part-bytes").await.unwrap();

    let mut tx = InstallTransaction::begin(&instance).await.unwrap();
    let error = tx
        .stage_part("client.jar", &part, Integrity::None)
        .await
        .unwrap_err();

    assert!(matches!(error, StorageError::MissingChecksum { .. }));
    assert!(part.exists());
    assert!(!instance.join("client.jar").exists());
}

#[tokio::test]
async fn recover_restores_legacy_removal_only_when_the_backup_matches_its_digest() {
    for trusted in [false, true] {
        let dir = test_dir();
        let root = std::path::absolute(dir.path()).unwrap();
        let state = root.join(".ylmcl");
        let transaction = state.join(".ylmcl-txn-old-removal");
        let file = transaction.join("backup/stale.jar");
        fs::create_dir_all(file.parent().unwrap()).await.unwrap();
        fs::write(&file, if trusted { b"original" } else { b"modified" })
            .await
            .unwrap();
        fs::write(transaction.join(MANIFEST_FILE_NAME), json!({
            "version": 3, "id": "old-removal", "target_root": root, "marker":"receipt.json",
            "entries": [{"relative":"stale.jar","sha1":sha1_hex(b"original"),"size":0,"remove":true,"is_marker":false}],
            "state":"Applying"
        }).to_string()).await.unwrap();
        let report = InstallTransaction::recover(&state).await.unwrap();
        assert_eq!(report.skipped, usize::from(!trusted), "{report:?}");
        assert_eq!(report.rolled_back, usize::from(trusted));
        if trusted {
            assert_eq!(fs::read(root.join("stale.jar")).await.unwrap(), b"original");
        } else {
            assert_eq!(fs::read(&file).await.unwrap(), b"modified");
            assert!(!root.join("stale.jar").exists());
        }
    }
}

#[tokio::test]
async fn recovery_never_claims_an_unidentified_folder_or_another_transactions_receipt() {
    let temp = test_dir();
    let root = temp.path().canonicalize().unwrap();
    let state = root.join(".ylmcl");
    let unrecognized = state.join(".ylmcl-txn-old-copy");
    let unknown = state.join(".ylmcl-txn-42-123-1");
    let other = state.join(".ylmcl-txn-restored");
    for dir in [&unrecognized, &unknown, &other] {
        fs::create_dir_all(dir.join("files")).await.unwrap();
        fs::write(dir.join("files/personal.toml"), b"keep")
            .await
            .unwrap();
    }
    fs::create_dir_all(unknown.join("saves/One")).await.unwrap();
    fs::write(unknown.join("saves/One/level.dat"), b"world")
        .await
        .unwrap();
    fs::write(other.join(MANIFEST_FILE_NAME),json!({
        "version":4,"id":"other","target_root":root,"entries":[],"state":"Committed","marker":null
    }).to_string()).await.unwrap();
    let transaction = InstallTransaction::begin(&root).await.unwrap();
    drop(transaction);
    let report = InstallTransaction::recover(&state).await.unwrap();
    assert_eq!((report.cleaned, report.skipped), (1, 3), "{report:?}");
    for dir in [&unrecognized, &unknown, &other] {
        assert_eq!(
            fs::read(dir.join("files/personal.toml")).await.unwrap(),
            b"keep"
        );
    }
    assert_eq!(
        fs::read(unknown.join("saves/One/level.dat")).await.unwrap(),
        b"world"
    );
}

#[tokio::test]
async fn abort_leaves_a_replacement_directory_alone() {
    let temp = test_dir();
    let root = temp.path().canonicalize().unwrap();
    let tx = InstallTransaction::begin(&root).await.unwrap();
    let stage = root.join(".ylmcl").join(format!(".ylmcl-txn-{}", tx.id()));
    fs::rename(&stage, root.join("moved")).await.unwrap();
    fs::create_dir(&stage).await.unwrap();
    fs::write(stage.join("options.txt"), b"mine").await.unwrap();
    assert!(tx.abort().await.is_err());
    assert!(!stage.join(MANIFEST_FILE_NAME).exists());
    assert_eq!(fs::read(stage.join("options.txt")).await.unwrap(), b"mine");
}
