//! A short-lived, process-local record of an actual Java probe. A persisted
//! inventory row, launcher shim or ambiguous layout is never a cache hit.
use super::JavaObservation;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

struct Probe {
    executable: PathBuf,
    files: Vec<Option<String>>,
    at: Instant,
    flags: &'static [&'static str],
    value: JavaObservation,
}
static RECENT: Mutex<Vec<Probe>> = Mutex::new(Vec::new());

fn fingerprint(executable: &Path) -> Option<Vec<Option<String>>> {
    let home = executable.parent()?.parent()?;
    if !executable.is_absolute() || home.join("bin/java.exe") != executable {
        return None;
    }
    // Include both modular and Java 8 JDK/JRE layouts, and notice additions
    // (including a newly supplied client VM). No cached failures.
    let mut files = Vec::new();
    for part in [
        "bin/java.exe",
        "release",
        "bin/server/jvm.dll",
        "bin/client/jvm.dll",
        "jre/bin/server/jvm.dll",
        "jre/bin/client/jvm.dll",
        "bin/java.dll",
        "bin/jli.dll",
        "lib/modules",
        "lib/jvm.cfg",
        "lib/amd64/jvm.cfg",
        "lib/rt.jar",
        "jre/bin/java.exe",
        "jre/bin/jli.dll",
        "jre/bin/java.dll",
        "jre/lib/amd64/jvm.cfg",
        "jre/lib/rt.jar",
        "lib/tools.jar",
    ] {
        let path = home.join(part);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => {
                files.push(Some(ylmcl_storage::jar_index::file_stamp(&path)?))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => files.push(None),
            _ => return None,
        }
    }
    (files[0].is_some() && files[1].is_some() && files[2..6].iter().any(Option::is_some))
        .then_some(files)
}

pub(super) fn probe(
    path: &Path,
    flags: &'static [&'static str],
    allow_hit: bool,
    check: impl FnOnce() -> Result<JavaObservation, String>,
) -> Result<JavaObservation, String> {
    let Ok(executable) = path.canonicalize() else {
        return check();
    };
    // Resolving a launcher through another bin directory could change java.home.
    if path.parent().and_then(|p| p.canonicalize().ok()).as_deref() != executable.parent()
        || path.file_name() != executable.file_name()
    {
        return check();
    }
    let Some(files) = fingerprint(&executable) else {
        return check();
    };
    if let Ok(mut recent) = RECENT.lock() {
        recent.retain(|p| {
            p.at.elapsed() < Duration::from_secs(300)
                && (p.executable != executable || (allow_hit && files == p.files))
        });
        if let Some(hit) = recent
            .iter()
            .find(|p| p.executable == executable && p.flags == flags)
        {
            return Ok(hit.value.clone());
        }
    }
    let value = check()?;
    let Some(home) = executable.parent().and_then(Path::parent) else {
        return Ok(value);
    };
    if value
        .home
        .as_deref()
        .and_then(|p| p.canonicalize().ok())
        .is_some_and(|p| p == home || (value.major == 8 && p == home.join("jre")))
        && fingerprint(&executable).as_ref() == Some(&files)
    {
        if let Ok(mut recent) = RECENT.lock() {
            recent.retain(|p| p.executable != executable || p.flags != flags);
            if recent.len() >= 8 {
                recent.remove(0);
            }
            recent.push(Probe {
                executable,
                files,
                at: Instant::now(),
                flags,
                value: value.clone(),
            });
        }
    }
    Ok(value)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_replaced_or_added_in_a_runtime_invalidate_the_probe() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        std::fs::create_dir_all(home.join("bin/server")).unwrap();
        let path = home.join("bin/java.exe");
        assert!(fingerprint(&path).is_none());
        for name in ["bin/java.exe", "bin/server/jvm.dll", "release"] {
            std::fs::write(home.join(name), b"fixture").unwrap();
        }
        let a = fingerprint(&path).unwrap();
        let count = std::cell::Cell::new(0);
        let test = || {
            count.set(count.get() + 1);
            Ok(JavaObservation {
                version: "17".into(),
                major: 17,
                architecture: "x86_64".into(),
                vendor: None,
                early_access: false,
                home: Some(home.into()),
            })
        };
        probe(&path, &[], true, test).unwrap();
        probe(&path, &[], true, test).unwrap();
        assert_eq!(count.get(), 1);
        probe(&path, &["g1"], true, test).unwrap();
        probe(&path, &["g1"], true, test).unwrap();
        assert_eq!(count.get(), 2);
        probe(&path, &[], false, test).unwrap();
        probe(&path, &["g1"], true, test).unwrap();
        assert_eq!(count.get(), 4);
        std::fs::rename(home.join("bin/server/jvm.dll"), home.join("previous.dll")).unwrap();
        std::fs::write(home.join("bin/server/jvm.dll"), b"fixture").unwrap();
        let b = fingerprint(&path).unwrap();
        assert_ne!(a, b);
        probe(&path, &[], true, test).unwrap();
        assert_eq!(count.get(), 5);
        std::fs::write(home.join("bin/jli.dll"), b"fixture").unwrap();
        assert_ne!(b, fingerprint(&path).unwrap());
    }
}
