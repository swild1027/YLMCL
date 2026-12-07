use std::path::{Path, PathBuf};

use tempfile::{tempdir_in, TempDir};
use tokio::fs;
use ylmcl_storage::atomic::AtomicFile;
use ylmcl_storage::checksum::{sha1_hex, ExpectedSha1};
use ylmcl_storage::error::StorageError;
use ylmcl_storage::Integrity;

fn test_dir() -> TempDir {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
    std::fs::create_dir_all(&base).unwrap();
    tempdir_in(base).unwrap()
}

fn digest(bytes: &[u8]) -> Integrity {
    Integrity::Sha1(ExpectedSha1::new(sha1_hex(bytes), Some(bytes.len() as u64)).unwrap())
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
async fn commit_replaces_an_old_file_completely() {
    let dir = test_dir();
    let target = dir.path().join("client.jar");
    fs::write(&target, b"old").await.unwrap();

    let mut file = AtomicFile::create(&target, digest(b"new")).await.unwrap();
    file.write_all(b"new").await.unwrap();
    file.commit().await.unwrap();

    assert_eq!(fs::read(&target).await.unwrap(), b"new");
    assert!(tmp_files(dir.path()).is_empty());
}

#[tokio::test]
async fn checksum_mismatch_keeps_the_old_file_and_removes_the_temp() {
    let dir = test_dir();
    let target = dir.path().join("client.jar");
    fs::write(&target, b"old").await.unwrap();

    let expected = Integrity::Sha1(ExpectedSha1::new(sha1_hex(b"other"), None).unwrap());
    let mut file = AtomicFile::create(&target, expected).await.unwrap();
    file.write_all(b"new").await.unwrap();
    let error = file.commit().await.unwrap_err();

    assert!(matches!(error, StorageError::ChecksumMismatch { .. }));
    assert_eq!(fs::read(&target).await.unwrap(), b"old");
    assert!(tmp_files(dir.path()).is_empty());
}

#[tokio::test]
async fn size_mismatch_keeps_the_old_file_and_removes_the_temp() {
    let dir = test_dir();
    let target = dir.path().join("client.jar");
    fs::write(&target, b"old").await.unwrap();

    let expected = Integrity::Sha1(ExpectedSha1::new(sha1_hex(b"toolong"), Some(3)).unwrap());
    let mut file = AtomicFile::create(&target, expected).await.unwrap();
    let error = file.write_all(b"toolong").await.unwrap_err();

    assert!(matches!(error, StorageError::SizeMismatch { .. }));
    drop(file);
    assert_eq!(fs::read(&target).await.unwrap(), b"old");
    assert!(tmp_files(dir.path()).is_empty());
}

#[tokio::test]
async fn temp_file_lives_beside_the_target_not_in_the_system_temp_dir() {
    let dir = test_dir();
    let root = fs::canonicalize(dir.path()).await.unwrap();
    let target = root.join("nested").join("client.jar");
    let file = AtomicFile::create(&target, digest(b"new")).await.unwrap();

    assert_eq!(file.temp_path().parent(), target.parent());
    assert!(file.temp_path().starts_with(&root));
    file.abort().await.unwrap();
    assert!(tmp_files(dir.path().join("nested").as_path()).is_empty());
}

#[tokio::test]
async fn concurrent_writers_leave_one_complete_file_without_mixing_bytes() {
    let dir = test_dir();
    let target = dir.path().join("client.jar");

    let a = async {
        let mut file = AtomicFile::create(&target, digest(b"AAAA")).await.unwrap();
        file.write_all(b"AA").await.unwrap();
        file.write_all(b"AA").await.unwrap();
        file.commit().await
    };
    let b = async {
        let mut file = AtomicFile::create(&target, digest(b"BBBB")).await.unwrap();
        file.write_all(b"BBBB").await.unwrap();
        file.commit().await
    };
    let (left, right) = tokio::join!(a, b);
    left.unwrap();
    right.unwrap();

    let content = fs::read(&target).await.unwrap();
    assert!(content == b"AAAA" || content == b"BBBB");
    assert!(tmp_files(dir.path()).is_empty());
}

#[cfg(windows)]
#[tokio::test]
async fn abort_reports_a_sharing_violation_instead_of_claiming_cleanup() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = test_dir();
    let target = dir.path().join("client.jar");
    fs::write(&target, b"old").await.unwrap();
    let file = AtomicFile::create(&target, Integrity::None).await.unwrap();
    let temp = file.temp_path().to_path_buf();
    // Allow the writer, but withhold FILE_SHARE_DELETE to reject the unlink.
    let hold = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x01 | 0x02)
        .open(&temp)
        .unwrap();
    let error = file.abort().await.unwrap_err();
    assert!(matches!(
        error,
        StorageError::Io {
            op: "remove_temp",
            ..
        }
    ));
    assert_eq!(fs::read(&target).await.unwrap(), b"old");
    drop(hold);
    fs::remove_file(temp).await.unwrap();
}
