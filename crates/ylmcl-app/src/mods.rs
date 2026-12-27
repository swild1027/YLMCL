//! Local Mod listing and local-only file operations.
//!
//! The real writable `mods/` directory is the source of truth for a row; a
//! managed receipt only adds source identity and its sha1. Listing never hashes
//! player files, and local rows never pretend to have a source. Toggling/removal
//! of a managed row routes through the existing resource rules; a local file is
//! renamed/deleted in place after the game-directory scope lock.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use rayon::prelude::*;
use serde_json::Value;
use ylmcl_contract::{
    AcquisitionCategory, CheckModUpdatesRequest, CheckModUpdatesResponse, CommandError, ErrorCode,
    InstallLocalModRequest, ListLocalModsRequest, ListLocalModsResponse, LocalModMetadata,
    LocalModRemovePreview, LocalModRow, ModIssue, ModIssueCode, ModMetadataSource,
    ModUpdateApplyRequest, ModUpdateApplyResponse, ModUpdateCandidate, ModUpdateRow,
    ModUpdateState, PageRequest, RemoveLocalModRequest, RemoveLocalModResponse, ResourceFile,
    ResourceFilesRequest, ResourceHandleRequest, ResourceInstallRequest, ResourceReceipt,
    ResourceSetEnabledRequest, ResourceSource, SetLocalModEnabledRequest, VersionPoolIssue,
};
use ylmcl_orchestrator::zip::PackArchive;
use ylmcl_storage::{
    deployment::{CheckedFile, Identity},
    hash_bytes, sha1_hex, HashAlgorithm,
};

use crate::{resource_install, resource_source, runtime, AppService};

mod batch;
pub use batch::{ModBatchReport, ModToggleOutcome};

const MAX_METADATA_BYTES: usize = 1024 * 1024;
const METADATA_ENTRIES: &[&str] = &[
    "fabric.mod.json",
    "quilt.mod.json",
    // Some NeoForge builds ship an empty Forge descriptor beside the real one.
    "META-INF/neoforge.mods.toml",
    "META-INF/mods.toml",
    "mcmod.info",
    "META-INF/mcmod.info",
];

fn storage_error(path: &Path, action: &str, error: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!("cannot {action} {}: {error}", path.display()),
    )
}

fn invalid_argument(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::InvalidArgument, message)
}

fn relative_mods_prefix(root: &Path, writable: &Path) -> String {
    let mut prefix = String::new();
    if let Ok(nested) = writable.strip_prefix(root) {
        for component in nested.components() {
            if let std::path::Component::Normal(part) = component {
                prefix.push_str(&part.to_string_lossy());
                prefix.push('/');
            }
        }
    }
    prefix.push_str("mods/");
    prefix
}

fn relative_path(root: &Path, writable: &Path, file_name: &str) -> String {
    let mut path = relative_mods_prefix(root, writable);
    path.push_str(file_name);
    path
}

/// One opaque row key. The backend resolves it again from the directory instead
/// of trusting a caller-supplied path.
pub(crate) fn row_id(relative_path: &str) -> String {
    let digest = sha1_hex(format!("mod-row:{relative_path}").as_bytes());
    format!("row-{}", &digest[..16])
}

fn is_mod_receipt(receipt: &ResourceReceipt) -> bool {
    Path::new(&receipt.relative_path)
        .parent()
        .and_then(|parent| parent.file_name())
        .map(|name| name.to_string_lossy().eq_ignore_ascii_case("mods"))
        .unwrap_or(false)
}

fn truncate_description(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() > 1024 {
        trimmed.chars().take(1024).collect()
    } else {
        trimmed.to_string()
    }
}

// ---------------------------------------------------------------------------
// JAR metadata
// ---------------------------------------------------------------------------

fn json_authors(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|authors| {
            authors
                .iter()
                .filter_map(|author| {
                    author.as_str().map(str::to_string).or_else(|| {
                        author
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                })
                .filter(|name| !name.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn png_icon(data_dir: &Path, jar: &mut PackArchive, path: Option<&str>) -> Option<String> {
    let bytes = jar.read(path?, 24 * 1024).ok()?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    crate::raster::cache(data_dir, &bytes).ok()
}

fn json_icon(value: &Value) -> Option<&str> {
    value.as_str().or_else(|| {
        value
            .as_object()?
            .iter()
            .filter_map(|(size, path)| {
                Some((size.parse::<u32>().ok()?.abs_diff(64), path.as_str()?))
            })
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, path)| path)
    })
}

fn parse_fabric(
    bytes: &[u8],
    icon: impl FnOnce(Option<&str>) -> Option<String>,
) -> Option<LocalModMetadata> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let id = value.get("id").and_then(Value::as_str).map(str::to_string);
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| id.clone())?;
    let mut contained: Vec<String> = id.clone().into_iter().collect();
    if let Some(jars) = value.get("jars").and_then(Value::as_array) {
        for jar in jars {
            if let Some(nested) = jar.get("id").and_then(Value::as_str) {
                if !contained.iter().any(|existing| existing == nested) {
                    contained.push(nested.to_string());
                }
            }
        }
    }
    Some(LocalModMetadata {
        name,
        version: value
            .get("version")
            .and_then(Value::as_str)
            .map(str::to_string),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .map(truncate_description),
        authors: json_authors(value.get("authors")),
        icon_digest: icon(json_icon(&value["icon"])),
        mod_ids: id.into_iter().collect(),
        contained_mods: contained,
        source: ModMetadataSource::FabricModJson,
        client_only: value.get("environment").and_then(Value::as_str) == Some("client"),
    })
}

fn parse_quilt(
    bytes: &[u8],
    icon: impl FnOnce(Option<&str>) -> Option<String>,
) -> Option<LocalModMetadata> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let loader = value.get("quilt_loader")?;
    let id = loader.get("id").and_then(Value::as_str).map(str::to_string);
    let metadata = value.get("metadata").unwrap_or(&Value::Null);
    let name = metadata
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| id.clone())?;
    let contributors: Vec<String> = metadata
        .get("contributors")
        .and_then(Value::as_object)
        .map(|map| {
            map.values()
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Some(LocalModMetadata {
        name,
        version: loader
            .get("version")
            .and_then(Value::as_str)
            .map(str::to_string),
        description: metadata
            .get("description")
            .and_then(Value::as_str)
            .map(truncate_description),
        authors: contributors,
        icon_digest: icon(json_icon(&metadata["icon"])),
        mod_ids: id.clone().into_iter().collect(),
        contained_mods: id.into_iter().collect(),
        source: ModMetadataSource::QuiltModJson,
        client_only: false,
    })
}

/// Pick a primary identity from one mod block. Other blocks provide aliases,
/// not the primary mod's version. TOML comments and quoted strings are syntax.
fn parse_mods_toml(
    bytes: &[u8],
    icon: impl FnOnce(Option<&str>) -> Option<String>,
) -> Option<LocalModMetadata> {
    let text = std::str::from_utf8(bytes)
        .ok()?
        .trim_start_matches('\u{feff}');
    let doc: toml::Value = toml::from_str(text).ok()?;
    let entries = doc.get("mods")?.as_array()?;
    let first = entries
        .iter()
        .find(|item| item.get("modId").and_then(toml::Value::as_str).is_some())?;
    let field = |key| first.get(key).and_then(toml::Value::as_str);
    let id = field("modId")?;
    let contained = entries
        .iter()
        .filter_map(|item| item.get("modId")?.as_str().map(str::to_owned))
        .collect();
    Some(LocalModMetadata {
        name: field("displayName").unwrap_or(id).to_owned(),
        version: field("version").map(str::to_owned),
        description: field("description").map(truncate_description),
        authors: field("authors")
            .unwrap_or("")
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        icon_digest: icon(field("logoFile")),
        mod_ids: vec![id.to_owned()],
        contained_mods: contained,
        source: ModMetadataSource::ModsToml,
        client_only: false,
    })
}

// Legacy Forge packs were often written with literal line breaks inside
// descriptions or credits. Preserve them for display without weakening
// the parser for any other manifest, or accepting malformed escapes.
fn mcmod_document(bytes: &[u8]) -> Option<Value> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if bytes.len() > MAX_METADATA_BYTES {
        return None;
    }
    if let Ok(value) = serde_json::from_slice(bytes) {
        return Some(value);
    }
    let mut clean = Vec::with_capacity(bytes.len());
    let (mut quoted, mut escaped, mut changed) = (false, false, false);
    for &b in bytes {
        if escaped {
            escaped = false;
        } else if b == b'"' {
            quoted = !quoted;
        } else if quoted {
            match b {
                b'\\' => escaped = true,
                b'\r' | b'\n' => {
                    clean.extend_from_slice(if b == b'\n' { b"\\n" } else { b"\\r" });
                    changed = true;
                    continue;
                }
                _ => {}
            }
        }
        clean.push(b);
    }
    if !changed {
        return None;
    }
    serde_json::from_slice(&clean).ok()
}

