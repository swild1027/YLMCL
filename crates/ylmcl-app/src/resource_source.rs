//! Modrinth discovery and exact release files for the shared application service.
//!
//! ARCH-BOUNDARY(app): this module translates one real source (Modrinth v2)
//! into the Rust contract. Search hits, exact files and installation stay
//! separate. A failed request is an error rather than an empty result.

use serde_json::Value;
use ylmcl_contract::{
    AcquisitionAvailability, AcquisitionCategory, AcquisitionError, AcquisitionFailureReason,
    CommandError, DependencyKind, PageInfo, ResourceChecksum, ResourceDependency, ResourceFile,
    ResourceFilesRequest, ResourceFilesResponse, ResourceProject, ResourceQuery,
    ResourceQueryResult, ResourceSource,
};

use crate::{metadata, resource_names, AppConfig};

pub const DEFAULT_MODRINTH_API_URL: &str = "https://api.modrinth.com/v2";
const MODRINTH_SOURCE_ID: &str = ResourceSource::Modrinth.id();

fn source_error(reason: AcquisitionFailureReason, message: impl Into<String>) -> CommandError {
    AcquisitionError::new(reason, message).to_command_error()
}

fn base_url(config: &AppConfig) -> Result<String, CommandError> {
    let base = config.modrinth_api_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(CommandError::invalid_argument(
            "the community source base url must not be empty",
        ));
    }
    Ok(base.to_string())
}

/// One bounded source request. 404 means "no such project"; 403/429 is a
/// source restriction; transport/5xx is a network failure; a bad 2xx body is
/// an invalid response. None of them is an empty result.
async fn fetch_source(
    client: &reqwest::Client,
    url: &reqwest::Url,
) -> Result<Option<Value>, CommandError> {
    let document = metadata::fetch_document(client, url.as_str()).await?;
    if !document.status.is_success() {
        let status = document.status.as_u16();
        if status == 404 {
            return Ok(None);
        }
        let reason = if status == 403 || status == 429 {
            AcquisitionFailureReason::SourceRestricted
        } else {
            AcquisitionFailureReason::CatalogUnavailable
        };
        return Err(source_error(
            reason,
            format!("GET {url} returned http {status}; an empty result is not a substitute"),
        ));
    }
    let value: Value = serde_json::from_slice(&document.bytes).map_err(|error| {
        source_error(
            AcquisitionFailureReason::CatalogResponseInvalid,
            format!("GET {url} returned invalid json: {error}"),
        )
    })?;
    Ok(Some(value))
}

fn plugin_query(query: &ResourceQuery, server: bool) -> bool {
    server
        && query.category == AcquisitionCategory::Mod
        && query
            .loader
            .as_deref()
            .is_some_and(crate::server_creation::plugin_platform)
}

fn query_url(
    config: &AppConfig,
    query: &ResourceQuery,
    server: bool,
) -> Result<reqwest::Url, CommandError> {
    let mut url = reqwest::Url::parse(&format!("{}/search", base_url(config)?))
        .map_err(|error| CommandError::invalid_argument(format!("bad source url: {error}")))?;
    let mut facets: Vec<Vec<String>> = Vec::new();
    // Modrinth represents data packs as mods with the datapack loader.
    let project_type = match query.category {
        AcquisitionCategory::Mod if plugin_query(query, server) => "plugin",
        AcquisitionCategory::Mod | AcquisitionCategory::DataPack => "mod",
        AcquisitionCategory::Modpack => "modpack",
        AcquisitionCategory::ShaderPack => "shader",
        AcquisitionCategory::ResourcePack => "resourcepack",
        AcquisitionCategory::Game => {
            return Err(CommandError::invalid_argument(
                "game versions use the game catalog",
            ))
        }
    };
    facets.push(vec![format!("project_type:{project_type}")]);
    if server {
        facets.push(vec![
            "server_side:required".into(),
            "server_side:optional".into(),
        ]);
    }
    if query.category == AcquisitionCategory::DataPack {
        facets.push(vec!["categories:datapack".into()]);
    }
    if let Some(version) = &query.game_version {
        facets.push(vec![format!("versions:{version}")]);
    }
    if let Some(loader) = &query.loader {
        facets.push(if server {
            server_loader_family(loader)
                .into_iter()
                .map(|l| format!("categories:{l}"))
                .collect()
        } else {
            vec![format!("categories:{loader}")]
        });
    }
    {
        let mut pairs = url.query_pairs_mut();
        let search = resource_names::search_term(&query.search);
        if search.is_empty() {
            pairs.append_pair("index", "downloads");
        } else {
            pairs.append_pair("query", search);
        }
        pairs.append_pair("limit", &query.page.limit.to_string());
        pairs.append_pair("offset", &query.page.offset.to_string());
        if !facets.is_empty() {
            pairs.append_pair("facets", &serde_json::to_string(&facets).unwrap());
        }
    }
    Ok(url)
}

