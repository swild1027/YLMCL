//! Hangar Paper artifacts use publisher SHA-256. Spigot discovery does not
//! grant access to distribution or substitute for a version-specific digest.
use crate::{
    catalog_provider::{endpoint, get, hangar_file, identifier},
    AppService, ExtensionTransferControl,
};
use serde_json::Value;
use std::path::Path;
use ylmcl_contract::{
    CommandError, ErrorCode, HangarPluginRelease, HangarPluginSelection, HangarSavedExtension,
};
use ylmcl_download::{DownloadOptions, DownloadProgressObserver, DownloadSpec};
use ylmcl_storage::{hash_file, FileHash, HashAlgorithm};

const HANGAR: &str = "https://hangar.papermc.io/";

fn invalid(message: &str) -> CommandError {
    CommandError::invalid_argument(message)
}

fn supports_paper(version: &Value, game: &str) -> bool {
    version
        .pointer("/platformDependencies/PAPER")
        .and_then(Value::as_array)
        .is_some_and(|values| values.iter().any(|v| v.as_str() == Some(game)))
}

impl AppService {
    pub async fn server_hangar_releases(
        &self,
        project: &str,
        game: Option<&str>,
    ) -> Result<Vec<HangarPluginRelease>, CommandError> {
        if !identifier(project) {
            return Err(invalid("无效的 Hangar 项目标识。"));
        }
        let mut url = endpoint(HANGAR, &["api", "v1", "projects", project, "versions"]);
        url.query_pairs_mut().append_pair("limit", "40");
        let doc = get(url).await?;
        let releases = doc
            .get("result")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("Hangar 没有返回版本清单。"))?;
        Ok(releases
            .iter()
            .filter_map(|version| {
                let name = version.get("name")?.as_str().filter(|v| identifier(v))?;
                if game.is_some_and(|game| !supports_paper(version, game)) {
                    return None;
                }
                let file = hangar_file(version.pointer("/downloads/PAPER")?)?;
                Some(HangarPluginRelease {
                    selection: HangarPluginSelection {
                        project_id: project.into(),
                        version: name.into(),
                        game_version: game.map(str::to_owned),
                    },
                    file_name: file.name,
                })
            })
            .take(30)
            .collect())
    }

    pub async fn fetch_hangar_plugin(
        &self,
        selection: &HangarPluginSelection,
        directory: &Path,
        progress: impl Into<DownloadProgressObserver>,
        control: ExtensionTransferControl,
    ) -> Result<HangarSavedExtension, CommandError> {
        if !identifier(&selection.project_id) || !identifier(&selection.version) {
            return Err(invalid("Hangar 项目或版本无效。"));
        }
        let url = endpoint(
            HANGAR,
            &[
                "api",
                "v1",
                "projects",
                &selection.project_id,
                "versions",
                &selection.version,
            ],
        );
        let doc = tokio::select! {
            biased;
            _ = control.wait() => return Err(invalid("下载已取消。")),
            result = get(url) => result?,
        };
        if doc.get("name").and_then(Value::as_str) != Some(&selection.version)
            || selection
                .game_version
                .as_deref()
                .is_some_and(|game| !supports_paper(&doc, game))
        {
            return Err(invalid(
                "Hangar 文件与本次选定版本或 Minecraft 版本不一致。",
            ));
        }
        let file = doc
            .pointer("/downloads/PAPER")
            .and_then(hangar_file)
            .ok_or_else(|| invalid("该版本没有 Hangar 托管、带摘要的 Paper 文件。"))?;
        let name = crate::resource_source::safe_file_name(&file.name)?;
        let path = directory.join(&name);
        let spec = DownloadSpec::with_checksum(
            [file.url.as_str()],
            FileHash {
                algorithm: HashAlgorithm::Sha256,
                value: file.sha256.clone(),
            },
            Some(file.size),
        );
        self.transfer_sha1_file(
            None,
            &spec,
            &path,
            DownloadOptions {
                max_bytes: Some(file.size),
                progress_observer: Some(progress.into()),
                cancel: Some(control),
                ..Default::default()
            },
        )
        .await?;
        let digest = hash_file(&path, HashAlgorithm::Sha256)
            .await
            .map_err(|error| CommandError::new(ErrorCode::InstallFailed, error.to_string()))?;
        if digest.value != file.sha256 {
            return Err(invalid("Hangar 文件的 SHA-256 不匹配。"));
        }
        Ok(HangarSavedExtension {
            hangar: selection.clone(),
            file_name: name,
            sha1: digest.sha1,
            sha256: file.sha256,
        })
    }
    /// Saved metadata is local data: check the currently published digest
    /// before asking the signed manager to install its staged bytes.
    pub async fn check_hangar_shelf_choice(
        &self,
        saved: &HangarSavedExtension,
    ) -> Result<(), CommandError> {
        let selection = &saved.hangar;
        if !identifier(&selection.project_id) || !identifier(&selection.version) {
            return Err(invalid("Hangar 项目或版本无效。"));
        }
        let url = endpoint(
            HANGAR,
            &[
                "api",
                "v1",
                "projects",
                &selection.project_id,
                "versions",
                &selection.version,
            ],
        );
        let doc = get(url).await?;
        let file = doc
            .pointer("/downloads/PAPER")
            .and_then(hangar_file)
            .ok_or_else(|| invalid("Hangar 不再提供这个可校验文件。"))?;
        if doc.get("name").and_then(Value::as_str) != Some(&selection.version)
            || !selection
                .game_version
                .as_deref()
                .is_some_and(|game| supports_paper(&doc, game))
            || file.sha256 != saved.sha256
            || file.name != saved.file_name
        {
            return Err(invalid("Hangar 发行文件与已保存回执不符，未加入维护。"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paper_compatibility_does_not_borrow_a_proxy_versions_list() {
        let doc = json!({"platformDependencies":{"PAPER":["1.21.1"],"VELOCITY":["3.3"]}});
        assert!(supports_paper(&doc, "1.21.1"));
        assert!(!supports_paper(&doc, "1.21"));
        assert!(!supports_paper(&doc, "3.3"));
    }

    #[tokio::test]
    #[ignore = "live public Hangar download into disposable storage; never executes a JAR"]
    async fn via_version_is_downloaded_with_publisher_checksum() {
        let temp = tempfile::tempdir().unwrap();
        let service = AppService::new(crate::AppConfig {
            data_dir: Some(temp.path().join("data")),
            cache: Some(temp.path().join("cache")),
            ..Default::default()
        })
        .unwrap();
        let releases = service
            .server_hangar_releases("ViaVersion", Some("1.21.1"))
            .await
            .unwrap();
        let release = releases.first().expect("compatible release");
        let (progress, _observer) = tokio::sync::mpsc::unbounded_channel();
        let saved = service
            .fetch_hangar_plugin(
                &release.selection,
                temp.path(),
                progress,
                ExtensionTransferControl::default(),
            )
            .await
            .unwrap();
        assert!(temp.path().join(&saved.file_name).is_file());
        service.check_hangar_shelf_choice(&saved).await.unwrap();
        println!("verified Hangar: {} ({})", saved.file_name, saved.sha256);
    }
}
