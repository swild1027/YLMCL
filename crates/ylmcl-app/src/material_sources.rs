//! Optional, request-scoped hints from already published instance records.
//! Scans neither the installed file trees nor the whole disk.
use crate::{instances, AppService};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use ylmcl_download::materials::InstalledArtifacts;
use ylmcl_storage::{FileHash, HashAlgorithm};

const MAX_ROOTS: usize = 8;

impl AppService {
    /// Only published, launcher-owned games. The optional manager receives
    /// IDs, never a list of user paths or authority to change an installation.
    pub async fn server_pack_donor_ids(&self) -> Vec<String> {
        self.server_pack_donors_for(None).await
    }

    pub async fn server_pack_donors_for(&self, archive: Option<String>) -> Vec<String> {
        let Ok(data) = self.require_data_dir().map(Path::to_owned) else {
            return Vec::new();
        };
        tokio::task::spawn_blocking(move || {
            let Ok(mut registry) = instances::load_registry(&data) else {
                return Vec::new();
            };
            registry.instances.sort_by_key(|i| {
                (
                    archive.as_deref().is_none_or(|sha| {
                        i.document.source.id.strip_prefix("mrpack-") != Some(sha)
                    }),
                    std::cmp::Reverse(i.document.updated_unix_ms),
                )
            });
            registry
                .instances
                .into_iter()
                .filter(|i| {
                    i.id().starts_with("pack-")
                        && !i.is_local()
                        && i.game_dir() == instances::managed_game_dir(&data, i.id())
                        && i.dir.join("pack-materials/index.json").is_file()
                })
                .take(MAX_ROOTS)
                .map(|i| i.id().to_owned())
                .collect()
        })
        .await
        .unwrap_or_else(|e| {
            ylmcl_storage::diagnostic!("server donor lookup unavailable: {e}");
            Vec::new()
        })
    }

    pub(crate) async fn installed_artifact_sources(
        &self,
        hashes: impl IntoIterator<Item = FileHash>,
        cache: Option<&Path>,
        preferred: Option<&str>,
        destination: &Path,
    ) -> InstalledArtifacts {
        let Ok(data) = self.require_data_dir().map(Path::to_owned) else {
            return Default::default();
        };
        let wanted: BTreeSet<_> = hashes
            .into_iter()
            .filter(|hash| hash.can_identify_installed_material())
            .filter_map(|hash| hash.normalized().ok())
            .collect();
        if wanted.is_empty() {
            return Default::default();
        }
        let (preferred, destination) = (preferred.map(str::to_owned), destination.to_owned());
        let lookup = move || discover(&data, &wanted, preferred.as_deref(), &destination);
        if cache.is_some() {
            return InstalledArtifacts::deferred(lookup);
        }
        tokio::task::spawn_blocking(lookup)
            .await
            .unwrap_or_else(|failure| {
                ylmcl_storage::diagnostic!("installed material lookup unavailable: {failure}");
                Default::default()
            })
    }
}

