//! Small transfer samples using the same connection pool, admission and rate limit as downloads.
use super::*;

impl DownloadManager {
    /// Sample a ZIP prefix without writing a part file. Returns the exact HTTP
    /// representation size, not a verification result. The caller supplies a
    /// time budget and must still verify the artifact against trusted metadata.
    pub async fn sample_zip(
        &self,
        source: &str,
        token: &CancelToken,
    ) -> Result<(u64, u64), DownloadError> {
        const SAMPLE: u64 = 64 * 1024;
        let url = Url::parse(source).map_err(|error| DownloadError::InvalidSource {
            url: source.to_owned(),
            reason: error.to_string(),
        })?;
        let diagnostic = diagnostic_url(&url);
        let invalid = || DownloadError::NotDownloadable {
            url: diagnostic.clone(),
        };
        if !token.ready().await {
            return Err(DownloadError::Cancelled { url: diagnostic });
        }
        let Some((mut response, _permit, ..)) = self
            .send_file_request(
                url,
                0,
                Some(SAMPLE - 1),
                None,
                &Some(token.clone()),
                RequestClass::Artifact,
            )
            .await?
        else {
            return Err(invalid());
        };
        let total = match response.status() {
            StatusCode::PARTIAL_CONTENT => {
                let header = response
                    .headers()
                    .get(CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok());
                let (bounds, total) = header
                    .and_then(|value| value.strip_prefix("bytes "))
                    .and_then(|value| value.split_once('/'))
                    .ok_or_else(invalid)?;
                let total: u64 = total.parse().map_err(|_| invalid())?;
                let end = total.checked_sub(1).ok_or_else(invalid)?.min(SAMPLE - 1);
                if bounds != format!("0-{end}") {
                    return Err(invalid());
                }
                total
            }
            StatusCode::OK => response.content_length().ok_or_else(invalid)?,
            _ => return Err(self.response_error(&response, 1)),
        };
        if total < 4 {
            return Err(invalid());
        }
        let read = async {
            let mut prefix = [0; 4];
            let mut received = 0u64;
            while received < total.min(SAMPLE) {
                let chunk = response
                    .chunk()
                    .await
                    .map_err(|source| DownloadError::Http {
                        url: diagnostic.clone(),
                        source: source.without_url(),
                    })?
                    .ok_or_else(invalid)?;
                let len = chunk.len() as u64;
                self.network_bytes.fetch_add(len, Ordering::Relaxed);
                self.limit_network_bytes(len).await;
                if received < 4 {
                    let offset = received as usize;
                    let n = (4 - offset).min(chunk.len());
                    prefix[offset..offset + n].copy_from_slice(&chunk[..n]);
                }
                received += len;
                if received >= 4 && prefix != *b"PK\x03\x04" {
                    return Err(invalid());
                }
            }
            Ok((total, total.min(SAMPLE)))
        };
        tokio::select! {
            biased;
            _ = token.wait() => Err(DownloadError::Cancelled { url: diagnostic.clone() }),
            _ = self.abort.wait() => Err(DownloadError::CircuitOpen { url: diagnostic.clone() }),
            _ = token.paused() => Err(invalid()),
            result = read => result,
        }
    }
}
