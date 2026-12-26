//! Per-device opt-in. Never load instructions or local paths from an imported repository.
use super::*;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub feed: String,
    stamp: String,
    pub bytes: u64,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    id: String,
    pub folder: PathBuf,
    pub generic: bool,
    pub enabled: bool,
}
#[derive(Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Policy {
    feeds: Vec<Feed>,
    pinned: BTreeSet<String>,
    retired: BTreeSet<String>,
    observed: BTreeMap<String, u64>,
    next: usize,
    cursor: BTreeMap<String, usize>,
}
#[derive(Clone)]
pub struct Cycle {
    file: PathBuf,
    policy: Policy,
    pub report: String,
}
fn receipt(p: &Point) -> Option<&Receipt> {
    match &p.record.evidence {
        Evidence::ArchiveV1(a) => a.automatic.as_ref(),
        _ => None,
    }
}
fn free(path: &Path, need: u64) -> Result<()> {
    if ylmcl_storage::deployment::available_space(path)
        .map_err(err)?
        .is_some_and(|n| n < need.saturating_add(256 << 20))
    {
        return Err("空间不足，需另留 256 MiB 余量".into());
    }
    Ok(())
}
fn load(path: &Path) -> Result<Policy> {
    if !path.try_exists().map_err(err)? {
        return Ok(Policy::default());
    }
    if plain(path)?.len() > 16 << 20 {
        return Err("本机自动归档记录过大".into());
    }
    serde_json::from_reader(archive::open(path)?).map_err(err)
}
fn key(value: impl Serialize) -> Result<String> {
    Ok(format!(
        "{:x}",
        sha2::Sha256::digest(serde_json::to_vec(&value).map_err(err)?)
    ))
}
fn policy_file(store: &Store, base: &Path) -> Result<PathBuf> {
    Ok(base.join(format!(
        "{}.json",
        key((store.id(), store.path.canonicalize().map_err(err)?))?
    )))
}
impl Cycle {
    pub fn open(store: &Store, base: &Path) -> Result<Self> {
        let file = policy_file(store, base)?;
        Ok(Self {
            policy: load(&file)?,
            file,
            report: String::new(),
        })
    }
    #[cfg(test)]
    pub(super) fn age_observations(&mut self, s: &Store) -> Result<()> {
        let mut p = self.policy.clone();
        for since in p.observed.values_mut() {
            *since = since.saturating_sub(121)
        }
        self.save(s, p)
    }
    pub fn feeds(&self) -> &[Feed] {
        &self.policy.feeds
    }
    fn validate(&self, s: &Store) -> Result<()> {
        if self.file != policy_file(s, self.file.parent().ok_or("设置路径无效")?)?
            || load(&self.file)? != self.policy
        {
            return Err("仓库或本机方案已变化，请重新打开".into());
        }
        Ok(())
    }
    fn save(&mut self, s: &Store, p: Policy) -> Result<()> {
        self.validate(s)?;
        if self.policy == p {
            return Ok(());
        }
        if serde_json::to_vec(&p).map_err(err)?.len() > 12 << 20 {
            return Err("自动归档记录过大，未替换设置".into());
        }
        let parent = self.file.parent().ok_or("设置目录无效")?;
        fs::create_dir_all(parent).map_err(err)?;
        if parent
            .canonicalize()
            .map_err(err)?
            .starts_with(s.path.canonicalize().map_err(err)?)
        {
            return Err("自动归档设置不能写入历史仓库".into());
        }
        ylmcl_storage::atomic::write_json_atomic_blocking(&self.file, &p).map_err(err)?;
        self.policy = p;
        Ok(())
    }
    pub fn subscribe(&mut self, s: &Store, path: &Path, generic: bool) -> Result<()> {
        if !path.is_absolute() || !plain(path)?.is_dir() {
            return Err("请选择本地完整 ZIP 备份专用目录".into());
        }
        let folder = path.canonicalize().map_err(err)?;
        check_folder(s, &folder)?;
        let mut p = self.policy.clone();
        if p.feeds.iter().any(|f| f.folder == folder) {
            return Err("此来源已登记，可直接恢复接收".into());
        }
        if p.feeds.len() >= 16 {
            return Err("每库最多登记 16 个来源".into());
        }
        p.next = p.feeds.len();
        p.feeds.push(Feed {
            id: uid()?,
            folder,
            generic,
            enabled: true,
        });
        self.save(s, p)
    }
    pub fn forget_source(&mut self, s: &Store, i: usize) -> Result<()> {
        let mut p = self.policy.clone();
        if i >= p.feeds.len() {
            return Err("来源已变化".into());
        }
        let f = p.feeds.remove(i);
        p.cursor.remove(&f.id);
        p.observed
            .retain(|k, _| !k.starts_with(&format!("{}:", f.id)));
        self.save(s, p)
    }
    pub fn toggle(&mut self, s: &Store, i: usize) -> Result<()> {
        let mut p = self.policy.clone();
        let f = p.feeds.get_mut(i).ok_or("来源已变化")?;
        f.enabled = !f.enabled;
        self.save(s, p)
    }
    pub fn pinned(&self, p: &Point) -> bool {
        self.policy.pinned.contains(&p.record.event)
    }
    pub fn pin(&mut self, s: &Store, point: &Point) -> Result<()> {
        s.confirm(point)?;
        let mut p = self.policy.clone();
        if !p.pinned.remove(&point.record.event) {
            p.pinned.insert(point.record.event.clone());
        }
        self.save(s, p)
    }
    /// Process one feed per turn. Oldest first to give imminent rotation priority.
    pub fn turn(&mut self, s: &Store) -> Result<()> {
        self.turn_catalog(s).map(drop)
    }
    pub fn turn_catalog(&mut self, s: &Store) -> Result<Catalog> {
        self.validate(s)?;
        let mut p = self.policy.clone();
        let len = p.feeds.len();
        let Some(i) = (0..len)
            .map(|j| (p.next % len + j) % len)
            .find(|i| p.feeds[*i].enabled)
        else {
            self.report = "没有启用的自动来源".into();
            return s.catalog();
        };
        p.next = (i + 1) % len;
        let feed = p.feeds[i].clone();
        let r = receive(s, &feed, &mut p);
        self.save(s, p)?;
        let (message, catalog) = r?;
        self.report = format!("{} · {}", feed.folder.display(), message);
        Ok(catalog)
    }
}
fn check_folder(s: &Store, path: &Path) -> Result<()> {
    let repo = s.path.canonicalize().map_err(err)?;
    if !plain(path)?.is_dir()
        || path.canonicalize().map_err(err)? != path
        || path.starts_with(&repo)
        || repo.starts_with(path)
        || path.join(".git").exists()
        || path.join("level.dat").exists()
        || path.join("keys").is_dir() && path.join("snapshots").is_dir()
    {
        return Err("请选择独立的完整归档目录，不能使用世界或仓库".into());
    }
    Ok(())
}
fn stamp(path: &Path) -> Result<(SystemTime, u64, String)> {
    let m = plain(path)?;
    let t = m.modified().map_err(err)?;
    Ok((t, m.len(), key((path, m.len(), t))?))
}
fn receive(s: &Store, f: &Feed, p: &mut Policy) -> Result<(String, Catalog)> {
    check_folder(s, &f.folder)?;
    let points = s.points()?;
    let known: BTreeSet<_> = points
        .iter()
        .filter_map(receipt)
        .filter(|r| r.feed == f.id)
        .map(|r| r.stamp.clone())
        .collect();
    let mut files = Vec::new();
    let mut total = 0u64;
    let mut skipped = 0;
    let mut waiting = 0;
    let mut added = 0;
    let mut first = None;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(err)?
        .as_secs();
    let mut observed = BTreeMap::new();
    for (i, item) in fs::read_dir(&f.folder).map_err(err)?.enumerate() {
        if i >= 10000 {
            return Err("来源超过 10000 项，请缩小范围".into());
        }
        let path = item.map_err(err)?.path();
        if !path
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("zip"))
        {
            continue;
        }
        let Ok((t, n, k)) = stamp(&path) else {
            skipped += 1;
            continue;
        };
        total = total.saturating_add(n);
        // Unscoped legacy marks may be explicit retirements.
        let observed_key = format!("{}:{k}", f.id);
        if known.contains(&k) || p.retired.contains(&k) || p.retired.contains(&observed_key) {
            continue;
        }
        let since = p.observed.get(&observed_key).copied().unwrap_or(now);
        if f.generic {
            observed.insert(observed_key, since);
        }
        if t.elapsed().unwrap_or_default() < Duration::from_secs(120) {
            waiting += 1;
            continue;
        }
        files.push((t, path, n, k, since));
    }
    p.observed
        .retain(|k, _| !k.starts_with(&format!("{}:", f.id)));
    p.observed.extend(observed);
    files.sort();
    let cursor = p.cursor.entry(f.id.clone()).or_default();
    let offset = *cursor;
    if !files.is_empty() {
        let n = files.len();
        files.rotate_left(*cursor % n);
        *cursor = offset % n;
    }
    let indexed = ["backups.json", "backups.json5"]
        .iter()
        .any(|n| f.folder.join(n).exists());
    let mut budget = 4;
    if !indexed && !f.generic {
        return Err("未发现 FTB 成功索引，未自动接收".into());
    }
    for (_, path, n, k, since) in files {
        if budget == 0 {
            waiting += 1;
            continue;
        }
        if !indexed && (!f.generic || now.saturating_sub(since) < 120) {
            waiting += 1;
            continue;
        }
        budget -= 1;
        let attempt = || -> Result<()> {
            let item = Reference::archive(&path)?;
            if !item.can_ingest() {
                return Err("未完成或链片段".into());
            }
            let mut meta = Scan::default();
            archive::metadata(&path, &mut meta, Some(&mut archive::open(&path)?), true)?;
            if indexed && meta.index.is_none() {
                return Err("没有匹配的成功索引".into());
            }

            let mut v = item.inspect("")?;
            if !v.can_ingest() || stamp(&path)?.2 != k || v.proof.index_hash != meta.index {
                return Err("没有世界或来源变化".into());
            }
            free(s.path(), v.bytes)?;
            v.proof.automatic = Some(Receipt {
                feed: f.id.clone(),
                stamp: k,
                bytes: n,
            });
            s.capture_archive(&v, None)?;
            Ok(())
        };
        match attempt() {
            Ok(()) => added += 1,
            Err(e) => {
                *cursor += 1;
                skipped += 1;
                first.get_or_insert(format!("{} · {e}", path.display()));
            }
        }
    }
    let points = if added > 0 { s.points()? } else { points };
    let bytes = super::super::size(s.path())?;
    let equivalent: u64 = points
        .iter()
        .filter_map(receipt)
        .filter(|r| r.feed == f.id)
        .map(|r| r.bytes)
        .fold(0, u64::saturating_add);
    let diff = i128::from(equivalent) - i128::from(total) - i128::from(bytes);
    let comparison = if diff > 0 {
        format!("少 {diff}")
    } else {
        format!("多 {}", -diff)
    };
    Ok((format!("新增 {added} 份，待复查 {waiting} 份，跳过 {skipped} 份。{}\n来源文件夹里的 ZIP 占 {total} 字节，备份库共占 {} 字节，合计 {} 字节。与只保留这批已收录的原始 ZIP（{equivalent} 字节）相比，当前占用{comparison} 字节。合计包含其他来源的备份和未收录的 ZIP。",first.unwrap_or_default(),bytes,total.saturating_add(bytes)),Catalog{repository:s.id(),points,bytes}))
}

