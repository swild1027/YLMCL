//! Read-only, opt-in donors. Indexing never moves files. Publication always
//! verifies the bytes actually copied against the original distribution digest.
mod zip_spans;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};
use ylmcl_core::material_map::{MaterialChunk, MaterialMap, BLOCK_BYTES, MAX_BLOCK_BYTES};
use ylmcl_storage::{sha1_hex, write_atomic_blocking, FileLease, StorageError};

#[derive(Default, Serialize, Deserialize)]
struct Catalog {
    roots: BTreeMap<PathBuf, Vec<Entry>>,
    maps: BTreeMap<String, MaterialMap>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    path: PathBuf,
    sha1: String,
    size: u64,
    blocks: Vec<MaterialChunk>,
}

#[derive(Clone)]
pub(crate) struct DonorFile {
    pub path: PathBuf,
    pub root: Arc<PathBuf>,
    pub size: u64,
}

impl DonorFile {
    pub async fn open(&self) -> io::Result<tokio::fs::File> {
        let resolved = tokio::fs::canonicalize(&self.path).await?;
        if !resolved.starts_with(self.root.as_path()) {
            return Err(io::Error::other("donor left its registered root"));
        }
        let file = tokio::task::spawn_blocking(move || {
            ylmcl_storage::deployment::open_independent_source(&resolved)
        })
        .await
        .map_err(io::Error::other)??;
        let file = tokio::fs::File::from_std(file);
        let meta = file.metadata().await?;
        if !meta.is_file() || meta.len() != self.size {
            return Err(io::Error::other("donor changed"));
        }
        Ok(file)
    }
}

#[derive(Default)]
pub struct MaterialLookup {
    pub(crate) whole: HashMap<String, Arc<DonorFile>>,
    pub(crate) parts: HashMap<String, (Arc<DonorFile>, u64)>,
    normalized: HashMap<String, (Arc<DonorFile>, u64)>,
    pub(crate) maps: BTreeMap<String, MaterialMap>,
}
impl MaterialLookup {
    fn piece(&self, part: &MaterialChunk) -> Option<(&(Arc<DonorFile>, u64), bool)> {
        if let Some(location) = self.parts.get(&part.sha1) {
            return Some((location, false));
        }
        self.normalized
            .get(&part.zip.as_ref()?.normalized_sha1)
            .map(|location| (location, true))
    }
    pub fn reusable_bytes(&self, sha: &str, size: u64) -> u64 {
        if self.whole.get(sha).is_some_and(|file| file.size == size) {
            return size;
        }
        self.mapped_bytes(sha, size)
    }

    fn mapped_bytes(&self, sha: &str, size: u64) -> u64 {
        self.maps
            .get(sha)
            .filter(|map| map.size == size)
            .map_or(0, |map| {
                let mut reusable = 0u64;
                let mut gaps = 0usize;
                let mut in_gap = false;
                for part in &map.blocks {
                    if self.piece(part).is_some() {
                        reusable += u64::from(part.size);
                        in_gap = false;
                    } else if !in_gap {
                        gaps += 1;
                        in_gap = true;
                    }
                }
                // Do not trade a single transfer for hundreds of tiny round trips.
                if gaps <= 32 && reusable >= size.div_ceil(4) {
                    reusable
                } else {
                    0
                }
            })
    }
}

/// A per-install snapshot of existing object stores. No tree is enumerated.
#[derive(Clone, Debug, Default)]
pub struct AssetObjectSources(Option<Arc<ObjectStores>>);

type Discovery =
    std::sync::LazyLock<InstalledArtifacts, Box<dyn FnOnce() -> InstalledArtifacts + Send + Sync>>;
#[derive(Clone, Default)]
pub struct InstalledArtifacts(Option<Arc<InstalledIndex>>, Option<Arc<Discovery>>);

impl std::fmt::Debug for InstalledArtifacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstalledArtifacts")
            .field("deferred", &self.1.is_some())
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
struct InstalledIndex {
    paths: BTreeMap<ylmcl_storage::FileHash, Vec<InstalledArtifact>>,
    readers: tokio::sync::Semaphore,
}

