use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::sync::OnceLock;

use sha1::{Digest, Sha1};
use zip::ZipArchive;

use super::safe_entry_path;
mod parallel;

pub const MAX_UNPACKED_BYTES: u64 = 16 * 1024 * 1024 * 1024;

/// The bytes consumed by this extraction, only for requested archive entries.
/// This describes the producer, not a subsequent observation of the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedMember {
    pub sha1: String,
    pub size: u64,
}

/// Read-only access to exactly the member consumed in this pass.
pub trait MemberReader: Read + std::io::Seek {}
impl<T: Read + std::io::Seek> MemberReader for T {}

/// A bounded consumer, independent of ZIP order and of the final game tree.
pub trait MemberInspector {
    fn wants(&self, name: &str, size: u64) -> bool;
    fn inspect(&mut self, name: &str, input: &mut dyn MemberReader, sha1: Option<&str>);
}

/// A seekable archive keeps only its central directory in memory.
pub struct PackArchive {
    zip: OpenZip,
    names: OnceLock<BTreeMap<String, usize>>,
    source_sha1: Option<String>,
}

type OpenZip = ZipArchive<BufReader<File>>;

/// Limit buffered output to 64 ordinary siblings (4 MiB). Entries that can
/// alias or require an observer keep their original synchronous ordering.
struct SmallWrites {
    pool: rayon::ThreadPool,
    entries: Vec<(std::path::PathBuf, Vec<u8>)>,
}
impl SmallWrites {
    fn new(total: usize) -> Option<Self> {
        if total < 256 {
            return None;
        }
        let count = std::thread::available_parallelism().ok()?.get().min(4);
        if count < 2 {
            return None;
        }
        Some(Self {
            pool: rayon::ThreadPoolBuilder::new()
                .num_threads(count)
                .build()
                .ok()?,
            entries: Vec::new(),
        })
    }
    fn accepts(&self, target: &Path) -> bool {
        target
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.is_ascii() && !n.contains('~'))
    }
    fn push(&mut self, path: std::path::PathBuf, data: Vec<u8>) -> Result<(), String> {
        if self.entries.len() == 64
            || self
                .entries
                .first()
                .is_some_and(|(p, _)| p.parent() != path.parent())
            || self.entries.iter().any(|(p, _)| {
                p.file_name()
                    .unwrap()
                    .eq_ignore_ascii_case(path.file_name().unwrap())
            })
        {
            self.flush()?;
        }
        self.entries.push((path, data));
        Ok(())
    }
    fn flush(&mut self) -> Result<(), String> {
        use rayon::prelude::*;
        let Some((path, _)) = self.entries.first() else {
            return Ok(());
        };
        let parent = path.parent().ok_or("Missing directory")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let write = |(file, data): &(std::path::PathBuf, Vec<u8>)| {
            fs::write(file, data).map_err(|e| format!("{}: {e}", file.display()))
        };
        if self.entries.len() < 4 {
            self.entries.iter().try_for_each(write)?
        } else {
            self.pool
                .install(|| self.entries.par_iter().try_for_each(write))?;
        }
        self.entries.clear();
        Ok(())
    }
}

// Pack extraction and names() have always visited normalized names in sort order.
// Mod metadata normally needs only a few exact lookups; those can use ZipArchive's
// existing index without copying every class and asset name into another index.
fn sorted_names<'a>(
    names: &'a OnceLock<BTreeMap<String, usize>>,
    zip: &OpenZip,
) -> &'a BTreeMap<String, usize> {
    names.get_or_init(|| {
        zip.file_names_raw()
            .enumerate()
            .map(|(index, raw)| {
                let name = std::str::from_utf8(raw).expect("open validated canonical UTF-8 names");
                (name.to_owned(), index)
            })
            .collect()
    })
}

fn open_source(path: &Path) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ
    }
    options.open(path).map_err(|e| e.to_string())
}

