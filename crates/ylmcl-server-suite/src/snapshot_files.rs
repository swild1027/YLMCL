use super::inspect::{filename, plain};
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    io::Read,
    path::{Path, PathBuf},
    sync::OnceLock,
};

type Files = BTreeMap<String, String>;

/// For unchanged data, one SHA-256 plus an exact comparison proves both
/// files match the manifest. Never trust a time or length match alone.
fn same_payload(source: &Path, previous: &Path, expected: &str, len: u64) -> io::Result<bool> {
    let mut live = fs::File::open(source)?;
    let mut old = fs::File::open(previous)?;
    let size = len.clamp(1, 64 * 1024) as usize;
    let mut left = vec![0; size];
    let mut right = vec![0; size];
    let mut hash = Sha256::new();
    loop {
        let n = live.read(&mut left)?;
        if n == 0 {
            break;
        }
        old.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(false);
        }
        hash.update(&left[..n]);
    }
    Ok(old.read(&mut [0])? == 0 && hex::encode(hash.finalize()) == expected)
}

fn previous(store: &Path) -> Option<(PathBuf, Files)> {
    let directory = fs::read_dir(store)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            name.strip_prefix("backup-")?
                .parse::<u128>()
                .ok()
                .map(|time| (time, entry.path()))
        })
        .max_by_key(|(time, _)| *time)?
        .1;
    plain(&directory).ok()?;
    let manifest_path = directory.join("manifest.json");
    plain(&manifest_path).ok()?;
    let reader = io::BufReader::new(fs::File::open(manifest_path).ok()?);
    let mut manifest: serde_json::Value = serde_json::from_reader(reader).ok()?;
    let files = serde_json::from_value(manifest.get_mut("files")?.take()).ok()?;
    let payload = directory.join("files");
    plain(&payload).ok()?;
    Some((payload, files))
}

fn names(path: &Path) -> Result<Vec<String>, String> {
    fs::read_dir(path)
        .map_err(|e| e.to_string())?
        .map(|item| {
            let name = item
                .map_err(|e| e.to_string())?
                .file_name()
                .into_string()
                .map_err(|_| "路径编码无法识别")?;
            if !filename(&name) {
                return Err(format!("无法归档文件名 {name}"));
            }
            Ok(name)
        })
        .collect()
}

fn enumerate(
    root: &Path,
    dest: &Path,
    rel: &Path,
    dirs: &mut Files,
    work: &mut Vec<PathBuf>,
    guards: &mut crate::world_locks::Worlds,
) -> Result<(), String> {
    let dir = root.join(rel);
    let mut members = names(&dir)?;
    // Find worlds in the listing we need anyway. No per-directory probes
    // for imaginary files, and no second walk of the whole server.
    let is_level =
        |n: &String| n == "level.dat" || (cfg!(windows) && n.eq_ignore_ascii_case("level.dat"));
    let world = members.iter().any(is_level) && plain(&dir.join("level.dat"))?.is_file();
    if world && !guards.covers(rel) {
        guards.protect(root, rel, false)?;
        // A JVM could have finished saving before we obtained the lock.
        // Discard the speculative listing and admit only the locked one.
        members = names(&dir)?;
        if !members.iter().any(is_level) {
            return Err("备份时世界目录已变化，请确认停服后重试。".into());
        }
    }
    for name in members {
        if (rel.as_os_str().is_empty() && name == ".ylmcl-server.lease")
            || (world
                && (name == "session.lock"
                    || (cfg!(windows) && name.eq_ignore_ascii_case("session.lock"))))
        {
            continue;
        }
        let child = rel.join(name);
        let meta = plain(&root.join(&child))?;
        if meta.is_file() {
            work.push(child);
        } else if meta.is_dir() {
            fs::create_dir(dest.join(&child)).map_err(|e| e.to_string())?;
            dirs.insert(child.to_string_lossy().into_owned(), "directory".into());
            enumerate(root, dest, &child, dirs, work, guards)?;
        } else {
            return Err(format!("无法归档特殊文件 {}", child.display()));
        }
    }
    Ok(())
}

pub(crate) fn capture(
    root: &Path,
    dest: &Path,
    store: &Path,
    guards: &mut crate::world_locks::Worlds,
) -> Result<(Files, usize, usize), String> {
    let mut entries = Files::new();
    let mut work = Vec::new();
    enumerate(root, dest, Path::new(""), &mut entries, &mut work, guards)?;
    capture_work(root, dest, store, entries, work)
}

/// Config restore only replaces individual, already checked file paths.
/// A scoped safety point must never walk unrelated world directories.
pub(crate) fn capture_files(
    root: &Path,
    dest: &Path,
    store: &Path,
    paths: &[PathBuf],
) -> Result<(Files, usize, usize), String> {
    let mut entries = Files::new();
    for rel in paths {
        if !plain(&root.join(rel))?.is_file() {
            return Err(format!("配置回退目标不是普通文件：{}", rel.display()));
        }
        fs::create_dir_all(dest.join(rel).parent().ok_or("缺少配置备份父目录")?)
            .map_err(|e| e.to_string())?;
        for ancestor in rel
            .ancestors()
            .skip(1)
            .take_while(|p| !p.as_os_str().is_empty())
        {
            entries.insert(ancestor.to_string_lossy().into_owned(), "directory".into());
        }
    }
    capture_work(root, dest, store, entries, paths.to_vec())
}