fn parse_mcmod_info(
    bytes: &[u8],
    icon: impl FnOnce(Option<&str>) -> Option<String>,
) -> Option<LocalModMetadata> {
    let value = mcmod_document(bytes)?;
    let entries = value
        .as_array()
        .or_else(|| value.get("modList")?.as_array())?;
    let first = entries.first()?;
    let id = first
        .get("modid")
        .and_then(Value::as_str)
        .map(str::to_string);
    let name = first
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| id.clone())?;
    let contained: Vec<String> = entries
        .iter()
        .filter_map(|entry| entry.get("modid").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    Some(LocalModMetadata {
        name,
        version: first
            .get("version")
            .and_then(Value::as_str)
            .map(str::to_string),
        description: first
            .get("description")
            .and_then(Value::as_str)
            .map(truncate_description),
        icon_digest: icon(first.get("logoFile").and_then(Value::as_str)),
        authors: first
            .get("authorList")
            .and_then(Value::as_array)
            .map(|authors| {
                authors
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        mod_ids: id.into_iter().collect(),
        contained_mods: contained,
        source: ModMetadataSource::McmodInfo,
        client_only: false,
    })
}

/// Read metadata from one JAR. Errors are reported on the row instead of
/// hiding the file from the list.
fn read_jar_metadata(
    data_dir: &Path,
    path: &Path,
    file_name: &str,
) -> (LocalModMetadata, Vec<ModIssue>) {
    // The archive is seekable. Only its directory and bounded metadata entries
    // are read, regardless of the size of the mod's assets and classes.
    let mut jar = match PackArchive::open(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return (
                LocalModMetadata::from_file_name(file_name),
                vec![ModIssue {
                    code: ModIssueCode::UnreadableJar,
                    message: format!("cannot read JAR: {error}"),
                }],
            )
        }
    };
    let mut issues = Vec::new();
    for entry in METADATA_ENTRIES {
        match jar.read_optional(entry, MAX_METADATA_BYTES) {
            Ok(Some(metadata_bytes)) => {
                let icon = |path: Option<&str>| png_icon(data_dir, &mut jar, path);
                let parsed = match *entry {
                    "fabric.mod.json" => parse_fabric(&metadata_bytes, icon),
                    "quilt.mod.json" => parse_quilt(&metadata_bytes, icon),
                    "META-INF/mods.toml" | "META-INF/neoforge.mods.toml" => {
                        parse_mods_toml(&metadata_bytes, icon)
                    }
                    "mcmod.info" | "META-INF/mcmod.info" => parse_mcmod_info(&metadata_bytes, icon),
                    _ => None,
                };
                if let Some(metadata) = parsed {
                    return (metadata, issues);
                }
                issues.push(ModIssue {
                    code: ModIssueCode::MetadataUnreadable,
                    message: format!("{entry} exists but could not be parsed"),
                });
            }
            Ok(None) => {}
            Err(error) => {
                issues.push(ModIssue {
                    code: ModIssueCode::UnreadableJar,
                    message: format!("{entry}: {error}"),
                });
                return (LocalModMetadata::from_file_name(file_name), issues);
            }
        }
    }
    (LocalModMetadata::from_file_name(file_name), issues)
}

// ---------------------------------------------------------------------------
// Enumeration
// ---------------------------------------------------------------------------

struct DiskRow {
    active: Option<PathBuf>,
    disabled: Option<PathBuf>,
}

type DiskRows = (Vec<(String, DiskRow)>, Vec<VersionPoolIssue>);

fn collect_disk_rows(mods_dir: &Path) -> Result<DiskRows, CommandError> {
    let mut issues = Vec::new();
    let entries = match fs::read_dir(mods_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Vec::new(), issues))
        }
        Err(error) => return Err(storage_error(mods_dir, "read", error)),
    };
    let mut rows = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let mut base = entry.file_name().to_string_lossy().into_owned();
        let enabled = !base
            .as_bytes()
            .last_chunk::<9>()
            .is_some_and(|s| s.eq_ignore_ascii_case(b".disabled"));
        if !enabled {
            base.truncate(base.len() - ".disabled".len());
        }
        if !base
            .as_bytes()
            .last_chunk::<4>()
            .is_some_and(|s| s.eq_ignore_ascii_case(b".jar"))
        {
            continue;
        }
        let path = entry.path();
        let row = if enabled {
            DiskRow {
                active: Some(path),
                disabled: None,
            }
        } else {
            DiskRow {
                active: None,
                disabled: Some(path),
            }
        };
        rows.push((base, row));
    }
    // Stable sort also preserves read_dir's last-file-wins behavior when a
    // case-sensitive filesystem has several spellings of the disabled suffix.
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows.dedup_by(|(base, next), (previous, row)| {
        if base != previous {
            return false;
        }
        if next.active.is_some() {
            row.active = next.active.take();
        }
        if next.disabled.is_some() {
            row.disabled = next.disabled.take();
        }
        if let (Some(active), Some(_)) = (&row.active, &row.disabled) {
            issues.push(VersionPoolIssue {
                path: active.clone(),
                message: format!(
                    "{base} 同时存在启用和停用副本。请核对后移走不需要的一份；不会自动覆盖。"
                ),
            });
        }
        true
    });
    Ok((rows, issues))
}

fn describe_row(
    data_dir: &Path,
    relative_path: String,
    file_name: String,
    path: &Path,
    enabled: bool,
    receipt: Option<&ResourceReceipt>,
) -> LocalModRow {
    let description = read_jar_metadata(data_dir, path, &file_name);
    row_with_description(
        relative_path,
        file_name,
        path,
        enabled,
        receipt,
        description,
    )
}

// Cheap live metadata for display only. Keep the original fallback for
// unavailable attributes, unusual paths and other platforms.
fn display_size(path: &Path) -> Option<u64> {
    #[cfg(windows)]
    if let Some((false, len, _)) = ylmcl_storage::review_metadata(path) {
        return Some(len);
    }
    fs::metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
}

fn row_with_description(
    relative_path: String,
    file_name: String,
    path: &Path,
    enabled: bool,
    receipt: Option<&ResourceReceipt>,
    description: (LocalModMetadata, Vec<ModIssue>),
) -> LocalModRow {
    let size_bytes = display_size(path).unwrap_or(0);
    let (metadata, issues) = description;
    LocalModRow {
        row_id: row_id(&relative_path),
        file_name,
        relative_path,
        disk_path: path.to_path_buf(),
        enabled,
        size_bytes,
        sha1: receipt.map(|receipt| receipt.sha1.clone()),
        metadata,
        managed: receipt.is_some(),
        receipt_id: receipt.map(|receipt| receipt.receipt_id.clone()),
        source_id: receipt.map(|receipt| receipt.source_id.clone()),
        project_id: receipt.map(|receipt| receipt.project_id.clone()),
        project_icon_url: receipt.and_then(|receipt| receipt.project_icon_url.clone()),
        version_id: receipt.map(|receipt| receipt.version_id.clone()),
        file_id: receipt.map(|receipt| receipt.file_id.clone()),
        issues,
        dependency_warnings: Vec::new(),
    }
}