fn server_loader_family(loader: &str) -> Vec<&str> {
    match loader {
        "paper" => vec!["paper", "spigot", "bukkit"],
        "spigot" => vec!["spigot", "bukkit"],
        other => vec![other],
    }
}

fn files_url(
    config: &AppConfig,
    request: &ResourceFilesRequest,
) -> Result<reqwest::Url, CommandError> {
    let mut url = reqwest::Url::parse(&format!(
        "{}/project/{}/version",
        base_url(config)?,
        request.project_id
    ))
    .map_err(|error| CommandError::invalid_argument(format!("bad source url: {error}")))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair(
            "game_versions",
            &serde_json::to_string(&[&request.game_version]).unwrap(),
        );
    }
    Ok(url)
}

fn project_from_hit(
    hit: &Value,
    category: AcquisitionCategory,
    plugin: bool,
) -> Option<ResourceProject> {
    let project_id = hit.get("project_id").and_then(Value::as_str)?;
    if project_id.is_empty() {
        return None;
    }
    let slug = hit
        .get("slug")
        .and_then(Value::as_str)
        .unwrap_or(project_id);
    let (localized_title, mcmod_url) = resource_names::labels(slug);
    let path = match category {
        AcquisitionCategory::Mod if plugin => "plugin",
        AcquisitionCategory::Mod => "mod",
        AcquisitionCategory::Modpack => "modpack",
        AcquisitionCategory::ShaderPack => "shader",
        AcquisitionCategory::ResourcePack => "resourcepack",
        AcquisitionCategory::DataPack => "datapack",
        AcquisitionCategory::Game => return None,
    };
    let mut project_url =
        reqwest::Url::parse("https://modrinth.com").expect("constant Modrinth origin");
    project_url
        .path_segments_mut()
        .expect("Modrinth has a hierarchical path")
        .extend([path, slug]);
    let icon_url = hit
        .get("icon_url")
        .and_then(Value::as_str)
        .and_then(|url| reqwest::Url::parse(url).ok())
        .filter(|url| url.scheme() == "https" && url.host_str() == Some("cdn.modrinth.com"))
        .map(|url| url.to_string());
    let (loaders, categories) = strings(hit.get("categories")).into_iter().partition(|tag| {
        matches!(
            tag.as_str(),
            "fabric"
                | "forge"
                | "neoforge"
                | "quilt"
                | "paper"
                | "spigot"
                | "bukkit"
                | "folia"
                | "purpur"
                | "bungeecord"
                | "waterfall"
                | "velocity"
                | "sponge"
                | "liteloader"
                | "rift"
                | "modloader"
                | "ornithe"
                | "babric"
                | "legacy-fabric"
                | "datapack"
                | "iris"
                | "optifine"
                | "canvas"
                | "vanilla"
        )
    });
    Some(ResourceProject {
        source_id: MODRINTH_SOURCE_ID.to_string(),
        project_id: project_id.to_string(),
        title: hit
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(project_id)
            .to_string(),
        localized_title,
        icon_url,
        project_url: Some(project_url.to_string()),
        mcmod_url,
        downloads: hit.get("downloads").and_then(Value::as_u64),
        updated_at: optional_text(hit, "date_modified"),
        summary: hit
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_string),
        game_versions: strings(hit.get("versions")),
        loaders,
        categories,
    })
}

fn optional_text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn dependency_kind(value: &str) -> Option<DependencyKind> {
    match value {
        "required" => Some(DependencyKind::Required),
        "optional" => Some(DependencyKind::Optional),
        "incompatible" => Some(DependencyKind::Incompatible),
        "embedded" => Some(DependencyKind::Embedded),
        _ => None,
    }
}

fn primary_metadata(version: &Value) -> Option<&Value> {
    let files = version.get("files").and_then(Value::as_array)?;
    files
        .iter()
        .find(|file| file.get("primary").and_then(Value::as_bool) == Some(true))
        .or_else(|| files.first())
}
fn file_from_version(version: &Value, request: &ResourceFilesRequest) -> Option<ResourceFile> {
    file_record(version, request, primary_metadata(version)?)
}
fn extension_files(
    version: &Value,
    request: &ResourceFilesRequest,
    suffix: &str,
) -> Vec<ResourceFile> {
    version["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| {
            (suffix == ".zip" || f["file_type"].is_null())
                && f["filename"]
                    .as_str()
                    .is_some_and(|name| name.to_ascii_lowercase().ends_with(suffix))
        })
        .filter_map(|f| file_record(version, request, f))
        .collect()
}
fn file_record(
    version: &Value,
    request: &ResourceFilesRequest,
    primary: &Value,
) -> Option<ResourceFile> {
    let version_id = version.get("id").and_then(Value::as_str)?;
    let game_versions = strings(version.get("game_versions"));
    let loaders = strings(version.get("loaders"));
    // A real file is only listed when the source declares compatibility for
    // the exact game version and loader the player selected.
    if !game_versions.iter().any(|v| v == &request.game_version) {
        return None;
    }
    if let Some(loader) = &request.loader {
        if !loaders.iter().any(|value| value == loader) {
            return None;
        }
    }
    let file_name = primary.get("filename").and_then(Value::as_str)?;
    let sha1 = primary
        .get("hashes")
        .and_then(|hashes| hashes.get("sha1"))
        .and_then(Value::as_str)?;
    let dependencies = strings_of_dependencies(version.get("dependencies"));
    Some(ResourceFile {
        source_id: MODRINTH_SOURCE_ID.to_string(),
        project_id: request.project_id.clone(),
        version_id: version_id.to_string(),
        file_id: version_id.to_string(),
        file_name: file_name.to_string(),
        version_name: optional_text(version, "name"),
        version_number: optional_text(version, "version_number"),
        published_at: optional_text(version, "date_published"),
        downloads: version.get("downloads").and_then(Value::as_u64),
        game_versions,
        loaders,
        release_channel: version
            .get("version_type")
            .and_then(Value::as_str)
            .map(str::to_string),
        checksum: Some(ResourceChecksum {
            algorithm: "sha1".to_string(),
            value: sha1.to_string(),
        }),
        size_bytes: primary.get("size").and_then(Value::as_u64),
        dependencies,
        // Discovery + declared hash is not full-flow evidence. The install
        // slice upgrades this only when it has real install/launch proof.
        availability: AcquisitionAvailability::CompatibilityUnknown,
    })
}

