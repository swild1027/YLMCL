use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::time::timeout;

use crate::atomic::{absolute_path, io_error, AtomicFile};
use crate::checksum::Integrity;
use crate::error::StorageError;

const COPY_BUFFER: usize = 64 * 1024;

/// Transport-independent download controls. The caller owns the HTTP client;
/// this layer only guarantees that bytes never become visible until the
/// declared SHA-1 and size match.
#[derive(Clone, Debug)]
pub struct DownloadOptions {
    /// Maximum time to wait for a single chunk. Exceeding it aborts the temp
    /// file and reports NetworkTimeout.
    pub idle_timeout: Duration,
    /// Cooperative cancellation checked between chunks.
    pub cancel: Option<Arc<AtomicBool>>,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            idle_timeout: Duration::from_secs(30),
            cancel: None,
        }
    }
}

/// Stream one artifact into a same-directory temporary file, then publish it
/// atomically after size and SHA-1 verification. On any error the temporary
/// file is removed and an existing target is left untouched.
pub async fn fetch_to_atomic<R: AsyncRead + Unpin>(
    target: impl AsRef<Path>,
    integrity: Integrity,
    reader: &mut R,
    options: &DownloadOptions,
) -> Result<u64, StorageError> {
    let target = absolute_path(target.as_ref())?;
    if integrity.expected_sha1().is_none() {
        return Err(StorageError::MissingChecksum { target });
    }
    if is_cancelled(options) {
        return Err(StorageError::Cancelled { target });
    }

    let mut file = AtomicFile::create(&target, integrity).await?;
    let mut total = 0_u64;
    let mut buffer = vec![0_u8; COPY_BUFFER];
    loop {
        if is_cancelled(options) {
            return Err(discard(file, StorageError::Cancelled { target }).await);
        }

        let wait_started = Instant::now();
        let read = match timeout(options.idle_timeout, reader.read(&mut buffer)).await {
            Ok(Ok(0)) => break,
            Ok(Ok(read)) => read,
            Ok(Err(source)) => {
                let error = io_error("read_download", &target, source);
                return Err(discard(file, error).await);
            }
            Err(_) => {
                let error = StorageError::NetworkTimeout {
                    url: target.display().to_string(),
                    elapsed_ms: wait_started.elapsed().as_millis() as u64,
                };
                return Err(discard(file, error).await);
            }
        };

        if let Err(error) = file.write_all(&buffer[..read]).await {
            return Err(discard(file, error).await);
        }
        total += read as u64;
    }

    file.commit().await?;
    Ok(total)
}

fn is_cancelled(options: &DownloadOptions) -> bool {
    options
        .cancel
        .as_ref()
        .map(|flag| flag.load(Ordering::Relaxed))
        .unwrap_or(false)
}

async fn discard(file: AtomicFile, error: StorageError) -> StorageError {
    match file.abort().await {
        Ok(()) => error,
        Err(abort_error) => abort_error,
    }
}
