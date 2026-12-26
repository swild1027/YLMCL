//! On-demand read-only evidence. External references never authorize a writer.
use super::*;
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    time::{SystemTime, UNIX_EPOCH},
};
mod archive;
mod discover;
pub mod lifecycle;
mod repositories;
mod stream;
pub use discover::{discover, discover_environment, Discovery};
pub use repositories::{git, restic};
const MAX: u64 = 64 << 30;
const ENTRIES: usize = 250_000;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic: Option<lifecycle::Receipt>,
    pub producer: String,
    pub artifact: String,
    pub completion: String,
    pub reported_ms: Option<u64>,
    pub producer_world: Option<String>,
    pub roots: Vec<String>,
    pub outside: usize,
    pub source_hash: String,
    #[serde(default)]
    pub index_hash: Option<String>,
    #[serde(default)]
    pub versions: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct Reference {
    pub location: Location,
    pub label: String,
    pub hint: String,
    pub blocked: Option<String>,
    path: PathBuf,
    kind: Kind,
}
#[derive(Clone, Debug)]
enum Kind {
    Zip,
    Tar,
    Folder,
    Git(String),
    Restic(String),
}
impl Reference {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn can_ingest(&self) -> bool {
        self.blocked.is_none() && matches!(self.kind, Kind::Zip | Kind::Tar | Kind::Folder)
    }
    pub fn inspect(&self, password: &str) -> Result<Verified> {
        if let Some(why) = &self.blocked {
            return Err(why.clone());
        }
        let mut scan = Scan::default();
        let source_hash = self.read(password, &mut scan)?;
        scan.finish(self.clone(), source_hash)
    }
    fn read(&self, pw: &str, scan: &mut Scan) -> Result<String> {
        match &self.kind {
            Kind::Tar => archive::tar(self, scan),
            Kind::Zip => archive::zip(self, scan),
            Kind::Folder => archive::folder(self, scan),
            Kind::Git(commit) => repositories::read_git(&self.path, commit, scan),
            Kind::Restic(id) => repositories::read_restic(&self.path, id, pw, scan),
        }
    }
}
#[derive(Clone, Debug)]
pub struct Verified {
    source: Reference,
    proof: Provenance,
    hash: String,
    files: u64,
    bytes: u64,
    titles: Vec<String>,
    members: BTreeMap<PathBuf, Member>,
    examples: Vec<String>,
}
impl Verified {
    pub fn proof(&self) -> &Provenance {
        &self.proof
    }
    pub fn files(&self) -> u64 {
        self.files
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn titles(&self) -> &[String] {
        &self.titles
    }
    pub fn examples(&self) -> &[String] {
        &self.examples
    }
    pub fn can_ingest(&self) -> bool {
        self.source.can_ingest() && !self.proof.roots.is_empty()
    }
    pub fn export(&self, dest: &Path, password: &str) -> Result<()> {
        let source = &self.source.path;
        let protected = if matches!(self.source.kind, Kind::Git(_)) && source.ends_with(".git") {
            source.parent().ok_or("缺少 Git 工作目录")?
        } else {
            source
        };
        let parent = outside(protected, dest)?;
        let stage = tempfile::tempdir_in(parent).map_err(err)?;
        let mut scan = Scan {
            output: Some(stage.path().into()),
            ..Default::default()
        };
        let id = self.source.read(password, &mut scan)?;
        let fresh = scan.finish(self.source.clone(), id)?;
        if fresh.hash != self.hash || fresh.proof != self.proof {
            return Err("来源或范围已改变，请重新验证".into());
        }
        if inventory(stage.path())?.0 != self.hash {
            return Err("独立提取读回不匹配".into());
        }
        ylmcl_storage::atomic::rename_noclobber_blocking(stage.path(), dest).map_err(err)?;
        let _ = stage.keep();
        Ok(())
    }
}
fn outside(source: &Path, dest: &Path) -> Result<PathBuf> {
    if !dest.is_absolute() || dest.try_exists().map_err(err)? {
        return Err("请选择不存在的新目录".into());
    }
    let parent = dest
        .parent()
        .ok_or("需要父目录")?
        .canonicalize()
        .map_err(err)?;
    if parent.starts_with(source.canonicalize().map_err(err)?) {
        return Err("请在来源目录之外提取".into());
    }
    Ok(parent)
}
#[derive(Clone, Debug)]
struct Member {
    size: u64,
    index: Option<usize>,
    dir: bool,
}
#[derive(Default)]
struct Scan {
    members: BTreeMap<PathBuf, Member>,
    names: BTreeMap<String, String>,
    hashes: Map,
    worlds: BTreeMap<String, String>,
    files: u64,
    bytes: u64,
    output: Option<PathBuf>,
    index: Option<String>,
    versions: BTreeSet<String>,
    producer: String,
    completion: String,
    time: Option<u64>,
    world: Option<String>,
}
fn valid(p: &str) -> Result<()> {
    ylmcl_core::SafeRelativePath::parse(p).map_err(err)?;
    for part in p.split('/') {
        if matches!(
            part.to_ascii_lowercase().as_str(),
            ".git" | ".hg" | ".svn" | ".ylmcl" | "ylmcl-player-1"
        ) {
            return Err(format!("包含其他仓库或应用状态，不能作为普通资料接收：{p}"));
        }
    }
    Ok(())
}
impl Scan {
    fn directory(&mut self, name: &str) -> Result<()> {
        valid(name)?;
        let mut dir = PathBuf::new();
        for part in name.split('/') {
            dir.push(part);
            if self.members.get(&dir).is_some_and(|m| !m.dir) {
                return Err("文件与目录冲突".into());
            }
            if !self.members.contains_key(&dir) {
                let key = dir.to_str().ok_or("路径编码无效")?.replace('\\', "/");
                self.reserve(&key)?;
                self.hashes.insert(key, String::new());
                self.members.insert(
                    dir.clone(),
                    Member {
                        size: 0,
                        index: None,
                        dir: true,
                    },
                );
                if let Some(out) = &self.output {
                    fs::create_dir(out.join(&dir)).map_err(err)?
                }
            }
        }
        Ok(())
    }
    fn reserve(&mut self, name: &str) -> Result<()> {
        if self.names.len() >= ENTRIES
            || self
                .names
                .insert(name.to_lowercase(), name.into())
                .is_some()
        {
            return Err(format!("重复路径、大小写冲突或条目过多：{name}"));
        }
        Ok(())
    }
    fn file(
        &mut self,
        name: &str,
        size: u64,
        index: Option<usize>,
        mut read: impl FnMut(&mut Sink) -> Result<()>,
    ) -> Result<()> {
        valid(name)?;
        if name
            .rsplit('/')
            .next()
            .is_some_and(|v| v.eq_ignore_ascii_case("session.lock"))
        {
            return Ok(());
        }
        if let Some((parent, _)) = name.rsplit_once('/') {
            self.directory(parent)?
        }
        self.reserve(name)?;
        self.bytes = self
            .bytes
            .checked_add(size)
            .filter(|n| *n <= MAX)
            .ok_or("解包累计超过 64 GiB")?;
        let level = name == "level.dat" || name.ends_with("/level.dat");
        let su = name == ".serverutilities-backup.properties";
        if (level && size > 16 << 20) || (su && size > 65536) {
            return Err("世界元数据过大".into());
        }
        let output = self
            .output
            .as_ref()
            .map(|p| fs::File::create_new(p.join(name)))
            .transpose()
            .map_err(err)?;
        let mut sink = Sink {
            left: size,
            output,
            hash: Default::default(),
            data: (level || su).then(Vec::new),
        };
        read(&mut sink)?;
        if sink.left != 0 {
            return Err("条目长度不足".into());
        }
        if let Some(f) = sink.output {
            f.sync_all().map_err(err)?;
        }
        if let Some(data) = sink.data {
            if level {
                let l = ylmcl_core::world::probe::read_level(data.as_slice())?;
                let prefix = name
                    .strip_suffix("level.dat")
                    .unwrap()
                    .trim_end_matches('/');
                if self.worlds.len() >= 256 {
                    return Err("归档超过 256 个世界，请缩小范围".into());
                }
                if let Some(version) = l.version.as_ref().and_then(|v| v.name.as_ref()) {
                    self.versions.insert(version.clone());
                }
                self.worlds.insert(
                    prefix.into(),
                    format!(
                        "{} · {}",
                        l.name,
                        l.version
                            .and_then(|v| v.name)
                            .unwrap_or_else(|| "未记录版本".into())
                    ),
                );
            } else {
                archive::su(&data, self)?
            }
        }
        self.members.insert(
            name.into(),
            Member {
                size,
                index,
                dir: false,
            },
        );
        self.hashes
            .insert(name.into(), format!("{:x}", sink.hash.finalize()));
        self.files += 1;
        Ok(())
    }
    fn finish(self, source: Reference, source_hash: String) -> Result<Verified> {
        if self.files == 0 {
            return Err("没有可提取的文件".into());
        }
        let hash = digest(&self.hashes)?;
        let roots: Vec<_> = self.worlds.keys().cloned().collect();
        let outside = self
            .members
            .iter()
            .filter(|(p, m)| !m.dir && !roots.iter().any(|r| r.is_empty() || p.starts_with(r)))
            .count();
        let producer = if self.producer.is_empty() {
            source.hint.clone()
        } else {
            self.producer
        };
        let proof = Provenance {
            automatic: None,
            producer,
            artifact: source.label.clone(),
            index_hash: self.index,
            versions: self.versions.into_iter().collect(),
            completion: if self.completion.is_empty() {
                "仅验证可读取内容，生产者完成状态未知".into()
            } else {
                self.completion
            },
            reported_ms: self.time,
            producer_world: self.world,
            roots,
            outside,
            source_hash: if source_hash.is_empty() {
                hash.clone()
            } else {
                source_hash
            },
        };
        let examples = self
            .members
            .iter()
            .filter(|(_, m)| !m.dir)
            .map(|(p, _)| p.display().to_string())
            .collect();
        Ok(Verified {
            source,
            proof,
            hash,
            files: self.files,
            bytes: self.bytes,
            titles: self.worlds.into_values().collect(),
            members: self.members,
            examples,
        })
    }
}
struct Sink {
    left: u64,
    hash: sha2::Sha256,
    output: Option<fs::File>,
    data: Option<Vec<u8>>,
}
impl Write for Sink {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.left = self
            .left
            .checked_sub(b.len() as u64)
            .ok_or(io::ErrorKind::InvalidData)?;
        if let Some(f) = &mut self.output {
            f.write_all(b)?
        }
        if let Some(data) = &mut self.data {
            data.extend_from_slice(b)
        }
        self.hash.update(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Store {
    pub fn ingest(&self, view: &Verified, prior: Option<&Point>) -> Result<Catalog> {
        self.ingest_with_event(view, prior)
            .map(|(catalog, _)| catalog)
    }

    /// The just-imported item may not be the first row of a refreshed catalog.
    pub fn ingest_with_event(
        &self,
        view: &Verified,
        prior: Option<&Point>,
    ) -> Result<(Catalog, String)> {
        let event = self.capture_archive(view, prior)?;
        let catalog = self
            .catalog()
            .map_err(|e| format!("备份已写入，但未能重新读取备份库。请重新打开核对。{e}"))?;
        if !catalog.points.iter().any(|p| p.record.event == event) {
            return Err("已写入备份，但重新读取时找不到这份记录。请重新打开备份库核对。".into());
        }
        Ok((catalog, event))
    }
    fn capture_archive(&self, view: &Verified, prior: Option<&Point>) -> Result<String> {
        if !view.can_ingest() {
            return Err("仅可收录独立的世界归档，外部仓库直接复用".into());
        }
        let source = view.source.path.canonicalize().map_err(err)?;
        let dest = self.path.canonicalize().map_err(err)?;
        if source.starts_with(&dest) || dest.starts_with(&source) {
            return Err("来源与历史仓库不可重叠".into());
        }
        let current = self.points()?;
        if current.iter().any(|p| {
            matches!(&p.record.evidence, Evidence::ArchiveV1(v) if v.source_hash == view.proof.source_hash
                // Snapshots own retention independently. Restic deduplicates the data.
                && v.automatic == view.proof.automatic)
                && p.record.digest == view.hash
        }) {
            return Err("该归档已独立收录，无需重复写入".into());
        }
        let (world_id, parent) = if let Some(p) = prior {
            self.confirm(p)?;
            if view.proof.roots.len() != 1
                || matches!(&p.record.evidence,Evidence::ArchiveV1(v) if v.roots.len()!=1)
            {
                return Err("多世界归档不能整体关联到单个世界".into());
            }
            (
                p.record.origin.world_id.clone(),
                Some(p.record.event.clone()),
            )
        } else {
            (uid()?, None)
        };
        let folder = view.proof.roots[0]
            .rsplit('/')
            .next()
            .filter(|n| !n.is_empty())
            .unwrap_or("Recovered")
            .to_owned();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(err)?
            .as_millis() as u64;
        let record = Record {
            event: uid()?,
            captured_ms: now,
            logical: view.bytes,
            files: view.files,
            digest: view.hash.clone(),
            note: view.proof.artifact.clone(),
            evidence: Evidence::ArchiveV1(Box::new(view.proof.clone())),
            origin: Origin {
                world_id,
                copy_id: uid()?,
                parent,
                instance: String::new(),
                instance_name: view.proof.producer.clone(),
                folder,
                title: view.titles.join(" / "),
                components: if view.proof.roots.len() == 1 && view.proof.versions.len() == 1 {
                    vec![("game".into(), view.proof.versions[0].clone())]
                } else {
                    vec![]
                },
                last_played: None,
            },
        };
        let event = record.event.clone();
        stream::capture(self, view, record)?;
        Ok(event)
    }
}

#[cfg(test)]
mod tests;