#[derive(Debug)]
struct InstalledArtifact {
    root: Arc<PathBuf>,
    path: PathBuf,
}

impl InstalledArtifacts {
    /// One optional receipt lookup shared by every actual miss in the batch.
    pub fn deferred(load: impl FnOnce() -> Self + Send + Sync + 'static) -> Self {
        Self(
            None,
            Some(Arc::new(std::sync::LazyLock::new(Box::new(load)))),
        )
    }
    fn resolved(&self) -> &Self {
        self.1.as_deref().map_or(self, |lazy| &**lazy)
    }

    pub fn hint(&self, hash: &ylmcl_storage::FileHash, size: u64) -> Option<PathBuf> {
        self.resolved()
            .0
            .as_ref()?
            .paths
            .get(hash)?
            .iter()
            .find_map(|c| {
                let meta = fs::symlink_metadata(&c.path).ok()?;
                (meta.is_file()
                    && crate::access::ordinary(&meta)
                    && meta.len() == size
                    && c.path.canonicalize().ok()? == c.path)
                    .then(|| c.path.clone())
            })
    }
    /// A discovery hint, not proof the donor still exists or is usable.
    pub fn has_candidate(&self, key: &ylmcl_storage::FileHash) -> bool {
        self.resolved()
            .0
            .as_ref()
            .is_some_and(|index| index.paths.contains_key(key))
    }
    /// Indexed hints from an explicitly registered/install-owned root. The
    /// caller enumerates receipt entries, not files on disk.
    pub fn from_receipts(
        receipts: impl IntoIterator<Item = (PathBuf, Vec<(ylmcl_storage::FileHash, PathBuf)>)>,
    ) -> Self {
        let mut by_sha = BTreeMap::<ylmcl_storage::FileHash, Vec<InstalledArtifact>>::new();
        for (root, entries) in receipts {
            let Ok(root) = std::fs::canonicalize(root) else {
                continue;
            };
            let root = Arc::new(root);
            for (sha, relative) in entries {
                let Ok(sha) = sha.normalized() else { continue };
                if !sha.can_identify_installed_material()
                    || !relative
                        .components()
                        .all(|c| matches!(c, std::path::Component::Normal(_)))
                    || relative.to_str().is_none_or(|r| r.contains(':'))
                    || relative.as_os_str().is_empty()
                {
                    continue;
                }
                let paths = by_sha.entry(sha).or_default();
                let path = root.join(relative);
                if paths.len() < 3 && !paths.iter().any(|p| p.path == path) {
                    paths.push(InstalledArtifact {
                        root: root.clone(),
                        path,
                    });
                }
            }
        }
        Self(
            (!by_sha.is_empty()).then(|| {
                Arc::new(InstalledIndex {
                    paths: by_sha,
                    readers: tokio::sync::Semaphore::new(4),
                })
            }),
            None,
        )
    }
}

#[derive(Debug)]
struct ObjectStores {
    roots: Vec<Arc<PathBuf>>,
    readers: tokio::sync::Semaphore,
}

impl AssetObjectSources {
    pub fn hint(&self, sha: &str, size: Option<u64>) -> Option<PathBuf> {
        let sha = ylmcl_storage::FileHash::sha1(sha).normalized().ok()?.value;
        self.0.as_ref()?.roots.iter().find_map(|root| {
            let path = root.join(&sha[..2]).join(&sha);
            let meta = fs::symlink_metadata(&path).ok()?;
            (meta.is_file()
                && size.is_none_or(|n| meta.len() == n)
                && path.canonicalize().ok()? == path)
                .then_some(path)
        })
    }

