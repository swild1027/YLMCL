//! Catalog-selected releases enter the same atomic pack import/installation job as local files.
use reqwest::Url;
use serde_json::Value;
use std::path::Path;
use ylmcl_contract::{
    CatalogPackDownloadRequest, CatalogPackRelease, CommandError, ErrorCode, ImportModpackRequest,
    ImportModpackResponse,
};
use ylmcl_download::DownloadOptions;

use crate::{
    catalog_provider::{endpoint, ftb_manifest, get, get_bytes, identifier, is_gtnh_archive},
    job::Job,
    AppService,
};

const GTNH: &str = "https://downloads.gtnewhorizons.com/Multi_mc_downloads/";
const FTB: &str = "https://api.feed-the-beast.com/v1/modpacks/public/";
const TECHNIC: &str = "https://api.technicpack.net/";
const SOLDER: &str = "https://solder.technicpack.net/api/";
const ATL: &str = "https://download.nodecdn.net/containers/atl/packs/";
const ARCHIVE_LIMIT: u64 = 2 * 1024 * 1024 * 1024;

pub(crate) fn validate(release: &CatalogPackRelease) -> Result<(), CommandError> {
    match release {
        CatalogPackRelease::Gtnh { version, java } => {
            let url = gtnh_url(version, java);
            if identifier(version) && is_gtnh_archive(&url) {
                return Ok(());
            }
        }
        CatalogPackRelease::Ftb { project, release } if *project != 0 && *release != 0 => {
            return Ok(())
        }
        CatalogPackRelease::Technic { slug, build } if identifier(slug) && identifier(build) => {
            return Ok(())
        }
        CatalogPackRelease::AtLauncher { slug, version }
            if identifier(slug) && identifier(version) =>
        {
            return Ok(())
        }
        _ => {}
    }
    Err(CommandError::invalid_argument("提供方发行版标识无效。"))
}

pub(crate) fn source_page(release: &CatalogPackRelease) -> Option<String> {
    validate(release).ok()?;
    Some(match release {
        CatalogPackRelease::Gtnh { .. } => "https://www.gtnewhorizons.com/version-history/".into(),
        CatalogPackRelease::Ftb { project, release } => endpoint(
            FTB,
            &["modpack", &project.to_string(), &release.to_string()],
        )
        .into(),
        CatalogPackRelease::Technic { slug, build } => {
            endpoint(SOLDER, &["modpack", slug, build]).into()
        }
        CatalogPackRelease::AtLauncher { slug, version } => {
            endpoint(ATL, &[slug, "versions", version, "Configs.json"]).into()
        }
    })
}

fn gtnh_url(version: &str, java: &str) -> Url {
    endpoint(
        GTNH,
        &[&format!("GT_New_Horizons_{version}_Java_{java}.zip")],
    )
}

fn unavailable(error: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::LinkRequiresAction, error)
}

fn failed(error: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, error.to_string())
}

pub(crate) async fn technic_official(slug: &str) -> Result<Value, CommandError> {
    if !identifier(slug) {
        return Err(CommandError::invalid_argument("无效的 Technic 项目标识。"));
    }
    let mut url = endpoint(TECHNIC, &["modpack", slug]);
    url.query_pairs_mut().append_pair("build", "999");
    let v = get(url).await?;
    if v.get("name").and_then(Value::as_str) != Some(slug)
        || v.get("solder").and_then(Value::as_str) != Some(SOLDER)
    {
        return Err(unavailable(
            "此 Technic 项目不通过 Technic 官方 Solder 提供发行版，未开放安装。",
        ));
    }
    Ok(v)
}

