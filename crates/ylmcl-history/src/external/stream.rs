//! Feed a canonical file tree to rustic without unpacking a full ZIP.
//! A single producer owns the pinned archive. Only active reads request a
//! member, so rustic can read files in parallel without sharing seek offsets.
use super::*;
use rustic_core::repofile::{Metadata, Node, NodeType};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
type Frame = io::Result<Vec<u8>>;
type Request = (usize, SyncSender<Frame>);
struct Pipe {
    rx: Receiver<Frame>,
    bytes: io::Cursor<Vec<u8>>,
    done: bool,
}
impl Read for Pipe {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if b.is_empty() || self.done {
            return Ok(0);
        }
        let n = self.bytes.read(b)?;
        if n != 0 {
            return Ok(n);
        }
        let data = self.rx.recv().map_err(|_| io::ErrorKind::UnexpectedEof)??;
        self.done = data.is_empty();
        self.bytes = io::Cursor::new(data);
        self.bytes.read(b)
    }
}
#[derive(Clone)]
struct Open {
    index: usize,
    tx: Sender<Request>,
}
impl ReadSourceOpen for Open {
    type Reader = Pipe;
    fn open(self) -> RusticResult<Pipe> {
        let (tx, rx) = mpsc::sync_channel(3);
        self.tx
            .send((self.index, tx))
            .map_err(|_| RusticError::new(ErrorKind::InputOutput, "ZIP reader stopped"))?;
        Ok(Pipe {
            rx,
            bytes: io::Cursor::default(),
            done: false,
        })
    }
}
struct Source {
    entries: Vec<(PathBuf, Node, Option<Open>)>,
    bytes: u64,
}
impl ReadSource for Source {
    type Open = Open;
    type Iter = std::vec::IntoIter<RusticResult<ReadSourceEntry<Open>>>;
    fn size(&self) -> RusticResult<Option<u64>> {
        Ok(Some(self.bytes))
    }
    fn entries(&self) -> Self::Iter {
        self.entries
            .iter()
            .map(|(path, node, open)| {
                Ok(ReadSourceEntry {
                    path: path.clone(),
                    node: node.clone(),
                    open: open.clone(),
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
    }
}
fn produce(mut zip: archive::Archive, requests: Receiver<Request>) {
    for (index, tx) in requests {
        let mut read = || -> Result<()> {
            let mut file = zip.by_index(index).map_err(err)?;
            let mut remaining = file.size();
            loop {
                let mut buf = vec![0; 65536];
                let n = file.read(&mut buf).map_err(err)?;
                remaining = remaining.checked_sub(n as u64).ok_or("解压超限")?;
                if n == 0 && remaining != 0 {
                    return Err("ZIP 提前结束".into());
                }
                buf.truncate(n);
                if tx.send(Ok(buf)).is_err() || n == 0 {
                    break;
                }
            }
            Ok(())
        };
        if let Err(e) = read() {
            let _ = tx.send(Err(io::Error::other(e)));
        }
    }
}
pub(super) fn capture(store: &Store, v: &Verified, record: Record) -> Result<()> {
    let path = &v.source.path;
    match v.source.kind {
        Kind::Zip => {
            let zip = archive::checked_zip(path, &v.proof)?;
            let (tx, rx) = mpsc::channel();
            let base = PathBuf::from("payload");
            let entries = v
                .members
                .iter()
                .map(|(p, m)| {
                    let node = Node::new_node(
                        p.file_name().unwrap(),
                        if m.dir { NodeType::Dir } else { NodeType::File },
                        Metadata {
                            size: m.size,
                            mode: Some(if m.dir { 0o755 } else { 0o644 }),
                            ..Default::default()
                        },
                    );
                    (
                        base.join(p),
                        node,
                        m.index.map(|index| Open {
                            index,
                            tx: tx.clone(),
                        }),
                    )
                })
                .collect();
            drop(tx);
            let mut opts = BackupOptions::default().as_path(PathBuf::from("world"));
            opts.parent_opts.force = true;
            let seed = SnapshotOptions::default()
                .label(format!("ylmcl-player-draft:{}", record.event))
                .to_snapshot()
                .map_err(err)?;
            let repo = local_repository(store.path())?
                .open(&Credentials::Masterkey(store.repo.key()))
                .map_err(err)?
                .to_indexed_ids()
                .map_err(err)?;
            let worker = std::thread::Builder::new()
                .name("history-zip".into())
                .spawn(move || produce(zip, rx))
                .map_err(err)?;
            let snap = repo
                .archive(
                    &opts,
                    &Source {
                        entries,
                        bytes: v.bytes,
                    },
                    seed,
                    &[base],
                )
                .map_err(err);
            worker.join().map_err(|_| "归档读取中断")?;
            store.commit(snap?, record, || Ok(()))
        }
        Kind::Folder => store.capture(path, record, || {
            let again = v.source.inspect("")?;
            if again.hash != v.hash || again.proof != v.proof {
                return Err("外部目录已变化".into());
            }
            Ok(())
        }),
        Kind::Tar => {
            let temp = tempfile::tempdir().map_err(err)?;
            let stage = temp.path().join("payload");
            v.export(&stage, "")?;
            store.capture(&stage, record, || Ok(()))
        }
        _ => Err("已有备份库只能从原位置打开。".into()),
    }
}
