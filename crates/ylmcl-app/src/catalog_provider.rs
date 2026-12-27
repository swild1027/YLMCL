//! Catalog discovery is not an install authorization. Preserve provider identity and only
//! expose file acquisition where that provider can bind a selected version to its bytes.
use futures_util::{stream, StreamExt};
use reqwest::{Client, Url};
use serde_json::Value;
use std::{sync::OnceLock, time::Duration};
use ylmcl_contract::{
    AcquisitionCategory as Kind, CatalogPackRelease, CommandError, ErrorCode, PageInfo,
    PageRequest, ResourceProject, ResourceQuery, ResourceQueryResult, ResourceSource,
    PAGE_LIMIT_MAX,
};

use crate::{metadata, AppService};

const HANGAR: &str = "https://hangar.papermc.io/";
const FTB: &str = "https://api.feed-the-beast.com/v1/modpacks/public/";
const GTNH_HISTORY: &str = "https://www.gtnewhorizons.com/version-history/";
const GTNH_HOST: &str = "downloads.gtnewhorizons.com";
const GTNH_WIKI: &str = "https://www.mcmod.cn/modpack/00001.html";
const TECHNIC_API: &str = "https://api.technicpack.net/";
const ATL_PUBLIC: &str = "https://api.atlauncher.com/v2/graphql";
const SPIGET: &str = "https://api.spiget.org/v2/";
const SNAPSHOT_LIMIT: usize = 400;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum CatalogProvider {
    Modrinth,
    CurseForge,
    Hangar,
    Ftb,
    Technic,
    AtLauncher,
    Spigot,
    Gtnh,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcquisitionCapability {
    ManagedInstall,
    VerifiedFile,
    NativePack,
    VisitProject,
}

struct Adapter {
    id: &'static str,
    label: &'static str,
    issuer: &'static str,
    home: &'static str,
    acquisition: AcquisitionCapability,
}

const STANDARD: &[CatalogProvider] = &[CatalogProvider::Modrinth, CatalogProvider::CurseForge];
const PACKS: &[CatalogProvider] = &[
    CatalogProvider::Modrinth,
    CatalogProvider::CurseForge,
    CatalogProvider::Ftb,
    CatalogProvider::Technic,
    CatalogProvider::AtLauncher,
    CatalogProvider::Gtnh,
];
const PLUGINS: &[CatalogProvider] = &[CatalogProvider::Hangar, CatalogProvider::Spigot];
pub const SERVER_PACK_PROVIDERS: &[CatalogProvider] = STANDARD;
pub const SERVER_EXTENSION_PROVIDERS: &[CatalogProvider] = &[
    CatalogProvider::Modrinth,
    CatalogProvider::CurseForge,
    CatalogProvider::Hangar,
    CatalogProvider::Spigot,
];

impl CatalogProvider {
    fn adapter(self) -> Adapter {
        use AcquisitionCapability::*;
        use CatalogProvider::*;
        let (id, label, issuer, home, acquisition) = match self {
            Modrinth => (
                "modrinth-v2",
                "Modrinth",
                "Modrinth",
                "https://modrinth.com/",
                ManagedInstall,
            ),
            CurseForge => (
                "curseforge-v1",
                "CurseForge",
                "CurseForge",
                "https://www.curseforge.com/",
                ManagedInstall,
            ),
            Hangar => (
                "hangar",
                "Hangar",
                "PaperMC Hangar 官方目录",
                HANGAR,
                VerifiedFile,
            ),
            Ftb => (
                "ftb",
                "FTB",
                "Feed The Beast 官方目录",
                "https://www.feed-the-beast.com/modpacks",
                NativePack,
            ),
            Technic => (
                "technic",
                "Technic",
                "Technic Platform 官方目录",
                "https://www.technicpack.net/modpacks",
                NativePack,
            ),
            AtLauncher => (
                "atlauncher",
                "ATLauncher",
                "ATLauncher 官方目录",
                "https://www.atlauncher.com/packs",
                NativePack,
            ),
            Spigot => (
                "spigotmc",
                "SpigotMC",
                "Spiget 第三方索引；文件由 SpigotMC 或作者交付",
                "https://www.spigotmc.org/resources/",
                VisitProject,
            ),
            Gtnh => (
                "gtnh",
                "GTNH 官方",
                "GregTech: New Horizons 官方发布站",
                GTNH_HISTORY,
                NativePack,
            ),
        };
        Adapter {
            id,
            label,
            issuer,
            home,
            acquisition,
        }
    }

    pub fn id(self) -> &'static str {
        self.adapter().id
    }
    pub fn label(self) -> &'static str {
        self.adapter().label
    }
    pub fn provenance(self) -> &'static str {
        self.adapter().issuer
    }
    pub fn website(self) -> &'static str {
        self.adapter().home
    }
    pub fn acquisition(self) -> AcquisitionCapability {
        self.adapter().acquisition
    }

    pub fn find(id: &str) -> Option<Self> {
        PACKS.iter().chain(PLUGINS).copied().find(|p| p.id() == id)
    }

    pub fn for_category(kind: Kind, plugins: bool) -> &'static [Self] {
        if plugins {
            PLUGINS
        } else if kind == Kind::Modpack {
            PACKS
        } else {
            STANDARD
        }
    }

    pub fn legacy(self) -> Option<ResourceSource> {
        match self {
            Self::Modrinth => Some(ResourceSource::Modrinth),
            Self::CurseForge => Some(ResourceSource::CurseForge),
            _ => None,
        }
    }

    pub fn supports_server_extension(self, loader: &str) -> bool {
        match self {
            Self::Hangar => loader == "paper",
            Self::Spigot => matches!(loader, "paper" | "spigot" | "bukkit"),
            _ => self.legacy().is_some(),
        }
    }

    /// Providers with a fixed page index or a bounded snapshot must not receive a moving page size.
    pub fn fixed_page(self) -> Option<u32> {
        match self {
            Self::Spigot | Self::Technic | Self::AtLauncher => Some(20),
            Self::Ftb => Some(8),
            Self::Gtnh => Some(1),
            _ => None,
        }
    }

    pub fn project_link(self, project: &ResourceProject) -> Option<String> {
        if project.source_id != self.id() {
            return None;
        }
        let project_host = match self {
            Self::Hangar => "hangar.papermc.io",
            Self::Ftb => "www.feed-the-beast.com",
            Self::Technic => "www.technicpack.net",
            Self::AtLauncher => "www.atlauncher.com",
            Self::Spigot => "www.spigotmc.org",
            Self::Gtnh => "www.gtnewhorizons.com",
            _ => return None,
        };
        checked_url(project.project_url.as_deref()?, project_host).map(Into::into)
    }

    /// Convert desired runway to the provider's actual page dialect. Only the adapter
    /// owns its fixed page size or upstream result window.
    pub fn request_page(self, offset: u32, desired: u32) -> Option<PageRequest> {
        let mut limit = self.fixed_page().unwrap_or(desired).min(PAGE_LIMIT_MAX);
        if self == Self::CurseForge {
            limit = limit.min(10_000u32.saturating_sub(offset));
        }
        (limit != 0).then_some(PageRequest { offset, limit })
    }

    pub fn page_ceiling_reached(self, page: PageInfo) -> bool {
        self == Self::CurseForge
            && page.has_more
            && page.offset.saturating_add(page.limit) >= 10_000
    }
}

