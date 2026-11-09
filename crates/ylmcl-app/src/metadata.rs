//! Version metadata: the one manifest fetch and the small mappings from the
//! Piston manifest to the contract version summary.

use std::collections::HashSet;

use serde_json::Value;
use std::error::Error;
use ylmcl_contract::{CommandError, ErrorCode, ListVersionsResponse, VersionSummary};

pub const DEFAULT_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

/// The version graph refuses a chain longer than 16 documents; fetching beyond
/// that would download metadata the planner can never use.
pub(crate) const MAX_VERSION_DOCUMENTS: usize = 16;

/// Fetch and parse one JSON document. Network and parsing failures both carry
/// the URL, so a log line names the host that failed.
pub(crate) async fn fetch_json(client: &reqwest::Client, url: &str) -> Result<Value, CommandError> {
    fetch_json_verified(client, url, None).await
}

/// One bounded metadata document. The status and headers are retained so a
/// catalog source can tell "no release" (404), "restricted" (403/429), a
/// malformed answer and a transport failure apart instead of collapsing them
/// all into an empty result.
pub(crate) struct FetchedDocument {
    pub(crate) status: reqwest::StatusCode,
    pub(crate) headers: reqwest::header::HeaderMap,
    pub(crate) bytes: Vec<u8>,
}

pub(crate) async fn fetch_document(
    client: &reqwest::Client,
    url: &str,
) -> Result<FetchedDocument, CommandError> {
    fetch_request(client.get(url), &format!("GET {url}")).await
}

pub(crate) async fn fetch_request(
    request: reqwest::RequestBuilder,
    description: &str,
) -> Result<FetchedDocument, CommandError> {
    let token = crate::transfer::token();
    loop {
        if !token.ready().await {
            return Err(crate::source::cancellation_error(
                "before fetching metadata",
            ));
        }
        let attempt = request
            .try_clone()
            .expect("metadata requests have buffered bodies");
        tokio::select! {
            biased;
            _ = token.wait() => return Err(crate::source::cancellation_error("while fetching metadata")),
            _ = token.paused() => continue,
            result = read_request(attempt, description) => return result,
        }
    }
}

