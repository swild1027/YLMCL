//! Official CurseForge catalog adapter. Only these metadata requests receive
//! the key; resolved files go to the shared downloader without credentials.

use std::path::PathBuf;

use reqwest::{header::HeaderValue, Client, RequestBuilder, Url};
use serde::{de::DeserializeOwned, Deserialize};
use ylmcl_contract::{
    AcquisitionAvailability as Availability, AcquisitionCategory as Category, AcquisitionError,
    AcquisitionFailureReason as Failure, CommandError, DependencyKind, ErrorCode, PageInfo,
    ResourceChecksum, ResourceDependency, ResourceFile, ResourceFilesRequest,
    ResourceFilesResponse, ResourceProject, ResourceQuery, ResourceQueryResult, ResourceSource,
};

use crate::{credentials, metadata, resource_names, resource_source::ResolvedFile, AppConfig};

#[cfg(any(test, feature = "pack-fixture"))]
mod fixture;
pub(crate) mod pack;
pub(crate) mod supply;

const API: &str = "https://api.curseforge.com/v1";
const SOURCE_ID: &str = ResourceSource::CurseForge.id();
const GAME_ID: u32 = 432;
const BUKKIT_PLUGINS_CLASS: u32 = 5;
const DATA_PACK_CLASS: u32 = 6945;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CatalogScope {
    Player,
    ServerMod,
    BukkitPlugins,
    ServerDataPack,
}

impl CatalogScope {
    pub(crate) fn server(loader: Option<&str>) -> Result<Self, CommandError> {
        match loader {
            Some(l) if crate::server_creation::plugin_platform(l) => Ok(Self::BukkitPlugins),
            Some("datapack") => Ok(Self::ServerDataPack),
            Some("forge" | "neoforge" | "fabric") => Ok(Self::ServerMod),
            _ => Err(CommandError::invalid_argument(
                "CurseForge 服主目录只支持插件、模组和数据包",
            )),
        }
    }

    fn class(self, category: Category) -> Result<u32, CommandError> {
        match self {
            Self::BukkitPlugins => Ok(BUKKIT_PLUGINS_CLASS),
            Self::ServerDataPack => Ok(DATA_PACK_CLASS),
            _ => class_id(category),
        }
    }

    fn uses_mod_loader(self) -> bool {
        matches!(self, Self::Player | Self::ServerMod)
    }

    fn matches(self, file: &File, game: &str, loader: Option<&str>) -> bool {
        match self {
            Self::Player => file.matches(game, loader),
            Self::ServerDataPack => {
                !file.is_server_pack
                    && file.file_name.to_ascii_lowercase().ends_with(".zip")
                    && file.matches(game, None)
            }
            Self::ServerMod => file.server_mod_candidate() && file.matches(game, loader),
            // This class identifies a Bukkit-family plugin; untagged files do not
            // attest a specific core. Retain explicit platform constraints if supplied.
            Self::BukkitPlugins => {
                let tags = file.plugin_tags();
                file.server_mod_candidate()
                    && file.matches(game, None)
                    && if tags.is_empty() {
                        file.loaders().is_empty()
                    } else {
                        tags.iter().any(|tag| match loader {
                            Some("paper") => matches!(tag.as_str(), "paper" | "spigot" | "bukkit"),
                            Some("spigot") => matches!(tag.as_str(), "spigot" | "bukkit"),
                            Some("bukkit") => tag == "bukkit",
                            _ => false,
                        })
                    }
            }
        }
    }
}
const KEY_ENV: &str = "YLMCL_CURSEFORGE_API_KEY";

fn error(reason: Failure, message: impl Into<String>) -> CommandError {
    AcquisitionError::new(reason, message).to_command_error()
}

pub(crate) fn client(config: &AppConfig) -> Result<Client, CommandError> {
    // x-api-key is a custom header: do not follow redirects with it.
    let mut builder = Client::builder()
        .use_rustls_tls()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(config.http_timeout);
    if let Some(agent) = &config.user_agent {
        builder = builder.user_agent(agent);
    }
    builder.build().map_err(|cause| {
        CommandError::new(
            ErrorCode::NetworkFailed,
            format!("无法连接 CurseForge：{cause}"),
        )
    })
}

fn key_path() -> Option<PathBuf> {
    ylmcl_contract::system_data_dir().map(|root| root.join("credentials/curseforge.dpapi"))
}

fn key_header(raw: &str) -> Result<HeaderValue, CommandError> {
    let key = raw.trim();
    if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(CommandError::invalid_argument(
            "CurseForge API key 格式无效。",
        ));
    }
    let mut header = HeaderValue::from_str(key)
        .map_err(|_| CommandError::invalid_argument("CurseForge API key 格式无效。"))?;
    header.set_sensitive(true);
    Ok(header)
}

