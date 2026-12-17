//! Import an existing local version without enrolling its original directory.
//! A match between two player files is not a distribution receipt.
use super::*;
use crate::managed_sharing;
use serde::{Deserialize, Serialize};
use ylmcl_core::launch::{installed_version, LaunchPaths};
use ylmcl_storage::deployment::{self, CheckedFile};

const RECEIPT: &str = "managed-copy.json";
#[derive(Serialize, Deserialize)]
struct Receipt {
    instance: String,
    runtime: BTreeMap<String, String>,
}
pub(crate) fn is_copy(inst: &instances::LoadedInstance) -> bool {
    !inst.is_local()
        && inst.id().starts_with("copy-i-")
        && inst.game_dir() == inst.dir.join("game")
        && inst.dir.join(RECEIPT).is_file()
}

pub(crate) fn materials(
    inst: &instances::LoadedInstance,
) -> Result<BTreeMap<String, (String, u64)>> {
    if !is_copy(inst) {
        return Ok(BTreeMap::new());
    }
    let doc: Receipt = serde_json::from_slice(&bounded(
        &checked_under(&inst.dir, Path::new(RECEIPT))?,
        32 << 20,
    )?)
    .map_err(error)?;
    if doc.instance != inst.id() {
        return Err(invalid("受管副本的来源记录不匹配"));
    }
    doc.runtime
        .into_iter()
        .map(|(p, sha)| {
            if !managed_sharing::runtime_path(&p)
                || sha.len() != 40
                || !sha.bytes().all(|v| v.is_ascii_hexdigit())
                || (p.starts_with("assets/") && !p.ends_with(&sha))
            {
                return Err(invalid("受管副本的文件记录无效"));
            }
            Ok((p, (sha, 0)))
        })
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    version: String,
    files: BTreeMap<PathBuf, String>,
    runtime: BTreeMap<String, String>,
    total: u64,
    eligible: u64,
    missing: usize,
    unverified_index: bool,
}
#[derive(Debug)]
pub struct ManagedCopy {
    source: ReviewedGame,
    parent: PathBuf,
    snapshot: Snapshot,
    free: Option<u64>,
}
impl ManagedCopy {
    pub fn name(&self) -> String {
        format!("{} · 受管副本", self.source.row.name)
    }
    pub fn source_root(&self) -> &Path {
        &self.source.row.game_dir
    }
    pub fn content_root(&self) -> &Path {
        &self.source.writable
    }
    pub fn destination(&self) -> &Path {
        &self.parent
    }
    pub fn files(&self) -> usize {
        self.snapshot.files.len()
    }
    pub fn bytes(&self) -> u64 {
        self.snapshot.total
    }
    pub fn free(&self) -> Option<u64> {
        self.free
    }
    pub fn candidates(&self) -> impl Iterator<Item = &str> {
        self.snapshot.runtime.keys().map(String::as_str)
    }
    pub fn eligible_bytes(&self) -> u64 {
        self.snapshot.eligible
    }
    pub fn unverified_index(&self) -> bool {
        self.snapshot.unverified_index
    }
    pub fn missing(&self) -> usize {
        self.snapshot.missing
    }
}

// Read-only source. Shared vanilla roots are valid inputs, never write targets.
fn read_source(inst: &instances::LoadedInstance) -> Result<ReviewedGame> {
    if !inst.is_local() {
        return Err(invalid("请选择已接入的原目录游戏"));
    }
    if !inst.is_installed() {
        return Err(invalid(
            "缺少版本说明或版本记录不完整，请先在原启动器补全游戏，再重新接入。",
        ));
    }
    let dirs = resource_install::ResourceDirs::for_instance(inst)?;
    normal(&dirs.root)?;
    let relative = dirs.writable.strip_prefix(&dirs.root).map_err(error)?;
    normal(&checked_under(&dirs.root, relative)?)?;
    Ok(ReviewedGame {
        row: Box::new(inst.summary(false)),
        writable: dirs.writable,
    })
}
fn reload(app: &AppService, expected: &ReviewedGame) -> Result<instances::LoadedInstance> {
    let inst = ordinary(app, &expected.row.id)?;
    if read_source(&inst)? != *expected {
        return Err(invalid("原游戏或目录已改变，请重新预览"));
    }
    Ok(inst)
}