/// Proof is attached to the open file, not to a name which may later be rebound.
pub struct VerifiedPackSource(File);
impl VerifiedPackSource {
    fn fingerprint(path: &Path) -> Result<(Self, String), String> {
        Self::fingerprint_file(open_source(path)?)
    }
    fn fingerprint_file(file: File) -> Result<(Self, String), String> {
        use std::io::Seek;
        let mut file = BufReader::with_capacity(256 * 1024, file);
        if !file
            .get_ref()
            .metadata()
            .map_err(|e| e.to_string())?
            .is_file()
        {
            return Err("原包来源不是普通文件。".into());
        }
        let mut hash = Sha1::new();
        std::io::copy(&mut file, &mut hash).map_err(|e| e.to_string())?;
        let sha1 = format!("{:x}", hash.finalize());
        file.rewind().map_err(|e| e.to_string())?;
        Ok((Self(file.into_inner()), sha1))
    }
    pub fn open(path: &Path, expected: &str) -> Result<Self, String> {
        let (source, hash) = Self::fingerprint(path)?;
        if hash != expected {
            return Err("这份文件与导入时的原包指纹不同，请重新选择原包。".into());
        }
        Ok(source)
    }
    pub fn into_archive(self) -> Result<PackArchive, String> {
        PackArchive::from_file(self.0)
    }
}
/// Keep the source handle for both fingerprint and parse. An inaccessible file
/// and an unreadable archive require different advice in the launcher.
#[derive(Debug, thiserror::Error)]
pub enum PackReadError {
    #[error("{0}")]
    Source(String),
    #[error("{0}")]
    Archive(String),
}

