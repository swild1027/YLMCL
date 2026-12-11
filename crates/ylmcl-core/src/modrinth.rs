//! Pure parsing of a Modrinth `.mrpack` index.
//!
//! The container is a ZIP; this module only validates the `modrinth.index.json`
//! document and turns it into a plan. It performs no I/O, downloads nothing and
//! never decides where an instance lives.
//!
//! A pack names its dependencies (`minecraft`, a loader), the managed files it
//! wants downloaded, and an `overrides/` tree that belongs to the user. File
//! paths are checked here so a bad pack cannot escape the game directory or
//! overwrite launcher-managed files.

use crate::SafeRelativePath;
use std::collections::BTreeMap;
use std::fmt;

use serde_json::Value;

pub const MODRINTH_FORMAT_VERSION: u32 = 1;
pub const MODRINTH_INDEX_ENTRY: &str = "modrinth.index.json";
pub const MODRINTH_OVERRIDES_DIR: &str = "overrides";

/// One dependency the pack declares, with an exact version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackLoader {
    /// The persisted component id: fabric, forge, or neoforge.
    pub id: String,
    pub version: String,
}

/// One managed file the pack asks the launcher to download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackFile {
    /// A validated game-directory-relative path.
    pub path: String,
    pub size: Option<u64>,
    pub hash_format: String,
    pub hash: String,
    pub downloads: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModpackPlan {
    pub minecraft: String,
    pub loader: Option<PackLoader>,
    /// Managed files selected for the requested side.
    pub files: Vec<PackFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModpackError {
    MissingField(&'static str),
    InvalidField { field: &'static str, reason: String },
    UnsupportedFormat(u32),
    UnsupportedLoader(String),
    UnsafePath(String),
    TargetConflict { path: String, reason: &'static str },
    NotAFile(&'static str),
}

impl fmt::Display for ModpackError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingField(field) => write!(formatter, "modpack index has no {field}"),
            Self::InvalidField { field, reason } => {
                write!(formatter, "modpack index {field} is invalid: {reason}")
            }
            Self::UnsupportedFormat(version) => {
                write!(
                    formatter,
                    "modpack formatVersion {version} is not supported"
                )
            }
            Self::UnsupportedLoader(loader) => {
                write!(formatter, "modpack loader {loader} is not supported")
            }
            Self::UnsafePath(path) => {
                write!(
                    formatter,
                    "modpack file path {path:?} is not a safe game path"
                )
            }
            Self::TargetConflict { path, reason } => {
                write!(formatter, "整合包目标冲突：{path}（{reason}）")
            }
            Self::NotAFile(field) => write!(formatter, "modpack {field} is not a file entry"),
        }
    }
}

impl std::error::Error for ModpackError {}

/// Parse one `modrinth.index.json` document.
pub fn parse_index(json: &Value) -> Result<ModpackPlan, ModpackError> {
    parse_for_side(json, "client")
}

pub fn parse_server_index(json: &Value) -> Result<ModpackPlan, ModpackError> {
    parse_for_side(json, "server")
}

fn parse_for_side(json: &Value, side: &'static str) -> Result<ModpackPlan, ModpackError> {
    let format_version = json
        .get("formatVersion")
        .and_then(Value::as_u64)
        .ok_or(ModpackError::MissingField("formatVersion"))?;
    let format_version = u32::try_from(format_version).map_err(|_| ModpackError::InvalidField {
        field: "formatVersion",
        reason: "value is too large".to_string(),
    })?;
    if format_version != MODRINTH_FORMAT_VERSION {
        return Err(ModpackError::UnsupportedFormat(format_version));
    }
    let game = json
        .get("game")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|game| !game.is_empty())
        .ok_or(ModpackError::MissingField("game"))?;
    if game != "minecraft" {
        return Err(ModpackError::InvalidField {
            field: "game",
            reason: format!("expected minecraft, got {game}"),
        });
    }
    let dependencies = json
        .get("dependencies")
        .and_then(Value::as_object)
        .ok_or(ModpackError::MissingField("dependencies"))?;
    let minecraft = dependencies
        .get("minecraft")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|version| !version.is_empty())
        .ok_or(ModpackError::MissingField("dependencies.minecraft"))?;
    validate_segment(minecraft, "dependencies.minecraft")?;
    let loader = loader_dependency(dependencies)?;
    let files = resolve_pack_files(parse_files(json.get("files"), side)?)?;
    Ok(ModpackPlan {
        minecraft: minecraft.to_string(),
        loader,
        files,
    })
}

