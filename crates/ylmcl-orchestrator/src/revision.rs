use super::{
    ensure_within, path_key, Disposition, InstallInput, InventoryView, OrchestratorError,
    SkipReason,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use ylmcl_storage::{
    revision::{self, Material, Revision, RevisionHead},
    InstallTransaction, StorageError,
};

pub(super) struct Counts {
    pub written: usize,
    pub reused: usize,
    pub network_bytes: u64,
}
fn conflict(path: &Path) -> OrchestratorError {
    OrchestratorError::LayoutNotTransactable {
        path: path.to_owned(),
        reason: "现有文件缺少可覆盖的依据，已保留原文件。可将新版本安装到独立实例。".into(),
    }
}
async fn live_sha(path: &Path) -> Result<Option<String>, OrchestratorError> {
    match tokio::fs::symlink_metadata(path).await {
        Ok(meta) if meta.is_file() => Ok(Some(ylmcl_storage::sha1_file(path).await?)),
        Ok(_) => Err(conflict(path)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(StorageError::Io {
            op: "inspect_current_material",
            path: path.to_owned(),
            source,
        }
        .into()),
    }
}

pub(super) struct ReviewedRevision {
    prior: Option<RevisionHead>,
    marker: PathBuf,
    materials: BTreeMap<String, Material>,
}

/// Decide which paths may be changed before staging the payload. The transaction
/// keeps the observed state as a precondition until publication.
pub(super) async fn review(
    transaction: &mut InstallTransaction,
    owner: &str,
    input: &InstallInput,
    inventory: &InventoryView<'_>,
) -> Result<ReviewedRevision, OrchestratorError> {
    let root = transaction.target_root().to_owned();
    let current = revision::head_path(owner);
    ensure_within(&root, &root.join(&current))?;
    let (prior, prior_digest) = revision::read_head_with_digest(&root, owner)?.unzip();
    let mut baseline = BTreeMap::new();
    if let Some(head) = &prior {
        let file = root.join(revision::manifest_path(owner, &head.publication)?);
        ensure_within(&root, &file)?;
        let bytes = tokio::fs::read(&file)
            .await
            .map_err(|source| StorageError::Io {
                op: "read_material_manifest",
                path: file.clone(),
                source,
            })?;
        let manifest: Revision =
            serde_json::from_slice(&bytes).map_err(|source| StorageError::Json {
                path: file.clone(),
                source,
            })?;
        if &manifest.head != head {
            return Err(conflict(&file));
        }
        baseline = manifest.materials;
    }
    let mut materials = BTreeMap::new();
    let mut changes = BTreeMap::new();
    let mut replaces_existing = false;
    for item in inventory.items {
        if item.disposition == Disposition::Skip(SkipReason::DuplicateTarget) {
            continue;
        }
        let entry = item.entry.expand(inventory.paths, inventory.assets);
        let key = entry.key();
        let sha = entry.sha.as_str();
        let old = baseline.get(&key);
        let owned = if item.disposition == Disposition::Stage {
            let live = item.observed_sha1.clone();
            let owned = authorized(&entry.target, old, live.as_deref(), sha)?;
            changes.insert(key.clone(), sha.to_owned());
            replaces_existing |= live.is_some() && old.is_some_and(|material| material.sha1 != sha);
            transaction.require_current(&entry.relative, live)?;
            owned
        } else {
            old.is_some_and(|b| b.owned && b.sha1 == sha)
        };
        materials.insert(
            key,
            Material {
                sha1: sha.to_owned(),
                owned,
            },
        );
    }
    let marker = PathBuf::from(input.instance.relative.as_str());
    let target = root.join(&marker);
    ensure_within(&root, &target)?;
    let next_sha = ylmcl_storage::sha1_hex(
        &serde_json::to_vec_pretty(&input.instance.json).map_err(|source| StorageError::Json {
            path: target.clone(),
            source,
        })?,
    );
    let key = path_key(&marker);
    let live = live_sha(&target).await?;
    let owned = authorized(&target, baseline.get(&key), live.as_deref(), &next_sha)?;
    if live.as_ref() != Some(&next_sha) {
        replaces_existing |= live.is_some();
        changes.insert(key.clone(), next_sha.clone());
    }
    protect_shared(&root, owner, &changes, replaces_existing, &marker).await?;
    transaction.require_current(&marker, live)?;
    materials.insert(
        key,
        Material {
            sha1: next_sha,
            owned,
        },
    );
    transaction.require_current(&current, prior_digest)?;
    Ok(ReviewedRevision {
        prior,
        marker,
        materials,
    })
}

impl ReviewedRevision {
    pub(super) async fn stage(
        self,
        transaction: &mut InstallTransaction,
        owner: &str,
        input: &InstallInput,
        config: &super::OrchestratorConfig,
        counts: Counts,
    ) -> Result<RevisionHead, OrchestratorError> {
        let Self {
            prior,
            marker,
            materials,
        } = self;
        let target = transaction.target_root().join(&marker);
        let head = RevisionHead {
            instance: owner.into(),
            publication: transaction.id().into(),
            previous: prior.as_ref().map(|h| h.publication.clone()),
            registry_baseline: config.registry_baseline.clone(),
            number: prior
                .as_ref()
                .map_or(0, |h| h.number)
                .max(config.registry_revision)
                .checked_add(1)
                .ok_or_else(|| conflict(&target))?,
            marker,
            isolated: input.plan.layout.game_dir != input.plan.layout.root_game_dir,
            written: counts.written,
            reused: counts.reused,
            network_bytes: counts.network_bytes,
            unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
        };
        let path = revision::manifest_path(owner, &head.publication)?;
        transaction.require_current(&path, None)?;
        let manifest = Revision {
            head,
            materials,
            documents: config.document_digests.clone(),
        };
        transaction.stage_metadata(&path, &manifest).await?;
        transaction
            .stage_metadata(&revision::head_path(owner), &manifest.head)
            .await?;
        Ok(manifest.head)
    }
}

// Cold single-instance installs do not enumerate material manifests. On a shared root,
// incompatible references (or incomplete coverage of existing version folders) block replacement.
async fn protect_shared(
    root: &Path,
    owner: &str,
    changes: &BTreeMap<String, String>,
    replaces: bool,
    marker: &Path,
) -> Result<(), OrchestratorError> {
    if changes.is_empty() {
        return Ok(());
    }
    let folder = root.join(".ylmcl/revisions");
    let mut known = std::collections::HashSet::from([path_key(marker)]);
    let read_dir = |dir: &Path| -> Result<Vec<std::fs::DirEntry>, OrchestratorError> {
        match std::fs::read_dir(dir) {
            Ok(entries) => entries.collect::<Result<Vec<_>, _>>().map_err(|source| {
                StorageError::Io {
                    op: "read_shared_root",
                    path: dir.into(),
                    source,
                }
                .into()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(source) => Err(StorageError::Io {
                op: "read_shared_root",
                path: dir.into(),
                source,
            }
            .into()),
        }
    };
    for dir in read_dir(&folder)? {
        let peer = dir.path().join("current.json");
        if peer == root.join(revision::head_path(owner)) {
            continue;
        }
        ensure_within(root, &peer)?;
        let bytes = tokio::fs::read(&peer).await.map_err(|_| conflict(&peer))?;
        let head: RevisionHead = serde_json::from_slice(&bytes).map_err(|_| conflict(&peer))?;
        if root.join(revision::head_path(&head.instance)) != peer {
            return Err(conflict(&peer));
        }
        let file = root.join(revision::manifest_path(&head.instance, &head.publication)?);
        ensure_within(root, &file)?;
        let bytes = tokio::fs::read(&file).await.map_err(|_| conflict(&file))?;
        let other: Revision = serde_json::from_slice(&bytes).map_err(|_| conflict(&file))?;
        if other.head != head {
            return Err(conflict(&file));
        }
        known.insert(path_key(&head.marker));
        for (key, sha) in changes {
            if other.materials.get(key).is_some_and(|m| &m.sha1 != sha) {
                return Err(conflict(&root.join(key)));
            }
        }
    }
    if replaces {
        for dir in read_dir(&root.join("versions"))? {
            let name = dir.file_name();
            let mut json = name.clone();
            json.push(".json");
            let relative = Path::new("versions").join(name).join(json);
            if root.join(&relative).is_file() && !known.contains(&path_key(&relative)) {
                return Err(conflict(&root.join(relative)));
            }
        }
    }
    Ok(())
}

pub struct LockedClientRoot {
    root: PathBuf,
    _guard: super::InstallLock,
}
impl LockedClientRoot {
    pub async fn manifest(&self, instance: &str) -> Result<Option<Revision>, OrchestratorError> {
        let Some(head) = self.head(instance)? else {
            return Ok(None);
        };
        let path = self
            .root
            .join(revision::manifest_path(instance, &head.publication)?);
        super::ensure_within(&self.root, &path)?;
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|source| StorageError::Io {
                op: "read_revision",
                path: path.clone(),
                source,
            })?;
        let record: Revision =
            serde_json::from_slice(&bytes).map_err(|source| StorageError::Json {
                path: path.clone(),
                source,
            })?;
        if record.head != head {
            return Err(conflict(&path));
        }
        Ok(Some(record))
    }
    pub fn head(&self, instance: &str) -> Result<Option<RevisionHead>, OrchestratorError> {
        super::ensure_within(&self.root, &self.root.join(revision::head_path(instance)))?;
        Ok(revision::read_head(&self.root, instance)?)
    }
}

/// Complete any interrupted participants under the same physical root lock as installation.
pub async fn lock_client_root(root: &Path) -> Result<LockedClientRoot, OrchestratorError> {
    let root = std::fs::canonicalize(root).map_err(|source| StorageError::Io {
        op: "resolve_game",
        path: root.to_owned(),
        source,
    })?;
    let state = ylmcl_storage::state_dir_for(&root);
    super::ensure_within(&root, &state)?;
    let _guard =
        super::InstallLock::acquire(state.join("install.lock"), std::time::Duration::ZERO)?;
    if super::natives::journal_path(&state)
        .try_exists()
        .map_err(|source| StorageError::Io {
            op: "stat_natives_journal",
            path: state.clone(),
            source,
        })?
    {
        super::natives::recover(&state, &root.join("cache/natives"))?;
    }
    if !ylmcl_storage::transaction_dirs(&state).is_empty() {
        let report = InstallTransaction::recover(&state).await?;
        if report.skipped != 0 {
            return Err(conflict(&state));
        }
    }
    Ok(LockedClientRoot { root, _guard })
}

// B is the last registered baseline, L the file today and T the exact target.
fn authorized(
    path: &Path,
    baseline: Option<&Material>,
    live: Option<&str>,
    target: &str,
) -> Result<bool, OrchestratorError> {
    let Some(live) = live else { return Ok(true) };
    if live == target {
        return Ok(baseline.is_some_and(|b| b.owned && b.sha1 == target));
    }
    // A desired version matching our receipt does not authorize restoring it
    // over a user's subsequent write. Only the bytes we last published do.
    if baseline.is_some_and(|b| b.owned && b.sha1 == live) {
        return Ok(true);
    }
    Err(conflict(path))
}