impl PackArchive {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::from_file(open_source(path)?)
    }

    /// Bind preview and publication to the same opened source, not a
    /// second lookup of a filename which can be rebound.
    pub fn open_fingerprinted(path: &Path) -> Result<Self, String> {
        Self::open_for_import(path).map_err(|e| e.to_string())
    }

    pub fn open_for_import(path: &Path) -> Result<Self, PackReadError> {
        Self::read_snapshot(open_source(path).map_err(PackReadError::Source)?)
    }

    /// Import a local snapshot without publishing a named temporary archive.
    /// The same private handle is hashed and subsequently read by ZipArchive.
    pub fn from_snapshot(file: File) -> Result<Self, String> {
        Self::read_snapshot(file).map_err(|e| e.to_string())
    }

    fn read_snapshot(mut file: File) -> Result<Self, PackReadError> {
        use std::io::Seek;
        file.rewind()
            .map_err(|e| PackReadError::Source(e.to_string()))?;
        let (source, sha1) =
            VerifiedPackSource::fingerprint_file(file).map_err(PackReadError::Source)?;
        let mut archive = source.into_archive().map_err(PackReadError::Archive)?;
        archive.source_sha1 = Some(sha1);
        Ok(archive)
    }

    pub fn source_sha1(&self) -> Option<&str> {
        self.source_sha1.as_deref()
    }

    fn from_file(file: File) -> Result<Self, String> {
        let zip = ZipArchive::new(BufReader::new(file)).map_err(|error| error.to_string())?;
        let mut canonical = true;
        for (raw, name) in zip.file_names_raw().zip(zip.file_names()) {
            let name = name.map_err(|error| error.to_string())?;
            if name.as_bytes() != raw || name.contains('\\') {
                canonical = false;
                break;
            }
        }
        let names = if canonical {
            OnceLock::new()
        } else {
            let mut normalized = BTreeMap::new();
            for (index, name) in zip.file_names().enumerate() {
                let name = name.map_err(|error| error.to_string())?;
                let name = if name.contains('\\') {
                    name.replace('\\', "/")
                } else {
                    name.into_owned()
                };
                if normalized.insert(name, index).is_some() {
                    return Err("archive contains conflicting normalized entry names".into());
                }
            }
            OnceLock::from(normalized)
        };
        Ok(Self {
            zip,
            names,
            source_sha1: None,
        })
    }

    /// The library name index alone collapses exact duplicates. A format
    /// with one writer per name must reject that ambiguous central directory.
    pub fn has_duplicate_names(&self) -> bool {
        self.zip.has_duplicate_names()
    }

    /// Read the already validated central directory without building a second
    /// sorted name index. Callers may only use this for order-independent
    /// recognition. Extraction and precedence-sensitive paths retain names().
    pub fn entry_names(&self) -> impl Iterator<Item = &str> {
        let normalized = self.names.get();
        normalized
            .into_iter()
            .flat_map(|map| map.keys().map(String::as_str))
            .chain(
                normalized
                    .is_none()
                    .then_some(&self.zip)
                    .into_iter()
                    .flat_map(|archive| {
                        archive.file_names_raw().map(|raw| {
                            std::str::from_utf8(raw)
                                .expect("opening the archive validated canonical entry names")
                        })
                    }),
            )
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        sorted_names(&self.names, &self.zip)
            .keys()
            .map(String::as_str)
    }

    // Canonical archives already own a name index. Only archives requiring
    // normalization need the second map, which was validated at open time.
    fn member_index(&self, name: &str) -> Option<usize> {
        match self.names.get() {
            Some(normalized) => normalized.get(name).copied(),
            None => self.zip.index_for_name_raw(name.as_bytes()),
        }
    }

    pub fn member_size(&self, name: &str) -> Option<u64> {
        let index = self.member_index(name)?;
        Some(self.zip.metadata().entry(index).ok()?.size())
    }

    /// Hash only the selected override entries, without buffering their contents.
    pub fn sha1_entries(
        &mut self,
        wanted: &std::collections::BTreeSet<String>,
    ) -> Result<BTreeMap<String, String>, String> {
        self.sha1_entries_inspected(wanted, None)
    }

    pub fn sha1_entries_inspected(
        &mut self,
        wanted: &BTreeSet<String>,
        mut inspector: Option<&mut dyn MemberInspector>,
    ) -> Result<BTreeMap<String, String>, String> {
        let mut results = BTreeMap::new();
        let mut remaining = MAX_UNPACKED_BYTES;
        let metadata = self.zip.metadata();
        for i in 0..metadata.len() {
            let entry = metadata.entry(i).map_err(|e| e.to_string())?;
            let name = entry.name().map_err(|e| e.to_string())?.replace('\\', "/");
            if !wanted.contains(&name) {
                continue;
            }
            let file = self.zip.by_index(i).map_err(|e| e.to_string())?;
            if !file.is_file() || file.is_symlink() || file.enclosed_name().is_none() {
                return Err(format!("unsafe pack entry: {name}"));
            }
            let size = file.size();
            remaining = remaining
                .checked_sub(size)
                .ok_or("pack hash input exceeds budget")?;
            let mut hash = Sha1::new();
            let mut input = file.take(size + 1);
            let observer = inspector.as_deref_mut().filter(|i| i.wants(&name, size));
            let mut bytes = Vec::new();
            if observer.is_some() {
                bytes.reserve_exact(size as usize + 1);
                input.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
                if bytes.len() as u64 != size {
                    return Err("invalid pack entry size".into());
                }
                hash.update(&bytes);
            } else if std::io::copy(&mut input, &mut hash).map_err(|e| e.to_string())? != size {
                return Err("invalid pack entry size".into());
            }
            let digest = format!("{:x}", hash.finalize());
            if let Some(observer) = observer {
                observer.inspect(&name, &mut std::io::Cursor::new(bytes), Some(&digest));
            }
            if results.insert(name, digest).is_some() {
                return Err("invalid or duplicate pack entry".into());
            }
        }
        Ok(results)
    }

    pub fn read_optional(&mut self, name: &str, limit: usize) -> Result<Option<Vec<u8>>, String> {
        let Some(index) = self.member_index(name) else {
            return Ok(None);
        };
        let entry = self
            .zip
            .by_index(index)
            .map_err(|error| error.to_string())?;
        let size = entry.size();
        if size > limit as u64 {
            return Err(format!("{name} declares {size} bytes (limit {limit})"));
        }
        let mut bytes = Vec::with_capacity(size as usize);
        entry
            .take(size + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("{name}: {error}"))?;
        if bytes.len() as u64 != size {
            return Err(format!("uncompressed size mismatch for {name}"));
        }
        Ok(Some(bytes))
    }

    pub fn read(&mut self, name: &str, limit: usize) -> Result<Vec<u8>, String> {
        self.read_optional(name, limit)?
            .ok_or_else(|| format!("zip entry {name} not found"))
    }

    /// Read an ordinary member without writing a temporary file. Bound both
    /// the header and the actual decompressed stream, including a CRC read.
    pub fn visit_member(
        &mut self,
        name: &str,
        consume: impl FnOnce(&mut dyn Read, u64) -> Result<(), String>,
    ) -> Result<(), String> {
        let index = self
            .member_index(name)
            .ok_or_else(|| format!("zip entry {name} not found"))?;
        let entry = self.zip.by_index(index).map_err(|e| e.to_string())?;
        let size = entry.size();
        if entry.enclosed_name().is_none()
            || entry.is_symlink()
            || !entry.is_file()
            || size > MAX_UNPACKED_BYTES
        {
            return Err(format!("unsafe zip entry: {name}"));
        }
        let mut reader = entry.take(size + 1);
        consume(&mut reader, size)?;
        if reader.limit() != 1 || reader.read(&mut [0]).map_err(|e| e.to_string())? != 0 {
            return Err(format!("uncompressed size mismatch for {name}"));
        }
        Ok(())
    }

    /// Stream a single verified archive member into caller-owned private staging.
    pub fn copy_member(&mut self, name: &str, target: &Path, limit: u64) -> Result<(), String> {
        let index = self
            .member_index(name)
            .ok_or_else(|| format!("zip entry {name} not found"))?;
        let mut remaining = limit.min(MAX_UNPACKED_BYTES);
        copy_entry(
            &mut self.zip,
            index,
            name,
            target,
            &mut remaining,
            false,
            &mut None,
            None,
            &|| Ok(()),
        )
        .map(|_| ())
    }

    /// Extract only the selected game tree to its staging directory.
    pub fn extract(
        &mut self,
        prefix: &Path,
        staging: &Path,
        excludes: &[String],
        mapped: &[(String, String)],
    ) -> Result<(), String> {
        let mut remaining = MAX_UNPACKED_BYTES;
        self.extract_with_budget(prefix, staging, excludes, mapped, &mut remaining)
    }

    pub fn extract_with_budget(
        &mut self,
        prefix: &Path,
        staging: &Path,
        excludes: &[String],
        mapped: &[(String, String)],
        remaining: &mut u64,
    ) -> Result<(), String> {
        self.extract_controlled(prefix, staging, excludes, mapped, remaining, &|| Ok(()))
    }

    /// Materialize only the final archive members selected by the pack plan.
    pub fn extract_selected(
        &mut self,
        destinations: &BTreeMap<String, String>,
        root: &Path,
        remaining: &mut u64,
        wanted: &BTreeSet<String>,
        checkpoint: &impl Fn() -> Result<(), String>,
    ) -> Result<BTreeMap<String, ExtractedMember>, String> {
        self.extract_selected_measured(
            destinations,
            root,
            remaining,
            wanted,
            checkpoint,
            &|_, _| {},
        )
    }

    pub fn extract_selected_measured(
        &mut self,
        destinations: &BTreeMap<String, String>,
        root: &Path,
        remaining: &mut u64,
        wanted: &BTreeSet<String>,
        checkpoint: &impl Fn() -> Result<(), String>,
        progress: &dyn Fn(usize, usize),
    ) -> Result<BTreeMap<String, ExtractedMember>, String> {
        // Destination order is already deterministic, including aliases.
        let mut receipts = BTreeMap::new();
        progress(0, destinations.len());
        for (i, (relative, source)) in destinations.iter().enumerate() {
            checkpoint()?;
            let index = self
                .member_index(source)
                .ok_or_else(|| format!("zip entry {source} not found"))?;
            let target = root.join(safe_entry_path(relative)?);
            if let Some(proof) = copy_entry(
                &mut self.zip,
                index,
                source,
                &target,
                remaining,
                wanted.contains(source),
                &mut None,
                None,
                checkpoint,
            )? {
                receipts.insert(source.clone(), proof);
            }
            if i == 0 || (i + 1) % 32 == 0 || i + 1 == destinations.len() {
                progress(i + 1, destinations.len());
            }
        }
        Ok(receipts)
    }

    pub fn extract_controlled(
        &mut self,
        prefix: &Path,
        staging: &Path,
        excludes: &[String],
        mapped: &[(String, String)],
        remaining: &mut u64,
        checkpoint: &impl Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        self.extract_recorded(
            prefix,
            staging,
            excludes,
            mapped,
            remaining,
            &BTreeSet::new(),
            checkpoint,
        )
        .map(|_| ())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the existing extraction inputs plus an explicit set of receipts"
    )]
    pub fn extract_recorded(
        &mut self,
        prefix: &Path,
        staging: &Path,
        excludes: &[String],
        mapped: &[(String, String)],
        remaining: &mut u64,
        wanted: &BTreeSet<String>,
        checkpoint: &impl Fn() -> Result<(), String>,
    ) -> Result<BTreeMap<String, ExtractedMember>, String> {
        self.extract_inspected(
            prefix, staging, excludes, mapped, remaining, wanted, None, checkpoint,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "same extraction contract plus a scoped member observer"
    )]
    pub fn extract_inspected(
        &mut self,
        prefix: &Path,
        staging: &Path,
        excludes: &[String],
        mapped: &[(String, String)],
        remaining: &mut u64,
        wanted: &BTreeSet<String>,
        inspector: Option<&mut dyn MemberInspector>,
        checkpoint: &impl Fn() -> Result<(), String>,
    ) -> Result<BTreeMap<String, ExtractedMember>, String> {
        self.extract_measured(
            prefix, staging, excludes, mapped, remaining, wanted, inspector, checkpoint, None,
        )
    }

    /// Report only files whose writers have finished. Directory entries and
    /// filtered members are excluded. This does not assert publication.
    #[allow(clippy::too_many_arguments)]
    pub fn extract_measured(
        &mut self,
        prefix: &Path,
        staging: &Path,
        excludes: &[String],
        mapped: &[(String, String)],
        remaining: &mut u64,
        wanted: &BTreeSet<String>,
        mut inspector: Option<&mut dyn MemberInspector>,
        checkpoint: &impl Fn() -> Result<(), String>,
        progress: Option<&dyn Fn(usize, usize)>,
    ) -> Result<BTreeMap<String, ExtractedMember>, String> {
        let mut receipts = BTreeMap::new();
        let mut placed = BTreeMap::<String, String>::new();
        let mut overwritten = BTreeSet::new();
        let mut claim = |target: &Path, entry: &str| {
            if !wanted.is_empty() {
                let key = target.to_string_lossy().replace('\\', "/").to_lowercase();
                if let Some(prior) = placed.insert(key, entry.to_owned()) {
                    overwritten.insert(prior);
                    overwritten.insert(entry.to_owned());
                }
            }
        };
        let names = sorted_names(&self.names, &self.zip);
        // An ordered layer may defer thousands of disjoint paths.
        let excluded = excludes
            .iter()
            .map(String::as_str)
            .collect::<std::collections::HashSet<_>>();
        let mut processed = 0usize;
        let mut reported = 0usize;
        let total = if let Some(notify) = progress {
            let total = names
                .keys()
                .filter(|name| {
                    !name.ends_with('/')
                        && Path::new(name).starts_with(prefix)
                        && !excluded.contains(name.as_str())
                })
                .count()
                + mapped.len();
            notify(0, total);
            total
        } else {
            0
        };
        let mut writers = SmallWrites::new(names.len());
        for (name, &index) in names {
            checkpoint()?;
            let path = Path::new(name);
            if !path.starts_with(prefix) || excluded.contains(name.as_str()) {
                continue;
            }
            let relative = safe_entry_path(name)?;
            let target = staging.join(relative);
            if name.ends_with('/') {
                if let Some(w) = &mut writers {
                    w.flush()?;
                }
                fs::create_dir_all(&target).map_err(|error| error.to_string())?;
                continue;
            }
            claim(&target, name);
            if let Some(result) = copy_entry(
                &mut self.zip,
                index,
                name,
                &target,
                remaining,
                wanted.contains(name),
                &mut inspector,
                writers.as_mut(),
                checkpoint,
            )? {
                receipts.insert(name.clone(), result);
            }
            if let Some(notify) = progress {
                processed += 1;
                let count = processed - writers.as_ref().map_or(0, |w| w.entries.len());
                if count >= reported + 32 || (count > 0 && reported == 0) {
                    notify(count, total);
                    reported = count;
                }
            }
        }
        if let Some(w) = &mut writers {
            w.flush()?;
        }
        for (source, target) in mapped {
            let index = names
                .get(source)
                .ok_or_else(|| format!("zip entry {source} not found"))?;
            let target = staging.join(prefix).join(safe_entry_path(target)?);
            claim(&target, source);
            if let Some(result) = copy_entry(
                &mut self.zip,
                *index,
                source,
                &target,
                remaining,
                wanted.contains(source),
                &mut inspector,
                None,
                checkpoint,
            )? {
                receipts.insert(source.clone(), result);
            }
            if let Some(notify) = progress {
                processed += 1;
                if processed >= reported + 32 {
                    notify(processed, total);
                    reported = processed;
                }
            }
        }
        if let Some(notify) = progress {
            notify(processed, total);
        }
        receipts.retain(|entry, _| !overwritten.contains(entry));
        Ok(receipts)
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "entry IO and optional evidence captured in the same pass"
)]
fn copy_entry(
    zip: &mut ZipArchive<BufReader<File>>,
    index: usize,
    name: &str,
    target: &Path,
    remaining: &mut u64,
    record: bool,
    inspector: &mut Option<&mut dyn MemberInspector>,
    pending: Option<&mut SmallWrites>,
    checkpoint: &impl Fn() -> Result<(), String>,
) -> Result<Option<ExtractedMember>, String> {
    let entry = zip.by_index(index).map_err(|error| error.to_string())?;
    if entry.enclosed_name().is_none() || entry.is_symlink() || !entry.is_file() {
        return Err(format!("unsafe zip entry: {name}"));
    }
    let size = entry.size();
    *remaining = remaining
        .checked_sub(size)
        .ok_or_else(|| format!("archive exceeds the {MAX_UNPACKED_BYTES}-byte extraction limit"))?;
    let observer = inspector.as_deref_mut().filter(|i| i.wants(name, size));
    if let Some(writers) = pending {
        if observer.is_none() && size <= 64 * 1024 && writers.accepts(target) {
            let mut data = Vec::with_capacity(size as usize + 1);
            entry
                .take(size + 1)
                .read_to_end(&mut data)
                .map_err(|e| format!("{name}: {e}"))?;
            if data.len() as u64 != size {
                return Err(format!("uncompressed size mismatch for {name}"));
            }
            checkpoint()?;
            let proof = record.then(|| ExtractedMember {
                size,
                sha1: ylmcl_storage::sha1_hex(&data),
            });
            writers.push(target.to_owned(), data)?;
            return Ok(proof);
        }
        writers.flush()?;
    }
    stream_entry(
        entry,
        name,
        target,
        record,
        observer,
        false,
        &mut [0; 64 * 1024],
        checkpoint,
    )
}

