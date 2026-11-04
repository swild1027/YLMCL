//! Which Java runs an installer.
//!
//! The installer is a separate external program with its own Java requirement,
//! so this module never derives a Java from the game version. An explicit path
//! wins; otherwise the caller supplies a short, ordered list of candidates it
//! actually controls (a registered runtime, a configured path). A path the
//! caller named explicitly that does not exist is an error, not an invitation
//! to silently pick another Java.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallerJava {
    path: PathBuf,
}

/// What the caller allows, in priority order. `explicit` and `candidates` are
/// both paths the caller already chose; this module does not scan the system.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallerJavaRequest {
    pub explicit: Option<PathBuf>,
    pub candidates: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InstallerJavaError {
    #[error("the configured installer java {0} does not exist")]
    ExplicitMissing(PathBuf),
    #[error("the installer java {0} is not a file")]
    NotAFile(PathBuf),
    #[error(
        "no installer java is configured; name one explicitly instead of reusing the game java as a guess"
    )]
    Missing,
}

impl InstallerJava {
    pub fn resolve(request: &InstallerJavaRequest) -> Result<Self, InstallerJavaError> {
        if let Some(explicit) = request.explicit.as_ref() {
            return validate(explicit, true);
        }
        for candidate in &request.candidates {
            if candidate.is_file() {
                return validate(candidate, false);
            }
        }
        Err(InstallerJavaError::Missing)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn validate(path: &Path, explicit: bool) -> Result<InstallerJava, InstallerJavaError> {
    if !path.is_file() {
        let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        return Err(if explicit && !path.exists() {
            InstallerJavaError::ExplicitMissing(absolute)
        } else {
            InstallerJavaError::NotAFile(absolute)
        });
    }
    Ok(InstallerJava {
        path: std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> tempfile::TempDir {
        let base =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/installer-java");
        std::fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(base).unwrap()
    }

    #[test]
    fn an_explicit_java_wins_over_candidates() {
        let dir = temp_dir();
        let explicit = dir.path().join("explicit-java.exe");
        let candidate = dir.path().join("candidate-java.exe");
        std::fs::write(&explicit, b"java").unwrap();
        std::fs::write(&candidate, b"java").unwrap();
        let java = InstallerJava::resolve(&InstallerJavaRequest {
            explicit: Some(explicit.clone()),
            candidates: vec![candidate],
        })
        .unwrap();
        assert_eq!(java.path(), std::path::absolute(&explicit).unwrap());
    }

    #[test]
    fn an_explicit_java_that_is_missing_is_not_replaced_by_a_candidate() {
        let dir = temp_dir();
        let missing = dir.path().join("missing-java.exe");
        let candidate = dir.path().join("candidate-java.exe");
        std::fs::write(&candidate, b"java").unwrap();
        let error = InstallerJava::resolve(&InstallerJavaRequest {
            explicit: Some(missing.clone()),
            candidates: vec![candidate],
        })
        .unwrap_err();
        assert!(
            matches!(&error, InstallerJavaError::ExplicitMissing(path) if *path == std::path::absolute(&missing).unwrap()),
            "{error}"
        );
    }

    #[test]
    fn missing_candidates_are_skipped_and_the_first_file_wins() {
        let dir = temp_dir();
        let first = dir.path().join("one-java.exe");
        let second = dir.path().join("two-java.exe");
        std::fs::write(&first, b"java").unwrap();
        std::fs::write(&second, b"java").unwrap();
        let java = InstallerJava::resolve(&InstallerJavaRequest {
            explicit: None,
            candidates: vec![dir.path().join("absent.exe"), first.clone(), second],
        })
        .unwrap();
        assert_eq!(java.path(), std::path::absolute(&first).unwrap());
    }

    #[test]
    fn no_configured_java_is_an_explicit_error() {
        let dir = temp_dir();
        let error = InstallerJava::resolve(&InstallerJavaRequest {
            explicit: None,
            candidates: vec![dir.path().join("absent.exe")],
        })
        .unwrap_err();
        assert!(matches!(error, InstallerJavaError::Missing), "{error}");
    }

    #[test]
    fn a_directory_is_not_a_java() {
        let dir = temp_dir();
        let error = InstallerJava::resolve(&InstallerJavaRequest {
            explicit: Some(dir.path().to_path_buf()),
            candidates: Vec::new(),
        })
        .unwrap_err();
        assert!(matches!(error, InstallerJavaError::NotAFile(_)), "{error}");
    }
}