pub(crate) async fn configure(client: &Client, raw: &str) -> Result<(), CommandError> {
    let api = Api {
        client,
        key: key_header(raw)?,
        #[cfg(any(test, feature = "pack-fixture"))]
        fixture: false,
    };
    // The CDN can serve a cached GET even with an invalid key. A read-only
    // batch lookup uses POST, so the service actually checks this credential.
    // CurseForge requires a nonempty list; only the successful response matters.
    let _: Envelope<Vec<serde_json::Value>> = api
        .request(
            client
                .post(format!("{API}/mods"))
                .json(&serde_json::json!({"modIds": [238222]})), // Just Enough Items
        )
        .await?;
    let path = key_path().ok_or_else(|| {
        CommandError::invalid_argument(
            "无法定位当前用户的配置目录；请通过 YLMCL_CURSEFORGE_API_KEY 提供凭据。",
        )
    })?;
    let protected = credentials::protect(api.key.as_bytes())?;
    ylmcl_storage::write_atomic_blocking(&path, &protected).map_err(|cause| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("无法保存 CurseForge 凭据：{cause}"),
        )
    })
}

#[derive(Clone)]
pub(crate) struct Api<'a> {
    client: &'a Client,
    key: HeaderValue,
    #[cfg(any(test, feature = "pack-fixture"))]
    fixture: bool,
}

impl<'a> Api<'a> {
    #[cfg(any(test, feature = "pack-fixture"))]
    pub(crate) fn fixture(client: &'a Client) -> Self {
        Self {
            client,
            key: HeaderValue::from_static("offline"),
            fixture: true,
        }
    }
    pub(crate) fn configured(client: &'a Client) -> Result<Self, CommandError> {
        let key = if let Ok(raw) = std::env::var(KEY_ENV) {
            Some(key_header(&raw)?)
        } else if let Some(path) = key_path() {
            match std::fs::read(path) {
                Ok(ciphertext) => {
                    let plaintext = credentials::unprotect(&ciphertext).map_err(|_| {
                        error(
                            Failure::SourceRestricted,
                            "无法读取此 Windows 用户的 CurseForge 凭据，请重新配置。",
                        )
                    })?;
                    Some(key_header(std::str::from_utf8(&plaintext).map_err(
                        |_| {
                            error(
                                Failure::SourceRestricted,
                                "CurseForge 凭据损坏，请重新配置。",
                            )
                        },
                    )?)?)
                }
                Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => None,
                Err(cause) => {
                    return Err(error(
                        Failure::SourceRestricted,
                        format!("无法读取 CurseForge 凭据：{cause}"),
                    ))
                }
            }
        } else {
            None
        };
        let key = key.ok_or_else(|| {
            error(
                Failure::SourceRestricted,
                "尚未配置 CurseForge API key，请在设置 → CurseForge 中添加。",
            )
        })?;
        Ok(Self {
            client,
            key,
            #[cfg(any(test, feature = "pack-fixture"))]
            fixture: false,
        })
    }