fn discover(
    data: &Path,
    wanted: &BTreeSet<FileHash>,
    preferred: Option<&str>,
    destination: &Path,
) -> InstalledArtifacts {
    let Ok(mut registry) = instances::load_registry(data) else {
        return Default::default();
    };
    registry.instances.sort_by_key(|i| {
        (
            Some(i.id()) != preferred,
            std::cmp::Reverse(i.document.updated_unix_ms),
        )
    });
    let games: BTreeMap<_, _> = registry
        .instances
        .iter()
        .filter_map(|i| {
            let root = i.game_dir();
            (root != destination).then(|| (i.id().to_owned(), root))
        })
        .take(MAX_ROOTS)
        .collect();
    let sha1: BTreeSet<_> = wanted
        .iter()
        .filter(|key| key.algorithm == HashAlgorithm::Sha1)
        .map(|key| key.value.clone())
        .collect();
    let mut known = if sha1.is_empty() {
        Default::default()
    } else {
        crate::resource_install::resource_donor_hints(data, &games, &sha1)
    };
    let mut roots = Vec::new();
    let mut seen_addons = BTreeSet::new();
    for i in registry
        .instances
        .into_iter()
        .filter(|i| games.contains_key(i.id()))
    {
        let mut hints = crate::modpack::donor_hints(&i, wanted);
        hints.extend(
            known
                .remove(i.id())
                .unwrap_or_default()
                .into_iter()
                .map(|(sha, path)| (FileHash::sha1(sha), path)),
        );
        let game = i.game_dir();
        // Add-on ledgers belong to the root. Pack and revision receipts
        // still belong to each individual instance.
        if seen_addons.insert(game.clone()) {
            hints.extend(crate::addons::donor_hints(&game, wanted));
        }
        if !sha1.is_empty() {
            if let Ok(Some(materials)) = ylmcl_storage::revision::current_materials(&game, i.id()) {
                hints.extend(
                    materials
                        .into_iter()
                        .filter(|(path, material)| {
                            material.owned
                                && sha1.contains(&material.sha1)
                                && (path.starts_with("libraries/")
                                    || path.starts_with("versions/") && path.ends_with(".jar"))
                        })
                        .map(|(path, material)| (FileHash::sha1(material.sha1), path.into())),
                );
            }
        }
        if !hints.is_empty() {
            roots.push((game, hints));
        }
    }
    InstalledArtifacts::from_receipts(roots)
}
pub(crate) fn replacement_check(
    data: Option<&Path>,
) -> Option<ylmcl_download::gc::ReplacementCheck> {
    let data = data?.to_owned();
    Some(std::sync::Arc::new(move |files| {
        let wanted = files.iter().map(|(sha, _)| FileHash::sha1(sha)).collect();
        let donors = discover(&data, &wanted, None, Path::new(""));
        // Cap verification per pressure sweep. Unchecked files remain unknown.
        let mut budget = 64u64 << 20;
        files
            .iter()
            .filter_map(|(sha, n)| {
                let path = donors.hint(&FileHash::sha1(sha), *n)?;
                budget = budget.checked_sub(*n)?;
                let mut source = ylmcl_storage::deployment::CheckedFile::open(&path).ok()?;
                let state = source.state().ok()?;
                if state.links != 1 || state.len != *n {
                    return None;
                }
                (source.sha1().ok()? == *sha).then(|| sha.clone())
            })
            .collect()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ylmcl_contract::CreateInstanceRequest;
    use ylmcl_download::{DownloadConfig, DownloadOptions, DownloadRuntime, DownloadSpec};
    use ylmcl_storage::{install::InstallTransaction, revision, sha1_hex, Integrity};

    #[tokio::test]
    async fn library_from_committed_instance_revision_materializes_without_a_cache_blob() {
        let area = tempfile::tempdir().unwrap();
        let app = AppService::new(crate::AppConfig {
            data_dir: Some(area.path().join("data")),
            ..Default::default()
        })
        .unwrap();
        let donor = app
            .create_instance(CreateInstanceRequest::new("library donor", "1.20.1"))
            .unwrap();
        let root = &donor.game_dir;
        let path = "libraries/author/example/1/example.jar";
        let bytes = b"published runtime library";
        let sha = sha1_hex(bytes);
        let mut tx = InstallTransaction::begin(root).await.unwrap();
        tx.stage_file(
            path,
            &mut &bytes[..],
            Integrity::sha1(&sha, Some(bytes.len() as u64)).unwrap(),
        )
        .await
        .unwrap();
        let head = revision::RevisionHead {
            instance: donor.id.clone(),
            publication: tx.id().into(),
            previous: None,
            registry_baseline: None,
            number: 1,
            marker: "versions/1.20.1/1.20.1.json".into(),
            isolated: false,
            written: 1,
            reused: 0,
            network_bytes: 0,
            unix_ms: 0,
        };
        let manifest = revision::Revision {
            head: head.clone(),
            documents: Vec::new(),
            materials: BTreeMap::from([(
                path.into(),
                revision::Material {
                    sha1: sha.clone(),
                    owned: true,
                },
            )]),
        };
        tx.stage_metadata(
            &revision::manifest_path(&donor.id, tx.id()).unwrap(),
            &manifest,
        )
        .await
        .unwrap();
        tx.stage_metadata(&revision::head_path(&donor.id), &head)
            .await
            .unwrap();
        tx.stage_json(&head.marker, &serde_json::json!({"id":"1.20.1"}))
            .await
            .unwrap();
        tx.commit_retained().await.unwrap().cleanup().await.unwrap();

        let check = replacement_check(Some(&area.path().join("data"))).unwrap();
        let candidates = vec![(sha.clone(), bytes.len() as u64)];
        assert!(check(&candidates).contains(&sha));
        std::fs::write(root.join(path), vec![0; bytes.len()]).unwrap();
        assert!(!check(&candidates).contains(&sha));
        std::fs::write(root.join(path), bytes).unwrap();
        let target = area.path().join("recipient.jar");
        let cache = area.path().join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let damaged = cache.join(format!("{sha}.blob"));
        std::fs::write(&damaged, vec![0; bytes.len()]).unwrap();
        let hint = app
            .installed_artifact_sources([FileHash::sha1(&sha)], Some(&cache), None, &target)
            .await;
        let config = DownloadConfig {
            max_attempts: 1,
            ..Default::default()
        };
        let manager = DownloadRuntime::new(&config)
            .unwrap()
            .manager(config)
            .unwrap();
        manager
            .copy_cached(
                &cache,
                &DownloadSpec::new(
                    ["http://127.0.0.1:1/no-network"],
                    sha.clone(),
                    Some(bytes.len() as u64),
                ),
                &target,
                DownloadOptions {
                    installed_artifacts: hint,
                    ..Default::default()
                },
                std::time::Duration::from_secs(1),
                false,
            )
            .await
            .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), bytes);
        assert_eq!(std::fs::read(damaged).unwrap(), vec![0; bytes.len()]);
        std::fs::write(target, b"independent edit").unwrap();
        assert_eq!(std::fs::read(root.join(path)).unwrap(), bytes);
    }
}
