//! A Mod batch is one scoped observation and one ordered mutation, not a loop
//! of unrelated requests. Revalidate the touched names at the final write.
use super::*;
use crate::{
    game_files::GameDirs,
    instances,
    modpack::pack_intent::{BatchChoices, Choice},
    resource_install::{self as resources, DependencySubject, DependencyWarning},
};
use std::collections::{BTreeSet, HashMap, HashSet};
use ylmcl_contract::DependencyKind;

#[derive(Debug)]
pub struct ModToggleOutcome {
    pub row_id: String,
    pub result: Result<Vec<String>, CommandError>,
}

#[derive(Debug)]
pub struct ModBatchReport {
    pub outcomes: Vec<ModToggleOutcome>,
    /// Files can reach their requested state before the pack journal settles.
    pub intent_error: Option<CommandError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModImpact {
    pub dependent: String,
    pub provider: String,
    pub dependency: String,
    supplier: String,
}

/// A review is returned before journaling or changing any file. No lease is
/// held while the player decides. The next request computes its own impact.
pub enum ModToggleDecision {
    Confirm(Vec<ModImpact>),
    Applied(ModBatchReport, Option<Box<ModReview>>),
}

impl ModToggleDecision {
    /// Get the report only when the action actually ran.
    pub fn into_report(self) -> Option<ModBatchReport> {
        match self {
            Self::Applied(report, _) => Some(report),
            Self::Confirm(_) => None,
        }
    }
}

struct Toggle {
    row_id: String,
    relative: String,
    active: PathBuf,
    disabled: PathBuf,
    before: bool,
    identity: Identity,
    displayed: Option<JarObservation>,
    receipt: Option<usize>,
}

impl Toggle {
    fn path(&self, enabled: bool) -> &Path {
        if enabled {
            &self.active
        } else {
            &self.disabled
        }
    }

    fn check(&self, enabled: bool) -> Result<(), CommandError> {
        if resources::observe_resource_slot(&self.active, &self.disabled)? != Some(enabled) {
            return Err(invalid_argument("Mod 位置已改变，请刷新后重试。"));
        }
        require_mod_identity(self.path(enabled), self.identity)
    }
}

/// The cache never decides what a path now names. The Windows read handle
/// denies ordinary writes to that object, including through a hard-link peer.
struct FileProof {
    identity: Identity,
    sha1: String,
    _guard: CheckedFile,
}

#[derive(Default)]
struct BodyEvidence(HashMap<PathBuf, FileProof>);

impl BodyEvidence {
    fn digest(&mut self, path: &Path) -> Result<String, CommandError> {
        let mut file = CheckedFile::open(path).map_err(|e| storage_error(path, "检查", e))?;
        let identity = file
            .state()
            .map_err(|e| storage_error(path, "核对文件", e))?
            .id;
        if cfg!(windows) {
            if let Some(proof) = self.0.get(path).filter(|p| p.identity == identity) {
                return Ok(proof.sha1.clone());
            }
        }
        let sha1 = file.sha1().map_err(|e| storage_error(path, "核对", e))?;
        self.0.insert(
            path.to_owned(),
            FileProof {
                identity,
                sha1: sha1.clone(),
                _guard: file,
            },
        );
        Ok(sha1)
    }