    async fn request<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
    ) -> Result<T, CommandError> {
        #[cfg(any(test, feature = "pack-fixture"))]
        if self.fixture {
            return fixture::metadata(request);
        }
        let response = metadata::fetch_request(
            request.header("x-api-key", self.key.clone()),
            "CurseForge API",
        )
        .await?;
        if !response.status.is_success() {
            let (reason, message) = match response.status.as_u16() {
                401 | 403 => (
                    Failure::SourceRestricted,
                    "CurseForge 未接受此 API key，或未授权访问所选资源。",
                ),
                404 => (
                    Failure::NoCompatibleFile,
                    "CurseForge 已不提供此项目或文件。",
                ),
                429 => (
                    Failure::SourceRestricted,
                    "CurseForge 请求太频繁，请稍后重试。",
                ),
                _ => (
                    Failure::CatalogUnavailable,
                    "CurseForge 暂时无法响应，请稍后重试。",
                ),
            };
            return Err(error(
                reason,
                format!("{message}（HTTP {}）", response.status.as_u16()),
            ));
        }
        serde_json::from_slice(&response.bytes).map_err(|_| {
            error(
                Failure::CatalogResponseInvalid,
                "CurseForge 返回了无法读取的资源数据。",
            )
        })
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, CommandError> {
        self.request(self.client.get(format!("{API}{path}")).query(query))
            .await
    }

    pub(crate) async fn search(
        &self,
        query: ResourceQuery,
    ) -> Result<ResourceQueryResult, CommandError> {
        self.search_for(query, CatalogScope::Player).await
    }

    pub(crate) async fn search_for(
        &self,
        query: ResourceQuery,
        scope: CatalogScope,
    ) -> Result<ResourceQueryResult, CommandError> {
        let class = scope.class(query.category)?;
        let mut params = vec![
            ("gameId", GAME_ID.to_string()),
            ("classId", class.to_string()),
            ("index", query.page.offset.to_string()),
            ("pageSize", query.page.limit.to_string()),
            ("sortField", "6".into()),
            ("sortOrder", "desc".into()),
        ];
        let term = resource_names::search_term(&query.search);
        if !term.is_empty() {
            params.push(("searchFilter", term.into()));
        }
        if let Some(game) = &query.game_version {
            params.push(("gameVersion", game.clone()));
        }
        if let Some(loader) = query.loader.as_ref().filter(|_| scope.uses_mod_loader()) {
            params.push(("modLoaderType", loader_id(loader)?.to_string()));
        }
        let page: Page<Project> = self.get("/mods/search", &params).await?;
        let info = page.info();
        if scope != CatalogScope::Player && page.data.iter().any(|p| p.class_id != Some(class)) {
            return Err(CommandError::invalid_argument(
                "CurseForge 搜索返回了不同分类的项目",
            ));
        }
        let items: Vec<_> = page.data.into_iter().map(Project::catalog_entry).collect();
        Ok(ResourceQueryResult {
            category: query.category,
            page: info,
            empty_reason: items
                .is_empty()
                .then(|| "CurseForge 没有符合当前筛选条件的项目。".into()),
            items,
        })
    }

    pub(crate) async fn files(
        &self,
        request: ResourceFilesRequest,
    ) -> Result<ResourceFilesResponse, CommandError> {
        Ok(self.files_for(request, CatalogScope::Player).await?.1)
    }

    pub(crate) async fn files_for(
        &self,
        request: ResourceFilesRequest,
        scope: CatalogScope,
    ) -> Result<(String, ResourceFilesResponse), CommandError> {
        let id = numeric_id(&request.project_id)?;
        let mut params = vec![
            ("gameVersion", request.game_version.clone()),
            ("index", request.page.offset.to_string()),
            ("pageSize", request.page.limit.to_string()),
        ];
        if let Some(loader) = request.loader.as_ref().filter(|_| scope.uses_mod_loader()) {
            params.push(("modLoaderType", loader_id(loader)?.to_string()));
        }
        let path = format!("/mods/{id}/files");
        let (project, page): (_, Page<File>) =
            tokio::try_join!(self.project(id), self.get(&path, &params))?;
        if project.id != id
            || (scope != CatalogScope::Player
                && project.class_id != Some(scope.class(Category::Mod)?))
        {
            return Err(CommandError::invalid_argument(
                "CurseForge 项目与所选资源分类不匹配",
            ));
        }
        let info = page.info();
        let mut available_loaders: Vec<_> = project
            .latest_files_indexes
            .iter()
            .filter(|entry| entry.game_version == request.game_version)
            .filter_map(|entry| entry.mod_loader.and_then(loader_name))
            .map(str::to_owned)
            .collect();
        let mut files: Vec<_> = page
            .data
            .into_iter()
            .filter(|file| {
                file.mod_id == id
                    && scope.matches(file, &request.game_version, request.loader.as_deref())
            })
            .filter(|file| !file.is_server_pack)
            .map(|file| {
                let tags = match scope {
                    CatalogScope::BukkitPlugins => file.plugin_tags(),
                    CatalogScope::ServerDataPack => vec!["datapack".into()],
                    _ => file.loaders(),
                };
                available_loaders.extend(tags.clone());
                let mut item = file.catalog_entry(&project, &request.game_version);
                item.loaders = tags;
                item
            })
            .collect();
        available_loaders.sort_unstable();
        available_loaders.dedup();
        files.sort_by(|left, right| right.published_at.cmp(&left.published_at));
        let response = ResourceFilesResponse {
            source_id: SOURCE_ID.into(),
            project_id: request.project_id,
            game_version: request.game_version,
            loader: request.loader.filter(|_| scope.uses_mod_loader()),
            available_loaders,
            page: info,
            empty_reason: files
                .is_empty()
                .then(|| "CurseForge 此页没有符合筛选的发行文件。".into()),
            files,
            failures: Vec::new(),
        };
        response.validate()?;
        Ok((project.name, response))
    }

    async fn project(&self, id: u32) -> Result<Project, CommandError> {
        let result: Envelope<Project> = self.get(&format!("/mods/{id}"), &[]).await?;
        Ok(result.data)
    }

    pub(crate) async fn server_pack_files(
        &self,
        request: ResourceFilesRequest,
    ) -> Result<ResourceFilesResponse, CommandError> {
        let id = numeric_id(&request.project_id)?;
        let params = [
            ("gameVersion", request.game_version.clone()),
            ("index", request.page.offset.to_string()),
            ("pageSize", request.page.limit.to_string()),
        ];
        let path = format!("/mods/{id}/files");
        let (project, page): (_, Page<File>) =
            tokio::try_join!(self.project(id), self.get(&path, &params))?;
        if project.class_id != Some(class_id(Category::Modpack)?) {
            return Err(CommandError::invalid_argument("请选择整合包项目。"));
        }
        let info = page.info();
        let mut ids = std::collections::HashSet::new();
        let mut files = Vec::new();
        for file in page.data {
            if file.mod_id != id || !file.matches(&request.game_version, request.loader.as_deref())
            {
                continue;
            }
            let Some(server_id) = file.server_id() else {
                continue;
            };
            if ids.insert(server_id) {
                let direct = file.is_server_pack;
                let permitted = !file.is_early_access_content
                    && file.is_available != Some(false)
                    && project.allow_mod_distribution != Some(false)
                    && (!direct || file.artifact_url(&project).is_some());
                let mut row = file.catalog_entry(&project, &request.game_version);
                row.availability = if permitted {
                    Availability::CompatibilityUnknown
                } else {
                    Availability::SourceRestricted
                };
                files.push(row);
            }
        }
        Ok(ResourceFilesResponse {
            source_id: SOURCE_ID.into(),
            project_id: request.project_id,
            game_version: request.game_version,
            loader: request.loader,
            available_loaders: Vec::new(),
            page: info,
            empty_reason: files
                .is_empty()
                .then(|| "此页没有作者发布的服务端包。".into()),
            files,
            failures: Vec::new(),
        })
    }

    pub(crate) async fn server_pack(
        &self,
        request: &ylmcl_contract::ServerPackChoice,
    ) -> Result<(String, ResolvedFile, Option<ResolvedFile>), CommandError> {
        let id = numeric_id(&request.project_id)?;
        let file_id = numeric_id(&request.file_id)?;
        let path = format!("/mods/{id}/files/{file_id}");
        let (project, file): (_, Envelope<File>) =
            tokio::try_join!(self.project(id), self.get(&path, &[]))?;
        let file = file.data;
        if project.id != id
            || project.class_id != Some(class_id(Category::Modpack)?)
            || file.id != file_id
            || file.mod_id != id
            || !file.matches(&request.game_version, None)
            || file.is_early_access_content
            || file.is_available == Some(false)
        {
            return Err(CommandError::invalid_argument(
                "CurseForge 发行版与所选项目或版本不匹配。",
            ));
        }
        let server_id = file
            .server_id()
            .ok_or_else(|| CommandError::invalid_argument("作者没有发布此版本的服务端包。"))?;
        let (server, companion) = if file.is_server_pack {
            let companion = if let Some(parent) = file.parent_project_file_id.filter(|id| *id != 0)
            {
                let companion: Result<Envelope<File>, CommandError> =
                    self.get(&format!("/mods/{id}/files/{parent}"), &[]).await;
                companion
                    .ok()
                    .map(|row| row.data)
                    .filter(|f| {
                        f.id == parent
                            && f.mod_id == id
                            && !f.is_server_pack
                            && f.server_id() == Some(server_id)
                            && f.matches(&request.game_version, None)
                    })
                    .and_then(|f| f.resolve(&project).ok())
            } else {
                None
            };
            (file, companion)
        } else {
            let result: Envelope<File> = self
                .get(&format!("/mods/{id}/files/{server_id}"), &[])
                .await?;
            (result.data, file.resolve(&project).ok())
        };
        if server.id != server_id
            || server.mod_id != id
            || !server.is_server_pack
            || !server.file_name.to_ascii_lowercase().ends_with(".zip")
        {
            return Err(CommandError::invalid_argument(
                "来源未返回此发行版的服务端 ZIP。",
            ));
        }
        Ok((
            project.name.clone(),
            server.resolve_artifact(&project)?,
            companion,
        ))
    }

    pub(crate) async fn resolve(
        &self,
        category: Category,
        project_id: &str,
        file_id: &str,
        target: Option<(&str, Option<&str>)>,
    ) -> Result<ResolvedFile, CommandError> {
        Ok(self
            .resolve_for(category, project_id, file_id, target, CatalogScope::Player)
            .await?
            .1)
    }

    pub(crate) async fn resolve_for(
        &self,
        category: Category,
        project_id: &str,
        file_id: &str,
        target: Option<(&str, Option<&str>)>,
        scope: CatalogScope,
    ) -> Result<(String, ResolvedFile), CommandError> {
        let project_id = numeric_id(project_id)?;
        let file_id = numeric_id(file_id)?;
        let path = format!("/mods/{project_id}/files/{file_id}");
        let (project, result): (_, Envelope<File>) =
            tokio::try_join!(self.project(project_id), self.get(&path, &[]))?;
        if project.id != project_id
            || project.class_id != Some(scope.class(category)?)
            || result.data.id != file_id
            || result.data.mod_id != project_id
            || target.is_some_and(|(game, loader)| !scope.matches(&result.data, game, loader))
        {
            return Err(CommandError::invalid_argument(
                "CurseForge 文件与所选项目、游戏版本或加载器不匹配。",
            ));
        }
        let file = result.data.resolve(&project)?;
        Ok((project.name, file))
    }

    pub(crate) async fn resolve_link_file(
        &self,
        category: Category,
        slug: &str,
        file_id: &str,
    ) -> Result<ResolvedFile, CommandError> {
        let class = class_id(category)?;
        let page: Page<Project> = self
            .get(
                "/mods/search",
                &[
                    ("gameId", GAME_ID.to_string()),
                    ("classId", class.to_string()),
                    ("slug", slug.into()),
                    ("pageSize", "2".into()),
                ],
            )
            .await?;
        let mut exact = page.data.into_iter().filter(|project| {
            project.slug.eq_ignore_ascii_case(slug) && project.class_id == Some(class)
        });
        let project = exact
            .next()
            .filter(|_| exact.next().is_none())
            .ok_or_else(|| {
                CommandError::new(
                    ylmcl_contract::ErrorCode::LinkRequiresAction,
                    "无法确认 CurseForge 项目，请在来源中选择具体文件。",
                )
            })?;
        self.resolve(category, &project.id.to_string(), file_id, None)
            .await
    }

    pub(crate) async fn batch_projects(&self, ids: &[u32]) -> Result<Vec<Project>, CommandError> {
        let response: Envelope<Vec<Project>> = self
            .request(
                self.client
                    .post(format!("{API}/mods"))
                    .json(&serde_json::json!({ "modIds": ids })),
            )
            .await?;
        Ok(response.data)
    }

    pub(crate) async fn pack_icon_by_fingerprint(
        &self,
        fingerprint: u32,
        sha1: &str,
    ) -> Option<String> {
        #[derive(Deserialize)]
        struct Matches {
            #[serde(rename = "exactMatches")]
            exact: Vec<Match>,
        }
        #[derive(Deserialize)]
        struct Match {
            file: File,
        }
        let result: Envelope<Matches> = self
            .request(
                self.client
                    .post(format!("{API}/fingerprints/{GAME_ID}"))
                    .json(&serde_json::json!({ "fingerprints": [fingerprint] })),
            )
            .await
            .ok()?;
        let file = result
            .data
            .exact
            .into_iter()
            .map(|hit| hit.file)
            .find(|file| {
                file.sha1()
                    .is_some_and(|hash| hash.eq_ignore_ascii_case(sha1))
            })?;
        let project = self.project(file.mod_id).await.ok()?;
        if project.class_id != Some(4471) || project.id != file.mod_id {
            return None;
        }
        Some(project.logo?.thumbnail_url)
    }

    pub(crate) async fn batch_files(&self, ids: &[u32]) -> Result<Vec<File>, CommandError> {
        let response: Envelope<Vec<File>> = self
            .request(
                self.client
                    .post(format!("{API}/mods/files"))
                    .json(&serde_json::json!({ "fileIds": ids })),
            )
            .await?;
        Ok(response.data)
    }
}