pub(crate) async fn technic_builds(slug: &str) -> Result<Vec<String>, CommandError> {
    technic_official(slug).await?;
    let v = get(endpoint(SOLDER, &["modpack", slug])).await?;
    let mut builds = Vec::new();
    if let Some(first) = v
        .get("recommended")
        .and_then(Value::as_str)
        .filter(|v| identifier(v))
    {
        builds.push(first.to_owned());
    }
    for item in v
        .get("builds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(40)
    {
        if let Some(id) = item.as_str().filter(|id| identifier(id)) {
            if !builds.iter().any(|b| b == id) {
                builds.push(id.into());
            }
        }
    }
    if builds.is_empty() {
        return Err(unavailable("官方 Solder 没有公布可安装的版本。"));
    }
    Ok(builds)
}

fn trusted_manifest_url(raw: &str, release: &CatalogPackRelease) -> bool {
    let Ok(url) = Url::parse(raw.trim().replace("&amp;", "&").as_str()) else {
        return false;
    };
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    match release {
        CatalogPackRelease::Technic { .. } => matches!(
            host,
            "mirror-mods.technicpack.net" | "solder.technicpack.net" | "cdn.technicpack.net"
        ),
        CatalogPackRelease::Ftb { .. } | CatalogPackRelease::AtLauncher { .. } => {
            host.ends_with(".forgecdn.net")
                || host.ends_with(".feed-the-beast.com")
                || matches!(
                    host,
                    "download.nodecdn.net"
                        | "cdn.modrinth.com"
                        | "github.com"
                        | "raw.githubusercontent.com"
                        | "cdn.modpacks.ch"
                        | "files.modpacks.ch"
                )
        }
        _ => false,
    }
}

fn validate_manifest(bytes: &[u8], release: &CatalogPackRelease) -> Result<(), CommandError> {
    let doc: Value = serde_json::from_slice(bytes).map_err(failed)?;
    let (key, only_client) = match release {
        CatalogPackRelease::Ftb { .. } => ("files", true),
        CatalogPackRelease::AtLauncher { version, .. } => {
            if doc.get("version").and_then(Value::as_str) != Some(version) {
                return Err(unavailable("ATLauncher 返回的清单版本与所选版本不同。"));
            }
            ("mods", true)
        }
        CatalogPackRelease::Technic { .. } => ("mods", false),
        _ => return Err(CommandError::invalid_argument("预期收到整合包清单。")),
    };
    let entries = doc
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| unavailable("此发行版缺少可安装的文件清单。"))?;
    if entries.is_empty() {
        return Err(unavailable("此发行版没有可安装的文件。"));
    }
    for file in entries {
        if only_client
            && (file.get("serveronly").and_then(Value::as_bool) == Some(true)
                || file.get("client").and_then(Value::as_bool) == Some(false))
        {
            continue;
        }
        let raw = file.get("url").and_then(Value::as_str).unwrap_or_default();
        let relative_atl = match release {
            CatalogPackRelease::AtLauncher { slug, .. } => {
                file.get("download").and_then(Value::as_str) == Some("server")
                    && raw.starts_with(&format!("packs/{slug}/files/"))
                    && !raw.contains(['\\', '?', '#', '%'])
                    && raw
                        .split('/')
                        .all(|p| !p.is_empty() && !matches!(p, "." | ".."))
            }
            _ => false,
        };
        let mirrors = file
            .get("mirrors")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        if !(relative_atl || trusted_manifest_url(raw, release))
            || mirrors.clone().any(|v| {
                v.as_str()
                    .is_none_or(|url| !trusted_manifest_url(url, release))
            })
        {
            let name = file
                .get("name")
                .or_else(|| file.get("file"))
                .and_then(Value::as_str)
                .unwrap_or("未知文件");
            return Err(unavailable(format!(
                "发行版中的 {name} 不提供来自受支持 HTTPS 来源的客户端文件。"
            )));
        }
    }
    Ok(())
}

async fn manifest(release: &CatalogPackRelease) -> Result<Vec<u8>, CommandError> {
    let body = match release {
        CatalogPackRelease::Ftb { project, release } => {
            ftb_manifest(&endpoint(
                FTB,
                &["modpack", &project.to_string(), &release.to_string()],
            ))
            .await?
            .ok_or_else(|| unavailable("FTB 没有返回版本清单。"))?
            .0
        }
        CatalogPackRelease::Technic { slug, build } => {
            technic_official(slug).await?;
            get_bytes(endpoint(SOLDER, &["modpack", slug, build])).await?
        }
        CatalogPackRelease::AtLauncher { slug, version } => {
            get_bytes(endpoint(ATL, &[slug, "versions", version, "Configs.json"])).await?
        }
        _ => return Err(CommandError::invalid_argument("这不是清单发行版。")),
    };
    validate_manifest(&body, release)?;
    Ok(body)
}

