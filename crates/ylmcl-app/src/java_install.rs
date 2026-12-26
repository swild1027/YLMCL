//! Managed portable Java acquisition through the existing task/download runtime.
use crate::{
    java::{self, error, Receipt},
    java_probe,
    job::Job,
    AppService,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use ylmcl_contract::{
    CommandError, ErrorCode, JavaCatalogRequest, JavaImageType, JavaInstallRequest, JavaRelease,
    JavaRuntime,
};
use ylmcl_download::{DownloadOptions, DownloadSpec};
use ylmcl_storage::{FileHash, FileLease};

mod routes;

fn validate_major(major: i32) -> Result<(), CommandError> {
    if (1..=100).contains(&major) {
        Ok(())
    } else {
        Err(CommandError::invalid_argument("Java 主版本应为 1–100。"))
    }
}
pub(crate) fn validate_id(id: &str) -> Result<(), CommandError> {
    if id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        Ok(())
    } else {
        Err(CommandError::invalid_argument("无效的 Java 发行标识。"))
    }
}
pub(crate) fn lease_path(data: &Path, id: &str) -> PathBuf {
    java::root(data).join("leases").join(format!("{id}.lease"))
}

impl AppService {
    pub(crate) async fn ensure_java(
        &self,
        major: i32,
        cancel: Option<&ylmcl_download::CancelToken>,
    ) -> Result<JavaRuntime, CommandError> {
        self.ensure_java_for(major, cancel, None).await
    }

    pub(crate) async fn ensure_java_for(
        &self,
        major: i32,
        cancel: Option<&ylmcl_download::CancelToken>,
        attempt: Option<&mut crate::launch_attempt::Attempt>,
    ) -> Result<JavaRuntime, CommandError> {
        let cancellation = async {
            match cancel {
                Some(token) => token.wait().await,
                None => std::future::pending().await,
            }
        };
        tokio::pin!(cancellation);
        validate_major(major)?;
        if cancel.is_some_and(ylmcl_download::CancelToken::is_cancelled) {
            return Err(crate::source::cancellation_error("before downloading Java"));
        }
        let task = self.start_download(ylmcl_contract::DownloadRecipe::JavaAuto { major })?;
        if let Some(attempt) = attempt {
            attempt.java_task(&task.task_id).await;
        }
        tokio::select! {
            biased;
            _ = &mut cancellation => {
                self.control_download(&task.task_id, ylmcl_contract::DownloadAction::Cancel)?;
                let _ = self.download_result::<JavaRuntime>(&task.task_id).await;
                Err(crate::source::cancellation_error("while preparing Java"))
            }
            runtime = self.download_result(&task.task_id) => runtime,
        }
    }

    pub async fn java_catalog(
        &self,
        request: JavaCatalogRequest,
    ) -> Result<Vec<JavaRelease>, CommandError> {
        self.java_catalog_for(request, &ylmcl_download::CancelToken::default())
            .await
    }

    async fn java_catalog_for(
        &self,
        request: JavaCatalogRequest,
        cancel: &ylmcl_download::CancelToken,
    ) -> Result<Vec<JavaRelease>, CommandError> {
        validate_major(request.major)?;
        if !cfg!(all(windows, target_arch = "x86_64")) {
            return Err(CommandError::invalid_argument(
                "自动 Java 下载当前支持 Windows x64；其他平台可添加本机 Java。",
            ));
        }
        let kind = match request.image_type {
            JavaImageType::Jre => "jre",
            JavaImageType::Jdk => "jdk",
        };
        let channel = if request.early_access { "ea" } else { "ga" };
        let url=format!("{}/v3/assets/feature_releases/{}/{channel}?architecture=x64&os=windows&image_type={kind}&jvm_impl=hotspot&vendor=eclipse&page_size=20&page=0&sort_order=DESC",self.config.java_api_url.trim_end_matches('/'),request.major);
        const LIMIT: usize = 8 * 1024 * 1024;
        let manager = self.file_downloader(None)?;
        let bytes = match manager.fetch_bytes(&url, LIMIT, cancel).await {
            Ok(bytes) => bytes,
            Err(ylmcl_download::DownloadError::Status { status: 404, .. }) => return Ok(Vec::new()),
            Err(e) => return Err(download_error(e)),
        };
        crate::java_catalog::parse_releases(
            &bytes,
            request.major,
            request.image_type,
            request.early_access,
        )
    }

