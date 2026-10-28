use std::io::Cursor;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use tempfile::{tempdir_in, TempDir};
use tokio::fs;
use tokio::io::{AsyncRead, ReadBuf};
use ylmcl_storage::checksum::{sha1_hex, ExpectedSha1};
use ylmcl_storage::download::{fetch_to_atomic, DownloadOptions};
use ylmcl_storage::error::StorageError;
use ylmcl_storage::Integrity;

fn test_dir() -> TempDir {
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
    std::fs::create_dir_all(&base).unwrap();
    tempdir_in(base).unwrap()
}

fn integrity(bytes: &[u8]) -> Integrity {
    Integrity::Sha1(ExpectedSha1::new(sha1_hex(bytes), Some(bytes.len() as u64)).unwrap())
}

struct PendingRead;

impl AsyncRead for PendingRead {
    fn poll_read(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        _buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Poll::Pending
    }
}

fn leftover_temps(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.starts_with(".ylmcl-") && name.ends_with(".tmp"))
                .unwrap_or(false)
            {
                Some(path)
            } else {
                None
            }
        })
        .collect()
}

#[tokio::test]
async fn downloads_verified_bytes_and_removes_the_temp_file() {
    let dir = test_dir();
    let target = dir.path().join("client.jar");
    let mut source = Cursor::new(b"client-bytes".to_vec());
    let written = fetch_to_atomic(
        &target,
        integrity(b"client-bytes"),
        &mut source,
        &DownloadOptions::default(),
    )
    .await
    .unwrap();

    assert_eq!(written, 12);
    assert_eq!(fs::read(&target).await.unwrap(), b"client-bytes");
    assert!(leftover_temps(dir.path()).is_empty());
}

#[tokio::test]
async fn checksum_mismatch_keeps_the_previous_file_untouched() {
    let dir = test_dir();
    let target = dir.path().join("client.jar");
    fs::write(&target, b"old").await.unwrap();
    let mut source = Cursor::new(b"wrong".to_vec());
    let error = fetch_to_atomic(
        &target,
        integrity(b"other"),
        &mut source,
        &DownloadOptions::default(),
    )
    .await
    .unwrap_err();

    assert!(matches!(error, StorageError::ChecksumMismatch { .. }));
    assert_eq!(fs::read(&target).await.unwrap(), b"old");
    assert!(leftover_temps(dir.path()).is_empty());
}

#[tokio::test]
async fn missing_sha1_is_rejected_before_writing() {
    let dir = test_dir();
    let target = dir.path().join("client.jar");
    let mut source = Cursor::new(b"client-bytes".to_vec());
    let error = fetch_to_atomic(
        &target,
        Integrity::None,
        &mut source,
        &DownloadOptions::default(),
    )
    .await
    .unwrap_err();

    assert!(matches!(error, StorageError::MissingChecksum { .. }));
    assert!(!target.exists());
}

#[tokio::test]
async fn a_stalled_read_times_out_without_publishing_the_file() {
    let dir = test_dir();
    let target = dir.path().join("client.jar");
    let options = DownloadOptions {
        idle_timeout: Duration::from_millis(20),
        ..DownloadOptions::default()
    };
    let error = fetch_to_atomic(
        &target,
        integrity(b"client-bytes"),
        &mut PendingRead,
        &options,
    )
    .await
    .unwrap_err();

    assert!(matches!(error, StorageError::NetworkTimeout { .. }));
    assert!(!target.exists());
    assert!(leftover_temps(dir.path()).is_empty());
}

#[tokio::test]
async fn a_preexisting_cancel_flag_stops_before_reading() {
    let dir = test_dir();
    let target = dir.path().join("client.jar");
    let cancel = Arc::new(AtomicBool::new(true));
    let options = DownloadOptions {
        cancel: Some(cancel),
        ..DownloadOptions::default()
    };
    let mut source = Cursor::new(b"client-bytes".to_vec());
    let error = fetch_to_atomic(&target, integrity(b"client-bytes"), &mut source, &options)
        .await
        .unwrap_err();

    assert!(matches!(error, StorageError::Cancelled { .. }));
    assert!(!target.exists());
    assert!(leftover_temps(dir.path()).is_empty());
}

#[tokio::test]
async fn a_cancel_flag_set_between_chunks_stops_the_download() {
    let dir = test_dir();
    let target = dir.path().join("client.jar");
    let cancel = Arc::new(AtomicBool::new(false));
    let mut source = CancelAfterFirstChunk {
        cancel: cancel.clone(),
        sent: false,
    };
    let options = DownloadOptions {
        cancel: Some(cancel),
        ..DownloadOptions::default()
    };
    let error = fetch_to_atomic(&target, integrity(b"client-bytes"), &mut source, &options)
        .await
        .unwrap_err();

    assert!(matches!(error, StorageError::Cancelled { .. }));
    assert!(!target.exists());
    assert!(leftover_temps(dir.path()).is_empty());
}

struct CancelAfterFirstChunk {
    cancel: Arc<AtomicBool>,
    sent: bool,
}

impl AsyncRead for CancelAfterFirstChunk {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        if self.sent {
            return Poll::Pending;
        }
        self.sent = true;
        self.cancel.store(true, Ordering::SeqCst);
        buf.put_slice(b"partial");
        Poll::Ready(Ok(()))
    }
}
