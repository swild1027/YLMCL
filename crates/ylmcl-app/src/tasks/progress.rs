//! Stage evidence and progress units. Reaching the byte total never admits publication.
use super::{Arc, DownloadStage, Job, StageState};
use ylmcl_contract::PackImportUpdate;
use ylmcl_orchestrator::{InstallEvent, InstallState};

impl Job {
    pub(super) fn finish_import_stages(&self) {
        for stage in self.stages.lock().unwrap().iter_mut() {
            if stage.state == StageState::Active {
                stage.state = StageState::Done;
            }
        }
    }

    pub(crate) fn enter_stage(&self, id: &str) {
        let mut stages = self.stages.lock().unwrap();
        if let Some(stage) = stages.iter_mut().find(|stage| stage.id == id) {
            stage.state = StageState::Active;
        } else {
            stages.push(DownloadStage {
                id: id.into(),
                state: StageState::Active,
                completed: None,
                total: None,
                unit: None,
            });
        }
    }
    pub(crate) fn finish_stage(&self, id: &str) {
        if let Some(stage) = self
            .stages
            .lock()
            .unwrap()
            .iter_mut()
            .find(|stage| stage.id == id)
        {
            stage.state = StageState::Done;
            if stage.unit.as_deref() == Some("steps") && stage.total == Some(1) {
                stage.completed = stage.total;
            }
        }
    }
    pub(crate) fn link_progress(&self, completed: u64, total: Option<u64>) {
        self.byte_progress("downloading", completed, total);
    }
    pub(crate) fn byte_progress(&self, id: &str, completed: u64, total: Option<u64>) {
        if let Some(stage) = self
            .stages
            .lock()
            .unwrap()
            .iter_mut()
            .find(|stage| stage.id == id)
        {
            stage.completed = Some(completed);
            stage.total = total;
            stage.unit = Some("bytes".into());
        }
    }

    pub(crate) fn stage_count(&self, id: &str, completed: u64, total: u64, unit: &str) {
        let mut stages = self.stages.lock().unwrap();
        let stage = if let Some(index) = stages.iter().position(|stage| stage.id == id) {
            &mut stages[index]
        } else {
            stages.push(DownloadStage {
                id: id.into(),
                state: StageState::Waiting,
                completed: None,
                total: None,
                unit: None,
            });
            stages.last_mut().unwrap()
        };
        stage.completed = Some(completed);
        stage.total = Some(total);
        stage.unit = Some(unit.into());
        stage.state = if completed == total {
            StageState::Done
        } else {
            StageState::Active
        };
    }
    pub(crate) fn record_loader_cache(&self, update: ylmcl_orchestrator::LoaderCacheProgress) {
        use ylmcl_core::FileRole;
        let id = match update.role {
            FileRole::AssetIndex => "prefetch_index",
            FileRole::AssetObject => "prefetch_assets",
            FileRole::Library => "prefetch_libraries",
            _ => return,
        };
        let mut rows = self.stages.lock().unwrap();
        let at = rows.iter().position(|s| s.id == id).unwrap_or_else(|| {
            rows.push(DownloadStage {
                id: id.into(),
                state: StageState::Active,
                completed: None,
                total: None,
                unit: Some("files".into()),
            });
            rows.len() - 1
        });
        let row = &mut rows[at];
        row.completed = Some(update.available as u64);
        row.total = Some(update.candidates as u64);
        if update.settled {
            if update.available == update.candidates {
                row.state = StageState::Done;
            } else {
                // The inventory owns the remaining candidates, including local
                // donors. Keep the measured subset, never claim they downloaded.
                row.total = None;
                row.state = StageState::Incomplete;
            }
        }
    }

