//! Translate typed causes before diagnostics are formatted. A translation or
//! an upstream message change must never enable an action on the user's files.
use std::io;
use ylmcl_contract::{CommandError, DownloadProblem};
use ylmcl_download::DownloadError;
use ylmcl_storage::StorageError;

pub(crate) fn io_error(error: CommandError, source: &io::Error) -> CommandError {
    match source.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            error.with_problem(DownloadProblem::StorageFull)
        }
        io::ErrorKind::PermissionDenied => error.with_problem(DownloadProblem::AccessDenied),
        _ => error,
    }
}

pub(crate) fn storage(error: CommandError, source: &StorageError) -> CommandError {
    match source {
        StorageError::ChecksumMismatch { .. } | StorageError::SizeMismatch { .. } => {
            error.with_problem(DownloadProblem::Integrity)
        }
        StorageError::Io { source, .. } | StorageError::AtomicReplace { source, .. } => {
            io_error(error, source)
        }
        _ => error,
    }
}

pub(crate) fn download(error: CommandError, source: &DownloadError) -> CommandError {
    match source {
        DownloadError::Storage(source) => storage(error, source),
        _ => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ylmcl_contract::ErrorCode;

    #[test]
    fn details_survive_history_without_matching_diagnostic_text() {
        let error = || CommandError::new(ErrorCode::InstallFailed, "opaque");
        for (kind, expected) in [
            (io::ErrorKind::StorageFull, DownloadProblem::StorageFull),
            (
                io::ErrorKind::PermissionDenied,
                DownloadProblem::AccessDenied,
            ),
        ] {
            let source = DownloadError::Storage(StorageError::Io {
                op: "write",
                path: "file".into(),
                source: io::Error::from(kind),
            });
            let actual = download(error(), &source);
            let restored: CommandError = serde_json::from_value(actual.to_json()).unwrap();
            assert_eq!(restored.problem.as_deref(), Some(&expected));
            assert_eq!(restored.message, "opaque");
        }
        assert!(error().to_json().get("problem").is_none());
        let older: CommandError = serde_json::from_value(error().to_json()).unwrap();
        assert_eq!(older, error());
    }
}