    fn covers(&mut self, path: &Path, receipt: &ResourceReceipt) -> Option<bool> {
        match fs::symlink_metadata(path) {
            Ok(meta) => Some(
                meta.is_file()
                    && (receipt.size_bytes == 0 || meta.len() == receipt.size_bytes)
                    && self
                        .digest(path)
                        .is_ok_and(|hash| hash.eq_ignore_ascii_case(&receipt.sha1)),
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => Some(false),
        }
    }

    fn renamed(&mut self, from: &Path, to: &Path) {
        if let Some(proof) = self.0.remove(from) {
            self.0.insert(to.to_owned(), proof);
        }
    }
}

/// Index only relationships potentially affected by the selected receipts.
#[derive(Default)]
struct Relations {
    peers: HashMap<usize, BTreeSet<usize>>,
    required: Vec<(usize, usize, usize)>,
}

impl Relations {
    fn build(receipts: &[ResourceReceipt], selected: &HashMap<usize, usize>) -> Self {
        type Selector<'a> = (&'a str, Option<&'a Path>, &'a str);
        let mut projects = HashMap::<Selector<'_>, Vec<usize>>::new();
        let mut pins = HashMap::<Selector<'_>, Vec<usize>>::new();
        for (n, r) in receipts.iter().enumerate() {
            let parent = Path::new(&r.relative_path).parent();
            projects
                .entry((&r.source_id, parent, &r.project_id))
                .or_default()
                .push(n);
            pins.entry((&r.source_id, parent, DependencySubject::from(r).pin_id()))
                .or_default()
                .push(n);
        }
        let mut result = Self::default();
        for &n in selected.keys() {
            let r = &receipts[n];
            let parent = Path::new(&r.relative_path).parent();
            if let Some(rows) = projects.get(&(r.source_id.as_str(), parent, r.project_id.as_str()))
            {
                result
                    .peers
                    .entry(n)
                    .or_default()
                    .extend(rows.iter().copied().filter(|&p| p != n));
            }
        }
        for (owner, r) in receipts.iter().enumerate() {
            let parent = Path::new(&r.relative_path).parent();
            for (rule_index, rule) in r.dependencies.iter().enumerate() {
                if rule.kind == DependencyKind::Embedded {
                    continue;
                }
                // Exact versions can be specified without a project.
                let matches = if let Some(pin) = &rule.file_id {
                    pins.get(&(r.source_id.as_str(), parent, pin.as_str()))
                } else if let Some(project) = &rule.project_id {
                    projects.get(&(r.source_id.as_str(), parent, project.as_str()))
                } else {
                    None
                };
                for &supplier in matches.into_iter().flatten() {
                    if owner == supplier
                        || !DependencySubject::from(&receipts[supplier])
                            .satisfies(&r.source_id, rule)
                    {
                        continue;
                    }
                    let owner_selected = selected.contains_key(&owner);
                    let supplier_selected = selected.contains_key(&supplier);
                    if owner_selected {
                        result.peers.entry(owner).or_default().insert(supplier);
                    }
                    if supplier_selected {
                        result.peers.entry(supplier).or_default().insert(owner);
                    }
                    if owner_selected && supplier_selected && rule.kind == DependencyKind::Required
                    {
                        result.required.push((owner, supplier, rule_index));
                    }
                }
            }
        }
        result
    }

    fn assessment(
        &self,
        target: &Toggle,
        receipts: &[ResourceReceipt],
        enabled: bool,
        observe: impl FnMut(&ResourceReceipt) -> Option<bool>,
    ) -> Result<Vec<DependencyWarning>, CommandError> {
        let Some(n) = target.receipt else {
            return Ok(Vec::new());
        };
        let receipt = &receipts[n];
        let result = resources::assess_observed_transition(
            self.peers
                .get(&n)
                .into_iter()
                .flatten()
                .map(|&i| &receipts[i]),
            (!enabled).then_some(receipt),
            enabled.then(|| DependencySubject::from(receipt)),
            observe,
        );
        result.blocking.map_or(Ok(result.warnings), Err)
    }
}

struct Batch<'a> {
    data: &'a Path,
    instance: &'a instances::LoadedInstance,
    _guard: &'a runtime::GameWriteGuard,
    results: BTreeMap<String, Result<Vec<DependencyWarning>, CommandError>>,
    local: LocalDependencies,
    dirs: GameDirs,
    mods: PathBuf,
    canonical_mods: PathBuf,
    directory_identity: Identity,
    enabled: bool,
    targets: Vec<Toggle>,
    receipts: Vec<ResourceReceipt>,
    selected: HashMap<usize, usize>,
    relations: Relations,
    evidence: BodyEvidence,
}