pub struct ModInventory {
    pub listing: ListLocalModsResponse,
    pub shared: bool,
    pub updates_allowed: Result<bool, CommandError>,
}

pub(crate) fn collect_rows(
    data_dir: &Path,
    instance_id: &str,
) -> Result<ListLocalModsResponse, CommandError> {
    collect_rows_with(data_dir, instance_id, false, None)
}

pub(crate) fn collect_rows_with(
    data_dir: &Path,
    instance_id: &str,
    use_index: bool,
    observed: Option<&[ResourceReceipt]>,
) -> Result<ListLocalModsResponse, CommandError> {
    let dirs = crate::game_files::GameDirs::load(data_dir, instance_id)?;
    collect_in_dirs(data_dir, instance_id, use_index, observed, dirs)
}

fn collect_in_dirs(
    data_dir: &Path,
    instance_id: &str,
    use_index: bool,
    observed: Option<&[ResourceReceipt]>,
    dirs: crate::game_files::GameDirs,
) -> Result<ListLocalModsResponse, CommandError> {
    let root = dirs.root;
    let writable = dirs.writable;
    let mods_dir = writable.join("mods");
    let (disk, mut issues) = collect_disk_rows(&mods_dir)?;
    let cache = (use_index && disk.len() >= 16)
        .then(|| ylmcl_storage::jar_index::JarIndex::open(&data_dir.join("cache/jars")))
        .flatten();
    let mut receipts = match observed {
        Some(all) => all
            .iter()
            .filter(|r| is_mod_receipt(r))
            .map(|r| (r.relative_path.to_ascii_lowercase(), r.clone()))
            .collect(),
        None => mod_receipts(data_dir, instance_id, &root),
    };
    let prefix = relative_mods_prefix(&root, &writable);
    let inputs: Vec<_> = disk
        .into_iter()
        .map(|(base, files)| {
            let relative_path = format!("{prefix}{base}");
            let receipt = if receipts.is_empty() {
                None
            } else {
                receipts.remove(&relative_path.to_ascii_lowercase())
            };
            (base, files, relative_path, receipt)
        })
        .collect();
    let describe = |(base, files, relative_path, receipt): (
        String,
        DiskRow,
        String,
        Option<ResourceReceipt>,
    )| {
        let active = files.active.is_some();
        let path = files.active.or(files.disabled).expect("a row has a file");
        let read = || read_jar_metadata(data_dir, &path, &base);
        let description = match cache.as_ref() {
            None => read(),
            Some(index) => index
                .describe(
                    &path,
                    "player-mod-v3",
                    |(meta, issues): &(LocalModMetadata, Vec<ModIssue>)| {
                        issues.is_empty()
                            && meta.icon_digest.as_ref().is_none_or(|hash| {
                                display_size(&data_dir.join("cache/rasters").join(hash)).is_some()
                            })
                    },
                    || Ok::<_, std::convert::Infallible>(read()),
                )
                .unwrap_or_else(|never| match never {}),
        };
        row_with_description(
            relative_path,
            base,
            &path,
            active,
            receipt.as_ref(),
            description,
        )
    };
    // All simultaneous listings share this cap. Small lists stay on the caller.
    static READERS: LazyLock<Option<rayon::ThreadPool>> = LazyLock::new(|| {
        let threads = std::thread::available_parallelism().ok()?.get().min(4);
        if threads < 2 {
            return None;
        }
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .ok()
    });
    let readers = (inputs.len() >= 64).then(|| READERS.as_ref()).flatten();
    let rows: Vec<_> = match readers {
        Some(pool) => pool.install(|| inputs.into_par_iter().map(describe).collect()),
        None => inputs.into_iter().map(describe).collect(),
    };
    for row in &rows {
        issues.extend(row.issues.iter().map(|issue| VersionPoolIssue {
            path: row.disk_path.clone(),
            message: format!("{}: {}", issue.code.as_str(), issue.message),
        }));
    }
    for receipt in receipts.into_values() {
        issues.push(VersionPoolIssue {
            path: mods_dir.join(&receipt.file_name),
            message: format!(
                "managed receipt {} has no matching file; it was not listed",
                receipt.receipt_id
            ),
        });
    }
    Ok(ListLocalModsResponse {
        instance_id: instance_id.to_string(),
        mods_dir,
        rows,
        issues,
    })
}

struct ResolvedRow {
    base: String,
    disk: DiskRow,
}

fn resolve_row(root: &Path, writable: &Path, wanted: &str) -> Result<ResolvedRow, CommandError> {
    let mods_dir = writable.join("mods");
    let (disk, _issues) = collect_disk_rows(&mods_dir)?;
    let prefix = relative_mods_prefix(root, writable);
    for (base, disk) in disk {
        let relative = format!("{prefix}{base}");
        if row_id(&relative) == wanted {
            return Ok(ResolvedRow { base, disk });
        }
    }
    Err(invalid_argument(format!(
        "row {wanted} does not exist in {}; refresh the list",
        mods_dir.display()
    )))
}

/// Observing one toggle needs the actual path and slot, not metadata
/// or dependency manifests for every JAR in the directory.
pub(crate) fn toggle_slot(
    root: &Path,
    writable: &Path,
    id: &str,
) -> Result<(String, PathBuf, bool), CommandError> {
    let row = resolve_row(root, writable, id)?;
    let enabled = row.disk.active.is_some();
    let path = row
        .disk
        .active
        .or(row.disk.disabled)
        .ok_or_else(|| invalid_argument("所选 Mod 已不存在。"))?;
    Ok((row.base, path, enabled))
}

struct ModRemoval {
    preview: LocalModRemovePreview,
    relative_path: String,
    receipt: Option<ResourceReceipt>,
    identity: Identity,
    sha1: String,
    // On Windows keep the selected object protected from ordinary in-place
    // writers until the final comparison and unlink finish.
    _file: CheckedFile,
}

fn local_removal_warnings(
    data: &Path,
    id: &str,
    row: &str,
    root: &Path,
    writable: &Path,
) -> Result<Vec<String>, CommandError> {
    let instance = crate::instances::load(data, id)?;
    let disk = collect_disk_rows(&writable.join("mods"))?.0;
    Ok(
        batch::LocalDependencies::observe(&instance, &relative_mods_prefix(root, writable), &disk)
            .warnings(&[row].into_iter().collect())
            .remove(row)
            .unwrap_or_default(),
    )
}

fn inspect_mod_removal(
    data: &Path,
    instance_id: &str,
    row_id: &str,
    dirs: &crate::game_files::GameDirs,
) -> Result<ModRemoval, CommandError> {
    let row = resolve_row(&dirs.root, &dirs.writable, row_id)?;
    let relative_path = relative_path(&dirs.root, &dirs.writable, &row.base);
    let enabled = row.disk.active.is_some();
    let path = match (row.disk.active, row.disk.disabled) {
        (Some(path), None) | (None, Some(path)) => path,
        _ => return Err(invalid_argument("启用与停用位置存在冲突，未确认删除对象。")),
    };
    let mods_dir = dirs.writable.join("mods");
    let writable = dirs
        .writable
        .canonicalize()
        .map_err(|e| storage_error(&dirs.writable, "inspect", e))?;
    if mods_dir
        .canonicalize()
        .map_err(|e| storage_error(&mods_dir, "inspect", e))?
        != writable.join("mods")
    {
        return Err(invalid_argument("Mod 目录已重定向，不能确认删除范围。"));
    }
    let mut file = CheckedFile::open(&path).map_err(|e| storage_error(&path, "inspect", e))?;
    let state = file
        .state()
        .map_err(|e| storage_error(&path, "inspect", e))?;
    let (sha1, strong) = file
        .digest()
        .map_err(|e| storage_error(&path, "verify", e))?;
    let receipt =
        mod_receipts(data, instance_id, &dirs.root).remove(&relative_path.to_ascii_lowercase());
    let dependency_warnings = if enabled {
        local_removal_warnings(data, instance_id, row_id, &dirs.root, &dirs.writable)?
    } else {
        vec![]
    };
    let subject = serde_json::to_vec(&(
        "mod-removal-v1",
        instance_id,
        row_id,
        &path,
        state.id,
        state.len,
        strong,
        receipt
            .as_ref()
            .map(|r| (&r.receipt_id, &r.sha1, r.enabled)),
    ))
    .map_err(|e| invalid_argument(e.to_string()))?;
    Ok(ModRemoval {
        preview: LocalModRemovePreview {
            dependency_warnings,
            disk_path: path,
            size_bytes: state.len,
            confirmation: hash_bytes(&subject, HashAlgorithm::Sha256),
        },
        relative_path,
        receipt,
        identity: state.id,
        sha1,
        _file: file,
    })
}

