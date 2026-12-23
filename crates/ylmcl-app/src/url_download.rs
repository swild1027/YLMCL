//! Save a selected link through the same download runtime and task as installs.
use std::path::Path;

use reqwest::Url;
use ylmcl_contract::{
    AcquisitionCategory as Category, CommandError, DownloadRecipe, ErrorCode, UrlDownloadRequest,
    UrlDownloadResult, UrlVerification,
};
use ylmcl_download::{DownloadError, DownloadOptions, DownloadSpec};
use ylmcl_storage::{hash_file, FileHash, HashAlgorithm};

use crate::{catalog_provider, job::Job, resource_source, AppService};

fn action(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::LinkRequiresAction, message)
}

pub(crate) fn validate_request(request: &mut UrlDownloadRequest) -> Result<(), CommandError> {
    let mut url = Url::parse(request.url.as_deref().unwrap_or("").trim())
        .ok()
        .filter(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        })
        .ok_or_else(|| {
            CommandError::invalid_argument("请输入不含内嵌账号的 HTTP 或 HTTPS 地址。")
        })?;
    url.set_fragment(None);
    if is_platform_page(&url) {
        url.set_query(None);
    }
    request.url = Some(url.into());
    if let Some(sha1) = request.sha1.as_mut() {
        let value = sha1.trim();
        if value.len() != 40 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CommandError::invalid_argument(
                "SHA-1 必须是 40 位十六进制字符。",
            ));
        }
        *sha1 = value.to_ascii_lowercase();
    }
    request.directory = std::fs::canonicalize(&request.directory)
        .ok()
        .filter(|path| path.is_dir())
        .ok_or_else(|| CommandError::invalid_argument("请选择一个已有的保存文件夹。"))?;
    Ok(())
}

pub(crate) fn durable_recipe(recipe: &DownloadRecipe) -> DownloadRecipe {
    let mut recipe = recipe.clone();
    if let DownloadRecipe::Url(request) = &mut recipe {
        // A query may contain a signature or session grant. It is passed
        // only to this execution; the persisted recipe requires a fresh URL.
        if request
            .url
            .as_deref()
            .and_then(|url| Url::parse(url).ok())
            .is_some_and(|url| url.query().is_some())
        {
            request.url = None;
        }
    }
    recipe
}

pub(crate) fn retry_has_source(recipe: &DownloadRecipe) -> bool {
    !matches!(recipe, DownloadRecipe::Url(request) if request.url.is_none())
}

pub(crate) fn public_source(recipe: &DownloadRecipe) -> Option<String> {
    match recipe {
        DownloadRecipe::Url(request) => request.url.clone(),
        DownloadRecipe::CatalogPack(request) => {
            crate::catalog_install::source_page(&request.release)
        }
        _ => None,
    }
}

fn is_platform_page(url: &Url) -> bool {
    matches!(
        url.host_str(),
        Some(
            "modrinth.com"
                | "www.modrinth.com"
                | "curseforge.com"
                | "www.curseforge.com"
                | "hangar.papermc.io"
                | "api.feed-the-beast.com"
        )
    )
}

enum Platform<'a> {
    Modrinth {
        slug: &'a str,
        version: &'a str,
    },
    CurseForge {
        category: Category,
        slug: &'a str,
        file_id: &'a str,
    },
}

fn page(url: &Url) -> Result<Option<Platform<'_>>, CommandError> {
    if !is_platform_page(url) {
        return Ok(None);
    }
    let parts: Vec<_> = url.path().trim_matches('/').split('/').collect();
    let ordinary = |segment: &str| {
        !segment.is_empty()
            && segment.len() <= 128
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+'))
            && !matches!(segment, "." | "..")
    };
    let platform = match (url.host_str(), parts.as_slice()) {
        (Some("modrinth.com" | "www.modrinth.com"), [kind, slug, "version", version])
            if matches!(
                *kind,
                "mod" | "modpack" | "resourcepack" | "shader" | "datapack" | "plugin"
            ) && ordinary(slug)
                && ordinary(version) =>
        {
            Some(Platform::Modrinth { slug, version })
        }
        (
            Some("curseforge.com" | "www.curseforge.com"),
            ["minecraft", category, slug, "files" | "download", file_id],
        ) if ordinary(slug) && file_id.parse::<u32>().is_ok() => {
            let category = match *category {
                "mc-mods" => Some(Category::Mod),
                "modpacks" => Some(Category::Modpack),
                "texture-packs" => Some(Category::ResourcePack),
                "shaders" => Some(Category::ShaderPack),
                "data-packs" => Some(Category::DataPack),
                _ => None,
            };
            category.map(|category| Platform::CurseForge {
                category,
                slug,
                file_id,
            })
        }
        _ => None,
    };
    platform.map(Some).ok_or_else(|| {
        action("这个页面没有指定一个可下载的文件。请打开来源，选择具体版本或文件后粘贴地址。")
    })
}

fn resolve_error(error: CommandError) -> CommandError {
    if matches!(
        error.code,
        ErrorCode::InstallFailed | ErrorCode::InvalidArgument
    ) {
        action(error.message)
    } else {
        error
    }
}

