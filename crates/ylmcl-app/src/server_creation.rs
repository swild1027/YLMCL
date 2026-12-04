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
                resource_source::search_server_resources(&self.client, &self.config, query).await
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
        self.server_java_controlled(version, &crate::ExtensionTransferControl::default())
            .await
    }

    pub async fn server_java_controlled(
        &self,
        version: &str,
        control: &crate::ExtensionTransferControl,
    ) -> Result<PathBuf, CommandError> {
        let find_local = async {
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
            Ok::<_, CommandError>((major, self.java_inventory(true).await?))
        };
        let (major, local) = tokio::select! {
            biased;
            _ = control.wait() => return Err(CommandError::invalid_argument("已停止准备 Java")),
            result = find_local => result?,
        };
        if let Some(runtime) = local
            .runtimes
            .into_iter()
            .find(|row| row.available && !row.early_access && row.major == Some(major))
        {
            return Ok(runtime.path);
        }
        Ok(self.ensure_java(major, Some(control)).await?.path)
    }
}

fn catalog_loader(loader: &str) -> Result<AcquisitionCategory, CommandError> {
    match loader {
        "bukkit" | "spigot" | "paper" | "forge" | "neoforge" | "fabric" => {
            Ok(AcquisitionCategory::Mod)
        }
        "datapack" => Ok(AcquisitionCategory::DataPack),
        _ => Err(CommandError::invalid_argument("请选择受支持的服主资源类型")),
    }
}

fn check_extension_source(source: ResourceSource, loader: &str) -> Result<(), CommandError> {
    if source == ResourceSource::CurseForge && !matches!(loader, "fabric" | "forge" | "neoforge") {
        return Err(CommandError::invalid_argument(
            "CurseForge 服主目录仅提供模组。",
        ));
    }
    Ok(())
}