fn strings_of_dependencies(value: Option<&Value>) -> Vec<ResourceDependency> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let parse_id = |key| {
                        item.get(key)
                            .and_then(Value::as_str)
                            .filter(|id| !id.trim().is_empty())
                            .map(str::to_owned)
                    };
                    let project_id = parse_id("project_id");
                    let file_id = parse_id("version_id");
                    if project_id.is_none() && file_id.is_none() {
                        return None;
                    }
                    Some(ResourceDependency {
                        project_id,
                        file_id,
                        kind: dependency_kind(
                            item.get("dependency_type").and_then(Value::as_str)?,
                        )?,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) async fn search_resources(
    client: &reqwest::Client,
    config: &AppConfig,
    query: ResourceQuery,
) -> Result<ResourceQueryResult, CommandError> {
    search(client, config, query, false).await
}

pub(crate) async fn search_server_resources(
    client: &reqwest::Client,
    config: &AppConfig,
    query: ResourceQuery,
) -> Result<ResourceQueryResult, CommandError> {
    search(client, config, query, true).await
}

async fn search(
    client: &reqwest::Client,
    config: &AppConfig,
    query: ResourceQuery,
    server: bool,
) -> Result<ResourceQueryResult, CommandError> {
    query.validate()?;
    let url = query_url(config, &query, server)?;
    let value = fetch_source(client, &url).await?.ok_or_else(|| {
        source_error(
            AcquisitionFailureReason::CatalogUnavailable,
            format!("GET {url} returned http 404 for the search endpoint"),
        )
    })?;
    let hits = value.get("hits").and_then(Value::as_array).ok_or_else(|| {
        source_error(
            AcquisitionFailureReason::CatalogResponseInvalid,
            format!("GET {url} has no hits array"),
        )
    })?;
    let items: Vec<ResourceProject> = hits
        .iter()
        .filter_map(|hit| project_from_hit(hit, query.category, plugin_query(&query, server)))
        .collect();
    let total = value.get("total_hits").and_then(Value::as_u64);
    let offset = query.page.offset;
    let limit = query.page.limit;
    let empty_reason = if items.is_empty() {
        Some(format!(
            "no project matches search {:?} with the active game/loader filters",
            query.search
        ))
    } else {
        None
    };
    Ok(ResourceQueryResult {
        category: query.category,
        page: PageInfo {
            offset,
            limit,
            total,
            has_more: total.map_or(hits.len() >= limit as usize, |n| {
                n > u64::from(offset) + u64::from(limit)
            }),
        },
        items,
        empty_reason,
    })
}

pub(crate) async fn list_resource_files(
    client: &reqwest::Client,
    config: &AppConfig,
    request: ResourceFilesRequest,
) -> Result<ResourceFilesResponse, CommandError> {
    list_files(client, config, request, None, None).await
}
pub(crate) async fn list_files(
    client: &reqwest::Client,
    config: &AppConfig,
    request: ResourceFilesRequest,
    suffix: Option<&str>,
    pin: Option<&str>,
) -> Result<ResourceFilesResponse, CommandError> {
    request.validate()?;
    let url = files_url(config, &request)?;
    let Some(value) = fetch_source(client, &url).await? else {
        return Ok(ResourceFilesResponse {
            source_id: MODRINTH_SOURCE_ID.to_string(),
            project_id: request.project_id.clone(),
            game_version: request.game_version.clone(),
            loader: request.loader.clone(),
            available_loaders: Vec::new(),
            page: PageInfo {
                offset: request.page.offset,
                limit: request.page.limit,
                total: Some(0),
                has_more: false,
            },
            files: Vec::new(),
            empty_reason: Some("the source has no such project".into()),
            failures: Vec::new(),
        });
    };
    let versions = value.as_array().ok_or_else(|| {
        source_error(
            AcquisitionFailureReason::CatalogResponseInvalid,
            format!("GET {url} did not return a version array"),
        )
    })?;
    // The exact game version is the upstream filter. Keep the full set of its
    // loaders so selecting one does not make the other choices disappear.
    let unfiltered = ResourceFilesRequest {
        loader: None,
        ..request.clone()
    };
    let mut files: Vec<ResourceFile> = versions
        .iter()
        .flat_map(|v| match suffix {
            Some(end) => extension_files(v, &unfiltered, end),
            None => file_from_version(v, &unfiltered).into_iter().collect(),
        })
        .filter(|f| pin.is_none_or(|id| id == f.file_id))
        .collect();
    let mut available_loaders: Vec<_> = files
        .iter()
        .flat_map(|file| file.loaders.iter().cloned())
        .collect();
    available_loaders.sort_unstable();
    available_loaders.dedup();
    if let Some(loader) = &request.loader {
        let family = if suffix.is_some() {
            server_loader_family(loader)
        } else {
            vec![loader.as_str()]
        };
        files.retain(|file| family.iter().any(|l| file.loaders.iter().any(|f| f == l)));
    }
    // Modrinth publishes UTC ISO-8601 timestamps; order before slicing a page.
    files.sort_by(|left, right| {
        let rank = |f: &ResourceFile| {
            if suffix.is_some()
                && (f.release_channel.as_deref() != Some("release")
                    || f.file_name.to_ascii_lowercase().contains("-snapshot"))
            {
                1
            } else {
                0
            }
        };
        rank(left)
            .cmp(&rank(right))
            .then_with(|| right.published_at.cmp(&left.published_at))
    });
    let total = files.len() as u64;
    let offset = request.page.offset as usize;
    let limit = request.page.limit as usize;
    files = files.into_iter().skip(offset).take(limit).collect();
    let response = ResourceFilesResponse {
        source_id: MODRINTH_SOURCE_ID.to_string(),
        project_id: request.project_id.clone(),
        game_version: request.game_version.clone(),
        loader: request
            .loader
            .clone()
            .filter(|l| suffix.is_none() || server_loader_family(l).len() == 1),
        available_loaders,
        page: PageInfo {
            offset: request.page.offset,
            limit: request.page.limit,
            total: Some(total),
            has_more: total > (offset + limit) as u64,
        },
        empty_reason: if files.is_empty() {
            Some(format!(
                "the source has no concrete file compatible with Minecraft {} and the selected loader",
                request.game_version
            ))
        } else {
            None
        },
        files,
        failures: Vec::new(),
    };
    response.validate()?;
    Ok(response)
}

/// A file name is taken from the source, so it is reduced to one plain segment
/// before it becomes part of an instance path.
pub(crate) fn safe_file_name(name: &str) -> Result<String, CommandError> {
    checked_file_name(name).map(str::to_owned)
}

pub(crate) fn checked_file_name(name: &str) -> Result<&str, CommandError> {
    let name = name.trim();
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(suffix.as_bytes(), [b'0'..=b'9']) || matches!(suffix, "¹" | "²" | "³")
        });
    if name.is_empty()
        || name.ends_with('.')
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || device
    {
        return Err(CommandError::invalid_argument(format!(
            "{name:?} is not a valid resource file name"
        )));
    }
    Ok(name)
}