impl Batch<'_> {
    fn confirm_source(&self, target: &Toggle) -> Result<(), CommandError> {
        if ylmcl_storage::directory_identity(&self.mods)
            .map_err(|e| storage_error(&self.mods, "核对模组文件夹", e))?
            != Some(self.directory_identity)
            || self
                .mods
                .canonicalize()
                .map_err(|e| storage_error(&self.mods, "定位模组文件夹", e))?
                != self.canonical_mods
        {
            return Err(invalid_argument("Mod 目录已变化，未写入。请刷新列表。"));
        }
        target.check(target.before)
    }

    /// Stable ordering preserves each intermediate dependency state. Changes
    /// that don't need each other remain independent. If a proposed enable
    /// would conflict with another proposed enable, neither gets an arbitrary
    /// advantage from its place in the selection.
    fn plan(&mut self) -> (Vec<usize>, HashMap<usize, CommandError>) {
        let mut rejected = HashMap::new();
        let selected_paths: HashMap<_, _> = self
            .selected
            .iter()
            .map(|(&receipt, &target)| (self.receipts[receipt].receipt_id.as_str(), target))
            .collect();
        for (i, target) in self
            .targets
            .iter()
            .enumerate()
            .filter(|(_, t)| t.before != self.enabled)
        {
            let verdict = self
                .relations
                .assessment(target, &self.receipts, self.enabled, |r| {
                    let path = if let Some(&index) = selected_paths.get(r.receipt_id.as_str()) {
                        if !self.enabled && index != i {
                            // Projected disabled peers are not part of the final
                            // active set. The current target still needs proof
                            // that its prior bytes really supplied the rule.
                            return None;
                        }
                        self.targets[index]
                            .path(self.targets[index].before)
                            .to_owned()
                    } else {
                        self.dirs.root.join(&r.relative_path)
                    };
                    self.evidence.covers(&path, r)
                });
            if let (Err(problem), Some(n)) = (verdict, target.receipt) {
                // Stale source evidence cannot veto an edited local JAR.
                if !self.enabled
                    || self.evidence.covers(target.path(false), &self.receipts[n]) == Some(true)
                {
                    rejected.insert(i, problem);
                }
            }
        }
        let mut edges = vec![BTreeSet::new(); self.targets.len()];
        let mut incoming = vec![0usize; self.targets.len()];
        for &(owner, supplier, rule_idx) in &self.relations.required {
            let (owner_i, supplier_i) = (self.selected[&owner], self.selected[&supplier]);
            let (a, b) = (&self.targets[owner_i], &self.targets[supplier_i]);
            if a.before == self.enabled
                || b.before == self.enabled
                || rejected.contains_key(&owner_i)
                || rejected.contains_key(&supplier_i)
                || self
                    .evidence
                    .covers(a.path(a.before), &self.receipts[owner])
                    != Some(true)
                || self
                    .evidence
                    .covers(b.path(b.before), &self.receipts[supplier])
                    != Some(true)
            {
                continue;
            }
            let source = &self.receipts[owner].source_id;
            let rule = &self.receipts[owner].dependencies[rule_idx];
            let retained_supplier =
                self.relations
                    .peers
                    .get(&owner)
                    .into_iter()
                    .flatten()
                    .any(|&other| {
                        if self
                            .selected
                            .get(&other)
                            .is_some_and(|&i| self.targets[i].before && !self.enabled)
                        {
                            return false;
                        }
                        let receipt = &self.receipts[other];
                        DependencySubject::from(receipt).satisfies(source, rule)
                            && self
                                .evidence
                                .covers(&self.dirs.root.join(&receipt.relative_path), receipt)
                                == Some(true)
                    });
            if retained_supplier {
                continue;
            }
            let (first, after) = if self.enabled {
                (supplier_i, owner_i)
            } else {
                (owner_i, supplier_i)
            };
            if edges[first].insert(after) {
                incoming[after] += 1;
            }
        }
        let mut ready: BTreeSet<_> = (0..self.targets.len())
            .filter(|i| !rejected.contains_key(i) && incoming[*i] == 0)
            .collect();
        let mut order = Vec::with_capacity(ready.len());
        while let Some(n) = ready.pop_first() {
            order.push(n);
            for &next in &edges[n] {
                incoming[next] -= 1;
                if incoming[next] == 0 {
                    ready.insert(next);
                }
            }
        }
        for (i, _) in incoming.into_iter().enumerate().filter(|(_, n)| *n != 0) {
            rejected.entry(i).or_insert_with(|| {
                invalid_argument(
                    "所选项存在循环依赖或依赖循环中的文件，无法按安全顺序启停；未更改该项。",
                )
            });
        }
        (order, rejected)
    }

    fn apply(&mut self, at: usize) -> Result<Vec<DependencyWarning>, CommandError> {
        let target = &self.targets[at];
        self.confirm_source(target)?;
        let mut warnings = Vec::new();
        if target.before != self.enabled {
            let verdict = self
                .relations
                .assessment(target, &self.receipts, self.enabled, |r| {
                    self.evidence
                        .covers(&self.dirs.root.join(&r.relative_path), r)
                });
            match verdict {
                Ok(notes) => warnings = notes,
                Err(problem) => {
                    let receipt = target.receipt.expect("only a receipt has dependency rules");
                    if !self.enabled
                        || self
                            .evidence
                            .covers(target.path(false), &self.receipts[receipt])
                            == Some(true)
                    {
                        return Err(problem);
                    }
                }
            }
        }
        // Hashing a related file can take time. Confirm the selected object
        // again; the replace-free rename then refuses a competing target.
        let _selected = if let Some(seen) = &target.displayed {
            let path = target.path(target.before);
            let file = CheckedFile::open(path).map_err(|e| storage_error(path, "检查", e))?;
            if file
                .state()
                .map_err(|e| storage_error(path, "核对文件", e))?
                .id
                != target.identity
                || !seen.still_matches(path)
            {
                return Err(invalid_argument("所选文件已变化，请核对后重新选择。"));
            }
            Some(file)
        } else {
            None
        };
        target.check(target.before)?;
        if let Some(n) = target.receipt {
            resources::apply_receipted_slot(
                self.data,
                &target.active,
                &target.disabled,
                target.before,
                self.enabled,
                &mut self.receipts[n],
            )?;
        } else {
            resources::set_resource_slot(
                &target.active,
                &target.disabled,
                target.before,
                self.enabled,
            )?;
        }
        target.check(self.enabled)?;
        if target.before != self.enabled {
            self.evidence
                .renamed(target.path(target.before), target.path(self.enabled));
        }
        Ok(warnings)
    }

    fn execute(&mut self) -> Result<ModBatchReport, CommandError> {
        let mut results = std::mem::take(&mut self.results);
        let (order, rejected) = self.plan();
        for (i, reason) in rejected {
            results.insert(self.targets[i].row_id.clone(), Err(reason));
        }
        let after = if self.enabled {
            Choice::Keep
        } else {
            Choice::Disabled
        };
        let mut journal = if order
            .iter()
            .any(|&i| self.targets[i].relative.starts_with("mods/"))
        {
            BatchChoices::open(self.instance, &self.dirs.root)?
        } else {
            None
        };
        let mut journal_targets = BTreeMap::new();
        let mut ready = Vec::with_capacity(order.len());
        for i in order {
            let t = &self.targets[i];
            let before = if t.before {
                Choice::Keep
            } else {
                Choice::Disabled
            };
            if let Some(journal) = &mut journal {
                // Only journal placements the normal pack recovery reader
                // can recognize, including on a case-sensitive volume.
                let active = self.dirs.root.join(&t.relative);
                let disabled = self.dirs.root.join(format!("{}.disabled", t.relative));
                if t.active == active && t.disabled == disabled {
                    if let Err(e) = journal.note(&t.relative, before, after, || {
                        self.evidence.digest(t.path(t.before)).map(Some)
                    }) {
                        results.insert(t.row_id.clone(), Err(e));
                        continue;
                    }
                    journal_targets.insert(t.relative.clone(), i);
                }
            }
            ready.push(i);
        }
        if let Some(journal) = &mut journal {
            journal.journal()?;
        }
        for i in ready {
            let result = self.apply(i);
            results.insert(self.targets[i].row_id.clone(), result);
        }
        let intent_error = journal.and_then(|journal| {
            journal
                .settle(|path, hash| {
                    let t = &self.targets[journal_targets[path]];
                    let observed = resources::observe_resource_slot(&t.active, &t.disabled)?;
                    let Some(active) = observed else {
                        return Ok(Some(Choice::Removed));
                    };
                    t.check(active)?;
                    let current = t.path(active);
                    let sha = self.evidence.digest(current)?;
                    Ok((sha == hash).then_some(if active {
                        Choice::Keep
                    } else {
                        Choice::Disabled
                    }))
                })
                .err()
        });
        // A warning observed mid-batch is no longer relevant if its owner
        // subsequently reached a confirmed disabled state in this batch.
        let confirmed_disabled: HashSet<_> = self
            .targets
            .iter()
            .filter(|t| !self.enabled && results.get(&t.row_id).is_some_and(Result::is_ok))
            .filter_map(|t| t.receipt.map(|n| self.receipts[n].relative_path.as_str()))
            .collect();
        let stopped = results
            .iter()
            .filter(|(_, r)| r.is_ok())
            .map(|(k, _)| k.as_str())
            .collect();
        let mut extra = self.local.warnings(&stopped);
        let outcomes = results
            .into_iter()
            .map(|(row_id, result)| {
                let result = result.map(|warnings| {
                    warnings
                        .into_iter()
                        .filter(|w| !confirmed_disabled.contains(w.dependent_path.as_str()))
                        .map(|w| w.message)
                        .chain(extra.remove(&row_id).into_iter().flatten())
                        .collect()
                });
                ModToggleOutcome { row_id, result }
            })
            .collect();
        Ok(ModBatchReport {
            outcomes,
            intent_error,
        })
    }
}

