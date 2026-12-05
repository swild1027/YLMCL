use super::{Disposition, FileRole, InventoryEntry, InventoryView, SkipReason};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

/// Index local publications by the acquisition that makes their bytes available.
/// Coalesce only identical acquisition contracts; a different source list
/// may be the only working route for the same digest.
#[derive(Default)]
pub(super) struct ReadyCopies {
    pub(super) followers: HashMap<usize, Vec<usize>>,
    pub(super) local: HashMap<usize, PathBuf>,
}
impl ReadyCopies {
    pub(super) fn plan(
        view: &InventoryView<'_>,
        work: &mut Vec<usize>,
        retry_skip: &HashSet<PathBuf>,
        blocked: &mut Vec<PathBuf>,
    ) -> Self {
        let mut plan = Self::default();
        let mut acquisitions = HashMap::new();
        work.retain(|&i| {
            let InventoryEntry::File(f) = &view.items[i].entry else {
                return true;
            };
            let contract = (&f.sha, f.size, &f.sources, f.mirror_allowed);
            match acquisitions.entry(contract) {
                std::collections::hash_map::Entry::Occupied(owner) => {
                    plan.followers.entry(*owner.get()).or_default().push(i);
                    false
                }
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(f.id);
                    true
                }
            }
        });
        if !view.items.iter().any(|i| {
            i.entry.role() == FileRole::AssetMapping && i.disposition == Disposition::Stage
        }) {
            return plan;
        }
        let mut owners = HashMap::new();
        let mut valid = HashMap::new();
        for &i in work.iter() {
            if let InventoryEntry::Asset { index, .. } = &view.items[i].entry {
                owners.insert(view.assets[*index].sha1, i);
            }
        }
        for (i, item) in view.items.iter().enumerate() {
            if let InventoryEntry::Asset {
                index,
                role: FileRole::AssetObject,
                ..
            } = &item.entry
            {
                if item.disposition == Disposition::Skip(SkipReason::AlreadyValid) {
                    valid.insert(view.assets[*index].sha1, i);
                }
            }
        }
        for (i, item) in view.items.iter().enumerate() {
            let InventoryEntry::Asset {
                index,
                role: FileRole::AssetMapping,
                ..
            } = &item.entry
            else {
                continue;
            };
            if item.disposition != Disposition::Stage {
                continue;
            }
            if !retry_skip.is_empty() {
                let target = item.entry.expand(view.paths, view.assets).target.clone();
                if retry_skip.contains(&target) {
                    blocked.push(target);
                    continue;
                }
            }
            let hash = view.assets[*index].sha1;
            if let Some(&owner) = owners.get(&hash) {
                plan.followers.entry(owner + 1).or_default().push(i);
            } else {
                // Repair a missing alias even when the cache was collected.
                // The transaction verifies the bytes copied from the installed object.
                if let Some(&source) = valid.get(&hash) {
                    plan.local.insert(
                        i + 1,
                        view.items[source]
                            .entry
                            .expand(view.paths, view.assets)
                            .target
                            .clone(),
                    );
                }
                owners.insert(hash, i);
                work.push(i);
            }
        }
        plan
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TailTransfer {
    pub name: String,
    pub host: Option<String>,
    pub attempt: u32,
    pub switched_slow_tail: bool,
    // None when an earlier prefetch owns the request.
    pub picked_after_ms: Option<u64>,
    pub before_request_ms: Option<u64>,
    pub first_byte_ms: u64,
    pub body_ms: u64,
    pub publish_ms: u64,
}
#[derive(Default)]
pub(super) struct TransferTail(Vec<(Instant, TailTransfer)>);
impl TransferTail {
    pub(super) fn into_samples(self) -> Vec<TailTransfer> {
        self.0.into_iter().map(|(_, t)| t).collect()
    }
    pub(super) fn observe(
        &mut self,
        report: &ylmcl_download::DownloadReport,
        batch: Instant,
        picked: Option<Instant>,
        name: impl FnOnce() -> String,
    ) {
        let Some(t) = report.body_timing else { return };
        let slot = self.0.partition_point(|(at, _)| *at > t.published);
        if slot >= 8 {
            return;
        }
        if self.0.len() == 8 {
            self.0.pop();
        }
        let ms = |to: Instant, from: Instant| to.saturating_duration_since(from).as_millis() as u64;
        self.0.insert(
            slot,
            (
                t.published,
                TailTransfer {
                    name: name(),
                    host: ylmcl_download::host_of(&report.source_url),
                    attempt: report.attempts,
                    switched_slow_tail: report.switched_slow_tail,
                    picked_after_ms: picked.map(|p| ms(p, batch)),
                    before_request_ms: picked.map(|p| ms(t.requested, p)),
                    first_byte_ms: ms(t.first_byte, t.requested),
                    body_ms: ms(t.last_byte, t.first_byte),
                    publish_ms: ms(t.published, t.last_byte),
                },
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Entry, InventoryItem, InventoryPaths, Sha1Hex};
    #[test]
    fn sharing_a_digest_is_not_enough_to_discard_a_distinct_acquisition_route() {
        let items = [("a", true), ("a", true), ("b", true), ("a", false)]
            .into_iter()
            .enumerate()
            .map(|(i, (source, mirror_allowed))| InventoryItem {
                disposition: Disposition::Stage,
                observed_sha1: None,
                entry: InventoryEntry::File(Box::new(Entry {
                    id: i + 1,
                    role: FileRole::Library,
                    relative: format!("{i}").into(),
                    target: format!("{i}").into(),
                    sha: Sha1Hex("0".repeat(40)),
                    size: Some(10),
                    sources: vec![source.to_owned()],
                    mirror_allowed,
                })),
            })
            .collect::<Vec<_>>();
        let paths = InventoryPaths {
            root: PathBuf::new(),
            assets: None,
        };
        let view = InventoryView {
            items: &items,
            paths: &paths,
            assets: &[],
        };
        let mut work = vec![0, 1, 2, 3];
        let copies = ReadyCopies::plan(&view, &mut work, &HashSet::new(), &mut vec![]);
        assert_eq!(work, [0, 2, 3]);
        assert_eq!(copies.followers[&1], [1]);
    }
}
