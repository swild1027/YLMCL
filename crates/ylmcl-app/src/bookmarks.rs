use crate::{instances, AppService};
use std::{io, path::PathBuf};
use ylmcl_contract::{
    AcquisitionCategory, CommandError, ErrorCode, ResourceProject, ResourceSource,
};
use ylmcl_storage::{sha1_hex, write_atomic_blocking, FileLease};

fn error(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, format!("无法读取或保存收藏：{e}"))
}

impl AppService {
    fn bookmark_file(
        &self,
        instance: Option<&str>,
        category: AcquisitionCategory,
    ) -> Result<PathBuf, CommandError> {
        let data = self.require_data_dir()?;
        let scope = match instance {
            Some(id) => {
                instances::load(data, id)?;
                format!("game-{}", sha1_hex(id.as_bytes()))
            }
            None => "global".to_string(),
        };
        Ok(data
            .join("resource-bookmarks")
            .join(scope)
            .join(format!("{}.json", category.as_str())))
    }

    pub fn resource_bookmarks(
        &self,
        instance: Option<&str>,
        category: AcquisitionCategory,
    ) -> Result<Vec<ResourceProject>, CommandError> {
        read(&self.bookmark_file(instance, category)?)
    }

    pub fn set_resource_bookmark(
        &self,
        instance: Option<&str>,
        category: AcquisitionCategory,
        project: ResourceProject,
        saved: bool,
    ) -> Result<(), CommandError> {
        if ![
            ResourceSource::Modrinth.id(),
            ResourceSource::CurseForge.id(),
        ]
        .contains(&project.source_id.as_str())
            || project.project_id.is_empty()
            || project.project_id.len() > 128
            || project.title.trim().is_empty()
            || serde_json::to_vec(&project).map_err(error)?.len() > 64 * 1024
        {
            return Err(CommandError::invalid_argument(
                "这项资源缺少有效的来源信息。",
            ));
        }
        let file = self.bookmark_file(instance, category)?;
        let _lease = FileLease::acquire_exclusive(&file.with_extension("lock")).map_err(error)?;
        let mut items = read(&file)?;
        let at = items
            .iter()
            .position(|p| p.source_id == project.source_id && p.project_id == project.project_id);
        match (at, saved) {
            (Some(_), true) | (None, false) => return Ok(()),
            (Some(i), false) => {
                items.remove(i);
            }
            (None, true) => {
                items.push(project);
            }
        }
        write_atomic_blocking(&file, &serde_json::to_vec(&items).map_err(error)?).map_err(error)
    }
}

fn read(file: &std::path::Path) -> Result<Vec<ResourceProject>, CommandError> {
    match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(error),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(error(e)),
    }
}
