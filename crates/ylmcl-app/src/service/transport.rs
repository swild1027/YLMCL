//! Public metadata may move to a CDN. Account and API requests must end at
//! the selected endpoint, including redirects that preserve a POST body.
use crate::AppConfig;
use reqwest::{redirect::Policy, Client};
use ylmcl_contract::{CommandError, ErrorCode};

// Standalone providers must use the same Direct policy as the main service.
// Keep normal builds on the player's own transport settings.
pub(crate) fn http_builder() -> reqwest::ClientBuilder {
    let builder = Client::builder();
    #[cfg(any(test, feature = "pack-fixture"))]
    let builder = builder.no_proxy();
    builder
}

pub(crate) fn clients(config: &AppConfig) -> Result<(Client, Client), CommandError> {
    let build = |policy| {
        let mut builder = http_builder()
            .use_rustls_tls()
            .redirect(policy)
            .timeout(config.http_timeout);
        if let Some(agent) = &config.user_agent {
            builder = builder.user_agent(agent);
        }
        builder.build().map_err(|error| {
            CommandError::new(
                ErrorCode::NetworkFailed,
                format!("cannot build http client: {error}"),
            )
        })
    };
    let public = Policy::custom(|attempt| {
        if attempt.previous().len() >= 10
            || attempt
                .previous()
                .last()
                .is_none_or(|from| !ylmcl_download::secure_redirect(from, attempt.url()))
        {
            return attempt.error("invalid redirect or HTTPS downgrade");
        }
        attempt.follow()
    });
    Ok((build(public)?, build(Policy::none())?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[tokio::test]
    async fn only_public_metadata_follows_a_redirect() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let source = tokio::spawn(async move {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = [0; 4096];
                let mut n = 0;
                while n < buf.len() && !buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                    let read = stream.read(&mut buf[n..]).await.unwrap();
                    assert!(read > 0);
                    n += read;
                }
                let response: &[u8] = if buf[..n].starts_with(b"GET /moved ") {
                    b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else {
                    b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /moved\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                };
                stream.write_all(response).await.unwrap();
            }
        });
        let (ordinary, strict) = clients(&AppConfig::default()).unwrap();
        let url = format!("http://{address}/original");
        assert_eq!(strict.post(&url).send().await.unwrap().status(), 307);
        assert_eq!(ordinary.get(url).send().await.unwrap().status(), 200);
        source.await.unwrap();
    }
}