fn numeric_id(id: &str) -> Result<u32, CommandError> {
    id.parse()
        .map_err(|_| CommandError::invalid_argument("CurseForge 项目和文件 ID 必须为数字。"))
}

fn class_id(category: Category) -> Result<u32, CommandError> {
    match category {
        Category::Mod => Ok(6),
        Category::Modpack => Ok(4471),
        Category::ResourcePack => Ok(12),
        Category::ShaderPack => Ok(6552),
        Category::DataPack => Ok(DATA_PACK_CLASS),
        Category::Game => Err(CommandError::invalid_argument(
            "游戏版本不由 CurseForge 提供。",
        )),
    }
}

const LOADERS: &[(u32, &str, &str)] = &[
    (1, "forge", "Forge"),
    (2, "cauldron", "Cauldron"),
    (3, "liteloader", "LiteLoader"),
    (4, "fabric", "Fabric"),
    (5, "quilt", "Quilt"),
    (6, "neoforge", "NeoForge"),
];

fn loader_name(id: u32) -> Option<&'static str> {
    LOADERS
        .iter()
        .find(|entry| entry.0 == id)
        .map(|entry| entry.1)
}

fn loader_id(name: &str) -> Result<u32, CommandError> {
    LOADERS
        .iter()
        .find(|entry| entry.1 == name)
        .map(|entry| entry.0)
        .ok_or_else(|| {
            CommandError::invalid_argument(format!("CurseForge 不提供加载器 {name} 的筛选。"))
        })
}

