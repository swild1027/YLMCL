//! Completion-driven staging for bounded small assets. The caller alone publishes the name.
use bytes::Bytes;
use compio::io::AsyncWriteAtExt;
use std::{
    io,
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
    let (reply, result) = oneshot::channel();
    worker()?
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