/// The exact bytes behind one `file_id`, resolved again at install time.
pub(crate) struct ResolvedFile {
    pub project_icon: Option<String>,
    pub version_id: String,
    pub url: String,
    pub file_name: String,
    pub sha1: String,
    pub size: u64,
    /// Declared dependencies travel with the same answer as the bytes.
    pub dependencies: Vec<ResourceDependency>,
    pub loaders: Vec<String>,
}

/// Fetch one source version by id and insist it still belongs to the project
/// the player saw. Both the mod and the modpack paths start here, so the
/// ownership check cannot drift between them.
async fn fetch_version(
    client: &reqwest::Client,
    config: &AppConfig,
    project_id: &str,
    file_id: &str,
) -> Result<(Value, reqwest::Url), CommandError> {
    if file_id.is_empty()
        || file_id.len() > 64
        || !file_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(CommandError::invalid_argument(
            "the resource file id is not a plain source id",
        ));
    }
    let url = reqwest::Url::parse(&format!("{}/version/{file_id}", base_url(config)?))
        .map_err(|error| CommandError::invalid_argument(format!("bad source url: {error}")))?;
    let Some(version) = fetch_source(client, &url).await? else {
        return Err(source_error(
            AcquisitionFailureReason::NoCompatibleFile,
            format!("the source no longer publishes file {file_id}"),
        ));
    };
    let declared_project = version
        .get("project_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if declared_project != project_id {
        return Err(CommandError::invalid_argument(format!(
            "file {file_id} belongs to project {declared_project}, not {project_id}"
        )));
    }
    Ok((version, url))
}