pub(crate) fn require_mod_removal_identity(
    path: &Path,
    identity: Identity,
) -> Result<(), CommandError> {
    let seen = CheckedFile::open(path)
        .and_then(|f| f.state())
        .map_err(|e| storage_error(path, "verify deletion target", e))?;
    if seen.id != identity {
        return Err(invalid_argument(
            "Mod 文件已被替换，未删除它。请刷新后重新确认。",
        ));
    }
    Ok(())
}

fn current_row(
    data_dir: &Path,
    instance_id: &str,
    relative_path: &str,
) -> Result<LocalModRow, CommandError> {
    let dirs = crate::game_files::GameDirs::load(data_dir, instance_id)?;
    let found = resolve_row(&dirs.root, &dirs.writable, &row_id(relative_path))?;
    let receipt =
        mod_receipts(data_dir, instance_id, &dirs.root).remove(&relative_path.to_ascii_lowercase());
    Ok(describe_resolved_row(
        data_dir,
        relative_path,
        found,
        receipt.as_ref(),
    ))
}

fn describe_resolved_row(
    data_dir: &Path,
    relative_path: &str,
    found: ResolvedRow,
    receipt: Option<&ResourceReceipt>,
) -> LocalModRow {
    let active = found.disk.active.as_deref();
    let path = active
        .or(found.disk.disabled.as_deref())
        .expect("found row has a file");
    describe_row(
        data_dir,
        relative_path.to_owned(),
        found.base,
        path,
        active.is_some(),
        receipt,
    )
}

fn mod_receipts(
    data_dir: &Path,
    instance_id: &str,
    root: &Path,
) -> BTreeMap<String, ResourceReceipt> {
    resource_install::instance_receipts(data_dir, instance_id, root)
        .into_iter()
        .filter(is_mod_receipt)
        .map(|receipt| (receipt.relative_path.to_ascii_lowercase(), receipt))
        .collect()
}

fn ensure_mod_updates_allowed(data_dir: &Path, instance_id: &str) -> Result<(), CommandError> {
    if crate::version_settings::overrides(data_dir, instance_id)?.disable_mod_updates == Some(true)
    {
        return Err(invalid_argument(
            "Mod updates are disabled for this version",
        ));
    }
    Ok(())
}

