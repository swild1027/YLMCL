use std::time::Duration;

use serde_json::Value;
use ylmcl_download::{DownloadConfig, DownloadManager, DownloadOptions, DownloadSpec};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = reqwest::Client::builder().use_rustls_tls().build()?;
    let manifest_url = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
    let manifest: Value = serde_json::from_str(
        &client
            .get(manifest_url)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?,
    )?;
    let release = manifest["latest"]["release"]
        .as_str()
        .ok_or("no latest release")?;
    let version_url = manifest["versions"]
        .as_array()
        .ok_or("no versions")?
        .iter()
        .find(|entry| entry["id"].as_str() == Some(release))
        .and_then(|entry| entry["url"].as_str())
        .ok_or("release url missing")?;
    let version: Value = serde_json::from_str(
        &client
            .get(version_url)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?,
    )?;
    let artifact = &version["downloads"]["client"];
    let url = artifact["url"].as_str().ok_or("client url missing")?;
    let sha1 = artifact["sha1"].as_str().ok_or("client sha1 missing")?;
    let size = artifact["size"].as_u64().ok_or("client size missing")?;

    let directory =
        std::env::var("YLMCL_SMOKE_DIR").unwrap_or_else(|_| "target/mojang-smoke".to_string());
    let destination = std::path::Path::new(&directory).join(format!("{release}-client.jar"));
    tokio::fs::create_dir_all(&destination.parent().unwrap()).await?;

    let manager = DownloadManager::new(DownloadConfig {
        concurrency: 4,
        origin_concurrency: 4,
        adaptive: None,
        max_attempts: 3,
        base_backoff: Duration::from_millis(250),
        max_backoff: Duration::from_secs(3),
        idle_timeout: Duration::from_secs(60),
        first_byte_timeout: Duration::from_secs(10),
        connect_timeout: Duration::from_secs(15),
        user_agent: "YLMCL-smoke/0.1".to_string(),
        source_mode: ylmcl_download::DownloadSourceMode::Official,
        verbose: false,
        cooldown_wait_limit: Duration::from_secs(60),
        speed_limit: None,
    })?;
    let report = manager
        .download(
            &DownloadSpec::new([url], sha1, Some(size)),
            &destination,
            DownloadOptions::default(),
        )
        .await?;
    println!(
        "ok release={release} bytes={} source={} attempts={} sha1={} path={}",
        report.bytes,
        report.source_index,
        report.attempts,
        report.sha1,
        destination.display()
    );
    Ok(())
}