pub(crate) fn title(request: &UrlDownloadRequest) -> String {
    request
        .url
        .as_deref()
        .and_then(|source| Url::parse(source).ok())
        .and_then(|source| source.host_str().map(|host| format!("链接下载 · {host}")))
        .unwrap_or_else(|| "链接下载".into())
}

fn transfer_error(error: DownloadError) -> CommandError {
    // The original link may contain a one-use signature. Even when a
    // transport's diagnostics mention a URL, don't store it in task history.
    match error {
        DownloadError::NotDownloadable { .. } => {
            action("来源返回网页或没有返回完整文件。请在浏览器打开来源，或使用已下载的本地文件。")
        }
        DownloadError::Status {
            status: 401 | 403, ..
        } => action(
            "来源需要登录、授权，或链接已经过期。请打开来源获取新地址，或使用已下载的本地文件。",
        ),
        DownloadError::Status { status, .. } => CommandError::new(
            ErrorCode::NetworkFailed,
            format!("来源返回 HTTP {status}。"),
        ),
        DownloadError::Cancelled { .. } => crate::source::cancellation_error("链接下载已取消"),
        DownloadError::Storage(error) => crate::download_problem::storage(
            CommandError::new(ErrorCode::InstallFailed, error.to_string()),
            &error,
        ),
        error if error.is_cooling() => {
            CommandError::new(ErrorCode::SourceCooling, "下载来源正在退避，请稍后重试。")
        }
        _ => CommandError::new(
            ErrorCode::NetworkFailed,
            "无法完成文件下载，请检查连接或重新获取地址。",
        ),
    }
}

fn output_name(suggested: Option<&str>) -> String {
    suggested
        .and_then(|name| resource_source::safe_file_name(name).ok())
        .filter(|name| name.encode_utf16().count() <= 240)
        .unwrap_or_else(|| "download.bin".into())
}