async fn archive(
    service: &AppService,
    job: &Job,
    url: &Url,
    path: &Path,
) -> Result<(), CommandError> {
    job.set_phase("gtnh_archive");
    let manager = service.file_downloader(Some(job))?;
    let (sender, mut progress) = ylmcl_download::download_progress_channel();
    let options = DownloadOptions {
        max_bytes: Some(ARCHIVE_LIMIT),
        require_file_response: true,
        cancel: Some(job.cancel.clone()),
        progress_observer: Some(sender),
        ..Default::default()
    };
    let transfer = manager.download_link(url.as_str(), None, None, path, options);
    let report = {
        tokio::pin!(transfer);
        loop {
            tokio::select! {
                biased;
                result = &mut transfer => break result.map_err(failed)?,
                Some(update) = progress.recv() => job.byte_progress("gtnh_archive",update.downloaded, update.total),
            }
        }
    };
    let bytes = tokio::fs::metadata(path).await.map_err(failed)?.len();
    job.checkpoint().await?;
    job.byte_progress("gtnh_archive", bytes, Some(bytes));
    job.finish_stage("gtnh_archive");
    if let Some(cache) = service.configured_file_cache(Some(job))? {
        job.set_phase("indexing_archive");
        manager
            .admit_local_fingerprint(
                &cache,
                path,
                &report.sha1,
                bytes,
                &job.cancel,
                service.config.cache_lock_timeout,
            )
            .await
            .map_err(failed)?;
        job.finish_stage("indexing_archive");
    }
    Ok(())
}

fn catalog_scratch(data: &std::path::Path) -> Result<tempfile::TempDir, CommandError> {
    let transport = crate::storage_center::active(data, crate::storage_center::Area::Transport)?;
    std::fs::create_dir_all(&transport).map_err(failed)?;
    // Kept alive through import and cleanup. No file chooser or unowned destination.
    tempfile::Builder::new()
        .prefix(".catalog-pack-")
        .tempdir_in(transport)
        .map_err(failed)
}

#[test]
fn catalog_container_uses_transport_and_does_not_recreate_a_replaced_root() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("profile");
    let svc = AppService::new(crate::AppConfig {
        data_dir: Some(data.clone()),
        ..Default::default()
    })
    .unwrap();
    let base = svc
        .set_future_storage(crate::storage_center::Area::Transport, Some(tmp.path()))
        .unwrap();
    let dir = catalog_scratch(&data).unwrap();
    assert!(dir.path().starts_with(&base));
    std::fs::write(dir.path().join("pack.zip"), b"body").unwrap();
    drop(dir);
    assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
    std::fs::rename(&base, tmp.path().join("old")).unwrap();
    std::fs::create_dir(&base).unwrap();
    assert!(catalog_scratch(&data).is_err());
    assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
}

