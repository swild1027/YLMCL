use serde_json::{json, Value};
use std::{fs, path::Path, time::Duration};
use ylmcl_download::{DownloadConfig, DownloadManager, DownloadSpec};
use ylmcl_storage::FileHash;
fn str_at<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v[k].as_str().ok_or_else(|| format!("来源清单缺少 {k}"))
}
async fn metadata(c: &reqwest::Client, url: &str) -> Result<Value, String> {
    c.get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())
}
pub async fn create(
    root: &Path,
    kind: &str,
    version: &str,
    accept_eula: bool,
) -> Result<Value, String> {
    // Preparing a distribution does not require accepting terms on anyone else's behalf.
    if root.exists() || !root.is_absolute() {
        return Err("目标必须是全新的绝对路径".into());
    }
    if version.is_empty()
        || version.len() > 64
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
    {
        return Err("无效游戏版本".into());
    }
    let client = reqwest::Client::builder()
        .user_agent("YLMCL-server-suite/0.1 (https://github.com/Swild1029/YLMCL)")
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;
    let (url, digest, size, jar) = match kind {
        "Vanilla" => {
            let m = metadata(
                &client,
                "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
            )
            .await?;
            let v = m["versions"]
                .as_array()
                .and_then(|a| a.iter().find(|v| v["id"] == version))
                .ok_or("未找到此原版版本")?;
            let v = metadata(&client, str_at(v, "url")?).await?;
            let server = &v["downloads"]["server"];
            (
                str_at(server, "url")?.to_string(),
                str_at(server, "sha1")?.to_string(),
                server["size"].as_u64(),
                "server.jar",
            )
        }
        "Paper" => {
            let builds = metadata(
                &client,
                &format!("https://fill.papermc.io/v3/projects/paper/versions/{version}/builds"),
            )
            .await?;
            let latest = builds
                .as_array()
                .and_then(|a| {
                    a.iter()
                        .filter(|b| b["channel"] == "STABLE")
                        .max_by_key(|b| b["id"].as_u64())
                })
                .ok_or("此版本未找到稳定 Paper 构建")?;
            let file = &latest["downloads"]["server:default"];
            (
                str_at(file, "url")?.to_owned(),
                str_at(&file["checksums"], "sha256")?.to_owned(),
                file["size"].as_u64(),
                "paper.jar",
            )
        }
        _ => return Err("未知服务端核心".into()),
    };
    let size = size.ok_or("来源缺少文件大小")?;
    let tmp =
        tempfile::tempdir_in(root.parent().ok_or("目标需要父目录")?).map_err(|e| e.to_string())?;
    let download_dir = tempfile::tempdir_in(root.parent().unwrap()).map_err(|e| e.to_string())?;
    let cached = download_dir.path().join(jar);
    let checksum = FileHash::new(if kind == "Paper" { "sha256" } else { "sha1" }, digest)
        .map_err(|e| e.to_string())?;
    let mut sources = vec![url.clone()];
    if url.starts_with("https://piston-data.mojang.com/") {
        sources.push(url.replacen("piston-data.mojang.com", "launcher.mojang.com", 1))
    }
    let spec = DownloadSpec::with_checksum(sources, checksum, Some(size));
    let dl = DownloadManager::new(DownloadConfig {
        user_agent: "YLMCL-server-suite/0.1 (https://github.com/Swild1029/YLMCL)".into(),
        ..Default::default()
    })
    .map_err(|e| e.to_string())?;
    dl.download_bounded(&spec, &cached, Default::default(), size)
        .await
        .map_err(|e| format!("下载 {kind} {version} 失败：{e}"))?;
    fs::rename(cached, tmp.path().join(jar)).map_err(|e| e.to_string())?;
    if accept_eula {
        fs::write(tmp.path().join("eula.txt"), "eula=true\n").map_err(|e| e.to_string())?;
    }
    fs::rename(tmp.path(), root).map_err(|e| e.to_string())?;
    Ok(json!({"root":root,"kind":kind,"version":version,"jar":jar}))
}
