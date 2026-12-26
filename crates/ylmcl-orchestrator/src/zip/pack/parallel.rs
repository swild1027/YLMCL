//! Parallel extraction of an already resolved, disjoint selection into a
//! fresh scratch directory. Never reopen the source ZIP by path. Each worker
//! seeks independently and reads from the same file whose digest was checked.
use super::*;
use rayon::prelude::*;
use std::{
    io::{self, Seek, SeekFrom},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Mutex,
    },
};

/// Cloning a File would share its seek position. Serialize only the short
/// seek + read, never inflation, CRC, content hashing, output I/O or a pause.
struct Cursor<'a> {
    file: &'a Mutex<File>,
    pos: u64,
}
impl Read for Cursor<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut file = self
            .file
            .lock()
            .map_err(|_| io::Error::other("ZIP reader failed"))?;
        file.seek(SeekFrom::Start(self.pos))?;
        let n = file.read(buf)?;
        self.pos += n as u64;
        Ok(n)
    }
}
impl Seek for Cursor<'_> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.pos = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
            SeekFrom::End(n) => self
                .file
                .lock()
                .map_err(|_| io::Error::other("ZIP reader failed"))?
                .metadata()?
                .len()
                .checked_add_signed(n),
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "ZIP offset out of bounds"))?;
        Ok(self.pos)
    }
}
struct Item<'a> {
    name: &'a str,
    index: usize,
    target: PathBuf,
    size: u64,
    record: bool,
}

impl PackArchive {
    /// Split only independent files out of an ordered archive layer. Keep
    /// empty directories, remaps, case aliases and inspector-owned JARs on the
    /// original path. These retain sorted overwrite order and exclusive reads.
    #[allow(clippy::too_many_arguments)]
    pub fn unpack_layer(
        mut self,
        prefix: &Path,
        staging: &Path,
        excludes: &[String],
        mapped: &[(String, String)],
        remaining: &mut u64,
        wanted: &BTreeSet<String>,
        inspector: Option<&mut dyn MemberInspector>,
        checkpoint: &(impl Fn() -> Result<(), String> + Sync),
        progress: &(impl Fn(usize, usize) + Sync),
    ) -> Result<BTreeMap<String, ExtractedMember>, String> {
        let mut selected = BTreeMap::new();
        if self.zip.len() >= 256
            && !self.zip.has_duplicate_names()
            && !mapped.iter().any(|(_, dest)| dest.contains('~'))
        {
            // In particular, a path in client-overrides may map to a different
            // name. It cannot be reordered past its previous contents.
            let mut slots = std::collections::HashMap::new();
            let mut mapped_names = std::collections::HashSet::new();
            for (source, dest) in mapped {
                mapped_names.insert(source.as_str());
                slots.insert(
                    safe_entry_path(dest)?.to_string_lossy().to_lowercase(),
                    None,
                );
            }
            let excluded = excludes
                .iter()
                .map(String::as_str)
                .collect::<std::collections::HashSet<_>>();
            for name in self.names() {
                checkpoint()?;
                let Ok(rest) = Path::new(name).strip_prefix(prefix) else {
                    continue;
                };
                if excluded.contains(name) {
                    continue;
                }
                // A short DOS name can also alias a longer directory.
                if name.contains('~') {
                    slots.clear();
                    break;
                }
                if name.ends_with('/') {
                    continue;
                }
                let relative = safe_entry_path(&rest.to_string_lossy())?;
                if relative.as_os_str().is_empty() {
                    slots.clear();
                    break;
                }
                let normalized = relative.to_string_lossy();
                let observe = inspector.as_ref().is_some_and(|reader| {
                    self.member_size(name)
                        .is_some_and(|n| reader.wants(name, n))
                });
                let candidate = (!observe && !mapped_names.contains(name)).then_some((rest, name));
                slots
                    .entry(normalized.to_lowercase())
                    .and_modify(|v| *v = None)
                    .or_insert(candidate);
            }
            if slots.len() >= 128 {
                for (path, name) in slots.into_values().flatten() {
                    selected.insert(path.to_string_lossy().into_owned(), name.to_owned());
                }
            }
        }
        if selected.len() < 128 {
            return self.extract_measured(
                prefix,
                staging,
                excludes,
                mapped,
                remaining,
                wanted,
                inspector,
                checkpoint,
                Some(progress),
            );
        }
        let mut deferred = excludes.to_vec();
        deferred.extend(selected.values().cloned());
        let serial = std::cell::Cell::new(0);
        let mut receipts = self.extract_measured(
            prefix,
            staging,
            &deferred,
            mapped,
            remaining,
            wanted,
            inspector,
            checkpoint,
            Some(&|n, total| {
                serial.set(total);
                progress(n, total + selected.len());
            }),
        )?;
        let ordered = serial.get();
        drop(deferred);
        let rest = self.unpack_selected(
            &selected,
            &staging.join(prefix),
            remaining,
            wanted,
            checkpoint,
            &|n, total| progress(ordered + n, ordered + total),
        )?;
        receipts.extend(rest);
        Ok(receipts)
    }

