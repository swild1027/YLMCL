use std::path::PathBuf;

use ylmcl_contract::{
    AcquisitionCategory, CommandError, ResourceFilesRequest, ResourceFilesResponse, ResourceQuery,
    ResourceQueryResult, ResourceSource, ServerPackChoice, ServerPackCompanion, ServerPackDownload,
};

use crate::{metadata, resource_source, AppService};

impl AppService {
    pub async fn search_server_packs(
        &self,
        mut query: ResourceQuery,
    ) -> Result<ResourceQueryResult, CommandError> {
        query.category = AcquisitionCategory::Modpack;
        match query.source {
            ResourceSource::Modrinth => {
                resource_source::search_server_packs(&self.client, &self.config, query).await
            }
            ResourceSource::CurseForge => self.search_resources(query).await,
        }
    }
    pub async fn server_pack_files(
        &self,
        request: ResourceFilesRequest,
    ) -> Result<ResourceFilesResponse, CommandError> {
        request.validate()?;
        match request.source {
            ResourceSource::CurseForge => self.curseforge()?.server_pack_files(request).await,
            ResourceSource::Modrinth => self.list_resource_files(request).await,
        }
    }

    pub async fn server_pack_download(
        &self,
        request: ServerPackChoice,
    ) -> Result<ServerPackDownload, CommandError> {
        let (name, file, companion) = match request.source {
            ResourceSource::CurseForge => self.curseforge()?.server_pack(&request).await?,
            ResourceSource::Modrinth => {
                let file = resource_source::resolve_file(
                    &self.client,
                    &self.config,
                    &request.project_id,
                    &request.game_version,
                    None,
                    &request.file_id,
                )
                .await?;
                resource_source::validate_project_category(
                    &self.client,
                    &self.config,
                    &request.project_id,
                    AcquisitionCategory::Modpack,
                    &file.loaders,
                )
                .await?;
                if !file.file_name.to_ascii_lowercase().ends_with(".mrpack") {
                    return Err(CommandError::invalid_argument(
                        "请选择 Modrinth 的 .mrpack 发行版。",
                    ));
                }
                (
                    file.file_name.trim_end_matches(".mrpack").to_owned(),
                    file,
                    None,
                )
            }
        };
        Ok(ServerPackDownload {
            source: request.source,
            name,
            version: request.game_version,
            url: file.url,
            sha1: file.sha1,
            size: file.size,
            companion: companion.map(|file| ServerPackCompanion {
                url: file.url,
                sha1: file.sha1,
                size: file.size,
            }),
        })
    }

    pub async fn server_java(&self, version: &str) -> Result<PathBuf, CommandError> {
        let preference = self.version_list_preference()?;
        let manifest = self
            .catalog_manifest
            .load(&self.client, &self.config, preference)
            .await?;
        let url = manifest["versions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|v| v["id"] == version)
            .and_then(|v| v["url"].as_str())
            .ok_or_else(|| {
                CommandError::invalid_argument("官方版本目录中没有此 Minecraft 版本。")
            })?;
        let version = metadata::fetch_json(&self.client, url).await?;
        let major = version["javaVersion"]["majorVersion"]
            .as_i64()
            .and_then(|number| i32::try_from(number).ok())
            .unwrap_or(8);
        let local = self.java_inventory(true).await?;
        if let Some(runtime) = local
            .runtimes
            .into_iter()
            .find(|row| row.available && !row.early_access && row.major == Some(major))
        {
            return Ok(runtime.path);
        }
        Ok(self.ensure_launch_java(major).await?.path)
    }
}
