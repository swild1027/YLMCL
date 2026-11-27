use super::inspect::{filename, plain};
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

type Files = BTreeMap<String, String>;

fn digest(path: &Path) -> Result<String, String> {
    let mut hash = Sha256::new();
    io::copy(
        &mut fs::File::open(path).map_err(|e| e.to_string())?,
        &mut hash,
    )
    .map_err(|e| e.to_string())?;
    Ok(hex::encode(hash.finalize()))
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
    plain(&directory.join("manifest.json")).ok()?;
    let manifest: serde_json::Value =
        serde_json::from_reader(fs::File::open(directory.join("manifest.json")).ok()?).ok()?;
    let files = serde_json::from_value(manifest.get("files")?.clone()).ok()?;
    let payload = directory.join("files");
    plain(&payload).ok()?;
    Some((payload, files))
}

fn enumerate(
    root: &Path,
    dest: &Path,
    rel: &Path,
    dirs: &mut Files,
    work: &mut Vec<PathBuf>,
) -> Result<(), String> {
    for entry in fs::read_dir(root.join(rel)).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "路径编码无法识别")?;
        if (rel.as_os_str().is_empty() && name == ".ylmcl-server.lease")
            || (name == "session.lock" && root.join(rel).join("level.dat").is_file())
        {
            continue;
        }
        if !filename(&name) {
            return Err(format!("无法归档文件名 {name}"));
        }
        let child = rel.join(name);
        let meta = plain(&root.join(&child))?;
        if meta.is_file() {
            work.push(child);
        } else if meta.is_dir() {
            fs::create_dir(dest.join(&child)).map_err(|e| e.to_string())?;
            dirs.insert(child.to_string_lossy().into_owned(), "directory".into());
            enumerate(root, dest, &child, dirs, work)?;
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
) -> Result<(Files, usize, usize), String> {
    let mut entries = Files::new();
    let mut work = Vec::new();
    enumerate(root, dest, Path::new(""), &mut entries, &mut work)?;
    let previous = previous(store);
    let copy = |rel: &PathBuf| -> Result<_, String> {
        let key = rel.to_string_lossy().into_owned();
        let source = root.join(rel);
        let target = dest.join(rel);
        if let Some((payload, manifest)) = &previous {
            if let Some(expected) = manifest.get(&key) {
                let prev = payload.join(rel);
                let safe = rel.ancestors().all(|p| plain(&payload.join(p)).is_ok());
                if safe
                    && prev.is_file()
                    && fs::metadata(&prev).map(|m| m.len()).ok() == Some(plain(&source)?.len())
                    && &digest(&source)? == expected
                    && digest(&prev).as_ref() == Ok(expected)
                    && fs::hard_link(&prev, &target).is_ok()
                {
                    return Ok((key, expected.clone(), true, false));
                }
            }
        }
        // Cross-volume clones and unsupported filesystems use the native copy path.
        let cloned = reflink_copy::reflink_or_copy(&source, &target)
            .map_err(|e| format!("{}：{e}", source.display()))?
            .is_none();
        Ok((key, digest(&target)?, false, cloned))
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
}