fn loader_dependency(
    dependencies: &serde_json::Map<String, Value>,
) -> Result<Option<PackLoader>, ModpackError> {
    let Some((key, component)) = dependencies
        .iter()
        .find(|(key, _)| key.as_str() != "minecraft")
    else {
        return Ok(None);
    };
    let (id, loader) = match key.as_str() {
        "fabric-loader" => ("fabric", "fabric-loader"),
        "forge" => ("forge", "forge"),
        "neoforge" => ("neoforge", "neoforge"),
        "quilt-loader" => return Err(ModpackError::UnsupportedLoader(key.clone())),
        other => return Err(ModpackError::UnsupportedLoader(other.to_string())),
    };
    let version = component
        .as_str()
        .map(str::trim)
        .filter(|version| !version.is_empty())
        .ok_or_else(|| ModpackError::InvalidField {
            field: "dependencies",
            reason: format!("{loader} has no exact version"),
        })?;
    validate_segment(version, "dependencies.loader")?;
    Ok(Some(PackLoader {
        id: id.to_string(),
        version: version.to_string(),
    }))
}

fn parse_files(value: Option<&Value>, side: &'static str) -> Result<Vec<PackFile>, ModpackError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let array = value.as_array().ok_or(ModpackError::NotAFile("files"))?;
    let mut files = Vec::with_capacity(array.len());
    let mut secondary_hashes = BTreeMap::<String, &str>::new();
    for entry in array {
        let entry = entry.as_object().ok_or(ModpackError::NotAFile("files"))?;
        let path = entry
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .ok_or(ModpackError::MissingField("files.path"))?;
        validate_game_path(path)?;
        let environment = entry
            .get("env")
            .and_then(|env| env.get(side))
            .and_then(Value::as_str)
            .unwrap_or("required");
        if environment == "unsupported" {
            continue;
        }
        if !matches!(environment, "required" | "optional") {
            return Err(ModpackError::InvalidField {
                field: "files.env",
                reason: format!("unknown {side} value {environment:?}"),
            });
        }
        if side == "server" && environment == "optional" {
            continue;
        }
        let hashes = entry
            .get("hashes")
            .and_then(Value::as_object)
            .ok_or(ModpackError::MissingField("files.hashes"))?;
        let sha1 = hashes
            .get("sha1")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|sha1| is_hex_digest(sha1, 40))
            .ok_or_else(|| ModpackError::InvalidField {
                field: "files.hashes.sha1",
                reason: format!("{path} has no 40-character SHA-1"),
            })?;
        if let Some(sha512) = hashes
            .get("sha512")
            .and_then(Value::as_str)
            .filter(|v| is_hex_digest(v, 128))
        {
            if secondary_hashes
                .insert(path.replace('\\', "/").to_lowercase(), sha512)
                .is_some_and(|previous| !previous.eq_ignore_ascii_case(sha512))
            {
                return Err(conflict(path, "重复声明的 SHA-512 不同"));
            }
        }
        let downloads = entry
            .get("downloads")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if downloads.is_empty() {
            return Err(ModpackError::InvalidField {
                field: "files.downloads",
                reason: format!("{path} has no http download source"),
            });
        }
        files.push(PackFile {
            path: path.to_string(),
            size: entry.get("fileSize").and_then(Value::as_u64),
            hash_format: "sha1".into(),
            hash: sha1.to_string(),
            downloads,
        });
    }
    Ok(files)
}

fn conflict(path: &str, reason: &'static str) -> ModpackError {
    ModpackError::TargetConflict {
        path: path.into(),
        reason,
    }
}