#[derive(Clone)]
pub struct CatalogQuery {
    pub category: Kind,
    pub plugins: bool,
    pub search: String,
    pub game_version: Option<String>,
    pub loader: Option<String>,
    pub page: PageRequest,
}

#[derive(Clone, Debug)]
pub struct CatalogRelease {
    pub label: String,
    pub address: String,
    pub manages_download: bool,
    pub install: Option<CatalogPackRelease>,
}

fn blocked(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::NetworkFailed, message)
}

fn unavailable(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::LinkRequiresAction, message)
}

fn checked_url(raw: &str, host: &str) -> Option<Url> {
    let u = Url::parse(raw).ok()?;
    (u.scheme() == "https"
        && u.host_str() == Some(host)
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none())
    .then_some(u)
}

pub(crate) fn endpoint(base: &str, parts: &[&str]) -> Url {
    let mut url = Url::parse(base).expect("constant catalog endpoint");
    url.path_segments_mut()
        .expect("HTTPS catalog endpoint")
        .pop_if_empty()
        .extend(parts);
    url
}

fn client() -> Result<&'static Client, CommandError> {
    static HTTP: OnceLock<Result<Client, String>> = OnceLock::new();
    HTTP.get_or_init(|| {
        crate::service::transport::http_builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(9))
            .user_agent("YLMCL/0.2 (https://github.com/Swild1029/YLMCL)")
            .build()
            .map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(|error| blocked(error.clone()))
}

pub(crate) async fn get_bytes(url: Url) -> Result<Vec<u8>, CommandError> {
    let doc = metadata::fetch_document(client()?, url.as_str()).await?;
    if !doc.status.is_success() {
        return Err(blocked(format!(
            "目录服务返回 HTTP {}，可访问来源网页。",
            doc.status.as_u16()
        )));
    }
    Ok(doc.bytes)
}

pub(crate) async fn get(url: Url) -> Result<Value, CommandError> {
    serde_json::from_slice(&get_bytes(url).await?)
        .map_err(|_| blocked("来源没有返回可读的目录数据。"))
}

fn array<'a>(value: &'a Value, field: &str) -> Result<&'a Vec<Value>, CommandError> {
    value
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| blocked("来源返回了未知的目录结构。"))
}

fn string<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field)?.as_str().filter(|s| !s.trim().is_empty())
}

pub(crate) fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && !matches!(s, "." | "..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+'))
}

fn summary(raw: Option<&str>) -> Option<String> {
    raw.map(|text| {
        text.lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#') && *s != "---")
            .take(3)
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(360)
            .collect::<String>()
    })
    .filter(|s| !s.is_empty())
}

fn project(provider: CatalogProvider, id: String, title: &str, link: Url) -> ResourceProject {
    ResourceProject {
        source_id: provider.id().into(),
        project_id: id,
        title: title.chars().take(160).collect(),
        localized_title: None,
        icon_url: None,
        project_url: Some(link.into()),
        mcmod_url: None,
        downloads: None,
        updated_at: None,
        summary: None,
        game_versions: Vec::new(),
        loaders: Vec::new(),
        categories: Vec::new(),
    }
}

fn enrich(row: &mut ResourceProject) {
    // The project's README explicitly links these exact platform projects.
    let identity = (row.source_id.as_str(), row.project_id.as_str());
    if matches!(
        identity,
        ("gtnh", "gt-new-horizons") | ("technic", "677387") | ("curseforge-v1", "252507")
    ) {
        row.localized_title = Some("格雷科技：新视野".into());
        row.mcmod_url = Some(GTNH_WIKI.into());
    }
}

/// Map attested distribution IDs, not titles. No catalog hit can use membership
/// of a work to inherit another edition's versions, files, or permissions.
pub fn canonical_work(row: &ResourceProject) -> Option<&'static str> {
    match (row.source_id.as_str(), row.project_id.as_str()) {
        ("gtnh", "gt-new-horizons") | ("technic", "677387") | ("curseforge-v1", "252507") => {
            Some("gtnh:gt-new-horizons")
        }
        ("modrinth-v2", "AANobbMI") | ("curseforge-v1", "394468") => Some("mod:sodium"),
        ("modrinth-v2", "YL57xq9U") | ("curseforge-v1", "455508") => Some("mod:iris"),
        ("modrinth-v2", "P1OZGk5p") | ("spigotmc", "19254") => Some("plugin:viaversion"),
        ("hangar", id)
            if id.eq_ignore_ascii_case("ViaVersion")
                && row.project_url.as_deref().is_some_and(|url| {
                    url.eq_ignore_ascii_case("https://hangar.papermc.io/ViaVersion/ViaVersion")
                }) =>
        {
            Some("plugin:viaversion")
        }
        _ => None,
    }
}

fn filtered(mut items: Vec<ResourceProject>, query: &CatalogQuery) -> Vec<ResourceProject> {
    if let Some(version) = &query.game_version {
        // No metadata is not evidence that the project matches a hard selected filter.
        items.retain(|row| row.game_versions.contains(version));
    }
    if let Some(loader) = &query.loader {
        items.retain(|row| row.loaders.iter().any(|l| l.eq_ignore_ascii_case(loader)));
    }
    for row in &mut items {
        enrich(row);
    }
    items
}

