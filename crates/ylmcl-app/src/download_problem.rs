//! Translate typed causes before diagnostics are formatted. A translation or
//! an upstream message change must never enable an action on the user's files.
use std::io;
use ylmcl_contract::{CommandError, CommandProblem};
use ylmcl_download::DownloadError;
use ylmcl_storage::StorageError;

pub(crate) fn io_error(error: CommandError, source: &io::Error) -> CommandError {
    match source.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            error.with_problem(CommandProblem::StorageFull)
        }
        io::ErrorKind::PermissionDenied => error.with_problem(CommandProblem::AccessDenied),
        _ => error,
    }
}

pub(crate) fn storage(error: CommandError, source: &StorageError) -> CommandError {
    match source {
        StorageError::ChecksumMismatch { .. } | StorageError::SizeMismatch { .. } => {
            error.with_problem(CommandProblem::Integrity)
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

pub(crate) fn pack_file(target: &std::path::Path, cause: &DownloadError) -> CommandError {
    use ylmcl_contract::ErrorCode;
    let file = target.file_name().unwrap_or_default().to_string_lossy();
    let host = |url: &str| ylmcl_download::host_of(url).unwrap_or_else(|| "下载站点".into());
    match cause {
        DownloadError::AllSourcesCooling {
            sources,
            retry_after,
        } => {
            let wait = retry_after
                .map(|t| format!("，当时预计还需等待 {} 秒", t.as_secs_f64().ceil() as u64))
                .unwrap_or_default();
            let site = match sources.as_slice() {
                [s] => host(s),
                _ => "可用站点".into(),
            };
            CommandError::new(
                ErrorCode::SourceCooling,
                format!("{file} 暂时无法从 {site} 获取{wait}。"),
            )
        }
        DownloadError::Status {
            url,
            status: status @ (404 | 410),
            ..
        } => CommandError::new(
            ErrorCode::NetworkFailed,
            format!(
                "{} 已找不到 {file}（HTTP {status}）。请检查整合包是否有更新。",
                host(url)
            ),
        ),
        DownloadError::Status { url, status, .. } => CommandError::new(
            ErrorCode::NetworkFailed,
            format!("{} 返回 HTTP {status}，未能下载 {file}。", host(url)),
        ),
        DownloadError::Http { url, .. }
        | DownloadError::InterruptedBody { url, .. }
        | DownloadError::NetworkTimeout { url, .. } => CommandError::new(
            ErrorCode::NetworkFailed,
            format!("与 {} 的连接中断或超时，未能下载 {file}。", host(url)),
        ),
        _ => download(
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot download pack file {}: {cause}", target.display()),
            ),
            cause,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ylmcl_contract::ErrorCode;

    #[test]
    fn pack_failures_name_the_member_without_request_secrets() {
        let cause = DownloadError::Status {
            url: "https://cdn.example.test/file?token=secret".into(),
            status: 404,
            retry_after: None,
            attempts: 1,
        };
        let error = pack_file(std::path::Path::new("mods/luck.jar"), &cause);
        assert!(
            error.message.contains("luck.jar")
                && error.message.contains("cdn.example.test")
                && error.message.contains("404")
        );
        assert!(!error.message.contains("secret") && !error.message.contains('/'));
    }

    #[test]
    fn details_survive_history_without_matching_diagnostic_text() {
        let error = || CommandError::new(ErrorCode::InstallFailed, "opaque");
        for (kind, expected) in [
            (io::ErrorKind::StorageFull, CommandProblem::StorageFull),
            (
                io::ErrorKind::PermissionDenied,
                CommandProblem::AccessDenied,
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