    pub(crate) async fn install_java_task(
        &self,
        job: &Arc<Job>,
        request: JavaInstallRequest,
    ) -> Result<JavaRuntime, CommandError> {
        let release = request.release;
        validate_major(release.major)?;
        validate_id(&release.id)?;
        crate::java_catalog::validate_artifact(&release)?;
        let data = self.require_data_dir()?.to_path_buf();
        self.acquire_java(job, release, None, &data).await
    }

    async fn acquire_java(
        &self,
        job: &Arc<Job>,
        release: JavaRelease,
        sources: Option<Vec<String>>,
        data: &Path,
    ) -> Result<JavaRuntime, CommandError> {
        let lock = lease_path(data, &release.id);
        // A cancelled waiter never cancels the owning execution. After its lease
        // is released, the next waiter reuses a complete publication or retries.
        let _lease = loop {
            job.checkpoint().await?;
            if let Some(lease) = FileLease::try_acquire_async(&lock, false)
                .await
                .map_err(error)?
            {
                break lease;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        };
        // The artifact lease proves no other installer owns this staging slot.
        // Reclaim an interrupted attempt before reusing or publishing its JVM.
        let roots = crate::storage_center::roots(data, crate::storage_center::Area::Java)?;
        let home = match roots
            .into_iter()
            .find(|base| base.join("runtimes").join(&release.id).exists())
        {
            Some(existing) => existing,
            None => crate::storage_center::active(data, crate::storage_center::Area::Java)?,
        };
        let staging_root = home.join("staging");
        let scratch_root = staging_root.join(&release.id);
        let download_name = format!("download-{}", release.id);
        let download_root = staging_root.join(&download_name);
        for abandoned in [&scratch_root, &download_root] {
            if abandoned.exists() {
                remove_tomb(&home, abandoned)?;
            }
        }
        let destination = home.join("runtimes").join(&release.id);
        if destination.exists() {
            let dir = destination.clone();
            let id = release.id.clone();
            return tokio::task::spawn_blocking(move || {
                let receipt = java::read_receipt(&dir, &id).map_err(error)?;
                let runtime = java::inspect(dir.join(receipt.executable), id);
                if runtime.available
                    && runtime.major == Some(release.major)
                    && runtime.architecture.as_deref() == Some("x86_64")
                    && (!runtime.early_access || release.release_channel != "release")
                {
                    Ok(runtime)
                } else {
                    Err(error(runtime.diagnostic.unwrap_or_else(|| {
                        "Java 探测结果与所需版本或架构不符，请重新扫描或安装。".into()
                    })))
                }
            })
            .await
            .map_err(error)?;
        }
        let sources = match sources {
            Some(sources) => sources,
            None => {
                routes::temurin_route(&self.file_downloader(None)?, &job.cancel, release.clone())
                    .await
                    .sources
            }
        };
        job.checkpoint().await?;
        tokio::fs::create_dir_all(&staging_root)
            .await
            .map_err(error)?;
        // The artifact lease owns these exact slots. Keep the JVM path no
        // longer than its final path: Windows launchers may still use MAX_PATH.
        let scratch = tempfile::Builder::new()
            .prefix(&release.id)
            .rand_bytes(0)
            .tempdir_in(&staging_root)
            .map_err(error)?;
        let download = tempfile::Builder::new()
            .prefix(&download_name)
            .rand_bytes(0)
            .tempdir_in(&staging_root)
            .map_err(error)?;
        let archive = download.path().join("archive.zip");
        let manager = self.file_downloader(Some(job))?;
        let spec = DownloadSpec::with_checksum(
            sources,
            FileHash::new("sha256", &release.sha256).map_err(error)?,
            Some(release.size),
        );
        let (tx, mut rx) = ylmcl_download::download_progress_channel();
        let options = DownloadOptions {
            require_file_response: true,
            cancel: Some(job.cancel.clone()),
            progress_observer: Some(tx),
            ..Default::default()
        };
        job.set_phase("downloading");
        {
            let download = async {
                if let Some(cache) = self.configured_file_cache(Some(job))? {
                    manager
                        .copy_cached(
                            &cache,
                            &spec,
                            &archive,
                            options,
                            self.config.cache_lock_timeout,
                            self.config.keep_resumable_parts,
                        )
                        .await
                        .map_err(download_error)?;
                } else {
                    manager
                        .download(&spec, &archive, options)
                        .await
                        .map_err(download_error)?;
                }
                Ok::<_, CommandError>(())
            };
            tokio::pin!(download);
            loop {
                tokio::select! {result=&mut download=>{result?;break;},Some(p)=rx.recv()=>job.link_progress(p.downloaded,p.total)}
            }
        }
        job.link_progress(release.size, Some(release.size));
        job.finish_stage("downloading");
        job.set_phase("extracting_java");
        let payload = scratch.path().to_path_buf();
        let target = payload.clone();
        let release_for_probe = release.clone();
        let token = job.cancel.clone();
        let observed = tokio::task::spawn_blocking(move || {
            let mut zip = ylmcl_orchestrator::zip::PackArchive::open(&archive).map_err(error)?;
            let mut budget = 2 * 1024 * 1024 * 1024u64;
            zip.extract_controlled(Path::new(""), &target, &[], &[], &mut budget, &|| {
                if token.ready_blocking() {
                    Ok(())
                } else {
                    Err("Java installation cancelled".into())
                }
            })
            .map_err(error)?;
            let executable = find_executable(&target)?;
            let observation = java_probe::probe(&executable).map_err(error)?;
            if observation.major != release_for_probe.major
                || observation.architecture != "x86_64"
                || (observation.early_access && release_for_probe.release_channel == "release")
            {
                return Err(error("Java 归档实际版本、架构或发行类型与选择不符"));
            }
            let relative = executable
                .strip_prefix(&target)
                .map_err(error)?
                .to_path_buf();
            let receipt = Receipt {
                release: release_for_probe,
                executable: relative.clone(),
            };
            ylmcl_storage::write_atomic_blocking(
                target.join("receipt.json"),
                &serde_json::to_vec(&receipt).map_err(error)?,
            )
            .map_err(error)?;
            Ok::<_, CommandError>((relative, observation))
        })
        .await
        .map_err(error)??;
        job.finish_stage("extracting_java");
        // Last cancellation boundary. Publication itself is indivisible.
        job.begin_file_commit().await?;
        let parent = destination.parent().unwrap();
        tokio::fs::create_dir_all(parent).await.map_err(error)?;
        tokio::fs::rename(&payload, &destination)
            .await
            .map_err(error)?;
        job.finish_stage("committing");
        let (relative, o) = observed;
        Ok(JavaRuntime {
            path: destination.join(relative),
            source: "managed".into(),
            version: Some(o.version),
            major: Some(o.major),
            architecture: Some(o.architecture),
            vendor: o.vendor,
            early_access: o.early_access,
            available: true,
            diagnostic: None,
            managed_id: Some(release.id),
        })
    }

    pub async fn remove_managed_java(&self, id: String) -> Result<(), CommandError> {
        self.remove_managed_java_inner(id, None).await
    }

    pub(crate) async fn remove_managed_java_inner(
        &self,
        id: String,
        confirmation: Option<ylmcl_contract::JavaDeletePreview>,
    ) -> Result<(), CommandError> {
        validate_id(&id)?;
        let data = self.require_data_dir()?.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let _inventory = java::lock(&data)?;
            let _use = FileLease::try_acquire(&lease_path(&data, &id), false)
                .map_err(error)?
                .ok_or_else(|| {
                    CommandError::invalid_argument("该 Java 正在安装或使用，请结束相关操作后重试。")
                })?;
            let mut homes = crate::storage_center::roots(&data, crate::storage_center::Area::Java)?
                .into_iter()
                .filter(|base| {
                    base.join("runtimes").join(&id).exists()
                        || base.join("staging").join(format!("remove-{id}")).exists()
                });
            let home = homes.next().ok_or_else(|| error("未找到该受管 Java"))?;
            if homes.next().is_some() {
                return Err(error("多个位置包含此 Java，未卸载"));
            }
            let tomb = home.join("staging").join(format!("remove-{id}"));
            if confirmation.is_none() && !home.join("runtimes").join(&id).exists() && tomb.exists()
            {
                return remove_tomb(&home, &tomb);
            }
            let managed = java::receipts(&data)?
                .into_iter()
                .find(|r| r.id == id)
                .ok_or_else(|| CommandError::invalid_argument("未找到该受管 Java。"))?;
            let dir = managed.dir;
            let files = crate::instances::removal::Inventory::runtime(&dir, true)?;
            if let Some(preview) = &confirmation {
                let executable = managed
                    .receipt
                    .map(|r| dir.join(r.executable))
                    .unwrap_or_else(|_| dir.clone());
                if crate::java_remove::witness(&dir, &executable, Some(&id), &files)?
                    != preview.confirmation
                {
                    return Err(CommandError::invalid_argument(
                        "Java 安装位置已变化，请重新确认。",
                    ));
                }
            }
            crate::storage_center::protect_removal(&data, &dir)?;
            for instance in crate::instances::list(&data)?
                .instances
                .into_iter()
                .filter(|_| confirmation.is_none())
            {
                if instance.java.as_ref().is_some_and(|java_path| {
                    java::key(&java_path.path).starts_with(java::key(&dir))
                }) {
                    return Err(CommandError::invalid_argument(format!(
                        "实例「{}」仍指定此 Java，请先更换或恢复自动选择。",
                        instance.name
                    )));
                }
            }
            #[cfg(windows)]
            if crate::java_process::runtime_in_use(&dir).map_err(error)? {
                return Err(CommandError::invalid_argument(
                    "该 Java 仍有运行中的进程，请退出游戏或安装器后再卸载。",
                ));
            }
            let owned_root = std::fs::canonicalize(home.join("runtimes")).map_err(error)?;
            let resolved = std::fs::canonicalize(&dir).map_err(error)?;
            if resolved.parent() != Some(owned_root.as_path())
                || resolved.file_name() != Some(std::ffi::OsStr::new(&id))
            {
                return Err(error("受管 Java 目录超出所属范围，拒绝卸载。"));
            }
            // Publication is withdrawn before files are removed. A failed removal
            // stays in staging and cannot masquerade as an installed runtime.
            std::fs::create_dir_all(tomb.parent().unwrap()).map_err(error)?;
            if tomb.exists() {
                remove_tomb(&home, &tomb)?;
            }
            std::fs::rename(&dir, &tomb).map_err(error)?;
            drop(_inventory);
            files.remove(&tomb)?;
            Ok(())
        })
        .await
        .map_err(error)?
    }
}
fn remove_tomb(home: &Path, tomb: &Path) -> Result<(), CommandError> {
    let staging = std::fs::canonicalize(home.join("staging")).map_err(error)?;
    let target = std::fs::canonicalize(tomb).map_err(error)?;
    if target.parent() != Some(staging.as_path())
        || std::fs::symlink_metadata(tomb)
            .map_err(error)?
            .file_type()
            .is_symlink()
    {
        return Err(error("Java 卸载暂存目录超出所属范围。"));
    }
    crate::instances::removal::Inventory::runtime(tomb, true)?.remove(tomb)
}
fn download_error(e: ylmcl_download::DownloadError) -> CommandError {
    use ylmcl_download::DownloadError;
    use ylmcl_storage::StorageError;
    let error = CommandError::new(
        match &e {
            DownloadError::Cancelled { .. } => ErrorCode::Cancelled,
            DownloadError::Storage(
                StorageError::ChecksumMismatch { .. } | StorageError::SizeMismatch { .. },
            ) => ErrorCode::NetworkFailed,
            DownloadError::Storage(_)
            | DownloadError::InvalidConfig { .. }
            | DownloadError::ClientBuild(_) => ErrorCode::InstallFailed,
            _ => ErrorCode::NetworkFailed,
        },
        {
            use std::error::Error;
            let mut detail = e.to_string();
            let mut source = e.source();
            while let Some(cause) = source {
                detail.push_str(": ");
                detail.push_str(&cause.to_string());
                source = cause.source();
            }
            detail
        },
    );
    crate::download_problem::download(error, &e)
}
fn find_executable(root: &Path) -> Result<PathBuf, CommandError> {
    let mut matches = Vec::new();
    if root.join("bin/java.exe").is_file() {
        matches.push(root.join("bin/java.exe"));
    }
    for dir in std::fs::read_dir(root).map_err(error)? {
        let dir = dir.map_err(error)?;
        if dir.file_type().map_err(error)?.is_dir() && dir.path().join("bin/java.exe").is_file() {
            matches.push(dir.path().join("bin/java.exe"));
        }
    }
    if matches.len() == 1 {
        Ok(matches.remove(0))
    } else {
        Err(error("归档必须包含唯一的 Java 运行时"))
    }
}

#[cfg(test)]
#[path = "java_tests.rs"]
mod tests;