/// Bind one verified transfer per destination before scheduling work. Repeated
/// declarations must agree on spelling, checksum and every known length.
/// A duplicate may add mirrors; it may not choose a different payload.
pub fn resolve_pack_files(files: Vec<PackFile>) -> Result<Vec<PackFile>, ModpackError> {
    use std::collections::btree_map::Entry;
    let mut targets = BTreeMap::<String, PackFile>::new();
    for mut file in files {
        if file.path.contains('\\') {
            file.path = file.path.replace('\\', "/");
        }
        SafeRelativePath::parse(&file.path)
            .map_err(|_| ModpackError::UnsafePath(file.path.clone()))?;
        match targets.entry(file.path.to_lowercase()) {
            Entry::Vacant(slot) => {
                slot.insert(file);
            }
            Entry::Occupied(mut slot) => {
                let previous = slot.get_mut();
                if previous.path != file.path {
                    return Err(conflict(&file.path, "与另一个目标仅大小写不同"));
                }
                if !previous.hash_format.eq_ignore_ascii_case(&file.hash_format)
                    || !previous.hash.eq_ignore_ascii_case(&file.hash)
                    || previous.size.zip(file.size).is_some_and(|(a, b)| a != b)
                {
                    return Err(conflict(&file.path, "同一目标有不同的校验值或长度"));
                }
                previous.hash_format.make_ascii_lowercase();
                previous.hash.make_ascii_lowercase();
                previous.size = previous.size.or(file.size);
                if previous.downloads != file.downloads {
                    previous.downloads.extend(file.downloads);
                    // There is no precedence between the two declarations.
                    // Single entries retain their author's preferred mirror.
                    previous.downloads.sort_unstable();
                    previous.downloads.dedup();
                }
            }
        }
    }
    check_file_tree(targets.values().map(|f| f.path.as_str()))?;
    Ok(targets.into_values().collect())
}