/// Descriptor IDs are not platform project identities. These observations
/// only explain newly lost providers, never authorize or veto a write.
#[derive(Default)]
pub(super) struct LocalDependencies {
    providers: HashMap<String, Vec<(String, String)>>,
    required: Vec<(String, String, Vec<String>)>,
}
impl LocalDependencies {
    pub(super) fn observe(
        data: &Path,
        instance: &instances::LoadedInstance,
        prefix: &str,
        disk: &[(String, DiskRow)],
    ) -> Self {
        let mut facts = Self::default();
        let profile = crate::environment::profile(instance);
        let ids = profile.components.iter().map(|(id, _)| id.as_str());
        let platform = ylmcl_core::environment::platform_mod_ids(ids.clone());
        let loader = ids
            .clone()
            .find(|id| matches!(*id, "fabric" | "quilt" | "forge" | "neoforge"));
        // These are only hints about local dependencies. The actual blocking
        // checks still use current receipts and verified bytes in Relations.
        let active: Vec<_> = disk
            .iter()
            .filter_map(|(name, row)| row.active.as_ref().map(|path| (name, path)))
            .collect();
        let cache = (active.len() >= 16)
            .then(|| JarIndex::open(&data.join("cache/jars")))
            .flatten();
        let parser = format!("client-dependencies-v2:{}", loader.unwrap_or("auto"));
        let read = |&(name, path): &(&String, &PathBuf)| {
            // The cache key already binds the full path and loader. Always
            // take the actual name from this enumeration, never from SQLite.
            let parse = || {
                ylmcl_orchestrator::mod_dependencies::mod_unit(path, name, "client", loader)
                    .map(|unit| unit.map(|u| (u.provides, u.requires)))
            };
            match &cache {
                Some(index) => index.describe(path, &parser, |_| true, parse),
                None => parse(),
            }
            .ok()
            .flatten()
        };
        let units: Vec<_> = match jar_readers(active.len()) {
            Some(pool) => pool.install(|| active.par_iter().map(read).collect()),
            None => active.iter().map(read).collect(),
        };
        // Merge in directory order even when the readers finish out of order.
        for ((name, _), unit) in active.into_iter().zip(units) {
            let Some((provides, requires)) = unit else {
                continue;
            };
            let key = row_id(&format!("{prefix}{name}"));
            for id in provides {
                if !platform.contains(&id) {
                    facts
                        .providers
                        .entry(id)
                        .or_default()
                        .push((key.clone(), name.clone()));
                }
            }
            if let Some(required) = requires {
                facts.required.push((key, name.clone(), required));
            }
        }
        facts
    }
    fn impact(&self, disabled: &HashSet<&str>) -> Vec<ModImpact> {
        let mut out = Vec::new();
        for (key, name, deps) in &self.required {
            if disabled.contains(key.as_str()) {
                continue;
            }
            for dep in deps {
                let Some(owners) = self.providers.get(dep) else {
                    continue;
                };
                if owners
                    .iter()
                    .all(|(key, _)| disabled.contains(key.as_str()))
                {
                    let (id, file) = &owners[0];
                    out.push(ModImpact {
                        dependent: name.clone(),
                        provider: file.clone(),
                        dependency: dep.clone(),
                        supplier: id.clone(),
                    });
                }
            }
        }
        out
    }
    pub(super) fn warnings(&self, disabled: &HashSet<&str>) -> HashMap<String, Vec<String>> {
        let mut out = HashMap::<String, Vec<String>>::new();
        for item in self.impact(disabled) {
            out.entry(item.supplier).or_default().push(format!(
                "{} 需要 {} 提供的 {}，停用后可能无法启动。",
                item.dependent, item.provider, item.dependency
            ));
        }
        out
    }
}

