//! Version metadata: the one manifest fetch and the small mappings from the
//! Piston manifest to the contract version summary.

use serde_json::Value;
use ylmcl_contract::{CommandError, ErrorCode, ListVersionsResponse, VersionSummary};

pub const DEFAULT_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

/// Fetch and parse one JSON document. Network and parsing failures both carry
/// the URL, so a log line names the host that failed.
pub(crate) async fn fetch_json(client: &reqwest::Client, url: &str) -> Result<Value, CommandError> {
    fetch_json_verified(client, url, None).await
}

pub(crate) async fn fetch_json_verified(
    client: &reqwest::Client,
    url: &str,
    expected_sha1: Option<&str>,
) -> Result<Value, CommandError> {
    let mut response = client.get(url).send().await.map_err(|error| {
        CommandError::new(
            ErrorCode::NetworkFailed,
            format!("GET {url} failed: {error}"),
        )
    })?;
    let status = response.status();
    if !status.is_success() {
        return Err(CommandError::new(
            ErrorCode::NetworkFailed,
            format!("GET {url} returned http {status}"),
        ));
    }
    const MAX_METADATA_BYTES: usize = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        CommandError::new(
            ErrorCode::NetworkFailed,
            format!("GET {url} failed while reading the body: {error}"),
        )
    })? {
        if bytes.len().saturating_add(chunk.len()) > MAX_METADATA_BYTES {
            return Err(CommandError::new(
                ErrorCode::NetworkFailed,
                format!("GET {url} metadata exceeds 16 MiB"),
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    if let Some(expected) = expected_sha1 {
        let actual = ylmcl_storage::sha1_hex(&bytes);
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!("version metadata checksum mismatch for {url}"),
            ));
        }
    }
    serde_json::from_slice(&bytes).map_err(|error| {
        CommandError::new(
            ErrorCode::NetworkFailed,
            format!("GET {url} returned invalid json: {error}"),
        )
    })
}

/// The version document URL for one id. A version a user asked for that the
/// manifest does not list is an argument error, matching the CLI exit code.
pub(crate) fn manifest_version_url(
    manifest: &Value,
    version: &str,
) -> Result<String, CommandError> {
    let entries = manifest
        .get("versions")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            CommandError::new(
                ErrorCode::InstallFailed,
                "version manifest has no versions array",
            )
        })?;
    let entry = entries
        .iter()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some(version))
        .ok_or_else(|| {
            CommandError::invalid_argument(format!("version {version} is not in the manifest"))
        })?;
    entry
        .get("url")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("version {version} has no url"),
            )
        })
}

/// Project the manifest onto the command's version summary. Unknown or absent
/// optional fields become empty strings rather than failing the whole list.
pub(crate) fn list_versions(manifest: &Value) -> Result<ListVersionsResponse, CommandError> {
    let entries = manifest
        .get("versions")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            CommandError::new(
                ErrorCode::InstallFailed,
                "version manifest has no versions array",
            )
        })?;
    let versions = entries
        .iter()
        .filter_map(|entry| {
            let id = entry.get("id").and_then(Value::as_str)?.to_string();
            let kind = entry
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let released = entry
                .get("releaseTime")
                .or_else(|| entry.get("time"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            Some(VersionSummary { id, kind, released })
        })
        .collect();
    Ok(ListVersionsResponse { versions })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> Value {
        json!({
            "latest": { "release": "1.21", "snapshot": "26w01a" },
            "versions": [
                {
                    "id": "1.21",
                    "type": "release",
                    "url": "https://example.test/1.21.json",
                    "releaseTime": "2025-01-01T00:00:00+00:00"
                },
                { "id": "26w01a", "url": "https://example.test/26w01a.json" },
                { "type": "release", "url": "https://example.test/no-id.json" }
            ]
        })
    }

    #[test]
    fn manifest_version_url_finds_the_requested_version() {
        assert_eq!(
            manifest_version_url(&manifest(), "1.21").unwrap(),
            "https://example.test/1.21.json"
        );
    }

    #[test]
    fn manifest_version_url_rejects_an_unknown_version_as_an_argument_error() {
        let error = manifest_version_url(&manifest(), "1.20.9").unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(
            error.message.contains("not in the manifest"),
            "{}",
            error.message
        );
    }

    #[test]
    fn manifest_version_url_requires_a_versions_array() {
        let error = manifest_version_url(&json!({}), "1.21").unwrap_err();
        assert_eq!(error.code, ErrorCode::InstallFailed);
        assert!(
            error.message.contains("no versions array"),
            "{}",
            error.message
        );
    }

    #[test]
    fn manifest_version_url_requires_a_url() {
        let document = json!({ "versions": [{ "id": "1.21" }] });
        let error = manifest_version_url(&document, "1.21").unwrap_err();
        assert_eq!(error.code, ErrorCode::InstallFailed);
        assert!(error.message.contains("has no url"), "{}", error.message);
    }

    #[test]
    fn list_versions_projects_every_entry_and_defaults_missing_fields() {
        let versions = list_versions(&manifest()).unwrap().versions;
        assert_eq!(versions.len(), 2, "the entry without an id is skipped");
        assert_eq!(versions[0].id, "1.21");
        assert_eq!(versions[0].kind, "release");
        assert_eq!(versions[0].released, "2025-01-01T00:00:00+00:00");
        assert_eq!(versions[1].id, "26w01a");
        assert_eq!(versions[1].kind, "");
        assert_eq!(versions[1].released, "");
    }
}