/// The primary artifact plus its declared hash, or a clear source error.
fn primary_artifact(version: &Value, url: &reqwest::Url) -> Result<ResolvedFile, CommandError> {
    let files = version
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            source_error(
                AcquisitionFailureReason::CatalogResponseInvalid,
                format!("GET {url} has no files array"),
            )
        })?;
    let primary = files
        .iter()
        .find(|file| file.get("primary").and_then(Value::as_bool) == Some(true))
        .or_else(|| files.first())
        .ok_or_else(|| {
            source_error(
                AcquisitionFailureReason::NoCompatibleFile,
                format!("{url} declares no downloadable artifact"),
            )
        })?;
    resolved_artifact(version, url, primary)
}
fn resolved_artifact(
    version: &Value,
    url: &reqwest::Url,
    primary: &Value,
) -> Result<ResolvedFile, CommandError> {
    let file_name = primary
        .get("filename")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let download_url = primary
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let sha1 = primary
        .get("hashes")
        .and_then(|hashes| hashes.get("sha1"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let size = primary.get("size").and_then(Value::as_u64).unwrap_or(0);
    if file_name.is_empty()
        || download_url.is_empty()
        || sha1.len() != 40
        || !sha1.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(source_error(
            AcquisitionFailureReason::CatalogResponseInvalid,
            format!("GET {url} has an unusable primary file"),
        ));
    }
    Ok(ResolvedFile {
        project_icon: None,
        version_id: version
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        url: download_url,
        file_name,
        sha1: sha1.to_ascii_lowercase(),
        size,
        dependencies: strings_of_dependencies(version.get("dependencies")),
        loaders: strings(version.get("loaders")),
    })
}

/// Resolve a public version page without guessing a project or a release.
pub(crate) async fn resolve_link_version(
    client: &reqwest::Client,
    config: &AppConfig,
    slug: &str,
    version: &str,
) -> Result<ResolvedFile, CommandError> {
    let unavailable = || {
        CommandError::new(
            ylmcl_contract::ErrorCode::LinkRequiresAction,
            "无法唯一确认此 Modrinth 版本，请在来源中选择具体文件。",
        )
    };
    let project_url = format!("{}/project/{slug}/version", base_url(config)?);
    let url =
        reqwest::Url::parse(&format!("{project_url}/{version}")).map_err(|_| unavailable())?;
    let resolved = fetch_source(client, &url).await?.ok_or_else(unavailable)?;
    if resolved.get("id").and_then(Value::as_str) != Some(version) {
        // The API returns the oldest match for a duplicate version number.
        // Only accept that answer when the project lists exactly one match.
        let list = reqwest::Url::parse(&project_url).map_err(|_| unavailable())?;
        let list = fetch_source(client, &list).await?.ok_or_else(unavailable)?;
        let mut matches = list
            .as_array()
            .ok_or_else(unavailable)?
            .iter()
            .filter(|row| row.get("version_number").and_then(Value::as_str) == Some(version));
        let first = matches.next().ok_or_else(unavailable)?;
        if matches.next().is_some()
            || first.get("id").and_then(Value::as_str) != resolved.get("id").and_then(Value::as_str)
        {
            return Err(unavailable());
        }
    }
    primary_artifact(&resolved, &url)
}

/// Resolve the concrete download for one mod version/file id. A listing answer
/// is not a download authorization: the source is asked again and the result
/// must still name the same project, the exact game version and the loader.
pub(crate) async fn resolve_file(
    client: &reqwest::Client,
    config: &AppConfig,
    project_id: &str,
    game_version: &str,
    loader: Option<&str>,
    file_id: &str,
) -> Result<ResolvedFile, CommandError> {
    let (version, url) = fetch_version(client, config, project_id, file_id).await?;
    validate_version_target(&version, game_version, loader, file_id)?;
    primary_artifact(&version, &url)
}

fn validate_version_target(
    version: &Value,
    game_version: &str,
    loader: Option<&str>,
    file_id: &str,
) -> Result<(), CommandError> {
    if !strings(version.get("game_versions"))
        .iter()
        .any(|value| value == game_version)
    {
        return Err(CommandError::invalid_argument(format!(
            "file {file_id} is not declared for Minecraft {game_version}"
        )));
    }
    if let Some(loader) = loader {
        if !strings(version.get("loaders"))
            .iter()
            .any(|value| value == loader)
        {
            return Err(CommandError::invalid_argument(format!(
                "file {file_id} is not declared for loader {loader}"
            )));
        }
    }
    Ok(())
}

pub(crate) async fn resolve_extension(
    client: &reqwest::Client,
    config: &AppConfig,
    choice: &ylmcl_contract::ServerExtensionChoice,
) -> Result<ResolvedFile, CommandError> {
    let (version, url) = fetch_version(client, config, &choice.project_id, &choice.file_id).await?;
    validate_version_target(
        &version,
        &choice.game_version,
        Some(&choice.loader),
        &choice.file_id,
    )?;
    let selected = version["files"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| {
            (choice.loader == "datapack" || f["file_type"].is_null())
                && f["filename"] == choice.file_name
                && f["hashes"]["sha1"]
                    .as_str()
                    .is_some_and(|v| v.eq_ignore_ascii_case(&choice.sha1))
        })
        .ok_or_else(|| {
            CommandError::invalid_argument("这个发行版已不再提供所选文件，请刷新后再选。")
        })?;
    resolved_artifact(&version, &url, selected)
}

/// Resolve one online modpack artifact. The pack document owns the game and
/// loader facts, so only the container type is checked here: an installable
/// modpack must actually be a `.mrpack`.
pub(crate) async fn resolve_pack(
    client: &reqwest::Client,
    config: &AppConfig,
    project_id: &str,
    file_id: &str,
) -> Result<ResolvedFile, CommandError> {
    let (version, url) = fetch_version(client, config, project_id, file_id).await?;
    let resolved = primary_artifact(&version, &url)?;
    if !resolved.file_name.to_ascii_lowercase().ends_with(".mrpack") {
        return Err(CommandError::invalid_argument(format!(
            "file {file_id} is {} and not a .mrpack modpack",
            resolved.file_name
        )));
    }
    Ok(resolved)
}

/// A local mrpack has no project id or cover in its standard manifest.
pub(crate) async fn pack_icon_by_hash(
    client: &reqwest::Client,
    config: &AppConfig,
    sha1: &str,
) -> Option<String> {
    let base = base_url(config).ok()?;
    let version_url =
        reqwest::Url::parse(&format!("{base}/version_file/{sha1}?algorithm=sha1")).ok()?;
    let version = fetch_source(client, &version_url).await.ok()??;
    pack_icon_by_project(client, config, version.get("project_id")?.as_str()?).await
}

pub(crate) async fn pack_icon_by_project(
    client: &reqwest::Client,
    config: &AppConfig,
    project_id: &str,
) -> Option<String> {
    let base = base_url(config).ok()?;
    let mut project_url = reqwest::Url::parse(&base).ok()?;
    project_url
        .path_segments_mut()
        .ok()?
        .pop_if_empty()
        .push("project")
        .push(project_id);
    let project = fetch_source(client, &project_url).await.ok()??;
    if project.get("project_type")?.as_str()? != "modpack" {
        return None;
    }
    optional_text(&project, "icon_url")
}

/// What kind of project the source says this is. The navigation category and
/// the install target must agree with it, otherwise a shader could be written
/// into `mods/` and never load.
pub(crate) async fn validate_project_category(
    client: &reqwest::Client,
    config: &AppConfig,
    project_id: &str,
    expected: AcquisitionCategory,
    file_loaders: &[String],
) -> Result<Option<String>, CommandError> {
    if project_id.is_empty()
        || project_id.len() > 64
        || !project_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(CommandError::invalid_argument(
            "the project id is not a plain source id",
        ));
    }
    let url = reqwest::Url::parse(&format!("{}/project/{project_id}", base_url(config)?))
        .map_err(|error| CommandError::invalid_argument(format!("bad source url: {error}")))?;
    let Some(project) = fetch_source(client, &url).await? else {
        return Err(source_error(
            AcquisitionFailureReason::NoCompatibleFile,
            format!("the source no longer publishes project {project_id}"),
        ));
    };
    let project_type = project
        .get("project_type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    // A hybrid version may be both a mod and a data pack. Project categories
    // are genres; only the selected version's loaders declare datapack support.
    if category_matches(project_type, expected, file_loaders) {
        Ok(optional_text(&project, "icon_url"))
    } else {
        Err(CommandError::invalid_argument(format!(
            "project {project_id} ({project_type}) does not provide a {} file for this target",
            expected.as_str()
        )))
    }
}

fn category_matches(project_type: &str, expected: AcquisitionCategory, loaders: &[String]) -> bool {
    match expected {
        AcquisitionCategory::Mod => project_type == "mod",
        AcquisitionCategory::DataPack => {
            project_type == "mod" && loaders.iter().any(|loader| loader == "datapack")
        }
        AcquisitionCategory::ShaderPack => project_type == "shader",
        AcquisitionCategory::ResourcePack => project_type == "resourcepack",
        AcquisitionCategory::Modpack => project_type == "modpack",
        AcquisitionCategory::Game => false,
    }
}

pub(crate) async fn server_extension_identity(
    client: &reqwest::Client,
    config: &AppConfig,
    id: &str,
    loader: &str,
) -> Result<(String, Option<String>), CommandError> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(CommandError::invalid_argument("资源项目编号无效"));
    }
    let url = reqwest::Url::parse(&format!("{}/project/{id}", base_url(config)?))
        .map_err(|e| CommandError::invalid_argument(e.to_string()))?;
    let project = fetch_source(client, &url)
        .await?
        .ok_or_else(|| CommandError::invalid_argument("来源已移除此项目"))?;
    if project["id"] != id
        || !(project["project_type"] == "mod"
            || (crate::server_creation::plugin_platform(loader)
                && project["project_type"] == "plugin"))
        || !matches!(
            project["server_side"].as_str(),
            Some("required" | "optional")
        )
    {
        return Err(CommandError::invalid_argument(
            "来源没有声明这个项目适用于服务器",
        ));
    }
    Ok((
        project["title"].as_str().unwrap_or(id).to_owned(),
        optional_text(&project, "icon_url"),
    ))
}