    pub fn from_game_dirs(dirs: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut roots = Vec::new();
        // Multiple launcher registrations often share exactly one game
        // directory. Preserve the original preference order and only memoize
        // successful lookups within this single discovery pass.
        let mut accepted = std::collections::HashSet::new();
        for dir in dirs {
            if accepted.contains(&dir) {
                continue;
            }
            let Ok(game) = fs::canonicalize(&dir) else {
                continue;
            };
            let Ok(objects) = fs::canonicalize(game.join("assets/objects")) else {
                continue;
            };
            if objects.starts_with(&game)
                && objects.is_dir()
                && !roots.iter().any(|r: &Arc<PathBuf>| **r == objects)
            {
                accepted.insert(dir);
                roots.push(Arc::new(objects));
            }
        }
        Self((!roots.is_empty()).then(|| {
            Arc::new(ObjectStores {
                roots,
                readers: tokio::sync::Semaphore::new(4),
            })
        }))
    }
}

#[derive(Default)]
pub(crate) struct MaterialTraffic {
    pub bytes: u64,
    pub requests: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct Assembly<'a> {
    pub sha: &'a str,
    pub size: Option<u64>,
    pub maximum: Option<u64>,
    pub source: &'a str,
    pub destination: &'a Path,
}

impl crate::DownloadManager {
    /// Reuse a verified installed donor without requiring a cache directory
    /// or inventing a download URL for an otherwise local acquisition.
    pub async fn copy_installed_material(
        &self,
        sources: &InstalledArtifacts,
        hash: &ylmcl_storage::FileHash,
        size: u64,
        destination: &Path,
    ) -> Result<bool, crate::DownloadError> {
        Ok(self
            .installed_copy(
                sources,
                hash,
                Assembly {
                    sha: &hash.value,
                    size: Some(size),
                    maximum: Some(size),
                    source: "",
                    destination,
                },
                &crate::CancelToken::default(),
            )
            .await?
            .is_some())
    }
    pub(crate) async fn installed_copy(
        &self,
        sources: &InstalledArtifacts,
        expected: &ylmcl_storage::FileHash,
        q: Assembly<'_>,
        token: &crate::CancelToken,
    ) -> Result<Option<crate::DownloadReport>, crate::DownloadError> {
        let resolved;
        let sources = if let Some(hit) = sources.1.as_deref().and_then(std::sync::LazyLock::get) {
            hit
        } else if let Some(lazy) = sources.1.clone() {
            resolved = tokio::task::spawn_blocking(move || (**lazy).clone())
                .await
                .unwrap_or_default();
            &resolved
        } else {
            sources
        };
        let Some(index) = &sources.0 else {
            return Ok(None);
        };
        let Some(paths) = index.paths.get(expected) else {
            return Ok(None);
        };
        let abort = self.abort_handle();
        let _reader = tokio::select! {
            biased;
            _ = abort.wait() => return Err(crate::DownloadError::CircuitOpen { url: "installed-material".into() }),
            _ = token.wait() => return Err(crate::DownloadError::Cancelled { url: "installed-material".into() }),
            reader = index.readers.acquire() => reader.expect("the reader budget stays open"),
        };
        for candidate in paths {
            self.material_ready(token).await?;
            let Ok(meta) = tokio::fs::symlink_metadata(&candidate.path).await else {
                continue;
            };
            if !meta.is_file() || !crate::access::ordinary(&meta) {
                continue;
            }
            let donor = DonorFile {
                path: candidate.path.clone(),
                root: candidate.root.clone(),
                size: meta.len(),
            };
            if expected.algorithm != ylmcl_storage::HashAlgorithm::Sha1 {
                if let Some(report) = self.copy_strong_donor(&donor, expected, q, token).await? {
                    return Ok(Some(report));
                }
                continue;
            }
            let mut network = MaterialTraffic::default();
            if let Some(report) = self
                .assemble_from(q, token, &mut network, MaterialSource::Whole(&donor))
                .await?
            {
                return Ok(Some(report));
            }
        }
        Ok(None)
    }

