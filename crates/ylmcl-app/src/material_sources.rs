//! Optional, request-scoped hints from already published instance records.
//! Scans neither the installed file trees nor the whole disk.
use crate::{instances, AppService};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use ylmcl_download::materials::InstalledArtifacts;

const MAX_ROOTS: usize = 8;

impl AppService {
    pub(crate) async fn installed_artifact_sources<'a>(
        &self,
        sha1: impl IntoIterator<Item = &'a str>,
        cache: Option<&Path>,
        preferred: Option<&str>,
        destination: &Path,
    ) -> InstalledArtifacts {
        let Ok(data) = self.require_data_dir().map(Path::to_owned) else {
            return Default::default();
        };
        let wanted: BTreeSet<_> = sha1
            .into_iter()
            .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_ascii_lowercase)
            .collect();
        if wanted.is_empty() {
            return Default::default();
        }
        let (cache, preferred, destination) = (
            cache.map(Path::to_owned),
            preferred.map(str::to_owned),
            destination.to_owned(),
        );
        tokio::task::spawn_blocking(move || {
            // Presence only avoids work discovering a donor. The cache reader,
            // not this observation, decides whether the cached file is valid.
            let wanted: BTreeSet<_> = wanted
                .into_iter()
                .filter(|key| {
                    !cache
                        .as_ref()
                        .is_some_and(|cache| cache.join(format!("{key}.blob")).is_file())
                })
                .collect();
            if wanted.is_empty() {
                return InstalledArtifacts::default();
            }
            let Ok(mut registry) = instances::load_registry(&data) else {
                return Default::default();
            };
            registry
                .instances
                .sort_by_key(|i| Some(i.id()) != preferred.as_deref());
            let games: BTreeMap<_, _> = registry
                .instances
                .iter()
                .filter_map(|i| {
                    let root = i.game_dir();
                    (root != destination).then(|| (i.id().to_owned(), root))
                })
                .take(MAX_ROOTS)
                .collect();
            let mut known = crate::resource_install::resource_donor_hints(&data, &games, &wanted);
            let mut roots = Vec::new();
            for i in registry
                .instances
                .into_iter()
                .filter(|i| games.contains_key(i.id()))
            {
                let mut hints = crate::modpack::donor_hints(&i, &wanted);
                hints.extend(known.remove(i.id()).unwrap_or_default());
                if !hints.is_empty() {
                    roots.push((i.game_dir(), hints));
                }
            }
            InstalledArtifacts::from_receipts(roots)
        })
        .await
        .unwrap_or_else(|failure| {
            ylmcl_storage::diagnostic!("installed material lookup unavailable: {failure}");
            Default::default()
        })
    }
}