impl AppService {
    /// Set the selected rows in the currently authorized Mod directory. The
    /// desktop passes the directory its user was actually viewing.
    pub fn set_local_mods_enabled(
        &self,
        instance_id: &str,
        expected_mods_dir: Option<&Path>,
        row_ids: &[String],
        enabled: bool,
    ) -> Result<ModBatchReport, CommandError> {
        if row_ids.is_empty() {
            return Ok(ModBatchReport {
                outcomes: Vec::new(),
                intent_error: None,
            });
        }
        let guard = self.mod_guard(instance_id)?;
        let data = self.require_data_dir()?;
        let instance = instances::load(data, instance_id)?;
        Batch::load(
            data,
            &instance,
            &guard,
            expected_mods_dir,
            row_ids,
            enabled,
            None,
        )?
        .execute()
    }

    fn mod_guard(&self, id: &str) -> Result<runtime::GameWriteGuard, CommandError> {
        let opened = instances::load(self.require_data_dir()?, id)?;
        runtime::GameWriteGuard::acquire(
            &self.coordination,
            runtime::SessionScope::for_instance(&opened),
            runtime::BusyOwner::Config("mods-batch-toggle".into()),
        )
    }

    pub fn set_local_mod_enabled(
        &self,
        request: SetLocalModEnabledRequest,
    ) -> Result<LocalModRow, CommandError> {
        let guard = self.mod_guard(&request.instance_id)?;
        self.set_local_mod_enabled_locked(request, &guard)
    }