impl AppService {
    pub async fn server_dependency_titles(
        &self,
        ids: &[String],
        source: ResourceSource,
    ) -> Result<std::collections::BTreeMap<String, String>, CommandError> {
        if source == ResourceSource::CurseForge {
            if ids.len() > 32 {
                return Err(CommandError::invalid_argument("前置项目过多"));
            }
            let ids = ids
                .iter()
                .map(|v| {
                    v.parse::<u32>()
                        .map_err(|_| CommandError::invalid_argument("无效的 CurseForge 项目编号"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(self
                .curseforge()?
                .batch_projects(&ids)
                .await?
                .into_iter()
                .filter(|p| ids.contains(&p.id))
                .map(|p| (p.id.to_string(), p.name))
                .collect());
        }
        resource_source::dependency_titles(&self.client, &self.config, ids).await
    }
    pub async fn search_server_extensions(
        &self,
        mut query: ResourceQuery,
    ) -> Result<ResourceQueryResult, CommandError> {
        query.category = catalog_loader(query.loader.as_deref().unwrap_or(""))?;
        check_extension_source(query.source, query.loader.as_deref().unwrap_or(""))?;
        if query.source == ResourceSource::CurseForge {
            return self.search_resources(query).await;
        }
        resource_source::search_server_resources(&self.client, &self.config, query).await
    }

    pub async fn server_extension_files(
        &self,
        input: ResourceFilesRequest,
        pin: Option<&str>,
    ) -> Result<(String, ResourceFilesResponse), CommandError> {
        catalog_loader(input.loader.as_deref().unwrap_or(""))?;
        check_extension_source(input.source, input.loader.as_deref().unwrap_or(""))?;
        if input.source == ResourceSource::CurseForge {
            input.validate()?;
            if pin.is_some() {
                return Err(CommandError::invalid_argument(
                    "CurseForge 前置没有固定文件编号",
                ));
            }
            return self.curseforge()?.files_for(input, true).await;
        }
        let (title, _) = resource_source::server_extension_identity(
            &self.client,
            &self.config,
            &input.project_id,
        )
        .await?;
        let suffix = if input.loader.as_deref() == Some("datapack") {
            ".zip"
        } else {
            ".jar"
        };
        Ok((
            title,
            resource_source::list_files(&self.client, &self.config, input, Some(suffix), pin)
                .await?,
        ))
    }

    /// Recheck the exact saved artifact, not just the project, for a different game version.
    pub async fn check_saved_extension_target(
        &self,
        choice: &ylmcl_contract::ServerExtensionChoice,
    ) -> Result<(), CommandError> {
        let (_, file) = self.resolve_server_choice(choice).await?;
        if file.file_name != choice.file_name || file.sha1 != choice.sha1 {
            return Err(CommandError::invalid_argument("文件与下载回执不符"));
        }
        Ok(())
    }

    async fn resolve_server_choice(
        &self,
        choice: &ylmcl_contract::ServerExtensionChoice,
    ) -> Result<(String, resource_source::ResolvedFile), CommandError> {
        check_extension_source(choice.source, &choice.loader)?;
        if choice.source == ResourceSource::CurseForge {
            return self
                .curseforge()?
                .resolve_for(
                    AcquisitionCategory::Mod,
                    &choice.project_id,
                    &choice.file_id,
                    Some((&choice.game_version, Some(&choice.loader))),
                    true,
                )
                .await;
        }
        let (title, icon) = resource_source::server_extension_identity(
            &self.client,
            &self.config,
            &choice.project_id,
        )
        .await?;
        let mut file =
            resource_source::resolve_extension(&self.client, &self.config, choice).await?;
        file.project_icon = icon;
        Ok((title, file))
    }

    pub async fn fetch_server_extension(
        &self,
        choice: &ylmcl_contract::ServerExtensionChoice,
        directory: &std::path::Path,
        progress: tokio::sync::mpsc::UnboundedSender<ylmcl_download::DownloadProgress>,
        control: crate::ExtensionTransferControl,
    ) -> Result<(String, PathBuf), CommandError> {
        let (title, path, _) = self
            .fetch_server_extension_with_art(choice, directory, progress, control)
            .await?;
        Ok((title, path))
    }

    pub async fn fetch_server_extension_with_art(
        &self,
        choice: &ylmcl_contract::ServerExtensionChoice,
        directory: &std::path::Path,
        progress: tokio::sync::mpsc::UnboundedSender<ylmcl_download::DownloadProgress>,
        control: crate::ExtensionTransferControl,
    ) -> Result<(String, PathBuf, Option<String>), CommandError> {
        let category = catalog_loader(&choice.loader)?;
        let stopped = || CommandError::invalid_argument("下载已取消");
        let (title, file) = tokio::select! {
            biased;
            _ = control.wait() => return Err(stopped()),
            result = self.resolve_server_choice(choice) => result?,
        };
        if !control.ready().await {
            return Err(stopped());
        }
        let filename = resource_source::safe_file_name(&file.file_name)?;
        let suffix = if category == AcquisitionCategory::DataPack {
            ".zip"
        } else {
            ".jar"
        };
        if file.version_id != choice.file_id
            || file.sha1 != choice.sha1
            || filename != choice.file_name
            || !filename.to_ascii_lowercase().ends_with(suffix)
        {
            return Err(CommandError::invalid_argument(
                "发行文件已变化，请刷新版本后重新选择",
            ));
        }
        let url = reqwest::Url::parse(&file.url)
            .map_err(|_| CommandError::invalid_argument("无效下载来源"))?;
        if url.scheme() != "https"
            || !url.host_str().is_some_and(|host| match choice.source {
                ResourceSource::Modrinth => host == "cdn.modrinth.com",
                ResourceSource::CurseForge => {
                    host == "forgecdn.net" || host.ends_with(".forgecdn.net")
                }
            })
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(CommandError::invalid_argument("这不是所选来源的下载地址"));
        }
        const LIMIT: u64 = 512 * 1024 * 1024;
        if file.size == 0 || file.size > LIMIT {
            return Err(CommandError::invalid_argument(
                "来源缺少文件大小或文件超过 512 MiB",
            ));
        }
        let target = directory.join(filename);
        let spec =
            ylmcl_download::DownloadSpec::new([file.url.as_str()], file.sha1, Some(file.size));
        let _ = progress.send(ylmcl_download::DownloadProgress {
            downloaded: 0,
            total: Some(file.size),
        });
        self.transfer_sha1_file(
            None,
            &spec,
            &target,
            ylmcl_download::DownloadOptions {
                max_bytes: Some(file.size),
                progress: Some(progress),
                cancel: Some(control),
                ..Default::default()
            },
        )
        .await?;
        if category == AcquisitionCategory::DataPack {
            let path = target.clone();
            tokio::task::spawn_blocking(move || validate_world_zip(&path))
                .await
                .map_err(|e| CommandError::invalid_argument(e.to_string()))?
                .map_err(|e| {
                    CommandError::invalid_argument(format!("这份 ZIP 不是可确认的数据包：{e}"))
                })?;
        }
        Ok((title, target, file.project_icon))
    }
}

/// Resource packs and data packs both have pack.mcmeta. Inspect world data as well:
/// some Modrinth publishers label the ZIP alongside their primary JAR as an optional pack.
fn validate_world_zip(path: &std::path::Path) -> Result<(), String> {
    let mut zip = ylmcl_orchestrator::zip::PackArchive::open(path)?;
    let bytes = zip.read("pack.mcmeta", 1024 * 1024)?;
    let pack: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if !pack["pack"].is_object() {
        return Err("缺少 pack 描述".into());
    }
    if !zip.names().any(|path| {
        !path.ends_with('/')
            && path
                .strip_prefix("data/")
                .and_then(|rest| rest.split_once('/'))
                .is_some_and(|(ns, file)| !ns.is_empty() && !file.is_empty())
    }) {
        return Err("ZIP 没有世界数据目录 data/<命名空间>，不会把纯资源包当成数据包".into());
    }
    Ok(())
}

#[cfg(test)]
mod extension_tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn resource_pack_metadata_alone_is_not_a_datapack() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pack.zip");
        for (content, valid) in [
            ("assets/example/icon.png", false),
            ("data/example/recipes/test.json", true),
        ] {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
            for (name, text) in [
                ("pack.mcmeta", r#"{"pack":{"pack_format":15}}"#),
                (content, "{}"),
            ] {
                z.start_file(name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                z.write_all(text.as_bytes()).unwrap();
            }
            z.finish().unwrap();
            assert_eq!(validate_world_zip(&file).is_ok(), valid);
        }
    }
}
