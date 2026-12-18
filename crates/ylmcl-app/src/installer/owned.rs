// A job can own temporary installer material before it has installed the game.
// Never infer ownership by enumerating an existing player's installer directory.
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use ylmcl_storage::{deployment::CheckedFile, jar_index::file_stamp};

#[derive(Default)]
pub(crate) struct Files {
    files: Vec<(PathBuf, String, String)>,
    dirs: Vec<(PathBuf, ylmcl_storage::deployment::Identity)>,
}
impl Files {
    fn dir(&mut self, path: &Path) {
        if let Ok(Some(id)) = ylmcl_storage::directory_identity(path) {
            self.dirs.push((path.to_owned(), id));
        }
    }
    fn file(&mut self, path: PathBuf, digest: String) {
        if let Some(stamp) = file_stamp(&path) {
            self.files.push((path, stamp, digest));
        }
    }
    pub(crate) fn archive(&mut self, dir: &Path, sha: &str) {
        let locks = dir.join(".ylmcl/locks");
        self.dir(dir);
        self.dir(&dir.join(".ylmcl"));
        self.dir(&locks);
        self.file(
            locks.join(format!("installer-{sha}.lease")),
            ylmcl_storage::sha1_hex(&[]),
        );
        self.file(dir.join(format!("{sha}.jar")), sha.to_owned());
    }
    pub(super) fn logs(&mut self, dir: &Path, new_parent: bool, java: &Path, steps: usize) {
        if new_parent {
            if let Some(parent) = dir.parent() {
                self.dir(parent);
            }
        }
        self.dir(dir);
        let header = format!("$ {} -cp ", java.display());
        for i in 0..steps {
            let path = dir.join(format!("installer-{i}.log"));
            let Ok(mut file) = CheckedFile::open(&path) else {
                continue;
            };
            use std::io::Read;
            let mut bytes = vec![0; header.len()];
            if fs::File::open(&path)
                .and_then(|mut f| f.read_exact(&mut bytes))
                .is_ok()
                && bytes == header.as_bytes()
            {
                if let Ok(digest) = file.sha1() {
                    self.file(path, digest);
                }
            }
        }
    }
    pub(crate) fn discard(&mut self) -> io::Result<()> {
        for (path, stamp, digest) in self.files.drain(..) {
            if file_stamp(&path).as_ref() != Some(&stamp) {
                continue;
            }
            let mut file = CheckedFile::open(&path)?;
            if file.state()?.links == 1
                && file.sha1()? == digest
                && file_stamp(&path).as_ref() == Some(&stamp)
            {
                fs::remove_file(path)?;
            }
        }
        for (dir, id) in self.dirs.drain(..).rev() {
            if ylmcl_storage::directory_identity(&dir)? == Some(id) {
                match fs::remove_dir(dir) {
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
                        ) => {}
                    r => r?,
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leave_other_and_modified_logs_when_discarding_new_installer_files() {
        let temp = tempfile::tempdir().unwrap();
        let logs = temp.path().join("logs/job");
        fs::create_dir_all(&logs).unwrap();
        let first = logs.join("installer-0.log");
        let edited = logs.join("installer-1.log");
        let other = logs.join("installer-2.log");
        fs::write(&first, b"$ java -cp tool run").unwrap();
        fs::write(&edited, b"$ java -cp tool run").unwrap();
        fs::write(&other, b"mine").unwrap();
        let mut files = Files::default();
        files.logs(&logs, true, Path::new("java"), 3);
        fs::write(&edited, b"$ java -cp tool new").unwrap();
        files.discard().unwrap();
        assert!(!first.exists());
        assert_eq!(fs::read(&edited).unwrap(), b"$ java -cp tool new");
        assert_eq!(fs::read(&other).unwrap(), b"mine");
    }
}
