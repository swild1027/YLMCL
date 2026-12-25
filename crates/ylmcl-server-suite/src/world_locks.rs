//! A manager with no child cannot infer that an external JVM has stopped.
//! Lock the known direct worlds before recovery. A full snapshot also admits
//! worlds discovered by its own traversal before reading their contents.
use crate::{inspect, registry};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

struct World {
    _directory: File,
    identity: String,
    session: Option<File>,
}

pub(crate) struct Worlds(BTreeMap<PathBuf, World>);

pub(crate) fn acquire(root: &Path) -> Result<Worlds, String> {
    let facts = inspect::inspect(root)?;
    registry::require_working_root(root, &facts)?;
    let mut held = Worlds(BTreeMap::new());
    for world in facts["worlds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
    {
        let rel = Path::new(world);
        // Preserve direct-world locking on first use. Never create files in
        // a nested directory that may contain only an archived world copy.
        held.protect(root, rel, root.join(rel).join("level.dat").is_file())?;
    }
    Ok(held)
}

impl Worlds {
    pub fn covers(&self, rel: &Path) -> bool {
        self.0.contains_key(rel)
    }
    pub fn protect(&mut self, root: &Path, rel: &Path, create: bool) -> Result<(), String> {
        if self.covers(rel) {
            return Ok(());
        }
        let path = root.join(rel);
        let (directory, identity) = registry::directory(&path)?;
        let lock = path.join("session.lock");
        let mut options = File::options();
        options
            .read(true)
            .write(true)
            .create(create)
            .truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
            };
            options
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        match fs::symlink_metadata(&lock) {
            Ok(m) => {
                inspect::ordinary(&lock, m)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
        let session = match options.open(&lock) {
            Ok(file) => {
                if !inspect::ordinary(&lock, file.metadata().map_err(|e| e.to_string())?)?.is_file()
                {
                    return Err("世界运行锁不是普通文件。".into());
                }
                file.try_lock().map_err(|_| {
                    format!(
                        "世界「{}」正在使用中或无法取得运行锁，请先在原管理器中正常停服。",
                        rel.display()
                    )
                })?;
                Some(file)
            }
            Err(e) if !create && e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("无法核对世界「{}」的运行锁：{e}", rel.display())),
        };
        self.0.insert(
            rel.to_owned(),
            World {
                _directory: directory,
                identity,
                session,
            },
        );
        Ok(())
    }

    /// Recheck changes to a missing marker and to any ancestor while the
    /// private snapshot is still disposable. Windows handles deny deletion.
    pub fn validate(&self, root: &Path) -> Result<(), String> {
        for (rel, held) in &self.0 {
            let path = root.join(rel);
            let (_, id) = registry::directory(&path)?;
            let lock = path.join("session.lock");
            let unchanged = match (&held.session, fs::symlink_metadata(&lock)) {
                (None, Err(e)) if e.kind() == io::ErrorKind::NotFound => true,
                (Some(file), Ok(m)) => {
                    inspect::ordinary(&lock, m)?;
                    registry::file_id(file)?
                        == registry::file_id(&File::open(&lock).map_err(|e| e.to_string())?)?
                }
                _ => false,
            };
            if id != held.identity || !unchanged {
                return Err(format!(
                    "世界「{}」或运行锁已变化，未发布备份。请确认停服后重试。",
                    rel.display()
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archived_world_is_untouched_and_a_late_session_vetoes_publication() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let world = root.join("old/world");
        let dest = tmp.path().join("dest");
        fs::create_dir_all(&world).unwrap();
        fs::create_dir(&dest).unwrap();
        fs::write(world.join("level.dat"), "idle").unwrap();
        let mut guards = acquire(&root).unwrap();
        crate::snapshot_files::capture(&root, &dest, &tmp.path().join("vault"), &mut guards)
            .unwrap();
        assert!(!world.join("session.lock").exists());
        guards.validate(&root).unwrap();
        fs::write(world.join("session.lock"), "new").unwrap();
        assert!(guards.validate(&root).is_err());
    }
    #[test]
    fn previously_registered_outer_is_rechecked_before_capture() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("wrapper");
        let data = tmp.path().join("data");
        let vault = tmp.path().join("vault");
        fs::create_dir_all(root.join("server")).unwrap();
        fs::create_dir(&data).unwrap();
        fs::write(root.join("start.cmd"), "never run").unwrap();
        registry::register(&data, &root).unwrap();
        fs::write(root.join("permission.yml"), "level: 1").unwrap();
        fs::write(root.join("config.yml"),"handler: vanilla_handler\nplugin_directories: [plugins]\nworking_directory: server\nstart_command: unused\n").unwrap();
        assert!(crate::backup::backup(&root, &vault)
            .unwrap_err()
            .contains("MCDR"));
        assert_eq!(
            registry::instances(&data)
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(crate::backup::list(&vault).unwrap(), serde_json::json!([]));
    }
}
