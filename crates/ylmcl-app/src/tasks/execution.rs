//! Admission, pipeline supervision and terminal cleanup. Only Job publishes the final outcome.
use super::{
    completed, error, AppService, Arc, CommandError, DownloadKind, DownloadRecipe,
    DownloadTaskSnapshot, ErrorCode, Job, JobOutcome, PathBuf, StartInstallRequest,
};
fn recipe_title(recipe: &DownloadRecipe) -> String {
    match recipe {
        DownloadRecipe::Install(request) => match &request.target {
            ylmcl_contract::InstallDestination::Instance { .. } => "Minecraft".into(),
            ylmcl_contract::InstallDestination::Directory { version, .. } => {
                format!("Minecraft {version}")
            }
        },
        DownloadRecipe::ImportPack(r) => r.pack.name.clone().unwrap_or_else(|| "本地整合包".into()),
        DownloadRecipe::OnlinePack(r) => r.pack.name.clone().unwrap_or_else(|| "在线整合包".into()),
        DownloadRecipe::CatalogPack(r) => r.name.clone().unwrap_or_else(|| "在线目录整合包".into()),
        DownloadRecipe::PreparePrismCopy(r) => r.name.clone(),
        DownloadRecipe::PreparePack(r) => r.name.clone().unwrap_or_else(|| "本地整合包导入".into()),
        DownloadRecipe::PrepareOnlinePack(r) => {
            r.name.clone().unwrap_or_else(|| "在线整合包导入".into())
        }
        DownloadRecipe::Resource(_) => "资源安装".into(),
        DownloadRecipe::Url(r) => crate::url_download::title(r),
        DownloadRecipe::Java(r) => format!("Java {}", r.release.major),
        DownloadRecipe::JavaAuto { major } => format!("Java {major}"),
        DownloadRecipe::ModUpdate(r) => format!("更新 {}", r.file_name),
    }
}

impl AppService {
    async fn install_download_task(
        &self,
        job: &Arc<Job>,
        request: StartInstallRequest,
    ) -> Result<JobOutcome, CommandError> {
        loop {
            if !job.cancel.ready().await {
                return Err(crate::source::cancellation_error("before installation"));
            }
            match self.start_install_job(request.clone(), Some(Arc::clone(job)), None)? {
                crate::InstallAdmission::Started(_) => return Ok(job.wait().await),
                crate::InstallAdmission::Waiting(previous) => {
                    job.set_phase("waiting_for_install");
                    tokio::select! {
                        _ = job.cancel.wait() => return Err(crate::source::cancellation_error("while waiting to install")),
                        _ = previous.wait() => {}
                    }
                }
            }
        }
    }
    pub fn start_download(
        &self,
        recipe: DownloadRecipe,
    ) -> Result<DownloadTaskSnapshot, CommandError> {
        self.start_bound_download(recipe, None)
    }

    pub fn start_data_pack_download(
        &self,
        request: ylmcl_contract::ResourceInstallRequest,
        reviewed: crate::DataPackWorld,
    ) -> Result<DownloadTaskSnapshot, CommandError> {
        self.start_bound_download(DownloadRecipe::Resource(request), Some(reviewed))
    }

    fn start_bound_download(
        &self,
        mut recipe: DownloadRecipe,
        reviewed: Option<crate::DataPackWorld>,
    ) -> Result<DownloadTaskSnapshot, CommandError> {
        let world = match &recipe {
            DownloadRecipe::Resource(r)
                if matches!(
                    r.target,
                    Some(ylmcl_contract::ResourceInstallTarget::DataPacks { .. })
                ) =>
            {
                r.validate()?;
                Some(crate::DataPackWorld::bind(
                    self,
                    r.target.as_ref().expect("data pack"),
                    reviewed,
                )?)
            }
            _ if reviewed.is_some() => {
                return Err(CommandError::invalid_argument("请选择数据包的目标世界。"))
            }
            _ => None,
        };
        // Bind legacy callers once at submission. Retry must never rebind.
        if let DownloadRecipe::ModUpdate(request) = &mut recipe {
            self.bind_mod_update(request)?;
        }
        // The next process may have another working directory. Freeze the
        // user's local source before the durable intent becomes observable.
        let local = match &mut recipe {
            DownloadRecipe::ImportPack(request) => Some(&mut request.pack.path),
            DownloadRecipe::PreparePack(request) => Some(&mut request.path),
            _ => None,
        };
        if let Some(path) = local {
            *path = std::path::absolute(&*path)
                .map_err(|e| CommandError::invalid_argument(format!("invalid pack path: {e}")))?;
        }
        if let DownloadRecipe::Install(request) = recipe {
            let started = self.start_install(request)?;
            return self.download_status(&started.job_id);
        }
        if let DownloadRecipe::PreparePrismCopy(request) = &recipe {
            crate::modpack::independent::validate(self.require_data_dir()?, request)?;
        }
        if let DownloadRecipe::CatalogPack(request) = &recipe {
            crate::catalog_install::validate(&request.release)?;
        }
        if let DownloadRecipe::Url(request) = &mut recipe {
            crate::url_download::validate_request(request)?;
        }
        let _admission = self.lifecycle.admit()?;
        let title = recipe_title(&recipe);
        let job = Arc::new(Job::new(crate::job::next_id(), PathBuf::new(), title));
        self.tasks.register_bound(
            &job,
            crate::url_download::durable_recipe(&recipe),
            self.config.data_dir.as_deref(),
            self.configured_file_cache(None)?,
            world,
        )?;
        let snapshot = job.task_snapshot();
        self.dispatch_download(job, recipe);
        Ok(snapshot)
    }
    pub fn retry_download(&self, id: &str) -> Result<DownloadTaskSnapshot, CommandError> {
        self.retry_download_attempt(id, None)
    }
    pub fn retry_download_attempt(
        &self,
        id: &str,
        expected: Option<&str>,
    ) -> Result<DownloadTaskSnapshot, CommandError> {
        let _admission = self.lifecycle.admit()?;
        let (job, recipe) = self.tasks.retry(id, expected)?;
        job.cancel.mark_manual_retry();
        let snapshot = job.task_snapshot();
        self.dispatch_download(job, recipe);
        Ok(snapshot)
    }