/// Both extractors have already checked the member type and charged the
/// uncompressed budget. Produce receipts from the stream actually written.
/// Never reopen a path in order to infer the contents of that stream.
#[allow(clippy::too_many_arguments)]
fn stream_entry<'source, R: Read + std::io::Seek>(
    entry: zip::read::ZipFile<'_, R>,
    name: &str,
    target: &Path,
    record: bool,
    observer: Option<&mut (dyn MemberInspector + 'source)>,
    vacant: bool,
    buffer: &mut [u8],
    checkpoint: &impl Fn() -> Result<(), String>,
) -> Result<Option<ExtractedMember>, String> {
    let size = entry.size();
    let mut options = File::options();
    options.write(true);
    if vacant {
        options.create_new(true);
    } else {
        options.create(true).truncate(true);
    }
    #[cfg(windows)]
    if observer.is_some() {
        // Keep the same exclusive staging handle from write to inspection.
        // Never reopen a mutable path as evidence of the issued bytes.
        use std::os::windows::fs::OpenOptionsExt;
        options.read(true).share_mode(0);
    }
    // Private archive staging normally has many siblings per directory.
    // The first successful open is sufficient; only a missing parent needs work.
    let mut output = match options.open(target) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let parent = target.parent().ok_or_else(|| e.to_string())?;
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            options.open(target)
        }
        result => result,
    }
    .map_err(|error| format!("{}: {error}", target.display()))?;
    let mut input = entry.take(size + 1);
    let mut written = 0;
    let mut hash = record.then(Sha1::new);
    #[cfg(not(windows))]
    let mut captured = observer.as_ref().map(|_| Vec::with_capacity(size as usize));
    loop {
        checkpoint()?;
        let count = input
            .read(buffer)
            .map_err(|error| format!("{name}: {error}"))?;
        if count == 0 {
            break;
        }
        output
            .write_all(&buffer[..count])
            .map_err(|error| format!("{name}: {error}"))?;
        if let Some(hash) = &mut hash {
            hash.update(&buffer[..count]);
        }
        #[cfg(not(windows))]
        if let Some(data) = &mut captured {
            data.extend_from_slice(&buffer[..count]);
        }
        written += count as u64;
    }
    if written != size {
        return Err(format!("uncompressed size mismatch for {name}"));
    }
    let receipt = hash.map(|hash| ExtractedMember {
        sha1: format!("{:x}", hash.finalize()),
        size: written,
    });
    if let Some(observer) = observer {
        #[cfg(windows)]
        let mut reader = {
            use std::io::Seek;
            output.rewind().map_err(|error| error.to_string())?;
            BufReader::new(output)
        };
        #[cfg(not(windows))]
        let mut reader = std::io::Cursor::new(captured.expect("observer captured original bytes"));
        observer.inspect(
            name,
            &mut reader,
            receipt.as_ref().map(|proof| proof.sha1.as_str()),
        );
    }
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspection_does_not_force_sorted_names_and_respects_normalized_paths() {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("sample.zip");
        for (name, normalized) in [
            ("library/version.json", false),
            (r"library\version.json", true),
        ] {
            let mut output = zip::ZipWriter::new(File::create(&path).unwrap());
            for entry in ["z.txt", name, "other"] {
                output
                    .start_file(entry, zip::write::SimpleFileOptions::default())
                    .unwrap();
                output.write_all(b"ok").unwrap();
            }
            output.finish().unwrap();
            let mut input = PackArchive::open(&path).unwrap();
            let indexed = input.names.get().is_some();
            let seen = input
                .entry_names()
                .map(String::from)
                .collect::<BTreeSet<_>>();
            assert!(seen.contains("library/version.json"));
            if !normalized {
                assert!(!indexed)
            }
            assert_eq!(input.names.get().is_some(), indexed);
            assert_eq!(input.read("library/version.json", 3).unwrap(), b"ok");
            assert_eq!(
                input.names().map(String::from).collect::<BTreeSet<_>>(),
                seen
            );
        }
    }

    #[test]
    fn sparse_selection_reuses_the_archive_index_and_respects_the_extraction_contract() {
        use std::cell::RefCell;
        for (entry, normalized) in [("c/a.cfg", false), (r"c\a.cfg", true)] {
            let scratch = tempfile::tempdir().unwrap();
            let path = scratch.path().join("sparse.zip");
            let mut output = zip::ZipWriter::new(File::create(&path).unwrap());
            for (name, data) in [("c/z.cfg", "z"), ("other", "ignore"), (entry, "abc")] {
                output
                    .start_file(name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                output.write_all(data.as_bytes()).unwrap();
            }
            output.finish().unwrap();
            let mut input = PackArchive::open(&path).unwrap();
            assert_eq!(input.member_size("c/a.cfg"), Some(3));
            assert_eq!(input.member_size("unknown"), None);
            let selected = BTreeMap::from([
                ("z.cfg".into(), "c/a.cfg".into()),
                ("a.cfg".into(), "c/z.cfg".into()),
            ]);
            let wanted = BTreeSet::from(["c/a.cfg".into()]);
            let root = scratch.path().join("extract");
            let progress = RefCell::new(Vec::new());
            let mut budget = 4;
            let receipts = input
                .extract_selected_measured(
                    &selected,
                    &root,
                    &mut budget,
                    &wanted,
                    &|| Ok(()),
                    &|n, total| progress.borrow_mut().push((n, total)),
                )
                .unwrap();
            assert_eq!(budget, 0);
            assert_eq!(progress.into_inner(), [(0, 2), (1, 2), (2, 2)]);
            assert_eq!(fs::read(root.join("a.cfg")).unwrap(), b"z");
            assert_eq!(fs::read(root.join("z.cfg")).unwrap(), b"abc");
            assert!(!root.join("other").exists());
            assert_eq!(receipts.len(), 1);
            assert_eq!(receipts["c/a.cfg"].sha1, ylmcl_storage::sha1_hex(b"abc"));
            let cancel = scratch.path().join("cancel");
            let err = input
                .extract_selected(&selected, &cancel, &mut budget, &wanted, &|| {
                    Err("cancel".into())
                })
                .unwrap_err();
            assert_eq!(err, "cancel");
            assert!(!cancel.exists());
            let small = scratch.path().join("small");
            let mut budget = 1;
            assert!(input
                .extract_selected(&selected, &small, &mut budget, &wanted, &|| Ok(()))
                .is_err());
            assert_eq!(fs::read(small.join("a.cfg")).unwrap(), b"z");
            assert!(!small.join("z.cfg").exists());
            assert_eq!(input.names.get().is_some(), normalized);
        }
    }

    #[test]
    fn producer_proof_records_written_bytes_but_never_claims_portable_aliases() {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("pack.zip");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in [
            ("overrides/mods/A.jar", b"winner uncertain".as_slice()),
            ("overrides/mods/a.jar", b"other bytes".as_slice()),
            ("overrides/config/stable.cfg", b"stable".as_slice()),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        let mut pack = PackArchive::open(&path).unwrap();
        let wanted = BTreeSet::from([
            "overrides/mods/A.jar".into(),
            "overrides/config/stable.cfg".into(),
        ]);
        let out = scratch.path().join("output");
        let mut remaining = MAX_UNPACKED_BYTES;
        let proof = pack
            .extract_recorded(
                Path::new("overrides"),
                &out,
                &[],
                &[],
                &mut remaining,
                &wanted,
                &|| Ok(()),
            )
            .unwrap();
        // The second alias was not requested as evidence, but it still invalidates the first.
        assert_eq!(proof.len(), 1);
        assert_eq!(
            proof["overrides/config/stable.cfg"].sha1,
            ylmcl_storage::sha1_hex(b"stable")
        );
        assert_eq!(
            fs::read(out.join("overrides/config/stable.cfg")).unwrap(),
            b"stable"
        );
    }

    #[test]
    fn batched_siblings_keep_exact_bytes_limits_and_cancellation() {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("many.zip");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        let mut wanted = BTreeSet::new();
        for i in 0..261u32 {
            let name = format!("overrides/config/{i:03}.cfg");
            zip.start_file(&name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&i.to_le_bytes()).unwrap();
            wanted.insert(name);
        }
        zip.finish().unwrap();
        let mut pack = PackArchive::open(&path).unwrap();
        let out = scratch.path().join("out");
        let mut remaining = 261 * 4;
        let proofs = pack
            .extract_recorded(
                Path::new("overrides"),
                &out,
                &[],
                &[],
                &mut remaining,
                &wanted,
                &|| Ok(()),
            )
            .unwrap();
        assert_eq!((remaining, proofs.len()), (0, 261));
        for (i, name) in wanted.iter().enumerate() {
            let bytes = (i as u32).to_le_bytes();
            assert_eq!(fs::read(out.join(name)).unwrap(), bytes);
            assert_eq!(proofs[name].sha1, ylmcl_storage::sha1_hex(&bytes));
        }
        let budget = scratch.path().join("budget");
        assert!(pack
            .extract_recorded(
                Path::new("overrides"),
                &budget,
                &[],
                &[],
                &mut 15,
                &wanted,
                &|| Ok(())
            )
            .is_err());
        let cancel = scratch.path().join("cancel");
        let calls = std::cell::Cell::new(0);
        remaining = 261 * 4;
        let err = pack
            .extract_recorded(
                Path::new("overrides"),
                &cancel,
                &[],
                &[],
                &mut remaining,
                &wanted,
                &|| {
                    calls.set(calls.get() + 1);
                    if calls.get() > 150 {
                        Err("stop".into())
                    } else {
                        Ok(())
                    }
                },
            )
            .unwrap_err();
        assert_eq!(err, "stop");
        assert!(!cancel.join("overrides/config/260.cfg").exists());
    }
}
