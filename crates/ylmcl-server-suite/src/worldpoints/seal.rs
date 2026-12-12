//! Verify the agent's frozen cut during rustic's own read, including after a restart.
//! This is integrity within the private local mailbox, not authentication of an untrusted JVM.
use super::*;
use rustic_core::{LocalSource, ReadSource, ReadSourceEntry, ReadSourceOpen, RusticResult};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read},
    sync::{Arc, Mutex},
};

type Leaves = Arc<Mutex<Vec<[u8; 32]>>>;

pub(super) struct Cut {
    pub at: u64,
    pub origins: String,
    pub scope: assets::Scope,
    metadata: String,
    expected: String,
    leaves: Leaves,
}

impl Cut {
    pub fn load(job: &Path, id: &str) -> Result<Self> {
        let read = |name| forge_preview::marker(job, name);
        let receipt =
            read("save-proof").map_err(|_| "缺少本次保存一致性证据，请保留现场并停服核实。")?;
        let (header, digest) = receipt.rsplit_once(':').ok_or("取点证据格式无效")?;
        let parts: Vec<_> = header.split(':').collect();
        let origins = read("origins")?;
        let count = origins.lines().count();
        if parts.len() != 5
            || parts[0] != "save-v2"
            || parts[1] != id
            || count == 0
            || parts[2].parse::<usize>().ok() != Some(count)
            || parts[3..]
                .iter()
                .any(|s| s.parse::<usize>().map_or(true, |n| n < count))
            || !valid_id(digest, 64)
        {
            return Err("取点证据与请求、维度或世界范围不符".into());
        }
        let stamp = read("captured-ms")?;
        let raw = read("asset-scope")?;
        Ok(Self {
            at: stamp.parse().map_err(err)?,
            metadata: format!("{header}\n{stamp}\n{origins}{raw}\n"),
            origins,
            scope: serde_json::from_str(&raw).map_err(err)?,
            expected: digest.into(),
            leaves: Leaves::default(),
        })
    }

    pub fn source(
        &self,
        opts: &BackupOptions,
        paths: &[PathBuf],
        root: &Path,
    ) -> Result<impl ReadSource<Open = Open, Iter = Entries> + 'static> {
        let inner = LocalSource::new(
            opts.ignore_save_opts,
            &opts.excludes,
            &opts.ignore_filter_opts,
            paths,
        )
        .map_err(err)?;
        let base = paths[0].strip_prefix(root).map_err(err)?;
        self.leaves
            .lock()
            .map_err(err)?
            .push(leaf(base, true).finalize().into());
        Ok(Source {
            inner,
            root: root.into(),
            leaves: self.leaves.clone(),
        })
    }

    pub fn verify(self) -> Result<String> {
        let mut entries = self.leaves.lock().map_err(err)?;
        entries.sort_unstable();
        let mut hash = Sha256::new();
        hash.update(self.metadata.as_bytes());
        for row in entries.iter() {
            hash.update(row);
        }
        if hex::encode(hash.finalize()) != self.expected {
            return Err("固定视图的文件、内容或范围与游戏保存证据不符，未发布回退点。".into());
        }
        let header = self.metadata.lines().next().ok_or("缺少取点范围")?;
        Ok(format!("{header}:{}", self.expected))
    }
}

fn leaf(path: &Path, directory: bool) -> Sha256 {
    Sha256::new()
        .chain_update(path.to_string_lossy().replace('\\', "/").as_bytes())
        .chain_update([0, if directory { b'd' } else { b'f' }])
}

// Preserve rustic's local metadata and traversal, wrapping only the data stream.
// Even a missing empty directory changes the seal. A skipped read cannot certify a file.
struct Source {
    inner: LocalSource,
    root: PathBuf,
    leaves: Leaves,
}

pub(super) struct Open {
    inner: <LocalSource as ReadSource>::Open,
    hash: Sha256,
    leaves: Leaves,
}
type InnerReader = <<LocalSource as ReadSource>::Open as ReadSourceOpen>::Reader;
pub(super) struct Reader {
    inner: InnerReader,
    hash: Sha256,
    leaves: Leaves,
}
pub(super) type Entries = Box<dyn Iterator<Item = RusticResult<ReadSourceEntry<Open>>> + Send>;

impl ReadSource for Source {
    type Open = Open;
    type Iter = Entries;
    fn size(&self) -> RusticResult<Option<u64>> {
        Ok(None)
    }
    fn entries(&self) -> Entries {
        let root = self.root.clone();
        let leaves = self.leaves.clone();
        Box::new(self.inner.entries().map(move |item| {
            let ReadSourceEntry { path, node, open } = item?;
            let relative = path.strip_prefix(&root).map_err(|_| {
                rustic_core::RusticError::new(
                    rustic_core::ErrorKind::InputOutput,
                    "Source outside frozen view",
                )
            })?;
            let hash = leaf(relative, node.is_dir());
            let open = if node.is_dir() {
                leaves
                    .lock()
                    .map_err(|_| {
                        rustic_core::RusticError::new(
                            rustic_core::ErrorKind::InputOutput,
                            "Cannot collect view digest",
                        )
                    })?
                    .push(hash.finalize().into());
                None
            } else {
                open.map(|inner| Open {
                    inner,
                    hash,
                    leaves: leaves.clone(),
                })
            };
            Ok(ReadSourceEntry { path, node, open })
        }))
    }
}

impl ReadSourceOpen for Open {
    type Reader = Reader;
    fn open(self) -> RusticResult<Reader> {
        Ok(Reader {
            inner: self.inner.open()?,
            hash: self.hash,
            leaves: self.leaves,
        })
    }
}
impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        if let Ok(mut rows) = self.leaves.lock() {
            rows.push(self.hash.finalize_reset().into());
        }
    }
}