fn response(
    query: &CatalogQuery,
    items: Vec<ResourceProject>,
    total: Option<u64>,
    more: bool,
    empty: Option<&str>,
) -> ResourceQueryResult {
    let empty_reason = items
        .is_empty()
        .then(|| empty.unwrap_or("没有匹配当前条件的项目。").to_owned());
    ResourceQueryResult {
        category: query.category,
        page: PageInfo {
            offset: query.page.offset,
            limit: query.page.limit,
            total,
            has_more: more,
        },
        items,
        empty_reason,
    }
}

fn local(
    query: &CatalogQuery,
    items: Vec<ResourceProject>,
    empty: Option<&str>,
) -> ResourceQueryResult {
    let items = filtered(items, query);
    let total = items.len();
    let offset = query.page.offset as usize;
    let limit = query.page.limit as usize;
    response(
        query,
        items.into_iter().skip(offset).take(limit).collect(),
        Some(total as u64),
        total > offset.saturating_add(limit),
        empty,
    )
}

impl AppService {
    /// Same adapter boundary for the server catalog, but retain server-specific
    /// filter and companion-file semantics of the existing managed sources.
    pub async fn search_server_catalog_provider(
        &self,
        provider: CatalogProvider,
        mut query: CatalogQuery,
    ) -> Result<ResourceQueryResult, CommandError> {
        if query.search.chars().take(161).count() > 160 {
            return Err(CommandError::invalid_argument("搜索词最多 160 个字符。"));
        }
        if query.category == Kind::Modpack {
            let source = provider
                .legacy()
                .ok_or_else(|| blocked("该来源没有可用的服务端整合包入口。"))?;
            return self
                .search_server_packs(ResourceQuery {
                    source,
                    category: query.category,
                    search: query.search,
                    game_version: query.game_version,
                    loader: None,
                    page: query.page,
                })
                .await;
        }
        if !query
            .loader
            .as_deref()
            .is_some_and(|loader| provider.supports_server_extension(loader))
        {
            return Err(blocked("该来源不提供当前加载器的服务端资源。"));
        }
        if let Some(source) = provider.legacy() {
            return self
                .search_server_extensions(ResourceQuery {
                    source,
                    category: query.category,
                    search: query.search,
                    game_version: query.game_version,
                    loader: query.loader,
                    page: query.page,
                })
                .await;
        }
        // Spiget describes Bukkit/Spigot-family plugins, but has no per-loader field.
        if provider == CatalogProvider::Spigot {
            query.loader = None;
        }
        self.search_catalog_provider(provider, query).await
    }

    pub async fn search_catalog_provider(
        &self,
        provider: CatalogProvider,
        query: CatalogQuery,
    ) -> Result<ResourceQueryResult, CommandError> {
        query.page.validate()?;
        if query.search.chars().take(161).count() > 160 {
            return Err(CommandError::invalid_argument("搜索词最多 160 个字符。"));
        }
        if !CatalogProvider::for_category(query.category, query.plugins).contains(&provider) {
            return Err(CommandError::invalid_argument("该来源不提供此资源类别。"));
        }
        if let Some(source) = provider.legacy() {
            let mut result = self
                .search_resources(ResourceQuery {
                    source,
                    category: query.category,
                    search: query.search,
                    game_version: query.game_version,
                    loader: query.loader,
                    page: query.page,
                })
                .await?;
            for row in &mut result.items {
                enrich(row);
            }
            return Ok(result);
        }
        match provider {
            CatalogProvider::Hangar => hangar(&query).await,
            CatalogProvider::Spigot => spigot(&query).await,
            CatalogProvider::Ftb => ftb(&query).await,
            CatalogProvider::Technic => technic(&query).await,
            CatalogProvider::AtLauncher => atlauncher(&query).await,
            CatalogProvider::Gtnh => Ok(gtnh(&query)),
            _ => unreachable!("legacy providers handled above"),
        }
    }

    pub async fn catalog_releases(
        &self,
        provider: CatalogProvider,
        project: &ResourceProject,
    ) -> Result<Vec<CatalogRelease>, CommandError> {
        if provider.project_link(project).is_none() {
            return Err(CommandError::invalid_argument("项目与所选来源不匹配。"));
        }
        match provider {
            CatalogProvider::Hangar => hangar_releases(&project.project_id).await,
            CatalogProvider::Ftb => ftb_releases(&project.project_id).await,
            CatalogProvider::AtLauncher => atl_releases(&project.project_id).await,
            CatalogProvider::Technic => {
                let address = provider
                    .project_link(project)
                    .ok_or_else(|| blocked("Technic 项目地址缺失。"))?;
                let link = Url::parse(&address).map_err(|_| blocked("Technic 项目地址无效。"))?;
                let slug = link
                    .path_segments()
                    .and_then(Iterator::last)
                    .and_then(|last| last.rsplit_once('.'))
                    .filter(|(s, id)| identifier(s) && *id == project.project_id)
                    .map(|(slug, _)| slug)
                    .ok_or_else(|| blocked("Technic 项目地址与 ID 不匹配。"))?;
                Ok(crate::catalog_install::technic_builds(slug)
                    .await?
                    .into_iter()
                    .map(|build| CatalogRelease {
                        label: build.clone(),
                        address: address.clone(),
                        manages_download: false,
                        install: Some(CatalogPackRelease::Technic {
                            slug: slug.into(),
                            build,
                        }),
                    })
                    .collect())
            }
            CatalogProvider::Gtnh => {
                let html = get_bytes(Url::parse(GTNH_HISTORY).expect("constant URL")).await?;
                let html = std::str::from_utf8(&html)
                    .map_err(|_| blocked("GTNH 发布目录格式无法读取。"))?;
                let releases = gtnh_releases(html);
                if releases.is_empty() {
                    return Err(blocked("GTNH 发布目录没有可识别的客户端 ZIP，请查看官网。"));
                }
                Ok(releases)
            }
            _ => Ok(Vec::new()),
        }
    }
}

