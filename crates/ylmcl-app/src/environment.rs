use crate::{instances, mods, resource_install, AppService};
use sha1::{Digest, Sha1};
use sha2::Sha512;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
};
use ylmcl_contract::{CommandError, DependencyKind, LocalModRow};
use ylmcl_core::environment::{DependencyUnit, EnvironmentSnapshot};

/// One caller-owned observation. Rows/hashes come from the real instance, not the display index.
pub(crate) struct ResolvedEnvironment {
    pub snapshot: EnvironmentSnapshot,
    pub rows: Vec<LocalModRow>,
    pub sha512: BTreeMap<String, String>,
    pub units: Vec<DependencyUnit>,
    pub platform: BTreeSet<String>,
    pub incomplete: usize,
}
fn fingerprints(path: &std::path::Path, strong: bool) -> std::io::Result<(String, Option<String>)> {
    let mut input = File::open(path)?;
    let mut hash = Sha1::new();
    let mut extra = strong.then(Sha512::new);
    let mut buffer = [0; 64 * 1024];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        if let Some(v) = &mut extra {
            v.update(&buffer[..n]);
        }
    }
    Ok((
        hex::encode(hash.finalize()),
        extra.map(|h| hex::encode(h.finalize())),
    ))
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Projection {
    Checklist,
    Recipe,
    Trials,
}
pub(crate) fn profile(game: &instances::LoadedInstance) -> EnvironmentSnapshot {
    EnvironmentSnapshot {
        components: game
            .document
            .components
            .iter()
            .map(|c| (c.id.clone(), c.version.clone()))
            .collect(),
        ..Default::default()
    }
}
impl ResolvedEnvironment {
    pub fn capture(
        service: &AppService,
        id: &str,
        purpose: Projection,
    ) -> Result<Self, CommandError> {
        let data = service.require_data_dir()?;
        let game = instances::load(data, id)?;
        let receipts = resource_install::instance_receipts(data, id, &game.game_dir());
        let contents = mods::collect_rows_with(data, id, false, Some(&receipts))?;
        let receipts: BTreeMap<_, _> = receipts.iter().map(|r| (&r.relative_path, r)).collect();
        let mut snapshot = profile(&game);
        let platform = ylmcl_core::environment::platform_mod_ids(
            snapshot.components.iter().map(|(id, _)| id.as_str()),
        );
        let loader = snapshot
            .components
            .iter()
            .find(|(id, _)| matches!(id.as_str(), "fabric" | "quilt" | "forge" | "neoforge"))
            .map(|(id, _)| id.as_str());
        let mut units = Vec::new();
        let mut sha512 = BTreeMap::new();
        // The listing includes per-row metadata warnings (even for disabled JARs).
        // A checklist counts content-read gaps, not descriptors that lacked a name.
        let mut incomplete = contents.issues.len();
        if purpose == Projection::Checklist {
            let metadata_issues: usize = contents.rows.iter().map(|row| row.issues.len()).sum();
            incomplete = incomplete.saturating_sub(metadata_issues);
        }
        let rows: Vec<_> = contents
            .rows
            .into_iter()
            .filter(|row| row.enabled)
            .collect();
        for row in &rows {
            let hashes = fingerprints(&row.disk_path, purpose == Projection::Recipe).ok();
            let digest = hashes.as_ref().map(|(sha, _)| sha.clone());
            if let Some((_, Some(sha))) = hashes {
                sha512.insert(row.row_id.clone(), sha);
            }
            if digest.is_none() {
                incomplete += 1;
            }
            snapshot.files.insert(row.file_name.clone(), digest.clone());
            if purpose != Projection::Trials {
                continue;
            }
            let unit = ylmcl_orchestrator::mod_dependencies::mod_unit(
                &row.disk_path,
                &row.file_name,
                "client",
                loader,
            )
            .ok()
            .flatten();
            let (mut provided, mut required) = unit.map_or_else(
                || (row.metadata.mod_ids.clone(), None),
                |u| (u.provides, u.requires),
            );
            if let Some(receipt) = receipts.get(&row.relative_path).copied().filter(|r| {
                digest
                    .as_ref()
                    .is_some_and(|s| r.sha1.eq_ignore_ascii_case(s))
            }) {
                let source = &receipt.source_id;
                let project = &receipt.project_id;
                let subject = crate::resource_install::DependencySubject::from(receipt);
                let release = subject.pin_id();
                provided.push(format!("{source}:{project}"));
                provided.push(format!("{source}:release:{release}"));
                provided.push(format!("{source}:{project}:release:{release}"));
                if let Some(v) = &mut required {
                    v.extend(
                        receipt
                            .dependencies
                            .iter()
                            .filter(|d| d.kind == DependencyKind::Required)
                            .filter_map(|d| match (&d.project_id, &d.file_id) {
                                (Some(project), Some(release)) => {
                                    Some(format!("{source}:{project}:release:{release}"))
                                }
                                (None, Some(release)) => {
                                    Some(format!("{source}:release:{release}"))
                                }
                                (Some(project), None) => Some(format!("{source}:{project}")),
                                (None, None) => None,
                            }),
                    );
                }
            }
            units.push(DependencyUnit {
                key: row.file_name.clone(),
                provides: provided,
                requires: required,
            });
        }
        Ok(Self {
            snapshot,
            rows,
            sha512,
            units,
            platform,
            incomplete,
        })
    }
    pub fn trial_plan(
        &self,
        candidates: &[String],
        inputs: &str,
    ) -> Result<ylmcl_contract::player::ModTrialPlan, CommandError> {
        let mut groups =
            ylmcl_core::environment::plan_groups(&self.units, candidates, &self.platform);
        if self.incomplete != 0 {
            groups.groups.clear();
            groups
                .unresolved
                .push("有未能读取的 Mod 记录，不能自动准备分组。".into());
        }
        let token = ylmcl_storage::sha1_hex(
            &serde_json::to_vec(&(
                &self.snapshot,
                &self.units,
                &self.platform,
                candidates,
                inputs,
            ))
            .map_err(|e| CommandError::invalid_argument(e.to_string()))?,
        );
        Ok(ylmcl_contract::player::ModTrialPlan {
            token,
            plan: groups,
        })
    }
}

impl AppService {
    pub(crate) fn mod_trial_plan(
        &self,
        id: &str,
        candidates: &[String],
    ) -> Result<ylmcl_contract::player::ModTrialPlan, CommandError> {
        if candidates.len() > 10000 {
            return Err(CommandError::invalid_argument("候选条目超过上限"));
        }
        ResolvedEnvironment::capture(self, id, Projection::Trials)?
            .trial_plan(candidates, &crate::player::group_inputs(self, id)?)
    }
}