async fn read_request(
    request: reqwest::RequestBuilder,
    description: &str,
) -> Result<FetchedDocument, CommandError> {
    let mut response = request.send().await.map_err(|error| {
        let mut detail = error.to_string();
        let mut cause = error.source();
        while let Some(next) = cause {
            detail.push_str(": ");
            detail.push_str(&next.to_string());
            cause = next.source();
        }
        CommandError::new(
            ErrorCode::NetworkFailed,
            format!("{description} failed: {detail}"),
        )
    })?;
    let status = response.status();
    let headers = response.headers().clone();
    // Preserve the original early return: a non-success response is not read
    // into memory as if it were metadata.
    if !status.is_success() {
        return Ok(FetchedDocument {
            status,
            headers,
            bytes: Vec::new(),
        });
    }
    const MAX_METADATA_BYTES: usize = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    loop {
        let received = response.chunk().await;
        let Some(chunk) = received.map_err(|error| {
            CommandError::new(
                ErrorCode::NetworkFailed,
                format!("{description} failed while reading the body: {error}"),
            )
        })?
        else {
            break;
        };
        if bytes.len().saturating_add(chunk.len()) > MAX_METADATA_BYTES {
            return Err(CommandError::new(
                ErrorCode::NetworkFailed,
                format!("{description} metadata exceeds 16 MiB"),
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(FetchedDocument {
        status,
        headers,
        bytes,
    })
}

/// Source-provided freshness marker (`Date`, else `Last-Modified`). Absent is
/// reported as absent; the launcher never invents a local timestamp.
pub(crate) fn document_as_of(document: &FetchedDocument) -> Option<String> {
    for name in ["date", "last-modified"] {
        if let Some(value) = document.headers.get(name).and_then(|v| v.to_str().ok()) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

pub(crate) async fn fetch_json_verified(
    client: &reqwest::Client,
    url: &str,
    expected_sha1: Option<&str>,
) -> Result<Value, CommandError> {
    let document = fetch_document(client, url).await?;
    if !document.status.is_success() {
        return Err(CommandError::new(
            ErrorCode::NetworkFailed,
            format!("GET {url} returned http {}", document.status),
        ));
    }
    let bytes = document.bytes;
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

/// Fetch a small text document, such as a Maven `.sha1` sidecar.
///
/// The body is trimmed and bounded: a sidecar is one checksum, and a host that
/// returns a page instead must not be mistaken for a checksum.
pub(crate) async fn fetch_text(
    client: &reqwest::Client,
    url: &str,
) -> Result<String, CommandError> {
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
    const MAX_TEXT_BYTES: usize = 1024 * 1024;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        CommandError::new(
            ErrorCode::NetworkFailed,
            format!("GET {url} failed while reading the body: {error}"),
        )
    })? {
        if bytes.len().saturating_add(chunk.len()) > MAX_TEXT_BYTES {
            return Err(CommandError::new(
                ErrorCode::NetworkFailed,
                format!("GET {url} exceeds 1 MiB"),
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&bytes).trim().to_string())
}

/// One manifest entry's download location and declared checksum. The checksum
/// stays optional because not every source declares one up front.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ManifestVersion<'a> {
    pub(crate) url: &'a str,
    pub(crate) sha1: Option<&'a str>,
}

/// The manifest entry for one id. A version a user asked for that the manifest
/// does not list is an argument error, matching the CLI exit code.
pub(crate) fn manifest_version<'a>(
    manifest: &'a Value,
    version: &str,
) -> Result<ManifestVersion<'a>, CommandError> {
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
    let url = entry.get("url").and_then(Value::as_str).ok_or_else(|| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("version {version} has no url"),
        )
    })?;
    Ok(ManifestVersion {
        url,
        sha1: entry.get("sha1").and_then(Value::as_str),
    })
}

/// A document's declared parent, trimmed; an empty string means standalone.
pub(crate) fn inherited_parent(json: &Value) -> Option<String> {
    json.get("inheritsFrom")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|parent| !parent.is_empty())
        .map(str::to_string)
}

/// One chain step shared by the fetch loop and its offline tests: refuse a
/// duplicate id (cycle) and a chain the planner would reject as too deep.
/// Returns the declared parent of `json`, if any.
pub(crate) fn accept_chain_document(
    id: &str,
    json: &Value,
    seen: &mut HashSet<String>,
    loaded: usize,
) -> Result<Option<String>, CommandError> {
    if loaded >= MAX_VERSION_DOCUMENTS {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            format!(
                "version inheritance is deeper than {MAX_VERSION_DOCUMENTS} documents at {id}; refusing to fetch more"
            ),
        ));
    }
    if !seen.insert(id.to_string()) {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            format!("version inheritance cycle: {id} appears more than once"),
        ));
    }
    Ok(inherited_parent(json))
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
    fn manifest_version_finds_the_requested_version() {
        assert_eq!(
            manifest_version(&manifest(), "1.21").unwrap().url,
            "https://example.test/1.21.json"
        );
    }

    #[test]
    fn manifest_version_rejects_an_unknown_version_as_an_argument_error() {
        let error = manifest_version(&manifest(), "1.20.9").unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(
            error.message.contains("not in the manifest"),
            "{}",
            error.message
        );
    }

    #[test]
    fn manifest_version_requires_a_versions_array() {
        let error = manifest_version(&json!({}), "1.21").unwrap_err();
        assert_eq!(error.code, ErrorCode::InstallFailed);
        assert!(
            error.message.contains("no versions array"),
            "{}",
            error.message
        );
    }

    #[test]
    fn manifest_version_requires_a_url() {
        let document = json!({ "versions": [{ "id": "1.21" }] });
        let error = manifest_version(&document, "1.21").unwrap_err();
        assert_eq!(error.code, ErrorCode::InstallFailed);
        assert!(error.message.contains("has no url"), "{}", error.message);
    }

    #[test]
    fn manifest_version_keeps_the_declared_checksum() {
        let document = json!({
            "versions": [
                {
                    "id": "1.21",
                    "url": "https://example.test/1.21.json",
                    "sha1": "0123456789abcdef0123456789abcdef01234567"
                }
            ]
        });
        let entry = manifest_version(&document, "1.21").unwrap();
        assert_eq!(entry.url, "https://example.test/1.21.json");
        assert_eq!(entry.sha1, Some("0123456789abcdef0123456789abcdef01234567"));
        assert_eq!(
            manifest_version(&document, "missing").unwrap_err().code,
            ErrorCode::InvalidArgument
        );
    }

    #[test]
    fn inherited_parent_trims_and_treats_empty_as_standalone() {
        assert_eq!(
            inherited_parent(&json!({"inheritsFrom": " 1.20.1 " })),
            Some("1.20.1".to_string())
        );
        assert_eq!(inherited_parent(&json!({"inheritsFrom": "   "})), None);
        assert_eq!(inherited_parent(&json!({})), None);
        assert_eq!(inherited_parent(&json!({"inheritsFrom": 7})), None);
    }

    #[test]
    fn the_chain_step_refuses_a_cycle() {
        let mut seen = HashSet::new();
        let a = json!({"inheritsFrom": "b"});
        let b = json!({"inheritsFrom": "c"});
        let c = json!({"inheritsFrom": "a"});
        assert_eq!(
            accept_chain_document("a", &a, &mut seen, 0)
                .unwrap()
                .as_deref(),
            Some("b")
        );
        assert_eq!(
            accept_chain_document("b", &b, &mut seen, 1)
                .unwrap()
                .as_deref(),
            Some("c")
        );
        assert_eq!(
            accept_chain_document("c", &c, &mut seen, 2)
                .unwrap()
                .as_deref(),
            Some("a")
        );
        let error = accept_chain_document("a", &a, &mut seen, 3).unwrap_err();
        assert_eq!(error.code, ErrorCode::InstallFailed);
        assert!(error.message.contains("cycle"), "{}", error.message);
    }

    #[test]
    fn the_chain_step_stops_at_the_planner_limit() {
        let mut seen = HashSet::new();
        for index in 0..MAX_VERSION_DOCUMENTS {
            let parent = format!("d{}", index + 1);
            let json = json!({ "inheritsFrom": parent });
            assert_eq!(
                accept_chain_document(&format!("d{index}"), &json, &mut seen, index)
                    .unwrap()
                    .as_deref(),
                Some(parent.as_str())
            );
        }
        let error =
            accept_chain_document("d16", &json!({}), &mut seen, MAX_VERSION_DOCUMENTS).unwrap_err();
        assert_eq!(error.code, ErrorCode::InstallFailed);
        assert!(
            error.message.contains("deeper than 16"),
            "{}",
            error.message
        );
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

    #[tokio::test]
    async fn metadata_pause_reopens_a_timed_out_connection_on_resume() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/metadata", listener.local_addr().unwrap());
        let (sent, received) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 1024];
            assert!(socket.read(&mut request).await.unwrap() > 0);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 14\r\nConnection: close\r\n\r\n{")
                .await
                .unwrap();
            sent.send(()).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            drop(socket);
            let (mut socket, _) = listener.accept().await.unwrap();
            assert!(socket.read(&mut request).await.unwrap() > 0);
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 14\r\nConnection: close\r\n\r\n{\"ready\":true}").await.unwrap();
        });
        let token = ylmcl_download::CancelToken::default();
        let copied = token.clone();
        let job = tokio::spawn(async move {
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_millis(200))
                .build()
                .unwrap();
            crate::transfer::scope(copied, fetch_json(&client, &url)).await
        });
        received.await.unwrap();
        token.set_paused(true);
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        assert!(!job.is_finished());
        token.set_paused(false);
        let document = tokio::time::timeout(std::time::Duration::from_secs(3), job)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(document["ready"], true);
        server.await.unwrap();
    }
}