    async fn copy_strong_donor(
        &self,
        donor: &DonorFile,
        expected: &ylmcl_storage::FileHash,
        q: Assembly<'_>,
        token: &crate::CancelToken,
    ) -> Result<Option<crate::DownloadReport>, crate::DownloadError> {
        use crate::DownloadError;
        use ylmcl_storage::{atomic::AtomicFile, Integrity, StorageError};
        let size = donor.size;
        if q.size.is_some_and(|value| value != size) || q.maximum.is_some_and(|limit| size > limit)
        {
            return Ok(None);
        }
        let Ok(mut source) = donor.open().await else {
            return Ok(None);
        };
        let started = std::time::Instant::now();
        let mut staged = AtomicFile::create_with_sha1(q.destination, Integrity::None).await?;
        let abort = self.abort_handle();
        let written = tokio::select! {
            biased;
            _ = abort.wait() => return Err(DownloadError::CircuitOpen { url: "installed-material".into() }),
            _ = token.wait() => return Err(DownloadError::Cancelled { url: "installed-material".into() }),
            result = staged.copy_checked_digest(&mut source, expected, size) => result,
        };
        match written {
            Ok(_) => {}
            Err(
                StorageError::ChecksumMismatch { .. }
                | StorageError::SizeMismatch { .. }
                | StorageError::Io {
                    op: "read_source", ..
                },
            ) => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        self.material_ready(token).await?;
        let sha1 = staged.commit_with_sha1().await?;
        Ok(Some(crate::DownloadReport {
            source_index: 0,
            attempts: 0,
            resumed_from: 0,
            bytes: size,
            network_bytes: 0,
            sha1,
            elapsed: started.elapsed(),
            source_url: "local-material".into(),
            switched_slow_tail: false,
            body_timing: None,
            suggested_file_name: None,
        }))
    }

    pub(crate) async fn assemble_material(
        &self,
        q: Assembly<'_>,
        stores: Option<&AssetObjectSources>,
        token: crate::CancelToken,
        network: &mut MaterialTraffic,
    ) -> Result<Option<crate::DownloadReport>, crate::DownloadError> {
        self.material_ready(&token).await?;
        let catalog = if let Some(task) = &self.materials {
            let abort = self.abort_handle();
            tokio::select! {
                biased;
                _ = abort.wait() => return Err(crate::DownloadError::CircuitOpen { url: "material-library".into() }),
                _ = token.wait() => return Err(crate::DownloadError::Cancelled { url: "material-library".into() }),
                snapshot = task.snapshot() => snapshot?,
            }
        } else {
            None
        };
        if let Some(whole) = catalog.and_then(|catalog| catalog.whole.get(q.sha)) {
            if let Some(report) = self
                .assemble_from(q, &token, network, MaterialSource::Whole(whole))
                .await?
            {
                return Ok(Some(report));
            }
        }
        if let Some(stores) = stores {
            if let Some(report) = self.borrow_asset_object(stores, q, &token, network).await? {
                return Ok(Some(report));
            }
        }
        let Some(catalog) = catalog else {
            return Ok(None);
        };
        let Some(map) = catalog.maps.get(q.sha) else {
            return Ok(None);
        };
        self.assemble_from(q, &token, network, MaterialSource::Blocks(catalog, map))
            .await
    }

    async fn borrow_asset_object(
        &self,
        sources: &AssetObjectSources,
        q: Assembly<'_>,
        token: &crate::CancelToken,
        network: &mut MaterialTraffic,
    ) -> Result<Option<crate::DownloadReport>, crate::DownloadError> {
        let Some(stores) = &sources.0 else {
            return Ok(None);
        };
        // q.sha is a normalized, validated SHA-1, never a manifest path.
        let abort = self.abort_handle();
        let _reader = tokio::select! {
            biased;
            _ = abort.wait() => return Err(crate::DownloadError::CircuitOpen { url:"asset-object".into() }),
            _ = token.wait() => return Err(crate::DownloadError::Cancelled { url:"asset-object".into() }),
            p = stores.readers.acquire() => p.expect("object store is never closed"),
        };
        for root in &stores.roots {
            self.material_ready(token).await?;
            let path = root.join(&q.sha[..2]).join(q.sha);
            let Ok(meta) = tokio::fs::symlink_metadata(&path).await else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let donor = DonorFile {
                path,
                root: root.clone(),
                size: meta.len(),
            };
            if let Some(report) = self
                .assemble_from(q, token, network, MaterialSource::Whole(&donor))
                .await?
            {
                return Ok(Some(report));
            }
        }
        Ok(None)
    }

    async fn assemble_from(
        &self,
        q: Assembly<'_>,
        token: &crate::CancelToken,
        network: &mut MaterialTraffic,
        source: MaterialSource<'_>,
    ) -> Result<Option<crate::DownloadReport>, crate::DownloadError> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        let (size, whole, mapping) = match source {
            MaterialSource::Whole(file) => (file.size, Some(file), None),
            MaterialSource::Blocks(catalog, map) => (map.size, None, Some((catalog, map))),
        };
        if q.size.is_some_and(|n| n != size)
            || q.maximum.is_some_and(|n| size > n)
            || (size == 0 && whole.is_none())
        {
            return Ok(None);
        }
        if mapping.is_some_and(|(catalog, _)| catalog.mapped_bytes(q.sha, size) < size.div_ceil(4))
        {
            return Ok(None);
        }
        let started = std::time::Instant::now();
        let mut file = match whole {
            Some(f) => match f.open().await {
                Ok(reader) => Some(reader),
                Err(_) => return Ok(None),
            },
            None => None,
        };
        let mut out = ylmcl_storage::atomic::AtomicFile::create(
            q.destination,
            ylmcl_storage::Integrity::sha1(q.sha, Some(size))?,
        )
        .await?;
        let mut buf = vec![0; MAX_BLOCK_BYTES.min(size as usize)];
        let mut index = 0;
        let mut offset = 0;
        while offset < size {
            self.material_ready(token).await?;
            let n = if file.is_some() {
                (size - offset).min(MAX_BLOCK_BYTES as u64) as usize
            } else {
                mapping.expect("block assembly requires a map").1.blocks[index].size as usize
            };
            let bytes = &mut buf[..n];
            if let Some(reader) = &mut file {
                if reader.read_exact(bytes).await.is_err() {
                    return Ok(None);
                }
                out.write_all(bytes).await?;
            } else if let Some((catalog, map)) = mapping {
                if let Some(((f, start), adjust_clock)) = catalog.piece(&map.blocks[index]) {
                    let Ok(mut reader) = f.open().await else {
                        return Ok(None);
                    };
                    if reader.seek(io::SeekFrom::Start(*start)).await.is_err()
                        || reader.read_exact(bytes).await.is_err()
                        || (adjust_clock && !zip_spans::apply_clocks(bytes, &map.blocks[index]))
                        || sha1_hex(bytes) != map.blocks[index].sha1
                    {
                        return Ok(None);
                    }
                    out.write_all(bytes).await?;
                } else {
                    // Coalesce adjacent gaps, bounded at 4 MiB per response.
                    let mut end = index + 1;
                    let mut finish = offset + n as u64;
                    while end < map.blocks.len()
                        && finish - offset + u64::from(map.blocks[end].size) <= 4 << 20
                        && catalog.piece(&map.blocks[end]).is_none()
                    {
                        finish += u64::from(map.blocks[end].size);
                        end += 1;
                    }
                    let expected = (finish - offset) as usize;
                    network.requests += 1;
                    let range = self
                        .fetch_bytes_inner(
                            q.source,
                            expected,
                            token,
                            Some((offset, finish - 1, size)),
                            &mut network.bytes,
                        )
                        .await;
                    let data = match range {
                        Ok(bytes) if bytes.len() == expected => bytes,
                        Err(
                            e @ (crate::DownloadError::Cancelled { .. }
                            | crate::DownloadError::CircuitOpen { .. }),
                        ) => return Err(e),
                        _ => return Ok(None),
                    };
                    out.write_all(&data).await?;
                    index = end;
                    offset = finish;
                    continue;
                }
            }
            index += 1;
            offset += n as u64;
        }
        self.material_ready(token).await?;
        match out.commit().await {
            Ok(()) => Ok(Some(crate::DownloadReport {
                source_index: 0,
                attempts: network.requests,
                resumed_from: 0,
                bytes: size,
                network_bytes: network.bytes,
                sha1: q.sha.to_owned(),
                elapsed: started.elapsed(),
                source_url: if network.requests == 0 {
                    "local-material".into()
                } else {
                    "material-map+origin".into()
                },
                switched_slow_tail: false,
                body_timing: None,
                suggested_file_name: None,
            })),
            Err(
                ylmcl_storage::StorageError::ChecksumMismatch { .. }
                | ylmcl_storage::StorageError::SizeMismatch { .. },
            ) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    async fn material_ready(&self, token: &crate::CancelToken) -> Result<(), crate::DownloadError> {
        let abort = self.abort_handle();
        tokio::select! { biased;
            _ = abort.wait() => Err(crate::DownloadError::CircuitOpen {url:"material".into()}),
            ready = token.ready() => if ready {Ok(())} else {Err(crate::DownloadError::Cancelled{url:"material".into()})},
        }
    }
}

enum MaterialSource<'a> {
    Whole(&'a DonorFile),
    Blocks(&'a MaterialLookup, &'a MaterialMap),
}

/// Snapshot the optional catalog at the first eligible cache miss. Downloads
/// that cannot borrow from this catalog never open it, even with a checksum.
pub(crate) struct TaskMaterials {
    library: Arc<MaterialLibrary>,
    snapshot: tokio::sync::OnceCell<Option<Arc<MaterialLookup>>>,
}

impl TaskMaterials {
    pub(crate) fn new(library: Arc<MaterialLibrary>) -> Self {
        Self {
            library,
            snapshot: tokio::sync::OnceCell::new(),
        }
    }

    async fn snapshot(&self) -> Result<Option<&MaterialLookup>, StorageError> {
        let value = self
            .snapshot
            .get_or_try_init(|| async {
                let library = self.library.clone();
                let result = tokio::task::spawn_blocking(move || library.snapshot())
                    .await
                    .map_err(|error| StorageError::Io {
                        op: "read_material_library_worker",
                        path: self.library.path.clone(),
                        source: io::Error::other(error),
                    })?;
                match result {
                    Ok(catalog) => Ok(Some(catalog)),
                    Err(error) => {
                        ylmcl_storage::diagnostic!(
                        "optional material library unavailable; using verified acquisition: {error}"
                    );
                        Ok(None)
                    }
                }
            })
            .await?;
        Ok(value.as_deref())
    }
}

fn read_catalog(file: fs::File) -> io::Result<Catalog> {
    serde_json::from_reader(io::BufReader::new(file)).map_err(|error| {
        io::Error::new(
            error.io_error_kind().unwrap_or(io::ErrorKind::InvalidData),
            error,
        )
    })
}

fn read(path: &Path) -> io::Result<Catalog> {
    match fs::File::open(path) {
        Ok(file) => read_catalog(file),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Catalog::default()),
        Err(e) => Err(e),
    }
}
pub(crate) struct MaterialLibrary {
    pub(crate) path: PathBuf,
    cached: std::sync::Mutex<Option<(same_file::Handle, Arc<MaterialLookup>)>>,
}
impl MaterialLibrary {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            cached: Default::default(),
        }
    }
    pub(crate) fn snapshot(&self) -> io::Result<Arc<MaterialLookup>> {
        let mut cached = self
            .cached
            .lock()
            .map_err(|_| io::Error::other("material index lock poisoned"))?;
        let file = match fs::File::open(&self.path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                *cached = None;
                return Ok(Arc::default());
            }
            Err(e) => return Err(e),
        };
        // Index mutations always replace the file. Compare open handles, not an
        // mtime that can collide when another process edits it twice in one tick.
        let identity = same_file::Handle::from_file(file.try_clone()?)?;
        if let Some((old, index)) = &*cached {
            if *old == identity {
                return Ok(index.clone());
            }
        }
        let catalog = read_catalog(file)?;
        let index = Arc::new(from_catalog(catalog)?);
        *cached = Some((identity, index.clone()));
        Ok(index)
    }
}
pub fn lookup(path: &Path) -> io::Result<MaterialLookup> {
    from_catalog(read(path)?)
}
fn from_catalog(catalog: Catalog) -> io::Result<MaterialLookup> {
    if catalog
        .maps
        .iter()
        .any(|(hash, map)| hash != &map.sha1 || !map.validate())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "持久材料地图无效，请重新登记该地图。",
        ));
    }
    let mut result = MaterialLookup {
        maps: catalog.maps,
        ..Default::default()
    };
    for (root, entries) in catalog.roots {
        let root = Arc::new(root);
        for entry in entries {
            let file = Arc::new(DonorFile {
                path: root.join(&entry.path),
                root: root.clone(),
                size: entry.size,
            });
            result
                .whole
                .entry(entry.sha1)
                .or_insert_with(|| file.clone());
            let mut offset = 0;
            for block in entry.blocks {
                if let Some(z) = block.zip {
                    result
                        .normalized
                        .entry(z.normalized_sha1)
                        .or_insert_with(|| (file.clone(), offset));
                }
                result
                    .parts
                    .entry(block.sha1)
                    .or_insert_with(|| (file.clone(), offset));
                offset += u64::from(block.size);
            }
        }
    }
    Ok(result)
}
fn update(path: &Path, edit: impl FnOnce(&mut Catalog)) -> io::Result<()> {
    let _lock = FileLease::acquire_exclusive(&path.with_extension("lock"))?;
    let mut catalog = read(path)?;
    edit(&mut catalog);
    write_atomic_blocking(path, &serde_json::to_vec(&catalog)?).map_err(io::Error::other)
}

