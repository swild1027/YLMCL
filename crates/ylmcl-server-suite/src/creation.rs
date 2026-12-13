use crate::build_task::Build;
use serde_json::{json, Value};
use std::{fs, path::Path, time::Duration};
use ylmcl_download::DownloadSpec;
use ylmcl_storage::FileHash;
use ylmcl_suite_ipc::creation::Phase;
pub(crate) fn str_at<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v[k].as_str().ok_or_else(|| format!("来源清单缺少 {k}"))
}
pub(crate) async fn metadata(c: &reqwest::Client, url: &str) -> Result<Value, String> {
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
fn vanilla_document(entry: &Value, bytes: &[u8]) -> Result<Value, String> {
    if entry.get("sha1").is_some()
        && !ylmcl_storage::sha1_hex(bytes).eq_ignore_ascii_case(str_at(entry, "sha1")?)
    {
        return Err("原版服务端版本文档与官方清单不符".into());
    }
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

#[test]
fn vanilla_document_checks_declared_digest_before_use() {
    let bytes = br#"{"id":"test"}"#;
    assert!(vanilla_document(&json!({}), bytes).is_ok());
    let entry = json!({"sha1":ylmcl_storage::sha1_hex(bytes)});
    assert!(vanilla_document(&entry, bytes).is_ok());
    assert!(vanilla_document(&entry, b"{}").is_err());
}

pub(crate) fn segment(version: &str) -> Result<(), String> {
    if version.is_empty()
        || version.len() > 64
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
    {
        return Err("无效的 Minecraft 或加载器版本".into());
    }
    if matches!(version, "." | "..") {
        return Err("版本无效".into());
    }
    Ok(())
}

pub(crate) fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .https_only(true)
        .user_agent("YLMCL-server-suite/0.1 (https://github.com/Swild1029/YLMCL)")
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())
}

pub async fn paper_versions() -> Result<Value, String> {
    let value = metadata(&client()?, "https://fill.papermc.io/v3/projects/paper").await?;
    let groups = value["versions"].as_object().ok_or("Paper 版本目录无效")?;
    let mut versions = Vec::new();
    for group in groups.values().filter_map(Value::as_array) {
        versions.extend(group.iter().filter_map(Value::as_str));
    }
    Ok(json!(versions))
}

pub(crate) async fn core(
    build: &Build,
    root: &Path,
    kind: &str,
    version: &str,
) -> Result<&'static str, String> {
    segment(version)?;
    let client = client()?;
    build.phase(Phase::Core).await?;
    let (url, digest, size, jar) =
        build
            .reading(async {
                Ok(match kind {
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
                        let bytes = client
                            .get(str_at(v, "url")?)
                            .send()
                            .await
                            .and_then(|r| r.error_for_status())
                            .map_err(|e| e.to_string())?
                            .bytes()
                            .await
                            .map_err(|e| e.to_string())?;
                        let v = vanilla_document(v, &bytes)?;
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
                })
            })
            .await?;
    let size = size.ok_or("来源缺少文件大小")?;
    let cached = root.join(jar);
    let checksum = FileHash::new(if kind == "Paper" { "sha256" } else { "sha1" }, digest)
        .map_err(|e| e.to_string())?;
    let mut sources = vec![url.clone()];
    if url.starts_with("https://piston-data.mojang.com/") {
        sources.push(url.replacen("piston-data.mojang.com", "launcher.mojang.com", 1))
    }
    let spec = DownloadSpec::with_checksum(sources, checksum, Some(size));
    build
        .file(&spec, &cached, size, true)
        .await
        .map_err(|e| format!("下载 {kind} {version} 失败：{e}"))?;
    Ok(jar)
}

pub async fn create(
    root: &Path,
    kind: &str,
    version: &str,
    accept_eula: bool,
) -> Result<Value, String> {
    if root.exists() || !root.is_absolute() {
        return Err("目标必须是全新的绝对路径".into());
    }
    let tmp =
        tempfile::tempdir_in(root.parent().ok_or("目标需要父目录")?).map_err(|e| e.to_string())?;
    let build = Build::new(None, Default::default())?;
    let jar = core(&build, tmp.path(), kind, version).await?;
    if accept_eula {
        fs::write(tmp.path().join("eula.txt"), "eula=true\n").map_err(|e| e.to_string())?;
    }
    fs::rename(tmp.path(), root).map_err(|e| e.to_string())?;
    Ok(json!({"root":root,"kind":kind,"version":version,"jar":jar}))
}
