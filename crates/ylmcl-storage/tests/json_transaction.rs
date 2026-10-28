use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tempfile::{tempdir_in, TempDir};
use tokio::fs;
use ylmcl_storage::error::StorageError;
use ylmcl_storage::json::JsonTransaction;

fn test_dir() -> TempDir {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
    std::fs::create_dir_all(&base).unwrap();
    tempdir_in(base).unwrap()
}

fn tmp_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            if path.extension().and_then(|value| value.to_str()) == Some("tmp") {
                Some(path)
            } else {
                None
            }
        })
        .collect()
}

#[tokio::test]
async fn commit_replaces_json_and_rollback_restores_the_original() {
    let dir = test_dir();
    let path = dir.path().join("instance.json");
    fs::write(&path, br#"{"name":"old","count":1}"#)
        .await
        .unwrap();

    let mut tx = JsonTransaction::<Value>::begin(&path).await.unwrap();
    tx.stage(&json!({"name": "new", "count": 2})).unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).await.unwrap()).unwrap(),
        json!({"name": "new", "count": 2})
    );

    tx.rollback().await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).await.unwrap()).unwrap(),
        json!({"name": "old", "count": 1})
    );
    assert!(tmp_files(dir.path()).is_empty());
}

#[tokio::test]
async fn commit_creates_a_new_json_and_rollback_removes_it() {
    let dir = test_dir();
    let path = dir.path().join("created.json");

    let mut tx = JsonTransaction::<Value>::begin(&path).await.unwrap();
    tx.stage(&json!({"created": true})).unwrap();
    tx.commit().await.unwrap();
    assert!(path.exists());

    tx.rollback().await.unwrap();
    assert!(!path.exists());
}

#[tokio::test]
async fn invalid_existing_json_is_rejected_without_overwriting_it() {
    let dir = test_dir();
    let path = dir.path().join("broken.json");
    fs::write(&path, b"{not json").await.unwrap();

    let error = JsonTransaction::<Value>::begin(&path).await.unwrap_err();
    assert!(matches!(error, StorageError::Json { .. }));
    assert_eq!(fs::read(&path).await.unwrap(), b"{not json");
}

#[tokio::test]
async fn staging_without_commit_never_touches_the_target() {
    let dir = test_dir();
    let path = dir.path().join("settings.json");
    fs::write(&path, br#"{"value":"old"}"#).await.unwrap();

    {
        let mut tx = JsonTransaction::<Value>::begin(&path).await.unwrap();
        tx.stage(&json!({"value": "new"})).unwrap();
    }

    assert_eq!(fs::read(&path).await.unwrap(), br#"{"value":"old"}"#);
    assert!(tmp_files(dir.path()).is_empty());
}

#[tokio::test]
async fn commit_twice_is_rejected() {
    let dir = test_dir();
    let path = dir.path().join("twice.json");
    let mut tx = JsonTransaction::<Value>::begin(&path).await.unwrap();
    tx.stage(&json!({"a": 1})).unwrap();
    tx.commit().await.unwrap();
    let error = tx.commit().await.unwrap_err();
    assert!(matches!(error, StorageError::TransactionState { .. }));
}