impl AppService {
    pub(crate) async fn save_download_link(
        &self,
        job: &Job,
        request: UrlDownloadRequest,
    ) -> Result<UrlDownloadResult, CommandError> {
        let url = Url::parse(request.url.as_deref().unwrap_or(""))
            .map_err(|_| action("请重新粘贴下载地址。"))?;
        job.set_phase("resolving_source");
        let hangar = if url.host_str() == Some("hangar.papermc.io") {
            Some(
                catalog_provider::resolve_hangar(&url)
                    .await
                    .map_err(resolve_error)?,
            )
        } else {
            None
        };
        let ftb = tokio::select! {
            biased;
            _ = job.cancel.wait() => return Err(crate::source::cancellation_error("while reading FTB version manifest")),
            result = catalog_provider::ftb_manifest(&url) => result.map_err(resolve_error)?,
        };
        let gtnh = catalog_provider::is_gtnh_archive(&url);
        let file = match if hangar.is_some() || ftb.is_some() {
            None
        } else {
            page(&url)?
        } {
            Some(Platform::Modrinth { slug, version }) => Some(
                resource_source::resolve_link_version(&self.client, &self.config, slug, version)
                    .await
                    .map_err(resolve_error)?,
            ),
            Some(Platform::CurseForge {
                category,
                slug,
                file_id,
            }) => {
                let api = self.curseforge().map_err(|e| action(e.message))?;
                Some(
                    api.resolve_link_file(category, slug, file_id)
                        .await
                        .map_err(resolve_error)?,
                )
            }
            None => None,
        };
        job.checkpoint().await?;
        job.finish_stage("resolving_source");

        // Keep uncommitted bytes off the public path, on the same filesystem
        // as the selected directory. The scratch guard removes failures and
        // cancellations only after the single transfer future returns.
        let scratch = tempfile::Builder::new()
            .prefix(".ylmcl-link-")
            .tempdir_in(&request.directory)
            .map_err(|e| file_error(&request.directory, e))?;
        let staging = scratch.path().join("payload");
        let manager = self.file_downloader(Some(job))?;
        let (sender, mut progress) = ylmcl_download::download_progress_channel();
        let options = DownloadOptions {
            require_file_response: true,
            cancel: Some(job.cancel.clone()),
            progress_observer: Some(sender),
            ..Default::default()
        };
        let transfer = async {
            if let Some((bytes, name)) = ftb {
                let sha1 = ylmcl_storage::sha1_hex(&bytes);
                if request
                    .sha1
                    .as_ref()
                    .is_some_and(|expected| *expected != sha1)
                {
                    return Err(CommandError::invalid_argument(
                        "手工提供的 SHA-1 与 FTB 版本清单不一致。",
                    ));
                }
                let size = bytes.len() as u64;
                tokio::fs::write(&staging, bytes)
                    .await
                    .map_err(|e| file_error(&staging, e))?;
                if let Some(cache) = self.configured_file_cache(Some(job))? {
                    manager
                        .admit_local_fingerprint(
                            &cache,
                            &staging,
                            &sha1,
                            size,
                            &job.cancel,
                            self.config.cache_lock_timeout,
                        )
                        .await
                        .map_err(transfer_error)?;
                }
                let verified = if request.sha1.is_some() {
                    UrlVerification::ProvidedChecksum
                } else {
                    UrlVerification::LocalFingerprint
                };
                Ok((sha1, Some(name), verified))
            } else if let Some(file) = hangar {
                let spec = DownloadSpec::with_checksum(
                    [file.url.to_string()],
                    FileHash {
                        algorithm: HashAlgorithm::Sha256,
                        value: file.sha256,
                    },
                    Some(file.size),
                );
                if let Some(cache) = self.configured_file_cache(Some(job))? {
                    manager
                        .copy_cached(
                            &cache,
                            &spec,
                            &staging,
                            options,
                            self.config.cache_lock_timeout,
                            self.config.keep_resumable_parts,
                        )
                        .await
                        .map_err(transfer_error)?;
                } else {
                    manager
                        .download(&spec, &staging, options)
                        .await
                        .map_err(transfer_error)?;
                }
                let sha1 = hash_file(&staging, HashAlgorithm::Sha1)
                    .await
                    .map_err(|error| {
                        CommandError::new(ErrorCode::InstallFailed, error.to_string())
                    })?
                    .sha1;
                if request
                    .sha1
                    .as_ref()
                    .is_some_and(|expected| *expected != sha1)
                {
                    return Err(CommandError::invalid_argument(
                        "手工提供的 SHA-1 与 Hangar 已校验文件不一致。",
                    ));
                }
                Ok((sha1, Some(file.name), UrlVerification::SourceChecksum))
            } else if let Some(file) = file {
                if request.sha1.as_ref().is_some_and(|sha1| *sha1 != file.sha1) {
                    return Err(CommandError::invalid_argument(
                        "指定的 SHA-1 与平台清单不一致。",
                    ));
                }
                let spec = DownloadSpec::with_checksum(
                    [file.url],
                    FileHash::sha1(&file.sha1),
                    (file.size > 0).then_some(file.size),
                );
                if let Some(cache) = self.configured_file_cache(Some(job))? {
                    manager
                        .copy_cached(
                            &cache,
                            &spec,
                            &staging,
                            options,
                            self.config.cache_lock_timeout,
                            self.config.keep_resumable_parts,
                        )
                        .await
                        .map_err(transfer_error)?;
                } else {
                    manager
                        .download(&spec, &staging, options)
                        .await
                        .map_err(transfer_error)?;
                }
                Ok((
                    file.sha1,
                    Some(file.file_name),
                    UrlVerification::SourceChecksum,
                ))
            } else {
                let checksum = request.sha1.as_ref().map(FileHash::sha1);
                let verification = if checksum.is_some() {
                    UrlVerification::ProvidedChecksum
                } else {
                    UrlVerification::LocalFingerprint
                };
                let report = manager
                    .download_link(url.as_str(), checksum, None, &staging, options)
                    .await
                    .map_err(transfer_error)?;
                if let Some(cache) = if gtnh {
                    self.configured_file_cache(Some(job))?
                } else {
                    None
                } {
                    let size = tokio::fs::metadata(&staging)
                        .await
                        .map_err(|e| file_error(&staging, e))?
                        .len();
                    manager
                        .admit_local_fingerprint(
                            &cache,
                            &staging,
                            &report.sha1,
                            size,
                            &job.cancel,
                            self.config.cache_lock_timeout,
                        )
                        .await
                        .map_err(transfer_error)?;
                }
                Ok((report.sha1, report.suggested_file_name, verification))
            }
        };
        job.set_phase("downloading");
        let (sha1, name, verification) = {
            tokio::pin!(transfer);
            loop {
                tokio::select! {
                    biased;
                    result = &mut transfer => break result?,
                    Some(update) = progress.recv() => {
                        job.link_progress(update.downloaded, update.total);
                    }
                }
            }
        };
        let bytes = tokio::fs::metadata(&staging)
            .await
            .map_err(|e| file_error(&staging, e))?
            .len();
        job.link_progress(bytes, Some(bytes));
        job.finish_stage("downloading");
        let path = request.directory.join(output_name(name.as_deref()));
        let temp =
            tempfile::TempPath::try_from_path(&staging).map_err(|e| file_error(&staging, e))?;
        job.begin_file_commit().await?;
        let destination = path.clone();
        tokio::task::spawn_blocking(move || {
            ylmcl_storage::atomic::publish_new_path(temp, &destination).map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    CommandError::invalid_argument(
                        "目标文件已存在。请选择其他文件夹，已有文件不会覆盖。",
                    )
                } else {
                    file_error(&destination, e)
                }
            })
        })
        .await
        .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))??;
        job.finish_stage("committing");
        Ok(UrlDownloadResult {
            path,
            bytes,
            sha1,
            verification,
        })
    }
}

fn file_error(path: &Path, error: std::io::Error) -> CommandError {
    crate::download_problem::io_error(
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("无法保存到 {}：{error}", path.display()),
        ),
        &error,
    )
}