// Stable Gear table (SplitMix64). After an insertion the rolling boundary
// converges again; a one-byte ZIP header change needn't invalidate every range.
const GEAR: [u64; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut x = (i as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        table[i] = x ^ (x >> 31);
        i += 1;
    }
    table
};
fn fingerprint(path: &Path, chunks: bool) -> io::Result<Entry> {
    if chunks {
        if let Some(entry) = zip_spans::fingerprint(path)? {
            return Ok(entry);
        }
    }
    let mut file = fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut hasher = Sha1::new();
    let mut blocks = Vec::new();
    let mut buf = vec![0; BLOCK_BYTES.min(size as usize).max(1)];
    let mut roll = 0u64;
    let mut chunk_len = 0usize;
    let mut chunk_hash = Sha1::new();
    let mut left = size;
    while left != 0 {
        let n = left.min(buf.len() as u64) as usize;
        file.read_exact(&mut buf[..n])?;
        hasher.update(&buf[..n]);
        if chunks {
            let mut start = 0;
            for (i, &byte) in buf[..n].iter().enumerate() {
                roll = roll.wrapping_shl(1).wrapping_add(GEAR[byte as usize]);
                chunk_len += 1;
                if chunk_len >= BLOCK_BYTES / 4
                    && (roll & (BLOCK_BYTES as u64 - 1) == 0 || chunk_len == MAX_BLOCK_BYTES)
                {
                    chunk_hash.update(&buf[start..=i]);
                    blocks.push(MaterialChunk {
                        size: chunk_len as u32,
                        zip: None,
                        sha1: hex::encode(chunk_hash.finalize_reset()),
                    });
                    start = i + 1;
                    roll = 0;
                    chunk_len = 0;
                }
            }
            chunk_hash.update(&buf[start..n]);
        }
        left -= n as u64;
    }
    if chunk_len != 0 {
        blocks.push(MaterialChunk {
            size: chunk_len as u32,
            zip: None,
            sha1: hex::encode(chunk_hash.finalize()),
        });
    }
    if file.read(&mut buf[..1])? != 0 {
        return Err(io::Error::other("file changed during scan"));
    }
    Ok(Entry {
        path: path.into(),
        sha1: hex::encode(hasher.finalize()),
        size,
        blocks,
    })
}
pub fn make_map(path: &Path) -> io::Result<MaterialMap> {
    let len = fs::metadata(path)?.len();
    if len == 0 || len > 8 << 30 {
        return Err(io::Error::other("unsupported byte-map size"));
    }
    let entry = fingerprint(path, true)?;
    Ok(MaterialMap {
        sha1: entry.sha1,
        size: entry.size,
        blocks: entry.blocks,
    })
}
pub fn put_map(path: &Path, map: MaterialMap) -> io::Result<()> {
    if !map.validate() {
        return Err(io::Error::other("invalid byte map"));
    }
    update(path, |catalog| {
        catalog.maps.insert(map.sha1.clone(), map);
    })
}
pub fn roots(path: &Path) -> io::Result<Vec<PathBuf>> {
    Ok(read(path)?.roots.into_keys().collect())
}
pub fn forget_root(path: &Path, root: &Path) -> io::Result<()> {
    let key = fs::canonicalize(root).unwrap_or_else(|_| root.to_owned());
    update(path, |catalog| {
        catalog.roots.remove(&key);
    })
}
fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
pub fn index_root(catalog: &Path, root: &Path) -> io::Result<usize> {
    let root = fs::canonicalize(root)?;
    if !root.is_dir() {
        return Err(io::Error::other("expected a game directory"));
    }
    let mut entries = Vec::new();
    // Only the game's immutable assets/libraries and explicit package folders.
    // Never descend through worlds, config, launcher profiles, or links.
    let mut dirs = vec![
        "assets/objects",
        "assets/indexes",
        "assets/log_configs",
        "cache",
        "libraries",
        "versions",
        "mods",
        "resourcepacks",
        "shaderpacks",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect::<Vec<_>>();
    while let Some(rel) = dirs.pop() {
        let path = root.join(&rel);
        if !path.try_exists()?
            || linked(&fs::symlink_metadata(&path)?)
            || !fs::canonicalize(&path)?.starts_with(&root)
        {
            continue;
        }
        for row in fs::read_dir(path)? {
            let row = row?;
            let path = row.path();
            let meta = fs::symlink_metadata(&path)?;
            if linked(&meta) {
                continue;
            }
            let child = rel.join(row.file_name());
            if meta.is_dir() {
                if rel.starts_with("libraries")
                    || rel == Path::new("assets/objects")
                    || rel == Path::new("versions")
                    || (rel.starts_with("versions")
                        && rel.components().count() == 2
                        && (row.file_name() == "game" || row.file_name() == "mods"))
                    || (rel.starts_with("versions")
                        && rel.components().count() == 3
                        && rel.ends_with("game")
                        && matches!(
                            row.file_name().to_str(),
                            Some("mods" | "shaderpacks" | "resourcepacks")
                        ))
                {
                    dirs.push(child);
                }
            } else if meta.is_file() {
                let object = rel.starts_with("assets/objects")
                    || rel == Path::new("assets/indexes")
                    || rel == Path::new("assets/log_configs");
                let archive = path.extension().and_then(|s| s.to_str()).is_some_and(|v| {
                    v.eq_ignore_ascii_case("jar") || v.eq_ignore_ascii_case("zip")
                });
                let launcher_log = child == Path::new("cache/log4j2.xml");
                if launcher_log || (rel != Path::new("cache") && (archive || object)) {
                    let mut entry =
                        fingerprint(&path, archive && meta.len() >= BLOCK_BYTES as u64)?;
                    entry.path = child;
                    entries.push(entry);
                }
            }
        }
    }
    let n = entries.len();
    update(catalog, |c| {
        c.roots.insert(root, entries);
    })?;
    Ok(n)
}