fn known_tags(row: &mut ResourceProject, platforms: Option<&Value>) {
    if let Some(platforms) = platforms.and_then(Value::as_object) {
        for (platform, versions) in platforms {
            row.loaders.push(platform.to_ascii_lowercase());
            if let Some(versions) = versions.as_array() {
                row.game_versions.extend(
                    versions
                        .iter()
                        .filter_map(Value::as_str)
                        .take(80)
                        .map(str::to_owned),
                );
            }
        }
        row.game_versions.sort_unstable();
        row.game_versions.dedup();
    }
}

fn hangar_row(v: &Value) -> Option<ResourceProject> {
    let ns = v.get("namespace")?;
    let slug = string(ns, "slug").filter(|s| identifier(s))?;
    let owner = string(ns, "owner").filter(|s| identifier(s))?;
    let mut row = project(
        CatalogProvider::Hangar,
        slug.into(),
        string(v, "name")?,
        endpoint(HANGAR, &[owner, slug]),
    );
    row.summary = summary(string(v, "description"));
    row.downloads = v.pointer("/stats/downloads").and_then(Value::as_u64);
    row.updated_at = string(v, "lastUpdated").map(str::to_owned);
    row.icon_url = string(v, "avatarUrl")
        .and_then(|u| checked_url(u, "hangarcdn.papermc.io"))
        .map(Into::into);
    known_tags(&mut row, v.get("supportedPlatforms"));
    Some(row)
}

async fn hangar(query: &CatalogQuery) -> Result<ResourceQueryResult, CommandError> {
    let mut url = endpoint(HANGAR, &["api", "v1", "projects"]);
    url.query_pairs_mut()
        .append_pair("limit", &query.page.limit.to_string())
        .append_pair("offset", &query.page.offset.to_string());
    if !query.search.trim().is_empty() {
        url.query_pairs_mut().append_pair("q", query.search.trim());
    }
    let value = get(url).await?;
    let total = value
        .pointer("/pagination/count")
        .and_then(Value::as_u64)
        .ok_or_else(|| blocked("Hangar 缺少分页信息。"))?;
    if value.pointer("/pagination/offset").and_then(Value::as_u64) != Some(query.page.offset.into())
    {
        return Err(blocked("Hangar 返回了不同的分页位置。"));
    }
    let raw = array(&value, "result")?;
    let more =
        !raw.is_empty() && total > u64::from(query.page.offset) + u64::from(query.page.limit);
    let items = filtered(
        raw.iter()
            .take(query.page.limit as usize)
            .filter_map(hangar_row)
            .collect(),
        query,
    );
    Ok(response(query, items, Some(total), more, None))
}

fn spigot_row(v: &Value) -> Option<ResourceProject> {
    let id = v.get("id")?.as_u64()?.to_string();
    let mut row = project(
        CatalogProvider::Spigot,
        id.clone(),
        string(v, "name")?,
        endpoint("https://www.spigotmc.org/", &["resources", &id]),
    );
    let notice = if v.get("premium").and_then(Value::as_bool) == Some(true) {
        "付费资源 · 在 SpigotMC 获取"
    } else if v.get("external").and_then(Value::as_bool) == Some(true) {
        "作者站外托管 · 在 SpigotMC 查看"
    } else {
        "在 SpigotMC 获取，不由 Spiget 交付"
    };
    row.summary = Some(match summary(string(v, "tag")) {
        Some(tag) => format!("{notice} · {tag}"),
        None => notice.to_owned(),
    });
    row.downloads = v.get("downloads").and_then(Value::as_u64);
    if let Some(list) = v.get("testedVersions").and_then(Value::as_array) {
        row.game_versions.extend(
            list.iter()
                .filter_map(Value::as_str)
                .take(80)
                .map(str::to_owned),
        );
    }
    Some(row)
}

async fn spigot(query: &CatalogQuery) -> Result<ResourceQueryResult, CommandError> {
    let mut url = if query.search.trim().is_empty() {
        endpoint(SPIGET, &["resources"])
    } else {
        endpoint(SPIGET, &["search", "resources", query.search.trim()])
    };
    url.query_pairs_mut()
        .append_pair("size", &query.page.limit.to_string())
        .append_pair(
            "page",
            &(query.page.offset / query.page.limit + 1).to_string(),
        )
        .append_pair(
            "fields",
            "id,name,tag,downloads,testedVersions,premium,external",
        );
    let value = get(url).await?;
    let raw = value
        .as_array()
        .ok_or_else(|| blocked("Spiget 缺少检索结果。"))?;
    let items = filtered(
        raw.iter()
            .take(query.page.limit as usize)
            .filter_map(spigot_row)
            .collect(),
        query,
    );
    Ok(response(
        query,
        items,
        None,
        raw.len() == query.page.limit as usize,
        None,
    ))
}

async fn ftb(query: &CatalogQuery) -> Result<ResourceQueryResult, CommandError> {
    let count = query.page.limit.min(12).to_string();
    let url = if query.search.trim().is_empty() {
        endpoint(FTB, &["modpack", "popular", "installs", &count])
    } else {
        let mut u = endpoint(FTB, &["modpack", "search", &count]);
        u.query_pairs_mut().append_pair("term", query.search.trim());
        u
    };
    let data = get(url).await?;
    let ids: Vec<_> = array(&data, "packs")?
        .iter()
        .filter_map(Value::as_u64)
        .take(12)
        .collect();
    let mut replies: Vec<_> =
        stream::iter(ids.into_iter().enumerate().map(|(rank, id)| async move {
            let value = get(endpoint(FTB, &["modpack", &id.to_string()])).await?;
            ftb_row(id, &value)
                .map(|row| (rank, row))
                .ok_or_else(|| blocked("FTB 项目资料与搜索结果不匹配。"))
        }))
        .buffer_unordered(4)
        .collect()
        .await;
    if !replies.is_empty() && replies.iter().all(Result::is_err) {
        return Err(replies.swap_remove(0).unwrap_err());
    }
    let mut items: Vec<_> = replies.into_iter().filter_map(Result::ok).collect();
    items.sort_unstable_by_key(|(rank, _)| *rank);
    Ok(local(
        query,
        items.into_iter().map(|(_, row)| row).collect(),
        Some("FTB 的首批结果没有匹配当前条件的项目。"),
    ))
}