pub(crate) async fn dependency_titles(
    client: &reqwest::Client,
    config: &AppConfig,
    ids: &[String],
) -> Result<std::collections::BTreeMap<String, String>, CommandError> {
    if ids.len() > 32
        || ids.iter().any(|id| {
            id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric())
        })
    {
        return Err(CommandError::invalid_argument("前置项目编号无效"));
    }
    let mut url = reqwest::Url::parse(&format!("{}/projects", base_url(config)?))
        .map_err(|e| CommandError::invalid_argument(e.to_string()))?;
    url.query_pairs_mut().append_pair(
        "ids",
        &serde_json::to_string(ids).map_err(|e| CommandError::invalid_argument(e.to_string()))?,
    );
    let result = fetch_source(client, &url).await?;
    Ok(result
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| {
            Some((
                p["id"].as_str()?.to_owned(),
                p["title"].as_str()?.to_owned(),
            ))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use ylmcl_contract::{AcquisitionCategory, ErrorCode, PageRequest};

    fn config() -> AppConfig {
        AppConfig {
            modrinth_api_url: "http://example.test/v2".into(),
            ..AppConfig::default()
        }
    }

    #[test]
    fn server_file_choice_keeps_datapack_zip_from_a_mixed_release() {
        let req = ResourceFilesRequest {
            project_id: "project".into(),
            source: ResourceSource::Modrinth,
            game_version: "1.20.1".into(),
            loader: None,
            page: Default::default(),
        };
        let file = |name: &str, primary: bool, typ: Value| json!({"filename":name,"primary":primary,"file_type":typ,"hashes":{"sha1":"a".repeat(40)}});
        let version = json!({"id":"v","loaders":["forge","datapack"],"game_versions":["1.20.1"],"files":[file("mod.jar",true,Value::Null),file("world.zip",false,Value::Null),file("extra.zip",false,json!("optional-resource-pack"))]});
        let zips = extension_files(&version, &req, ".zip");
        assert_eq!(zips.len(), 2);
        assert_eq!(zips[0].file_name, "world.zip");
        assert_eq!(
            file_from_version(&version, &req).unwrap().file_name,
            "mod.jar"
        );
        assert_eq!(
            server_loader_family("paper"),
            vec!["paper", "spigot", "bukkit"]
        );
    }
    #[test]
    fn search_url_carries_exact_filters_without_inventing_a_registry() {
        let query = ResourceQuery {
            source: Default::default(),
            category: AcquisitionCategory::Mod,
            search: "sodium".into(),
            game_version: Some("1.20.1".into()),
            loader: Some("fabric".into()),
            page: PageRequest {
                offset: 20,
                limit: 10,
            },
        };
        let url = query_url(&config(), &query, false).unwrap();
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        assert!(pairs.iter().any(|(k, v)| k == "query" && v == "sodium"));
        assert!(pairs.iter().any(|(k, v)| k == "offset" && v == "20"));
        assert!(pairs.iter().any(|(k, v)| k == "limit" && v == "10"));
        assert!(pairs
            .iter()
            .any(|(k, v)| k == "facets" && v.contains("versions:1.20.1")));
    }

    #[test]
    fn an_empty_query_browses_popular_projects_and_chinese_names_search_the_source() {
        let mut query = ResourceQuery {
            source: Default::default(),
            category: AcquisitionCategory::Mod,
            search: String::new(),
            game_version: None,
            loader: None,
            page: PageRequest::default(),
        };
        let url = query_url(&config(), &query, false).unwrap();
        assert!(url
            .query_pairs()
            .any(|(key, value)| key == "index" && value == "downloads"));
        assert!(!url.query_pairs().any(|(key, _)| key == "query"));
        for (term, expected) in [
            ("钠", "sodium"),
            ("Sodium", "Sodium"),
            ("自带中文名", "自带中文名"),
        ] {
            query.search = term.into();
            let url = query_url(&config(), &query, false).unwrap();
            assert!(url
                .query_pairs()
                .any(|(key, value)| key == "query" && value == expected));
        }
    }

    #[test]
    fn a_real_version_produces_one_concrete_file_with_declared_hash_and_dependencies() {
        let request = ResourceFilesRequest {
            source: Default::default(),
            project_id: "AANobbMI".into(),
            game_version: "1.20.1".into(),
            loader: Some("fabric".into()),
            page: PageRequest::default(),
        };
        let version = json!({
            "id": "OihdIimA",
            "game_versions": ["1.20.1"],
            "loaders": ["fabric", "quilt"],
            "version_type": "release",
            "files": [{
                "primary": true,
                "filename": "sodium.jar",
                "size": 971552,
                "hashes": {"sha1": "bcdbf37d9494e405cba210d7a80ed58e756297b5"}
            }],
            "dependencies": [
                {"project_id": "P7dR8mSH", "dependency_type": "required"},
                {"project_id": "optional-proj", "dependency_type": "optional"},
                {"project_id": "blocked-proj", "dependency_type": "incompatible"}
            ]
        });
        let file = file_from_version(&version, &request).unwrap();
        assert_eq!(file.file_id, "OihdIimA");
        assert_eq!(file.checksum.as_ref().unwrap().algorithm, "sha1");
        assert_eq!(
            file.availability,
            AcquisitionAvailability::CompatibilityUnknown
        );
        assert_eq!(file.dependencies.len(), 3);
        assert!(file
            .dependencies
            .iter()
            .any(|d| d.kind == DependencyKind::Required));
        assert!(file
            .dependencies
            .iter()
            .any(|d| d.kind == DependencyKind::Incompatible));
        file.validate().unwrap();
    }

    #[test]
    fn a_version_for_another_game_or_loader_is_not_offered() {
        let request = ResourceFilesRequest {
            source: Default::default(),
            project_id: "AANobbMI".into(),
            game_version: "1.20.1".into(),
            loader: Some("fabric".into()),
            page: PageRequest::default(),
        };
        let wrong_game = json!({
            "id": "v", "game_versions": ["1.21.1"], "loaders": ["fabric"],
            "files": [{"primary": true, "filename": "a.jar", "hashes": {"sha1": "a"}}]
        });
        assert!(file_from_version(&wrong_game, &request).is_none());
        let wrong_loader = json!({
            "id": "v", "game_versions": ["1.20.1"], "loaders": ["forge"],
            "files": [{"primary": true, "filename": "a.jar", "hashes": {"sha1": "a"}}]
        });
        assert!(file_from_version(&wrong_loader, &request).is_none());
    }

    #[test]
    fn resource_categories_constrain_the_real_source_query() {
        for (category, project_type) in [
            (AcquisitionCategory::Mod, "mod"),
            (AcquisitionCategory::Modpack, "modpack"),
            (AcquisitionCategory::ShaderPack, "shader"),
            (AcquisitionCategory::ResourcePack, "resourcepack"),
            (AcquisitionCategory::DataPack, "mod"),
        ] {
            let query = ResourceQuery {
                source: Default::default(),
                category,
                search: String::new(),
                game_version: None,
                loader: None,
                page: PageRequest::default(),
            };
            let url = query_url(&config(), &query, false).unwrap();
            let facets = url
                .query_pairs()
                .find(|(key, _)| key == "facets")
                .unwrap()
                .1
                .into_owned();
            assert!(facets.contains(&format!("project_type:{project_type}")));
            assert_eq!(
                facets.contains("categories:datapack"),
                category == AcquisitionCategory::DataPack
            );
        }
    }

    #[test]
    fn plugin_search_does_not_intersect_the_mod_class_with_plugin_platforms() {
        for (loader, expected) in [
            ("paper", "plugin"),
            ("spigot", "plugin"),
            ("bukkit", "plugin"),
            ("fabric", "mod"),
        ] {
            let query = ResourceQuery {
                source: Default::default(),
                category: AcquisitionCategory::Mod,
                search: String::new(),
                game_version: Some("1.20.1".into()),
                loader: Some(loader.into()),
                page: PageRequest {
                    offset: 120,
                    limit: 12,
                },
            };
            let url = query_url(&config(), &query, true).unwrap();
            let facets = url.query_pairs().find(|(k, _)| k == "facets").unwrap().1;
            let groups: Vec<Vec<String>> = serde_json::from_str(&facets).unwrap();
            assert_eq!(groups[0], [format!("project_type:{expected}")]);
            assert!(groups.contains(&vec!["versions:1.20.1".into()]));
            assert!(groups.contains(
                &server_loader_family(loader)
                    .into_iter()
                    .map(|l| format!("categories:{l}"))
                    .collect()
            ));
        }
    }

    #[test]
    fn a_hybrid_file_can_be_used_as_both_a_mod_and_a_datapack() {
        let loaders = vec!["datapack".into(), "fabric".into(), "forge".into()];
        assert!(category_matches(
            "mod",
            AcquisitionCategory::DataPack,
            &loaders
        ));
        assert!(category_matches("mod", AcquisitionCategory::Mod, &loaders));
        assert!(!category_matches(
            "mod",
            AcquisitionCategory::DataPack,
            &["fabric".into()]
        ));
    }

    #[test]
    fn an_invalid_request_is_refused_before_a_network_call() {
        let mut request = ResourceFilesRequest {
            source: Default::default(),
            project_id: " ".into(),
            game_version: "1.20.1".into(),
            loader: None,
            page: PageRequest::default(),
        };
        assert_eq!(
            request.validate().unwrap_err().code,
            ErrorCode::InvalidArgument
        );
        request.project_id = "AANobbMI".into();
        request.page.limit = 0;
        assert_eq!(
            request.validate().unwrap_err().code,
            ErrorCode::InvalidArgument
        );
    }
}
