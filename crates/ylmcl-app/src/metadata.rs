//! Version metadata: the one manifest fetch and the small mappings from the
//! Piston manifest to the contract version summary.

use serde_json::Value;
use ylmcl_contract::{CommandError, ErrorCode, ListVersionsResponse, VersionSummary};

pub const DEFAULT_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

/// Fetch and parse one JSON document. Network and parsing failures both carry
/// the URL, so a log line names the host that failed.
pub(crate) async fn fetch_json(client: &reqwest::Client, url: &str) -> Result<Value, CommandError> {
    let response = client.get(url).send().await.map_err(|error| {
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
    let bytes = response.bytes().await.map_err(|error| {
        CommandError::new(
            ErrorCode::NetworkFailed,
            format!("GET {url} failed while reading the body: {error}"),
        )
    })?;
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
