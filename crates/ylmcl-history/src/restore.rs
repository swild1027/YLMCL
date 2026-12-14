//! Private, empty destinations only. Publication and the source lease
//! remain with the caller. Never direct this at a live game tree.
use super::{err, Result};
use rustic_core::{
    repofile::{BlobType, Node},
    BlobId, IndexedFullStatus, LocalDestination, LsOptions, Repository, RestoreOptions,
};
use std::{io::Write, path::Path};

type Repo = Repository<IndexedFullStatus>;

// The generic dump API starts a parallel iterator per multi-blob file.
// Use the repository's bounded cache, authenticate each chunk and finish
// consuming it before asking for the next one.
pub(super) fn stream_file(repo: &Repo, node: &Node, out: &mut impl Write) -> Result<()> {
    let mut remaining = node.meta.size;
    for id in node.content.iter().flatten() {
        let bytes = repo
            .get_blob_cached(&BlobId::from(*id), BlobType::Data)
            .map_err(err)?;
        remaining = remaining
            .checked_sub(bytes.len() as u64)
            .ok_or("快照文件长度超出记录")?;
        out.write_all(&bytes).map_err(err)?;
    }
    if remaining != 0 {
        return Err("快照文件内容不完整".into());
    }
    Ok(())
}

pub fn restore_new_tree(
    repo: &Repo,
    node: &Node,
    output: &Path,
    validate: impl Fn(&Path) -> Result<()>,
) -> Result<()> {
    if !node.is_dir() {
        return Err("快照缺少目录".into());
    }
    let listing = repo
        .ls(node, &LsOptions::default().recursive(true))
        .map_err(err)?;
    let mut hardlinks = false;
    for row in listing.clone() {
        let (path, n) = row.map_err(err)?;
        let invalid = path.components().any(|c| match c {
            std::path::Component::Normal(s) => s.to_string_lossy().contains([':', '\\', '/']),
            _ => true,
        });
        if invalid || !(n.is_file() || n.is_dir()) || (n.is_file() && path.as_os_str().is_empty()) {
            return Err("快照含异常路径或特殊文件".into());
        }
        if !path.as_os_str().is_empty() {
            validate(&path)?;
        }
        hardlinks |= n.is_file() && n.meta.links > 1 && n.meta.device_id != 0 && n.meta.inode != 0;
    }
    std::fs::create_dir_all(output).map_err(err)?;
    if std::fs::read_dir(output).map_err(err)?.next().is_some() {
        return Err("恢复暂存目录不是空目录".into());
    }
    // Preserve rustic's metadata and link semantics outside this fast path.
    if cfg!(windows) && !hardlinks {
        #[cfg(windows)]
        return windows_tree(repo, listing, output);
    }
    let dest =
        LocalDestination::new(output.to_str().ok_or("目标路径无效")?, true, false).map_err(err)?;
    let opts = RestoreOptions::default().no_ownership(true);
    let plan = repo
        .prepare_restore(&opts, listing.clone(), &dest, false)
        .map_err(err)?;
    repo.restore(plan, &opts, listing, &dest).map_err(err)
}

#[cfg(windows)]
fn windows_tree(
    repo: &Repo,
    listing: impl Iterator<Item = rustic_core::RusticResult<(std::path::PathBuf, Node)>> + Send,
    output: &Path,
) -> Result<()> {
    use rayon::prelude::*;
    use std::fs;
    // The general rustic restore internally creates 20 pack readers
    // plus nested writes, even inside a caller-provided Rayon pool.
    let workers = std::thread::available_parallelism()
        .map_or(2, usize::from)
        .clamp(1, 4);
    let mut dirs = Vec::new();
    let files = listing.filter_map(|row| {
        let (path, n) = match row {
            Ok(item) => item,
            Err(e) => return Some(Err(err(e))),
        };
        let path = output.join(path);
        let times = n
            .meta
            .mtime
            .map(|m| (n.meta.atime.unwrap_or(m).into(), m.into()));
        if n.is_dir() {
            if let Err(e) = fs::create_dir_all(&path) {
                return Some(Err(err(e)));
            }
            if let Some(t) = times {
                dirs.push((path, t));
            }
            None
        } else {
            Some(Ok((path, n, times)))
        }
    });
    rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .build()
        .map_err(err)?
        .install(|| {
            files.par_bridge().try_for_each(|item| -> Result<()> {
                let (path, node, times) = item?;
                let mut f = fs::File::create_new(path).map_err(err)?;
                stream_file(repo, &node, &mut f)?;
                if let Some((access, modified)) = times {
                    f.set_times(
                        fs::FileTimes::new()
                            .set_accessed(access)
                            .set_modified(modified),
                    )
                    .map_err(err)?;
                }
                Ok(())
            })
        })?;
    for (path, (access, modified)) in dirs.into_iter().rev() {
        fs::set_times(
            path,
            fs::FileTimes::new()
                .set_accessed(access)
                .set_modified(modified),
        )
        .map_err(err)?;
    }
    Ok(())
}