    /// CLI and trial rollback use the very same dependency and commit checks
    /// as the desk, but need the verified row rather than a new full listing.
    pub(crate) fn set_local_mod_enabled_locked(
        &self,
        request: SetLocalModEnabledRequest,
        guard: &runtime::GameWriteGuard,
    ) -> Result<LocalModRow, CommandError> {
        let data = self.require_data_dir()?;
        let instance = instances::load(data, &request.instance_id)?;
        let mut batch = Batch::load(
            data,
            &instance,
            guard,
            None,
            &[request.row_id],
            request.enabled,
            None,
        )?;
        let mut report = batch.execute()?;
        if let Some(error) = report.intent_error {
            return Err(error);
        }
        let missing = || invalid_argument("无法确认所选模组的更改结果，请刷新列表。");
        let warnings = report.outcomes.pop().ok_or_else(missing)?.result?;
        let target = batch.targets.first().ok_or_else(missing)?;
        target.check(request.enabled)?;
        let name = target
            .active
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| invalid_argument("无法核对模组文件名。"))?;
        let mut row = describe_row(
            data,
            target.relative.clone(),
            name.into(),
            target.path(request.enabled),
            request.enabled,
            target.receipt.map(|n| &batch.receipts[n]),
        );
        row.dependency_warnings = warnings;
        Ok(row)
    }

    pub fn toggle_reviewed_mods(
        &self,
        review: &ModReview,
        row_ids: &[String],
        enabled: bool,
        confirmation: Option<&[ModImpact]>,
    ) -> Result<ModToggleDecision, CommandError> {
        let guard = self.mod_guard(&review.instance_id)?;
        let data = self.require_data_dir()?;
        let instance = instances::load(data, &review.instance_id)?;
        let mut batch = Batch::load(
            data,
            &instance,
            &guard,
            Some(&review.mods),
            row_ids,
            enabled,
            Some(review),
        )?;
        if !enabled {
            let proposed = batch.targets.iter().map(|t| t.row_id.as_str()).collect();
            let impact = batch.local.impact(&proposed);
            if !impact.is_empty() && confirmation != Some(impact.as_slice()) {
                return Ok(ModToggleDecision::Confirm(impact));
            }
        }
        let report = batch.execute()?;
        let undo = batch.undo_review(&report).map(Box::new);
        Ok(ModToggleDecision::Applied(report, undo))
    }
}

