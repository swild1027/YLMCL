//! A restored window can belong to another process. Pass only an opaque
//! instance/session pair; the workbench must check its own final receipt.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::Path,
    time::Duration,
};
#[derive(Serialize, Deserialize)]
pub struct ExitNotice {
    pub instance: String,
    pub session: String,
}
fn valid(id: &str) -> bool {
    id.starts_with("s-")
        && id.len() <= 96
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
fn directory(data: &Path) -> std::path::PathBuf {
    data.join("native-desktop").join("game-exits")
}
fn safe_dir(dir: &Path) -> bool {
    [dir, dir.parent().unwrap()].iter().all(|p| {
        fs::symlink_metadata(p).is_ok_and(|m| {
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0 {
                return false;
            }
            m.is_dir()
        })
    })
}
impl ExitNotice {
    pub fn exists(data: &Path, id: &str) -> bool {
        valid(id) && directory(data).join(format!("{id}.json")).is_file()
    }
    pub fn publish(&self, data: &Path) -> io::Result<()> {
        if !valid(&self.session) || self.instance.len() > 512 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let dir = directory(data);
        fs::create_dir_all(&dir)?;
        if !safe_dir(&dir) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dir.canonicalize()?)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.persist_noclobber(dir.canonicalize()?.join(format!("{}.json", self.session)))
            .map_err(|e| e.error)?;
        Ok(())
    }
    pub fn pending(data: &Path, expected: Option<&str>) -> Vec<Self> {
        let dir = directory(data);
        if !safe_dir(&dir) {
            return Vec::new();
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|item| {
                let path = item.path();
                let id = path.file_stem()?.to_str()?;
                if !valid(id)
                    || path.extension()? != "json"
                    || expected.is_some_and(|e| e != id)
                    || !item.file_type().ok()?.is_file()
                {
                    return None;
                }
                let file = fs::File::open(&path).ok()?;
                let age = file.metadata().ok()?.modified().ok()?.elapsed().ok()?;
                let notice: Self = serde_json::from_reader(file.take(4096)).ok()?;
                if notice.session != id || notice.instance.len() > 512 {
                    return None;
                }
                fs::remove_file(path).ok()?;
                (age < Duration::from_secs(180)).then_some(notice)
            })
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restores_only_the_named_game_once() {
        let t = tempfile::tempdir().unwrap();
        for session in ["s-a", "s-b", "s-../s-c"] {
            let ok = ExitNotice {
                instance: "game".into(),
                session: session.into(),
            }
            .publish(t.path())
            .is_ok();
            assert_eq!(ok, session != "s-../s-c");
        }
        let a = ExitNotice::pending(t.path(), Some("s-a"));
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].session, "s-a");
        assert!(ExitNotice::pending(t.path(), Some("s-a")).is_empty());
        assert_eq!(ExitNotice::pending(t.path(), None)[0].session, "s-b");
    }
}