async fn ftb_releases(project: &str) -> Result<Vec<CatalogRelease>, CommandError> {
    let id = project
        .parse::<u64>()
        .map_err(|_| CommandError::invalid_argument("无效的 FTB 项目编号。"))?;
    let v = get(endpoint(FTB, &["modpack", project])).await?;
    if v.get("id").and_then(Value::as_u64) != Some(id) {
        return Err(blocked("FTB 返回了不同的项目。"));
    }
    let mut rows: Vec<_> = array(&v, "versions")?
        .iter()
        .filter_map(|release| {
            let version = release.get("id")?.as_u64()?;
            let name = string(release, "name")?;
            let channel = string(release, "type").unwrap_or("未标记");
            Some((
                version,
                CatalogRelease {
                    label: format!("{name} · {channel}"),
                    address: endpoint(FTB, &["modpack", project, &version.to_string()]).into(),
                    manages_download: true,
                    install: Some(CatalogPackRelease::Ftb {
                        project: id,
                        release: version,
                    }),
                },
            ))
        })
        .collect();
    rows.sort_unstable_by_key(|(version, _)| std::cmp::Reverse(*version));
    Ok(rows
        .into_iter()
        .take(24)
        .map(|(_, release)| release)
        .collect())
}

pub(crate) async fn ftb_manifest(url: &Url) -> Result<Option<(Vec<u8>, String)>, CommandError> {
    if url.host_str() != Some("api.feed-the-beast.com") {
        return Ok(None);
    }
    let parts: Vec<_> = url.path_segments().into_iter().flatten().collect();
    let ["v1", "modpacks", "public", "modpack", pack, ver] = parts.as_slice() else {
        return Err(unavailable("请选择具体的 FTB 项目版本。"));
    };
    let (pack, ver) = (pack.parse::<u64>().ok(), ver.parse::<u64>().ok());
    if checked_url(url.as_str(), "api.feed-the-beast.com").is_none()
        || url.fragment().is_some()
        || url.query().is_some()
        || pack.is_none()
        || ver.is_none()
    {
        return Err(unavailable("FTB 版本地址无效。"));
    }
    // Explicitly selected manifests can be several MiB and are not a latency-sensitive
    // discovery call. Keep the existing bounded reader and a longer per-request deadline.
    let body = metadata::fetch_request(
        client()?.get(url.clone()).timeout(Duration::from_secs(30)),
        "FTB selected version manifest",
    )
    .await?;
    if !body.status.is_success() {
        return Err(blocked(format!(
            "FTB 版本清单返回 HTTP {}。",
            body.status.as_u16()
        )));
    }
    let bytes = body.bytes;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| blocked("FTB 没有返回 JSON 版本清单。"))?;
    if string(&value, "status") != Some("success")
        || value.get("parent").and_then(Value::as_u64) != pack
        || value.get("id").and_then(Value::as_u64) != ver
        || value.get("files").and_then(Value::as_array).is_none()
    {
        return Err(blocked("FTB 返回的清单与所选项目或版本不匹配。"));
    }
    Ok(Some((
        bytes,
        format!("FTB-{}-{}.json", pack.unwrap(), ver.unwrap()),
    )))
}

fn ftb_row(id: u64, v: &Value) -> Option<ResourceProject> {
    if v.get("id")?.as_u64()? != id {
        return None;
    }
    let slug = string(v, "slug").filter(|s| identifier(s))?;
    let mut row = project(
        CatalogProvider::Ftb,
        id.to_string(),
        string(v, "name")?,
        endpoint(
            "https://www.feed-the-beast.com/",
            &["modpacks", &format!("{id}-{slug}")],
        ),
    );
    row.summary = summary(string(v, "synopsis").or_else(|| string(v, "description")));
    for version in v
        .get("versions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .rev()
        .take(25)
    {
        for target in version
            .get("targets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if string(target, "name") == Some("minecraft") {
                if let Some(v) = string(target, "version") {
                    row.game_versions.push(v.into());
                }
            } else if string(target, "type") == Some("modloader") {
                if let Some(v) = string(target, "name") {
                    row.loaders.push(v.into());
                }
            }
        }
    }
    row.game_versions.sort_unstable();
    row.game_versions.dedup();
    row.loaders.sort_unstable();
    row.loaders.dedup();
    Some(row)
}

fn technic_row(v: &Value) -> Option<ResourceProject> {
    let id = string(v, "id")?.parse::<u64>().ok()?.to_string();
    let slug = string(v, "slug").filter(|s| identifier(s))?;
    let mut row = project(
        CatalogProvider::Technic,
        id.clone(),
        string(v, "name")?,
        endpoint(
            "https://www.technicpack.net/",
            &["modpack", &format!("{slug}.{id}")],
        ),
    );
    row.icon_url = string(v, "iconUrl")
        .and_then(|u| checked_url(u, "cdn.technicpack.net"))
        .map(Into::into);
    row.summary = Some("在 Technic 查看整合包版本和安装方式。".into());
    Some(row)
}

async fn technic(query: &CatalogQuery) -> Result<ResourceQueryResult, CommandError> {
    if query.search.trim().is_empty() {
        return Ok(local(
            query,
            Vec::new(),
            Some("输入整合包名称搜索 Technic。"),
        ));
    }
    let mut url = endpoint(TECHNIC_API, &["search"]);
    // LauncherV3 documents build 999 for public development access to this API dialect.
    url.query_pairs_mut()
        .append_pair("build", "999")
        .append_pair("q", query.search.trim());
    let value = get(url).await?;
    Ok(local(
        query,
        array(&value, "modpacks")?
            .iter()
            .take(SNAPSHOT_LIMIT)
            .filter_map(technic_row)
            .collect(),
        Some("Technic 搜索未提供符合当前筛选条件的项目。可在无版本筛选时搜索。"),
    ))
}