impl<'a> Batch<'a> {
    fn load(
        data: &'a Path,
        instance: &'a instances::LoadedInstance,
        guard: &'a runtime::GameWriteGuard,
        expected_mods_dir: Option<&Path>,
        row_ids: &[String],
        enabled: bool,
        review: Option<&ModReview>,
    ) -> Result<Self, CommandError> {
        let instance_id = instance.id();
        let dirs = GameDirs::for_instance(instance)?;
        dirs.require_isolation()?;
        let mods = dirs.checked_path(Path::new("mods"))?;
        if !guard.owns(&runtime::SessionScope::for_game_dir(&dirs.root))
            || expected_mods_dir.is_some_and(|expected| expected != mods)
        {
            return Err(invalid_argument(
                "此实例的 Mod 目录已变化，未写入。请刷新列表。",
            ));
        }
        if let Some(review) = review {
            review.check_directory(&mods)?;
        }
        let canonical_mods = mods
            .canonicalize()
            .map_err(|e| storage_error(&mods, "定位", e))?;
        let directory_identity = ylmcl_storage::directory_identity(&mods)
            .map_err(|e| storage_error(&mods, "检查", e))?
            .ok_or_else(|| invalid_argument("Mod 目录已缺失，未写入。"))?;
        if canonical_mods
            != dirs
                .writable
                .canonicalize()
                .map_err(|e| storage_error(&dirs.writable, "定位", e))?
                .join("mods")
        {
            return Err(invalid_argument("Mod 目录已重定向，未写入。"));
        }
        let mut receipts = resources::instance_receipts(data, instance_id, &dirs.root);
        receipts.retain(is_mod_receipt);
        receipts.sort_by(|a, b| a.receipt_id.cmp(&b.receipt_id));
        let mut by_path = HashMap::<_, Vec<usize>>::new();
        for (i, receipt) in receipts.iter().enumerate() {
            by_path
                .entry(receipt.relative_path.to_ascii_lowercase())
                .or_default()
                .push(i);
        }
        let (disk, _) = collect_disk_rows(&mods)?;
        let prefix = relative_mods_prefix(&dirs.root, &dirs.writable);
        let mut results: BTreeMap<_, _> = row_ids
            .iter()
            .map(|key| {
                (
                    key.to_owned(),
                    Err(invalid_argument("找不到所选 Mod，请刷新列表。")),
                )
            })
            .collect();
        let mut targets = Vec::new();
        let mut selected = HashMap::new();
        for (base, disk) in &disk {
            let relative = format!("{prefix}{base}");
            let key = row_id(&relative);
            if !results.contains_key(&key) {
                continue;
            }
            let result = (|| {
                let active = disk.active.clone().unwrap_or_else(|| mods.join(base));
                let disabled = disk
                    .disabled
                    .clone()
                    .unwrap_or_else(|| mods.join(format!("{base}.disabled")));
                let before = resources::observe_resource_slot(&active, &disabled)?
                    .ok_or_else(|| invalid_argument("Mod 文件已缺失，请刷新列表。"))?;
                let from = if before { &active } else { &disabled };
                let identity = CheckedFile::open(from)
                    .and_then(|f| f.state())
                    .map_err(|e| storage_error(from, "核对文件", e))?
                    .id;
                let receipt = match by_path
                    .get(&relative.to_ascii_lowercase())
                    .map(Vec::as_slice)
                {
                    None => None,
                    Some([n]) if cfg!(windows) || receipts[*n].relative_path == relative => {
                        resources::check_slot(&dirs, &receipts[*n])?;
                        Some(*n)
                    }
                    _ => return Err(invalid_argument("该模组的安装记录不唯一，未修改文件。")),
                };
                let displayed = review
                    .map(|r| {
                        r.check_row(&key, from, before, receipt.map(|n| &receipts[n]))
                            .cloned()
                    })
                    .transpose()?;
                Ok(Toggle {
                    row_id: key.clone(),
                    relative,
                    active,
                    disabled,
                    before,
                    identity,
                    displayed,
                    receipt,
                })
            })();
            match result {
                Ok(target) => {
                    if let Some(n) = target.receipt {
                        selected.insert(n, targets.len());
                    }
                    targets.push(target);
                }
                Err(e) => {
                    results.insert(key, Err(e));
                }
            }
        }
        let local = (!enabled && targets.iter().any(|t| t.before))
            .then(|| LocalDependencies::observe(data, instance, &prefix, &disk));
        drop(disk);
        let relations = Relations::build(&receipts, &selected);
        Ok(Self {
            data,
            instance,
            _guard: guard,
            results,
            local: local.unwrap_or_default(),
            dirs,
            mods,
            canonical_mods,
            directory_identity,
            enabled,
            targets,
            receipts,
            selected,
            relations,
            evidence: BodyEvidence::default(),
        })
    }

    /// Only reverse rows that changed, all bound to their post-commit files.
    /// Never offer an undo against a replacement discovered on refresh.
    fn undo_review(&self, report: &ModBatchReport) -> Option<ModReview> {
        if report.intent_error.is_some() {
            return None;
        }
        let done: HashSet<_> = report
            .outcomes
            .iter()
            .filter(|r| r.result.is_ok())
            .map(|r| &r.row_id)
            .collect();
        let mut review = ModReview::begin(self.instance.id(), &self.dirs).ok()?;
        if review.directory != Some(self.directory_identity) {
            return None;
        }
        for target in self
            .targets
            .iter()
            .filter(|t| t.before != self.enabled && done.contains(&t.row_id))
        {
            let stamp = JarObservation::read(target.path(self.enabled))?;
            target.check(self.enabled).ok()?;
            let seen = review::Seen::new(
                stamp,
                self.enabled,
                target.receipt.map(|n| &self.receipts[n]),
            );
            review.rows.insert(target.row_id.clone(), seen);
        }
        (!review.rows.is_empty()).then_some(review)
    }
}
