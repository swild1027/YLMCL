use std::path::{Path, PathBuf};

use tempfile::{tempdir_in, TempDir};
use tokio::fs;
use ylmcl_storage::atomic::AtomicFile;
use ylmcl_storage::checksum::{sha1_hex, ExpectedSha1};
use ylmcl_storage::error::StorageError;
use ylmcl_storage::{write_json_atomic_blocking, Integrity};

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

#[test]
fn a_json_encoder_that_fails_after_writing_does_not_publish_a_prefix() {
    use serde::ser::{Error, SerializeMap};

    struct FailsAfterPrefix;
    impl serde::Serialize for FailsAfterPrefix {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let mut map = serializer.serialize_map(Some(2))?;
            map.serialize_entry("already_written", &"x".repeat(32 * 1024))?;
            Err(S::Error::custom("controlled encoder failure"))
        }
    }

    let dir = test_dir();
    let target = std::path::absolute(dir.path())
        .unwrap()
        .join("settings.json");
    let old = br#"{"previous":true}"#;
    std::fs::write(&target, old).unwrap();
    assert!(matches!(
        write_json_atomic_blocking(&target, &FailsAfterPrefix),
        Err(StorageError::Json { path, .. }) if path == target
    ));
    assert_eq!(std::fs::read(&target).unwrap(), old);
    assert!(tmp_files(dir.path()).is_empty());
}

#[test]
fn json_writing_does_not_recreate_a_missing_parent() {
    let dir = test_dir();
    let missing = dir.path().join("removed-registration");
    assert!(write_json_atomic_blocking(missing.join("settings.json"), &true).is_err());
    assert!(!missing.exists());
}

#[cfg(unix)]
#[test]
fn replacing_private_json_does_not_grant_group_or_other_access() {
    use std::os::unix::fs::PermissionsExt;

    let dir = test_dir();
    let target = dir.path().join("settings.json");
    std::fs::write(&target, b"false").unwrap();
    write_json_atomic_blocking(&target, &true).unwrap();
    let mode = std::fs::metadata(&target).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0);
}

#[cfg(windows)]
#[test]
fn a_locked_json_target_keeps_its_previous_document() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = test_dir();
    let target = std::path::absolute(dir.path())
        .unwrap()
        .join("settings.json");
    write_json_atomic_blocking(&target, &false).unwrap();
    let hold = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&target)
        .unwrap();
    assert!(matches!(
        write_json_atomic_blocking(&target, &true),
        Err(StorageError::AtomicReplace { target: path, .. }) if path == target
    ));
    drop(hold);
    assert_eq!(std::fs::read(&target).unwrap(), b"false");
    assert!(tmp_files(dir.path()).is_empty());
    write_json_atomic_blocking(&target, &true).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"true");
}

#[cfg(windows)]
#[tokio::test]
async fn both_write_paths_keep_supporting_long_windows_paths() {
    use std::os::windows::ffi::OsStrExt;

    let dir = test_dir();
    let folder = std::path::absolute(dir.path())
        .unwrap()
        .join("a".repeat(110))
        .join("b".repeat(110))
        .join("c".repeat(110));
    std::fs::create_dir_all(&folder).unwrap();
    let target = folder.join("settings.json");
    assert!(target.as_os_str().encode_wide().count() > 260);
    write_json_atomic_blocking(&target, &false).unwrap();
    ylmcl_storage::write_atomic(&target, b"true").await.unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"true");
    assert!(tmp_files(&folder).is_empty());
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
#[test]
fn copy_fallback_replaces_only_the_named_link() {
    let area = tempfile::tempdir().unwrap();
    let source = area.path().join("source");
    let target = area.path().join("mod.jar");
    let peer = area.path().join("peer.jar");
    std::fs::write(&source, b"replacement").unwrap();
    std::fs::write(&target, b"old file").unwrap();
    std::fs::hard_link(&target, &peer).unwrap();
    ylmcl_storage::atomic::copy_atomic_blocking(&source, &target).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"replacement");
    assert_eq!(std::fs::read(&peer).unwrap(), b"old file");
    assert_eq!(std::fs::read(&source).unwrap(), b"replacement");
}