async fn ensure_managed_bytes(path: &Path, receipt: &ResourceReceipt) -> Result<(), CommandError> {
    let sha1 = ylmcl_storage::sha1_file(path)
        .await
        .map_err(|error| storage_error(path, "verify installed Mod", error))?;
    if !sha1.eq_ignore_ascii_case(&receipt.sha1) {
        return Err(invalid_argument(format!(
            "{} no longer matches the installed Mod receipt; the file was left in place",
            path.display()
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Operations
// ---------------------------------------------------------------------------

impl AppService {
    pub fn list_local_mods(
        &self,
        request: ListLocalModsRequest,
    ) -> Result<ListLocalModsResponse, CommandError> {
        let data = self.require_data_dir()?;
        collect_rows_with(data, &request.instance_id, true, None)
    }

    /// List against one resolved layout. Keep the independent post-scan
    /// check because a player can change isolation while JARs are open.
    pub fn mod_inventory(&self, id: &str) -> Result<ModInventory, CommandError> {
        let data = self.require_data_dir()?;
        let dirs = crate::game_files::GameDirs::load(data, id)?;
        let shared = dirs.shared;
        let listing = collect_in_dirs(data, id, true, None, dirs)?;
        let updates_allowed = match crate::instances::load(data, id) {
            Ok(instance) => {
                let now = crate::game_files::GameDirs::for_instance(&instance)?;
                if now.shared != shared || now.writable.join("mods") != listing.mods_dir {
                    return Err(invalid_argument(
                        "读取期间实例目录布局已变化，请刷新 Mod 列表。",
                    ));
                }
                Ok(instance.document.settings.disable_mod_updates != Some(true))
            }
            Err(error) => Err(error),
        };
        Ok(ModInventory {
            listing,
            shared,
            updates_allowed,
        })
    }

    /// Enable or disable one row. A managed row goes through the existing
    /// resource rules (dependency guard + receipt); a player file is renamed
    /// in place. Returns the row as it exists after the operation.
    pub fn set_local_mod_enabled(
        &self,
        request: SetLocalModEnabledRequest,
    ) -> Result<LocalModRow, CommandError> {
        let instance = self.instance(&request.instance_id)?;
        let scope = runtime::SessionScope::for_game_dir(&instance.game_dir);
        let guard = runtime::GameWriteGuard::acquire(
            &self.coordination,
            scope,
            runtime::BusyOwner::Config("mod-toggle".into()),
        )?;
        self.set_local_mod_enabled_locked(request, &guard)
    }
    pub(crate) fn set_local_mod_enabled_locked(
        &self,
        request: SetLocalModEnabledRequest,
        guard: &runtime::GameWriteGuard,
    ) -> Result<LocalModRow, CommandError> {
        let data_dir = self.require_data_dir()?;
        let dirs = crate::game_files::GameDirs::for_write(data_dir, &request.instance_id, guard)?;
        let root = dirs.root;
        let writable = dirs.writable;
        let resolved = resolve_row(&root, &writable, &request.row_id)?;
        let relative = relative_path(&root, &writable, &resolved.base);
        // Use the observed spelling when the suffix was changed externally.
        let mods = writable.join("mods");
        let active = resolved
            .disk
            .active
            .unwrap_or_else(|| mods.join(&resolved.base));
        let disabled = resolved
            .disk
            .disabled
            .unwrap_or_else(|| mods.join(format!("{}.disabled", resolved.base)));
        let observed = resource_install::observe_resource_slot(&active, &disabled)?
            .ok_or_else(|| invalid_argument("Mod 文件已缺失，请刷新列表。"))?;
        let mut local = if observed && !request.enabled {
            local_removal_warnings(
                data_dir,
                &request.instance_id,
                &request.row_id,
                &root,
                &writable,
            )?
        } else {
            Vec::new()
        };
        let receipt = mod_receipts(data_dir, &request.instance_id, &root)
            .remove(&relative.to_ascii_lowercase());
        let choice = crate::modpack::pack_intent::prepare(
            data_dir,
            &request.instance_id,
            &root,
            &relative,
            if request.enabled {
                crate::modpack::pack_intent::Choice::Keep
            } else {
                crate::modpack::pack_intent::Choice::Disabled
            },
        )?;

        if let Some(receipt) = receipt {
            let updated = self.set_resource_enabled_locked(
                ResourceSetEnabledRequest {
                    instance_id: request.instance_id.clone(),
                    receipt_id: receipt.receipt_id,
                    enabled: request.enabled,
                },
                guard,
                None,
            )?;
            // Return the actual row observed by this entry point rather than silently
            // substituting the desired flag or a stale receipt.
            let found = resolve_row(&root, &writable, &request.row_id)?;
            let receipt = (is_mod_receipt(&updated)
                && updated.relative_path.eq_ignore_ascii_case(&relative))
            .then_some(&updated.receipt);
            if found.disk.active.is_some() != request.enabled
                || found.disk.disabled.is_some() == request.enabled
            {
                return Err(invalid_argument("未确认 Mod 的启用状态，请刷新后检查。"));
            }
            let mut row = describe_resolved_row(data_dir, &relative, found, receipt);
            row.dependency_warnings = updated.dependency_warnings;
            row.dependency_warnings.append(&mut local);
            if let Some(choice) = choice {
                choice.settle()?;
            }
            return Ok(row);
        }

        resource_install::set_resource_slot(&active, &disabled, observed, request.enabled)?;
        if let Some(choice) = choice {
            choice.settle()?;
        }
        let mut row = describe_row(
            data_dir,
            relative,
            resolved.base,
            if request.enabled { &active } else { &disabled },
            request.enabled,
            None,
        );
        row.dependency_warnings = local;
        Ok(row)
    }

    /// Read only the selected JAR, not all Mod contents.
    pub fn local_mod_remove_preview(
        &self,
        instance_id: &str,
        row_id: &str,
    ) -> Result<LocalModRemovePreview, CommandError> {
        let data = self.require_data_dir()?;
        let dirs = crate::game_files::GameDirs::load(data, instance_id)?;
        dirs.require_isolation()?;
        Ok(inspect_mod_removal(data, instance_id, row_id, &dirs)?.preview)
    }

    pub fn remove_local_mod(
        &self,
        request: RemoveLocalModRequest,
    ) -> Result<RemoveLocalModResponse, CommandError> {
        let data = self.require_data_dir()?;
        let instance = self.instance(&request.instance_id)?;
        let scope = runtime::SessionScope::for_game_dir(&instance.game_dir);
        let guard = runtime::GameWriteGuard::acquire(
            &self.coordination,
            scope,
            runtime::BusyOwner::Config("mod-remove".into()),
        )?;
        let dirs = crate::game_files::GameDirs::for_write(data, &request.instance_id, &guard)?;
        let observed = inspect_mod_removal(data, &request.instance_id, &request.row_id, &dirs)?;
        if request.confirmation != observed.preview.confirmation {
            return Err(invalid_argument(
                "Mod 文件或删除范围已变化，未删除它。请刷新后重新确认。",
            ));
        }
        let path = &observed.preview.disk_path;
        let choice = crate::modpack::pack_intent::prepare(
            data,
            &request.instance_id,
            &dirs.root,
            &observed.relative_path,
            crate::modpack::pack_intent::Choice::Removed,
        )?;
        let mut dependency_warnings = if let Some(receipt) = observed.receipt {
            self.remove_resource_locked(
                &ResourceHandleRequest {
                    instance_id: request.instance_id.clone(),
                    receipt_id: receipt.receipt_id,
                },
                &guard,
                Some((path, observed.identity, &observed.sha1)),
                None,
            )?
        } else {
            require_mod_removal_identity(path, observed.identity)?;
            fs::remove_file(path).map_err(|error| storage_error(path, "remove", error))?;
            Vec::new()
        };
        dependency_warnings.extend(observed.preview.dependency_warnings);
        dependency_warnings.sort();
        dependency_warnings.dedup();
        if let Some(choice) = choice {
            choice.settle()?;
        }
        Ok(RemoveLocalModResponse {
            instance_id: request.instance_id,
            row_id: request.row_id,
            relative_path: observed.relative_path,
            removed: true,
            dependency_warnings,
        })
    }

    /// Copy one player-selected JAR into the writable `mods/` directory. No
    /// receipt is created: the source is the player's own file.
    pub fn install_local_mod(
        &self,
        request: InstallLocalModRequest,
    ) -> Result<LocalModRow, CommandError> {
        let data_dir = self.require_data_dir()?;
        let instance = self.instance(&request.instance_id)?;
        let source = &request.path;
        let metadata = fs::metadata(source).map_err(|error| {
            invalid_argument(format!("cannot access {}: {error}", source.display()))
        })?;
        if !metadata.is_file() {
            return Err(invalid_argument(format!(
                "{} is not a file",
                source.display()
            )));
        }
        let source_name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid_argument("the selected file has no usable name"))?;
        if !source_name.to_lowercase().ends_with(".jar") {
            return Err(invalid_argument(
                "only .jar files can be installed as local Mods",
            ));
        }
        let file_name = resource_source::safe_file_name(source_name)?;
        let scope = runtime::SessionScope::for_game_dir(&instance.game_dir);
        let owner = runtime::BusyOwner::Config("mod-install".to_string());
        let guard = runtime::GameWriteGuard::acquire(&self.coordination, scope, owner)?;
        let dirs = crate::game_files::GameDirs::for_write(data_dir, &request.instance_id, &guard)?;
        let root = dirs.root;
        let writable = dirs.writable;
        let mods_dir = crate::player::checked_under(&writable, Path::new("mods"))?;
        let enabled_destination = mods_dir.join(&file_name);
        let disabled_destination = mods_dir.join(format!("{file_name}.disabled"));
        let observed =
            resource_install::observe_resource_slot(&enabled_destination, &disabled_destination)?;
        let enabled = observed == Some(true);
        let disabled = observed == Some(false);
        if (enabled || disabled) && !request.overwrite {
            return Err(invalid_argument(format!(
                "{file_name} already exists in the Mod directory; choose a different file or allow replacing it"
            )));
        }
        let destination = if disabled {
            disabled_destination
        } else {
            enabled_destination
        };
        fs::create_dir_all(&mods_dir).map_err(|error| storage_error(&mods_dir, "create", error))?;
        let mut staged = tempfile::NamedTempFile::new_in(&mods_dir)
            .map_err(|error| storage_error(&mods_dir, "stage replacement", error))?;
        let mut input =
            fs::File::open(source).map_err(|error| storage_error(source, "open", error))?;
        std::io::copy(&mut input, staged.as_file_mut())
            .map_err(|error| storage_error(staged.path(), "copy", error))?;
        staged
            .as_file()
            .sync_all()
            .map_err(|error| storage_error(staged.path(), "sync", error))?;
        drop(input);
        let staged = staged.into_temp_path();
        let relative_path = relative_path(&root, &writable, &file_name);
        let choice = if !enabled && !disabled {
            crate::modpack::pack_intent::reinstall(
                data_dir,
                &request.instance_id,
                &root,
                &relative_path,
                &staged,
            )?
        } else {
            None
        };
        if request.overwrite {
            if enabled || disabled {
                crate::managed_sharing::remember_local_replacement(
                    data_dir,
                    &request.instance_id,
                    &writable,
                    &relative_path,
                )?;
            }
            ylmcl_storage::atomic::publish_staged_blocking(staged, &destination)
                .map_err(|error| storage_error(&destination, "publish", error))?;
        } else {
            ylmcl_storage::atomic::publish_new_path(staged, &destination)
                .map_err(|error| storage_error(&destination, "publish", error))?;
        }
        if let Some(choice) = choice {
            choice.settle()?;
        }
        current_row(data_dir, &request.instance_id, &relative_path)
    }

    /// Check source-confirmed rows for a newer compatible release. Local rows
    /// are counted as unverified and never queried.
    pub async fn check_local_mod_updates(
        &self,
        request: CheckModUpdatesRequest,
    ) -> Result<CheckModUpdatesResponse, CommandError> {
        let data_dir = self.require_data_dir()?;
        ensure_mod_updates_allowed(data_dir, &request.instance_id)?;
        let dirs = crate::game_files::GameDirs::load(data_dir, &request.instance_id)?;
        let (disk, _) = collect_disk_rows(&dirs.writable.join("mods"))?;
        let receipts = mod_receipts(data_dir, &request.instance_id, &dirs.root);
        let mut queries = BTreeMap::new();
        let mut managed = Vec::new();
        let mut unverified_rows = 0;
        let prefix = relative_mods_prefix(&dirs.root, &dirs.writable);
        for (base, _) in disk {
            let relative = format!("{prefix}{base}");
            let Some(receipt) = receipts.get(&relative.to_ascii_lowercase()) else {
                unverified_rows += 1;
                continue;
            };
            let key = receipt_query_key(receipt);
            let source = match receipt.source_id.as_str() {
                "modrinth-v2" => Some(ResourceSource::Modrinth),
                "curseforge-v1" => Some(ResourceSource::CurseForge),
                _ => None,
            };
            if let Some(source) = source {
                queries
                    .entry(key.clone())
                    .or_insert_with(|| ResourceFilesRequest {
                        source,
                        project_id: receipt.project_id.clone(),
                        game_version: receipt.game_version.clone(),
                        loader: receipt.loader.clone(),
                        page: PageRequest::default(),
                    });
            }
            managed.push((row_id(&relative), receipt, key));
        }
        // Fetch each source/project/filter combination once with a bounded set
        // of in-flight catalog calls. The results are rejoined in disk order.
        let mut pending = queries.into_iter();
        let mut workers = tokio::task::JoinSet::new();
        let mut results = BTreeMap::new();
        loop {
            for (key, request) in pending.by_ref().take(4 - workers.len()) {
                let service = self.clone();
                workers.spawn(async move { (key, service.list_resource_files(request).await) });
            }
            let Some(result) = workers.join_next().await else {
                break;
            };
            let (key, result) = result.map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("mod update query ended unexpectedly: {error}"),
                )
            })?;
            results.insert(key, result);
        }
        let rows = managed
            .into_iter()
            .map(|(id, receipt, key)| match results.get(&key) {
                Some(files) => update_row_from_files(receipt, id, files),
                None => ModUpdateRow {
                    row_id: id,
                    source_id: Some(receipt.source_id.clone()),
                    project_id: Some(receipt.project_id.clone()),
                    current_file_id: Some(receipt.file_id.clone()),
                    state: ModUpdateState::SourceUnknown,
                    candidate: None,
                    message: Some(format!(
                        "source {} has no update query yet",
                        receipt.source_id
                    )),
                },
            })
            .collect();
        Ok(CheckModUpdatesResponse {
            instance_id: request.instance_id,
            rows,
            unverified_rows,
        })
    }

    /// Replace one verified managed Mod in its current slot. Keeping the slot
    /// also keeps the row identity and the active/disabled file suffix.
    pub async fn apply_local_mod_update(
        &self,
        request: ModUpdateApplyRequest,
    ) -> Result<ModUpdateApplyResponse, CommandError> {
        let task = self.start_download(ylmcl_contract::DownloadRecipe::ModUpdate(request))?;
        self.download_result(&task.task_id).await
    }

    pub(crate) fn bind_mod_update(
        &self,
        request: &mut ModUpdateApplyRequest,
    ) -> Result<(), CommandError> {
        if request.confirmed_from.is_none() {
            let data = self.require_data_dir()?;
            let dirs = crate::game_files::GameDirs::load(data, &request.instance_id)?;
            let row = resolve_row(&dirs.root, &dirs.writable, &request.row_id)?;
            let relative = relative_path(&dirs.root, &dirs.writable, &row.base);
            let receipt = mod_receipts(data, &request.instance_id, &dirs.root)
                .remove(&relative.to_ascii_lowercase())
                .ok_or_else(|| invalid_argument("缺少安装记录，请重新检查更新"))?;
            request.confirmed_from = Some((receipt.file_id, receipt.sha1));
        }
        Ok(())
    }
    pub(crate) async fn run_mod_update(
        &self,
        job: &crate::job::Job,
        request: ModUpdateApplyRequest,
    ) -> Result<ModUpdateApplyResponse, CommandError> {
        request.validate()?;
        let data_dir = self.require_data_dir()?;
        let instance = crate::instances::load(data_dir, &request.instance_id)?;
        let scope = runtime::SessionScope::for_instance(&instance);
        let owner = runtime::BusyOwner::Config("mod-update".into());
        let guard = runtime::GameWriteGuard::acquire(&self.coordination, scope, owner)?;
        ensure_mod_updates_allowed(data_dir, &request.instance_id)?;

        let dirs = crate::game_files::GameDirs::for_write(data_dir, &request.instance_id, &guard)?;
        let row = resolve_row(&dirs.root, &dirs.writable, &request.row_id)?;
        let (installed, enabled) = match (row.disk.active, row.disk.disabled) {
            (Some(path), None) => (path, true),
            (None, Some(path)) => (path, false),
            _ => {
                return Err(invalid_argument(
                    "resolve the duplicate enabled and disabled Mod files first",
                ))
            }
        };
        let relative = relative_path(&dirs.root, &dirs.writable, &row.base);
        let receipts =
            resource_install::instance_receipts(data_dir, &request.instance_id, &dirs.root);
        let old = receipts
            .iter()
            .find(|receipt| {
                receipt.relative_path.eq_ignore_ascii_case(&relative) && is_mod_receipt(receipt)
            })
            .ok_or_else(|| invalid_argument("this Mod has no verified source receipt"))?;
        resource_install::check_slot(&dirs, old)?;
        if old.source_id != request.source_id || old.project_id != request.project_id {
            return Err(invalid_argument(
                "the selected Mod row no longer belongs to this source project",
            ));
        }
        let expected_sha1 = request.expected_sha1.trim();
        if old.file_id == request.file_id {
            if old.version_id != request.version_id || !old.sha1.eq_ignore_ascii_case(expected_sha1)
            {
                return Err(invalid_argument(
                    "the confirmed Mod file no longer matches its receipt",
                ));
            }
            ensure_managed_bytes(&installed, old).await?;
            resource_install::compact_recovered_receipt(data_dir, old);
            return Ok(ModUpdateApplyResponse {
                row: describe_row(data_dir, relative, row.base, &installed, enabled, Some(old)),
                instance_id: request.instance_id,
                previous_sha1: None,
                previous_file_id: None,
            });
        }
        if !request
            .confirmed_from
            .as_ref()
            .is_some_and(|(id, hash)| id == &old.file_id && hash.eq_ignore_ascii_case(&old.sha1))
        {
            return Err(invalid_argument(
                "原安装记录已变化或旧任务缺少原版本凭据，请重新检查并确认更新。",
            ));
        }
        let source = match old.source_id.as_str() {
            "modrinth-v2" => ResourceSource::Modrinth,
            "curseforge-v1" => ResourceSource::CurseForge,
            _ => return Err(invalid_argument("the source does not support Mod updates")),
        };
        let loader = crate::source::loader_component(&instance.document.components)?
            .ok_or_else(|| invalid_argument("the version needs a supported Mod loader"))?;
        let candidate_request = ResourceInstallRequest {
            file_label: None,
            source,
            instance_id: request.instance_id.clone(),
            project_id: request.project_id,
            game_version: instance.game_version()?,
            loader: Some(loader.id.clone()),
            file_id: request.file_id,
            expected_sha1: Some(expected_sha1.to_string()),
            target: None,
        };
        let file = job
            .metadata(|| {
                self.resolve_resource_install_file(&candidate_request, AcquisitionCategory::Mod)
            })
            .await?;
        let file_name = resource_source::safe_file_name(&file.file_name)?;
        if file.version_id != request.version_id
            || file.version_id != candidate_request.file_id
            || file_name != request.file_name
            || !file_name.to_ascii_lowercase().ends_with(".jar")
        {
            return Err(invalid_argument(
                "the source file no longer matches the confirmed Mod update",
            ));
        }

        let mut dependency_warnings = Vec::new();
        if enabled {
            let assessment = resource_install::assess_dependency_transition(
                &dirs.root,
                &receipts,
                Some(old),
                Some(resource_install::DependencySubject {
                    source_id: &old.source_id,
                    project_id: &old.project_id,
                    version_id: &file.version_id,
                    file_id: &candidate_request.file_id,
                    relative_path: &relative,
                    dependencies: &file.dependencies,
                }),
            );
            dependency_warnings = assessment.warnings.into_iter().map(|w| w.message).collect();
            if let Some(problem) = assessment.blocking {
                return Err(problem);
            }
        }

        let resume_for =
            installed.with_file_name(format!(".ylmcl-update-{}.staged", row_id(&relative)));
        let staged = if file.sha1.eq_ignore_ascii_case(&old.sha1) {
            if file.size != old.size_bytes {
                return Err(invalid_argument("同摘要发行文件的长度与安装记录不符"));
            }
            None
        } else {
            Some(self.stage_resource_file(job, &file, &resume_for).await?)
        };
        let next = ResourceReceipt {
            version_id: file.version_id,
            file_id: candidate_request.file_id,
            sha1: file.sha1,
            size_bytes: file.size,
            game_version: candidate_request.game_version,
            loader: candidate_request.loader,
            enabled,
            dependencies: file.dependencies,
            installed_unix_ms: crate::unix_ms(),
            ..old.clone()
        };
        next.validate()?;
        job.admit_publication().await?;
        ensure_managed_bytes(&installed, old).await?;
        resource_install::publish_resource(
            data_dir,
            &dirs,
            resource_install::Placement::Replace(old),
            &next,
            staged,
        )?;
        let mut row = describe_row(
            data_dir,
            relative,
            row.base,
            &installed,
            enabled,
            Some(&next),
        );
        row.dependency_warnings = dependency_warnings;
        Ok(ModUpdateApplyResponse {
            row,
            instance_id: request.instance_id,
            previous_sha1: Some(old.sha1.clone()),
            previous_file_id: Some(old.file_id.clone()),
        })
    }
}

fn receipt_query_key(receipt: &ResourceReceipt) -> (String, String, String, Option<String>) {
    (
        receipt.source_id.clone(),
        receipt.project_id.clone(),
        receipt.game_version.clone(),
        receipt.loader.clone(),
    )
}

fn update_row_from_files(
    receipt: &ResourceReceipt,
    row_id: String,
    files: &Result<ylmcl_contract::ResourceFilesResponse, CommandError>,
) -> ModUpdateRow {
    let base = ModUpdateRow {
        row_id,
        source_id: Some(receipt.source_id.clone()),
        project_id: Some(receipt.project_id.clone()),
        current_file_id: Some(receipt.file_id.clone()),
        state: ModUpdateState::CheckFailed,
        candidate: None,
        message: None,
    };
    match files {
        Err(error) => ModUpdateRow {
            state: ModUpdateState::CheckFailed,
            message: Some(error.message.clone()),
            ..base
        },
        Ok(response) => {
            let Some(latest) = response.files.first() else {
                return ModUpdateRow {
                    state: ModUpdateState::NoCompatibleRelease,
                    message: response.empty_reason.clone(),
                    ..base
                };
            };
            if latest.file_id == receipt.file_id {
                return ModUpdateRow {
                    state: ModUpdateState::UpToDate,
                    ..base
                };
            }
            ModUpdateRow {
                state: ModUpdateState::UpdateAvailable,
                candidate: Some(candidate_from_file(latest)),
                ..base
            }
        }
    }
}

fn candidate_from_file(file: &ResourceFile) -> ModUpdateCandidate {
    ModUpdateCandidate {
        file_id: file.file_id.clone(),
        version_id: file.version_id.clone(),
        version_number: file
            .version_number
            .clone()
            .or_else(|| file.version_name.clone())
            .unwrap_or_else(|| file.file_name.clone()),
        file_name: file.file_name.clone(),
        downloads: file.downloads.unwrap_or(0),
        checksum: file.checksum.clone(),
    }
}

/// The game version and loader of the installed row, used by tests and callers
/// that ask "why is there no update". Exposure stays read-only.
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in data {
            crc ^= *byte as u32;
            for _ in 0..8 {
                let carry = crc & 1;
                crc = (crc >> 1) ^ if carry != 0 { 0xEDB8_8320 } else { 0 };
            }
        }
        !crc
    }

    /// Minimal stored ZIP for metadata fixtures; no external writer dependency.
    fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            let crc = crc32(data);
            out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);

            central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let directory_offset = out.len() as u32;
        let directory_size = central.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&directory_size.to_le_bytes());
        out.extend_from_slice(&directory_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn fabric_metadata_names_a_row_without_inventing_a_version() {
        let temp = TempDir::new().unwrap();
        let jar = temp.path().join("example.jar");
        fs::write(
            &jar,
            stored_zip(&[(
                "fabric.mod.json",
                br#"{"id":"example","name":"Example Mod","version":"1.2.3","description":"d","authors":["Alice"]}"#,
            )]),
        )
        .unwrap();
        let (metadata, issues) = read_jar_metadata(jar.parent().unwrap(), &jar, "example.jar");
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(metadata.name, "Example Mod");
        assert_eq!(metadata.version.as_deref(), Some("1.2.3"));
        assert_eq!(metadata.source, ModMetadataSource::FabricModJson);
        assert_eq!(metadata.authors, vec!["Alice".to_string()]);
    }

    #[test]
    fn forge_metadata_reads_the_first_mod_block() {
        let toml = b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"example\"\ndisplayName=\"Example Forge\"\nversion=\"2.0\"\nauthors=\"A, B\"\ndescription='''line one\nline two'''\n";
        let metadata = parse_mods_toml(toml, |_| None).unwrap();
        assert_eq!(metadata.name, "Example Forge");
        assert_eq!(metadata.version.as_deref(), Some("2.0"));
        assert_eq!(metadata.authors, vec!["A".to_string(), "B".to_string()]);
        assert!(metadata.description.unwrap().contains("line two"));
    }

    #[test]
    fn neoforge_reads_its_descriptor_before_the_forge_placeholder() {
        let temp = TempDir::new().unwrap();
        let jar = temp.path().join("example.jar");
        fs::write(
            &jar,
            stored_zip(&[
                ("META-INF/mods.toml", b""),
                (
                    "META-INF/neoforge.mods.toml",
                    b"[[mods]]\nmodId='example'\ndisplayName='Example NeoForge'\n",
                ),
            ]),
        )
        .unwrap();
        let (metadata, issues) = read_jar_metadata(jar.parent().unwrap(), &jar, "example.jar");
        assert_eq!(metadata.name, "Example NeoForge");
        assert!(issues.is_empty(), "{issues:?}");
    }

    #[test]
    fn detects_a_mod_with_both_enabled_and_disabled_files() {
        let temp = TempDir::new().unwrap();
        let active = temp.path().join("example.jar");
        fs::write(&active, "").unwrap();
        let disabled = temp.path().join("example.jar.DISABLED");
        fs::write(&disabled, "").unwrap();
        fs::write(temp.path().join("A.JAR"), "").unwrap();
        fs::write(temp.path().join("unrelated.txt.DISABLED"), "").unwrap();
        fs::write(temp.path().join("测试.jar.disabled"), "").unwrap();
        let (rows, issues) = collect_disk_rows(temp.path()).unwrap();
        let names: Vec<_> = rows.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["A.JAR", "example.jar", "测试.jar"]);
        assert_eq!(rows[1].1.active.as_ref(), Some(&active));
        assert_eq!(rows[1].1.disabled.as_ref(), Some(&disabled));
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].path, active);
    }

    #[test]
    fn jar_lookups_keep_entry_identity_before_and_after_sorted_enumeration() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("indexed.jar");
        for entry in ["assets/preview", r"assets\preview"] {
            fs::write(
                &path,
                stored_zip(&[("z", b"last"), (entry, b"icon"), ("a", b"first")]),
            )
            .unwrap();
            let mut jar = PackArchive::open(&path).unwrap();
            assert_eq!(jar.read("assets/preview", 4).unwrap(), b"icon");
            assert_eq!(
                jar.names().collect::<Vec<_>>(),
                ["a", "assets/preview", "z"]
            );
            assert_eq!(jar.read("z", 4).unwrap(), b"last");
            assert!(jar.read_optional("missing", 4).unwrap().is_none());
        }
    }

    #[test]
    fn an_unreadable_jar_keeps_the_row_with_a_reported_issue() {
        let temp = TempDir::new().unwrap();
        let jar = temp.path().join("broken.jar");
        fs::write(&jar, b"not a zip").unwrap();
        let (metadata, issues) = read_jar_metadata(jar.parent().unwrap(), &jar, "broken.jar");
        assert_eq!(metadata.name, "broken");
        assert_eq!(metadata.source, ModMetadataSource::FileName);
        assert!(!issues.is_empty());
    }

    #[test]
    fn nested_fabric_jars_and_multiple_forge_blocks_are_listed_in_details() {
        let fabric = br#"{"id":"outer","name":"Outer","jars":[{"id":"inner"},{"id":"outer"}]}"#;
        let metadata = parse_fabric(fabric, |_| None).unwrap();
        assert_eq!(metadata.mod_ids, vec!["outer".to_string()]);
        assert_eq!(
            metadata.contained_mods,
            vec!["outer".to_string(), "inner".to_string()]
        );

        let toml = b"[[mods]]\nmodId=\"one\"\ndisplayName=\"First\"\n[[mods]]\nmodId=\"two\"\ndisplayName=\"Second\"\n";
        let metadata = parse_mods_toml(toml, |_| None).unwrap();
        assert_eq!(metadata.name, "First");
        assert_eq!(metadata.mod_ids, vec!["one".to_string()]);
        assert_eq!(
            metadata.contained_mods,
            vec!["one".to_string(), "two".to_string()]
        );
    }

    #[test]
    fn raw_line_breaks_are_local_to_legacy_strings() {
        let data=b"\xef\xbb\xbf[\n{\"modid\":\"a\",\"name\":\"A\",\"description\":\"first \\\"x\\\"\r\nsecond \\\\ end\"},\n{\"modid\":\"b\",\"credits\":\"raw\nline\"}]";
        let result = parse_mcmod_info(data, |_| None).unwrap();
        assert_eq!(
            result.description.as_deref(),
            Some("first \"x\"\r\nsecond \\ end")
        );
        assert_eq!(result.contained_mods, ["a", "b"]);
        assert!(mcmod_document(b"[{\"name\":\"bad\\\nline\"}]").is_none());
        assert!(mcmod_document(b"[{\"name\":\"bad\nline\",}]").is_none());
        assert!(mcmod_document(b"[{\"name\":\"bad\0name\"}]").is_none());
    }

    #[test]
    fn root_legacy_and_commented_toml_keep_the_declared_identity() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("renamed.jar");
        fs::write(&path, stored_zip(&[("mcmod.info", br#"{"modListVersion":2,"modList":[{"modid":"legacy","version":"1","name":"Legacy"}]}"#)])).unwrap();
        let (legacy, issues) = read_jar_metadata(temp.path(), &path, "renamed.jar");
        assert!(issues.is_empty());
        assert_eq!(legacy.mod_ids, ["legacy"]);
        let toml = b"[[mods]] # section\nmodId='present' #mandatory\ndisplayName='Name #1' # note\nversion='1'\n";
        let modern = parse_mods_toml(toml, |_| None).unwrap();
        assert_eq!(modern.mod_ids, ["present"]);
        assert_eq!(modern.name, "Name #1");
    }

    #[test]
    fn mcmod_info_falls_back_to_file_name_when_empty() {
        assert!(parse_mcmod_info(b"[]", |_| None).is_none());
        let fallback = LocalModMetadata::from_file_name("plain.jar");
        assert_eq!(fallback.name, "plain");
        assert_eq!(fallback.version, None);
    }

    #[test]
    fn a_row_id_binds_the_relative_path_and_not_the_callers_string() {
        let first = row_id("mods/example.jar");
        assert_eq!(first, row_id("mods/example.jar"));
        assert_ne!(first, row_id("mods/other.jar"));
    }

    fn page() -> ylmcl_contract::PageInfo {
        ylmcl_contract::PageInfo {
            offset: 0,
            limit: 20,
            total: None,
            has_more: false,
        }
    }

    fn file(file_id: &str, version_number: &str) -> ResourceFile {
        ResourceFile {
            source_id: "modrinth-v2".into(),
            project_id: "p".into(),
            version_id: format!("v-{file_id}"),
            file_id: file_id.into(),
            file_name: format!("example-{file_id}.jar"),
            version_name: None,
            version_number: Some(version_number.into()),
            published_at: None,
            downloads: Some(10),
            game_versions: vec!["1.20.1".into()],
            loaders: vec!["fabric".into()],
            release_channel: None,
            checksum: None,
            size_bytes: Some(1),
            dependencies: Vec::new(),
            availability: ylmcl_contract::AcquisitionAvailability::CompatibilityUnknown,
        }
    }

    fn receipt(file_id: &str) -> ResourceReceipt {
        ResourceReceipt {
            receipt_id: "r".into(),
            instance_id: "i".into(),
            source_id: "modrinth-v2".into(),
            project_icon_url: None,
            project_id: "p".into(),
            version_id: "v1".into(),
            file_id: file_id.into(),
            file_name: "example.jar".into(),
            relative_path: "mods/example.jar".into(),
            sha1: "0".repeat(40),
            size_bytes: 1,
            game_version: "1.20.1".into(),
            loader: Some("fabric".into()),
            enabled: true,
            dependencies: Vec::new(),
            installed_unix_ms: 0,
        }
    }

    fn row() -> LocalModRow {
        LocalModRow {
            row_id: row_id("mods/example.jar"),
            file_name: "example.jar".into(),
            relative_path: "mods/example.jar".into(),
            disk_path: PathBuf::from("C:/game/mods/example.jar"),
            enabled: true,
            size_bytes: 1,
            sha1: None,
            metadata: LocalModMetadata::from_file_name("example.jar"),
            managed: true,
            project_icon_url: None,
            receipt_id: Some("r".into()),
            source_id: Some("modrinth-v2".into()),
            project_id: Some("p".into()),
            version_id: Some("v1".into()),
            file_id: Some("f1".into()),
            issues: Vec::new(),
            dependency_warnings: Vec::new(),
        }
    }

    #[test]
    fn update_rows_distinguish_latest_identity_and_empty_results() {
        let receipt = receipt("f1");
        let row = row();
        let response = ylmcl_contract::ResourceFilesResponse {
            source_id: "modrinth-v2".into(),
            project_id: "p".into(),
            game_version: "1.20.1".into(),
            loader: Some("fabric".into()),
            available_loaders: vec!["fabric".into()],
            page: page(),
            files: vec![file("f2", "2.0")],
            empty_reason: None,
            failures: Vec::new(),
        };
        let update = update_row_from_files(&receipt, row.row_id.clone(), &Ok(response));
        assert_eq!(update.state, ModUpdateState::UpdateAvailable);
        let candidate = update.candidate.clone().unwrap();
        assert_eq!(candidate.version_number, "2.0");
        assert_eq!(
            candidate.version_id, "v-f2",
            "the apply request must use the candidate's source version id"
        );

        let same = update_row_from_files(
            &receipt,
            row.row_id.clone(),
            &Ok(ylmcl_contract::ResourceFilesResponse {
                source_id: "modrinth-v2".into(),
                project_id: "p".into(),
                game_version: "1.20.1".into(),
                loader: Some("fabric".into()),
                available_loaders: Vec::new(),
                page: page(),
                files: Vec::new(),
                empty_reason: Some("no compatible file".into()),
                failures: Vec::new(),
            }),
        );
        assert_eq!(same.state, ModUpdateState::NoCompatibleRelease);

        let failed = update_row_from_files(
            &receipt,
            row.row_id,
            &Err(CommandError::new(ErrorCode::NetworkFailed, "offline")),
        );
        assert_eq!(failed.state, ModUpdateState::CheckFailed);
    }
}
