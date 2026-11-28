//! Completion-driven staging for bounded small assets. The caller alone publishes the name.
use bytes::Bytes;
use compio::io::AsyncWriteAtExt;
use std::{
    io::{self, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        OnceLock,
    },
};
use tempfile::TempPath;
use tokio::sync::{mpsc, oneshot, SemaphorePermit};

struct Request {
    parent: PathBuf,
    body: Bytes,
    slot: SemaphorePermit<'static>,
    md5: bool,
    reply: oneshot::Sender<io::Result<(TempPath, Option<[u8; 16]>)>>,
}

fn worker() -> io::Result<&'static mpsc::Sender<Request>> {
    static WRITER: OnceLock<io::Result<mpsc::Sender<Request>>> = OnceLock::new();
    WRITER
        .get_or_init(|| {
            let (tx, mut rx) = mpsc::channel::<Request>(128);
            let (started, ready) = std::sync::mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("asset-writer".into())
                .spawn(move || {
                    let runtime = match compio::runtime::Runtime::new() {
                        Ok(runtime) => runtime,
                        Err(error) => {
                            let _ = started.send(Err(error));
                            return;
                        }
                    };
                    let _ = started.send(Ok(()));
                    runtime.block_on(async {
                        let mut batch = Vec::with_capacity(16);
                        while rx.recv_many(&mut batch, 16).await != 0 {
                            let mut sums = [[0u8; 16]; 16];
                            let inputs: Vec<_> = batch
                                .iter()
                                .filter(|r| r.md5)
                                .map(|r| r.body.as_ref())
                                .collect();
                            if !inputs.is_empty() {
                                ylmcl_storage::file_hash::md5_batch(&inputs, &mut sums);
                            }
                            let mut sums = sums.into_iter();
                            for request in batch.drain(..) {
                                let md5 = request
                                    .md5
                                    .then(|| sums.next().expect("one digest per MD5 request"));
                                compio::runtime::spawn(async move {
                                    if !request.reply.is_closed() {
                                        let _slot = request.slot;
                                        let file = stage(request.parent, request.body).await;
                                        let _ = request.reply.send(file.map(|path| (path, md5)));
                                    }
                                })
                                .detach();
                            }
                        }
                    });
                })?;
            ready.recv().map_err(io::Error::other)??;
            Ok(tx)
        })
        .as_ref()
        .map_err(|e| io::Error::new(e.kind(), e.to_string()))
}

async fn stage(parent: PathBuf, body: Bytes) -> io::Result<TempPath> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let path = parent.join(format!(
            ".ylmcl-write-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = match compio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let temp = TempPath::try_from_path(path)?;
        let result = file.write_all_at(body, 0).await.0;
        let sync = if result.is_ok() {
            file.sync_all().await
        } else {
            Ok(())
        };
        file.close().await?;
        result?;
        sync?;
        return Ok(temp);
    }
}

pub(crate) async fn write(
    parent: PathBuf,
    body: Bytes,
    slot: SemaphorePermit<'static>,
    md5: bool,
) -> io::Result<(TempPath, Option<[u8; 16]>)> {
    let Ok(worker) = worker() else {
        // A host can reject the completion driver at startup, for example
        // when io_uring is disabled. Keep the same staged-file contract.
        return write_fallback(parent, body, slot, md5).await;
    };
    let (reply, result) = oneshot::channel();
    worker
        .send(Request {
            parent,
            body,
            slot,
            md5,
            reply,
        })
        .await
        .map_err(io::Error::other)?;
    result.await.map_err(io::Error::other)?
}

async fn write_fallback(
    parent: PathBuf,
    body: Bytes,
    slot: SemaphorePermit<'static>,
    md5: bool,
) -> io::Result<(TempPath, Option<[u8; 16]>)> {
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(&body)?;
        file.as_file().sync_all()?;
        let digest = md5.then(|| {
            let mut out = [[0; 16]; 1];
            ylmcl_storage::file_hash::md5_batch(&[body.as_ref()], &mut out);
            out[0]
        });
        Ok((file.into_temp_path(), digest))
    })
    .await
    .map_err(io::Error::other)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fallback_preserves_the_bytes_and_leaves_publication_to_the_caller() {
        static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let directory = tempfile::tempdir().unwrap();
        let bytes = Bytes::from_static(b"hello");
        let (staged, digest) = write_fallback(
            directory.path().to_owned(),
            bytes.clone(),
            SLOTS.acquire().await.unwrap(),
            true,
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&staged).unwrap().as_slice(), bytes.as_ref());
        assert_eq!(
            hex::encode(digest.unwrap()),
            "5d41402abc4b2a76b9719d911017c592"
        );
        assert_eq!(SLOTS.available_permits(), 1);
        let path = staged.to_path_buf();
        drop(staged);
        assert!(!path.exists());
    }
}
