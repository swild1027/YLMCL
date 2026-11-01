use serde_json::json;
use ylmcl_storage::{
    sha1_hex, state_dir_for, transaction_commit_state, CommitState, InstallTransaction, Integrity,
};

fn temp_dir() -> tempfile::TempDir {
    let base =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/storage");
    std::fs::create_dir_all(&base).unwrap();
    tempfile::tempdir_in(&base).unwrap()
}

#[tokio::test]
async fn committed_evidence_survives_receipt_drop_until_explicit_recovery() {
    let root = temp_dir();
    let mut transaction = InstallTransaction::begin(root.path()).await.unwrap();
    let id = transaction.id().to_string();
    transaction
        .stage_json("version.json", &json!({"id":"fixed"}))
        .await
        .unwrap();
    let receipt = transaction.commit_retained().await.unwrap();
    drop(receipt);
    assert_eq!(
        transaction_commit_state(&state_dir_for(root.path()), &id).unwrap(),
        Some(CommitState::Committed)
    );
    InstallTransaction::recover(state_dir_for(root.path()))
        .await
        .unwrap();
    assert!(root.path().join("version.json").is_file());
    assert_eq!(
        transaction_commit_state(&state_dir_for(root.path()), &id).unwrap(),
        None
    );
}

#[tokio::test]
async fn a_same_size_modified_cache_copy_is_not_trusted() {
    let root = temp_dir();
    let mut transaction = InstallTransaction::begin(root.path()).await.unwrap();
    let part = root.path().join("corrupt.part");
    tokio::fs::write(&part, b"evil").await.unwrap();
    let integrity = Integrity::sha1(sha1_hex(b"good"), Some(4)).unwrap();
    assert!(transaction
        .stage_part_verified("client.jar", &part, integrity)
        .await
        .is_err());
    assert!(!root.path().join("client.jar").exists());
}