fn capture_work(
    root: &Path,
    dest: &Path,
    store: &Path,
    mut entries: Files,
    work: Vec<PathBuf>,
) -> Result<(Files, usize, usize), String> {
    let previous = previous(store);
    let try_reflink = OnceLock::new();
    let copy = |rel: &PathBuf| -> Result<_, String> {
        let key = rel.to_string_lossy().into_owned();
        let source = root.join(rel);
        let target = dest.join(rel);
        let previous_file = previous.as_ref().and_then(|(payload, manifest)| {
            let expected = manifest.get(&key)?;
            let path = payload.join(rel);
            let metadata = plain(&path).ok()?;
            let safe = rel
                .ancestors()
                .skip(1)
                .all(|p| plain(&payload.join(p)).is_ok());
            (metadata.is_file() && safe).then_some((path, metadata.len(), expected))
        });
        if let Some((prev, len, expected)) = previous_file {
            if len == plain(&source)?.len()
                && same_payload(&source, &prev, expected, len).unwrap_or(false)
                && fs::hard_link(&prev, &target).is_ok()
            {
                return Ok((key, expected.clone(), true, false));
            }
        }
        // On Windows, enumerate rejects reparse points and creates fresh destination directories.
        // The volume check therefore covers every file. An unknown result still tries cloning.
        let allow_clone = *try_reflink.get_or_init(|| {
            !matches!(
                reflink_copy::check_reflink_support(root, dest),
                Ok(reflink_copy::ReflinkSupport::NotSupported)
            )
        });
        let (hash, cloned) =
            ylmcl_storage::copy_hash::copy_verified_sha256(&source, &target, allow_clone)
                .map_err(|e| format!("{}：{e}", source.display()))?;
        Ok((key, hash, false, cloned))
    };
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4)
        .min(work.len().max(1));
    let rows: Vec<_> = if threads == 1 {
        work.iter().map(copy).collect::<Result<_, _>>()?
    } else {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .map_err(|e| e.to_string())?
            .install(|| work.par_iter().map(copy).collect::<Result<_, _>>())?
    };
    let mut reused = 0;
    let mut cloned = 0;
    for (key, digest, linked, cow) in rows {
        reused += usize::from(linked);
        cloned += usize::from(cow);
        entries.insert(key, digest);
    }
    Ok((entries, reused, cloned))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unchanged_files_share_snapshot_storage_but_live_writes_are_isolated() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("server");
        let vault = temp.path().join("vault");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("world.dat"), b"day one").unwrap();
        let one = crate::backup::backup(&root, &vault).unwrap();
        let two = crate::backup::backup(&root, &vault).unwrap();
        let snapshot_path = |v: &serde_json::Value| {
            vault
                .join(v["id"].as_str().unwrap())
                .join("files/world.dat")
        };
        assert_eq!(two["hardlinkedFiles"], 1);
        // Same length and an in-place write are the failure mode of linking the live world.
        fs::write(root.join("world.dat"), b"day two").unwrap();
        assert_eq!(fs::read(snapshot_path(&one)).unwrap(), b"day one");
        assert_eq!(fs::read(snapshot_path(&two)).unwrap(), b"day one");
        let three = crate::backup::backup(&root, &vault).unwrap();
        assert_eq!(three["hardlinkedFiles"], 0);
        assert_eq!(fs::read(snapshot_path(&three)).unwrap(), b"day two");
    }

    #[test]
    fn previous_payload_must_match_the_manifest_before_reuse() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("server");
        let vault = temp.path().join("vault");
        fs::create_dir_all(root.join("world/region")).unwrap();
        let relative = "world/region/r.0.0.mca";
        fs::write(root.join(relative), b"original").unwrap();
        let previous = crate::backup::backup(&root, &vault).unwrap();
        let capture_path = |info: &serde_json::Value| {
            vault
                .join(info["id"].as_str().unwrap())
                .join("files")
                .join(relative)
        };
        fs::write(capture_path(&previous), b"tampered").unwrap();

        let replacement = crate::backup::backup(&root, &vault).unwrap();
        assert_eq!(replacement["hardlinkedFiles"], 0);
        assert_eq!(fs::read(capture_path(&replacement)).unwrap(), b"original");
        assert_eq!(fs::read(capture_path(&previous)).unwrap(), b"tampered");
    }

    #[cfg(windows)]
    #[test]
    fn existing_capture_targets_are_not_overwritten() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("server");
        let dest = temp.path().join("destination");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&dest).unwrap();
        fs::write(root.join("world.dat"), b"new").unwrap();
        fs::write(dest.join("world.dat"), b"original").unwrap();

        let mut guards = crate::world_locks::acquire(&root).unwrap();
        assert!(capture(&root, &dest, temp.path(), &mut guards).is_err());
        assert_eq!(fs::read(dest.join("world.dat")).unwrap(), b"original");
    }
}
