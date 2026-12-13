//! Network policy at the point of use. Cached bytes are still selected by digest.
use crate::DownloadError;
use reqwest::Url;

fn plain_endpoint(url: &Url) -> bool {
    url.host().is_some() && url.username().is_empty() && url.password().is_none()
}

fn local_fixture(url: &Url) -> bool {
    cfg!(debug_assertions) && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))
}

// Only rewrite initial historical addresses, never server-directed downgrades.
pub(crate) fn automatic(mut url: Url) -> Result<Url, DownloadError> {
    if plain_endpoint(&url) {
        if url.scheme() == "https" || (url.scheme() == "http" && local_fixture(&url)) {
            return Ok(url);
        }
        if url.scheme() == "http"
            && url.port().is_none()
            && matches!(
                url.host_str(),
                Some(
                    "libraries.minecraft.net"
                        | "resources.download.minecraft.net"
                        | "launchermeta.mojang.com"
                        | "piston-meta.mojang.com"
                        | "piston-data.mojang.com"
                        | "launcher.mojang.com"
                        | "files.minecraftforge.net"
                        | "maven.minecraftforge.net"
                        | "repo1.maven.org"
                        | "repo.maven.apache.org"
                        | "s3.amazonaws.com"
                )
            )
            && url.set_scheme("https").is_ok()
        {
            return Ok(url);
        }
    }
    Err(DownloadError::InvalidSource {
        url: "<automatic download>".into(),
        reason: "automatic downloads require HTTPS without embedded credentials".into(),
    })
}

/// Never return to cleartext after an HTTPS hop, including manual file downloads.
pub fn secure_redirect(from: &Url, to: &Url) -> bool {
    plain_endpoint(to)
        && (to.scheme() == "https"
            || (from.scheme() == "http"
                && to.scheme() == "http"
                && (!local_fixture(from) || local_fixture(to))))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn legacy_endpoints_upgrade_before_first_request() {
        assert_eq!(
            automatic(url("http://libraries.minecraft.net/a.jar?q=1"))
                .unwrap()
                .as_str(),
            "https://libraries.minecraft.net/a.jar?q=1"
        );
        for raw in [
            "http://other.test/a",
            "http://libraries.minecraft.net:8000/a",
            "https://user@host.test/a",
            "file:///a",
        ] {
            assert!(automatic(url(raw)).is_err());
        }
    }

    #[test]
    fn every_hop_preserves_https() {
        let plain = url("http://example.test/a");
        let tls = url("https://example.test/a");
        assert!(secure_redirect(&plain, &tls));
        assert!(secure_redirect(&tls, &url("https://cdn.example.test/b")));
        assert!(!secure_redirect(&tls, &plain));
        assert!(!secure_redirect(&tls, &url("http://127.0.0.1/b")));
        assert!(!secure_redirect(&tls, &url("https://user@host.test/b")));
    }
}