    /// Input names have already gone through the adapter's precedence rules.
    /// The caller owns a fresh staging directory. The older API remains for
    /// ordered overlays, existing output trees and non-thread-safe observers.
    pub fn unpack_selected(
        mut self,
        destinations: &BTreeMap<String, String>,
        root: &Path,
        remaining: &mut u64,
        wanted: &BTreeSet<String>,
        checkpoint: &(impl Fn() -> Result<(), String> + Sync),
        progress: &(impl Fn(usize, usize) + Sync),
    ) -> Result<BTreeMap<String, ExtractedMember>, String> {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let threads = cores.min(4).min(destinations.len());
        if threads < 2 || destinations.len() < 64 {
            return self.extract_selected_measured(
                destinations,
                root,
                remaining,
                wanted,
                checkpoint,
                progress,
            );
        }
        let metadata = self.zip.metadata();
        let mut budget = *remaining;
        let mut work = Vec::with_capacity(destinations.len());
        for (relative, source) in destinations {
            checkpoint()?;
            let target = safe_entry_path(relative)?;
            let index = self
                .member_index(source)
                .ok_or_else(|| format!("zip entry {source} not found"))?;
            let file = metadata.entry(index).map_err(|e| e.to_string())?;
            if file.enclosed_name().is_none() || file.is_symlink() || !file.is_file() {
                return Err(format!("unsafe zip entry: {source}"));
            }
            let size = file.size();
            budget = budget.checked_sub(size).ok_or_else(|| {
                format!("archive exceeds the {MAX_UNPACKED_BYTES}-byte extraction limit")
            })?;
            work.push(Item {
                name: source,
                index,
                target: root.join(target),
                size,
                record: wanted.contains(source),
            });
        }
        let Ok(pool) = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("pack-inflate-{i}"))
            .build()
        else {
            return self.extract_selected_measured(
                destinations,
                root,
                remaining,
                wanted,
                checkpoint,
                progress,
            );
        };
        // A long entry must not become the tail of a queue of tiny configs.
        // Within each size class prefer physical archive order.
        work.sort_unstable_by_key(|i| {
            let priority = if i.size > 256 * 1024 { i.size } else { 0 };
            (std::cmp::Reverse(priority), i.index)
        });
        *remaining = budget;
        let file = Mutex::new(self.zip.into_inner().into_inner());
        let count = work.len();
        progress(0, count);
        let next = AtomicUsize::new(0);
        let complete = AtomicUsize::new(0);
        let reported = Mutex::new(0usize);
        let failed = AtomicBool::new(false);
        let worker = |_: usize| -> Result<Vec<(String, ExtractedMember)>, String> {
            let mut input = Cursor {
                file: &file,
                pos: 0,
            };
            let mut buffer = vec![0u8; 128 * 1024];
            let mut receipts = Vec::new();
            while !failed.load(Ordering::Acquire) {
                let Some(item) = work.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    break;
                };
                checkpoint()?;
                let entry = metadata
                    .entry(item.index)
                    .and_then(|m| m.with_reader(&mut input, zip::ZipReadOptions::new()))
                    .map_err(|e| format!("{}: {e}", item.name))?;
                if let Some(proof) = stream_entry(
                    entry,
                    item.name,
                    &item.target,
                    item.record,
                    None,
                    true,
                    &mut buffer,
                    checkpoint,
                )? {
                    receipts.push((item.name.to_owned(), proof));
                }
                let n = complete.fetch_add(1, Ordering::Relaxed) + 1;
                if n == 1 || n.is_multiple_of(32) || n == count {
                    let mut latest = reported.lock().unwrap();
                    if *latest < n {
                        *latest = n;
                        progress(n, count);
                    }
                }
            }
            Ok(receipts)
        };
        let results = pool.install(|| {
            (0..threads)
                .into_par_iter()
                .map(|i| worker(i).inspect_err(|_| failed.store(true, Ordering::Release)))
                .collect::<Vec<_>>()
        });
        let mut receipts = BTreeMap::new();
        for result in results {
            receipts.extend(result?);
        }
        Ok(receipts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_layers_match_the_ordered_extractor_with_aliases_mappings_and_an_observer() {
        struct Inspect(Vec<String>);
        impl MemberInspector for Inspect {
            fn wants(&self, name: &str, _size: u64) -> bool {
                name.ends_with(".jar")
            }
            fn inspect(&mut self, name: &str, input: &mut dyn MemberReader, sha1: Option<&str>) {
                let mut data = Vec::new();
                input.read_to_end(&mut data).unwrap();
                assert_eq!(Some(ylmcl_storage::sha1_hex(&data).as_str()), sha1);
                self.0.push(name.to_owned());
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("mixed.zip");
        let mut archive = zip::ZipWriter::new(File::create(&file).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        archive.add_directory("root/empty/", opts).unwrap();
        for n in 0..320 {
            let name = format!("root/树/part-{n}.txt");
            archive.start_file(&name, opts).unwrap();
            archive.write_all(name.as_bytes()).unwrap();
        }
        for name in [
            "root/A.cfg",
            "root/a.cfg",
            "root/skip",
            "root/keep.jar",
            "root/replaced",
            "payload",
        ] {
            archive.start_file(name, opts).unwrap();
            archive.write_all(name.as_bytes()).unwrap();
        }
        archive.finish().unwrap();
        let run = |fast: bool| {
            let path = tmp.path().join(if fast { "fast" } else { "control" });
            let mut archive = PackArchive::open(&file).unwrap();
            let wanted = archive.names().map(str::to_owned).collect();
            let excluded = ["root/skip".to_owned()];
            let mapped = [("payload".to_owned(), "replaced".to_owned())];
            let mut probe = Inspect(Vec::new());
            let mut budget = MAX_UNPACKED_BYTES;
            let events = Mutex::new(Vec::new());
            let notify = |n, total| events.lock().unwrap().push((n, total));
            let prefix = Path::new("root");
            let result = if fast {
                archive.unpack_layer(
                    prefix,
                    &path,
                    &excluded,
                    &mapped,
                    &mut budget,
                    &wanted,
                    Some(&mut probe),
                    &|| Ok(()),
                    &notify,
                )
            } else {
                archive.extract_measured(
                    prefix,
                    &path,
                    &excluded,
                    &mapped,
                    &mut budget,
                    &wanted,
                    Some(&mut probe),
                    &|| Ok(()),
                    Some(&notify),
                )
            }
            .unwrap();
            assert_eq!(probe.0, ["root/keep.jar"]);
            assert!(!path.join("root/skip").exists());
            assert!(path.join("root/empty").is_dir());
            assert_eq!(fs::read(path.join("root/replaced")).unwrap(), b"payload");
            let events = events.into_inner().unwrap();
            assert!(events
                .windows(2)
                .all(|v| v[0].0 <= v[1].0 && v[0].1 == v[1].1));
            assert_eq!(events.last(), Some(&(325, 325)));
            (budget, result, fs::read(path.join("root/a.cfg")).unwrap())
        };
        assert_eq!(run(true), run(false));
    }
    fn sample(root: &Path) -> (PathBuf, BTreeMap<String, String>) {
        let path = root.join("ordered.zip");
        let mut archive = zip::ZipWriter::new(File::create(&path).unwrap());
        let mut names = BTreeMap::new();
        for i in 0..132 {
            let name = format!("overrides/材质/{i}.bin");
            let options =
                zip::write::SimpleFileOptions::default().compression_method(if i % 2 == 0 {
                    zip::CompressionMethod::Stored
                } else {
                    zip::CompressionMethod::Deflated
                });
            archive.start_file(&name, options).unwrap();
            if i % 17 == 0 {
                let bytes = (0..278_000)
                    .map(|n| ((n * 13 + i) % 251) as u8)
                    .collect::<Vec<_>>();
                archive.write_all(&bytes).unwrap();
            } else if i % 5 != 0 {
                archive
                    .write_all(format!("original-{i}").as_bytes())
                    .unwrap();
            }
            names.insert(format!("改名/{}/{}.bin", i / 8, 132 - i), name);
        }
        archive.finish().unwrap();
        (path, names)
    }
    #[test]
    fn streamed_selection_matches_ordered_receipts_bytes_and_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let (file, selection) = sample(tmp.path());
        let wanted = selection
            .values()
            .step_by(2)
            .cloned()
            .collect::<BTreeSet<_>>();
        let opened = PackArchive::open_for_import(&file).unwrap();
        let (before, after) = (tmp.path().join("before"), tmp.path().join("after"));
        let mut limit = MAX_UNPACKED_BYTES;
        let expected = PackArchive::open(&file)
            .unwrap()
            .extract_selected_measured(
                &selection,
                &before,
                &mut limit,
                &wanted,
                &|| Ok(()),
                &|_, _| {},
            )
            .unwrap();
        let counts = Mutex::new(Vec::new());
        let mut budget = MAX_UNPACKED_BYTES;
        let actual = opened
            .unpack_selected(
                &selection,
                &after,
                &mut budget,
                &wanted,
                &|| Ok(()),
                &|n, total| {
                    assert_eq!(total, selection.len());
                    counts.lock().unwrap().push(n);
                },
            )
            .unwrap();
        assert_eq!(limit, budget);
        assert_eq!(expected, actual);
        let counts = counts.into_inner().unwrap();
        assert_eq!(counts.first(), Some(&0));
        assert_eq!(counts.last(), Some(&selection.len()));
        assert!(counts.windows(2).all(|v| v[0] <= v[1]));
        for path in selection.keys() {
            assert_eq!(
                fs::read(before.join(path)).unwrap(),
                fs::read(after.join(path)).unwrap()
            );
        }
    }

    #[test]
    fn parallel_selection_preserves_source_on_cancellation_crc_and_budget_failures() {
        let tmp = tempfile::tempdir().unwrap();
        let (file, selection) = sample(tmp.path());
        let before = fs::read(&file).unwrap();
        let parent = tmp.path().join("trial");
        let wanted = BTreeSet::new();
        let stop = AtomicBool::new(false);
        let mut budget = MAX_UNPACKED_BYTES;
        let aborted = PackArchive::open(&file).unwrap().unpack_selected(
            &selection,
            &parent,
            &mut budget,
            &wanted,
            &|| {
                if stop.load(Ordering::Acquire) {
                    Err("pause or cancel".into())
                } else {
                    Ok(())
                }
            },
            &|n, _| {
                if n > 0 {
                    stop.store(true, Ordering::Release)
                }
            },
        );
        assert!(aborted.is_err());
        assert_eq!(fs::read(&file).unwrap(), before);
        assert!(PackArchive::open(&file)
            .unwrap()
            .unpack_selected(
                &selection,
                &tmp.path().join("budget"),
                &mut 10,
                &wanted,
                &|| Ok(()),
                &|_, _| {}
            )
            .is_err());
        let mut invalid = selection.clone();
        invalid.insert(
            "../victim".into(),
            selection.values().next().unwrap().clone(),
        );
        let victim = tmp.path().join("victim");
        fs::write(&victim, b"untouched").unwrap();
        let mut budget = MAX_UNPACKED_BYTES;
        assert!(PackArchive::open(&file)
            .unwrap()
            .unpack_selected(
                &invalid,
                &tmp.path().join("escaped"),
                &mut budget,
                &wanted,
                &|| Ok(()),
                &|_, _| {}
            )
            .is_err());
        assert_eq!(fs::read(&victim).unwrap(), b"untouched");
        let mut corrupt = before.clone();
        let target = b"original-2";
        let start = corrupt
            .windows(target.len())
            .position(|v| v == target)
            .unwrap();
        corrupt[start] ^= 1;
        let bad = tmp.path().join("bad.zip");
        fs::write(&bad, corrupt).unwrap();
        let failed = PackArchive::open(&bad).unwrap().unpack_selected(
            &selection,
            &tmp.path().join("corrupt"),
            &mut budget,
            &wanted,
            &|| Ok(()),
            &|_, _| {},
        );
        assert!(failed.is_err(), "CRC failure must propagate");
    }
}
