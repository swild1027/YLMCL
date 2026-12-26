//! Player backup shortcuts, derived only from the existing local layout.
//! Opening the chooser must never scan the library, create a repository,
//! acquire a repository lease or start an automatic import.
use super::*;
use std::collections::BTreeSet;

#[derive(Clone)]
pub struct HistoryPlace {
    path: PathBuf,
    owner: Option<Location>,
    available: bool,
}

impl HistoryPlace {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn available(&self) -> bool {
        self.available
    }

    /// A saved shortcut is a hint. Resolve the reviewed folder again at use,
    /// and still go through history_path and Store::browse before any action.
    pub fn checked_path(&self) -> Result<PathBuf> {
        if self.owner.as_ref().is_some_and(|l| !l.valid(History))
            || !self.path.canonicalize().is_ok_and(|real| real == self.path)
        {
            return Err(err(
                "备份位置已改变或不可用。请接回磁盘，或手动选择备份库。",
            ));
        }
        Ok(self.path.clone())
    }
}

#[derive(Default)]
pub struct HistoryPlaces {
    pub known: Vec<HistoryPlace>,
    pub create_under: Option<PathBuf>,
}

impl AppService {
    /// Only called on demand from the backup chooser, on a file worker.
    pub fn history_places(&self) -> Result<HistoryPlaces> {
        let layout = load(self.require_data_dir()?)?;
        let mut places = HistoryPlaces::default();
        let mut seen = BTreeSet::new();
        // A dedicated storage location is the parent, not a backup vault.
        for owner in layout.registered(History) {
            let path = owner.path.join("YLMCL-History");
            if !owner.path.is_absolute() || !seen.insert(path.clone()) {
                continue;
            }
            let valid = owner.valid(History);
            if valid && path.try_exists().is_ok_and(|v| !v) {
                if layout
                    .current
                    .get(&History)
                    .is_some_and(|l| l.path == owner.path)
                {
                    places.create_under = Some(owner.path.clone());
                }
                continue;
            }
            places.known.push(HistoryPlace {
                available: valid && path.is_dir(),
                path,
                owner: Some(owner.clone()),
            });
        }
        if let Some(items) = layout.legacy.get(&History) {
            for path in items.iter().rev() {
                if path.is_absolute() && seen.insert(path.clone()) {
                    places.known.push(HistoryPlace {
                        path: path.clone(),
                        owner: None,
                        available: path.is_dir(),
                    });
                }
            }
        }
        Ok(places)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppConfig;
    use ylmcl_history::{create, Store};

    #[test]
    fn shortcuts_survive_media_changes_without_guessing_or_writing() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("profile");
        let app = AppService::new(AppConfig {
            data_dir: Some(profile.clone()),
            ..Default::default()
        })
        .unwrap();
        let parent = app.set_future_storage(History, Some(root.path())).unwrap();
        let initial = app.history_places().unwrap();
        assert!(initial.known.is_empty());
        assert_eq!(initial.create_under.as_ref(), Some(&parent));
        let vault = parent.join("YLMCL-History");
        let manual = root.path().join("my saves");
        let password = "testing only, offline backup";
        for directory in [&vault, &manual] {
            create(directory, password).unwrap();
            let store = Store::open(directory, password).unwrap();
            app.remember_history_location(&store).unwrap();
            app.remember_history_location(&store).unwrap();
        }
        let manifest = profile.join("storage-locations.json");
        let before = fs::read(&manifest).unwrap();
        let known = app.history_places().unwrap();
        assert!(known.create_under.is_none());
        assert_eq!(known.known.len(), 2);
        assert_eq!(
            known.known[0].checked_path().unwrap(),
            vault.canonicalize().unwrap()
        );
        assert_eq!(
            known.known[1].checked_path().unwrap(),
            manual.canonicalize().unwrap()
        );
        fs::rename(&parent, root.path().join("moved")).unwrap();
        fs::create_dir_all(&vault).unwrap();
        fs::rename(&manual, root.path().join("offline")).unwrap();
        assert!(known.known.iter().all(|p| p.checked_path().is_err()));
        let missing = app.history_places().unwrap();
        assert_eq!(missing.known.len(), 2);
        assert!(missing.known.iter().all(|p| !p.available()));
        assert_eq!(fs::read(&manifest).unwrap(), before);
        assert!(!String::from_utf8(before).unwrap().contains(password));
    }
}