fn check_file_tree<'a>(files: impl IntoIterator<Item = &'a str>) -> Result<(), ModpackError> {
    let mut nodes = BTreeMap::<String, (&str, bool)>::new();
    for path in files {
        for (dir, is_file) in path
            .match_indices('/')
            .map(|(i, _)| (&path[..i], false))
            .chain(std::iter::once((path, true)))
        {
            if let Some((before, before_file)) = nodes.insert(dir.to_lowercase(), (dir, is_file)) {
                if before != dir || before_file || is_file {
                    return Err(conflict(
                        path,
                        "目录与文件目标冲突，或同一目录的大小写不一致",
                    ));
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub enum PackSide {
    Client,
    Server,
}

/// Compute the final archive-backed targets, removing the transfers they
/// replace. The map keeps the winning archive member for receipts and repair.
/// Modrinth applies the side-specific layer last; the other side is ignored.
pub fn select_overrides<'a>(
    plan: &mut ModpackPlan,
    common: &str,
    side: PackSide,
    names: impl IntoIterator<Item = &'a str>,
) -> Result<BTreeMap<String, String>, ModpackError> {
    let common = common.trim_end_matches('/');
    SafeRelativePath::parse(common).map_err(|_| ModpackError::UnsafePath(common.into()))?;
    let common = format!("{common}/");
    let side_prefix = match side {
        PackSide::Client => "client-overrides/",
        PackSide::Server => "server-overrides/",
    };
    // The legacy custom prefix cannot select or contain either side's tree.
    let folded = common.to_lowercase();
    if ["client-overrides/", "server-overrides/"]
        .into_iter()
        .any(|prefix| folded.starts_with(prefix) || prefix.starts_with(&folded))
    {
        return Err(ModpackError::InvalidField {
            field: "overrides",
            reason: "通用覆盖目录与端侧覆盖目录重叠".into(),
        });
    }
    let mut layers = [BTreeMap::new(), BTreeMap::new()];
    for name in names {
        let Some((relative, layer)) = name
            .strip_prefix(side_prefix)
            .map(|r| (r, 1))
            .or_else(|| name.strip_prefix(&common).map(|r| (r, 0)))
        else {
            continue;
        };
        if relative.is_empty() {
            continue;
        }
        // Explicit directories are not materialized by themselves, but still
        // must be valid paths in the selected layer.
        let file_path = relative.strip_suffix('/').unwrap_or(relative);
        validate_game_path(file_path)?;
        if relative.ends_with('/') {
            continue;
        }
        let key = relative.to_lowercase();
        if layers[layer].insert(key, (relative, name)).is_some() {
            return Err(conflict(relative, "同一覆盖层有多个文件指向这个目标"));
        }
    }
    for layer in &layers {
        check_file_tree(layer.values().map(|(relative, _)| *relative))?;
    }
    let [mut general, specific] = layers;
    general.extend(specific);
    plan.files
        .retain(|file| !general.contains_key(&file.path.to_lowercase()));
    check_file_tree(
        plan.files
            .iter()
            .map(|f| f.path.as_str())
            .chain(general.values().map(|(relative, _)| *relative)),
    )?;
    Ok(general
        .into_values()
        .map(|(relative, entry)| (relative.into(), entry.into()))
        .collect())
}

/// Launcher-managed directories a pack must not overwrite.
const MANAGED_PREFIXES: &[&str] = &[".ylmcl", "assets", "libraries", "versions"];

pub fn validate_game_path(path: &str) -> Result<(), ModpackError> {
    let normalized = path.replace('\\', "/");
    SafeRelativePath::parse(&normalized).map_err(|_| ModpackError::UnsafePath(path.to_string()))?;
    let first = normalized.split('/').next().unwrap_or_default();
    if MANAGED_PREFIXES
        .iter()
        .any(|reserved| first.eq_ignore_ascii_case(reserved))
    {
        return Err(ModpackError::UnsafePath(path.to_string()));
    }
    Ok(())
}

fn validate_segment(value: &str, field: &'static str) -> Result<(), ModpackError> {
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+'))
    {
        return Err(ModpackError::InvalidField {
            field,
            reason: format!("{value:?} is not a plain version segment"),
        });
    }
    Ok(())
}

fn is_hex_digest(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Which overrides tree the pack uses, if it declares a non-default one.
pub fn overrides_prefix(json: &Value) -> String {
    json.get("overrides")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|prefix| !prefix.is_empty())
        .unwrap_or(MODRINTH_OVERRIDES_DIR)
        .to_string()
}

/// Group the managed files by their first path component for diagnostics.
pub fn count_by_top_level(files: &[PackFile]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for file in files {
        let top = file
            .path
            .replace('\\', "/")
            .split('/')
            .next()
            .unwrap_or_default()
            .to_string();
        *counts.entry(top).or_insert(0) += 1;
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_index() -> Value {
        serde_json::from_str(
            &std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/m4/fo-5.4.1-index.json"
            ))
            .expect("run node scripts/prepare-test-fixtures.mjs"),
        )
        .expect("frozen mrpack index")
    }

    #[test]
    fn pack_layout_is_shared_between_client_and_server_but_selects_their_own_layers() {
        let index = serde_json::json!({
            "formatVersion":1, "game":"minecraft", "dependencies":{"minecraft":"1.20.1"},
            "files":[{"path":"config/a.cfg", "hashes":{"sha1":"a".repeat(40)},
                "downloads":["https://example.invalid/original"]}],
        });
        let names = [
            "client-overrides/config/a.cfg",
            "overrides/config/a.cfg",
            "overrides/config/ordinary.cfg",
            "client-overrides/config/b.cfg",
            "server-overrides/config/c.cfg",
            "server-overrides/config/a.cfg",
        ];
        for (side, chosen, absent) in [
            (PackSide::Client, "client-overrides", "config/c.cfg"),
            (PackSide::Server, "server-overrides", "config/b.cfg"),
        ] {
            let mut plan = parse_index(&index).unwrap();
            let selected = select_overrides(&mut plan, "overrides", side, names).unwrap();
            assert!(!selected.contains_key(absent));
            assert_eq!(selected["config/a.cfg"], format!("{chosen}/config/a.cfg"));
            assert_eq!(
                selected["config/ordinary.cfg"],
                "overrides/config/ordinary.cfg"
            );
            assert_eq!(selected.len(), 3);
            assert!(plan.files.is_empty());
        }
    }

    #[test]
    fn pack_layout_rejects_conflicts_within_a_layer_or_between_directory_and_file() {
        let json = serde_json::json!({
            "formatVersion":1, "game":"minecraft", "dependencies":{"minecraft":"1.20.1"},
            "files":[{"path":"mods/a.jar", "hashes":{"sha1":"a".repeat(40)},
                "downloads":["https://example.invalid/original"]}],
        });
        for names in [
            vec!["overrides/config/A.cfg", "overrides/config/a.cfg"],
            vec!["client-overrides/mods"],
            vec!["client-overrides/MODS/other.jar"],
        ] {
            let error = select_overrides(
                &mut parse_index(&json).unwrap(),
                "overrides",
                PackSide::Client,
                names,
            )
            .unwrap_err();
            assert!(matches!(error, ModpackError::TargetConflict { .. }));
        }
        let mut contradictory = json;
        let file = &mut contradictory["files"][0];
        file["hashes"]["sha512"] = serde_json::json!("a".repeat(128));
        let mut second = file.clone();
        second["path"] = serde_json::json!("mods\\a.jar");
        second["hashes"]["sha512"] = serde_json::json!("b".repeat(128));
        contradictory["files"].as_array_mut().unwrap().push(second);
        assert!(matches!(
            parse_index(&contradictory),
            Err(ModpackError::TargetConflict { .. })
        ));
    }

    #[test]
    fn the_frozen_fabulously_optimized_pack_parses() {
        let plan = parse_index(&sample_index()).unwrap();
        assert_eq!(plan.minecraft, "1.20.1");
        let loader = plan.loader.expect("the pack names fabric-loader");
        assert_eq!(loader.id, "fabric");
        assert_eq!(loader.version, "0.14.23");
        assert_eq!(plan.files.len(), 51);
        assert!(
            plan.files
                .iter()
                .all(|file| file.hash_format == "sha1" && is_hex_digest(&file.hash, 40)),
            "every managed file keeps its SHA-1"
        );
        let counts = count_by_top_level(&plan.files);
        assert_eq!(counts.get("mods"), Some(&48));
        assert_eq!(counts.get("resourcepacks"), Some(&3));
    }

    #[test]
    fn the_format_version_must_be_one() {
        let mut index = sample_index();
        index["formatVersion"] = serde_json::json!(2);
        assert!(matches!(
            parse_index(&index),
            Err(ModpackError::UnsupportedFormat(2))
        ));
    }

    #[test]
    fn a_loader_the_build_cannot_run_is_refused() {
        let mut index = sample_index();
        index["dependencies"] = serde_json::json!({
            "minecraft": "1.20.1",
            "quilt-loader": "0.20.0"
        });
        let error = parse_index(&index).unwrap_err();
        assert!(
            matches!(&error, ModpackError::UnsupportedLoader(loader) if loader == "quilt-loader"),
            "{error}"
        );
    }

    #[test]
    fn a_path_cannot_escape_or_overwrite_managed_files() {
        let mut index = sample_index();
        index["files"][0]["path"] = serde_json::json!("../escape.jar");
        assert!(matches!(
            parse_index(&index),
            Err(ModpackError::UnsafePath(_))
        ));
        index["files"][0]["path"] = serde_json::json!("versions/1.20.1/1.20.1.jar");
        assert!(matches!(
            parse_index(&index),
            Err(ModpackError::UnsafePath(_))
        ));
        index["files"][0]["path"] = serde_json::json!("C:/absolute.jar");
        assert!(matches!(
            parse_index(&index),
            Err(ModpackError::UnsafePath(_))
        ));
    }

    #[test]
    fn a_file_without_a_sha1_is_refused() {
        let mut index = sample_index();
        index["files"][0]["hashes"] = serde_json::json!({ "sha512": "abc" });
        let error = parse_index(&index).unwrap_err();
        assert!(
            matches!(&error, ModpackError::InvalidField { field, .. } if *field == "files.hashes.sha1"),
            "{error}"
        );
    }

    #[test]
    fn a_server_only_file_is_not_installed_on_the_client() {
        let mut index = sample_index();
        index["files"][0]["env"] = serde_json::json!({ "client": "unsupported" });
        let plan = parse_index(&index).unwrap();
        assert_eq!(plan.files.len(), 50);
    }

    #[test]
    fn server_index_excludes_client_only_and_optional_server_files() {
        let mut index = sample_index();
        index["files"][0]["env"] = serde_json::json!({"client":"required","server":"unsupported"});
        index["files"][1]["env"] = serde_json::json!({"client":"unsupported","server":"required"});
        index["files"][2]["env"] = serde_json::json!({"client":"required","server":"optional"});
        let plan = parse_server_index(&index).unwrap();
        let contains = |i: usize| {
            plan.files
                .iter()
                .any(|f| index["files"][i]["path"] == f.path)
        };
        assert!(!contains(0));
        assert!(contains(1));
        assert!(!contains(2));
    }
}