pub(crate) async fn prepare(
    service: &AppService,
    job: &Job,
    request: CatalogPackDownloadRequest,
) -> Result<ImportModpackResponse, CommandError> {
    validate(&request.release)?;
    let data = service.require_data_dir()?;
    let scratch = catalog_scratch(data)?;
    job.set_phase("resolving_source");
    let path = match &request.release {
        CatalogPackRelease::Gtnh { version, java } => {
            let path = scratch
                .path()
                .join(format!("GT_New_Horizons_{version}_Java_{java}.zip"));
            job.finish_stage("resolving_source");
            archive(service, job, &gtnh_url(version, java), &path).await?;
            path
        }
        release => {
            let path = scratch.path().join("release.json");
            let body = tokio::select! {
                biased;
                _ = job.cancel.wait() => return Err(crate::source::cancellation_error("while reading catalog release")),
                fetched = manifest(release) => fetched?,
            };
            tokio::fs::write(&path, body).await.map_err(failed)?;
            job.finish_stage("resolving_source");
            path
        }
    };
    job.checkpoint().await?;
    crate::modpack::import_local(
        service,
        job,
        data,
        ImportModpackRequest {
            path,
            keep_repair_materials: None,
            update_from: None,
            name: request.name,
            java: None,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use ylmcl_contract::{DownloadRecipe, DownloadTaskState};

    #[tokio::test]
    async fn archive_completion_records_verified_length_without_draining_progress() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = Url::parse(&format!(
            "http://{}/archive",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let source = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(stream.read_u8().await.unwrap());
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: 4\r\nConnection: close\r\n\r\ndata")
                .await
                .unwrap();
        });
        let temp = tempfile::tempdir().unwrap();
        let service = AppService::new(crate::AppConfig {
            data_dir: Some(temp.path().join("data")),
            ..Default::default()
        })
        .unwrap();
        let job = Job::new(
            "tiny-archive".into(),
            temp.path().to_owned(),
            "archive".into(),
        );
        let file = temp.path().join("archive.zip");
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            archive(&service, &job, &url, &file),
        )
        .await
        .unwrap()
        .unwrap();
        source.await.unwrap();
        assert_eq!(tokio::fs::read(&file).await.unwrap(), b"data");
        let stages = job.stages.lock().unwrap();
        let download = stages
            .iter()
            .find(|stage| stage.id == "gtnh_archive")
            .unwrap();
        assert_eq!((download.completed, download.total), (Some(4), Some(4)));
        assert_eq!(download.state, ylmcl_contract::DownloadStageState::Done);
        assert_eq!(job.cache_hits(), 0);
        assert_eq!(job.transferred_network_bytes(), 4);
    }

    #[test]
    fn release_keys_do_not_accept_arbitrary_artifact_addresses() {
        assert!(validate(&CatalogPackRelease::Gtnh {
            version: "2.9.2".into(),
            java: "17-26".into()
        })
        .is_ok());
        assert!(validate(&CatalogPackRelease::Gtnh {
            version: "../outside".into(),
            java: "8".into()
        })
        .is_err());
        assert!(validate(&CatalogPackRelease::AtLauncher {
            slug: "https://elsewhere.invalid".into(),
            version: "1".into()
        })
        .is_err());
        let release = CatalogPackRelease::Technic {
            slug: "tekkit-2".into(),
            build: "1.2.6".into(),
        };
        assert!(!trusted_manifest_url(
            "https://mirror-mods.technicpack.net.attacker.invalid/a.zip",
            &release
        ));
        assert!(!trusted_manifest_url("https://127.0.0.1/a.zip", &release));
        assert!(trusted_manifest_url(
            "https://mirror-mods.technicpack.net/mods/a.zip",
            &release
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "downloads actual public packs to a fresh profile; never executes them"]
    async fn live_catalog_download_and_install() {
        let cases = [
            (
                "technic",
                CatalogPackRelease::Technic {
                    slug: "tekkit-2".into(),
                    build: "1.2.6".into(),
                },
            ),
            (
                "atl",
                CatalogPackRelease::AtLauncher {
                    slug: "SkyFactoryOne".into(),
                    version: "1.0.5".into(),
                },
            ),
            (
                "ftb",
                CatalogPackRelease::Ftb {
                    project: 82,
                    release: 100196,
                },
            ),
            (
                "gtnh",
                CatalogPackRelease::Gtnh {
                    version: "2.9.2".into(),
                    java: "17-26".into(),
                },
            ),
        ];
        let selected =
            std::env::var("YLMCL_CATALOG_LIVE_PACK").expect("choose technic, atl, ftb, or gtnh");
        let (_, release) = cases
            .into_iter()
            .find(|(name, _)| *name == selected)
            .unwrap();
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("isolated-catalog");
        let service = AppService::new(crate::AppConfig {
            data_dir: Some(dir.clone()),
            cache: Some(dir.join("cache")),
            ..Default::default()
        })
        .unwrap();
        if std::env::var_os("YLMCL_CATALOG_OFFICIAL_TEST").is_some() {
            let mut settings = service.launcher_state().unwrap().settings;
            settings.sources.file_downloads = ylmcl_contract::SourcePreference::OfficialOnly;
            service
                .set_launcher_settings(ylmcl_contract::SetLauncherSettingsRequest { settings })
                .unwrap();
        }
        let name = Some(format!("Catalog QA {selected}"));
        let recipe = if let Ok(local_zip) = std::env::var("YLMCL_CATALOG_LIVE_ZIP") {
            assert_eq!(selected, "gtnh");
            DownloadRecipe::ImportPack(ylmcl_contract::LocalPackDownloadRequest {
                pack: ImportModpackRequest {
                    path: local_zip.into(),
                    keep_repair_materials: Some(false),
                    update_from: None,
                    name,
                    java: None,
                },
                installer_java: None,
            })
        } else {
            DownloadRecipe::CatalogPack(CatalogPackDownloadRequest { release, name })
        };
        let task = service.start_download(recipe).unwrap();
        let seconds = std::env::var("YLMCL_CATALOG_LIVE_SECONDS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|s| (30..=1800).contains(s))
            .unwrap_or(180);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
        let mut retried = false;
        let report = loop {
            let s = service.download_status(&task.task_id).unwrap();
            if s.state == DownloadTaskState::Failed
                && !retried
                && s.error.as_ref().is_some_and(|e| {
                    e.message.contains("network timeout") || e.message.contains("timed out")
                })
                && std::time::Instant::now() < deadline
            {
                retried = true;
                eprintln!("{selected}: retrying transient transfer failure");
                service.retry_download(&task.task_id).unwrap();
                continue;
            }
            eprintln!(
                "{selected}: {:?} {} {} bytes",
                s.state, s.phase, s.network_bytes
            );
            if !matches!(
                s.state,
                DownloadTaskState::Running
                    | DownloadTaskState::Paused
                    | DownloadTaskState::Cancelling
            ) {
                break s;
            }
            if std::time::Instant::now() >= deadline {
                service.cancel(&task.task_id).unwrap();
                break service.wait_download(&task.task_id).await.unwrap();
            }
            tokio::time::sleep(std::time::Duration::from_secs(6)).await;
        };
        assert_eq!(
            report.state,
            DownloadTaskState::Succeeded,
            "{selected}: {:?}",
            report.error
        );
        let instance = service
            .instance(
                report
                    .instance_id
                    .as_deref()
                    .expect("terminal installed instance id"),
            )
            .unwrap();
        assert!(instance.installed);
        println!(
            "{selected}: managed installation succeeded ({})",
            instance.id
        );
    }
    #[test]
    #[ignore = "checks a local official Forge installer artifact"]
    fn legacy_profile_uses_the_embedded_universal_from_official_installer() {
        let path = std::env::var_os("YLMCL_LEGACY_FORGE_INSTALLER").unwrap();
        let bytes = std::fs::read(path).unwrap();
        let url = "https://maven.minecraftforge.net/net/minecraftforge/forge/1.10.2-12.18.3.2511/forge-1.10.2-12.18.3.2511-installer.jar";
        let (id, version, jar, sha1) = crate::source::legacy_forge_document(&bytes, url, "1.10.2")
            .unwrap()
            .expect("legacy profile");
        assert_eq!(id, "1.10.2-forge1.10.2-12.18.3.2511");
        assert_eq!(sha1, ylmcl_storage::sha1_hex(&jar));
        assert_eq!(
            version
                .pointer("/libraries/0/downloads/artifact/sha1")
                .unwrap(),
            &Value::String(sha1)
        );
        assert!(crate::source::legacy_forge_document(&bytes, url, "1.12.2").is_err());
    }
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "authentic Forge and Maven metadata; does not install or start Minecraft"]
    async fn legacy_forge_maven_plan_resolves_without_missing_sidecar() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("plan");
        let service = AppService::new(crate::AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap();
        let mut request = ylmcl_contract::StartInstallRequest::new("1.10.2", data.join("game"));
        request.source_mode = Some(ylmcl_contract::SourceMode::Official);
        let (_, _, runs_installer, _, _) = crate::install::quote_plan(
            &service,
            request,
            vec![ylmcl_contract::InstanceComponent {
                id: "forge".into(),
                version: "12.18.3.2511".into(),
                source: None,
            }],
        )
        .await
        .unwrap();
        assert!(!runs_installer);
    }
}