    fn dispatch_download(&self, job: Arc<Job>, recipe: DownloadRecipe) {
        // One service snapshot, shared with the worker. Keep the supervisor alive
        // across a worker panic so waiters always receive a terminal result.
        let service = Arc::new(self.clone());
        tokio::spawn(async move {
            let kind = recipe.task_kind();
            let worker = Arc::clone(&service);
            let task = Arc::clone(&job);
            let pipeline = tokio::spawn(async move { worker.run_recipe(&task, recipe).await });
            let outcome = match pipeline.await {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(e))
                    if e.code == ErrorCode::Cancelled || job.control_mode().stop_requested() =>
                {
                    JobOutcome::Cancelled
                }
                Ok(Err(e)) => JobOutcome::Failed(e),
                Err(e) => JobOutcome::Failed(error(format!("download task failed: {e}"))),
            };
            service.settle_download(job, kind, outcome).await;
        });
    }

    async fn run_recipe(
        &self,
        job: &Arc<Job>,
        recipe: DownloadRecipe,
    ) -> Result<JobOutcome, CommandError> {
        job.checkpoint().await?;
        let kind = recipe.task_kind();
        let ready = if kind.is_pack() {
            job.resume_prepared_pack(self).await?
        } else {
            None
        };
        let imported = if let Some(imported) = ready {
            imported
        } else {
            match recipe {
                DownloadRecipe::Install(req) => return self.install_download_task(job, req).await,
                DownloadRecipe::ImportPack(req) => {
                    crate::modpack::import_local(self, job, self.require_data_dir()?, req.pack)
                        .await?
                }
                DownloadRecipe::PreparePack(req) => {
                    crate::modpack::import_local(self, job, self.require_data_dir()?, req).await?
                }
                DownloadRecipe::OnlinePack(req) => {
                    self.run_online_pack_import(job, req.pack).await?
                }
                DownloadRecipe::PrepareOnlinePack(req) => {
                    self.run_online_pack_import(job, req).await?
                }
                DownloadRecipe::CatalogPack(req) => {
                    crate::catalog_install::prepare(self, job, req).await?
                }
                DownloadRecipe::PreparePrismCopy(req) => {
                    crate::modpack::independent::import(self, job, req).await?
                }
                DownloadRecipe::Resource(req) => {
                    return completed(self.run_resource_install(job, req).await?)
                }
                DownloadRecipe::Url(req) => {
                    return completed(self.save_download_link(job, req).await?)
                }
                DownloadRecipe::Java(req) => {
                    return completed(self.install_java_task(job, req).await?)
                }
                DownloadRecipe::JavaAuto { major } => {
                    return completed(self.install_auto_java_task(job, major).await?)
                }
                DownloadRecipe::ModUpdate(req) => {
                    return completed(self.run_mod_update(job, req).await?)
                }
            }
        };
        if kind == DownloadKind::PackImport {
            return completed(imported);
        }
        // The retry checkpoint must precede the transition from import to install.
        let request = job.attach_prepared(&imported, self.require_data_dir()?)?;
        job.finish_import_stages();
        self.install_download_task(job, request).await
    }

    async fn settle_download(&self, job: Arc<Job>, kind: DownloadKind, mut outcome: JobOutcome) {
        if !job.is_finished()
            && matches!(outcome, JobOutcome::Cancelled)
            && !job.preserve_for_exit()
        {
            if let Err(error) = job.cleanup_owned_instance(&self.config, &self.coordination) {
                outcome = JobOutcome::Failed(error);
            }
        }
        let completed = matches!(&outcome, JobOutcome::Completed(_));
        if completed && kind == DownloadKind::PackImport {
            if let Some(id) = job.owned_instance() {
                self.auto_after_publication(&job, id).await;
            }
        }
        if completed && job.transferred_network_bytes() > 0 {
            if let Some(Some(cache)) = job.pinned_cache() {
                if ylmcl_download::is_download_cache(&cache) {
                    self.download_runtime.schedule_cache_gc(
                        cache,
                        self.config.cache_gc.clone(),
                        Default::default(),
                    );
                }
            }
        }
        job.finish(outcome);
        if completed {
            self.tasks.release_completed_result(&job);
        }
    }
}
