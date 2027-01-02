//! Reserve, publish, recover and withdraw only the instance owned by this job.
use super::{
    error, AppService, Arc, CommandError, ControlMode, DownloadKind, DownloadRecipe, Job, Path,
    PathBuf, StartInstallRequest,
};
impl Job {
    pub(crate) fn reserve_scope(
        &self,
        coordination: &crate::runtime::SharedCoordination,
        scope: crate::runtime::SessionScope,
    ) -> Result<(), CommandError> {
        let mut reservation = self.scope_guard.lock().unwrap();
        if let Some(guard) = reservation.as_ref() {
            return if guard.owns(&scope) {
                Ok(())
            } else {
                Err(CommandError::invalid_argument("任务目标目录已改变。"))
            };
        }
        let guard = crate::runtime::GameWriteGuard::acquire(
            coordination,
            scope,
            crate::runtime::BusyOwner::Install(self.id.clone()),
        )?;
        *reservation = Some(guard);
        Ok(())
    }
    pub(crate) fn data_pack_world(&self) -> Option<crate::DataPackWorld> {
        self.task_record
            .lock()
            .unwrap()
            .as_ref()?
            .data_pack_world
            .as_deref()
            .cloned()
    }

    pub(crate) fn installing_pack(&self) -> bool {
        self.task_record.lock().unwrap().as_ref().is_some_and(|r| {
            matches!(
                r.recipe,
                DownloadRecipe::ImportPack(_) | DownloadRecipe::OnlinePack(_)
            )
        })
    }
    pub(crate) fn pinned_cache(&self) -> Option<Option<PathBuf>> {
        self.task_record
            .lock()
            .unwrap()
            .as_ref()
            .map(|record| record.cache.clone())
    }
    pub(crate) fn bind_install(
        &self,
        request: StartInstallRequest,
        title: &str,
    ) -> Result<(), CommandError> {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            if matches!(&record.recipe, DownloadRecipe::Install(previous) if previous == &request)
                && record.facts.title == title
                && record.cache == request.cache
            {
                return Ok(());
            }
            record.cache = request.cache.clone();
            record.facts.instance_id = request.instance_id().map(str::to_owned);
            if DownloadKind::from_wire(&record.facts.kind) == DownloadKind::Install {
                record.facts.title = title.into();
            }
            record.recipe = DownloadRecipe::Install(request);
        }
        self.save_record()
    }
    pub(crate) fn owned_instance(&self) -> Option<String> {
        self.task_record
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|record| record.owned_instance.clone())
    }
    pub(crate) fn pack_root(
        &self,
        data: &Path,
    ) -> Result<crate::storage_center::Location, CommandError> {
        let (binding, legacy) = self
            .task_record
            .lock()
            .unwrap()
            .as_ref()
            .map(|r| (r.pack_root.clone(), r.owned_instance.clone()))
            .unwrap_or_default();
        if let Some(binding) = binding {
            binding.pack_root(data)?;
            return Ok(binding);
        }
        let binding = crate::storage_center::bind_pack_root(data, legacy.as_deref())?;
        if let Some(r) = self.task_record.lock().unwrap().as_mut() {
            r.pack_root = Some(binding.clone());
        }
        self.save_record()?;
        Ok(binding)
    }
    pub(crate) fn check_prepared_target(
        &self,
        data: &Path,
        instance: &crate::instances::LoadedInstance,
    ) -> Result<(), CommandError> {
        let record = self.task_record.lock().unwrap();
        let Some(record) = record.as_ref() else {
            return Ok(());
        };
        record.check_prepared_target(data, instance)
    }
    pub(crate) fn remember_instance(&self, id: &str) -> Result<(), CommandError> {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            record.owned_instance = Some(id.into());
            record.facts.instance_id = Some(id.into());
        }
        self.save_record()
    }
    pub(crate) fn forget_instance(&self, removed: Option<&str>) {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            // A published instance is no longer ours to clean up, but it is
            // still a valid destination for the task's "view instance" link.
            if removed.is_some() && record.facts.instance_id.as_deref() == removed {
                record.facts.instance_id = None;
            }
            record.release_instance();
        }
        self.persist();
    }

    pub(super) async fn resume_prepared_pack(
        &self,
        service: &AppService,
    ) -> Result<Option<ylmcl_contract::ImportModpackResponse>, CommandError> {
        let Some(id) = self.owned_instance() else {
            return Ok(None);
        };
        let data = service.require_data_dir()?;
        let root = self.pack_root(data)?;
        let Some(instance) = crate::instances::pack_candidate::load(data, &id, &root)? else {
            return Ok(None);
        };
        if !crate::instances::pack_candidate::owns(&instance, &self.id) {
            // Legacy jobs still verify their original binding in import.
            return Ok(None);
        }
        let scope = crate::runtime::SessionScope::for_instance(&instance);
        self.reserve_scope(&service.coordination, scope)?;
        let instance = crate::instances::pack_candidate::recover(instance, &self.id, &root).await?;
        Ok(
            crate::instances::pack_candidate::completed_counts(&instance)?.map(
                |(files, overrides)| crate::modpack::pack_response(&instance, files, overrides),
            ),
        )
    }
    pub(crate) fn preserve_for_exit(&self) -> bool {
        self.control_mode() == ControlMode::StoppingForShutdown
            && self.task_record.lock().unwrap().as_ref().is_some()
    }
    pub(crate) fn is_new_install(&self) -> bool {
        self.task_record
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|r| r.creation.is_some() || r.prepared_withdrawal.is_some())
    }
    pub(crate) fn note_prepared(&self, item: &crate::instances::LoadedInstance) {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            if DownloadKind::from_wire(&record.facts.kind) == DownloadKind::Pack {
                record.prepared_withdrawal = crate::modpack::PreparedWithdrawal::capture(item);
            }
        }
    }
    pub(crate) fn note_creation(&self, creation: Option<crate::install_request::Creation>) {
        if let Some(record) = self.task_record.lock().unwrap().as_mut() {
            record.creation = creation;
        }
        self.persist();
    }
    pub(crate) fn cleanup_owned_instance(
        &self,
        config: &crate::AppConfig,
        coordination: &crate::runtime::SharedCoordination,
    ) -> Result<(), CommandError> {
        if self.control_mode() == ControlMode::StoppingByUser {
            self.installer_files
                .lock()
                .unwrap()
                .discard()
                .map_err(|e| error(format!("未能清理安装器文件：{e}")))?;
            let creation = self
                .task_record
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|r| r.creation.clone());
            if let (Some(data), Some(proof)) = (config.data_dir.as_deref(), creation) {
                if proof.discard(data, self, coordination)? {
                    self.forget_instance(Some(&proof.id));
                }
                return Ok(());
            }
        }
        let Some(id) = self.owned_instance() else {
            return Ok(());
        };
        let Some(data_dir) = config.data_dir.as_deref() else {
            return Ok(());
        };
        let root = self.pack_root(data_dir)?;
        if let Some(instance) = crate::instances::pack_candidate::load(data_dir, &id, &root)? {
            if !crate::instances::pack_candidate::owns(&instance, &self.id) {
                self.forget_instance(None);
                return Ok(());
            }
            // Published (including legacy visible) instances may already have
            // player files. Only the task's private candidate is disposable.
            let scope = crate::runtime::SessionScope::for_instance(&instance);
            self.reserve_scope(coordination, scope)?;
            let live = crate::instances::pack_candidate::load(data_dir, &id, &root)?
                .ok_or_else(|| error("候选实例在核对期间消失"))?;
            if crate::instances::pack_candidate::visible(&live)? {
                let proof = self
                    .task_record
                    .lock()
                    .unwrap()
                    .as_ref()
                    .and_then(|r| r.prepared_withdrawal.clone());
                if self.control_mode() == ControlMode::StoppingByUser
                    && crate::instances::pack_candidate::owns(&live, &self.id)
                {
                    if let Some(proof) = proof {
                        if proof.withdraw(&live)? {
                            let lock = crate::runtime::SessionScope::for_instance(&live).lock_path;
                            drop(self.scope_guard.lock().unwrap().take());
                            crate::instances::finish_managed_version_delete(&lock, &live.dir)?;
                            self.forget_instance(Some(&id));
                            return Ok(());
                        }
                    }
                }
                self.forget_instance(None);
                return Ok(());
            }
            if !crate::instances::pack_candidate::owns(&live, &self.id) {
                return Err(error("候选实例的所有者发生变化，未删除。"));
            }
            if !crate::instances::pack_candidate::is_preparing(&live) {
                // A committed transaction can be interrupted while
                // removing its journal. Settle it before deleting anything.
                return Err(error("候选实例还有未结算的发布记录；请先重试任务以恢复。"));
            }
            let guard = self
                .scope_guard
                .lock()
                .unwrap()
                .take()
                .expect("scope reserved");
            crate::modpack::remove_import_under_guard(&live, guard)?;
        }
        self.forget_instance(Some(&id));
        Ok(())
    }
    pub(crate) fn attach_prepared(
        &self,
        response: &ylmcl_contract::ImportModpackResponse,
        data: &Path,
    ) -> Result<StartInstallRequest, CommandError> {
        let mut request = StartInstallRequest::for_instance(&response.instance.id);
        {
            let mut record = self.task_record.lock().unwrap();
            let record = record.as_mut().unwrap();
            request.cache = Some(record.cache.clone().unwrap_or_else(|| data.join("cache")));
            request.installer_java = match &record.recipe {
                DownloadRecipe::ImportPack(pack) => pack.installer_java.clone(),
                DownloadRecipe::OnlinePack(pack) => pack.installer_java.clone(),
                _ => None,
            };
            record.recipe = DownloadRecipe::Install(request.clone());
            record.facts.instance_id = Some(response.instance.id.clone());
            record.prepared_result = Some(
                serde_json::to_value(ylmcl_contract::PackDownloadResult {
                    task_id: self.id.clone(),
                    imported: response.clone(),
                })
                .map(Arc::new)
                .map_err(|e| error(e.to_string()))?,
            );
        }
        self.save_record()?;
        Ok(request)
    }
}