    pub(crate) fn record_stage_event(&self, event: &InstallEvent) {
        match event {
            InstallEvent::Committed {
                transaction_id,
                marker,
            } => {
                if let Some(record) = self.task_record.lock().unwrap().as_mut() {
                    record.facts.result = Some(Arc::new(
                        serde_json::json!({"transaction_id":transaction_id,"marker":marker,"recovered_commit":true}),
                    ));
                }
                self.finish_stage("committing");
            }
            InstallEvent::CachePreparation {
                available,
                total,
                failed,
                settled,
            } => {
                self.stage_count("prefetching", *available as u64, *total as u64, "files");
                if *settled && (*failed > 0 || available != total) {
                    if let Some(stage) = self
                        .stages
                        .lock()
                        .unwrap()
                        .iter_mut()
                        .find(|stage| stage.id == "prefetching")
                    {
                        stage.state = StageState::Incomplete;
                    }
                }
            }
            InstallEvent::StateChanged(state) => {
                let phase = crate::install_events::state_name(*state);
                match state {
                    InstallState::Recovering => {
                        self.finish_stage("preparing");
                        self.finish_stage("preparing_loader");
                        self.finish_stage("installing_loader");
                    }
                    // Sequential planning phases end when their successor starts.
                    // File groups and prefetch remain independently observable.
                    InstallState::Planning => self.finish_stage("recovering"),
                    InstallState::ResolvingSidecars => self.finish_stage("planning"),
                    InstallState::TransactionOpen => self.finish_stage("resolving_sidecars"),
                    InstallState::Downloading => self.finish_stage("transaction_open"),
                    InstallState::HydratingAssets => self.finish_stage("downloading"),
                    InstallState::Staging => {
                        for id in [
                            "planning",
                            "resolving_sidecars",
                            "transaction_open",
                            "downloading",
                            "hydrating_assets",
                            "recovering",
                        ] {
                            self.finish_stage(id);
                        }
                    }
                    InstallState::ExtractingNatives => self.finish_stage("staging"),
                    InstallState::StagingMarker => self.finish_stage("extracting_natives"),
                    InstallState::Committing => self.finish_stage("staging_marker"),
                    InstallState::Succeeded => self.finish_stage("committing"),
                    _ => {}
                }
                if !matches!(
                    state,
                    InstallState::Aborted
                        | InstallState::Aborting
                        | InstallState::Failed
                        | InstallState::Succeeded
                ) {
                    self.enter_stage(phase);
                }
            }
            InstallEvent::FileGroupsPlanned(groups) => {
                for group in groups {
                    self.stage_count(
                        crate::install_events::role_name(group.role),
                        group.reusable as u64,
                        group.total as u64,
                        "files",
                    );
                    if group.reusable < group.total {
                        if let Some(stage) =
                            self.stages.lock().unwrap().iter_mut().find(|stage| {
                                stage.id == crate::install_events::role_name(group.role)
                            })
                        {
                            stage.state = StageState::Waiting;
                        }
                    }
                }
            }
            InstallEvent::FileStarted { role, .. } => {
                self.enter_stage(crate::install_events::role_name(*role))
            }
            InstallEvent::InstallerStep { index, total, .. } => self.stage_count(
                "installing_loader",
                (*index + 1) as u64,
                *total as u64,
                "steps",
            ),
            InstallEvent::RetryStarted { .. } => {
                self.stages
                    .lock()
                    .unwrap()
                    .retain(|stage| stage.state == StageState::Done);
                self.enter_stage("retrying");
            }
            _ => {}
        }
    }
    pub(crate) fn import_update(&self, update: &PackImportUpdate) {
        match update {
            PackImportUpdate::FilesPlanned {
                extract_overrides,
                files,
                components,
            } => {
                self.finish_stage("reading_manifest");
                self.finish_stage("resolving_dependencies");
                let mut stages = self.stages.lock().unwrap();
                for (id, total, unit) in [
                    (
                        "extracting_overrides",
                        usize::from(*extract_overrides),
                        "steps",
                    ),
                    ("processing_files", *files, "files"),
                    ("downloading_components", *components, "components"),
                    (
                        "extracting_components",
                        usize::from(*components > 0),
                        "steps",
                    ),
                ] {
                    if total > 0 {
                        stages.push(DownloadStage {
                            id: id.into(),
                            state: StageState::Waiting,
                            completed: Some(0),
                            total: Some(total as u64),
                            unit: Some(unit.into()),
                        });
                    }
                }
            }
            PackImportUpdate::DownloadingArchive {
                downloaded, total, ..
            } => {
                self.finish_stage("resolving_source");
                self.set_phase("downloading_archive");
                // A transport count is not proof that the archive has been accepted.
                self.byte_progress("downloading_archive", *downloaded, *total);
            }
            PackImportUpdate::ProcessingFiles { completed, total } => {
                self.set_phase("processing_files");
                self.stage_count(
                    "processing_files",
                    *completed as u64,
                    *total as u64,
                    "files",
                );
            }
            PackImportUpdate::DownloadingComponents { completed, total } => {
                self.set_phase("downloading_components");
                self.stage_count(
                    "downloading_components",
                    *completed as u64,
                    *total as u64,
                    "components",
                );
            }
            PackImportUpdate::ResolvingSource => self.set_phase("resolving_source"),
            PackImportUpdate::ReadingManifest => {
                self.finish_stage("downloading_archive");
                self.finish_stage("resolving_source");
                self.set_phase("reading_manifest");
            }
            PackImportUpdate::ResolvingDependencies => {
                self.finish_stage("reading_manifest");
                self.set_phase("resolving_dependencies");
            }
            PackImportUpdate::ExtractingOverrides => self.set_phase("extracting_overrides"),
            PackImportUpdate::ExtractingComponents => self.set_phase("extracting_components"),
            PackImportUpdate::InstallingResource => {
                self.finish_stage("resolving_source");
                self.finish_stage("downloading_archive");
                self.set_phase("installing_resource");
            }
        }
    }
}