fn destination(app: &AppService, source: &ReviewedGame) -> Result<PathBuf> {
    let data = app.require_data_dir()?;
    let parent = crate::storage_center::active(data, crate::storage_center::Area::Instances)?;
    no_overlap(&source.row.game_dir, data)?;
    no_overlap(&source.writable, data)?;
    let relative = parent.strip_prefix(data).map_err(|_| {
        invalid("新游戏位置在资料区外。请在存储中心将新游戏位置改回默认目录后重试。")
    })?;
    checked_under(data, relative)?;
    if parent.starts_with(&source.row.game_dir) {
        return Err(invalid("副本位置不能位于原目录内"));
    }
    if deployment::directory_volume(data) != Some("NTFS") {
        return Err(invalid("受管硬链接需要将副本放在本地 NTFS 资料区。"));
    }
    Ok(parent)
}

// Source-relative files selected with the same inheritance, rules and
// Maven coordinates as launch. Never walk an entire multi-version pool.
fn snapshot(
    app: &AppService,
    source: &ReviewedGame,
    inst: &instances::LoadedInstance,
    output: Option<&Path>,
) -> Result<Snapshot> {
    let version = inst.runtime_version()?;
    let root = &source.row.game_dir;
    let mut files = BTreeMap::new();
    let mut hashes = BTreeMap::new();
    let mut pending = Some(version.clone());
    let mut seen = BTreeSet::new();
    while let Some(v) = pending.take() {
        segment(&v)?;
        if !seen.insert(v.clone()) || seen.len() > 9 {
            return Err(invalid("版本继承关系无效"));
        }
        let doc = Path::new("versions").join(&v).join(format!("{v}.json"));
        let raw = bounded(&checked_under(root, &doc)?, 16 << 20)?;
        let json: serde_json::Value = serde_json::from_slice(&raw).map_err(error)?;
        pending = json["inheritsFrom"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        files.insert(doc, None);
        let own = Path::new("versions").join(&v).join(format!("{v}.jar"));
        if checked_under(root, &own)?.is_file() {
            files.insert(own, None);
        }
    }
    let paths = LaunchPaths::new(root, root).with_local_writable_dir(&source.writable);
    let plan = installed_version(&paths, &version).map_err(error)?;
    let jar = segment(&plan.jar_id)?;
    let client = Path::new("versions").join(jar).join(format!("{jar}.jar"));
    if !checked_under(root, &client)?.is_file() {
        return Err(invalid("缺少客户端 JAR，请先在原启动器补全这个版本。"));
    }
    files.insert(client, plan.client.and_then(|c| c.sha1));
    for lib in plan.libraries {
        let rel = Path::new("libraries").join(
            ylmcl_core::SafeRelativePath::parse(&lib.relative_path)
                .map_err(error)?
                .as_str(),
        );
        files.insert(rel, lib.sha1);
    }
    let index = plan
        .asset_index
        .as_ref()
        .and_then(|value| value["id"].as_str())
        .unwrap_or(&plan.assets);
    let mut missing = 0;
    let mut unverified_index = false;
    if !index.is_empty() {
        segment(index)?;
        let rel = Path::new("assets/indexes").join(format!("{index}.json"));
        let path = checked_under(root, &rel)?;
        if path.try_exists().map_err(error)? {
            let raw = bounded(&path, 32 << 20)?;
            let data: serde_json::Value = serde_json::from_slice(&raw).map_err(error)?;
            let objects = data["objects"]
                .as_object()
                .ok_or_else(|| invalid("资源索引缺少文件清单"))?;
            let trusted = plan
                .asset_index
                .as_ref()
                .and_then(|v| v["sha1"].as_str())
                .is_some_and(|h| ylmcl_storage::sha1_hex(&raw) == h);
            unverified_index = !trusted;
            for entry in objects.values() {
                let sha = entry["hash"]
                    .as_str()
                    .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    .ok_or_else(|| invalid("资源索引中的文件指纹无效"))?;
                files.insert(
                    PathBuf::from(format!("assets/objects/{}/{sha}", &sha[..2])),
                    trusted.then(|| sha.to_owned()),
                );
            }
            files.insert(rel, None);
        } else {
            missing += 1;
        }
    }
    let cache = app.configured_file_cache(None).ok().flatten();
    let mut total = 0u64;
    let mut eligible = 0;
    let mut runtime = BTreeMap::new();
    for (rel, expected) in files {
        let from = checked_under(root, &rel)?;
        if !from.try_exists().map_err(error)? {
            missing += 1;
            continue;
        }
        let mut file = CheckedFile::open(&from).map_err(error)?;
        let size = file.state().map_err(error)?.len;
        let (sha, strong) = file.digest().map_err(error)?;
        drop(file);
        let key = rel
            .to_str()
            .ok_or_else(|| invalid("文件路径无法识别"))?
            .replace('\\', "/");
        if size > 0
            && expected.as_ref() == Some(&sha)
            && managed_sharing::runtime_path(&key)
            && managed_sharing::recoverable(cache.as_deref(), &key, &sha, size, &strong)
        {
            runtime.insert(key, sha);
            eligible += size;
        }
        if let Some(dst) = output {
            let path = dst.join(&rel);
            fs::create_dir_all(path.parent().unwrap()).map_err(error)?;
            if ylmcl_storage::copy_hash::copy_sha256(&from, &path, true)
                .map_err(error)?
                .0
                != strong
            {
                return Err(invalid("复制期间文件已改变，请重新预览"));
            }
        }
        total += size;
        hashes.insert(rel, strong);
    }
    for (base, names) in [
        (
            root,
            &[
                "assets/log_configs",
                "assets/virtual",
                "resources",
                "cache/log4j2.xml",
            ][..],
        ),
        (&source.writable, CONTENT),
        (
            &source.writable,
            &["options.txt", "optionsof.txt", "optionsshaders.txt"][..],
        ),
    ] {
        for name in names {
            let rel = Path::new(name);
            let from = checked_under(base, rel)?;
            if !from.try_exists().map_err(error)? {
                continue;
            }
            let mut group = BTreeMap::new();
            let dst = output.map(|p| p.join(rel));
            if let Some(d) = &dst {
                fs::create_dir_all(d.parent().unwrap()).map_err(error)?;
            }
            tree(&from, dst.as_deref(), rel, &mut group)?;
            for (path, digest) in group {
                total += fs::metadata(checked_under(base, &path)?)
                    .map_err(error)?
                    .len();
                if hashes.insert(path, digest).is_some() {
                    return Err(invalid("副本文件冲突"));
                }
            }
        }
    }
    Ok(Snapshot {
        version,
        files: hashes,
        runtime,
        total,
        eligible,
        missing,
        unverified_index,
    })
}
impl AppService {
    pub fn review_managed_copy(&self, id: &str) -> Result<ManagedCopy> {
        let inst = ordinary(self, id)?;
        // Preview does not acquire a writer lock in the original directory.
        let source = read_source(&inst)?;
        let parent = destination(self, &source)?;
        let snapshot = snapshot(self, &source, &inst, None)?;
        let free = deployment::available_space(self.require_data_dir()?).map_err(error)?;
        Ok(ManagedCopy {
            source,
            parent,
            snapshot,
            free,
        })
    }
    pub fn create_managed_copy(&self, review: &ManagedCopy) -> Result<InstanceSummary> {
        let inst = reload(self, &review.source)?;
        if !inst.is_local() || destination(self, &review.source)? != review.parent {
            return Err(invalid("来源或存放位置已改变，请重新预览"));
        }
        let _lease = self.stopped(&inst)?;
        let data = self.require_data_dir()?;
        if deployment::available_space(data)
            .map_err(error)?
            .is_some_and(|f| f < review.bytes())
        {
            return Err(invalid("副本空间不足，原游戏保持不变"));
        }
        let stage = tempfile::tempdir_in(data).map_err(error)?;
        let game = stage.path().join("game");
        fs::create_dir(&game).map_err(error)?;
        if snapshot(self, &review.source, &inst, Some(&game))? != review.snapshot
            || snapshot(self, &review.source, &inst, None)? != review.snapshot
        {
            return Err(invalid("原游戏的内容已改变，请重新预览。未创建副本。"));
        }
        let id = format!("copy-{}", instances::new_instance_id(&review.parent));
        let dest = review.parent.join(&id);
        instances::independent_document(
            &inst,
            stage.path(),
            &id,
            &review.snapshot.version,
            Some((&review.name(), &inst.document.identity)),
        )?;
        let receipt = Receipt {
            instance: id.clone(),
            runtime: review.snapshot.runtime.clone(),
        };
        insert(&stage.path().join(RECEIPT), &receipt)?;
        let staged =
            instances::load_instance_dir(data, stage.path()).map_err(|e| invalid(e.message))?;
        if !staged.is_installed() || materials(&staged)?.len() != review.snapshot.runtime.len() {
            return Err(invalid("副本校验未通过，未添加到游戏库"));
        }
        reload(self, &review.source)?;
        if destination(self, &review.source)? != review.parent {
            return Err(invalid("存放位置已改变，请重新预览"));
        }
        fs::create_dir_all(&review.parent).map_err(error)?;
        publish(stage, &dest)?;
        self.instance(&id).map_err(|e| {
            invalid(format!(
                "副本已创建在 {}，重新读取失败，请刷新游戏库。{}",
                dest.display(),
                e.message
            ))
        })
    }
}
