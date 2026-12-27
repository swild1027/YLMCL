//! Read-only catalog queries and user subscriptions. Installation has its own admission path.
use crate::{catalog, curseforge, instances, metadata, resource_source, AppService};
use ylmcl_contract::{
    CatalogSnapshot, CommandError, ComponentCatalogRequest, GameCatalogRequest,
    GameCatalogSnapshot, ListVersionsResponse, ResourceFilesRequest, ResourceFilesResponse,
    ResourceQuery, ResourceQueryResult, ResourceSource, SourcePreference,
};

impl AppService {
    /// The persisted `sources.version_list` preference. Without a data
    /// directory the frozen default applies; every catalog reader uses this
    /// one place so the three source families stay independent.
    pub(crate) fn version_list_preference(&self) -> Result<SourcePreference, CommandError> {
        match self.config.data_dir.as_deref() {
            Some(data_dir) => Ok(instances::launcher_settings(data_dir)?.sources.version_list),
            None => Ok(SourcePreference::default()),
        }
    }

    /// Explicitly selected, bounded JSON subscription (home layout or release notices).
    pub async fn read_workspace_feed(
        &self,
        address: &str,
    ) -> Result<serde_json::Value, CommandError> {
        let invalid = |msg: &str| CommandError::invalid_argument(msg);
        let url = reqwest::Url::parse(address).map_err(|_| invalid("订阅地址无效"))?;
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(invalid("请输入不含账号密码的 HTTPS 地址"));
        }
        let client = crate::service::transport::http_builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(12))
            .build()
            .map_err(|e| invalid(&e.to_string()))?;
        let mut response = client
            .get(url)
            .send()
            .await
            .map_err(|e| invalid(&e.without_url().to_string()))?;
        if !response.status().is_success() {
            return Err(invalid(&format!("订阅源返回 HTTP {}", response.status())));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| invalid(&e.without_url().to_string()))?
        {
            if bytes.len() + chunk.len() > 65536 {
                return Err(invalid("订阅文件超过 64 KiB"));
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| invalid("订阅源没有返回有效 JSON"))
    }

    /// The version-list manifest, using the persisted `sources.version_list`
    /// preference. Without a data directory it keeps the frozen default.
    pub async fn list_versions(&self) -> Result<ListVersionsResponse, CommandError> {
        let preference = self.version_list_preference()?;
        let manifest = self
            .catalog_manifest
            .load(&self.client, &self.config, preference)
            .await?;
        metadata::list_versions(&manifest)
    }

    /// Query community resources.
    /// A failed source is an error; an empty result is explained, never faked.
    pub async fn search_resources(
        &self,
        query: ResourceQuery,
    ) -> Result<ResourceQueryResult, CommandError> {
        match query.source {
            ResourceSource::Modrinth => {
                resource_source::search_resources(&self.client, &self.config, query).await
            }
            ResourceSource::CurseForge => {
                query.validate()?;
                self.curseforge()?.search(query).await
            }
        }
    }

    /// Concrete files for one exact game version/loader,
    /// with source-declared hashes and dependencies. Not an install receipt.
    pub async fn list_resource_files(
        &self,
        request: ResourceFilesRequest,
    ) -> Result<ResourceFilesResponse, CommandError> {
        match request.source {
            ResourceSource::Modrinth => {
                resource_source::list_resource_files(&self.client, &self.config, request).await
            }
            ResourceSource::CurseForge => {
                request.validate()?;
                self.curseforge()?.files(request).await
            }
        }
    }

    pub(crate) fn curseforge(&self) -> Result<curseforge::Api<'_>, CommandError> {
        #[cfg(any(test, feature = "pack-fixture"))]
        if self.config.pack_fixture {
            return Ok(curseforge::Api::fixture(&self.credential_client));
        }
        curseforge::Api::configured(&self.credential_client)
    }

    /// Validate and store a user-provided API key in Windows' user-scoped store.
    pub async fn configure_curseforge(&self, key: &str) -> Result<(), CommandError> {
        curseforge::configure(&self.credential_client, key).await
    }

    /// The official game version catalog. The same manifest fetch and
    /// version-list preference as `list_versions`; a failed fetch stays an
    /// error instead of becoming an empty catalog.
    pub async fn game_catalog(
        &self,
        request: GameCatalogRequest,
    ) -> Result<GameCatalogSnapshot, CommandError> {
        let preference = self.version_list_preference()?;
        catalog::game_catalog(
            &self.catalog_manifest,
            &self.client,
            &self.config,
            preference,
            request,
        )
        .await
    }

    /// M5-2B-1: the component catalog for one exact game version. Discovery
    /// only; the one-confirmation install remains a 2B-2 use case.
    pub async fn component_catalog(
        &self,
        request: ComponentCatalogRequest,
    ) -> Result<CatalogSnapshot, CommandError> {
        let preference = self.version_list_preference()?;
        catalog::component_catalog(
            &self.catalog_manifest,
            &self.client,
            &self.config,
            preference,
            request,
        )
        .await
    }
}