#[derive(Clone, PartialEq, Eq)]
pub struct Review {
    pub points: Vec<Point>,
    all: Vec<Location>,
    keep: usize,
    // A one-review assertion, bound to the exact snapshot set in 'all'.
    lineage: Option<BTreeSet<String>>,
}
impl Review {
    pub fn confirmed_count(&self) -> Option<usize> {
        self.lineage.as_ref().map(BTreeSet::len)
    }
    pub fn space_only(&self) -> bool {
        self.keep == usize::MAX
    }
}
impl Cycle {
    pub fn retention_feed(&self, point: &Point) -> Option<&Feed> {
        let Evidence::ArchiveV1(a) = &point.record.evidence else {
            return None;
        };
        if a.roots.len() != 1 {
            return None;
        }
        let receipt = a.automatic.as_ref()?;
        self.policy.feeds.iter().find(|f| f.id == receipt.feed)
    }
    pub fn preview(&self, c: &Catalog, keep: usize) -> Review {
        self.build_review(c, keep, None)
    }
    /// The player explicitly identifies these exact events as one copy's history.
    /// Never extend that decision to another event, including future arrivals.
    pub fn preview_lineage(
        &self,
        c: &Catalog,
        keep: usize,
        events: &BTreeSet<String>,
    ) -> Result<Review> {
        let mut members = c.points.iter().filter(|p| events.contains(&p.record.event));
        let first = members
            .next()
            .and_then(|p| self.retention_feed(p))
            .ok_or("请选择同一份存档的自动备份")?;
        let mut count = 1;
        for p in members {
            if self.retention_feed(p) != Some(first) {
                return Err("请只选择同一来源的备份，每份只能含一个世界。".into());
            }
            count += 1;
        }
        if count < 2 || count != events.len() {
            return Err("请勾选至少两份仍在库中的自动备份，或取消勾选。".into());
        }
        Ok(self.build_review(c, keep, Some(events)))
    }
    fn build_review(&self, c: &Catalog, keep: usize, lineage: Option<&BTreeSet<String>>) -> Review {
        let parents: BTreeSet<_> = c
            .points
            .iter()
            .filter_map(|p| p.record.origin.parent.as_ref())
            .collect();
        let mut counts = BTreeMap::new();
        let mut items = Vec::new();
        for pt in &c.points {
            let Some(feed) = self.retention_feed(pt) else {
                continue;
            };
            let Evidence::ArchiveV1(a) = &pt.record.evidence else {
                continue;
            };
            let origin = &pt.record.origin;
            // Feed is an isolation boundary. Names, paths, timestamps and
            // producer labels cannot establish a shared world or writable copy.
            let identity = match lineage {
                Some(ids) if ids.contains(&pt.record.event) => None,
                Some(_) => continue,
                None if !origin.world_id.is_empty() && !origin.copy_id.is_empty() => {
                    Some((&origin.world_id, &origin.copy_id))
                }
                None => continue,
            };
            items.push((
                a.reported_ms.unwrap_or(pt.record.captured_ms),
                pt,
                (&feed.id, identity),
            ));
        }
        items.sort_by_key(|(time, pt, _)| std::cmp::Reverse((*time, pt.record.captured_ms)));
        let mut points = vec![];
        for (_, pt, group) in items {
            let count = counts.entry(group).or_insert(0);
            *count += 1;
            if *count > keep.max(1) && !parents.contains(&pt.record.event) && !self.pinned(pt) {
                points.push(pt.clone());
            }
        }
        points.reverse();
        points.truncate(12);
        Review {
            points,
            all: c.points.iter().map(|p| p.location.clone()).collect(),
            keep,
            lineage: lineage.cloned(),
        }
    }
    /// An explicit destructive operation. Revalidate the exact list under the store lease.
    pub fn apply(&mut self, s: &Store, review: &Review) -> Result<()> {
        self.validate(s)?;
        let before = s.catalog()?;
        let fresh = match &review.lineage {
            Some(ids) => self.preview_lineage(&before, review.keep, ids)?,
            None => self.preview(&before, review.keep),
        };
        if &fresh != review {
            return Err("预览已变化，请重新确认".into());
        }
        let locks = s.path().join("locks");
        let exclusive = || -> Result<()> {
            if locks.try_exists().map_err(err)?
                && fs::read_dir(&locks).map_err(err)?.next().is_some()
            {
                return Err("检测到外部仓库锁，请先结束外部维护".into());
            }
            Ok(())
        };
        exclusive()?;
        free(s.path(), 128 << 20)?;
        s.check()?;
        let mut policy = self.policy.clone();
        let mut ids = vec![];
        for pt in &review.points {
            ids.push(s.resolve(pt)?.id);
            let r = receipt(pt).ok_or("仅能整理自动记录")?;
            policy.retired.insert(format!("{}:{}", r.feed, r.stamp));
        }
        exclusive()?;
        self.save(s, policy)?;
        if !ids.is_empty() {
            s.repo.delete_snapshots(&ids).map_err(err)?;
        }
        let result = bounded(|| {
            let mut opts = PruneOptions::default().instant_delete(true);
            opts.max_repack = "128MiB".parse().map_err(err)?;
            opts.max_unused = "0%".parse().map_err(err)?;
            let plan = s.repo.prune_plan(&opts).map_err(err)?;
            free(s.path(), plan.stats.size_sum().repack)?;
            s.repo.prune(&opts, plan).map_err(err)?;
            Ok(())
        })
        .and_then(|_| s.check());
        result.map_err(|e| {
            format!(
                "已移除 {} 份备份，但空间整理或检查还没完成。请暂时不要改动备份库，重新校验全部备份。{e}",
                ids.len()
            )
        })?;
        let after = s.catalog()?;
        self.report = format!(
            "已移除 {} 份自动备份。整理前 {} 字节，整理后 {} 字节，净释放 {} 字节。",
            ids.len(),
            before.bytes,
            after.bytes,
            i128::from(before.bytes) - i128::from(after.bytes)
        );
        Ok(())
    }
}