fn atl_row(v: &Value) -> Option<ResourceProject> {
    let slug = ["safeName", "safename", "safe_name"]
        .into_iter()
        .find_map(|k| string(v, k))
        .filter(|s| identifier(s))?;
    let mut row = project(
        CatalogProvider::AtLauncher,
        slug.into(),
        string(v, "name")?,
        endpoint("https://www.atlauncher.com/", &["pack", slug]),
    );
    row.summary = v
        .pointer("/latestVersion/version")
        .and_then(Value::as_str)
        .map(|version| format!("ATLauncher 目录版本：{version}"));
    if let Some(game) = v
        .pointer("/latestVersion/minecraftVersion")
        .and_then(Value::as_str)
    {
        row.game_versions.push(game.into());
    }
    for version in v
        .get("versions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(40)
    {
        if let Some(game) = ["minecraft", "minecraftVersion", "minecraft_version"]
            .into_iter()
            .find_map(|k| string(version, k))
        {
            row.game_versions.push(game.into());
        }
    }
    Some(row)
}

async fn atlauncher(query: &CatalogQuery) -> Result<ResourceQueryResult, CommandError> {
    const TOP: &str = "query { packs(first: 40) { id name safeName latestVersion { version minecraftVersion } } }";
    const SEARCH: &str = "query Search($term: String!) { searchPacks(first: 40, query: $term, field: NAME) { id name safeName latestVersion { version minecraftVersion } } }";
    let term = query.search.trim();
    let (document, path) = if term.is_empty() {
        (serde_json::json!({"query": TOP}), "/data/packs")
    } else {
        (
            serde_json::json!({"query": SEARCH, "variables": {"term": term}}),
            "/data/searchPacks",
        )
    };
    let request = client()?.post(ATL_PUBLIC).json(&document);
    let response = metadata::fetch_request(request, "ATLauncher public GraphQL").await?;
    if !response.status.is_success() {
        return Err(blocked(format!(
            "ATLauncher 返回 HTTP {}，可访问官网。",
            response.status.as_u16()
        )));
    }
    let value: Value = serde_json::from_slice(&response.bytes)
        .map_err(|_| blocked("ATLauncher 返回了无法读取的目录。"))?;
    if value
        .get("errors")
        .and_then(Value::as_array)
        .is_some_and(|e| !e.is_empty())
    {
        return Err(blocked("ATLauncher 未返回完整搜索结果，可重试或访问官网。"));
    }
    let items = value
        .pointer(path)
        .and_then(Value::as_array)
        .ok_or_else(|| blocked("ATLauncher 缺少公开项目结果。"))?;
    Ok(local(
        query,
        items.iter().take(40).filter_map(atl_row).collect(),
        None,
    ))
}

async fn atl_releases(slug: &str) -> Result<Vec<CatalogRelease>, CommandError> {
    if !identifier(slug) {
        return Err(CommandError::invalid_argument("ATLauncher 项目标识无效。"));
    }
    const QUERY: &str = "query Versions($slug: String!) { pack(pack: {safeName: $slug}) { safeName versions(first: 20) { version minecraftVersion } latestVersion { version minecraftVersion } } }";
    let doc = serde_json::json!({"query": QUERY,"variables":{"slug":slug}});
    let response = metadata::fetch_request(
        client()?.post(ATL_PUBLIC).json(&doc),
        "ATLauncher pack releases",
    )
    .await?;
    if !response.status.is_success() {
        return Err(blocked("ATLauncher 未提供此项目的版本。"));
    }
    let json: Value = serde_json::from_slice(&response.bytes)
        .map_err(|_| blocked("ATLauncher 版本清单格式无效。"))?;
    let v = json
        .pointer("/data/pack")
        .ok_or_else(|| blocked("ATLauncher 未返回公开项目。"))?;
    if string(v, "safeName") != Some(slug) {
        return Err(blocked("ATLauncher 项目标识不匹配。"));
    }
    let mut seen = std::collections::HashSet::new();
    Ok(v.get("latestVersion")
        .into_iter()
        .chain(
            v.get("versions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten(),
        )
        .filter_map(|version| {
            let id = string(version, "version").filter(|v| identifier(v))?;
            if !seen.insert(id.to_owned()) {
                return None;
            }
            let game = string(version, "minecraftVersion").unwrap_or("未标注游戏版本");
            Some(CatalogRelease {
                label: format!("{id} · Minecraft {game}"),
                address: endpoint("https://www.atlauncher.com/", &["pack", slug]).into(),
                manages_download: false,
                install: Some(CatalogPackRelease::AtLauncher {
                    slug: slug.into(),
                    version: id.into(),
                }),
            })
        })
        .take(20)
        .collect())
}

fn gtnh(query: &CatalogQuery) -> ResourceQueryResult {
    let term = query.search.trim().to_lowercase();
    let aliases = [
        "gt new horizons",
        "gregtech: new horizons",
        "gtnh",
        "格雷科技：新视野",
        "格雷科技",
        "新视野",
    ];
    if !term.is_empty() && !aliases.iter().any(|alias| alias.contains(&term)) {
        return local(query, Vec::new(), None);
    }
    let mut row = project(
        CatalogProvider::Gtnh,
        "gt-new-horizons".into(),
        "GregTech: New Horizons",
        Url::parse(GTNH_HISTORY).expect("constant URL"),
    );
    row.game_versions.push("1.7.10".into());
    row.loaders.push("forge".into());
    row.summary = Some("查看 GTNH 官方客户端归档，按 Java 版本选择 Prism / MultiMC ZIP。".into());
    local(query, vec![row], None)
}

fn gtnh_archive(address: &str) -> Option<(Url, String, String)> {
    let url = checked_url(address, GTNH_HOST)?;
    if url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    let [directory, file]: [&str; 2] = url.path_segments()?.collect::<Vec<_>>().try_into().ok()?;
    if directory != "Multi_mc_downloads" {
        return None;
    }
    let (version, java) = file
        .strip_prefix("GT_New_Horizons_")?
        .strip_suffix(".zip")?
        .split_once("_Java_")?;
    if !identifier(version)
        || version.len() > 48
        || java.len() > 8
        || java.is_empty()
        || !java.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    {
        return None;
    }
    let (version, java) = (version.to_owned(), java.to_owned());
    Some((url, version, java))
}

fn gtnh_releases(html: &str) -> Vec<CatalogRelease> {
    let mut seen = std::collections::HashSet::new();
    // This is a link allowlist, not a general purpose HTML importer. Never follow scraped URLs
    // outside the official host, client ZIP directory and known filename grammar.
    html.split("href=\"")
        .skip(1)
        .filter_map(|a| a.split('"').next())
        .filter_map(gtnh_archive)
        .filter(|(url, _, _)| seen.insert(url.as_str().to_owned()))
        .take(48)
        .map(|(url, version, java)| CatalogRelease {
            label: format!("{version} · Java {java} · Prism / MultiMC"),
            address: url.into(),
            manages_download: true,
            install: Some(CatalogPackRelease::Gtnh { version, java }),
        })
        .collect()
}

const PLATFORMS: &[&str] = &["PAPER", "VELOCITY", "WATERFALL"];

async fn hangar_releases(slug: &str) -> Result<Vec<CatalogRelease>, CommandError> {
    if !identifier(slug) {
        return Err(CommandError::invalid_argument("无效的 Hangar 项目标识。"));
    }
    let mut url = endpoint(HANGAR, &["api", "v1", "projects", slug, "versions"]);
    url.query_pairs_mut().append_pair("limit", "20");
    let value = get(url).await?;
    Ok(array(&value, "result")?
        .iter()
        .filter_map(|v| {
            let version = string(v, "name").filter(|s| identifier(s))?;
            Some(PLATFORMS.iter().filter_map(move |platform| {
                let data = v.get("downloads")?.get(platform)?;
                hangar_file(data)?;
                Some(CatalogRelease {
                    label: format!("{version} · {platform}"),
                    address: endpoint(
                        HANGAR,
                        &[
                            "api", "v1", "projects", slug, "versions", version, platform,
                            "download",
                        ],
                    )
                    .into(),
                    manages_download: true,
                    install: None,
                })
            }))
        })
        .flatten()
        .take(40)
        .collect())
}

pub(crate) struct VerifiedHangarFile {
    pub(crate) url: Url,
    pub(crate) name: String,
    pub(crate) sha256: String,
    pub(crate) size: u64,
}

pub(crate) fn hangar_file(data: &Value) -> Option<VerifiedHangarFile> {
    let info = data.get("fileInfo")?;
    let name = string(info, "name")?;
    let sha256 = string(info, "sha256Hash")?;
    let size = info.get("sizeBytes")?.as_u64()?;
    if data.get("externalUrl").is_some_and(|u| !u.is_null())
        || !identifier(name)
        || !name.to_ascii_lowercase().ends_with(".jar")
        || sha256.len() != 64
        || !sha256.bytes().all(|b| b.is_ascii_hexdigit())
        || !(1..=256 * 1024 * 1024).contains(&size)
    {
        return None;
    }
    let url = checked_url(string(data, "downloadUrl")?, "hangarcdn.papermc.io")?;
    if url.query().is_some() || url.fragment().is_some() || !url.path().starts_with("/plugins/") {
        return None;
    }
    Some(VerifiedHangarFile {
        url,
        name: name.into(),
        sha256: sha256.to_ascii_lowercase(),
        size,
    })
}

pub(crate) fn is_gtnh_archive(url: &Url) -> bool {
    gtnh_archive(url.as_str()).is_some()
}

pub(crate) async fn resolve_hangar(url: &Url) -> Result<VerifiedHangarFile, CommandError> {
    let parts: Vec<_> = url.path_segments().into_iter().flatten().collect();
    let ["api", "v1", "projects", slug, "versions", encoded_version, platform, "download"] =
        parts.as_slice()
    else {
        return Err(unavailable("请选择 Hangar 项目详情里的具体版本和平台。"));
    };
    // URL path serialization escapes '+', unlike an HTML form field. The only permitted
    // escaped byte in our version grammar is '+'. Do not decode slashes or traversal.
    let version = encoded_version.replace("%2B", "+").replace("%2b", "+");
    if !identifier(slug) || !identifier(&version) || !PLATFORMS.contains(platform) {
        return Err(unavailable("此 Hangar 下载地址的项目、版本或平台无效。"));
    }
    let response = get(endpoint(
        HANGAR,
        &["api", "v1", "projects", slug, "versions", &version],
    ))
    .await?;
    if string(&response, "name") != Some(&version) {
        return Err(blocked("Hangar 返回了不同的发行版。"));
    }
    response
        .get("downloads")
        .and_then(|files| files.get(platform))
        .and_then(hangar_file)
        .ok_or_else(|| unavailable("此发行版没有 Hangar 托管且带 SHA-256 的文件，请前往项目页面。"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn capability_and_identity_do_not_follow_the_title() {
        let provider = CatalogProvider::Technic;
        let known =
            technic_row(&json!({"id":"677387","slug":"mcnewhorizons","name":"GT New Horizons"}))
                .unwrap();
        let lookalike =
            technic_row(&json!({"id":"879","slug":"clone","name":"GT New Horizons"})).unwrap();
        assert_eq!(canonical_work(&known), Some("gtnh:gt-new-horizons"));
        assert_eq!(canonical_work(&lookalike), None);
        assert_eq!(provider.acquisition(), AcquisitionCapability::NativePack);
        assert_eq!(
            CatalogProvider::Spigot.acquisition(),
            AcquisitionCapability::VisitProject
        );
        assert!(CatalogProvider::for_category(Kind::Mod, true).contains(&CatalogProvider::Hangar));
        assert!(
            !CatalogProvider::for_category(Kind::Modpack, false).contains(&CatalogProvider::Hangar)
        );
        assert!(CatalogProvider::Hangar.supports_server_extension("paper"));
        assert!(!CatalogProvider::Hangar.supports_server_extension("spigot"));
        assert!(!CatalogProvider::Spigot.supports_server_extension("fabric"));
        assert!(!SERVER_PACK_PROVIDERS.contains(&CatalogProvider::Gtnh));
    }

    #[test]
    fn hangar_work_requires_the_attested_project_namespace() {
        let row = |owner: &str| {
            hangar_row(&json!({
                "namespace": {"owner": owner, "slug": "ViaVersion"},
                "name": "ViaVersion"
            }))
            .unwrap()
        };
        assert_eq!(
            canonical_work(&row("ViaVersion")),
            Some("plugin:viaversion")
        );
        assert_eq!(canonical_work(&row("OtherPublisher")), None);
    }

    #[test]
    fn gtnh_only_accepts_official_client_artifacts_and_keeps_java_variants_distinct() {
        let body = r#"
        <a href="https://evil.example/Multi_mc_downloads/GT_New_Horizons_2.9.2_Java_8.zip">fake</a>
        <a href="https://downloads.gtnewhorizons.com/ServerPacks/GT_New_Horizons_2.9.2_Server_Java_8.zip">server</a>
        <a href="https://downloads.gtnewhorizons.com/Multi_mc_downloads/GT_New_Horizons_2.9.2_Java_8.zip">client 8</a>
        <a href="https://downloads.gtnewhorizons.com/Multi_mc_downloads/GT_New_Horizons_2.9.2_Java_17-26.zip">client 17</a>
        <a href="https://downloads.gtnewhorizons.com/Multi_mc_downloads/GT_New_Horizons_2.9.2_Java_8.zip">duplicate</a>"#;
        let rows = gtnh_releases(body);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].label.contains("Java 8"));
        assert!(rows[1].label.contains("Java 17-26"));
        assert!(rows.iter().all(|r| r.manages_download));
    }

    #[test]
    fn hangar_treats_external_and_unverifiable_downloads_as_link_only() {
        let good = json!({
            "externalUrl": null,
            "downloadUrl": "https://hangarcdn.papermc.io/plugins/Owner/Slug/Example.jar",
            "fileInfo": {"name":"Example.jar","sizeBytes":200,"sha256Hash":"a".repeat(64)}
        });
        assert!(hangar_file(&good).is_some());
        let mut foreign = good.clone();
        foreign["downloadUrl"] =
            json!("https://hangarcdn.papermc.io.attacker.invalid/plugins/Example.jar");
        assert!(hangar_file(&foreign).is_none());
        let mut external = good.clone();
        external["externalUrl"] = json!("https://example.org/");
        assert!(hangar_file(&external).is_none());
        let mut unknown = good;
        unknown["fileInfo"]["sha256Hash"] = Value::Null;
        assert!(hangar_file(&unknown).is_none());
    }

    #[test]
    fn representative_public_payloads_normalize_without_claiming_unknown_compatibility() {
        let hung = hangar_row(&json!({
            "name":"Fixture", "namespace": {"owner":"PaperMC","slug":"Fixture"},
            "supportedPlatforms":{"PAPER":["1.21.1"]},
        }))
        .unwrap();
        assert_eq!(hung.loaders, ["paper"]);
        assert_eq!(hung.game_versions, ["1.21.1"]);
        assert_eq!(
            hung.project_url.as_deref(),
            Some("https://hangar.papermc.io/PaperMC/Fixture")
        );
        let atlas = atl_row(&json!({
            "name":"Sky Factory", "safeName":"SkyFactory", "latestVersion":{"minecraftVersion":"1.21.1","version":"1.0"}
        })).unwrap();
        assert_eq!(atlas.game_versions, ["1.21.1"]);
        let spigot = spigot_row(&json!({"id":42,"name":"Fixture","premium":true})).unwrap();
        assert!(spigot.summary.unwrap().contains("付费"));
        let ftb = ftb_row(
            130,
            &json!({"id":130,"name":"StoneBlock","slug":"stoneblock","versions":[
                {"targets":[{"type":"game", "name":"minecraft", "version":"1.21.1"}]}
            ]}),
        )
        .unwrap();
        assert_eq!(ftb.game_versions, ["1.21.1"]);
    }

    #[tokio::test]
    #[ignore = "explicit live public metadata check; no artifact downloads"]
    async fn live_external_providers() {
        let temp = tempfile::tempdir().unwrap();
        let service = AppService::new(crate::AppConfig {
            data_dir: Some(temp.path().to_path_buf()),
            ..Default::default()
        })
        .unwrap();
        let mut failures = Vec::new();
        for (provider, term, plugins) in [
            (CatalogProvider::Hangar, "ViaVersion", true),
            (CatalogProvider::Spigot, "LuckPerms", true),
            (CatalogProvider::Ftb, "StoneBlock", false),
            (CatalogProvider::Technic, "Tekkit 2", false),
            (CatalogProvider::AtLauncher, "SkyFactory", false),
            (CatalogProvider::Gtnh, "GTNH", false),
        ] {
            let query = CatalogQuery {
                category: if plugins { Kind::Mod } else { Kind::Modpack },
                plugins,
                search: term.into(),
                game_version: None,
                loader: None,
                page: PageRequest {
                    offset: 0,
                    limit: provider.fixed_page().unwrap_or(8),
                },
            };
            match service.search_catalog_provider(provider, query).await {
                Ok(result) if !result.items.is_empty() => {
                    println!(
                        "{}: {} items; first = {}",
                        provider.label(),
                        result.items.len(),
                        result.items[0].title
                    );
                    if matches!(
                        provider,
                        CatalogProvider::Hangar
                            | CatalogProvider::Gtnh
                            | CatalogProvider::Ftb
                            | CatalogProvider::Technic
                            | CatalogProvider::AtLauncher
                    ) {
                        match service.catalog_releases(provider, &result.items[0]).await {
                            Ok(rows) if !rows.is_empty() => {
                                println!("{}: {} release entries", provider.label(), rows.len());
                                let link = Url::parse(&rows[0].address).unwrap();
                                if provider == CatalogProvider::Hangar {
                                    match resolve_hangar(&link).await {
                                        Ok(file) => assert_eq!(file.sha256.len(), 64),
                                        Err(error) => failures
                                            .push(format!("Hangar resolve: {}", error.message)),
                                    }
                                } else if provider == CatalogProvider::Ftb {
                                    match ftb_manifest(&link).await {
                                        Ok(Some((_, name))) => assert!(name.ends_with(".json")),
                                        other => failures.push(format!(
                                            "FTB manifest resolution failed: {}",
                                            other.err().map_or_else(
                                                || "no manifest".to_owned(),
                                                |e| e.message
                                            )
                                        )),
                                    }
                                }
                            }
                            other => failures
                                .push(format!("{} release list: {other:?}", provider.label())),
                        }
                    }
                }
                other => failures.push(format!("{}: {other:?}", provider.label())),
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