fn version_tag(tag: &str) -> bool {
    tag.starts_with(|ch: char| ch.is_ascii_digit()) && (tag.contains('.') || tag.contains('w'))
}

fn https_on(raw: &str, domain: &str) -> bool {
    Url::parse(raw).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some_and(|host| {
                host == domain
                    || host
                        .strip_suffix(domain)
                        .is_some_and(|prefix| prefix.ends_with('.'))
            })
    })
}

#[derive(Deserialize)]
struct Envelope<T> {
    data: T,
}

#[derive(Deserialize)]
struct Page<T> {
    data: Vec<T>,
    pagination: Pagination,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pagination {
    index: u32,
    page_size: u32,
    result_count: u32,
    total_count: u64,
}

impl<T> Page<T> {
    fn info(&self) -> PageInfo {
        let p = &self.pagination;
        PageInfo {
            offset: p.index,
            limit: p.page_size,
            total: Some(p.total_count),
            has_more: p.result_count > 0
                && u64::from(p.index) + u64::from(p.result_count) < p.total_count,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Project {
    pub id: u32,
    pub class_id: Option<u32>,
    pub name: String,
    slug: String,
    summary: String,
    download_count: u64,
    date_modified: String,
    allow_mod_distribution: Option<bool>,
    logo: Option<Logo>,
    links: Links,
    #[serde(default)]
    categories: Vec<ProjectCategory>,
    #[serde(default)]
    latest_files_indexes: Vec<FileIndex>,
    #[serde(default)]
    latest_files: Vec<File>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectCategory {
    slug: String,
    #[serde(default)]
    is_class: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Logo {
    thumbnail_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Links {
    website_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileIndex {
    game_version: String,
    mod_loader: Option<u32>,
}

impl Project {
    fn catalog_entry(self) -> ResourceProject {
        let (localized_title, mcmod_url) = resource_names::labels(&self.slug);
        let mut game_versions: Vec<_> = self
            .latest_files_indexes
            .iter()
            .map(|file| file.game_version.clone())
            .chain(self.latest_files.iter().flat_map(|file| {
                file.game_versions
                    .iter()
                    .filter(|tag| version_tag(tag))
                    .cloned()
            }))
            .collect();
        game_versions.sort_unstable();
        game_versions.dedup();
        let mut loaders: Vec<_> = self
            .latest_files_indexes
            .iter()
            .filter_map(|file| file.mod_loader.and_then(loader_name))
            .map(str::to_owned)
            .chain(self.latest_files.iter().flat_map(File::loaders))
            .collect();
        loaders.sort_unstable();
        loaders.dedup();
        ResourceProject {
            source_id: SOURCE_ID.into(),
            project_id: self.id.to_string(),
            title: self.name,
            localized_title,
            icon_url: self
                .logo
                .map(|logo| logo.thumbnail_url)
                .filter(|url| https_on(url, "forgecdn.net")),
            project_url: self
                .links
                .website_url
                .filter(|url| https_on(url, "curseforge.com")),
            mcmod_url,
            downloads: Some(self.download_count),
            updated_at: Some(self.date_modified),
            summary: Some(self.summary),
            game_versions,
            loaders,
            categories: self
                .categories
                .into_iter()
                .filter(|category| !category.is_class)
                .map(|category| category.slug)
                .collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct File {
    pub id: u32,
    pub mod_id: u32,
    file_name: String,
    display_name: String,
    release_type: u8,
    file_date: String,
    file_length: u64,
    download_count: u64,
    download_url: Option<String>,
    #[serde(default)]
    hashes: Vec<Hash>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    dependencies: Vec<Dependency>,
    is_available: Option<bool>,
    #[serde(default)]
    is_server_pack: bool,
    server_pack_file_id: Option<u32>,
    parent_project_file_id: Option<u32>,
    #[serde(default)]
    is_early_access_content: bool,
}

#[derive(Deserialize)]
struct Hash {
    value: String,
    algo: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dependency {
    mod_id: u32,
    relation_type: u8,
}

impl File {
    fn loaders(&self) -> Vec<String> {
        LOADERS
            .iter()
            .filter(|entry| self.game_versions.iter().any(|tag| tag == entry.2))
            .map(|entry| entry.1.to_owned())
            .collect()
    }

    fn plugin_tags(&self) -> Vec<String> {
        self.game_versions
            .iter()
            .map(|tag| tag.to_ascii_lowercase())
            .filter(|tag| {
                matches!(
                    tag.as_str(),
                    "paper" | "spigot" | "bukkit" | "folia" | "purpur" | "velocity" | "bungeecord"
                )
            })
            .collect()
    }

    fn server_mod_candidate(&self) -> bool {
        self.file_name.to_ascii_lowercase().ends_with(".jar")
            && (!self
                .game_versions
                .iter()
                .any(|v| v.eq_ignore_ascii_case("Client"))
                || self
                    .game_versions
                    .iter()
                    .any(|v| v.eq_ignore_ascii_case("Server")))
    }

    fn matches(&self, game: &str, loader: Option<&str>) -> bool {
        self.game_versions.iter().any(|tag| tag == game)
            && loader.is_none_or(|wanted| self.loaders().iter().any(|loader| loader == wanted))
    }

    fn sha1(&self) -> Option<&str> {
        self.hashes
            .iter()
            .find(|hash| {
                hash.algo == 1
                    && hash.value.len() == 40
                    && hash.value.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            .map(|hash| hash.value.as_str())
    }

    fn url(&self, project: &Project) -> Option<&str> {
        if self.is_server_pack {
            return None;
        }
        self.artifact_url(project)
    }

    fn server_id(&self) -> Option<u32> {
        if self.is_server_pack {
            Some(self.id)
        } else {
            self.server_pack_file_id.filter(|id| *id != 0)
        }
    }

    fn blocked_reason(&self, project: &Project) -> &'static str {
        if self.is_early_access_content {
            "此文件仍在抢先体验阶段"
        } else if self.is_available == Some(false) {
            "CurseForge 已将此版本标为不可用"
        } else if project.allow_mod_distribution == Some(false) {
            "作者关闭了 CurseForge 第三方分发"
        } else if self.download_url.as_deref().is_none_or(str::is_empty) {
            "CurseForge 未提供下载地址"
        } else {
            "无法确认下载地址的来源"
        }
    }

    fn artifact_url(&self, project: &Project) -> Option<&str> {
        if project.allow_mod_distribution == Some(false)
            || self.is_available == Some(false)
            || self.is_early_access_content
        {
            return None;
        }
        self.download_url
            .as_deref()
            .filter(|url| https_on(url, "forgecdn.net"))
    }

    fn dependencies(&self) -> Vec<ResourceDependency> {
        self.dependencies
            .iter()
            .filter_map(|dep| {
                let kind = match dep.relation_type {
                    1 => DependencyKind::Embedded,
                    2 => DependencyKind::Optional,
                    3 => DependencyKind::Required,
                    5 => DependencyKind::Incompatible,
                    _ => return None,
                };
                Some(ResourceDependency {
                    project_id: Some(dep.mod_id.to_string()),
                    file_id: None,
                    kind,
                })
            })
            .collect()
    }

    fn catalog_entry(self, project: &Project, selected_game: &str) -> ResourceFile {
        let availability = if self.url(project).is_none() {
            Availability::SourceRestricted
        } else if self.sha1().is_none()
            || (project.class_id == Some(4471)
                && !self.file_name.to_ascii_lowercase().ends_with(".zip"))
        {
            Availability::NotAdapted
        } else {
            Availability::CompatibilityUnknown
        };
        let release_channel = match self.release_type {
            1 => Some("release".into()),
            2 => Some("beta".into()),
            3 => Some("alpha".into()),
            _ => None,
        };
        let mut game_versions: Vec<_> = self
            .game_versions
            .iter()
            .filter(|tag| tag.as_str() == selected_game || version_tag(tag))
            .cloned()
            .collect();
        game_versions.sort_unstable();
        game_versions.dedup();
        ResourceFile {
            source_id: SOURCE_ID.into(),
            project_id: self.mod_id.to_string(),
            version_id: self.id.to_string(),
            file_id: self.id.to_string(),
            version_number: None,
            checksum: self.sha1().map(|value| ResourceChecksum {
                algorithm: "sha1".into(),
                value: value.into(),
            }),
            loaders: self.loaders(),
            dependencies: self.dependencies(),
            file_name: self.file_name,
            version_name: Some(self.display_name),
            published_at: Some(self.file_date),
            downloads: Some(self.download_count),
            game_versions,
            release_channel,
            size_bytes: Some(self.file_length),
            availability,
        }
    }

    pub(crate) fn resolve(&self, project: &Project) -> Result<ResolvedFile, CommandError> {
        if self.is_server_pack {
            return Err(error(Failure::NotAdapted, "请选择客户端发行版。"));
        }
        self.resolve_artifact(project)
    }

    fn resolve_artifact(&self, project: &Project) -> Result<ResolvedFile, CommandError> {
        let url = self.artifact_url(project).ok_or_else(|| {
            error(
                Failure::SourceRestricted,
                format!(
                    "「{}」的 {} 暂时无法自动下载。{}。",
                    project.name,
                    self.file_name,
                    self.blocked_reason(project)
                ),
            )
        })?;
        let sha1 = self.sha1().ok_or_else(|| {
            error(
                Failure::NotAdapted,
                format!("CurseForge 文件 {} 缺少可验证的 SHA-1。", self.file_name),
            )
        })?;
        Ok(ResolvedFile {
            project_icon: project.logo.as_ref().map(|logo| logo.thumbnail_url.clone()),
            version_id: self.id.to_string(),
            url: url.into(),
            file_name: self.file_name.clone(),
            sha1: sha1.into(),
            size: self.file_length,
            loaders: self.loaders(),
            dependencies: self.dependencies(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release() -> File {
        serde_json::from_value(json!({
            "id": 100, "modId": 42, "fileName": "example-1.0.zip",
            "displayName": "Example 1.0", "releaseType": 2,
            "fileDate": "2026-10-28T10:00:00Z", "fileLength": 1024, "downloadCount": 15,
            "downloadUrl": "https://edge.forgecdn.net/files/100/example-1.0.zip",
            "gameVersions": ["1.20.1", "Fabric", "Client"],
            "hashes": [{"algo": 1, "value": "0123456789012345678901234567890123456789"}]
        }))
        .unwrap()
    }

    fn project(allow: bool) -> Project {
        serde_json::from_value(json!({
            "id": 42, "classId": 12, "name": "Example", "slug": "example", "summary": "",
            "downloadCount": 1000, "dateModified": "2026-10-28T10:00:00Z",
            "allowModDistribution": allow, "links": {}
        }))
        .unwrap()
    }

    #[test]
    fn server_artifact_requires_an_explicit_association_and_honors_distribution() {
        let mut file = release();
        assert_eq!(file.server_id(), None);
        file.server_pack_file_id = Some(300);
        assert_eq!(file.server_id(), Some(300));
        file.id = 300;
        file.is_server_pack = true;
        assert_eq!(file.server_id(), Some(300));
        assert!(file.resolve_artifact(&project(true)).is_ok());
        assert!(file.resolve_artifact(&project(false)).is_err());
        assert!(file.resolve(&project(true)).is_err());
    }

    #[test]
    fn bukkit_class_is_not_a_modloader_and_exact_game_and_platform_still_matter() {
        let scope = CatalogScope::server(Some("paper")).unwrap();
        assert_eq!(scope.class(Category::Mod).unwrap(), 5);
        assert_eq!(
            CatalogScope::server(Some("fabric"))
                .unwrap()
                .class(Category::Mod)
                .unwrap(),
            6
        );
        let mut f = release();
        f.file_name = "myplugin.jar".into();
        f.game_versions = vec!["1.20.1".into()];
        assert!(scope.matches(&f, "1.20.1", Some("paper")));
        assert!(!scope.matches(&f, "1.21", Some("paper")));
        f.game_versions.push("Paper".into());
        assert!(!scope.matches(&f, "1.20.1", Some("bukkit")));
        f.game_versions.pop();
        f.game_versions.push("Fabric".into());
        assert!(!scope.matches(&f, "1.20.1", Some("paper")));
    }

    #[test]
    fn server_data_packs_reuse_the_player_class_without_a_mod_loader_constraint() {
        let scope = CatalogScope::server(Some("datapack")).unwrap();
        assert_eq!(
            scope.class(Category::Mod).unwrap(),
            class_id(Category::DataPack).unwrap()
        );
        assert!(!scope.uses_mod_loader());
        let mut file = release();
        file.file_name = "world.ZIP".into();
        file.game_versions = vec!["1.20.1".into()];
        assert!(scope.matches(&file, "1.20.1", Some("datapack")));
        assert!(!scope.matches(&file, "1.21.1", Some("datapack")));
        file.is_server_pack = true;
        assert!(!scope.matches(&file, "1.20.1", Some("datapack")));
        file.is_server_pack = false;
        file.file_name = "mod.jar".into();
        assert!(!scope.matches(&file, "1.20.1", Some("datapack")));
    }

    #[test]
    fn server_mod_files_exclude_client_only_and_non_jars() {
        let mut file = release();
        file.file_name = "example.jar".into();
        assert!(!file.server_mod_candidate());
        file.game_versions.push("Server".into());
        assert!(file.server_mod_candidate());
        file.file_name = "example.zip".into();
        assert!(!file.server_mod_candidate());
    }

    #[test]
    fn an_authors_opt_out_is_honored_even_if_file_metadata_contains_a_url() {
        let denied = project(false);
        let file = release();
        assert!(file.resolve(&denied).is_err());
        let listed = file.catalog_entry(&denied, "1.20.1");
        assert_eq!(listed.availability, Availability::SourceRestricted);
        assert_eq!(listed.release_channel.as_deref(), Some("beta"));
        assert_eq!(listed.game_versions, ["1.20.1"]);
        assert!(release().resolve(&project(true)).is_ok());
    }

    #[test]
    fn missing_sha1_keeps_the_release_visible_but_uninstallable() {
        let allowed = project(true);
        let mut file = release();
        file.hashes.clear();
        assert!(file.resolve(&allowed).is_err());
        let listed = file.catalog_entry(&allowed, "1.20.1");
        assert_eq!(listed.availability, Availability::NotAdapted);
        assert!(listed.checksum.is_none());
    }
}
