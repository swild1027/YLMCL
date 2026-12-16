use super::*;
use ylmcl_orchestrator::zip::{PackArchive, VerifiedPackSource, MAX_UNPACKED_BYTES};
enum FromWorld {
    Folder(String),
    Zip {
        sha1: String,
        files: BTreeMap<String, String>,
        dirs: BTreeSet<String>,
    },
}
pub struct Incoming {
    target: ReviewedGame,
    source: PathBuf,
    from: FromWorld,
    level: Level,
    files: usize,
    bytes: u64,
}
impl Incoming {
    pub fn target(&self) -> &InstanceSummary {
        &self.target.row
    }
    pub fn saves_directory(&self) -> PathBuf {
        self.target.writable.join("saves")
    }
    pub fn level(&self) -> &Level {
        &self.level
    }
    pub fn files(&self) -> usize {
        self.files
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}
fn paths(zip: &PackArchive) -> Result<(BTreeMap<String, String>, BTreeSet<String>, u64)> {
    if zip.has_duplicate_names() {
        return Err(invalid("世界包存在重名文件"));
    }
    let mut roots = zip
        .names()
        .filter(|p| *p == "level.dat" || p.ends_with("/level.dat"));
    let root = roots
        .next()
        .ok_or_else(|| invalid("找不到 level.dat"))?
        .strip_suffix("level.dat")
        .unwrap();
    if !root.is_empty()
        && !root
            .trim_end_matches('/')
            .split('/')
            .all(|n| crate::resource_source::safe_file_name(n).is_ok_and(|s| s == n))
    {
        return Err(invalid("世界包的上级路径无效"));
    }
    if roots.next().is_some() {
        return Err(invalid("请选择只包含一个世界的 ZIP"));
    }
    let mut files = BTreeMap::new();
    let mut dirs = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut bytes = 0u64;
    for entry in zip.names() {
        let Some(rel) = entry.strip_prefix(root) else {
            continue;
        };
        let name = rel.strip_suffix('/').unwrap_or(rel);
        if name.is_empty() || name.eq_ignore_ascii_case("session.lock") {
            continue;
        }
        if !name
            .split('/')
            .all(|n| crate::resource_source::safe_file_name(n).is_ok_and(|s| s == n))
            || !seen.insert(name.to_lowercase())
            || seen.len() > 250_000
        {
            return Err(invalid(format!("不支持的世界文件路径或条目过多：{entry}")));
        }
        if rel.ends_with('/') {
            dirs.insert(name.to_string());
            continue;
        }
        bytes = bytes
            .checked_add(
                zip.member_size(entry)
                    .ok_or_else(|| invalid("文件大小未知"))?,
            )
            .filter(|n| *n <= MAX_UNPACKED_BYTES)
            .ok_or_else(|| invalid("世界包解压超过 16 GiB，请解压后按目录导入"))?;
        files.insert(name.to_owned(), entry.to_owned());
    }
    Ok((files, dirs, bytes))
}
impl AppService {
    pub fn review_world_import(&self, id: &str, path: &Path) -> Result<Incoming> {
        let target = ReviewedGame::read(&ordinary(self, id)?)?;
        target.saves()?;
        let meta = fs::symlink_metadata(path).map_err(error)?;
        if !path.is_absolute() || is_link(&meta) {
            return Err(invalid("请选择普通世界目录或 ZIP 文件"));
        }
        let (from, level, count, bytes) = if meta.is_dir() {
            no_overlap(path, &target.writable)?;
            let _lock = world_lock(path)?;
            let level = probe::level(path).map_err(invalid)?;
            let mut facts = BTreeMap::new();
            tree(path, None, Path::new("world"), &mut facts)?;
            let mut bytes = 0u64;
            for rel in facts.keys() {
                bytes = bytes.saturating_add(
                    fs::metadata(checked_under(
                        path,
                        rel.strip_prefix("world").map_err(error)?,
                    )?)
                    .map_err(error)?
                    .len(),
                )
            }
            (FromWorld::Folder(stamp(&facts)?), level, facts.len(), bytes)
        } else if meta.is_file() {
            let mut zip = PackArchive::open_fingerprinted(path).map_err(invalid)?;
            let (files, dirs, bytes) = paths(&zip)?;
            let count = files.len();
            let stage = tempfile::tempdir().map_err(error)?;
            zip.copy_member(
                &files["level.dat"],
                &stage.path().join("level.dat"),
                16 << 20,
            )
            .map_err(invalid)?;
            let level = probe::level(stage.path()).map_err(invalid)?;
            (
                FromWorld::Zip {
                    sha1: zip
                        .source_sha1()
                        .ok_or_else(|| invalid("无来源摘要"))?
                        .to_string(),
                    files,
                    dirs,
                },
                level,
                count,
                bytes,
            )
        } else {
            return Err(invalid("请选择普通文件"));
        };
        Ok(Incoming {
            target,
            source: path.into(),
            level,
            from,
            files: count,
            bytes,
        })
    }
    pub fn import_world(&self, review: &Incoming, name: &str) -> Result<Published> {
        let instance = review.target.reload(self)?;
        let _guard = self.stopped(&instance)?;
        let root = &review.target.writable;
        let saves = review.target.saves()?;
        let dest = new_world(&saves, name)?;
        let stage = tempfile::tempdir_in(root).map_err(error)?;
        match &review.from {
            FromWorld::Folder(expected) => {
                normal(&review.source)?;
                no_overlap(&review.source, root)?;
                let _lock = world_lock(&review.source)?;
                let mut facts = BTreeMap::new();
                tree(
                    &review.source,
                    Some(stage.path()),
                    Path::new("world"),
                    &mut facts,
                )?;
                if stamp(&facts)? != *expected || world_stamp(&review.source)? != *expected {
                    return Err(invalid("原世界已经改变，请重新预览"));
                }
            }
            FromWorld::Zip { sha1, files, dirs } => {
                let mut zip = VerifiedPackSource::open(&review.source, sha1)
                    .and_then(|s| s.into_archive())
                    .map_err(invalid)?;
                let mut remaining = review.bytes;
                zip.extract_selected(
                    files,
                    stage.path(),
                    &mut remaining,
                    &BTreeSet::new(),
                    &|| Ok(()),
                )
                .map_err(invalid)?;
                if remaining != 0 {
                    return Err(invalid("解压结果与预览不符"));
                }
                for dir in dirs {
                    fs::create_dir_all(stage.path().join(dir)).map_err(error)?;
                }
            }
        }
        if probe::level(stage.path()).map_err(invalid)? != review.level {
            return Err(invalid("世界元数据已改变"));
        }
        review.target.reload(self)?;
        fs::create_dir_all(&saves).map_err(error)?;
        normal(&saves)?;
        publish(stage, &dest)?;
        Ok(Published {
            instance_id: review.target.row.id.clone(),
            path: dest,
            created: false,
        })
    }
}
